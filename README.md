# vela-currency

Latest fiat exchange rates as a tiny, **dual-runtime** service — runs on both **Deno**
(self-hosted / Deno Deploy) and **Cloudflare Workers** from one codebase.

It is a drop-in for the single Frankfurter endpoint the Vela wallet actually uses:

```
GET /v2/rates?base=USD   →   [{ "date": "...", "base": "USD", "quote": "EUR", "rate": 0.8749 }, ...]
```

Data comes from the **European Central Bank** daily reference rates (one plain HTTPS GET,
~30 currencies, covers every major). No database, no multi-provider blending — just fetch,
rebase, cache, serve.

## Why this is small

The upstream Frankfurter is large because it blends 84 institutional sources with
cross-provider consensus and recency-weighting over a rolling window. The wallet only needs
the *latest* USD-based rates, and a single authoritative source (ECB) covers every currency
it lists. That removes the database, the scheduler process, the 84 adapters, consensus,
weighted-average and carry-forward — leaving fetch → rebase → KV blob → serve.

## Architecture

```
        ┌─ CF Cron Trigger ─┐                     ┌───────────────┐
        │   or Deno.cron    │─ refreshRates() ───▶│  ECB daily XML │
        └───────────────────┘                     └───────────────┘
                 │ writes one blob                        │ parse (EUR-based)
                 ▼                                         ▼
        ┌──────────────────┐   read     ┌──────────────────────────────────┐
        │  RateStore (KV)  │◀───────────│  GET /v2/rates?base=USD           │
        │  ecb:latest blob │            │  buildRates() rebases EUR→base    │
        └──────────────────┘            │  → [{date,base,quote,rate}]       │
                                        └──────────────────────────────────┘
```

Layout mirrors `vela-bundler`: a runtime-agnostic `shared/` core + thin per-runtime
entrypoints. The only per-runtime seam is the `RateStore` (dependency-injected).

```
shared/                 # runtime-agnostic — web-standard APIs only
  config/types.ts       #   RateRecord, Snapshot, RateStore interface
  ecb.ts                #   fetch + parse ECB daily XML  → Snapshot (EUR-based)
  rates.ts              #   buildRates(): rebase EUR→any base, Frankfurter v2 shape
  refresh.ts            #   refreshRates() ingest + getSnapshot() cached read/lazy-fill
  http.ts               #   the whole router (both runtimes call this)
  cors.ts
deno/                   # Deno entrypoint
  main.ts               #   Deno.serve + Deno.cron, Deno KV store
  store.ts  config.ts
worker/                 # Cloudflare Worker entrypoint
  index.ts              #   export default { fetch, scheduled }
  store.ts  types.ts    #   CfKvStore (KV binding), Env
tests/                  # Deno unit tests (shared logic)
worker/tests/           # Worker test in real workerd (vitest-pool-workers)
```

## Endpoints

| Route | Description |
|---|---|
| `GET /v2/rates` | Latest rates, default base **EUR** (matches Frankfurter) |
| `GET /v2/rates?base=USD` | Rebased to USD — what the wallet calls |
| `GET /v2/rates?base=USD&quotes=EUR,GBP,JPY` | Filtered to specific quotes |
| `GET /rates` | Alias for `/v2/rates` |
| `GET /health` | `{ service, status, date, currencies }` |
| `GET /` | Human landing page |

Response is a flat JSON array of `{ date, base, quote, rate }`, sorted by quote, including
the base identity row (`quote == base`, `rate == 1`).

## Run — Deno

```bash
deno task dev      # watch mode on :8080 (fetches ECB on boot into Deno KV)
deno task start    # production
deno task test     # unit tests
deno task check    # typecheck
```

Env: `PORT` (8080), `HOST` (0.0.0.0), `REFRESH_CRON` (`0 * * * *`). See `.env.example`.
Self-hosted deploy is a single long-lived process (systemd `ExecStart=deno task start`);
Deno KV persists the snapshot across restarts. On **Deno Deploy**, move the `Deno.cron(...)`
call to module top-level.

## Run — Cloudflare Worker

```bash
npm install
npx wrangler kv namespace create RATES     # paste the id into wrangler.jsonc
npm run dev            # local (miniflare)
npm run typecheck      # tsc (worker + shared)
npm run test:worker    # vitest in real workerd
npm run deploy         # wrangler deploy
```

The cron trigger (`0 * * * *` in `wrangler.jsonc`) invokes `scheduled()` to refresh the KV
blob. Reads are served edge-hot from KV (eventually consistent, ~60s — irrelevant for
daily rates).

## Point the wallet at it

Set the wallet's fiat rates URL (`getFiatRatesURL()` / default `fiatRatesURL`) to
`https://<your-host>/v2/rates?base=USD`. The response shape and `?base=USD` semantics match
Frankfurter v2, so `normalizeRates` and the settings-page health check work unchanged.

## Notes / limits

- **Single source (ECB).** ~30 currencies, EUR-published, rebased on the fly. To widen the
  long tail later, add another source in `shared/` and merge before `store.write` — but the
  wallet does not need it.
- **Freshness.** ECB publishes ~16:00 CET on business days; on weekends/holidays the latest
  business-day rates are served (ECB's own file behavior). Hourly refresh + 1h/`swr` cache.
- **Not implemented** (Frankfurter has them, the wallet does not use them): historical
  `date` / `from` / `to`, `group=week|month`, multi-provider `providers=`, `expand`.
