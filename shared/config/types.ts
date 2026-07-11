/**
 * vela-currency — shared types.
 *
 * Types and interfaces only, no runtime environment access (mirrors vela-bundler's
 * shared/config/types.ts convention). Runtime-specific wiring lives in deno/ and worker/.
 */

/**
 * One rate row, matching Frankfurter v2's normalized shape: an array of
 * `{ date, base, quote, rate }`. `rate` is units of `quote` per 1 `base`.
 */
export interface RateRecord {
  readonly date: string; // ECB reference date, YYYY-MM-DD
  readonly base: string; // requested base (uppercase ISO 4217)
  readonly quote: string; // quote currency (uppercase ISO 4217)
  readonly rate: number; // units of `quote` per 1 `base`
}

/**
 * The persisted upstream snapshot — ECB's daily euro reference rates, stored VERBATIM in
 * ECB's native base (EUR). Rebasing to any `?base=` is a pure request-time transform
 * (see shared/rates.ts), so the stored blob is never pre-rebased.
 */
export interface Snapshot {
  readonly date: string; // ECB reference date (YYYY-MM-DD)
  readonly base: "EUR"; // ECB publishes EUR-based
  readonly rates: Readonly<Record<string, number>>; // EUR-based; excludes EUR itself (implicitly 1)
  readonly fetchedAt: string; // ISO 8601 fetch time (provenance / debugging)
}

/**
 * Durable snapshot store — the single seam that differs per runtime: a Cloudflare KV
 * binding on Workers, Deno KV on Deno. Shared HTTP + refresh code only ever sees this
 * interface (the same dependency-injection seam vela-bundler uses for ChainRegistryLike).
 */
export interface RateStore {
  read(): Promise<Snapshot | null>;
  write(snapshot: Snapshot): Promise<void>;
}
