import assert from "node:assert/strict";
import test from "node:test";
import { serveBootPack } from "../graph/boot.mjs";
import { bootReader, prepareBootRelease } from "../src/release-boot.mjs";
import { key, setup } from "./release-fixture.mjs";

async function packed(t, route = "reviewed", owned) {
  const f = await setup(t, route, true, owned);
  const { graph, host, status, wasm, publish, payload } = f;
  const keys = await key();
  const signer = { role: "publisher", actor: "release", issued: Date.now(), key: keys.privateKey };
  const trust = { role: signer.role, actor: signer.actor, key: keys.publicKey };
  const read = hash => [...graph.values()].find(row => row.file.hash === hash)?.bytes;
  const access = { allowed: true };
  const authorize = () => access.allowed && "public";
  const opts = { host, signer, read, authorize, resolve: id => graph.get(id)?.file,
    release: { ...status.packet, bytes: wasm.bytes }, ...payload };
  const pack = await prepareBootRelease(opts);
  const server = { ...pack, variant: pack.plan.variant, trust, signer, read, authorize };
  const binding = await publish(pack.manifest);
  const reports = [], store = new Map(), requests = [];
  const client = { plan: pack.plan, store, trust, authorize, request(ids) {
    requests.push(ids);
    return serveBootPack(ids, server);
  } };
  const openBoot = bootReader(id => {
    assert.equal(id, pack.id);
    return client;
  }, row => reports.push(row));
  return { ...f, opts, access, pack, binding, client, openBoot, reports, store, requests };
}

for (const route of ["reviewed", "first-party", "service-roc"]) {
  test("signed boot release delivers exact artifact and demo on " + route, async t => {
    const f = await packed(t, route);
    const { pin, open, openBoot, binding, pack, requests, reports, demo, wasm, reads, status, access } = f;
    status.allowed = false;
    const cold = await open({}, { openBoot });
    assert.equal(cold.binding, binding.id);
    assert.notEqual(cold.manifest, pin.target);
    assert.equal(cold.bootBytes, pack.bundle.bytes.length);
    assert.equal(cold.source, null);
    assert.ok((await cold.checkDemo(demo.id)).summary.replayed);
    const before = await cold.run({ actions: [{ op: "view" }, { op: "snapshot" }] });
    assert.ok(before.ok);
    const warm = await open({}, { openBoot });
    assert.deepEqual((await warm.run({ actions: [{ op: "view" }, { op: "snapshot" }] })).results, before.results);
    assert.ok(!reads.includes(wasm.id) && !reads.includes(demo.id));
    assert.deepEqual(requests, [[wasm.id, demo.id].sort()]);
    assert.deepEqual(reports.map(row => [row.requests, row.cacheHits]), [[1, 0], [0, 2]]);
    assert.equal((await open({ pin }, { openBoot })).bootBytes, undefined);
    access.allowed = false;
    await assert.rejects(warm.checkDemo(demo.id), /demo-unavailable/);
    await assert.rejects(warm.run(), /release-unavailable/);
    await assert.rejects(open({}, { openBoot }), /release-unavailable/);
  });
}

test("a boot target cannot add source, substitute metadata or fall back after losing the name", async t => {
  const { open, opts, source, pack, client, requests, reads, wasm, hide, openBoot } = await packed(t);
  await assert.rejects(prepareBootRelease({ ...opts, authorRefs: [source.id] }), { code: "forbidden" });
  const changed = structuredClone(pack.plan);
  changed.wireBytes++;
  await assert.rejects(open({}, { openBoot: bootReader(() => ({ ...client, plan: changed })) }),
    /release-unavailable/);
  assert.deepEqual(requests, []);
  const request = client.request;
  client.request = async ids => {
    const reply = await request(ids);
    hide();
    return reply;
  };
  await assert.rejects(open({}, { openBoot }), /release-unavailable/);
  assert.equal(client.store.size, 0);
  assert.ok(!reads.includes(wasm.id));
});

