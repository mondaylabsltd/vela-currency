/**
 * The whole API, written once. Both runtimes hand it a Request and a RateStore; the
 * per-runtime entrypoints (deno/main.ts, worker/index.ts) only wire transport + storage.
 *
 * Routes:
 *   GET /v2/rates[?base=USD&quotes=USD,GBP]  — Frankfurter-v2-compatible latest rates array
 *   GET /rates                               — alias for /v2/rates
 *   GET /health                              — ops liveness + snapshot freshness
 *   GET /                                    — human landing page
 */

import type { RateStore } from "./config/types.ts";
import { CORS_HEADERS } from "./cors.ts";
import { buildRates, UnknownBaseError } from "./rates.ts";
import { getSnapshot } from "./refresh.ts";

// Rates change once/day; a 1h cache with long stale-while-revalidate keeps the CDN and the
// wallet's own 6h cache well fed while surviving upstream hiccups.
const RATES_CACHE_CONTROL =
  "public, max-age=3600, stale-while-revalidate=86400, stale-if-error=86400";

export async function handleRequest(
  req: Request,
  store: RateStore,
  fetchImpl: typeof fetch = fetch,
): Promise<Response> {
  const url = new URL(req.url);

  if (req.method === "OPTIONS") {
    return new Response(null, { status: 204, headers: CORS_HEADERS });
  }

  if (url.pathname === "/" && req.method === "GET") {
    return new Response(HOME_HTML, {
      headers: { "content-type": "text/html; charset=utf-8", ...CORS_HEADERS },
    });
  }

  if (url.pathname === "/health" && req.method === "GET") {
    const snap = await store.read();
    return json(
      {
        service: "vela-currency",
        status: snap ? "ok" : "empty",
        source: "ecb",
        date: snap?.date ?? null,
        fetchedAt: snap?.fetchedAt ?? null,
        // + 1 for EUR itself, which is implicit in the stored table.
        currencies: snap ? Object.keys(snap.rates).length + 1 : 0,
      },
      200,
      { "cache-control": "no-store" },
    );
  }

  // Frankfurter-compatible latest rates.
  if ((url.pathname === "/v2/rates" || url.pathname === "/rates") && req.method === "GET") {
    const snapshot = await getSnapshot(store, fetchImpl);
    if (!snapshot) {
      return json({ status: 503, message: "rates unavailable" }, 503, {
        "cache-control": "no-store",
      });
    }

    // Default base EUR (matches Frankfurter). The wallet always passes ?base=USD.
    const base = url.searchParams.get("base") ?? "EUR";
    const quotesParam = url.searchParams.get("quotes");
    const quotes = quotesParam
      ? quotesParam.split(",").map((q) => q.trim()).filter(Boolean)
      : undefined;

    try {
      const records = buildRates(snapshot, base, quotes);
      return json(records, 200, { "cache-control": RATES_CACHE_CONTROL });
    } catch (err) {
      if (err instanceof UnknownBaseError) {
        return json({ status: 404, message: err.message }, 404, {
          "cache-control": "no-store",
        });
      }
      throw err;
    }
  }

  return json({ status: 404, message: "not found" }, 404, {
    "cache-control": "no-store",
  });
}

function json(
  body: unknown,
  status = 200,
  extra: Record<string, string> = {},
): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "content-type": "application/json; charset=utf-8",
      ...CORS_HEADERS,
      ...extra,
    },
  });
}

const HOME_HTML =
  `<!DOCTYPE html><html lang="en"><head><meta charset="utf-8">` +
  `<meta name="viewport" content="width=device-width, initial-scale=1">` +
  `<title>vela-currency</title></head>` +
  `<body style="font-family:system-ui,sans-serif;max-width:40rem;margin:3rem auto;padding:0 1rem;line-height:1.6">` +
  `<h1>vela-currency</h1>` +
  `<p>Latest fiat exchange rates from the European Central Bank — Frankfurter&nbsp;v2 compatible.</p>` +
  `<p><a href="/v2/rates?base=USD">/v2/rates?base=USD</a> &middot; <a href="/health">/health</a></p>` +
  `</body></html>`;
