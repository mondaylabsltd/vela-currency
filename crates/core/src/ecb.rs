//! European Central Bank — euro foreign-exchange reference rates (daily file).
//!
//! One plain HTTPS GET of a small, rigidly-flat XML document. Values are EUR-based:
//! `1 EUR = <rate> units of <currency>`. ECB publishes ~16:00 CET on TARGET business days;
//! the endpoint always returns the most recent published day, so there is no carry-forward
//! for us to do — "latest" is whatever ECB last published.
//!
//! Fetching is per-runtime (reqwest / worker Fetch); parsing lives here.

use crate::types::Snapshot;
use regex::Regex;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::OnceLock;

pub const ECB_DAILY_URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
pub const ECB_USER_AGENT: &str = "vela-currency/1.0";

#[derive(Debug)]
pub struct EcbParseError(pub String);

impl fmt::Display for EcbParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for EcbParseError {}

/// Parse the ECB daily XML. The document is rigidly flat:
///
/// ```xml
/// <Cube time='2026-07-10'>
///   <Cube currency='USD' rate='1.0823'/>
///   <Cube currency='JPY' rate='172.51'/>
/// </Cube>
/// ```
///
/// A tolerant regex (single OR double quotes) keeps this dependency-light and identical to
/// the TS implementation. Pure function — takes `fetched_at` so it is deterministic.
pub fn parse_ecb_xml(xml: &str, fetched_at: &str) -> Result<Snapshot, EcbParseError> {
    static DATE_RE: OnceLock<Regex> = OnceLock::new();
    static RATE_RE: OnceLock<Regex> = OnceLock::new();
    let date_re =
        DATE_RE.get_or_init(|| Regex::new(r#"time=['"](\d{4}-\d{2}-\d{2})['"]"#).unwrap());
    let rate_re = RATE_RE.get_or_init(|| {
        Regex::new(r#"currency=['"]([A-Za-z]{3})['"]\s+rate=['"]([0-9]*\.?[0-9]+)['"]"#).unwrap()
    });

    let date = date_re
        .captures(xml)
        .map(|c| c[1].to_string())
        .ok_or_else(|| EcbParseError("ECB XML: no reference date found".into()))?;

    let mut rates: BTreeMap<String, f64> = BTreeMap::new();
    for cap in rate_re.captures_iter(xml) {
        let code = cap[1].to_uppercase();
        if let Ok(rate) = cap[2].parse::<f64>() {
            if rate.is_finite() && rate > 0.0 {
                rates.insert(code, rate);
            }
        }
    }
    if rates.is_empty() {
        return Err(EcbParseError("ECB XML: no rates parsed".into()));
    }

    Ok(Snapshot {
        date,
        base: "EUR".into(),
        rates,
        fetched_at: fetched_at.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real ECB daily shape (single-quoted attributes, gesmes envelope).
    const FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gesmes:Envelope xmlns:gesmes="http://www.gesmes.org/xml/2002-08-01" xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
 <gesmes:subject>Reference rates</gesmes:subject>
 <gesmes:Sender><gesmes:name>European Central Bank</gesmes:name></gesmes:Sender>
 <Cube>
  <Cube time='2026-07-10'>
   <Cube currency='USD' rate='1.0823'/>
   <Cube currency='JPY' rate='172.51'/>
   <Cube currency='GBP' rate='0.8471'/>
  </Cube>
 </Cube>
</gesmes:Envelope>"#;

    #[test]
    fn parses_date_and_rates() {
        let snap = parse_ecb_xml(FIXTURE, "2026-07-10T16:00:00.000Z").unwrap();
        assert_eq!(snap.date, "2026-07-10");
        assert_eq!(snap.base, "EUR");
        assert_eq!(snap.rates["USD"], 1.0823);
        assert_eq!(snap.rates["JPY"], 172.51);
        assert_eq!(snap.rates["GBP"], 0.8471);
        assert_eq!(snap.rates.len(), 3);
        assert_eq!(snap.fetched_at, "2026-07-10T16:00:00.000Z");
    }

    #[test]
    fn tolerates_double_quoted_attributes() {
        let snap = parse_ecb_xml(
            r#"<Cube time="2026-01-02"><Cube currency="USD" rate="1.05"/></Cube>"#,
            "t",
        )
        .unwrap();
        assert_eq!(snap.date, "2026-01-02");
        assert_eq!(snap.rates["USD"], 1.05);
    }

    #[test]
    fn errors_without_reference_date() {
        let err = parse_ecb_xml("<nope/>", "t").unwrap_err();
        assert!(err.0.contains("reference date"));
    }

    #[test]
    fn errors_without_rates() {
        let err = parse_ecb_xml("<Cube time='2026-01-02'></Cube>", "t").unwrap_err();
        assert!(err.0.contains("no rates"));
    }
}
