//! vela-currency core — everything runtime-agnostic, mirroring the layout the TS version
//! kept in `shared/`: ECB parse, EUR→base rebase, and the complete HTTP contract (routes,
//! bodies, headers). The per-runtime crates (server = axum, worker = Cloudflare WASM) only
//! wire transport, storage and scheduling around this.

pub mod api;
pub mod ecb;
pub mod rates;
pub mod time;
pub mod types;

pub use api::{route, ApiResponse, Route};
pub use ecb::{parse_ecb_xml, ECB_DAILY_URL, ECB_USER_AGENT};
pub use rates::{build_rates, round_rate, UnknownBaseError};
pub use types::{RateRecord, Snapshot};
