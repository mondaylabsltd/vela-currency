/**
 * Request-time rate shaping — rebase the EUR-based snapshot to any requested base and
 * express it in Frankfurter v2's array form. Pure functions, no I/O.
 */

import type { RateRecord, Snapshot } from "./config/types.ts";

/** Thrown when `?base=` names a currency ECB does not publish. */
export class UnknownBaseError extends Error {
  constructor(base: string) {
    super(`unknown base currency: ${base}`);
    this.name = "UnknownBaseError";
  }
}

/** Round to Frankfurter's output feel — 6 significant figures, trailing zeros dropped. */
export function roundRate(rate: number): number {
  return Number(rate.toPrecision(6));
}

/**
 * Rebase the EUR-based snapshot to `base` and shape it into Frankfurter v2's array form.
 *
 * The stored table is EUR-based (`eur[q]` = units of q per 1 EUR, plus EUR = 1). To express
 * rates in base B we divide every EUR-based quote by the EUR-based value of B. The B->B row
 * falls out naturally as 1.0 (the identity row Frankfurter synthesizes). Default base is
 * EUR, matching Frankfurter (which returns EUR-based when no `base` is given).
 *
 * `quotes` optionally narrows the output; the base is included only when it is among the
 * requested quotes (again matching Frankfurter). Output is sorted by quote.
 */
export function buildRates(
  snapshot: Snapshot,
  base = "EUR",
  quotes?: readonly string[],
): RateRecord[] {
  const b = base.toUpperCase();

  // Full EUR-based table including EUR itself (= 1 by definition).
  const eur: Record<string, number> = { EUR: 1, ...snapshot.rates };

  const divisor = eur[b];
  if (divisor === undefined) throw new UnknownBaseError(b);

  const want = quotes && quotes.length
    ? new Set(quotes.map((q) => q.toUpperCase()))
    : null;

  const records: RateRecord[] = [];
  for (const [quote, value] of Object.entries(eur)) {
    if (want && !want.has(quote)) continue;
    records.push({
      date: snapshot.date,
      base: b,
      quote,
      rate: roundRate(value / divisor),
    });
  }
  records.sort((x, y) => (x.quote < y.quote ? -1 : x.quote > y.quote ? 1 : 0));
  return records;
}
