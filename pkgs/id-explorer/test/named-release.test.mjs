import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { descriptor, digest, unpack } from "../graph/pack.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { Catalog } from "../src/catalog.mjs";
import { isNamedRelease, releaseManifest, releaseNames, resolveRelease } from "../src/named-release.mjs";
import { NamespaceDelegates, recordId } from "../src/namespace-delegates.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { admitRocBuild, buildStatement, prepareRocBuild } from "../src/roc-build.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const encode = text => new TextEncoder().encode(text);
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const key = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const hex = bytes => Buffer.from(bytes).toString("hex");
const sign = (pair, text) => crypto.subtle.sign("Ed25519", pair.privateKey, encode(text));
const owner = "u-" + "1".repeat(64);
const name = "apps/arcade";

function file(label, bytes, format = "bytes") {
  const file = { kind: "file", format, label, size: bytes.length, hash: digest(bytes), sources: [] };
  return { id: descriptor(file), file, bytes };
}

// A protocol fixture, not a compiler. Sign the existing ABI vector with a
// temporary builder and pass it through the actual private archive verifier.
async function build({ app, source, wasm, admission }) {
  const builder = await key(), graph = new Map();
  let stored;
  function put(object) {
    graph.set(object.id, { ...object, allowed: true, evidence: digest(encode(object.id)),
      dependencies: [], library: null, expires: Date.now() + 60_000 });
    return object.id;
  }
  put(source);
  const service = {
    app, publisher: owner, scope: digest(encode("private")), compiler: sha("compiler"),
    isolate: sha("image"), admissionKey: admission.privateKey,
    builder: hex(await crypto.subtle.exportKey("raw", builder.publicKey)),
    budget: { timeMs: 100, work: 100, memoryBytes: 1 << 20, outputBytes: 256 << 10 },
    host: put(file("examples/roc-web-wasm/targets/wasm32/host.wasm", Uint8Array.of(1))),
    platform: put(file("examples/roc-web-wasm/platform.roc", encode("platform"), "text")),
    authorizedFile: ({ id }) => graph.get(id), status: () => "active",
    archive: {
      get: () => stored && { size: stored.length, arrayBuffer: () => stored.slice().buffer },
      put: (_, bytes) => { stored = bytes; },
    },
  };
  const plan = await prepareRocBuild(source.id, service);
  const record = await buildStatement(plan.recipe, wasm.bytes, Date.now(),
    { timeMs: 30, work: 50, memoryBytes: 1 << 16, outputBytes: wasm.bytes.length });
  const accepted = await admitRocBuild(source.id, service, {
    record, bytes: wasm.bytes, signature: hex(await sign(builder, record)),
  });
  assert.equal(accepted.artifact, wasm.id);
  const { objects, blobs } = unpack(stored);
  return { accepted, evidence(id) {
    const file = objects.get(id);
    return file && { file, bytes: blobs.get(file.hash) };
  } };
}

async function setup(t, route = "reviewed", backing = false) {
  const db = catalogDb();
  t.after(db.close);
  const actor = await key(), admission = await key();
  const keyHex = hex(await crypto.subtle.exportKey("raw", actor.publicKey));
  const authority = new NamespaceAuthority(db);
  const primary = await authority.primary(owner);
  const namespace = primary.genesis.id;
  const catalog = new Catalog(db.sql, []);
  const wasm = file("id.roc.result/v1", buildSyntheticRocWasmBytes({}, { wants: "{}" }));
  const { id: app } = db.transactionSync(() => catalog.write({ id: owner }, {
    op: "publish", listing: { namespace: owner, name: "test", shards: 1 },
    filename: "app.wasm", bytes: wasm.bytes.buffer, sha256: sha(wasm.bytes),
  }));
  const source = file("apps/" + app + "/web/main.roc", encode(
    'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc" }\n# <b>private</b>'), "text");
  const graph = new Map([[wasm.id, wasm], [source.id, source]]);
  const delegates = new NamespaceDelegates(authority, {
    key: () => keyHex, ceiling: () => "public", exists: id => graph.has(id),
  });
  const query = { namespace, name, version: "1" };
  async function publish(object, version = "1") {
    graph.set(object.id, object);
    const signed = await signNamespaceAction(actor.privateKey, {
      schema: "id.namespace.action/v1", namespace, era: primary.proof.id, owner, actor: owner,
      grant: null, at: Date.now(), nonce: crypto.randomUUID(), operation: "publish",
      path: name, version, target: object.id,
    });
    return delegates.commit(signed);
  }
  const claim = {
    schema: "id.roc.admission/v1", app, publisher: owner, buildSha256: sha(wasm.bytes),
    abi: "id.roc-web-wasm/v1", route, approval: sha("review"), expires: Date.now() + 60_000,
    libraries: [], priv: { askedFor: [], canAskFor: [], noAdditional: true },
    ...(backing && { sourceId: source.id, source: sha(source.bytes) }),
  };
  async function reissue(overrides) {
    const record = JSON.stringify({ ...claim, ...overrides });
    return { record, signature: new Uint8Array(await sign(admission, record)) };
  }
  const service = route === "service-roc" ? await build({ app, source, wasm, admission }) : null;
  const status = { packet: service?.accepted ?? await reissue({}), allowed: true, eligible: true, workers: 0 };
  const notices = [], reads = [];
  const channel = new AbortController();
  const host = {
    ...releaseNames(delegates, { home: primary.claim.event.home, ceiling: () => "public", eligible: () => status.eligible }),
    catalog, releaseSignal: channel.signal, authority: admission.publicKey,
    read(id) { reads.push(id); return graph.get(id); },
    buildEvidence: service?.evidence,
    sourceAllowed: id => id === source.id && status.allowed,
    sourceNotice: reason => notices.push(reason),
    admission: id => id === wasm.id ? status.packet : null,
    status: () => "active", pins: new Map(), budget: { source: "named-release", timeMs: 15_000 },
    createWorker() {
      ++status.workers;
      const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
      const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
      thread.on("message", data => adapter.onmessage({ data }));
      thread.on("error", err => adapter.onerror(err));
      return adapter;
    },
  };
  const { object: demo } = await captureDemo({ bytes: wasm.bytes, ...status.packet }, host, {
    seed: "13", actions: [{ op: "touch", participant: 2, text: "left" }],
  });
  graph.set(demo.id, demo);
  const payload = { record: status.packet.record, artifact: wasm.id, demos: [demo.id],
    source: backing || service ? source.id : null };
  const manifest = releaseManifest(payload);
  const row = await publish(manifest);
  const pin = { binding: row.id, target: manifest.id };
  async function open(overrides, options) {
    const result = await resolveRelease({ ...query, ...overrides }, { ...host, ...options });
    t.after(result.disconnect);
    return result;
  }
  const hide = (hidden = true) =>
    db.transactionSync(() => catalog.write({ id: owner, admin: true }, { op: "hide", id: app, hidden }));
  return { graph, publish, host, wasm, source, demo, pin, payload, manifest, open, status, reissue, notices, reads, hide, row };
}

test("an approved name opens only its pinned Wasm, verifies authored demos and stops on hide", async t => {
  const { open, demo, pin, wasm, status, hide, reissue } = await setup(t);
  const release = await open({ version: "1.0.0" });
  assert.equal(isNamedRelease(release), true);
  assert.equal(isNamedRelease({ ...release }), false);
  assert.equal(release.binding, pin.binding);
  assert.equal(release.manifest, pin.target);
  assert.equal(release.artifact, wasm.id);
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
