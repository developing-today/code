// Fleet integration proof. This test requires the staged owned player and
// deliberately has no synthetic module fallback or public network route.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { Worker } from "node:worker_threads";
import { storeChunkedObject } from "../graph/chunks.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { createPullSource } from "../graph/read-pull.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";

const encode = s => new TextEncoder().encode(s);
const decode = bytes => new TextDecoder("utf-8", { fatal: true }).decode(bytes);
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const budget = { maxObjectBytes: 24 << 20, bandwidthBytes: 32 << 20,
  outputBytes: 32 << 20, inFlightBytes: 32 << 20, effects: 128 };

function catalogPin(bytes) {
  const rows = JSON.parse(decode(bytes)).filter(row => row.id === "checklist");
  assert.equal(rows.length, 1);
  return rows[0].wasmSha256;
}

function resource(label, bytes, format = "bytes") {
  const file = { kind: "file", format, label, hash: digest(bytes), size: bytes.length, sources: [] };
  return { file, object: descriptor(file), bytes };
}

async function moduleResource(bytes) {
  const nodes = new Map(), chunks = new Map();
  const store = {
    putNode(id, file, data) { nodes.set(id, data); },
    getNode: id => nodes.get(id),
    putChunk(hash, data) { chunks.set(hash, data); },
    getChunk: hash => chunks.get(hash),
    getFragment: (hash, offset, n) => chunks.get(hash).slice(offset, offset + n),
  };
  const { id: object, file, count } = await storeChunkedObject([bytes], store, { maxBytes: budget.maxObjectBytes });
  const pull = createPullSource({ authorize: id => id === object, lookup: () => ({ file, store }),
    maxObjectBytes: budget.maxObjectBytes });
  return { object, file, count, pull, bytes };
}

async function owned() {
  const root = process.env.ID_OWNED_PLAYER;
  assert.ok(root, "ID_OWNED_PLAYER must point to the staged player containing catalog.json and apps/");
  const catalog = resource("catalog.json", new Uint8Array(await readFile(join(root, "catalog.json"))), "json");
  const bytes = new Uint8Array(await readFile(join(root, "apps/checklist-web.wasm")));
  const buildSha256 = catalogPin(catalog.bytes);
  assert.equal(sha(bytes), buildSha256, "refuse to sign a module outside the owned catalog");
  const wasm = await moduleResource(bytes);
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app: "checklist", publisher: "id-ci",
    route: "first-party", buildSha256, approval: buildSha256, expires: Date.now() + 180_000,
    abi: "id.roc-web-wasm/v1", libraries: [],
    priv: { askedFor: [], canAskFor: [], noAdditional: true },
  });
  const signed = await crypto.subtle.sign("Ed25519", keys.privateKey, encode(record));
  const admission = resource("admission.json", encode(JSON.stringify({
    record, signature: Buffer.from(signed).toString("hex"),
  })), "json");
  const add = resource("first input", encode("add m1 Milk"), "text");
  const check = resource("next input", encode("check m1"), "text");
  const boot = [catalog, admission, wasm];
  const resources = [...boot, add, check];
  const item = (id, ref, priority) => ({ id, args: { ref }, priority });
  const bootItems = [...boot.map(({ object }, i) => item(["catalog", "admission", "wasm"][i], object, "boot")),
    item("duplicate", wasm.object, "boot")];
  const denied = digest(encode("out of scope"));
  // A low-priority row comes first on purpose. A FIFO implementation
  // cannot pass the first-frame barrier below.
  const items = [item("check", check.object, "prefetch"), item("restricted", denied, "soon"),
    item("add", add.object, "soon"), item("absent", digest(encode("not held")), "prefetch"), ...bootItems];
  const release = { kind: "release", id: digest(encode(JSON.stringify(boot.map(row => row.object)))) };
  const members = boot.map(row => row.file.hash);
  const scope = { session: "fixture", tier: "public", upstream: "edge" };
  const authority = {
    scope, entitled: peer => peer.tier === "public" && peer.upstream === "edge",
    classify: () => "public",
    resolveSet(set) { assert.deepEqual(set, release); return members; },
  };
  return { resources, items, bootItems, denied, check, wasm, release, members, authority,
    key: keys.publicKey, buildSha256 };
}

function createWorker() {
  const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
  const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
  thread.on("message", data => adapter.onmessage({ data }));
  thread.on("error", error => adapter.onerror(error));
  return adapter;
}

function payload(rows, id) {
  const row = rows.find(x => x.id === id);
  assert.equal(row.status, "ok");
  assert.equal(descriptor(row.file), row.object);
  assert.equal(row.file.hash, digest(row.bytes));
  assert.equal(row.file.size, row.bytes.length);
  return row.bytes;
}

// Never substitute the source module, record or catalog at launch. Only
// delivered rows and the trusted out-of-band issuer key can open a worker.
async function launch(rows, authority, actions, replay) {
  const bytes = payload(rows, "wasm");
  assert.equal(catalogPin(payload(rows, "catalog")), sha(bytes));
  const { record, signature } = JSON.parse(decode(payload(rows, "admission")));
  const outcome = await runIsolated({ bytes, record, signature: new Uint8Array(Buffer.from(signature, "hex")),
    seed: 13n, actions, replay }, {
    authority, status: () => "active", createWorker,
    budget: { source: "owned-batch-proof", timeMs: 15_000 },
  });
  assert.equal(outcome.ok, true, outcome.reason);
  assert.ok(outcome.metering.fuel > 0 && outcome.metering.memoryBytes > 0);
  assert.equal(outcome.metering.bandwidthBytes, 0);
  return outcome;
}

const firstFrame = [{ op: "view" }, { op: "records" }, { op: "snapshot" }];

export { budget, createWorker, decode, encode, firstFrame, launch, owned, payload };
