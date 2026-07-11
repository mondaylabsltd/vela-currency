/**
 * European Central Bank — euro foreign-exchange reference rates (daily file).
 *
 * One plain HTTPS GET of a small, rigidly-flat XML document — 100% portable to edge
 * `fetch()` (no raw sockets, no legacy TLS, no XML/DOM library). Values are EUR-based:
 * `1 EUR = <rate> units of <currency>`. ECB publishes ~16:00 CET on TARGET business days;
 * the endpoint always returns the most recent published day, so there is no carry-forward
 * for us to do — "latest" is whatever ECB last published.
 */

import type { Snapshot } from "./config/types.ts";

export const ECB_DAILY_URL =
  "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";

/** Fetch and parse ECB's latest daily reference rates into a Snapshot. */
export async function fetchEcbSnapshot(
  fetchImpl: typeof fetch = fetch,
): Promise<Snapshot> {
  const res = await fetchImpl(ECB_DAILY_URL, {
    headers: { "user-agent": "vela-currency/1.0" },
  });
  if (!res.ok) throw new Error(`ECB fetch failed: HTTP ${res.status}`);
  return parseEcbXml(await res.text(), new Date().toISOString());
}

/**
 * Parse the ECB daily XML. The document is rigidly flat:
 *
 *   <Cube time='2026-07-10'>
 *     <Cube currency='USD' rate='1.0823'/>
 *     <Cube currency='JPY' rate='172.51'/>
 *   </Cube>
 *
 * so a tolerant regex (single OR double quotes) is more portable and dependency-free than
 * pulling a DOM/XML parser into an edge bundle. Pure function — takes `fetchedAt` so it is
 * deterministic and unit-testable.
 */
export function parseEcbXml(xml: string, fetchedAt: string): Snapshot {
  const date = xml.match(/time=['"](\d{4}-\d{2}-\d{2})['"]/)?.[1];
  if (!date) throw new Error("ECB XML: no reference date found");

  const rates: Record<string, number> = {};
  const re = /currency=['"]([A-Za-z]{3})['"]\s+rate=['"]([0-9]*\.?[0-9]+)['"]/g;
  for (let m = re.exec(xml); m !== null; m = re.exec(xml)) {
    const code = m[1]?.toUpperCase();
    const rate = Number(m[2]);
    if (code && Number.isFinite(rate) && rate > 0) rates[code] = rate;
  }
  if (Object.keys(rates).length === 0) throw new Error("ECB XML: no rates parsed");

  return { date, base: "EUR", rates, fetchedAt };
}
