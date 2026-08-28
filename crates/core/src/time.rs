//! Timestamp formatting shared by both runtimes: `fetchedAt` must look exactly like JS
//! `new Date().toISOString()` — millisecond precision, `Z` suffix. Each runtime supplies
//! its own clock (SystemTime / JS Date), core only formats.

use chrono::DateTime;

/// Milliseconds since the Unix epoch → `2026-08-28T12:34:56.789Z`.
pub fn iso_from_millis(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
        .unwrap_or_else(|| "1970-01-01T00:00:00.000Z".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_like_js_to_iso_string() {
        assert_eq!(
            iso_from_millis(1_783_699_200_123),
            "2026-07-10T16:00:00.123Z"
        );
        assert_eq!(iso_from_millis(0), "1970-01-01T00:00:00.000Z");
    }
}
