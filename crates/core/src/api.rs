//! The whole API contract, written once. Both runtimes route with [`route`] and build
//! responses with the functions here; the per-runtime crates only wire transport (axum /
//! worker), storage and the snapshot read path, then copy an [`ApiResponse`] out verbatim.
//!
//! Routes:
//!   GET /v2/rates[?base=USD&quotes=USD,GBP]  — Frankfurter-v2-compatible latest rates array
//!   GET /rates                               — alias for /v2/rates
//!   GET /health                              — ops liveness + snapshot freshness
//!   GET /                                    — human landing page

use crate::rates::build_rates;
use crate::types::Snapshot;
use serde::Serialize;

/// Site-wide CORS policy — the API is public and credential-less, so fully permissive.
pub const CORS_HEADERS: [(&str, &str); 4] = [
    ("access-control-allow-origin", "*"),
    ("access-control-allow-methods", "GET, OPTIONS"),
    ("access-control-allow-headers", "*"),
    ("access-control-max-age", "86400"),
];

// Rates change once/day; a 1h cache with long stale-while-revalidate keeps the CDN and the
// wallet's own 6h cache well fed while surviving upstream hiccups.
const RATES_CACHE_CONTROL: &str =
    "public, max-age=3600, stale-while-revalidate=86400, stale-if-error=86400";

/// A fully-described HTTP response: status + complete header list (lowercase names,
/// CORS included) + body. `body: None` means an empty 204.
pub struct ApiResponse {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Route {
    /// OPTIONS anything — CORS preflight, 204.
    Preflight,
    Home,
    /// Reads the durable store directly (no cache, no lazy fill).
    Health,
    /// Reads via the runtime's cached/lazy-filling snapshot path.
    Rates,
    NotFound,
}

/// Route exactly like the TS `handleRequest` did: OPTIONS first (any path), then exact GET
/// path matches, everything else 404.
pub fn route(method: &str, path: &str) -> Route {
    if method == "OPTIONS" {
        return Route::Preflight;
    }
    if method == "GET" {
        return match path {
            "/" => Route::Home,
            "/health" => Route::Health,
            "/v2/rates" | "/rates" => Route::Rates,
            _ => Route::NotFound,
        };
    }
    Route::NotFound
}

pub fn preflight_response() -> ApiResponse {
    ApiResponse {
        status: 204,
        headers: cors_only(),
        body: None,
    }
}

pub fn home_response() -> ApiResponse {
    let mut headers = vec![("content-type", "text/html; charset=utf-8".to_string())];
    headers.extend(cors_only());
    ApiResponse {
        status: 200,
        headers,
        body: Some(HOME_HTML.to_string()),
    }
}

#[derive(Serialize)]
struct HealthBody<'a> {
    service: &'static str,
    status: &'static str,
    source: &'static str,
    date: Option<&'a str>,
    #[serde(rename = "fetchedAt")]
    fetched_at: Option<&'a str>,
    currencies: usize,
}

pub fn health_response(snap: Option<&Snapshot>) -> ApiResponse {
    let body = HealthBody {
        service: "vela-currency",
        status: if snap.is_some() { "ok" } else { "empty" },
        source: "ecb",
        date: snap.map(|s| s.date.as_str()),
        fetched_at: snap.map(|s| s.fetched_at.as_str()),
        // + 1 for EUR itself, which is implicit in the stored table.
        currencies: snap.map_or(0, |s| s.rates.len() + 1),
    };
    json(&body, 200, Some(("cache-control", "no-store")))
}

/// Frankfurter-compatible latest rates. `query` is the raw query string (no leading `?`);
/// parsing follows URLSearchParams semantics — `+` decodes to space, first occurrence of a
/// duplicated key wins, `base` is not trimmed while each `quotes` entry is.
pub fn rates_response(snap: Option<&Snapshot>, query: &str) -> ApiResponse {
    let Some(snapshot) = snap else {
        return json(
            &ErrBody {
                status: 503,
                message: "rates unavailable".into(),
            },
            503,
            Some(("cache-control", "no-store")),
        );
    };

    // Default base EUR (matches Frankfurter). The wallet always passes ?base=USD.
    let base = query_get(query, "base").unwrap_or_else(|| "EUR".to_string());
    let quotes: Option<Vec<String>> = query_get(query, "quotes").and_then(|s| {
        if s.is_empty() {
            None
        } else {
            Some(
                s.split(',')
                    .map(|q| q.trim().to_string())
                    .filter(|q| !q.is_empty())
                    .collect(),
            )
        }
    });

    match build_rates(snapshot, &base, quotes.as_deref()) {
        Ok(records) => json(&records, 200, Some(("cache-control", RATES_CACHE_CONTROL))),
        Err(err) => json(
            &ErrBody {
                status: 404,
                message: err.to_string(),
            },
            404,
            Some(("cache-control", "no-store")),
        ),
    }
}

pub fn not_found_response() -> ApiResponse {
    json(
        &ErrBody {
            status: 404,
            message: "not found".into(),
        },
        404,
        Some(("cache-control", "no-store")),
    )
}

/// The JSON 500 the worker returns instead of surfacing an opaque platform error page.
/// (Matches the old worker/index.ts catch handler: bare `application/json`, no charset.)
pub fn internal_error_response() -> ApiResponse {
    let mut headers = vec![("content-type", "application/json".to_string())];
    headers.extend(cors_only());
    ApiResponse {
        status: 500,
        headers,
        body: Some(r#"{"status":500,"message":"internal error"}"#.to_string()),
    }
}

#[derive(Serialize)]
struct ErrBody {
    status: u16,
    message: String,
}

fn cors_only() -> Vec<(&'static str, String)> {
    CORS_HEADERS
        .iter()
        .map(|(k, v)| (*k, v.to_string()))
        .collect()
}

fn json<T: Serialize>(body: &T, status: u16, extra: Option<(&'static str, &str)>) -> ApiResponse {
    let mut headers = vec![(
        "content-type",
        "application/json; charset=utf-8".to_string(),
    )];
    headers.extend(cors_only());
    if let Some((k, v)) = extra {
        headers.push((k, v.to_string()));
    }
    ApiResponse {
        status,
        headers,
        body: Some(serde_json::to_string(body).expect("static shapes always serialize")),
    }
}

/// URLSearchParams-equivalent lookup: form-urlencoded decoding, first occurrence wins.
fn query_get(query: &str, key: &str) -> Option<String> {
    form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

const HOME_HTML: &str = concat!(
    r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8">"#,
    r#"<meta name="viewport" content="width=device-width, initial-scale=1">"#,
    r#"<title>vela-currency</title></head>"#,
    r#"<body style="font-family:system-ui,sans-serif;max-width:40rem;margin:3rem auto;padding:0 1rem;line-height:1.6">"#,
    r#"<h1>vela-currency</h1>"#,
    "<p>Latest fiat exchange rates from the European Central Bank \u{2014} Frankfurter&nbsp;v2 compatible.</p>",
    r#"<p><a href="/v2/rates?base=USD">/v2/rates?base=USD</a> &middot; <a href="/health">/health</a></p>"#,
    r#"</body></html>"#
);
