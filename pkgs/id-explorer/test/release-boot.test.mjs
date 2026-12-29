import assert from "node:assert/strict";
import test from "node:test";
import { serveBootPack } from "../graph/boot.mjs";
import { orderedReads, retainedMedia } from "../graph/ordered-reads.mjs";
import { bootReader, prepareBootRelease } from "../src/release-boot.mjs";
import { releaseSessionMeter } from "../src/release-session.mjs";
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

test("the dashboard accounts for each verified delivery once and keeps partial caches separate", async t => {
  const { host, status, open, openBoot, wasm, demo, reports, store, pack } = await packed(t);
  const access = new AbortController(), samples = [];
  const sessionMeter = releaseSessionMeter({ record: status.packet.record, budget: host.budget, demo: demo.id,
    signal: access.signal, allowed: () => true, publish(tags, row) {
      samples.push({ tags, row });
      throw Error("offline");
    } });
  for (const cache of ["cold", "warm", "partial"]) {
    if (cache === "partial") store.delete(wasm.file.hash);
    const release = await open({}, { openBoot, sessionMeter });
    const observed = reports.at(-1);
    for (let i = 0; i < 2; ++i) assert.ok((await release.checkDemo(demo.id)).summary.replayed);
    const report = sessionMeter[cache]();
    assert.equal(report.n, 3);
    assert.equal(report.tags.variantHash, pack.plan.variant.variantHash);
    assert.equal(report.tags.cache, cache);
    assert.equal(report.totals.requests, observed.requests);
    assert.equal(report.totals.transferredBytes, observed.transferredBytes);
    assert.equal(report.totals.cacheHits, observed.cacheHits);
    assert.equal(report.metrics.bootMs.n, 1);
    assert.equal(report.metrics.verificationMs.n, 3);
    assert.equal(report.metrics.packVerificationMs.n, Number(cache !== "warm"));
    assert.equal(report.metrics.firstInteractiveMs.n, 0);
    const rows = samples.filter(v => v.tags.cache === cache).map(v => v.row);
    assert.deepEqual(rows.map(r => r.demoPass), ["run", "reload", "replay"]);
    assert.equal(rows[0].bootPackBytes, observed.bootPackBytes);
    assert.ok(rows[0].bootMs >= (rows[0].fetchMs ?? 0));
    for (const { demoPass } of rows) {
      const summary = report.demo[demoPass];
      assert.equal(summary.n, 1);
      assert.equal(summary.metrics.requests.n, Number(demoPass === "run"));
      assert.equal(summary.metrics.bootMs.n, Number(demoPass === "run"));
    }
  }
  assert.doesNotMatch(JSON.stringify(samples), /left|signature|secret|content\//);
  access.abort();
  assert.throws(() => sessionMeter.cold());
  assert.ok((await (await open({}, { openBoot, sessionMeter })).checkDemo(demo.id)).summary.restored);
  assert.equal(samples.length, 9);
});

test("a release meter cannot mix scripts, variants, budget sources or withdrawn writes", async t => {
  const { status, host, open, openBoot, demo, wasm } = await packed(t);
  const controls = { record: status.packet.record, budget: host.budget, demo: demo.id, allowed: () => true,
    signal: new AbortController().signal };
  for (const override of [{ demo: wasm.id }, { settingsHash: "e".repeat(64) },
    { budget: { source: "other" } }, { allowed: action => action === "aggregate" }]) {
    const sessionMeter = releaseSessionMeter({ ...controls, ...override });
    const release = await open({}, { openBoot, sessionMeter });
    assert.ok((await release.checkDemo(demo.id)).summary.restored);
    for (const cache of ["cold", "warm", "partial"]) assert.equal(sessionMeter[cache]().n, 0);
  }
  const sessionMeter = releaseSessionMeter({ ...controls, allowed: action => action === "write" });
  const release = await open({}, { openBoot, sessionMeter });
  assert.ok((await release.checkDemo(demo.id)).summary.restored);
  assert.throws(() => sessionMeter.warm());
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

test("a signed boot supplies eligible demo bytes by object and content hash under the original lease", async t => {
  const f = await packed(t);
  const { openBoot, pack, wasm, demo, source, access } = f;
  let current = true, network = 0;
  const delivery = await openBoot({ id: pack.id, variant: pack.plan.variant, artifact: wasm.id,
    demos: [demo.id], source: source.id, approved: () => current });
  const held = retainedMedia(delivery, pack.plan.rows.filter(row => row.object === demo.id));
  const cache = new Map();
  const read = orderedReads({ scope: "account-1", policy: "private-v1", cache, held,
    node: "here", current: () => current, authorize: () => true, canForward: () => true,
    authority: () => "home", verify: () => false, upstreams: [{ id: "home", send() {
      network++;
      throw Error("no transport during this read");
    } }] });
  assert.equal(f.requests.length, 1);
  for (const ref of [demo.id, demo.file.hash]) {
    const a = await read({ ref });
    assert.equal(a.status, "ok");
    assert.equal(a.from, "boot");
    assert.equal(a.value.ref, demo.file.hash);
    assert.equal(a.evidence.object, demo.id);
    assert.equal(a.evidence.hash, demo.file.hash);
    assert.equal(a.evidence.policy, "private-v1");
    assert.equal(a.evidence.args.ref, ref);
    assert.deepEqual(new TextEncoder().encode(a.value.data), demo.bytes);
  }
  assert.equal(cache.size, 0);
  access.allowed = false;
  assert.equal((await read({ ref: demo.id })).status, "unavailable");
  access.allowed = true;
  const broken = demo.bytes.slice();
  broken[0] ^= 1;
  f.store.set(demo.file.hash, broken);
  assert.equal((await read({ ref: demo.file.hash })).status, "unavailable");
  current = false;
  assert.equal((await read({ ref: demo.id })).status, "denied-by-classification");
  assert.equal(network, 0);
  assert.equal(cache.size, 0);
  assert.equal(f.requests.length, 1);
});
