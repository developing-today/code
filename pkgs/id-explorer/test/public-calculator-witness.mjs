// Read-only public calculator conformance. All input and restored state
// are synthetic, local Wasm instances, never account sessions or FX requests.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs } from "./public-calendar-witness.mjs";

const origin = "https://id-launchpad.developing-today.workers.dev";
export const calculatorIds = ["calc-basic", "calc-prog", "calc-sci-rpn", "calc-units-fx", "calc-graph"];

function exercise(id, app) {
  const send = line => app.update(1, line);
  const records = () => app.records();
  assert.equal(records().app_id,id);
  if (id === "calc-basic") {
    send("0.1 + 0.2"); assert.equal(records().ans,"0.3");
    send("m+"); assert.equal(records().mem,"0.3");
    send("1 - 0.000000000000000001"); assert.equal(records().ans,"0.999999999999999999");
    send("5000000000000000000 + 5000000000000000000"); assert.equal(records().ans,"10000000000000000000");
    const before = app.snapshot();
    send("5000000000000000000 + 5000000000000000001"); assert.equal(app.snapshot(),before,"overflow must not change state");
  } else if (id === "calc-prog") {
    send("width 64"); send("set 18446744073709551615");
    assert.equal(records().dec,"18446744073709551615");
    assert.equal(records().hex,"0xFFFFFFFFFFFFFFFF");
    send("add 1"); assert.equal(records().dec,"0");
    send("width 8"); send("set 257"); assert.equal(records().dec,"1");
  } else if (id === "calc-sci-rpn") {
    send("0.1 0.2 +"); assert.deepEqual(records().stack,["0.3"]);
    send("2 sqrt"); assert.equal(records().stack.at(-1),"1.4142135624");
    const before = records().stack;
    send("1 0 /"); assert.deepEqual(records().stack,before,"division by zero");
  } else if (id === "calc-units-fx") {
    send("rate USD 2"); assert.equal(records().rates_mode,"pinned+supplied");
    for (const [input, result] of [["0.0098 USD to EUR","0.00 EUR"],["0.01 USD to EUR","0.01 EUR"],["0.0102 USD to EUR","0.01 EUR"]]) {
      send(input); assert.equal(records().tape.at(-1).result,result);
    }
  } else if (id === "calc-graph") {
    send("plot x^2 - 4"); assert.deepEqual(records().roots,["-2","2"]);
    const before = records().expr;
    send("plot )"); assert.equal(records().expr,before);
  }
}

export async function calculatorWitness(version, transport = fetch) {
  parseArgs(["--expected-sha",version]);
  const get = async path => {
    const r = await transport(origin+path, { method:"GET", credentials:"omit", cache:"no-store", redirect:"error", signal:AbortSignal.timeout(20000) });
    assert.equal(r.status,200,path); return r;
  };
  const exact = async () => assert.equal((await (await get("/version")).json()).version,version,"publication revision changed");
  await exact();
  const catalog = await (await get("/try/player/catalog.json")).json();
  const receipts = [];
  for(const id of calculatorIds) {
    const entries = catalog.filter(row=>row.id===id);
    assert.equal(entries.length,1,id);
    const entry = entries[0];
    assert.equal(entry.sourceCommit,version,id);
    assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
    const bytes = Buffer.from(await (await get("/try/player/apps/"+id+"-web.wasm")).arrayBuffer());
    const sha = createHash("sha256").update(bytes).digest("hex");
    assert.equal(sha,entry.wasmSha256,id);
    const module = await WebAssembly.compile(bytes);
    const app = await WebWasmApp.fromModule(module,0n);
    exercise(id,app);
    assert.deepEqual(JSON.parse(app.wantsRaw()),{},"no external capability request");
    const saved = app.snapshot(); assert.ok(saved);
    const restored = await WebWasmApp.fromModule(module,71n);
    restored.restore(saved);
    assert.equal(restored.snapshot(),saved,id+" cold snapshot");
    assert.deepEqual(restored.records(),app.records(),id+" cold records");
    await exact();
    receipts.push({id,version,bytes:bytes.length,sha,coldRestore:true});
  }
  return receipts;
}
if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  for(const r of await calculatorWitness(parseArgs(process.argv.slice(2)))) console.log(JSON.stringify(r));
  console.log("PUBLIC_CALCULATOR_WITNESS_OK",calculatorIds.length);
}
