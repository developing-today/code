// Run after build-starter.sh or with MIDWAY_STAGE set by the focused build.
// Oracle: an idle beat has the same effect as the corresponding ordinary
// move. Compare both event protocols, snapshots and successful saved games.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {WebWasmApp, parseTickIntervals} from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import {midway} from "../../id/examples/roc-web-wasm/web/midway.mjs";
import {routes} from "../../id/examples/roc-web-wasm/test/playthroughs.mjs";

if (process.argv.length !== 2) throw new Error("usage: node test/live-six.mjs");
const root = (process.env.MIDWAY_STAGE || "built") + "/try/player";
const catalog = JSON.parse(await readFile(root + "/catalog.json","utf8"));

for (const [id,opening,coast,period] of [
  ["ribbon-rush","dx","d",420],
  ["orbit-sweep","a","w",540],
  ["burrow-bell","d",".",600],
  ["comet-rally","a","w",540],
  ["volt-vault","ddw","d",420],
  ["paper-comet","d","d",650],
]) {
  assert.ok(midway.get(id).caps.includes("time.tick"),id+" metadata");
  assert.ok(catalog.find(row=>row.id===id).permissions.includes("time.tick"),id+" package");
  const bytes=await readFile(root+"/apps/"+id+"-web.wasm");
  const live=await WebWasmApp.instantiate(bytes);
  const manual=await WebWasmApp.instantiate(bytes);
  const intervals=()=>parseTickIntervals(live.wants());
  const tick=()=>live.sendHostEvent({cap:"time.tick",interval:period,now:1932});
  const start=live.snapshot();
  tick();
  assert.equal(live.snapshot(),start,id+" remains at the start until input");
  assert.deepEqual([...intervals()],[]);
  for (const key of opening) {
    live.update(1,key);
    manual.update(1,key);
  }
  assert.deepEqual([...intervals()],[period],id+" active clock");
  const moved=live.snapshot();
  live.sendHostEvent({cap:"other",message:"time.tick"});
  assert.equal(live.snapshot(),moved,id+" ignores unrelated events");
  tick();
  manual.update(1,coast);
  assert.notEqual(live.snapshot(),moved,id+" idle progress");
  assert.equal(live.snapshot(),manual.snapshot(),id+" canonical idle beat");
  for (let i=0;i<105 && intervals().length;i++) {
    const save=live.snapshot();
    manual.restore(save);
    assert.equal(manual.view(),live.view(),id+" restore");
    assert.equal(manual.snapshot(),save,id+" canonical snapshot");
    tick();
    manual.update(1,"tick");
    assert.notEqual(live.snapshot(),save,id+" cannot stall while live");
    assert.equal(live.snapshot(),manual.snapshot(),id+" terminal/browser equivalence");
  }
  assert.deepEqual([...intervals()],[],id+" game over stops the clock");
  const terminal=live.snapshot();
  manual.restore(terminal);
  assert.equal(manual.snapshot(),terminal);
  assert.notEqual(live.records().app_result.outcome,"in_progress");
  tick();
  assert.equal(live.snapshot(),terminal);
  live.update(1,"reset");
  assert.equal(live.snapshot(),start);
  const [,keys,expected,fields]=routes.find(([game])=>game===id);
  for(const key of keys) live.update(1,key);
  assert.equal(live.records().app_result.outcome,expected,id+" winning tape");
  for(const [key,value] of Object.entries(fields)) assert.equal(live.records()[key],value,id+" "+key);
  assert.deepEqual([...intervals()],[]);
  console.log("Verified clock, recovery and winning tape",id);
}
