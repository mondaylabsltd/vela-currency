import { assertEquals, assertThrows } from "@std/assert";
import { parseEcbXml } from "../shared/ecb.ts";

// Real ECB daily shape (single-quoted attributes, gesmes envelope).
const FIXTURE = `<?xml version="1.0" encoding="UTF-8"?>
<gesmes:Envelope xmlns:gesmes="http://www.gesmes.org/xml/2002-08-01" xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
 <gesmes:subject>Reference rates</gesmes:subject>
 <gesmes:Sender><gesmes:name>European Central Bank</gesmes:name></gesmes:Sender>
 <Cube>
  <Cube time='2026-07-10'>
   <Cube currency='USD' rate='1.0823'/>
   <Cube currency='JPY' rate='172.51'/>
   <Cube currency='GBP' rate='0.8471'/>
  </Cube>
 </Cube>
</gesmes:Envelope>`;

Deno.test("parses date and rates from ECB XML", () => {
  const snap = parseEcbXml(FIXTURE, "2026-07-10T16:00:00.000Z");
  assertEquals(snap.date, "2026-07-10");
  assertEquals(snap.base, "EUR");
  assertEquals(snap.rates.USD, 1.0823);
  assertEquals(snap.rates.JPY, 172.51);
  assertEquals(snap.rates.GBP, 0.8471);
  assertEquals(Object.keys(snap.rates).length, 3);
  assertEquals(snap.fetchedAt, "2026-07-10T16:00:00.000Z");
});

Deno.test("tolerates double-quoted attributes", () => {
  const snap = parseEcbXml(`<Cube time="2026-01-02"><Cube currency="USD" rate="1.05"/></Cube>`, "t");
  assertEquals(snap.date, "2026-01-02");
  assertEquals(snap.rates.USD, 1.05);
});

Deno.test("throws when no reference date is present", () => {
  assertThrows(() => parseEcbXml("<nope/>", "t"), Error, "reference date");
});

Deno.test("throws when no rates parse", () => {
  assertThrows(() => parseEcbXml(`<Cube time='2026-01-02'></Cube>`, "t"), Error, "no rates");
});
