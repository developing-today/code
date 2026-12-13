// Run after building all three targets for the Everyday apps. See README.md.
// Oracle: independent known answers, an uninterrupted guest, and the real
// stdio binary. Only the snapshot crosses the WebAssembly host boundary.
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { tools } from "../starter/tools.mjs";

if (process.argv.length !== 2) throw new Error("usage: node test/everyday-hosts.mjs");
const cases = {
  "bill-split": ["Total: $50.15", "split 0.05 2 10", "Total: $0.06"],
  "recipe-scaler": ["2.25 cups flour", "scale 4 6 2 eggs", "3 eggs"],
  "unit-price": ["B costs less per unit", "compare 1 3 2 6", "Same price per unit"],
  "savings-goal": ["$46.88 a week for 4 weeks", "plan 10 15 4", "$5.00 above your goal"],
  "sale-price": ["Total: $63.30", "sale 0.03 50 50", "Total: $0.02"],
  "floor-pack": ["Buy 10 boxes","floor 0.01 0.01 0.01 2 0","Buy 1 box"],
  "drive-time": ["Arrival: 01:45 next day","drive 23:59 0.01 60 0","Arrival: 00:00 next day"],
  "power-cost": ["Cost: $29.70","power 500 1 1 1","Cost: $0.01"],
  "focus-blocks": ["Finish at 10:55","focus 23:50 10 5 2","Finish at 00:15 (+1 day)"],
  "reading-pace": ["248 pages left","read 50 49 4 20","Today, read page 50"],
  "print-fit": ["Fill resolution is 300 ppi","print 1200 1800 4 6","No cropping needed"],
  "trip-cost": ["Fuel cost: $35.00", "trip 1 3 3.015 3", "Fuel cost: $1.01"],
  "shift-hours": ["Total: 29 h 0 min (29.00 hours)", "shift 23:59 00:00 0 31", "Total: 0 h 31 min (0.52 hours)"],
  "paint-plan": ["Buy 3 cans", "paint 350 1 350 0", "Buy 1 can"],
};
assert.deepEqual(Object.keys(cases).sort(), tools.map(t=>t.id).sort());

async function plaza(bytes) {
  const {instance} = await WebAssembly.instantiate(bytes, {});
  const ex = Object.fromEntries(Object.entries(instance.exports)
    .map(([name,value])=>[name.replace(/^plaza_/, "web_"),value]));
  return new WebWasmApp(ex,ex.web_init(91n));
}
function compare(a, b, id) {
  assert.ok(a.snapshot(), id);
  assert.equal(b.snapshot(),a.snapshot(),id);
  assert.equal(b.recordsRaw(),a.recordsRaw(),id);
  assert.equal(b.view(),a.view(),id);
  assert.equal(b.wantsRaw(),a.wantsRaw(),id);
}

for (const {id,verb,fields} of tools) {
  const path = name=>new URL("../../id/apps/"+id+"/"+name,import.meta.url);
  const web = await readFile(path("web/"+id+"-web.wasm"));
  const [first,edit,second] = cases[id];
  const example = [verb,...fields.map(f=>f.example)].join(" ") + (id==="recipe-scaler" ? " 1.5 cups flour" : "");
  const session = await WebWasmApp.instantiate(web);
  session.update(1,example);
  assert.ok(session.records().lines.includes(first),id);
  const next = await plaza(await readFile(path("program/"+id+".wasm")));
  next.restore(session.snapshot());
  compare(session,next,id);
  session.update(1,edit);
  next.update(1,edit);
  assert.ok(next.records().lines.includes(second),id);
  compare(session,next,id);
  const back = await WebWasmApp.instantiate(web,17n);
  back.restore(next.snapshot());
  compare(session,back,id);
  const terminal = execFileSync(fileURLToPath(path("stdio/"+id+"-stdio")),[],{
    input:example+"\n"+edit+"\n",encoding:"utf8",timeout:15000,
  });
  assert.ok(terminal.includes(first),id+" initial stdio result");
  assert.ok(terminal.includes(second),id+" edited stdio result");
  console.log("Verified web → Plaza → web and native stdio",id);
}
