import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { admitNamedRelease, isNamedRelease, releaseManifest } from "../src/named-release.mjs";
import { recordId } from "../src/namespace-delegates.mjs";
import { appGenesis } from "../src/payments/app-admission.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { AppCustody } from "../src/payments/app-custody.mjs";
import { sign as signApp, verifies } from "../src/payments/signing.mjs";
import { encode, file, hex, key, owner, setup, sha } from "./release-fixture.mjs";

test("an approved name opens only its pinned Wasm, verifies authored demos and stops on hide", async t => {
  const { open, demo, pin, wasm, status, hide, reissue } = await setup(t);
  const release = await open({ version: "1.0.0" });
  assert.equal(isNamedRelease(release), true);
  assert.equal(isNamedRelease({ ...release }), false);
  assert.equal(release.binding, pin.binding);
  assert.equal(release.manifest, pin.target);
  assert.equal(release.artifact, wasm.id);
  assert.equal(release.compiledBytes, wasm.bytes.length);
  assert.equal(release.sourceLabel, "source not available");
  assert.equal(release.source, null);
  await assert.rejects(release.readSource(), /release-unavailable/);
  assert.ok(Object.isFrozen(release.demos));
  const before = status.workers;
  await assert.rejects(release.run({ bytes: wasm.bytes }), /release-unavailable/);
  await assert.rejects(release.run({ record: status.packet.record }), /release-unavailable/);
  await assert.rejects(release.checkDemo(wasm.id), /demo-unavailable/);
  assert.equal(status.workers, before);
  status.packet = await reissue({ expires: Date.now() + 120_000 });
  const { summary } = await release.checkDemo(demo.id);
  assert.ok(summary.replayed && summary.restored && summary.touchCommands === 1);
  const result = await release.run({ actions: [{ op: "view" }] });
  assert.ok(result.ok && result.metering.fuel > 0);
  hide();
  await Promise.resolve();
  assert.equal(release.signal.aborted, true);
  await assert.rejects(open(), /release-unavailable/);
  await assert.rejects(release.run(), /release-unavailable/);
});

test("names can move independently of immutable history, current approval and eligibility", async t => {
  const { open, pin, publish, manifest, status, reissue, graph, payload, host, wasm } = await setup(t);
  const initial = await open();
  const { object } = await captureDemo({ ...status.packet, bytes: wasm.bytes }, host,
    { seed: "4", actions: [{ op: "input", text: "alternate", participant: 1 }] });
  graph.set(object.id, object);
  const moved = await publish(releaseManifest({ ...payload, demos: [object.id] }));
  assert.equal(initial.current(), false);
  assert.equal((await open()).binding, moved.id);
  assert.deepEqual((await open()).demos, [object.id]);
  assert.deepEqual((await open({ pin })).demos, payload.demos);
  await assert.rejects(open({ pin: { ...pin, target: digest(encode("wrong")) } }), /release-unavailable/);
  await assert.rejects(open({ version: "2", pin }), /release-unavailable/);
  const newer = await publish(manifest, "2");
  assert.equal((await open({ version: null })).binding, newer.id);
  assert.equal((await open()).binding, moved.id);
  const old = await open({ pin });
  status.packet = await reissue({ approval: sha("new decision") });
  await assert.rejects(old.run(), /release-unavailable/);
  assert.ok(old.signal.aborted);
  await assert.rejects(open({ pin }), /release-unavailable/);
  status.packet = await reissue({});
  status.eligible = false;
  await assert.rejects(open({ pin }), /release-unavailable/);
});

test("a protected link never leaks via source labels or a grant changed during transfer", async t => {
  const { source, status, notices, reads, graph, open } = await setup(t, "first-party", true);
  status.allowed = false;
  const denied = await open();
  assert.equal(denied.sourceLabel, "source not available");
  assert.equal(JSON.stringify(denied).includes(source.id), false);
  assert.equal(reads.includes(source.id), false);
  assert.equal(notices.at(-1), "denied");
  status.allowed = true;
  const unavailable = await open({}, { read: id => id === source.id ? { status: "unavailable" } : graph.get(id) });
  assert.equal(unavailable.source, null);
  assert.equal(notices.at(-1), "unavailable");
  let interrupt = false;
  const allowed = await open({}, { async read(id) {
    if (id === source.id && interrupt) {
      await Promise.resolve();
      status.allowed = false;
    }
    return graph.get(id);
  } });
  assert.equal(allowed.source, source.id);
  const first = await allowed.readSource();
  first.bytes.fill(0);
  assert.deepEqual((await allowed.readSource()).bytes, source.bytes);
  interrupt = true;
  await assert.rejects(allowed.readSource(), /release-unavailable/);
  assert.ok(allowed.signal.aborted);
});

