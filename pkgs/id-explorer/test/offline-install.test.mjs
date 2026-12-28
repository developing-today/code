import assert from "node:assert/strict";
import test from "node:test";
import { assembleBundle } from "../graph/bundle.mjs";
import { digest } from "../graph/pack.mjs";
import { loadBootPack, serveBootPack } from "../graph/boot.mjs";
import { createBootCache, removeBootCache } from "../graph/boot-cache.mjs";
import { resolveCachePolicy } from "../graph/cache-policy.mjs";
import { prepareBootRelease } from "../src/release-boot.mjs";
import { offlinePlan, offlineInstallation, lastInstallation, removeInstallation } from "../src/offline-install.mjs";
import { accountKey } from "./graph-boot-cache-fixture.mjs";
import { key, encode, file, setup } from "./release-fixture.mjs";

async function fixture(t) {
  const f = await setup(t,"reviewed",true);
  const { graph, host, status, wasm, publish, payload, query } = f;
  const keys = await key();
  const signer = { role:"publisher", actor:"release", issued:Date.now(), key:keys.privateKey };
  const trust = { role:signer.role, actor:signer.actor, key:keys.publicKey };
  const read = hash => [...graph.values()].find(row=>row.file.hash===hash)?.bytes;
  const authorize = () => "public";
  const boot = await prepareBootRelease({ host, signer, read, authorize, resolve:id=>graph.get(id)?.file,
    release:{ ...status.packet, bytes:wasm.bytes }, ...payload });
  const variant = boot.plan.variant;
  const binding = await publish(boot.manifest);
  const late = file("late.txt",encode("required after startup"),"text");
  const bundle = await assembleBundle({ signer, authorize, target:"web",
    items:[{ object:late.id, file:late.file, bytes:late.bytes }] });
  const plan = { variant, target:"web", hash:bundle.hash, wireBytes:bundle.bytes.length,
    rows:[{ object:late.id, file:late.file }] };
  const extra = { id:digest(encode(JSON.stringify(["id.boot/v1",plan]))), plan, bundle };
  const exact = { ...query,pin:{ binding:binding.id,target:boot.manifest.id } };
  const record = offlinePlan({ query:exact, variant, boot:boot.id, late:[extra.id] });
  const packs = new Map([[boot.id,boot],[extra.id,extra]]);
  const requests = [], objects = new Map(), secret = await accountKey();
  const state = { hold:false, allowed:true, account:"user", status:"current" };
  const policy = resolveCachePolicy({ user:{ label:"choice", settings:{ pin:true,allowStale:true,retainMs:60_000 } } });
  function cache(deviceBytes=1<<20) {
    return createBootCache({ owner:"user", upstream:"catalog", key:secret, objects, deviceBytes,
      account:()=>state.account, status:()=>state.status, exclusive:(_,run)=>run(),
      policy, expectedVersion:()=>policy.version, allowPin:()=>true });
  }
  const pack = id => {
    const item = packs.get(id);
    return { ...item, variant, trust, authorize, request: ids => {
      requests.push(id);
      if (state.hold) throw Error("interrupted");
      return serveBootPack(ids,{ ...item, variant, trust, authorize, signer, read });
    } };
  };
  async function evictUnrelated() {
    const budget = boot.plan.rows.reduce((n,row)=>n+row.file.size,late.bytes.length+4);
    for (const text of ["xxxx","yyyy"]) {
      const item = file("other",encode(text));
      const bundle = await assembleBundle({ signer, authorize, target:"web",
        items:[{ object:item.id, file:item.file, bytes:item.bytes }] });
      const other = { ...variant, appId:"other" };
      const plan = { variant:other, target:"web", hash:bundle.hash, wireBytes:bundle.bytes.length,
        rows:[{ object:item.id, file:item.file }] };
      const id = digest(encode(JSON.stringify(["id.boot/v1",plan])));
      const server = { id, plan, variant:other, trust, authorize, bundle };
      const result = await loadBootPack({ ...server, cache:cache(budget), store:new Map(),
        request:ids=>serveBootPack(ids,server) });
      assert.equal(result.cache.evictions,text==="xxxx"?0:1);
    }
  }
  const install = (cacheHandle=cache(), changes) => offlineInstallation(record.id,{
    host, cache:cacheHandle, pack, lookup:()=>record, authorized:row=>state.allowed && row.id===record.id, ...changes,
  });
  status.allowed = false;
  return { ...f, cache, install, objects, state, record, boot, extra, late, requests, pack, evictUnrelated };
}

