import assert from "node:assert/strict";
import test from "node:test";
import { createRequire } from "node:module";
import { digest } from "../graph/pack.mjs";
import { checkedGraphFile, observationStore, observeGraphFile, reviewObservations } from "../src/graph-provenance.mjs";
import { releaseBindingEvidence } from "../src/named-release.mjs";
import { encode, file, key, setup, owner } from "./release-fixture.mjs";

const id = text => digest(encode(text));

function memory() {
  const data = new Map();
  return {
    get(k) {
      const bytes = data.get(k);
      return bytes ? { size: bytes.length, arrayBuffer: () => bytes.slice().buffer } : null;
    },
    put(k, bytes, options) {
      assert.equal(options.onlyIf.etagDoesNotMatch, "*");
      if (!data.has(k)) data.set(k, bytes.slice());
    },
  };
}

async function fixture(bucket = memory()) {
  const item = file("private/source", encode("canonical file"));
  const scope = id("partition");
  const subject = { scope, object: item.id, hash: item.file.hash };
  const store = observationStore(bucket, scope);
  const people = new Map();
  const policy = {
    maxBytes: 256, visible: () => true, retain: () => true,
    trust(record) {
      const person = people.get(record.actor);
      return person && person.grant === record.grant && scope === record.scope &&
        person.operations.includes(record.operation) ? person.publicKey : null;
    },
  };
  async function add(actor, operations) {
    const { publicKey, privateKey } = await key();
    const grant = id(actor);
    people.set(actor, { publicKey, grant, operations });
    return { actor, key: privateKey, grant, scope };
  }
  const uploader = await add("author", ["upload"]);
  const left = await add("replica-a", ["pull", "hold"]);
  const right = await add("replica-b", ["pull", "serve"]);
  async function write(signer, op, parents = []) {
    const packet = await observeGraphFile(item, op, parents, signer, policy);
    return store.retain(packet, subject, policy);
  }
  return { item, store, people, policy, subject, uploader, left, right, write,
    audit: (ids, source = store) => reviewObservations(subject, ids, source, policy) };
}

test("workerd R2 retains one upload, parallel pulls and a converging receipt across reader restart", async t => {
  const require = createRequire(import.meta.url);
  const { Miniflare } = createRequire(require.resolve("wrangler"))("miniflare");
  const mf = new Miniflare({ modules: true, script: "export default { fetch() { return new Response(null); } };",
    r2Buckets: ["PRIVATE"] });
  t.after(() => mf.dispose());
  const bucket = await mf.getR2Bucket("PRIVATE");
  const { audit, write, subject, uploader, left, right } = await fixture(bucket);
  const upload = await write(uploader, "upload");
  const a = await write(left, "pull", [upload]);
  const b = await write(right, "pull", [upload]);
  const held = await write(left, "hold", [b, a]);
  const served = await write(right, "serve", [held]);
  const reopened = observationStore(await mf.getR2Bucket("PRIVATE"), subject.scope);
  const result = await audit([served], reopened);
  assert.equal(result.status, "verified");
  assert.equal(result.observations.length, 5);
  assert.deepEqual(result.observations[1].previous, [a, b].sort());
  assert.equal(result.observations.at(-1).actor, "author");
  assert.equal(result.observations.at(-1).operation, "upload");
  assert.ok(result.observations.every(o => o.at > 0 && o.object === subject.object && o.hash === subject.hash));
  assert.equal(JSON.stringify(result).includes("private/source"), false);
  assert.equal(Object.hasOwn(result, "available"), false);
  assert.equal((await bucket.list()).objects.length, 5);
  assert.equal(await observationStore(bucket, id("other")).load(upload), null);
});

test("partial histories stay partial and denied edges disclose no actor, ID or upstream", async () => {
  const { audit, write, store, policy, uploader, left } = await fixture();
  assert.deepEqual(await audit([]), { status: "unsigned" });
  const upload = await write(uploader, "upload");
  const pull = await write(left, "pull", [upload, id("gap")]);
  const seen = await audit([pull]);
  assert.equal(seen.status, "missing");
  assert.deepEqual(seen.observations.find(x => x.id === id("gap")), { id: id("gap"), status: "missing" });
  assert.equal((await audit([pull], { ...store, load() { throw Error("offline"); } })).status, "unavailable");
  policy.visible = (_, ref) => ref !== upload;
  assert.deepEqual(await audit([pull]), { status: "withheld" });
  policy.visible = () => true;
  assert.deepEqual(await audit([pull], { ...store, async load(ref) {
    if (ref === upload) policy.visible = (_, target) => target !== pull;
    return store.load(ref);
  } }), { status: "withheld" });
});

