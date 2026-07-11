/**
 * Snapshot refresh + read path.
 *
 * `refreshRates` is the single ingestion function both runtimes' schedulers call.
 * `getSnapshot` is the serving read path: a short per-isolate cache in front of the durable
 * store, with a deduped lazy fill so a cold store (before the first cron run) still serves.
 */

import type { RateStore, Snapshot } from "./config/types.ts";
import { fetchEcbSnapshot } from "./ecb.ts";

/** Fetch fresh ECB rates and persist them to the durable store. Returns the new snapshot. */
export async function refreshRates(
  store: RateStore,
  fetchImpl: typeof fetch = fetch,
): Promise<Snapshot> {
  const snapshot = await fetchEcbSnapshot(fetchImpl);
  await store.write(snapshot);
  return snapshot;
}

// Per-isolate read cache + single-flight guard. On serverless this lives inside ONE isolate
// (a cache, never the source of truth — the durable store is); on the self-hosted Deno
// process it is process-wide. Either way it just spares the store on hot reads.
let cached: { snapshot: Snapshot; at: number } | null = null;
let inFlightFill: Promise<Snapshot | null> | null = null;

const READ_CACHE_MS = 60_000;

/**
 * Read the latest snapshot for serving. Serves a <=60s in-isolate cache, else the durable
 * store, else — if the store is empty (cold start before the first scheduled refresh) —
 * lazily fetches ECB once, deduping concurrent callers so a burst of cold requests triggers
 * a single upstream fetch. Returns null only if the cold fill itself fails.
 */
export async function getSnapshot(
  store: RateStore,
  fetchImpl: typeof fetch = fetch,
  now: number = Date.now(),
): Promise<Snapshot | null> {
  if (cached && now - cached.at < READ_CACHE_MS) return cached.snapshot;

  const stored = await store.read();
  if (stored) {
    cached = { snapshot: stored, at: now };
    return stored;
  }

  if (!inFlightFill) {
    inFlightFill = refreshRates(store, fetchImpl)
      .then((s) => {
        cached = { snapshot: s, at: Date.now() };
        return s;
      })
      .catch(() => null)
      .finally(() => {
        inFlightFill = null;
      });
  }
  return inFlightFill;
}

/** Test hook: drop the in-isolate cache so tests don't leak state between cases. */
export function _resetCache(): void {
  cached = null;
  inFlightFill = null;
}
