import assert from "node:assert/strict";
import test from "node:test";
import { installedBootIds } from "../graph/boot-cache.mjs";
import { acquireOfflineSet, offlineInstallation, offlinePlan, previewOfflineSet,
  removeInstallation } from "../src/offline-install.mjs";
import { fixture } from "./offline-install-fixture.mjs";

async function catalog(t) {
  const a = await fixture(t);
  const b = await fixture(t,{ actions:[{ op:"touch",participant:2,text:"right" }] });
  assert.notEqual(a.app,b.app);
  const plans = new Map([[a.record.id,a],[b.record.id,b]]);
  const ids = [...plans.keys()];
  const state = { ids,scope:"Approved classroom tools",allowed:true,scoped:false };
  const runtime = {
    cache:a.cache(),setLimit:8,
    selection:kind=>({ kind,scope:state.scope,count:state.ids.length,ids:state.ids }),
    lookup:id=>plans.get(id)?.record,
    authorized:plan=>plans.has(plan.id) && (plan.id===ids[0] || state.allowed),
    pack:id=>{
      if ([a.boot.id,a.extra.id].includes(id)) return a.pack(id);
      const pack = b.pack(id);
      return state.scoped ? { ...pack,scope:"protected",authorize:()=>"scoped" } : pack;
    },
  };
  const files = new Map();
  for (const pack of [a.boot,a.extra,b.boot,b.extra])
    for (const { file } of pack.plan.rows) files.set(file.hash,file.size);
  const union = [...files.values()].reduce((n,size)=>n+size,0);
  const requests = ()=>[...a.requests,...b.requests];
  return { runtime,ids,state,a,b,requests,union };
}

test("a scoped review deduplicates verified files within a cache tier and preserves independent app pins",async t=>{
  const { runtime,state,a,b,requests,union } = await catalog(t);
  for (const kind of ["recommended","popular","complete"]) {
    const preview = await previewOfflineSet(kind,runtime);
    assert.equal(preview.scope,state.scope);
    assert.equal(preview.requiredBytes,union);
    assert.equal(preview.missingBytes,union);
    assert.equal(preview.count,2);
    assert.deepEqual(preview.members.map(member=>member.app),[a.app,b.app]);
    assert.equal(preview.required,4);
    assert.equal(preview.completed,0);
    const sum = preview.members.reduce((n,item)=>n+item.requiredBytes,0);
    assert.equal(preview.sharedBytes,sum-union);
    assert.ok(preview.sharedBytes>=a.wasm.bytes.length+a.late.bytes.length);
  }
  state.scoped = true;
  const separate = await previewOfflineSet("complete",runtime);
  assert.equal(separate.sharedBytes,0);
  assert.equal(separate.requiredBytes,separate.members[0].requiredBytes+separate.members[1].requiredBytes);
  state.scoped = false;
  assert.deepEqual(requests(),[]);
  runtime.cache = a.cache(union);
  const preview = await previewOfflineSet("complete",runtime);
  const result = await acquireOfflineSet(preview,runtime);
  assert.equal(result.completed,4);
  assert.equal(result.missingBytes,0);
  assert.equal(result.requiredBytes,union);
  assert.ok(!b.requests.includes(b.extra.id),"identical late file should not transfer twice");
  const held = requests();
  await acquireOfflineSet(result,runtime);
  assert.deepEqual(requests(),held);
  await removeInstallation(runtime.cache,a.record);
  assert.deepEqual(await installedBootIds(runtime.cache),[b.record.id]);
  await assert.rejects(acquireOfflineSet(result,runtime),{ code:"offline-set-changed" });
  const other = await offlineInstallation(b.record.id,{ ...runtime,host:b.host });
  const ready = await other.open();
  ready.release.disconnect();
  assert.deepEqual(requests(),held);
});

test("one pack survives pause, review shows remaining bytes and resume does not download it again",async t=>{
  const { runtime,a,requests } = await catalog(t);
  const preview = await previewOfflineSet("recommended",runtime);
  const pause = new AbortController();
  await assert.rejects(acquireOfflineSet(preview,{ ...runtime,signal:pause.signal },row=>{
    assert.deepEqual(row,{ completed:1,required:4 });
    pause.abort();
  }),{ name:"AbortError" });
  assert.deepEqual(requests(),[a.boot.id]);
  const review = await previewOfflineSet("recommended",runtime);
  assert.equal(review.completed,1);
  assert.ok(review.missingBytes>0 && review.missingBytes<preview.missingBytes);
  assert.equal(review.missingBytes,preview.requiredBytes-a.boot.plan.rows.reduce((n,row)=>n+row.file.size,0));
  assert.equal((await acquireOfflineSet(review,runtime)).completed,4);
  assert.equal(requests().filter(key=>key===a.boot.id).length,1);
});

test("cumulative quota, changed scope, withdrawal and incomplete sets refuse before any body request",async t=>{
  const { runtime,a,b,state,ids,requests,union } = await catalog(t);
  const limited = { ...runtime,cache:a.cache(union-1) };
  const pressure = await previewOfflineSet("complete",limited);
  assert.ok(pressure.members.every(row=>row.requiredBytes<union));
  assert.ok(pressure.quotaConflict);
  await assert.rejects(acquireOfflineSet(pressure,limited),{ code:"cache-quota" });
  const denied = { ...runtime,cache:a.cache(union,id=>id!==b.extra.id) };
  const conflict = await previewOfflineSet("complete",denied);
  assert.equal(conflict.pinConflict,true);
  await assert.rejects(acquireOfflineSet(conflict,denied),{ code:"pin-refused" });
  const prior = await previewOfflineSet("complete",runtime);
  await assert.rejects(acquireOfflineSet({ ...prior },runtime),{ code:"offline-set" });
  await assert.rejects(acquireOfflineSet(prior,limited),{ code:"offline-set" });
  state.ids = [ids[1],ids[0]];
  await assert.rejects(acquireOfflineSet(prior,runtime),{ code:"offline-set-changed" });
  state.ids = ids;
  state.scope = "Another library";
  await assert.rejects(acquireOfflineSet(prior,runtime),{ code:"offline-set-changed" });
  state.scope = prior.scope;
  state.allowed = false;
  await assert.rejects(acquireOfflineSet(prior,runtime),{ code:"offline-denied" });
  state.allowed = true;
  await assert.rejects(previewOfflineSet("recent",runtime),{ code:"offline-set" });
  await assert.rejects(previewOfflineSet("complete",{ ...runtime,setLimit:1 }),{ code:"offline-set-limit" });
  for (const invalid of [{ count:3 },{ ids:[ids[0],ids[0]] },{ ids:[],count:0 },{ kind:"popular" }]) {
    await assert.rejects(previewOfflineSet("complete",{ ...runtime,
      selection:kind=>({ ...runtime.selection(kind),...invalid }) }),{ code:"offline-set" });
  }
  const changed = offlinePlan({ ...b.record,late:[] });
  await assert.rejects(previewOfflineSet("complete",{ ...runtime,lookup:id=>
    id===b.record.id ? changed : a.record }),{ code:"offline-plan" });
  a.state.account = "another";
  await assert.rejects(acquireOfflineSet(prior,runtime),{ code:"forbidden" });
  assert.deepEqual(requests(),[]);
});