test("the isolated service receipt pins the original source descriptor, artifact and build evidence", async t => {
  const { open, graph, source, host, wasm, publish, payload, status } = await setup(t, "service-roc", true);
  const release = await open();
  assert.equal(release.route, "service-roc");
  assert.equal(release.artifact, status.packet.artifact);
  assert.equal((await release.readSource()).id, source.id);
  assert.equal((await release.run({ actions: [{ op: "snapshot" }] })).ok, true);
  const denied = await open({}, { sourceAllowed: () => false });
  assert.equal(denied.source, null);
  assert.equal(denied.artifact, wasm.id);
  const evidence = host.buildEvidence(status.packet.build);
  await assert.rejects(open({}, { buildEvidence: () => ({ ...evidence, bytes: evidence.bytes.slice(1) }) }),
    /release-unavailable/);
  // Same source bytes under a different descriptor must not be substitutable,
  // including when the viewer cannot inspect the protected backing source.
  const renamed = file("apps/other/web/main.roc", source.bytes, "text");
  graph.set(renamed.id, renamed);
  await publish(releaseManifest({ ...payload, source: renamed.id }));
  await assert.rejects(open({}, { sourceAllowed: () => false }), /release-unavailable/);
});

test("a trusted lookup alone cannot authorize fabricated namespace or admission proof", async t => {
  const { open, reads, row, status, reissue } = await setup(t);
  const original = structuredClone(row);
  for (const change of [
    r => { r.signed.signature = "f".repeat(128); },
    r => { r.receipt.receipt.signature = "e".repeat(128); },
    r => { r.chain = [digest(encode("grant"))]; },
    r => { r.signed.event.path = "elsewhere"; },
  ]) {
    const bad = structuredClone(original);
    change(bad);
    const { signed, receipt, chain } = bad;
    bad.id = recordId({ signed, receipt, chain });
    await assert.rejects(open({}, { resolve: () => bad, current: () => true }), /release-unavailable/);
  }
  await assert.rejects(open({}, { home: "f".repeat(64) }), /release-unavailable/);
  await assert.rejects(open({}, { ceiling: () => "unknown" }), /release-unavailable/);
  await assert.rejects(open({ name: "../other" }), /release-unavailable/);
  assert.deepEqual(reads, []);
  for (const proof of [
    { ...status.packet, signature: new Uint8Array(64) },
    await reissue({ expires: Date.now() - 1 }),
    await reissue({ route: "unreviewed" }),
    await reissue({ libraries: [{ id: "clock", sha256: sha("unpinned") }] }),
    await reissue({ publisher: "someone-else" }),
  ]) await assert.rejects(open({}, { admission: () => proof }), /release-unavailable/);
  await assert.rejects(open({}, { status: () => "suspended" }), /release-unavailable/);
});

test("verify every graph object and release variant, including a grant or name lost in flight", async t => {
  const { open, graph, wasm, source, demo, payload, manifest, publish, hide } = await setup(t, "reviewed", true);
  for (const target of [wasm, source, demo, manifest]) {
    const corrupt = target.bytes.slice();
    corrupt[0] ^= 1;
    await assert.rejects(open({}, { read: id => id === target.id ? { ...target, bytes: corrupt } : graph.get(id) }),
      /release-unavailable/);
  }
  assert.throws(() => releaseManifest({ ...payload, demos: [] }), /release-unavailable/);
  assert.throws(() => releaseManifest({ ...payload, demos: [demo.id, demo.id] }), /release-unavailable/);
  assert.throws(() => releaseManifest({ ...payload, source: wasm.id }), /release-unavailable/);
  const changed = JSON.parse(new TextDecoder().decode(demo.bytes));
  changed.release.evidence = sha("someone else's approval");
  const forged = file(demo.file.label, encode(JSON.stringify(changed)), "record");
  graph.set(forged.id, forged);
  await publish(releaseManifest({ ...payload, demos: [forged.id] }));
  await assert.rejects(open(), /release-unavailable/);
  await publish(manifest);
  await assert.rejects(open({}, { async read(id) {
    if (id === source.id) await publish(manifest);
    return graph.get(id);
  } }), /release-unavailable/);
  await assert.rejects(open({}, { read(id) {
    if (id === wasm.id) { hide(); hide(false); }
    return graph.get(id);
  } }), /release-unavailable/);
  const fresh = await open();
  assert.equal(fresh.current(), true);
});

