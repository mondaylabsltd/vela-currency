//! Shared data shapes. JSON field names and order are part of the public contract
//! (Frankfurter v2 compatibility) — struct declaration order is serialization order.

use serde::ser::Serializer;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One rate row, matching Frankfurter v2's normalized shape. `rate` is units of `quote`
/// per 1 `base`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RateRecord {
    pub date: String,
    pub base: String,
    pub quote: String,
    #[serde(serialize_with = "serialize_js_number")]
    pub rate: f64,
}

/// The persisted upstream snapshot — ECB's daily euro reference rates, stored VERBATIM in
/// ECB's native base (EUR; the EUR row itself is implicit). The JSON shape matches what the
/// TS version wrote, so an existing KV blob / file is read seamlessly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub date: String,
    pub base: String, // always "EUR"
    pub rates: BTreeMap<String, f64>,
    #[serde(rename = "fetchedAt")]
    pub fetched_at: String,
}

/// Serialize a float the way JS `JSON.stringify` does: integral values without a decimal
/// point (`1`, not `1.0`). Non-integral doubles already match — both serde_json and JS emit
/// the shortest round-trip decimal.
fn serialize_js_number<S: Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.fract() == 0.0 && v.abs() < 9e15 {
        s.serialize_i64(*v as i64)
    } else {
        s.serialize_f64(*v)
    }
}
