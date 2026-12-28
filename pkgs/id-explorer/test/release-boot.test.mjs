import assert from "node:assert/strict";
import test from "node:test";
import { serveBootPack } from "../graph/boot.mjs";
import { orderedReads, retainedMedia } from "../graph/ordered-reads.mjs";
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