async function identityFixture(t) {
  const fixture = await setup(t, "reviewed", true);
  const { actor, app, db, host, keyHex, query } = fixture;
  const operator = await key();
  const world = digest(encode("world")), path = query.name.split("/");
  const id = appGenesis(query.namespace, world, app).id;
  const authority = {
    operator: hex(await crypto.subtle.exportKey("raw", operator.publicKey)),
    publisher: (ns, target) => ns === query.namespace && target === id ? keyHex : null,
  };
  const registry = new AppBindings(db, authority), writer = new AppBindings(db, authority);
  const wrappingKey = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false,
    ["wrapKey", "unwrapKey"]);
  const custody = new AppCustody(db, registry, { wrappingKey, authorize: binding => binding.app === id });
  const trusted = {
    registry, custody, world,
    namespaceOf: (publisher, listing) => publisher === owner && listing === app ?
      { namespace: query.namespace, signer: keyHex, path } : null,
    signPublisher: record => signApp(actor.privateKey, "app-binding", record),
  };
  async function admit(options, request, controls) {
    const result = await admitNamedRelease({ ...query, ...request }, { ...host, ...controls },
      { ...trusted, ...options });
    t.after(result.release.disconnect);
    return result;
  }
  async function transition(action) {
    const record = { action, app: id, previous: registry.head(id).id, rationale: "review", at: Date.now() };
    const signer = action === "revoke" ? actor : operator;
    return writer.commit({ record, signature: await signApp(signer.privateKey, "app-binding", record) });
  }
  return { ...fixture, id, registry, custody, trusted, admit, transition };
}

test("identity admission needs the named publisher's authority and never exposes the broker on the release", async t => {
  const { id, admit, demo, registry, custody, open, status, reissue, trusted, source, manifest } = await identityFixture(t);
  const anonymous = await open();
  assert.equal(isNamedRelease(anonymous), true);
  assert.equal(registry.head(id), null);
  await assert.rejects(admit({ namespaceOf: (...args) => ({
    ...trusted.namespaceOf(...args), namespace: digest(encode("foreign")),
  }) }), /release-unavailable/);
  await assert.rejects(admit({ signPublisher: () => "0".repeat(128) }), /release-unavailable/);
  assert.equal(registry.head(id), null);
  const broker = await admit();
  const { release, binding } = broker;
  assert.ok(isNamedRelease(release));
  for (const name of ["currency", "signApp", "record", "attest", "challenge", "custody", "registry"])
    assert.equal(name in release, false);
  assert.equal(binding.app, id);
  assert.equal(broker.currency.app().binding_id, binding.id);
  assert.equal((await admit()).binding.id, binding.id);
  assert.equal(registry.history(id).length, 1);
  assert.ok(await verifies(binding.publisher, binding.signature, "app-binding", binding.record));
  assert.equal((await release.readSource()).id, source.id);
  assert.equal((await release.checkDemo(demo.id)).summary.replayed, true);
  status.packet = await reissue({ expires: Date.now() + 90_000 });
  assert.equal((await release.run({ actions: [{ op: "snapshot" }] })).ok, true);
  const evidence = await broker.record(manifest.id);
  assert.equal(evidence.body.binding, binding.id);
  assert.equal(evidence.body.build, release.buildSha256);
  assert.ok(await verifies(binding.key, evidence.signature, evidence.domain, evidence.body));
  assert.equal(custody.log(id).length, 1);
  const challenge = broker.challenge("ops", manifest.id);
  assert.equal((await challenge.accept(await broker.attest(challenge.subject))).binding, binding.id);
  status.packet = await reissue({ approval: sha("replaced") });
  await assert.rejects(broker.record(manifest.id));
  assert.ok(release.signal.aborted);
});

