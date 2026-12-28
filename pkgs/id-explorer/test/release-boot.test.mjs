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
