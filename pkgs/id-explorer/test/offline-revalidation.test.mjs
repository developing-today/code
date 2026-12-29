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
  let notify, detached = false;
  const monitor = monitorOfflineAccess({ owner:"user",account:()=>f.state.account,
    watchAccess:callback=>{ notify=callback; return ()=>{ detached=true; }; },
    signal:lifetime.signal,cache:active,host:f.host,lookup:()=>f.record,pack:f.pack,authorized:()=>f.state.allowed });
  const results = [];
  monitor.watch(f.record.id,row=>results.push(row),lifetime.signal);
  return { ...f,reopen:()=>f.install(cache()),install,lifetime,monitor,results,notify,detached:()=>detached };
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
  assert.deepEqual(await f.notify(),{ checked:1,blocked:1 });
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
  assert.equal(f.detached(),true);
  resume.resolve();
  assert.deepEqual(await pending,{ checked:0,blocked:0 });
  assert.deepEqual(f.results,[{ stale:true }]);
  f.state.status = "unavailable";
  const reopened = await f.reopen();
  const ready = await reopened.open();
  ready.release.disconnect();
  assert.deepEqual(f.requests,[f.boot.id,f.extra.id]);
});

test("visible releases are checked first and background pins still learn authoritative denials",async t=>{
  const a = await fixture(t), b = await fixture(t);
  const cache = a.cache();
  for (const app of [a,b]) {
    const install = await app.install(cache);
    await install.advance();
    await install.advance();
  }
  const lifetime = new AbortController();
  t.after(()=>lifetime.abort());
  const seen = [];
  a.state.status = id=>{
    seen.push(id);
    return id===a.boot.id ? "revoked" : "current";
  };
  const monitor = monitorOfflineAccess({
    owner:"user",account:()=>a.state.account,signal:lifetime.signal,cache,
    lookup:id=>id===a.record.id?a.record:b.record,authorized:()=>true,
    pack:id=>[a.boot.id,a.extra.id].includes(id)?a.pack(id):b.pack(id),
  });
  monitor.watch(b.record.id,()=>{},lifetime.signal);
  assert.deepEqual(await monitor.revalidate(),{ checked:2,blocked:1 });
  assert.deepEqual(seen,[b.boot.id,b.extra.id,a.boot.id,a.extra.id]);
  a.state.status = "unavailable";
  await assert.rejects((await a.install(cache)).open(),{ code:"unavailable" });
  const other = await (await b.install(cache)).open();
  other.release.disconnect();
});

function failNextInventory(f) {
  const entered = Promise.withResolvers(), resume = Promise.withResolvers();
  const read = f.objects.get.bind(f.objects);
  let attempts = 0;
  f.objects.get = async key=>{
    if (key.endsWith(":inventory") && ++attempts===1) {
      entered.resolve();
      await resume.promise;
      throw Error("temporary read failure");
    }
    return read(key);
  };
  return { entered:entered.promise, resume:resume.resolve, attempts:()=>attempts };
}

test("a reconnect during a failed inventory read still persists a late denial without a download",async t=>{
  const f = await setup(t);
  const read = failNextInventory(f);
  const calls = [];
  f.state.status = id=>{
    calls.push(id);
    return id===f.extra.id ? "revoked" : "current";
  };
  const first = f.monitor.revalidate();
  await read.entered;
  assert.equal(f.notify(),first);
  assert.equal(f.notify(),first);
  read.resume();
  assert.deepEqual(await first,{ checked:1,blocked:2 });
  assert.deepEqual(f.results,[{ error:"cache-unavailable" },{ error:"revoked" }]);
  assert.deepEqual(calls,[f.boot.id,f.extra.id]);
  f.state.status = "unavailable";
  await assert.rejects((await f.reopen()).open(),{ code:"unavailable" });
  assert.deepEqual(f.requests,[f.boot.id,f.extra.id]);
});

test("a failed inventory read cannot retry by itself or revive a retired account",async t=>{
  for (const retire of ["none","abort","switch"]) {
    const f = await setup(t);
    const read = failNextInventory(f);
    const pending = f.notify();
    await read.entered;
    if (retire!=="none") {
      assert.equal(f.notify(),pending);
      if (retire==="abort") f.lifetime.abort();
      else f.state.account = "other";
    }
    read.resume();
    assert.deepEqual(await pending,{ checked:0,blocked:retire==="none"?1:0 });
    assert.deepEqual(f.results,retire==="none"?[{ error:"cache-unavailable" }]:[]);
    assert.equal(read.attempts(),1);
    assert.deepEqual(f.requests,[f.boot.id,f.extra.id]);
  }
});
