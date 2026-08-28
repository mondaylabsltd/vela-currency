//! Request-time rate shaping — rebase the EUR-based snapshot to any requested base and
//! express it in Frankfurter v2's array form. Pure functions, no I/O.

use crate::types::{RateRecord, Snapshot};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Returned when `?base=` names a currency ECB does not publish. The message text is part
/// of the API contract (`{"status":404,"message":"unknown base currency: XXX"}`).
#[derive(Debug)]
pub struct UnknownBaseError(pub String);

impl fmt::Display for UnknownBaseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown base currency: {}", self.0)
    }
}
impl std::error::Error for UnknownBaseError {}

/// Round to Frankfurter's output feel — 6 significant figures, trailing zeros dropped.
/// (`format!("{:.5e}")` rounds the exact binary value to 6 significant decimal digits,
/// matching JS `Number(rate.toPrecision(6))`.)
pub fn round_rate(rate: f64) -> f64 {
    format!("{rate:.5e}").parse().unwrap_or(rate)
}

/// Rebase the EUR-based snapshot to `base` and shape it into Frankfurter v2's array form.
///
/// The stored table is EUR-based (`eur[q]` = units of q per 1 EUR, plus EUR = 1). To express
/// rates in base B we divide every EUR-based quote by the EUR-based value of B. The B->B row
/// falls out naturally as 1.0 (the identity row Frankfurter synthesizes). Default base is
/// EUR, matching Frankfurter.
///
/// `quotes` optionally narrows the output (an empty list means no filter, matching the TS
/// behavior); the base is included only when it is among the requested quotes. Output is
/// sorted by quote — currency codes are uppercase ASCII, so BTreeMap order is that sort.
pub fn build_rates(
    snapshot: &Snapshot,
    base: &str,
    quotes: Option<&[String]>,
) -> Result<Vec<RateRecord>, UnknownBaseError> {
    let b = base.to_uppercase();

    // Full EUR-based table including EUR itself (= 1 by definition).
    let mut eur: BTreeMap<&str, f64> = BTreeMap::new();
    eur.insert("EUR", 1.0);
    for (code, value) in &snapshot.rates {
        eur.insert(code, *value);
    }

    let divisor = *eur
        .get(b.as_str())
        .ok_or_else(|| UnknownBaseError(b.clone()))?;

    let want: Option<BTreeSet<String>> = match quotes {
        Some(qs) if !qs.is_empty() => Some(qs.iter().map(|q| q.to_uppercase()).collect()),
        _ => None,
    };

    let mut records = Vec::with_capacity(eur.len());
    for (quote, value) in &eur {
        if let Some(w) = &want {
            if !w.contains(*quote) {
                continue;
            }
        }
        records.push(RateRecord {
            date: snapshot.date.clone(),
            base: b.clone(),
            quote: (*quote).to_string(),
            rate: round_rate(value / divisor),
        });
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> Snapshot {
        Snapshot {
            date: "2026-07-10".into(),
            base: "EUR".into(),
            rates: [("USD", 1.08), ("GBP", 0.85), ("JPY", 172.5)]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
            fetched_at: "2026-07-10T15:00:00.000Z".into(),
        }
    }

    fn quote_of(r: &[RateRecord], q: &str) -> f64 {
        r.iter().find(|x| x.quote == q).unwrap().rate
    }

    #[test]
    fn default_eur_base_includes_identity_sorted() {
        let r = build_rates(&snap(), "EUR", None).unwrap();
        let quotes: Vec<&str> = r.iter().map(|x| x.quote.as_str()).collect();
        assert_eq!(quotes, ["EUR", "GBP", "JPY", "USD"]);
        assert_eq!(quote_of(&r, "EUR"), 1.0);
        assert_eq!(quote_of(&r, "USD"), 1.08);
        assert!(r.iter().all(|x| x.base == "EUR"));
    }

    #[test]
    fn usd_base_rebases_by_dividing() {
        let r = build_rates(&snap(), "USD", None).unwrap();
        assert_eq!(quote_of(&r, "USD"), 1.0);
        assert_eq!(quote_of(&r, "EUR"), round_rate(1.0 / 1.08));
        assert_eq!(quote_of(&r, "GBP"), round_rate(0.85 / 1.08));
        assert_eq!(quote_of(&r, "JPY"), round_rate(172.5 / 1.08));
        assert!(r.iter().all(|x| x.base == "USD" && x.date == "2026-07-10"));
    }

    #[test]
    fn lowercase_base_is_normalized() {
        let r = build_rates(&snap(), "usd", None).unwrap();
        assert!(r.iter().all(|x| x.base == "USD"));
    }

    #[test]
    fn quotes_filter_narrows_output() {
        let f = |qs: &[&str]| {
            let owned: Vec<String> = qs.iter().map(|s| s.to_string()).collect();
            build_rates(&snap(), "USD", Some(&owned))
                .unwrap()
                .iter()
                .map(|x| x.quote.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(f(&["EUR", "GBP"]), ["EUR", "GBP"]);
        // base USD not in the quotes list -> no identity row
        assert_eq!(f(&["EUR"]), ["EUR"]);
    }

    #[test]
    fn unknown_base_errors_with_contract_message() {
        let err = build_rates(&snap(), "XXX", None).unwrap_err();
        assert_eq!(err.to_string(), "unknown base currency: XXX");
    }

    #[test]
    fn round_rate_matches_js_to_precision_6() {
        assert_eq!(round_rate(1.0), 1.0);
        assert_eq!(round_rate(1.0823), 1.0823);
        assert_eq!(round_rate(172.5 / 1.08), 159.722);
        assert_eq!(round_rate(1.0 / 1.0823), 0.923958);
        assert_eq!(round_rate(1.9558 / 1.0823), 1.80708);
    }
}
