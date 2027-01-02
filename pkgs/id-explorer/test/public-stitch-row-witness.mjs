// Published guest conformance for a synthetic knitting task and Pattern Quest.
// No account, score submission, browser rendering or physical-device claim.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs } from "./public-calendar-witness.mjs";

const version = parseArgs(process.argv.slice(2));
const origin = "https://id-launchpad.developing-today.workers.dev";
const get = async path => {
  const r = await fetch(origin + path, {
    method: "GET", credentials: "omit", cache: "no-store",
    redirect: "error", signal: AbortSignal.timeout(20000),
  });
  assert.equal(r.status, 200, path);
  return r;
};
const exact = async () => assert.equal((await (await get("/version")).json()).version,
  version, "publication revision changed");
await exact();
const id = "stitch-row-counter";
const catalog = await (await get("/try/player/catalog.json")).json();
const entries = catalog.filter(e => e.id === id);
assert.equal(entries.length, 1);
const entry = entries[0];
assert.equal(entry.sourceCommit, version);
assert.match(entry.wasmSha256, /^[a-f0-9]{64}$/);
const bytes = Buffer.from(await (await get("/try/player/apps/" + id + "-web.wasm")).arrayBuffer());
const sha = createHash("sha256").update(bytes).digest("hex");
assert.equal(sha, entry.wasmSha256);
const module = await WebAssembly.compile(bytes);
const app = await WebWasmApp.fromModule(module, 0n);
const state = value => value.replace(/\n#status [01] [^\n]*$/, "");
const send = (guest, command) => {
  guest.update(1, command);
  assert.equal(guest.records().ok, true, command);
};
const cold = async guest => {
  const copy = await WebWasmApp.fromModule(module, 71n);
  copy.restore(guest.snapshot());
  assert.equal(copy.snapshot(), guest.snapshot());
  assert.deepEqual(copy.records(), guest.records());
  assert.equal(copy.view(), guest.view());
  assert.deepEqual(JSON.parse(copy.wantsRaw()), {});
  return copy;
};
for (const cmd of ["gauge 20 10 100 500 500", "counter 8", "repeat 3", "stitch"]) send(app, cmd);
assert.equal(state(app.snapshot()), "state 20 10 100 500 500 8 24 1");
const lines = app.records().lines;
assert.ok(lines.includes("Panel target: 500 by 500 mm needs 100 stitches across and 50 rows high."));
assert.ok(lines.includes("Saved counter: row 24, stitches 1."));
assert.ok(lines.some(line => line.includes("Repeat 3 complete at row 24")));
const restored = await cold(app);
restored.update(1, "gauge invalid");
assert.equal(restored.records().ok, false);
assert.equal(state(restored.snapshot()), state(app.snapshot()));
assert.deepEqual(restored.records().lines, lines);
await cold(restored);
send(app, "challenge");
send(app, "repeat");
send(app, "repeat");
const quest = await cold(app);
for (const cmd of ["increase", "increase"]) {
  send(app, cmd);
  send(quest, cmd);
  assert.equal(quest.snapshot(), app.snapshot());
  assert.deepEqual(quest.records(), app.records());
  assert.equal(quest.view(), app.view());
}
assert.ok(app.records().lines.some(line => line.includes("QUEST COMPLETE! Round 1 cleared. Grade S. Banked score: 330.")), JSON.stringify(app.records().lines));
assert.equal(state(app.snapshot()), "state 20 10 100 500 500 8 24 1 quest 2 1 1 8 10 2 3 330 0");
const won = await cold(app);
send(won, "next");
send(app, "next");
assert.equal(won.snapshot(), app.snapshot());
assert.deepEqual(won.records(), app.records());
await exact();
console.log(JSON.stringify({id,version,sha,gauge:true,counter:true,invalidPreserved:true,questColdContinuation:true}));
console.log("PUBLIC_STITCH_ROW_OK 2");
