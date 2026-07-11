/**
 * Deno-specific configuration loader. Reads Deno.env with fail-fast numeric parsing
 * (mirrors vela-bundler's deno/config.ts). Shared code only ever sees the finished AppConfig.
 */

export interface AppConfig {
  readonly port: number;
  readonly host: string;
  /** 5-field cron for the ECB refresh. */
  readonly refreshCron: string;
}

function envInt(key: string, def: number, min = 1, max = 65535): number {
  const raw = Deno.env.get(key);
  if (raw === undefined || raw.trim() === "") return def;
  const n = Number(raw); // Number() rejects trailing garbage that parseInt truncates
  if (!Number.isInteger(n)) throw new Error(`${key}="${raw}" must be an integer`);
  if (n < min || n > max) throw new Error(`${key}=${n} out of range [${min}, ${max}]`);
  return n;
}

export function loadConfig(): AppConfig {
  return {
    port: envInt("PORT", 8080),
    host: Deno.env.get("HOST") ?? "0.0.0.0",
    // ECB publishes ~16:00 CET on business days; hourly refresh is cheap (one GET/hour) and
    // robust to late/irregular publishes. Override via REFRESH_CRON.
    refreshCron: Deno.env.get("REFRESH_CRON") ?? "0 * * * *",
  };
}
