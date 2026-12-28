import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { Worker } from "node:worker_threads";
import { descriptor, digest, unpack } from "../graph/pack.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { Catalog } from "../src/catalog.mjs";
import { putPackage, reserve } from "../src/r2.mjs";
import { releaseManifest, releaseNames, resolveRelease } from "../src/named-release.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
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

function file(label, bytes, format = "bytes") {
  const file = { kind: "file", format, label, size: bytes.length, hash: digest(bytes), sources: [] };
  return { id: descriptor(file), file, bytes };
}

// A protocol fixture, not a compiler. Sign the existing ABI vector with a
// temporary builder and pass it through the actual private archive verifier.
async function build({ app, source, wasm, admission, priv }) {
  const builder = await key(), graph = new Map();
  let stored;
  function put(object) {
    graph.set(object.id, { ...object, allowed: true, evidence: digest(encode(object.id)),
      dependencies: [], library: null, expires: Date.now() + 60_000 });
    return object.id;
  }
  put(source);
  const service = {
    app, publisher: owner, ...(priv && { priv }), scope: digest(encode("private")), compiler: sha("compiler"),
    isolate: sha("image"), admissionKey: admission.privateKey,
    builder: hex(await crypto.subtle.exportKey("raw", builder.publicKey)),
    budget: { timeMs: 100, work: 100, memoryBytes: 1 << 20, outputBytes: priv ? 1 << 20 : 256 << 10 },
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

async function publishBuild(db, catalog, listing, bytes) {
  const who = { id: owner };
  const command = { listing, filename: "app.wasm", sha256: sha(bytes), size: bytes.length };
  if (bytes.length <= (1 << 20))
    return db.transactionSync(() => catalog.write(who, { op: "publish", ...command, bytes: bytes.buffer }));
  const { upload } = db.transactionSync(() => reserve(catalog, who, command));
  const origin = "https://release.invalid";
  const request = new Request(origin + "/package?upload=" + upload, {
    method: "PUT", body: bytes, headers: { origin,
      "content-type": "application/octet-stream", "content-length": String(bytes.length) },
  });
  return putPackage(request, catalog, db, who, {
    async put(path, stream, { sha256 }) {
      assert.equal(path, "launchpad/v1/" + upload);
      const received = new Uint8Array(await new Response(stream).arrayBuffer());
      assert.equal(sha(received), hex(sha256));
      return { size: received.length };
    },
  });
}

async function setup(t, route = "reviewed", backing = false, owned) {
  const db = catalogDb();
  t.after(db.close);
  const actor = await key(), admission = await key();
  const keyHex = hex(await crypto.subtle.exportKey("raw", actor.publicKey));
  const authority = new NamespaceAuthority(db);
  const primary = await authority.primary(owner);
  const namespace = primary.genesis.id;
  const name = owned?.storeName ? "apps/" + owned.storeName : owned?.checklist ? "apps/checklist" : "apps/arcade";
  const catalog = new Catalog(db.sql, []);
  const wasm = file("id.roc.result/v1", owned?.bytes ?? buildSyntheticRocWasmBytes({}, { wants: "{}" }));
  const { id: app } = await publishBuild(db, catalog, { namespace: owner, shards: 1, name: "test",
    ...((owned?.checklist || owned?.storeName) && {
      name: owned.storeName ?? "checklist", title: "Checklist", version: "1", kind: "app",
    }) }, wasm.bytes);
  const source = file("apps/" + app + "/web/main.roc", owned?.source ?? encode(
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
    ...owned?.privileges?.({ app, namespace, name }),
    ...(backing && { sourceId: source.id, source: sha(source.bytes) }),
  };
  async function reissue(overrides) {
    const record = JSON.stringify({ ...claim, ...overrides });
    return { record, signature: new Uint8Array(await sign(admission, record)) };
  }
  const service = route === "service-roc" ? await build({ app, source, wasm, admission, priv: owned?.privileges && claim.priv }) : null;
  const status = { packet: service?.accepted ?? await reissue({}), allowed: true, eligible: true, workers: 0 };
  const notices = [], reads = [];
  const channel = new AbortController();
  const host = {
    ...releaseNames(delegates, { home: primary.claim.event.home, ceiling: () => "public", eligible: () => status.eligible }),
    catalog, releaseSignal: channel.signal, authority: admission.publicKey,
    ...(owned?.recordedDemoClock && { grants: new Set(["time.tick"]), recordedDemoClock: true }),
    read(id) { reads.push(id); return graph.get(id); },
    buildEvidence: service?.evidence,
    sourceAllowed: id => id === source.id && status.allowed,
    sourceNotice: reason => notices.push(reason),
    admission: id => id === wasm.id ? status.packet : null,
    status: () => "active", pins: new Map(owned?.pins ?? []), budget: { source: "named-release", timeMs: 15_000 },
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
    clock: owned?.clock,
    seed: owned?.seed ?? "13", actions: owned?.actions ?? [{ op: "touch", participant: 2, text: "left" }],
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
  return { graph, publish, host, wasm, source, demo, pin, payload, manifest, open, status, reissue, notices, reads, hide, row,
    db, authority, actor, keyHex, app, query };
}

export { encode, file, hex, key, owner, setup, sha };
