//! vela-currency — self-hosted entrypoint.
//!
//! Serves the API (axum) and refreshes ECB rates on a schedule (in-process cron loop).
//! A JSON file (docker volume) is the durable snapshot store, so a restart during ECB
//! downtime still serves the last-known rates.

mod config;
mod store;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::Response;
use axum::Router;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use store::FileStore;
use vela_currency_core::api::{
    health_response, home_response, not_found_response, preflight_response, rates_response, route,
    ApiResponse, Route,
};
use vela_currency_core::time::iso_from_millis;
use vela_currency_core::types::Snapshot;
use vela_currency_core::{parse_ecb_xml, ECB_DAILY_URL, ECB_USER_AGENT};

const HOUR: Duration = Duration::from_secs(60 * 60);
const READ_CACHE: Duration = Duration::from_secs(60);

struct AppState {
    store: FileStore,
    http: reqwest::Client,
    // In-process read cache in front of the durable store. Locked across the cold lazy
    // fill, so a burst of cold requests triggers a single upstream fetch (single-flight).
    cache: tokio::sync::Mutex<Option<(Snapshot, Instant)>>,
}

fn now_iso() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    iso_from_millis(ms)
}

/// Fetch fresh ECB rates and persist them to the store. Returns the new snapshot.
async fn refresh_rates(state: &AppState) -> Result<Snapshot, String> {
    let res = state
        .http
        .get(ECB_DAILY_URL)
        .header("user-agent", ECB_USER_AGENT)
        .send()
        .await
        .map_err(|e| format!("ECB fetch failed: {e}"))?;
    if !res.status().is_success() {
        return Err(format!("ECB fetch failed: HTTP {}", res.status().as_u16()));
    }
    let xml = res
        .text()
        .await
        .map_err(|e| format!("ECB body read failed: {e}"))?;
    let snapshot = parse_ecb_xml(&xml, &now_iso()).map_err(|e| e.to_string())?;
    state
        .store
        .write(&snapshot)
        .await
        .map_err(|e| format!("store write failed: {e}"))?;
    Ok(snapshot)
}

/// Read the latest snapshot for serving: <=60s cache, else the durable store, else — if the
/// store is empty (cold start before the first scheduled refresh) — lazily fetch ECB once.
/// Returns None only if that cold fill itself fails.
async fn get_snapshot(state: &AppState) -> Option<Snapshot> {
    let mut cache = state.cache.lock().await;
    if let Some((snap, at)) = cache.as_ref() {
        if at.elapsed() < READ_CACHE {
            return Some(snap.clone());
        }
    }

    match state.store.read().await {
        Ok(Some(snap)) => {
            *cache = Some((snap.clone(), Instant::now()));
            return Some(snap);
        }
        Ok(None) => {}
        Err(e) => eprintln!("[vela-currency] store read failed: {e}"),
    }

    match refresh_rates(state).await {
        Ok(snap) => {
            *cache = Some((snap.clone(), Instant::now()));
            Some(snap)
        }
        Err(e) => {
            eprintln!("[vela-currency] lazy refresh failed: {e}");
            None
        }
    }
}

async fn handle(State(state): State<Arc<AppState>>, req: Request) -> Response<Body> {
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("").to_string();

    let api = match route(&method, &path) {
        Route::Preflight => preflight_response(),
        Route::Home => home_response(),
        Route::Health => {
            let snap = state.store.read().await.unwrap_or_else(|e| {
                eprintln!("[vela-currency] store read failed: {e}");
                None
            });
            health_response(snap.as_ref())
        }
        Route::Rates => rates_response(get_snapshot(&state).await.as_ref(), &query),
        Route::NotFound => not_found_response(),
    };
    into_axum(api)
}

fn into_axum(api: ApiResponse) -> Response<Body> {
    let mut builder = Response::builder().status(api.status);
    for (name, value) in &api.headers {
        builder = builder.header(*name, value);
    }
    builder
        .body(Body::from(api.body.unwrap_or_default()))
        .expect("static header names are always valid")
}

fn app(state: Arc<AppState>) -> Router {
    Router::new().fallback(handle).with_state(state)
}

