/**
 * vela-currency — Deno entrypoint.
 *
 * Serves the API (Deno.serve) and refreshes ECB rates on a schedule (Deno.cron, falling back
 * to setInterval on runtimes without it). Deno KV is the durable snapshot store, so a restart
 * during ECB downtime still serves the last-known rates.
 *
 *   deno task dev     — watch mode
 *   deno task start   — production
 *   deno task test    — tests
 */

import { loadConfig } from "./config.ts";
import { DenoKvStore } from "./store.ts";
import { handleRequest } from "../shared/http.ts";
import { refreshRates } from "../shared/refresh.ts";

const HOUR_MS = 60 * 60 * 1000;

function scheduleRefresh(cron: string, run: () => Promise<void>): void {
  try {
    // Deno.cron: managed by Deno Deploy's scheduler; fired in-process when self-hosted.
    // (Needs --unstable-cron on the Deno CLI.)
    Deno.cron("refresh-ecb", cron, run);
  } catch {
    // Runtime without Deno.cron — fall back to a plain hourly poll so refresh still happens.
    console.warn("[vela-currency] Deno.cron unavailable — falling back to hourly setInterval");
    setInterval(() => void run(), HOUR_MS);
  }
}

async function main(): Promise<void> {
  const config = loadConfig();
  const kv = await Deno.openKv();
  const store = new DenoKvStore(kv);

  const refresh = async () => {
    try {
      const s = await refreshRates(store);
      console.log(`[vela-currency] refreshed ECB rates for ${s.date}`);
    } catch (err) {
      console.error("[vela-currency] refresh failed:", err);
    }
  };

  // Warm the store on boot if empty, so the very first request never 503s.
  try {
    if (!(await store.read())) await refresh();
  } catch (err) {
    console.error("[vela-currency] boot read failed:", err);
  }

  scheduleRefresh(config.refreshCron, refresh);

  Deno.serve(
    { port: config.port, hostname: config.host },
    (req) => handleRequest(req, store),
  );
  console.log(`[vela-currency] listening on ${config.host}:${config.port}`);
}

if (import.meta.main) {
  main().catch((err) => {
    console.error("[vela-currency] fatal startup error:", err);
    Deno.exit(1);
  });
}

export { main };
