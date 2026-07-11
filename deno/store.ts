/**
 * Deno RateStore — backed by Deno KV (a local SQLite file when self-hosted, managed and
 * globally replicated on Deno Deploy). One blob under a single key. The snapshot is a few
 * KB, well under Deno KV's 64 KiB per-value limit.
 */

import type { RateStore, Snapshot } from "../shared/config/types.ts";

const KEY: Deno.KvKey = ["ecb", "latest"];

export class DenoKvStore implements RateStore {
  constructor(
    private readonly kv: Deno.Kv,
    private readonly key: Deno.KvKey = KEY,
  ) {}

  async read(): Promise<Snapshot | null> {
    const entry = await this.kv.get<Snapshot>(this.key);
    return entry.value;
  }

  async write(snapshot: Snapshot): Promise<void> {
    await this.kv.set(this.key, snapshot);
  }
}
