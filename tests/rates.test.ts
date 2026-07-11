import { assertEquals, assertThrows } from "@std/assert";
import { buildRates, roundRate, UnknownBaseError } from "../shared/rates.ts";
import type { Snapshot } from "../shared/config/types.ts";

const snap: Snapshot = {
  date: "2026-07-10",
  base: "EUR",
  rates: { USD: 1.08, GBP: 0.85, JPY: 172.5 },
  fetchedAt: "2026-07-10T15:00:00.000Z",
};

Deno.test("default EUR base: includes EUR identity, sorted by quote", () => {
  const r = buildRates(snap);
  assertEquals(r.map((x) => x.quote), ["EUR", "GBP", "JPY", "USD"]);
  assertEquals(r.find((x) => x.quote === "EUR")!.rate, 1);
  assertEquals(r.find((x) => x.quote === "USD")!.rate, 1.08);
  assertEquals(r.every((x) => x.base === "EUR"), true);
});

Deno.test("USD base: rebases by dividing through EUR->USD, USD identity = 1", () => {
  const r = buildRates(snap, "USD");
  const byQuote = Object.fromEntries(r.map((x) => [x.quote, x.rate]));
  assertEquals(byQuote.USD, 1);
  assertEquals(byQuote.EUR, roundRate(1 / 1.08));
  assertEquals(byQuote.GBP, roundRate(0.85 / 1.08));
  assertEquals(byQuote.JPY, roundRate(172.5 / 1.08));
  assertEquals(r.every((x) => x.base === "USD"), true);
  assertEquals(r.every((x) => x.date === "2026-07-10"), true);
});

Deno.test("lowercase base is normalized", () => {
  const r = buildRates(snap, "usd");
  assertEquals(r.every((x) => x.base === "USD"), true);
});

Deno.test("quotes filter narrows output; base kept only if requested", () => {
  assertEquals(buildRates(snap, "USD", ["EUR", "GBP"]).map((x) => x.quote), ["EUR", "GBP"]);
  // base USD not in the quotes list -> no identity row
  assertEquals(buildRates(snap, "USD", ["EUR"]).map((x) => x.quote), ["EUR"]);
});

Deno.test("unknown base throws UnknownBaseError", () => {
  assertThrows(() => buildRates(snap, "XXX"), UnknownBaseError);
});
