// Read-only public calculator conformance. All input and restored state
// are synthetic, local Wasm instances, never account sessions or FX requests.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { pathToFileURL } from "node:url";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs } from "./public-calendar-witness.mjs";

const origin = "https://id-launchpad.developing-today.workers.dev";
export const calculatorIds = ["calc-basic", "calc-prog", "calc-sci-rpn", "calc-units-fx", "calc-graph"];

// Shared by the exact staged Wasm check and the published read-only witness.
export function exerciseRounding(app) {
  for (const [input, answer, padded] of [
    ["round 2 half-even 1.005","1","1.00"],
    ["round 2 half-up 1.005","1.01","1.01"],
    ["round 2 floor -1.001","-1.01","-1.01"],
    ["round 2 ceiling -1.001","-1","-1.00"],
    ["round 2 half-up 9.995","10","10.00"],
    ["round 18 ceiling 0.1","0.1","0.100000000000000000"],
    ["round 2 half-even 1.005","1","1.00"],
  ]) {
    app.update(1,input);
    assert.equal(app.records().ans,answer,input);
    assert.equal(app.records().tape.at(-1).result,padded,input);
    assert.ok(app.view().includes("Display: "+padded),input+" display");
  }
  const before=app.snapshot();
  app.update(1,"round 19 half-up 1");
  assert.equal(app.snapshot(),before,"invalid scale must preserve state");
  app.update(1,"round 2 half-even 1.005");
}

function graphSamples(app) {
  const find = node => {
    if (!node || typeof node !== "object") return [];
    return [...(node.kind === "table" && node.attrs?.title === "Samples" ? [node] : []),
      ...(node.children || []).flatMap(find)];
  };
  const tables = find(JSON.parse(app.view()).root);
  assert.equal(tables.length, 1, "one sample table");
  assert.equal(tables[0].children.length, 10, "header and nine sample rows");
  return tables[0].children.slice(1).map(row => {
    assert.equal(row.kind, "row");
    assert.equal(row.children.length, 2);
    return row.children[1].text;
  });
}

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
    exerciseRounding(app);
  } else if (id === "calc-prog") {
    send("width 64"); send("set 18446744073709551615");
    assert.equal(records().dec,"18446744073709551615");
    assert.equal(records().hex,"0xFFFFFFFFFFFFFFFF");
    send("add 1"); assert.equal(records().dec,"0");
    send("width 8"); send("set 257"); assert.equal(records().dec,"1");
    send("width 64"); send("signed"); send("set 9223372036854775808");
    assert.equal(records().dec,"-9223372036854775808");
    assert.equal(records().hex,"0x8000000000000000");
    send("shr 63"); assert.equal(records().dec,"-1");
    assert.equal(records().hex,"0xFFFFFFFFFFFFFFFF");
    send("set 9223372036854775808");
  } else if (id === "calc-sci-rpn") {
    send("0.1 0.2 +"); assert.deepEqual(records().stack,["0.3"]);
    send("2 sqrt"); assert.equal(records().stack.at(-1),"1.4142135624");
    const before = records().stack;
    send("1 0 /"); assert.deepEqual(records().stack,before,"division by zero");
    for (const [input, displayed] of [
      ["1.234567890049999999","1.23456789"], ["1.23456789005","1.2345678901"],
      ["-1.234567890049999999","-1.23456789"], ["-1.23456789005","-1.2345678901"],
      ["9.99999999995","10"], ["-9.99999999995","-10"],
      ["-0.000000000049999999","0"],
    ]) {
      send("clear"); send(input); assert.deepEqual(records().stack,[displayed],input);
    }
    send("clear"); send("1.234567890049999999");
  } else if (id === "calc-units-fx") {
    send("rate USD 2"); assert.equal(records().rates_mode,"pinned+supplied");
    for (const [input, result] of [["0.0098 USD to EUR","0.00 EUR"],["0.01 USD to EUR","0.01 EUR"],["0.0102 USD to EUR","0.01 EUR"],["-0.0098 USD to EUR","0.00 EUR"],["-0.01 USD to EUR","-0.01 EUR"],["19.99 USD to EUR","10.00 EUR"],["-19.99 USD to EUR","-10.00 EUR"]]) {
      send(input); assert.equal(records().tape.at(-1).result,result);
    }
  } else if (id === "calc-graph") {
    send("plot x^2 - 4"); assert.deepEqual(records().roots,["-2","2"]);
    const before = records().expr;
    send("plot )"); assert.equal(records().expr,before);
    for (const [expr, expected] of [
      ["1.234567499999999999","1.234567"], ["1.2345675","1.234568"],
      ["1.234567500000000001","1.234568"], ["-1.234567499999999999","-1.234567"],
      ["-1.2345675","-1.234568"], ["9.9999995","10"], ["-9.9999995","-10"],
      ["-0.000000499999999999","0"], ["-0.0000005","-0.000001"],
    ]) {
      send("plot "+expr);
      assert.deepEqual(graphSamples(app), Array(9).fill(expected), expr);
    }
    send("view -1.000000000000000001 1 -2 2");
    assert.equal(records().window.xmin,"-1.000000000000000001");
    send("plot 0.1 + 0.2");
    assert.deepEqual(graphSamples(app),Array(9).fill("0.3"));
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
    if(id==="calc-basic") assert.ok(restored.view().includes("Display: 1.00"),"rounded display survives cold restore");
    if(id==="calc-sci-rpn") {
      assert.deepEqual(restored.records().stack,["1.23456789"]);
      restored.update(1,"1.23456789005 - 1000000000000000000 *");
      assert.deepEqual(restored.records().stack,["-1"],"cold restore preserves all 18 decimal places, not only displayed precision");
    }
    if(id==="calc-units-fx") {
      assert.equal(restored.records().rates_mode,"pinned+supplied");
      restored.update(1,"19.99 USD to EUR");
      assert.equal(restored.records().tape.at(-1).result,"10.00 EUR","supplied rate survives cold restore");
    }
    if(id==="calc-prog") {
      restored.update(1,"add -1");
      assert.equal(restored.records().dec,"9223372036854775807","signed 64-bit wrap after cold restore");
      assert.equal(restored.records().hex,"0x7FFFFFFFFFFFFFFF");
    }
    if(id==="calc-graph") {
      assert.equal(restored.records().window.xmin,"-1.000000000000000001");
      assert.deepEqual(graphSamples(restored),Array(9).fill("0.3"));
    }
    await exact();
    receipts.push({id,version,bytes:bytes.length,sha,coldRestore:true});
  }
  return receipts;
}
if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  for(const r of await calculatorWitness(parseArgs(process.argv.slice(2)))) console.log(JSON.stringify(r));
  console.log("PUBLIC_CALCULATOR_WITNESS_OK",calculatorIds.length);
}
