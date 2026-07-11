import { createExecutionContext, env, waitOnExecutionContext } from "cloudflare:test";
import { describe, expect, it } from "vitest";
import worker from "../index.ts";

// Bindings (RATES KV) come from wrangler.jsonc via @cloudflare/vitest-pool-workers.
// deno-lint-ignore no-explicit-any
const testEnv = env as any;

describe("vela-currency worker", () => {
  it("serves the landing page", async () => {
    const ctx = createExecutionContext();
    const res = await worker.fetch(new Request("https://x/"), testEnv, ctx);
    await waitOnExecutionContext(ctx);
    expect(res.status).toBe(200);
    expect(res.headers.get("content-type")).toContain("text/html");
  });

  it("reports health (empty store on a fresh test KV)", async () => {
    const ctx = createExecutionContext();
    const res = await worker.fetch(new Request("https://x/health"), testEnv, ctx);
    await waitOnExecutionContext(ctx);
    expect(res.status).toBe(200);
    const body = await res.json() as { service: string; status: string };
    expect(body.service).toBe("vela-currency");
    expect(["ok", "empty"]).toContain(body.status);
  });

  it("handles CORS preflight", async () => {
    const ctx = createExecutionContext();
    const res = await worker.fetch(
      new Request("https://x/v2/rates", { method: "OPTIONS" }),
      testEnv,
      ctx,
    );
    await waitOnExecutionContext(ctx);
    expect(res.status).toBe(204);
    expect(res.headers.get("access-control-allow-origin")).toBe("*");
  });
});
