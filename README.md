# vela-currency

[![docker](https://github.com/mondaylabsltd/vela-currency/actions/workflows/docker.yml/badge.svg)](https://github.com/mondaylabsltd/vela-currency/actions/workflows/docker.yml)

Latest fiat exchange rates as a tiny **Rust** service with two deployment targets from one
codebase: a **self-hosted server** (docker compose) and a **Cloudflare Worker** (wasm32).

It is a drop-in for the single Frankfurter endpoint the Vela wallet actually uses:

```
GET /v2/rates?base=USD   →   [{ "date": "...", "base": "USD", "quote": "EUR", "rate": 0.8749 }, ...]
```

Data comes from the **European Central Bank** daily reference rates (one plain HTTPS GET,
~30 currencies, covers every major). No database, no multi-provider blending — just fetch,
rebase, cache, serve.

> Rewritten from the original dual-runtime TypeScript (Deno + Workers) implementation — see
> git history. The HTTP contract is byte-for-byte identical (verified by a golden test
> generated from the TS version), and the Worker keeps the same KV namespace, binding and
> key, so the live blob carries over untouched.

## Why this is small

The upstream Frankfurter is large because it blends 84 institutional sources with
cross-provider consensus and recency-weighting over a rolling window. The wallet only needs
the *latest* USD-based rates, and a single authoritative source (ECB) covers every currency
it lists. That removes the database, the scheduler process, the 84 adapters, consensus,
weighted-average and carry-forward — leaving fetch → rebase → blob → serve.

## Architecture

```
        ┌─ CF Cron Trigger ──┐                    ┌───────────────┐
        │  or in-process cron │─ refresh_rates ──▶│  ECB daily XML │
        └────────────────────┘                    └───────────────┘
                 │ writes one blob                        │ parse (EUR-based)
                 ▼                                         ▼
        ┌──────────────────────┐   read   ┌──────────────────────────────────┐
        │ snapshot store        │◀────────│  GET /v2/rates?base=USD           │
        │ (KV blob / JSON file) │         │  build_rates() rebases EUR→base   │
        └──────────────────────┘          │  → [{date,base,quote,rate}]       │
                                          └──────────────────────────────────┘
```

Cargo workspace: a runtime-agnostic core + thin per-runtime entrypoints. The only
per-runtime seams are storage, scheduling and transport.

```
crates/core/            # runtime-agnostic (also compiles to wasm32)
  src/types.rs          #   RateRecord, Snapshot (JSON shapes = the API contract)
  src/ecb.rs            #   parse ECB daily XML → Snapshot (EUR-based)
  src/rates.rs          #   build_rates(): rebase EUR→any base, Frankfurter v2 shape
  src/api.rs            #   the whole HTTP contract: routes, bodies, headers, CORS
  tests/golden.rs       #   byte-for-byte parity with the original TS implementation
crates/server/          # self-hosted binary (axum + tokio)
  src/main.rs           #   serve + in-process cron refresh + lazy cold fill
  src/store.rs          #   JSON file store (docker volume), atomic writes
  src/config.rs         #   PORT / HOST / REFRESH_CRON / SNAPSHOT_PATH
crates/worker/          # Cloudflare Worker (wasm32 via workers-rs)
  src/lib.rs            #   fetch + scheduled events, KV binding "RATES"
```

## Endpoints

| Route | Description |
|---|---|
| `GET /v2/rates` | Latest rates, default base **EUR** (matches Frankfurter) |
| `GET /v2/rates?base=USD` | Rebased to USD — what the wallet calls |
| `GET /v2/rates?base=USD&quotes=EUR,GBP,JPY` | Filtered to specific quotes |
| `GET /rates` | Alias for `/v2/rates` |
| `GET /health` | `{ service, status, source, date, fetchedAt, currencies }` |
| `GET /` | Human landing page |

Response is a flat JSON array of `{ date, base, quote, rate }`, sorted by quote, including
the base identity row (`quote == base`, `rate == 1`). Rates are rounded to 6 significant
figures. 1h cache with a long `stale-while-revalidate`.

## Run — self-hosted

Both options need only Docker on the server — no Rust, no Node (Option B compiles inside
the build container).

**Option A — prebuilt image** (nothing to clone; multi-arch amd64 + arm64, published to
[ghcr](https://github.com/mondaylabsltd/vela-currency/pkgs/container/vela-currency) by CI
on every push to main):

```yaml
# docker-compose.yml on your server
services:
  vela-currency:
    image: ghcr.io/mondaylabsltd/vela-currency:latest
    restart: unless-stopped
    ports: ["8080:8080"]
    volumes: [rates-data:/data]
volumes:
  rates-data:
```

```bash
docker compose up -d
curl "localhost:8080/v2/rates?base=USD"
# [{"date":"2026-08-27","base":"USD","quote":"AUD","rate":1.39081}, ...]
```

**Option B — build from source** (clone this repo, then use its `docker-compose.yml`):

```bash
docker compose up -d --build
```

Either way the snapshot persists in the `rates-data` volume, so a restart during ECB
downtime still serves the last-known rates. Env (see `.env.example`): `PORT` (8080),
`HOST` (0.0.0.0), `REFRESH_CRON` (`0 * * * *`), `SNAPSHOT_PATH` (`/data/snapshot.json`).
To serve the wallet over HTTPS, put any TLS proxy in front (Caddy, Nginx, Cloudflare
Tunnel) pointing at port 8080.

Without docker:

```bash
cargo run --release -p vela-currency-server   # listens on :8080, fetches ECB on boot
cargo test                                    # all tests incl. the TS-parity golden suite
```

## Run — Cloudflare Worker

Needs Node.js (for wrangler), a Cloudflare account, and the Rust toolchain with the wasm
target (`rustup target add wasm32-unknown-unknown`).

```bash
npx wrangler login   # once: connect wrangler to your Cloudflare account
npx wrangler dev     # local (miniflare; builds the wasm via worker-build)
npx wrangler deploy
```

No config edits needed: the `RATES` KV binding carries no namespace id, so wrangler's
automatic provisioning creates and links a namespace on your first deploy (and an
already-deployed Worker keeps its existing namespace on later deploys). `worker-build` is
auto-installed by the build command in `wrangler.jsonc`.

Git-connected deploys ([Workers Builds](https://developers.cloudflare.com/workers/ci-cd/builds/))
also work out of the box: the build command bootstraps the Rust toolchain itself, since
Cloudflare's build image ships none. The cron trigger
(`0 * * * *`) invokes `scheduled()` to refresh the KV blob. Reads are served edge-hot from
KV (eventually consistent, ~60s — irrelevant for daily rates).

## Point the wallet at it

Set the wallet's fiat rates URL (`getFiatRatesURL()` / default `fiatRatesURL`) to
`https://<your-host>/v2/rates?base=USD`. The response shape and `?base=USD` semantics match
Frankfurter v2, so `normalizeRates` and the settings-page health check work unchanged.

## Notes / limits

- **Single source (ECB).** ~30 currencies, EUR-published, rebased on the fly. To widen the
  long tail later, add another source in `crates/core/` and merge before the store write —
  but the wallet does not need it.
- **Freshness.** ECB publishes ~16:00 CET on business days; on weekends/holidays the latest
  business-day rates are served (ECB's own file behavior). Hourly refresh + 1h/`swr` cache.
- **Not implemented** (Frankfurter has them, the wallet does not use them): historical
  `date` / `from` / `to`, `group=week|month`, multi-provider `providers=`, `expand`.
