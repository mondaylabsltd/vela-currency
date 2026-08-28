//! Cloudflare Worker entrypoint — fetch (serve) + scheduled (refresh from ECB).
//!
//! No Durable Object: the API is stateless and served from a single KV blob (same binding,
//! key and JSON shape the TS version used, so the live namespace carries over untouched).
//! The scheduled handler is driven by the cron trigger in wrangler.jsonc.

use std::cell::RefCell;
use vela_currency_core::api::{
    health_response, home_response, internal_error_response, not_found_response,
    preflight_response, rates_response, route, ApiResponse, Route,
};
use vela_currency_core::time::iso_from_millis;
use vela_currency_core::types::Snapshot;
use vela_currency_core::{parse_ecb_xml, ECB_DAILY_URL, ECB_USER_AGENT};
use worker::*;

const KV_BINDING: &str = "RATES";
const KV_KEY: &str = "ecb:latest";
const READ_CACHE_MS: u64 = 60_000;

thread_local! {
    // Per-isolate read cache in front of KV (a cache, never the source of truth). Isolates
    // are single-threaded, so a RefCell is all the synchronization this needs.
    static CACHE: RefCell<Option<(Snapshot, u64)>> = const { RefCell::new(None) };
}

#[event(start)]
fn start() {
    console_error_panic_hook::set_once();
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    // An Err here would surface as an opaque CF 1101 page — return a JSON 500 instead.
    let api = match handle(req, env).await {
        Ok(api) => api,
        Err(err) => {
            console_error!("[worker] fetch error: {err}");
            internal_error_response()
        }
    };
    to_response(api)
}

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    match refresh_rates(&env).await {
        Ok(s) => console_log!("[worker] refreshed ECB rates for {}", s.date),
        Err(e) => console_error!("[worker] refresh failed: {e}"),
    }
}

async fn handle(req: Request, env: Env) -> Result<ApiResponse> {
    let url = req.url()?;
    let method = req.method().to_string();

    Ok(match route(&method, url.path()) {
        Route::Preflight => preflight_response(),
        Route::Home => home_response(),
        Route::Health => {
            let snap = env.kv(KV_BINDING)?.get(KV_KEY).json::<Snapshot>().await?;
            health_response(snap.as_ref())
        }
        Route::Rates => {
            let snap = get_snapshot(&env).await?;
            rates_response(snap.as_ref(), url.query().unwrap_or(""))
        }
        Route::NotFound => not_found_response(),
    })
}

/// Read the latest snapshot for serving: <=60s in-isolate cache, else KV, else — if KV is
/// empty (before the first cron run) — lazily fetch ECB once. `Ok(None)` (-> 503) only when
/// that cold fill itself fails; infrastructure errors (KV) bubble up as Err (-> 500).
async fn get_snapshot(env: &Env) -> Result<Option<Snapshot>> {
    let now = Date::now().as_millis();
    let cached = CACHE.with(|c| {
        c.borrow()
            .as_ref()
            .filter(|(_, at)| now.saturating_sub(*at) < READ_CACHE_MS)
            .map(|(snap, _)| snap.clone())
    });
    if let Some(snap) = cached {
        return Ok(Some(snap));
    }

    if let Some(snap) = env.kv(KV_BINDING)?.get(KV_KEY).json::<Snapshot>().await? {
        CACHE.with(|c| *c.borrow_mut() = Some((snap.clone(), now)));
        return Ok(Some(snap));
    }

    match refresh_rates(env).await {
        Ok(snap) => {
            CACHE.with(|c| *c.borrow_mut() = Some((snap.clone(), Date::now().as_millis())));
            Ok(Some(snap))
        }
        Err(e) => {
            console_error!("[worker] lazy refresh failed: {e}");
            Ok(None)
        }
    }
}

/// Fetch fresh ECB rates and persist them to KV. Returns the new snapshot.
async fn refresh_rates(env: &Env) -> Result<Snapshot> {
    let xml = fetch_ecb_xml().await?;
    let snapshot = parse_ecb_xml(&xml, &now_iso()).map_err(|e| Error::RustError(e.to_string()))?;
    let json = serde_json::to_string(&snapshot).map_err(|e| Error::RustError(e.to_string()))?;
    env.kv(KV_BINDING)?.put(KV_KEY, json)?.execute().await?;
    Ok(snapshot)
}

async fn fetch_ecb_xml() -> Result<String> {
    let headers = Headers::new();
    headers.set("user-agent", ECB_USER_AGENT)?;
    let mut init = RequestInit::new();
    init.with_method(Method::Get).with_headers(headers);
    let req = Request::new_with_init(ECB_DAILY_URL, &init)?;

    let mut res = Fetch::Request(req).send().await?;
    if !(200..300).contains(&res.status_code()) {
        return Err(Error::RustError(format!(
            "ECB fetch failed: HTTP {}",
            res.status_code()
        )));
    }
    res.text().await
}

fn now_iso() -> String {
    iso_from_millis(Date::now().as_millis() as i64)
}

fn to_response(api: ApiResponse) -> Result<Response> {
    let headers = Headers::new();
    for (name, value) in &api.headers {
        headers.set(name, value)?;
    }
    let response = match api.body {
        Some(body) => Response::from_body(ResponseBody::Body(body.into_bytes()))?,
        None => Response::empty()?,
    };
    Ok(response.with_status(api.status).with_headers(headers))
}