test("preview the entire minimum set before transfer and resume after a late-pack interruption", async t => {
  const { install, late, boot, extra, requests, objects, state, host } = await fixture(t);
  const first = await install();
  const preview = await first.inspect();
  assert.equal(preview.state,"missing-boot");
  assert.equal(preview.required,2);
  assert.equal(preview.requiredBytes,boot.plan.rows.reduce((n,row)=>n+row.file.size,late.bytes.length));
  assert.equal(preview.missingBytes,preview.requiredBytes);
  assert.deepEqual(preview.missingLate,[extra.id]);
  await assert.rejects(first.open(),{ code:"offline-incomplete" });
  assert.deepEqual(requests,[]);
  const step = await first.advance();
  const held = new Set(objects.keys());
  assert.equal(step.state,"missing-late");
  assert.equal(step.missingBytes,late.bytes.length);
  assert.equal(step.completed,1);
  await assert.rejects(first.open(),{ code:"offline-incomplete" });
  state.hold = true;
  await assert.rejects(first.advance(),/interrupted/);
  state.hold = false;
  const restarted = await install();
  assert.equal((await restarted.inspect()).state,"missing-late");
  assert.equal((await restarted.advance()).state,"pinned");
  assert.deepEqual(requests,[boot.id,extra.id,extra.id]);
  const opened = await restarted.open();
  t.after(opened.release.disconnect);
  assert.equal(opened.state,"ready");
  assert.deepEqual((await opened.readLate(extra.id,late.id)).bytes,late.bytes);
  await assert.rejects(opened.readLate(extra.id,boot.id),{ code:"offline-denied" });
  const missing = [...objects.keys()].find(key=>!held.has(key));
  assert.ok(missing);
  const interrupted = await install(undefined,{ host:{ ...host, read(key) {
    objects.delete(missing);
    return host.read(key);
  } } });
  await assert.rejects(interrupted.open(),{ code:"offline-incomplete" });
  assert.equal((await restarted.inspect()).state,"missing-late");
  await assert.rejects(restarted.open(),{ code:"offline-incomplete" });
  await assert.rejects(opened.readLate(extra.id,late.id),{ code:"missing" });
  assert.equal((await restarted.advance()).state,"pinned");
  assert.deepEqual(requests,[boot.id,extra.id,extra.id,extra.id]);
});

test("last use and exact playback retain the release and late hashes when a floating label advances", async t => {
  const { install, cache, state, record, publish, query, manifest, open, late, extra,
    requests, demo, hide, evictUnrelated } = await fixture(t);
  const first = await install();
  await first.advance();
  await first.advance();
  assert.equal(await lastInstallation(cache(),query),null);
  const run = await first.open({ remember:true });
  t.after(run.release.disconnect);
  const actions = [{ op:"touch",participant:2,text:"left" },{ op:"view" },{ op:"snapshot" }];
  const before = await run.release.run({ actions });
  assert.ok(before.ok);
  run.release.disconnect();
  const newer = await publish(manifest,"2");
  assert.equal((await open({ version:null })).binding,newer.id);
  await evictUnrelated();
  const remembered = await lastInstallation(cache(),query);
  assert.equal(remembered,record.id);
  state.status = "unavailable";
  const historical = await (await install()).open();
  t.after(historical.release.disconnect);
  assert.ok(historical.stale);
  assert.equal(historical.release.binding,record.query.pin.binding);
  assert.equal(historical.release.manifest,record.query.pin.target);
  assert.ok((await historical.release.checkDemo(demo.id)).summary.replayed);
  const after = await historical.release.run({ actions,replay:before.events });
  assert.ok(after.ok);
  assert.deepEqual(after.results,before.results);
  assert.deepEqual((await historical.readLate(extra.id,late.id)).bytes,late.bytes);
  assert.equal(requests.length,2);
  hide();
  await assert.rejects(historical.release.run(),/release-unavailable/);
  await assert.rejects(first.open(),/release-unavailable/);
});

test("a cumulative quota, altered closure or denied record blocks acquisition before a body request", async t => {
  const { cache, install, boot, requests, record, state } = await fixture(t);
  const exactBoot = boot.plan.rows.reduce((n,row)=>n+row.file.size,0);
  const small = await install(cache(exactBoot));
  assert.equal((await small.inspect()).state,"storage-pressure");
  await assert.rejects(small.advance(),{ code:"cache-quota" });
  await assert.rejects(install(cache(),{ lookup:()=>({ ...record,late:[] }) }),{ code:"offline-plan" });
  assert.throws(()=>offlinePlan({ ...record,late:[record.boot] }),{ code:"offline-plan" });
  state.allowed = false;
  await assert.rejects(install(),{ code:"offline-denied" });
  assert.deepEqual(requests,[]);
});

test("removing a retracted installation clears its bookmark and preserves an independent manual pin", async t => {
  const { install, cache, requests, record, state, query, pack, boot } = await fixture(t);
  const first = await install();
  await first.advance();
  await first.advance();
  const opened = await first.open({ remember:true });
  t.after(opened.release.disconnect);
  const manual = { ...pack(boot.id), store:new Map(), cache:cache(), cacheIntent:"install" };
  assert.equal((await loadBootPack(manual)).transfer.requests,0);
  state.account = "other";
  await assert.rejects(lastInstallation(cache(),query),{ code:"forbidden" });
  await assert.rejects(removeInstallation(cache(),record),{ code:"forbidden" });
  await assert.rejects(opened.release.run(),/release-unavailable/);
  state.account = "user";
  state.status = "revoked";
  await assert.rejects(first.inspect(),{ code:"revoked" });
  state.status = "unavailable";
  await assert.rejects(first.open(),{ code:"unavailable" });
  state.allowed = false;
  assert.deepEqual(await removeInstallation(cache(),record),{ removed:1,cleanupPending:0 });
  assert.equal(await lastInstallation(cache(),query),null);
  state.status = "current";
  assert.ok((await loadBootPack({ ...manual,cacheIntent:"inspect" })).pinned);
  await assert.rejects(loadBootPack({ ...manual,cacheIntent:"open",store:new Map(),
    installation:record.id,offline:true }),{ code:"offline-incomplete" });
  assert.ok(await removeBootCache(cache(),{ id:boot.id }));
  assert.equal(requests.length,2);
});