/// Refresh on the configured 5-field cron; an unparsable spec degrades to a plain hourly
/// poll (same fallback the Deno version had) so refresh still happens.
async fn refresh_loop(state: Arc<AppState>, spec: String) {
    let refresh = |state: Arc<AppState>| async move {
        match refresh_rates(&state).await {
            Ok(s) => println!("[vela-currency] refreshed ECB rates for {}", s.date),
            Err(e) => eprintln!("[vela-currency] refresh failed: {e}"),
        }
    };

    // The cron crate wants a seconds field; prepend one to the 5-field spec.
    match cron::Schedule::from_str(&format!("0 {spec}")) {
        Ok(schedule) => loop {
            let Some(next) = schedule.upcoming(chrono::Utc).next() else {
                eprintln!(
                    "[vela-currency] cron schedule has no upcoming runs; stopping refresh loop"
                );
                return;
            };
            let wait = (next - chrono::Utc::now())
                .to_std()
                .unwrap_or(Duration::ZERO);
            tokio::time::sleep(wait).await;
            refresh(state.clone()).await;
        },
        Err(e) => {
            eprintln!(
                "[vela-currency] invalid REFRESH_CRON {spec:?} ({e}) — falling back to hourly"
            );
            loop {
                tokio::time::sleep(HOUR).await;
                refresh(state.clone()).await;
            }
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler");
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = ctrl_c.await;
    }
}

#[tokio::main]
async fn main() {
    let config = match config::load_config() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[vela-currency] fatal startup error: {e}");
            std::process::exit(1);
        }
    };

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .expect("reqwest client");
    let state = Arc::new(AppState {
        store: FileStore::new(&config.snapshot_path),
        http,
        cache: tokio::sync::Mutex::new(None),
    });

    // Warm the store on boot if empty, so the very first request never 503s.
    match state.store.read().await {
        Ok(Some(_)) => {}
        Ok(None) => match refresh_rates(&state).await {
            Ok(s) => println!("[vela-currency] refreshed ECB rates for {}", s.date),
            Err(e) => eprintln!("[vela-currency] boot refresh failed: {e}"),
        },
        Err(e) => eprintln!("[vela-currency] boot read failed: {e}"),
    }

    tokio::spawn(refresh_loop(state.clone(), config.refresh_cron.clone()));

    let ip: IpAddr = match config.host.parse() {
        Ok(ip) => ip,
        Err(_) => {
            eprintln!(
                "[vela-currency] fatal startup error: HOST={:?} is not an IP address",
                config.host
            );
            std::process::exit(1);
        }
    };
    let addr = SocketAddr::new(ip, config.port);
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[vela-currency] fatal startup error: bind {addr}: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "[vela-currency] listening on {}:{}",
        config.host, config.port
    );

    if let Err(e) = axum::serve(listener, app(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
    {
        eprintln!("[vela-currency] server error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use tower::util::ServiceExt;

    fn test_state(dir: &tempfile::TempDir) -> Arc<AppState> {
        Arc::new(AppState {
            store: FileStore::new(dir.path().join("snapshot.json")),
            http: reqwest::Client::new(),
            cache: tokio::sync::Mutex::new(None),
        })
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            date: "2026-07-10".into(),
            base: "EUR".into(),
            rates: [("USD", 1.0823), ("GBP", 0.8471)]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            fetched_at: "2026-07-10T16:00:00.000Z".into(),
        }
    }

    async fn get(app: Router, method: &str, uri: &str) -> (u16, String, Vec<(String, String)>) {
        let res = app
            .oneshot(
                axum::http::Request::builder()
                    .method(method)
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status().as_u16();
        let headers = res
            .headers()
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("").to_string()))
            .collect();
        let body = res.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&body).into_owned(), headers)
    }

    #[tokio::test]
    async fn serves_landing_page_and_preflight() {
        let dir = tempfile::tempdir().unwrap();
        let (status, body, headers) = get(app(test_state(&dir)), "GET", "/").await;
        assert_eq!(status, 200);
        assert!(body.contains("vela-currency"));
        assert!(headers
            .iter()
            .any(|(k, v)| k == "content-type" && v.starts_with("text/html")));

        let (status, _, headers) = get(app(test_state(&dir)), "OPTIONS", "/v2/rates").await;
        assert_eq!(status, 204);
        assert!(headers
            .iter()
            .any(|(k, v)| k == "access-control-allow-origin" && v == "*"));
    }

    #[tokio::test]
    async fn health_reports_empty_then_ok() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(&dir);
        let (status, body, _) = get(app(state.clone()), "GET", "/health").await;
        assert_eq!(status, 200);
        assert!(body.contains(r#""status":"empty""#));

        state.store.write(&snapshot()).await.unwrap();
        let (status, body, _) = get(app(state), "GET", "/health").await;
        assert_eq!(status, 200);
        assert!(body.contains(r#""status":"ok""#));
        assert!(body.contains(r#""currencies":3"#));
    }

    #[tokio::test]
    async fn rates_serve_from_the_file_store() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(&dir);
        state.store.write(&snapshot()).await.unwrap();

        let (status, body, headers) =
            get(app(state), "GET", "/v2/rates?base=USD&quotes=EUR,GBP").await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"[{"date":"2026-07-10","base":"USD","quote":"EUR","rate":0.923958},{"date":"2026-07-10","base":"USD","quote":"GBP","rate":0.782685}]"#
        );
        assert!(headers
            .iter()
            .any(|(k, v)| k == "cache-control" && v.contains("max-age=3600")));
    }

    #[tokio::test]
    async fn unknown_paths_and_methods_404() {
        let dir = tempfile::tempdir().unwrap();
        let (status, body, _) = get(app(test_state(&dir)), "GET", "/nope").await;
        assert_eq!(status, 404);
        assert_eq!(body, r#"{"status":404,"message":"not found"}"#);

        let (status, _, _) = get(app(test_state(&dir)), "POST", "/v2/rates").await;
        assert_eq!(status, 404);
    }
}