test("rotation closes stale broker handles across facades and historical evidence verifies independently", async t => {
  const { id, admit, registry, transition, custody, trusted, manifest } = await identityFixture(t);
  const first = await admit();
  const proof = await first.record(manifest.id);
  const challenge = first.challenge("secrets", manifest.id);
  const pending = await first.attest(challenge.subject);
  const old = first.binding;
  const next = await custody.publish({ action: "rotate", version: 2, previous: old.id, at: Date.now(),
    namespace: old.namespace, app: id, publisher: old.publisher, world: old.world,
    path: old.path, custody: "hosted" }, trusted.signPublisher);
  assert.equal(first.release.signal.aborted, true);
  await assert.rejects(challenge.accept(pending));
  assert.throws(() => first.currency.app());
  await assert.rejects(first.record(manifest.id));
  await assert.rejects(first.release.run(), /release-unavailable/);
  assert.equal(registry.asOf(id, old.id).key, old.key);
  assert.ok(await verifies(old.key, proof.signature, proof.domain, proof.body));
  const second = await admit();
  assert.equal(second.genesis.id, id);
  assert.equal(second.binding.id, next.id);
  assert.notEqual(next.key, old.key);
  let count = 0;
  registry.watchBinding(id, () => { throw Error("broken observer"); });
  registry.watchBinding(id, async () => { throw Error("broken async observer"); });
  registry.watchBinding(id, () => { count++; });
  const duplicate = { record: next.record, signature: next.signature };
  await registry.commit(duplicate);
  await assert.rejects(registry.commit({ ...duplicate, signature: "0".repeat(128) }));
  assert.equal(count, 0);
  assert.equal(second.release.current(), true);
  await transition("suspend");
  assert.equal(count, 1);
  assert.ok(second.release.signal.aborted);
  await assert.rejects(admit(), /release-unavailable/);
  await transition("reinstate");
  assert.equal(count, 1);
  assert.equal(second.release.current(), false);
  const restored = await admit();
  assert.equal(restored.binding.key, next.key);
  await transition("revoke");
  assert.ok(restored.release.signal.aborted);
  await assert.rejects(restored.attest(manifest.id));
  await assert.rejects(admit(), /release-unavailable/);
  assert.ok(await verifies(old.key, proof.signature, proof.domain, proof.body));
});

test("moving the named version during publisher or app signing cannot release a stale authorization", async t => {
  const { id, registry, trusted, admit, manifest, publish, pin } = await identityFixture(t);
  const latest = { version: null };
  await assert.rejects(admit({
    async signPublisher(request) {
      const signature = await trusted.signPublisher(request);
      await publish(manifest, "2");
      return signature;
    },
  }, latest), /release-unavailable/);
  assert.equal(registry.head(id), null);
  const external = await key();
  const options = {
    selfHostedKey: hex(await crypto.subtle.exportKey("raw", external.publicKey)),
    async signExternal(app, signingKey, domain, body) {
      assert.equal(app, id);
      assert.equal(signingKey, options.selfHostedKey);
      const signature = await signApp(external.privateKey, domain, body);
      if (domain === "app-record") await publish(manifest, "3");
      return signature;
    },
  };
  const broker = await admit(options, latest);
  assert.equal(broker.release.version, "2");
  await assert.rejects(broker.record(manifest.id));
  assert.ok(broker.release.signal.aborted);
  const prior = await admit(options, { pin });
  assert.equal(prior.binding.id, broker.binding.id);
  assert.equal(prior.release.binding, pin.binding);
  assert.equal((await admit(options, latest)).release.version, "3");
  assert.equal(prior.release.current(), true);
});

test("a committed suspension aborts a pending worker and a fresh source read before either returns", async t => {
  const { admit, transition, source, host } = await identityFixture(t);
  let paused = false, resume, terminated = false;
  const started = Promise.withResolvers(), pending = Promise.withResolvers();
  const broker = await admit({}, {}, {
    async read(id) {
      if (paused && id === source.id) {
        pending.resolve();
        await new Promise(resolve => { resume = resolve; });
      }
      return host.read(id);
    },
    createWorker() {
      // Hold a real worker's message at the adapter until withdrawal.
      const worker = host.createWorker();
      const receive = worker.postMessage;
      worker.postMessage = (...args) => {
        worker.onmessage = () => started.resolve();
        receive(...args);
      };
      const stop = worker.terminate;
      worker.terminate = () => { terminated = true; return stop(); };
      return worker;
    },
  });
  paused = true;
  const run = assert.rejects(broker.release.run({ actions: [{ op: "view" }] }), /release-unavailable/);
  const read = assert.rejects(broker.release.readSource(), /release-unavailable/);
  await Promise.all([started.promise, pending.promise]);
  await transition("suspend");
  assert.equal(broker.release.signal.aborted, true);
  assert.ok(terminated);
  resume();
  await Promise.all([run, read]);
});

test("a new manifest and admission cannot replace the privilege declaration in the original service build", async t => {
  const { graph, host, wasm, payload, publish, open, status, reissue } = await setup(t, "service-roc", true);
  const original = JSON.parse(status.packet.record);
  const replacement = await reissue({ ...original,
    priv: { askedFor: [{ op: "time.tick", maxUses: 1 }], canAskFor: [], noAdditional: true } });
  status.packet = replacement;
  const { object } = await captureDemo({ ...replacement, bytes: wasm.bytes }, host,
    { seed: "13", actions: [{ op: "input", participant: 1, text: "go" }] });
  graph.set(object.id, object);
  await publish(releaseManifest({ ...payload, record: replacement.record, demos: [object.id] }));
  await assert.rejects(open(), /release-unavailable/);
});
