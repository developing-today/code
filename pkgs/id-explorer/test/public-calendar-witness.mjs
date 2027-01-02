// Fleet-only read-only public calendar guest acceptance. Synthetic events
// remain in process memory; no browser, real account or publication writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const origin = "https://id-launchpad.developing-today.workers.dev";
const hex = /^[a-f0-9]{64}$/;
export function parseArgs(args) {
  assert.ok(args.length === 2 && args[0] === "--expected-sha" && /^[a-f0-9]{40}$/.test(args[1]), "Use --expected-sha <full SHA>");
  return args[1];
}
// Run the same synthetic series profile on staged or published guest bytes.
export async function exerciseSharedSeries(module) {
  const app = await WebWasmApp.fromModule(module, 0n);
  const send = (guest, lines) => { for (const line of lines) guest.update(1, line); };
  send(app, ["add series 2026-12-10 09:00 30 Master", "range 2026-12-09 7"]);
  assert.equal(JSON.parse(app.snapshot()).v, "CALS1");
  send(app, ["repeat series daily 3"]);
  assert.equal(JSON.parse(app.snapshot()).v, "CALS2");
  assert.equal(app.records().visible, 3);
  send(app, ["grant bob edit","as bob","sync alice bob","move series 2026-12-11 10:00 45","as alice","repeat series weekly 2","syncall","range 2026-12-09 20"]);
  assert.equal(app.records().conflicts, "CONFLICTS series:time");
  assert.equal(app.records().visible, 3);
  send(app, ["repeat series daily 2"]);
  assert.equal(app.records().visible, 2);
  assert.equal(app.records().conflicts, "CONFLICTS none");
  const saved = app.snapshot();
  const cold = await WebWasmApp.fromModule(module, 71n);
  cold.restore(saved);
  assert.equal(cold.snapshot(), saved);
  assert.deepEqual(cold.records(), app.records());
  assert.equal(cold.view(), app.view());
  send(cold, ["grant bob none","syncall","as bob","repeat series weekly 2"]);
  assert.equal(cold.records().last_msg, "ERROR: not_permitted series");
  send(cold, ["as alice","repeat series off"]);
  assert.equal(cold.records().visible, 1);
  assert.equal(JSON.parse(cold.snapshot()).v, "CALS2");
  const privateGuest = await WebWasmApp.fromModule(module, 0n);
  send(privateGuest, ["add private-series 2026-12-09 23:30 120 Private Title","repeat private-series daily 2","grant bob freebusy","range 2026-12-10 1","viewer bob"]);
  const r = privateGuest.records();
  assert.equal(r.visible, 2);
  assert.ok(r.freebusy.includes("FREEBUSY:20261210T000000Z/20261210T013000Z"));
  assert.ok(r.freebusy.includes("FREEBUSY:20261210T233000Z/20261211T000000Z"));
  assert.doesNotMatch(privateGuest.view(), /Private Title|private-series/);
  assert.doesNotMatch(JSON.stringify(r), /Private Title|private-series/);
  assert.deepEqual(JSON.parse(privateGuest.wantsRaw()), {});
  const privateSave = privateGuest.snapshot(), fresh = await WebWasmApp.fromModule(module, 123n);
  fresh.restore(privateSave);
  assert.equal(fresh.snapshot(), privateSave);
  assert.deepEqual(fresh.records(), r);
  assert.equal(fresh.view(), privateGuest.view());
  return { seriesColdRestore: true, clippedFreebusy: true, conflictResolved: true };
}

export async function calendarWitness(version, transport = fetch) {
  parseArgs(["--expected-sha", version]);
  const get = async path => {
    const response = await transport(origin + path, { method: "GET", credentials: "omit", cache: "no-store", redirect: "error", signal: AbortSignal.timeout(20_000) });
    assert.equal(response.status, 200, path);
    return response;
  };
  const exact = async () => assert.equal((await (await get("/version")).json()).version, version, "publication revision changed");
  const receipt = guest => {
    const records = guest.records();
    assert.equal(records.tzdb_version, "2025b");
    assert.equal(records.tzdb_profile, "pinned-current-rule-subset");
    return records;
  };
  await exact();
  const catalog = await (await get("/try/player/catalog.json")).json();
  const results = [];
  for (const id of ["cal-personal", "cal-shared"]) {
    const matches = catalog.filter(entry => entry.id === id);
    assert.equal(matches.length, 1, id);
    const entry = matches[0];
    assert.equal(entry.sourceCommit, version, id);
    assert.match(entry.wasmSha256, hex);
    const bytes = Buffer.from(await (await get("/try/player/apps/" + id + "-web.wasm")).arrayBuffer());
    const sha = createHash("sha256").update(bytes).digest("hex");
    assert.equal(sha, entry.wasmSha256, id);
    const module = await WebAssembly.compile(bytes);
    const guest = await WebWasmApp.fromModule(module, 0n);
    assert.equal(receipt(guest).app_id, id);
    if (id === "cal-personal") {
      guest.update(1, "add-ixdtf 2026-11-01T01:30:00-05:00[America/New_York] 30 Rejected fold");
      assert.equal(receipt(guest).events, 0);
      assert.equal(receipt(guest).last_msg, "ERROR: ixdtf_UNREPRESENTABLE_FOLD");
      guest.update(1, "add-ixdtf 2026-07-15T13:00:00-00:00[America/New_York] 30 Synthetic appointment");
      assert.equal(receipt(guest).events, 1);
      assert.match(receipt(guest).ics, /DTSTART;TZID=America\/New_York:20260715T090000/);
    } else {
      const ordinary = await WebWasmApp.fromModule(module, 0n);
      for (const input of ["add-ixdtf first 2026-11-01T01:30:00-04:00[America/New_York] 30 First", "add-ixdtf second 2026-11-01T01:30:00-05:00[America/New_York] 30 Second"]) guest.update(1, input);
      for (const input of ["add first 2026-11-01 05:30 30 First", "add second 2026-11-01 06:30 30 Second"]) ordinary.update(1, input);
      assert.equal(guest.snapshot(), ordinary.snapshot(), "named and UTC operation logs differ");
    }
    const saved = guest.snapshot();
    assert.ok(saved);
    const restored = await WebWasmApp.fromModule(module, 71n);
    restored.restore(saved);
    assert.equal(restored.snapshot(), saved);
    assert.deepEqual(receipt(restored), receipt(guest));
    const series = id === "cal-shared" ? await exerciseSharedSeries(module) : {};
    await exact();
    results.push({ ...series, id, version, bytes: bytes.length, sha, tzdb_version: receipt(restored).tzdb_version, tzdb_profile: receipt(restored).tzdb_profile, coldRestore: true });
  }
  return results;
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  for (const row of await calendarWitness(parseArgs(process.argv.slice(2)))) console.log(JSON.stringify(row));
  console.log("PUBLIC_CALENDAR_WITNESS_OK");
}
