/**
 * Cloudflare Worker RateStore — backed by a KV binding. One blob, one key. KV is
 * read-heavy / write-rare and edge-cached (~60s), the ideal fit for a daily snapshot.
 */

import type { RateStore, Snapshot } from "../shared/config/types.ts";

const KEY = "ecb:latest";

export class CfKvStore implements RateStore {
  constructor(
    private readonly kv: KVNamespace,
    private readonly key: string = KEY,
  ) {}

  async read(): Promise<Snapshot | null> {
    return await this.kv.get<Snapshot>(this.key, "json");
  }

  async write(snapshot: Snapshot): Promise<void> {
    await this.kv.put(this.key, JSON.stringify(snapshot));
  }
}