test("one signed opening reports measured sizes, boot, worker phases and all three offline passes", async t => {
  const { open, openBoot, wasm, demo, reports, pack, store } = await packed(t);
  const joined = [];
  let observed = Promise.withResolvers();
  const options = { openBoot, observeReleaseSession(value) {
    joined.push(value);
    observed.resolve(value);
  }, releaseSourceLengths({ buildSha256, appId }) {
    assert.equal(buildSha256,pack.plan.variant.buildSha256);
    assert.equal(appId,pack.plan.variant.appId);
    return [12,34];
  } };
  for (const cache of ["cold","warm","partial"]) {
    if (cache === "partial") store.delete(wasm.file.hash);
    observed = Promise.withResolvers();
    const release = await open({},options);
    const transfer = reports.at(-1);
    const expectedWire = transfer.bootPackBytes;
    if (transfer.startup.fetch) transfer.startup.fetch.end = Number.NaN;
    transfer.requests = 1234;
    const checked = await release.checkDemo(demo.id);
    assert.equal(checked.summary.replayed,true);
    const sample = await observed.promise;
    assert.equal(sample.cache,cache);
    assert.equal(sample.variantHash,pack.plan.variant.variantHash);
    assert.equal(sample.buildSha256,release.buildSha256);
    assert.equal(sample.sizes.sourceFiles,2);
    assert.equal(sample.sizes.sourceBytes,46);
    assert.equal(sample.sizes.compiledBytes,wasm.bytes.length);
    assert.ok(sample.sizes.gzipBytes>0);
    assert.equal(sample.transfer.bootPackBytes,expectedWire);
    assert.equal(sample.transfer.transferredBytes,expectedWire);
    assert.equal(sample.transfer.requests,Number(cache!=="warm"));
    assert.equal(sample.transfer.cacheHits,cache==="warm" ? 2 : cache==="partial" ? 1 : 0);
    assert.equal(sample.demo.steps,1);
    assert.equal(sample.demo.graphBytes,0);
    assert.equal(sample.demo.graphPulls,0);
    assert.deepEqual(sample.demo.passes.map(row=>row.pass),["run","reload","replay"]);
    assert.ok(sample.demo.passes.every(row=>row.elapsedMs>=0 && row.graphBytes===0));
    for (const key of ["bootMs","workerVerificationMs","instantiateMs","initMs","firstViewMs"])
      assert.ok(Number.isFinite(sample.startup[key]) && sample.startup[key]>=0,key);
    for (const key of ["fetchMs","packVerificationMs"])
      if (cache==="warm") assert.equal(sample.startup[key],null);
      else assert.ok(Number.isFinite(sample.startup[key]) && sample.startup[key]>=0);
    assert.ok(Object.isFrozen(sample) && Object.isFrozen(sample.transfer) && Object.isFrozen(sample.demo.passes));
    assert.doesNotMatch(JSON.stringify(sample),/private|\.roc"|\.wasm|\.roc\/|left|signature|secret/);
    assert.ok((await release.checkDemo(demo.id)).summary.replayed);
  }
  assert.equal(joined.length,3);
});

test("a missing source inventory stays missing and telemetry failures cannot refuse a verified demo", async t => {
  const { open, openBoot, demo, pin } = await packed(t);
  const done = Promise.withResolvers();
  const options = { openBoot, observeReleaseSession(report) {
    done.resolve(report);
    throw Error("measurement sink offline");
  } };
  const release = await open({},options);
  const checked = await release.checkDemo(demo.id);
  assert.equal(checked.summary.restored,true);
  const report = await done.promise;
  assert.equal(report.sizes.sourceBytes,null);
  assert.equal(report.sizes.sourceFiles,null);
  assert.equal(release.current(),true);
  const extra = [];
  const direct = await open({pin},{...options, observeReleaseSession:row=>extra.push(row)});
  assert.ok((await direct.checkDemo(demo.id)).summary.replayed);
  assert.deepEqual(extra,[]);
});

test("session measurement cannot cross a changed variant, failed demo or revoked opening", async t => {
  const { open, openBoot, demo, hide, wasm } = await packed(t);
  const events = [], inventories = [];
  const options = { openBoot, observeReleaseSession:row=>events.push(row),
    releaseSourceLengths:()=>{ inventories.push(true); return [1]; } };
  const alternate = await open({},{...options,settingsHash:"f".repeat(64)});
  assert.ok((await alternate.checkDemo(demo.id)).summary.replayed);
  const release = await open({},options);
  await assert.rejects(release.checkDemo(wasm.id),/demo-unavailable/);
  assert.deepEqual(inventories,[]);
  const requested = Promise.withResolvers(), pending = Promise.withResolvers();
  const delayed = await open({},{...options,releaseSourceLengths() {
    requested.resolve();
    return pending.promise;
  }});
  assert.ok((await delayed.checkDemo(demo.id)).summary.replayed);
  await requested.promise;
  hide();
  pending.resolve([1]);
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(events,[]);
});
