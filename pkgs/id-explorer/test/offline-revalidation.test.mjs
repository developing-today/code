import test from "node:test";
import assert from "node:assert/strict";
import { fixture } from "./offline-install-fixture.mjs";
import { monitorOfflineAccess } from "../src/offline-revalidation.mjs";

async function setup(t) {
  const f = await fixture(t);
  const lifetime = new AbortController();
  t.after(()=>lifetime.abort());
  const cache = ()=>f.cache(1<<20,()=>true,{ revalidateMs:60_000 });
  const active = cache();
  const install = await f.install(active);
  await install.advance();
  await install.advance();
  assert.deepEqual(f.requests,[f.boot.id,f.extra.id]);
  const monitor = monitorOfflineAccess({ owner:"user",account:()=>f.state.account,
    signal:lifetime.signal,cache:active,host:f.host,lookup:()=>f.record,pack:f.pack,authorized:()=>f.state.allowed });
  const results = [];
  monitor.watch(f.record.id,row=>results.push(row),lifetime.signal);
  return { ...f,reopen:()=>f.install(cache()),install,lifetime,monitor,results };
}

test("a live check bypasses the warm permission interval and persists late withdrawal even after a peer miss",async t=>{
  const f = await setup(t);
  const calls = [];
  f.state.status = id=>{
    calls.push(id);
    return id===f.boot.id ? "not-held" : "revoked";
  };
  const warm = await f.install.open();
  warm.release.disconnect();
  assert.deepEqual(calls,[]);
  assert.deepEqual(await f.monitor.revalidate(),{ checked:1,blocked:1 });
  assert.deepEqual(calls,[f.boot.id,f.extra.id]);
  assert.deepEqual(f.results,[{ error:"revoked" }]);
  f.state.status = "unavailable";
  const reopened = await f.reopen();
  await assert.rejects(reopened.open(),{ code:"unavailable" });
  assert.deepEqual(f.requests,[f.boot.id,f.extra.id]);
});

test("reconnect during a pending permission scan runs a follow-up and never transfers a pack",async t=>{
  const f = await setup(t);
  const entered = Promise.withResolvers(), resume = Promise.withResolvers();
  const calls = [];
  f.state.status = async id=>{
    calls.push(id);
    if (calls.length===1) {
      entered.resolve();
      await resume.promise;
    }
    return calls.length===3 ? "absent" : "current";
  };
  const first = f.monitor.revalidate();
  await entered.promise;
  const second = f.monitor.revalidate();
  assert.equal(first,second);
  resume.resolve();
  assert.deepEqual(await first,{ checked:2,blocked:1 });
  assert.deepEqual(calls,[f.boot.id,f.extra.id,f.boot.id,f.extra.id]);
  assert.deepEqual(f.results,[{ stale:false },{ error:"absent" }]);
  assert.deepEqual(f.requests,[f.boot.id,f.extra.id]);
});

test("an unavailable authority may leave a permitted stale copy and a retired account cancels pending checks",async t=>{
  const f = await setup(t);
  f.state.status = "unavailable";
  await f.monitor.revalidate();
  assert.deepEqual(f.results,[{ stale:true }]);
  const entered = Promise.withResolvers(), resume = Promise.withResolvers();
  f.state.status = async ()=>{
    entered.resolve();
    await resume.promise;
    return "revoked";
  };
  const pending = f.monitor.revalidate();
  await entered.promise;
  f.lifetime.abort();
  resume.resolve();
  assert.deepEqual(await pending,{ checked:0,blocked:0 });
  assert.deepEqual(f.results,[{ stale:true }]);
  f.state.status = "unavailable";
  const reopened = await f.reopen();
  const ready = await reopened.open();
  ready.release.disconnect();
  assert.deepEqual(f.requests,[f.boot.id,f.extra.id]);
});
