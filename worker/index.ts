/**
 * Cloudflare Worker entrypoint — fetch (serve) + scheduled (refresh from ECB).
 *
 * No Durable Object: the API is stateless and served from a single KV blob. The scheduled
 * handler is driven by the cron trigger in wrangler.jsonc.
 */

import type { Env } from "./types.ts";
import { CfKvStore } from "./store.ts";
import { handleRequest } from "../shared/http.ts";
import { refreshRates } from "../shared/refresh.ts";
import { CORS_HEADERS } from "../shared/cors.ts";

export default {
  async fetch(request: Request, env: Env, _ctx: ExecutionContext): Promise<Response> {
    // A throw here would surface as an opaque CF 1101 page — return a JSON 500 instead.
    try {
      return await handleRequest(request, new CfKvStore(env.RATES));
    } catch (err) {
      console.error("[worker] fetch error:", err);
      return new Response(
        JSON.stringify({ status: 500, message: "internal error" }),
        { status: 500, headers: { "content-type": "application/json", ...CORS_HEADERS } },
      );
    }
  },

  async scheduled(_event: ScheduledEvent, env: Env, ctx: ExecutionContext): Promise<void> {
    // Keep the invocation alive until ECB is fetched and the KV blob is written.
    ctx.waitUntil(
      refreshRates(new CfKvStore(env.RATES))
        .then((s) => console.log(`[worker] refreshed ECB rates for ${s.date}`))
        .catch((err) => console.error("[worker] refresh failed:", err)),
    );
  },
};
