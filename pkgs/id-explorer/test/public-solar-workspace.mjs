// Exact published Solar Tilt guest: synthetic workspace interoperability.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs } from "./public-calendar-witness.mjs";
const version = parseArgs(process.argv.slice(2));
const origin = "https://id-launchpad.developing-today.workers.dev";
const get = async path => {
  const r = await fetch(origin + path, { method: "GET", credentials: "omit", cache: "no-store",
    redirect: "error", signal: AbortSignal.timeout(20000) });
  assert.equal(r.status, 200, path);
  return r;
};
const exact = async () => assert.equal((await (await get("/version")).json()).version, version);
await exact();
const id = "solar-tilt-planner";
const entries = (await (await get("/try/player/catalog.json")).json()).filter(e => e.id === id);
assert.equal(entries.length, 1);
assert.equal(entries[0].sourceCommit, version);
const bytes = Buffer.from(await (await get("/try/player/apps/" + id + "-web.wasm")).arrayBuffer());
const sha = createHash("sha256").update(bytes).digest("hex");
assert.equal(sha, entries[0].wasmSha256);
const module = await WebAssembly.compile(bytes);
const guest = () => WebWasmApp.fromModule(module, 0n);
const send = (app, command) => {
  app.update(1, command);
  const rec = app.records();
  assert.equal(rec.ok, true, command);
  return rec.lines;
};
const state = app => app.snapshot().replace(/\n#status [01] [^\n]*$/, "");
const a = await guest();
const original = send(a, "plan 40 5");
assert.deepEqual(original.slice(0, 4), ["Winter tilt: 55 degrees", "Summer tilt: 25 degrees",
  "Year-round tilt: 40 degrees", "Solar noon: 11:40 (before any daylight-saving shift)"]);
send(a, "preset save roof");
send(a, "plan 10 0");
assert.ok(a.records().lines.includes("Summer tilt: 0 degrees"));
assert.ok(send(a, "presets").some(line => line.includes("roof: plan 40 5")));
assert.deepEqual(send(a, "preset load roof"), original);
assert.equal(state(a), "plan 40 5");
const cold = await guest();
cold.restore(a.snapshot());
assert.equal(cold.snapshot(), a.snapshot());
assert.deepEqual(cold.records(), a.records());
assert.equal(cold.view(), a.view());
assert.deepEqual(JSON.parse(cold.wantsRaw()), {});
cold.update(1, "plan 0 0");
assert.equal(cold.records().ok, false);
assert.equal(state(cold), "plan 40 5");
assert.deepEqual(cold.records().lines, original);

const b = await guest();
send(b, "plan 40 5");
send(b, "plan 25 10");
send(b, "undo");
assert.equal(state(b), "plan 40 5");
send(b, "redo");
assert.equal(state(b), "plan 25 10");
const history = send(b, "history");
// The records panel appends the idle GOAL and Buttons after its history rows.
assert.equal(history.length, 4);
assert.ok(history[0].startsWith("#2 ") && history[1].startsWith("#1 "));
assert.ok(history[2].startsWith("GOAL:") && history[3].startsWith("Buttons:"));
send(b, "pin a 1");
send(b, "pin b 2");
const cmp = send(b, "compare");
assert.ok(cmp.some(line => line.includes("Tilt delta (B-A): W=-15d Y=-15d S=-15d")));
assert.ok(cmp.some(line => line.includes("Noon shift (B-A): -20 min")));
send(b, "preset save roof");
const csv = send(b, "export csv").join("\n");
assert.ok(csv.startsWith("kind,seq,name_or_label,input,summary"));
assert.ok(csv.includes("roof"));
assert.ok(send(b, "export graph").join("\n").includes("id.utility/v1:solar-tilt-planner:preset:roof"));
await exact();
console.log(JSON.stringify({id,version,sha,preset:true,arithmetic:true,history:true,
  undoRedo:true,compare:true,export:true,coldDomain:true}));
console.log("PUBLIC_SOLAR_WORKSPACE_OK 2");
