/**
 * Cloudflare Worker environment bindings — declared in wrangler.jsonc, seen only by the
 * worker/ entrypoint. Shared code never touches this.
 */
export interface Env {
  /** KV namespace holding the single ECB snapshot blob. */
  RATES: KVNamespace;
}