test("a valid file does not authorize a peer, grant, action, scope or replacement signature", async () => {
  const { item, store, audit, policy, subject, uploader, left, people } = await fixture();
  const observe = (signer, op = "upload") => observeGraphFile(item, op, [], signer, policy);
  await assert.rejects(observe({ ...uploader, key: left.key }));
  await assert.rejects(observe({ ...uploader, grant: left.grant }));
  await assert.rejects(observe({ ...uploader, scope: id("foreign") }));
  await assert.rejects(observe({ ...left, actor: "unknown" }, "pull"));
  await assert.rejects(observe(left));
  const packet = await observe(uploader);
  const upload = await store.retain(packet, subject, policy);
  await assert.rejects(store.retain(packet, { ...subject, object: id("other") }, policy));
  await assert.rejects(store.retain(packet, { ...subject, hash: id("other") }, policy));
  const forged = JSON.parse(new TextDecoder().decode(packet.bytes));
  forged.signature = "00".repeat(64);
  const bytes = encode(JSON.stringify(forged));
  await assert.rejects(store.retain({ id: digest(bytes), bytes }, subject, policy));
  const forgedRead = await audit([digest(bytes)], { ...store, load: () => bytes });
  assert.equal(forgedRead.status, "broken");
  assert.equal("actor" in forgedRead.observations[0], false);
  people.delete("author");
  assert.equal((await audit([upload])).status, "broken");
});

test("wrong or replaced bytes, oversized reads, unsigned extras and missing readback are refused", async () => {
  const { item, uploader, policy, subject } = await fixture();
  assert.throws(() => checkedGraphFile(item.id, item, 0));
  assert.throws(() => checkedGraphFile(item.id, { ...item, bytes: new Uint8Array(item.bytes.length) }, 256));
  assert.throws(() => checkedGraphFile(item.id, { ...item, file: { ...item.file, label: "substitute" } }, 256));
  const packet = await observeGraphFile(item, "upload", [], uploader, policy);
  const store = observationStore({ put() {}, get: () => null }, subject.scope);
  await assert.rejects(store.retain(packet, subject, policy));
  const forged = JSON.parse(new TextDecoder().decode(packet.bytes));
  forged.record.role = "owner";
  const bytes = encode(JSON.stringify(forged));
  const saved = observationStore(memory(), subject.scope);
  await assert.rejects(saved.retain({ id: digest(bytes), bytes }, subject, policy));
  policy.retain = () => false;
  await assert.rejects(saved.retain(packet, subject, policy));
  assert.equal(await saved.load(packet.id), null);
});

test("binding audit uses the committed authority, preserves a legitimate rebind and keeps actor access private", async t => {
  const { host, query, pin, publish, status, row, source } = await setup(t);
  assert.deepEqual(await releaseBindingEvidence(query, host), { status: "withheld" });
  const audit = (input = query, overrides) => releaseBindingEvidence(input, { ...host, auditAllowed: () => true, ...overrides });
  const original = await audit();
  assert.equal(original.status, "verified");
  assert.equal(original.actor, owner);
  assert.equal(original.grant, null);
  assert.equal(original.at, row.receipt.event.timestamp);
  assert.equal(original.binding, pin.binding);
  assert.equal(original.object, pin.target);
  const moved = await publish(source);
  assert.equal((await audit()).binding, moved.id);
  assert.deepEqual(await audit({ ...query, pin }), original);
  assert.deepEqual(await audit({ ...query, pin }, { home: "f".repeat(64) }), { status: "unavailable" });
  let active = true;
  assert.deepEqual(await audit(query, { auditAllowed: () => active,
    resolve(input) { active = false; return host.resolve(input); } }), { status: "withheld" });
  status.eligible = false;
  assert.deepEqual(await audit(), { status: "unavailable" });
});
