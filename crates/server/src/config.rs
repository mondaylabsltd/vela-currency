//! Environment configuration with fail-fast parsing (mirrors the old deno/config.ts).

use std::env;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub port: u16,
    pub host: String,
    /// 5-field cron for the ECB refresh.
    pub refresh_cron: String,
    /// Where the snapshot JSON blob lives (a docker volume in production).
    pub snapshot_path: String,
}

fn env_str(key: &str, default: &str) -> String {
    match env::var(key) {
        Ok(v) if !v.trim().is_empty() => v,
        _ => default.to_string(),
    }
}

fn env_port(key: &str, default: u16) -> Result<u16, String> {
    let raw = match env::var(key) {
        Ok(v) if !v.trim().is_empty() => v,
        _ => return Ok(default),
    };
    let n: i64 = raw
        .trim()
        .parse()
        .map_err(|_| format!("{key}=\"{raw}\" must be an integer"))?;
    if !(1..=65535).contains(&n) {
        return Err(format!("{key}={n} out of range [1, 65535]"));
    }
    Ok(n as u16)
}

pub fn load_config() -> Result<AppConfig, String> {
    Ok(AppConfig {
        port: env_port("PORT", 8080)?,
        host: env_str("HOST", "0.0.0.0"),
        // ECB publishes ~16:00 CET on business days; hourly refresh is cheap (one GET/hour)
        // and robust to late/irregular publishes. Override via REFRESH_CRON.
        refresh_cron: env_str("REFRESH_CRON", "0 * * * *"),
        snapshot_path: env_str("SNAPSHOT_PATH", "data/snapshot.json"),
    })
}
