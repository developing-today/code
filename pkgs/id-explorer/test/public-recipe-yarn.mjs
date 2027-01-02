// Published guest conformance. Synthetic local Wasm, no production writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs } from "./public-calendar-witness.mjs";
const version = parseArgs(process.argv.slice(2));
const origin = "https://id-launchpad.developing-today.workers.dev";
const get = async path => {
  const r = await fetch(origin+path,{method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
  assert.equal(r.status,200,path); return r;
};
const exact = async () => assert.equal((await(await get("/version")).json()).version,version,"publication revision changed");
await exact();
const catalog = await(await get("/try/player/catalog.json")).json();
for (const [id,cases] of [
  ["recipe-scaler",[
    ["scale 3 1 1 cup milk",["For 1 serving","about 0.333 cup milk"],"scale 0 1 5 g salt"],
    ["scale 10 1 0.001 g salt",["For 1 serving","<0.001 g salt"],"scale 3 1 0 g salt"],
  ]],
  ["yarn-yardage-scaler",[
    ["scale 1000 worsted dk 150 50",["Buy 7 skeins","Purchased yardage: 1050 m","Total project weight: 350 g","Gauge risk: DK substituted for Worsted; swatch before using."],"scale 1000 worsted dk 0 50"],
    ["scale 900 worsted dk 150 50",["Buy 6 skeins","Purchased yardage: 900 m","Total project weight: 300 g"],"scale 1.0000 worsted dk 1 50"],
  ]],
]) {
  const entries=catalog.filter(e=>e.id===id); assert.equal(entries.length,1);
  const entry=entries[0]; assert.equal(entry.sourceCommit,version); assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
  const bytes=Buffer.from(await(await get("/try/player/apps/"+id+"-web.wasm")).arrayBuffer());
  const sha=createHash("sha256").update(bytes).digest("hex"); assert.equal(sha,entry.wasmSha256);
  const module=await WebAssembly.compile(bytes);
  for (const [command,expected,invalid] of cases) {
    const app=await WebWasmApp.fromModule(module,0n);
    app.update(1,command);
    const records=app.records();
    assert.equal(records.ok,true,command);
    assert.deepEqual(records.lines.slice(0,expected.length),expected,command);
    assert.ok(records.lines.length>=expected.length);
    const snap=app.snapshot(), view=app.view();
    const cold=await WebWasmApp.fromModule(module,71n);
    cold.restore(snap);
    assert.equal(cold.snapshot(),snap);
    assert.deepEqual(cold.records(),records);
    assert.equal(cold.view(),view);
    cold.update(1,invalid);
    assert.equal(cold.records().ok,false,invalid);
    // Keep-status intentionally persists the error notice separately.
    const state = value => value.replace(/\n#status [01] [^\n]*$/, "");
    const refused = cold.snapshot();
    assert.equal(state(refused),state(snap),"invalid input rewrote accepted calculation");
    assert.deepEqual(cold.records().lines,records.lines);
    const refusedCold=await WebWasmApp.fromModule(module,71n);
    refusedCold.restore(refused);
    assert.equal(refusedCold.snapshot(),refused);
    assert.deepEqual(refusedCold.records(),cold.records());
    assert.equal(refusedCold.view(),cold.view());
    assert.deepEqual(JSON.parse(cold.wantsRaw()),{});
    console.log(JSON.stringify({id,version,sha,command,coldRestore:true,invalidPreserved:true}));
  }
}
await exact();
console.log("PUBLIC_RECIPE_YARN_OK 4");
