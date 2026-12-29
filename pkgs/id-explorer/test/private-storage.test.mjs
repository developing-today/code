import { chunkFixture } from "./chunk-storage-fixture.mjs";
import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { hex, verifies } from "../src/payments/signing.mjs";
import { signer } from "./payments/conformance.mjs";
import { defaults, endpoint, item, origin, storageFixture } from "./private-storage-fixture.mjs";

async function session(f, operator = false, publisher) {
  const pair = await signer(), id = publisher ?? "u-" + pair.id;
  const cookie = "__Host-launchpad=" + hex(crypto.getRandomValues(new Uint8Array(32)));
  const request = (body, extra = {}, signal) => new Request(endpoint, { method: "POST",
    headers: { origin, cookie, "content-type": "application/json", ...extra }, body: JSON.stringify(body), signal });
  const hash = await f.accounts.session(request(null));
  f.accounts.sql("INSERT INTO web_sessions VALUES(?,?,?)", hash, id, Date.now() + 120000);
  if (operator) f.elevate(id);
  async function send(body, expected = 200, extra = {}) {
    const response = await f.host.fetch(request(body, extra));
    assert.equal(response.status, expected);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    const output = await response.json();
    if (expected === 403) assert.deepEqual(output, { error: "storage-unavailable" });
    return output;
  }
  const viewer = { method: "open", input: null, view: null };
  const info = await send(viewer);
  assert.equal(info.id, id);
  assert.equal(info.operator, operator);
  const { view } = info;
  const { genesis } = await f.accounts.namespaces.primary(id);
  return { pair, id, hash, view, send, request, viewer, namespace: genesis.id,
    data: await f.host.bind(request(null)), remove: () => f.accounts.sql("DELETE FROM web_sessions WHERE hash=?", hash),
    call: (method, input, status) => send({ method, input, view }, status) };
}

test("oracle: private storage enforces account, origin, role and session continuity across reports and writes", async t => {
  const f = await storageFixture(t), a = await session(f), b = await session(f, true);
  const { namespace, data, id, view, viewer, send, call } = a;
  const file = item(180000);
  await send(viewer, 403, { cookie: "" });
  await send(viewer, 403, { origin: "https://elsewhere.test" });
  await send({ ...viewer, admin: true }, 403);
  await send({ ...viewer, input: "x".repeat(4096) }, 403);
  await send({ method: "account", view: b.view, input: id }, 403);
  await call("account", b.id, 403);
  await call("namespace", b.namespace, 403);
  await call("head", id, 403);
  await call("store", namespace, 403);
  await call("configure", { account: id, namespace, previous: null, limits: defaults, version: f.initial.id }, 403);
  await b.call("configure", { account: id, namespace, previous: null, limits: defaults,
    version: f.initial.id, actor: b.id }, 403);
  assert.equal(f.state.actions.length, 0);
  data.store(namespace, file);
  data.request(namespace, file.object, "pin");
  data.request(namespace, file.object, "replica");
  await assert.rejects(b.data.serve(namespace, file.object));
  assert.deepEqual((await data.serve(namespace, file.object)).bytes, file.bytes);
  const report = await call("namespace", namespace);
  assert.deepEqual(report.usage, { storedBytes: 180000, egressBytes: f.state.bytes, pinRequests: 1, replicaRequests: 1 });
  assert.ok(f.state.bytes > file.bytes.length);
  assert.equal(f.meter(namespace, id).report().series.storage.at(-1).egressBytes, f.state.bytes);
  for (const hidden of [a.hash, view, file.object, file.file.label]) assert.equal(JSON.stringify(report).includes(hidden), false);
  const change = { account: id, namespace, previous: null, limits: { ...defaults, uploadsPerMinute: 0 },
    version: report.version };
  const saved = await b.call("configure", change);
  assert.equal((await call("account", id)).version, saved);
  assert.throws(() => data.store(namespace, item(1)), { code: "storage-denied" });
  assert.equal(f.state.withdrawn, false);
  await b.call("configure", change, 403);
  assert.equal(f.state.actions.length, 1);
  const signed = JSON.parse(f.accounts.sql("SELECT data FROM storage_allowances WHERE id=?", saved)[0].data);
  assert.ok(await verifies(f.initial.record.actor, signed.signature, "storage-allowance", signed.record));
  f.state.withdrawn = true;
  assert.throws(() => data.request(namespace, file.object, "pin"));
  f.state.withdrawn = false;
  data.drop(namespace, file.object);
  f.host = f.open();
  await call("account", id, 403);
  const fresh = await send(viewer);
  const restored = await send({ method: "namespace", input: namespace, view: fresh.view });
  assert.equal(restored.usage.storedBytes, 0);
  assert.equal(restored.version, saved);
  const links = f.accounts.links;
  assert.ok(links.join(a.id, b.id));
  links.choose(a.hash, a.id, b.id);
  await send(viewer, 403);
  assert.throws(() => data.store(namespace, item(3)));
});

test("oracle: logout during a send charges interrupted bytes and retires both interfaces", async t => {
  const f = await storageFixture(t), a = await session(f), admin = await session(f, true);
  const file = item(180000);
  a.data.store(a.namespace, file);
  f.state.onBytes = () => { if (f.state.bytes > 4096) a.remove(); };
  await assert.rejects(a.data.serve(a.namespace, file.object));
  assert.ok(f.state.bytes > 4096 && f.state.bytes < file.file.size);
  assert.equal((await admin.call("namespace", a.namespace)).usage.egressBytes, f.state.bytes);
  await a.call("account", a.id, 403);
  assert.throws(() => a.data.drop(a.namespace, file.object));
});

test("oracle: authority loss during signature verification rolls back the exact policy update", async t => {
  const f = await storageFixture(t), a = await session(f), admin = await session(f, true);
  const change = { account: a.id, namespace: a.namespace, previous: null, limits: defaults, version: f.initial.id };
  const verify = crypto.subtle.verify.bind(crypto.subtle);
  t.mock.method(crypto.subtle, "verify", async (...args) => {
    const valid = await verify(...args);
    f.elevate(admin.id, false);
    return valid;
  });
  await admin.call("configure", change, 403);
  assert.equal(f.state.actions.length, 1);
  assert.equal((await a.call("account", a.id)).scope, "default");
  assert.equal(f.accounts.sql("SELECT count(*) AS n FROM storage_allowances")[0].n, 1);
  await admin.call("account", a.id, 403);
  f.elevate(admin.id);
  f.state.approved = admin.remove;
  await admin.call("configure", change, 403);
  assert.equal(f.state.actions.length, 2);
  assert.equal((await a.call("account", a.id)).scope, "default");
});

test("oracle: group owners share one allowance, signing a transfer changes attribution and membership stays live", async t => {
  const f = await storageFixture(t), a = await session(f), b = await session(f), admin = await session(f, true);
  const authority = f.accounts.namespaces;
  const group = "group:" + digest(Uint8Array.of(1));
  const proof = digest(Uint8Array.of(2));
  f.state.members.set(group, b.id);
  const at = Date.now();
  const named = new NamedClaims(authority, {
    normalize: raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() }),
    evidence: (actor, normalized, skeleton) => ({ actor, owner: actor, normalized, skeleton,
      classification: "public", ceiling: "public", issued: at, expires: at + 86400000, standing: "good",
      gate: "standard", verification: null, minAgeMs: 0, minActivity: 1 }),
  });
  const namespace = (await named.claim(a.id, "Meadow")).genesis.id;
  const control = new NamespaceControl(authority, { key: id => id.slice(2), ceiling: () => "public",
    groupExists: id => id === group, membership: (id, who) => f.state.members.get(id) === who && proof });
  const { era } = control.inspect(namespace, a.id);
  const act = async (who, operation, data) => control.commit(await signControl(who.pair.key, {
    schema: "id.namespace.control/v1", namespace, actor: who.id, era, operation, nonce: crypto.randomUUID(),
    at: Date.now(), data }));
  a.data.store(namespace, item(40));
  const offer = await act(a, "offer", { recipient: group });
  await act(b, "accept", { offer: offer.id });
  await a.call("namespace", namespace, 403);
  assert.equal((await b.call("namespace", namespace)).usage.storedBytes, 0);
  const limits = { ...defaults, storedBytes: 50 };
  await admin.call("configure", { account: group, namespace, previous: null, limits, version: f.initial.id });
  b.data.store(namespace, item(50));
  assert.throws(() => b.data.store(namespace, item(1)), { code: "storage-denied" });
  assert.equal((await a.call("account", a.id)).usage.storedBytes, 40);
  assert.equal((await b.call("account", group)).usage.storedBytes, 50);
  assert.equal((await admin.call("namespace", namespace)).usage.storedBytes, 90);
  f.state.members.clear();
  await b.call("account", group, 403);
  await b.call("namespace", namespace, 403);
  assert.throws(() => b.data.drop(namespace, item(50).object));
});

test("private chunks stop on cookie withdrawal and settle an aborted transport without a second pull", async t => {
  const f = await storageFixture(t), alice = await session(f), other = await session(f);
  const { id, file, parts } = await chunkFixture(290000);
  const { namespace, data, call, request } = alice;
  const writer = new AbortController();
  const upload = await f.host.bind(request(null, {}, writer.signal));
  const arrived = Promise.withResolvers(), resume = Promise.withResolvers();
  const stalled = upload.storeChunks(namespace, id, file, (async function* () {
    yield* parts();
    arrived.resolve();
    await resume.promise;
  })());
  await arrived.promise;
  try {
    writer.abort();
    await data.storeChunks(namespace, id, file, parts());
  } finally { resume.resolve(); }
  await assert.rejects(stalled);
  await assert.rejects(other.data.readChunks(namespace, id).next());
  const controller = new AbortController();
  const connection = await f.open().bind(request(null, {}, controller.signal));
  const download = connection.readChunks(namespace, id);
  const delivered = (await download.next()).value.length;
  controller.abort();
  const report = await call("namespace", namespace);
  assert.equal(report.usage.storedBytes, file.size);
  assert.equal(report.usage.egressBytes, delivered);
  assert.equal(report.rate.uploads, 2);
  await assert.rejects(download.next());
  const remaining = data.readChunks(namespace, id);
  const extra = (await remaining.next()).value.length;
  alice.remove();
  await assert.rejects(remaining.next());
  const history = f.meter(namespace, alice.id).report().series.storage;
  assert.equal(history.reduce((sum, entry) => sum + entry.egressBytes, 0), delivered + extra);
});

function transport(f, a, file, object) {
  const publication = digest(new TextEncoder().encode("admitted"));
  const grant = { namespace: a.namespace, file, object, live: true, current() { return this.live; } };
  const host = f.open((actor, selected, action) => {
    if (actor === a.id && selected === publication && action !== "drop") return grant;
    return null;
  });
  function send(action, body, { user = a, service = host, extra = {}, signal } = {}) {
    const cookie = user.request(null).headers.get("cookie");
    return service.fetch(new Request(endpoint + "/file/" + action, {
      method: "POST", headers: { origin, cookie, "x-id-publication": publication,
        "content-type": "application/octet-stream", ...extra }, signal, body, duplex: "half",
    }));
  }
  return { send, grant };
}

test("file transport uses a live publisher binding and accounts for the authenticated operation", async t => {
  const f = await storageFixture(t), a = await session(f), b = await session(f);
  const { file, bytes, object } = item(19000);
  const { grant, send } = transport(f, a, file, object);
  for (const options of [{ user: b }, { service: f.host }, { extra: { origin: "https://other.test" } },
    { extra: { "x-id-publication": object } }, { extra: { "content-length": "1" } }])
    assert.equal((await send("store", bytes, options)).status, 403);
  assert.equal((await send("store", new Uint8Array(bytes.length))).status, 403);
  assert.equal((await send("store", bytes.subarray(1))).status, 403);
  assert.equal((await send("store", bytes)).status, 204);
  assert.equal((await send("pin", new Uint8Array([1]), { extra: { "content-length": "0" } })).status, 403);
  assert.equal((await send("pin", new Uint8Array())).status, 204);
  assert.equal((await send("replica")).status, 204);
  for (const action of ["drop", "configure", "serve?account=" + a.id])
    assert.equal((await send(action)).status, 403);
  const result = await send("serve");
  assert.equal(result.headers.get("content-disposition"), "attachment");
  assert.equal(result.headers.get("cache-control"), "private, no-store");
  assert.deepEqual(new Uint8Array(await result.arrayBuffer()), bytes);
  const { usage } = await a.call("namespace", a.namespace);
  assert.deepEqual(usage, { storedBytes: file.size, egressBytes: f.state.bytes, pinRequests: 1, replicaRequests: 1 });
  assert.ok(usage.egressBytes >= file.size);
  grant.live = false;
  assert.equal((await send("serve")).status, 403);
  grant.live = true;
  a.remove();
  assert.equal((await send("serve")).status, 403);
});

test("chunk transport checks each pull, reconciles cancellation and discards a revoked write", async t => {
  const f = await storageFixture(t), a = await session(f);
  const { id, file, bytes } = await chunkFixture(290000);
  const { grant, send } = transport(f, a, file, id);
  const started = Promise.withResolvers(), resume = Promise.withResolvers();
  const held = send("store", (async function* () {
    yield bytes.subarray(0, 150000);
    started.resolve();
    await resume.promise;
    yield bytes.subarray(150000);
  })());
  await started.promise;
  grant.live = false;
  resume.resolve();
  assert.equal((await held).status, 403);
  assert.equal(f.accounts.sql("SELECT * FROM storage_uploads").length, 0);
  grant.live = true;
  assert.equal((await send("store", bytes)).status, 204);
  const usage = async () => (await a.call("account", a.id)).usage;
  assert.equal((await usage()).storedBytes, bytes.length);
  assert.deepEqual(new Uint8Array(await (await send("serve")).arrayBuffer()), bytes);
  const delivered = (await usage()).egressBytes;
  assert.equal(delivered, bytes.length);
  const stream = (await send("serve")).body.getReader();
  const first = await stream.read();
  assert.ok(first.value.length && first.value.length < bytes.length);
  await stream.cancel();
  assert.equal((await usage()).egressBytes, delivered + first.value.length);
  const reader = (await send("serve")).body.getReader();
  const part = await reader.read();
  grant.live = false;
  await assert.rejects(reader.read(), /storage-unavailable/);
  assert.equal((await usage()).egressBytes, delivered + first.value.length + part.value.length);
  grant.live = true;
  const paused = (await send("serve")).body.getReader();
  a.remove();
  await assert.rejects(paused.read(), /storage-unavailable/);
});

test("a promoted built-in supplies the exact metered file and stops delivery on withdrawal", async t => {
  const { builtIn } = await import("./builtin-fixture.mjs");
  const b = await builtIn(t);
  const f = await storageFixture(t, b.db);
  const a = await session(f, false, b.first.publisher);
  assert.equal(a.namespace, b.first.namespace);
  const { index, host, first } = b;
  let permitted = true;
  const allow = scope => permitted && scope.actor === a.id && scope.object === b.wasm.id &&
    scope.binding === first.binding && scope.namespace === a.namespace && scope.action !== "replica";
  await assert.rejects(index.storageResolver(first, host, allow), /builtin-unknown/);
  await index.promote(first, host, null);
  const resolve = await index.storageResolver(first, host, allow);
  const service = f.open(resolve);
  const send = (action, body, publication = first.binding) => service.fetch(
    new Request(endpoint + "/file/" + action, { method: "POST", body, headers: {
      origin, cookie: a.request(null).headers.get("cookie"),
      "content-type": "application/octet-stream", "x-id-publication": publication,
    } }));
  for (const wrong of [b.wasm.id, first.manifest, b.art.id])
    assert.equal((await send("store", b.wasm.bytes, wrong)).status, 403);
  assert.equal((await send("store", b.wasm.bytes)).status, 204);
  assert.equal((await send("replica")).status, 403);
  assert.equal((await send("pin")).status, 204);
  const prior = resolve(a.id, first.binding, "pin");
  permitted = false;
  assert.equal(prior.current(), false);
  assert.equal((await send("serve")).status, 403);
  permitted = true;
  const read = await send("serve");
  assert.equal(read.status, 200);
  assert.deepEqual(new Uint8Array(await read.arrayBuffer()), b.wasm.bytes);
  const before = f.state.bytes;
  f.state.onBytes = b.stop;
  assert.equal((await send("serve")).status, 403);
  assert.ok(f.state.bytes > before);
  assert.equal((await send("pin")).status, 403);
  const { usage } = await a.call("namespace", a.namespace);
  assert.deepEqual(usage, { storedBytes: b.wasm.bytes.length, egressBytes: f.state.bytes,
    pinRequests: 1, replicaRequests: 0 });
});

test("a promotion retires the previous storage resolver even for an identical build", async t => {
  const { builtIn } = await import("./builtin-fixture.mjs");
  const b = await builtIn(t);
  const { index, host, first } = b;
  await index.promote(first, host, null);
  const resolve = await index.storageResolver(first, host, () => true);
  const grant = resolve(first.publisher, first.binding, "serve");
  assert.ok(grant.current());
  const next = await b.issue("3");
  await index.promote(next, host, first.binding);
  assert.equal(grant.current(), false);
  assert.equal(resolve(first.publisher, first.binding, "serve"), null);
  assert.equal(resolve(first.publisher, next.binding, "serve"), null);
  await assert.rejects(index.storageResolver(first, host, () => true), /builtin-unknown/);
  const current = await index.storageResolver(next, host, () => true);
  assert.equal(current(next.publisher, next.binding, "serve").object, next.artifact);
});

test("only reviewed release members share the publisher allowance", async t => {
  const { builtIn } = await import("./builtin-fixture.mjs");
  const b = await builtIn(t);
  const { index, host, first, art, source, platform, demo, wasm } = b;
  const f = await storageFixture(t, b.db);
  const a = await session(f, false, first.publisher);
  await index.promote(first, host, null);
  const dependencies = [art.id, source.id, demo.id];
  let revoked = null;
  const allow = scope => scope.actor === a.id && scope.binding === first.binding &&
    scope.namespace === a.namespace && scope.object !== revoked;
  const onlyBuild = await index.storageResolver(first, host, allow);
  assert.equal(onlyBuild(a.id, first.binding, "store", art.id), null);
  for (const id of [wasm.id, art.id, first.binding, "invalid"])
    await assert.rejects(index.storageResolver(first, host, allow, { dependencies: [art.id, id] }));
  const resolve = await index.storageResolver(first, host, allow, { dependencies });
  dependencies.push(platform.id);
  const service = f.open(resolve);
  const send = (action, dependency, body) => service.fetch(
    new Request(endpoint + "/file/" + action, { method: "POST", body, headers: {
      origin, cookie: a.request(null).headers.get("cookie"), "x-id-dependency": dependency,
      "content-type": "application/octet-stream", "x-id-publication": first.binding,
    } }));
  for (const id of [platform.id, first.binding, wasm.id, "", art.id + "," + source.id])
    assert.equal((await send("store", id, art.bytes)).status, 403);
  assert.equal((await send("store", art.id, source.bytes)).status, 403);
  for (const item of [art, source, demo])
    assert.equal((await send("store", item.id, item.bytes)).status, 204);
  assert.equal((await send("store", art.id, art.bytes)).status, 204);
  assert.equal((await send("store", source.id, source.bytes)).status, 403);
  assert.equal((await send("pin", source.id)).status, 204);
  assert.equal((await send("replica", demo.id)).status, 204);
  const prior = resolve(a.id, first.binding, "serve", art.id);
  revoked = art.id;
  assert.equal(prior.current(), false);
  assert.equal((await send("serve", art.id)).status, 403);
  const result = await send("serve", demo.id);
  assert.equal(result.status, 200);
  assert.deepEqual(new Uint8Array(await result.arrayBuffer()), demo.bytes);
  const usage = { storedBytes: art.bytes.length + source.bytes.length + demo.bytes.length,
    egressBytes: f.state.bytes, pinRequests: 1, replicaRequests: 1 };
  const report = await a.call("namespace", a.namespace);
  assert.deepEqual(report.usage, usage);
  assert.deepEqual(report.accountUsage, usage);
  assert.equal(report.rate.uploads, 4);
  const next = await b.issue("3");
  await index.promote(next, host, first.binding);
  assert.equal((await send("serve", demo.id)).status, 403);
  assert.deepEqual((await a.call("account", a.id)).usage, usage);
});

test("a legacy resolver cannot substitute the build for a requested dependency", async t => {
  const f = await storageFixture(t), a = await session(f);
  const { file, object, bytes } = item(120);
  const { send } = transport(f, a, file, object);
  const extra = { "x-id-dependency": item(121).object };
  assert.equal((await send("store", bytes, { extra })).status, 403);
  assert.equal((await a.call("account", a.id)).rate.uploads, 0);
});

if (process.env.ID_OWNED_PLAYER) test("signed limits govern the staged Checklist build and its exact dependencies", async t => {
  const { readFile } = await import("node:fs/promises");
  const { join } = await import("node:path");
  const { createHash } = await import("node:crypto");
  const { builtIn } = await import("./builtin-fixture.mjs");
  const root = process.env.ID_OWNED_PLAYER;
  const bytes = new Uint8Array(await readFile(join(root, "apps/checklist-web.wasm")));
  const entries = JSON.parse(await readFile(join(root, "catalog.json"), "utf8"));
  const sha = createHash("sha256").update(bytes).digest("hex");
  assert.equal(sha, entries.find(row => row.id === "checklist").wasmSha256);
  const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
  const b = await builtIn(t, { bytes, source, actions: [
    { op: "input", participant: 1, text: "add sample" },
    { op: "touch", participant: 1, text: "check sample" },
  ] });
  const f = await storageFixture(t, b.db, { bandwidthBytes: 1 << 20 });
  f.state.classification = "public";
  const user = await session(f, false, b.first.publisher), admin = await session(f, true);
  const { id: account, namespace } = user;
  await b.index.promote(b.first, b.host, null);
  const files = [b.wasm, b.source, b.demo, b.art];
  const dependencies = files.slice(1).map(item => item.id);
  const policy = scope => scope.actor === account && scope.namespace === namespace &&
    scope.binding === b.first.binding && files.some(item => item.id === scope.object);
  const service = f.open(await b.index.storageResolver(b.first, b.host, policy, { dependencies }));
  const send = (item, action) => service.fetch(new Request(endpoint + "/file/" + action, {
    method: "POST", body: action === "store" ? item.bytes : undefined, headers: {
      origin, cookie: user.request(null).headers.get("cookie"), "x-id-publication": b.first.binding,
      "content-type": "application/octet-stream", ...(item !== b.wasm && { "x-id-dependency": item.id }),
    },
  }));
  const total = files.reduce((sum, item) => sum + item.bytes.length, 0);
  const change = async (storedBytes, previous) => admin.call("configure", {
    account, namespace, previous, version: previous ?? f.initial.id,
    limits: { ...defaults, storedBytes, egressBytes: 6 << 20 },
  });
  const low = await change(total - 1, null);
  for (const item of files.slice(0, -1)) assert.equal((await send(item, "store")).status, 204);
  assert.equal((await send(b.art, "store")).status, 403);
  assert.equal((await user.call("account", account)).usage.storedBytes, total - b.art.bytes.length);
  const exact = await change(total, low);
  assert.equal((await send(b.art, "store")).status, 204);
  for (const item of files) {
    const result = await send(item, "serve");
    assert.equal(result.status, 200);
    assert.deepEqual(new Uint8Array(await result.arrayBuffer()), item.bytes);
  }
  assert.equal((await send(b.wasm, "replica")).status, 204);
  assert.equal((await send(b.demo, "pin")).status, 204);
  const report = await user.call("namespace", namespace);
  assert.equal(report.version, exact);
  assert.equal(report.rate.uploads, files.length);
  assert.deepEqual(report.usage, { storedBytes: total, egressBytes: f.state.bytes, pinRequests: 1, replicaRequests: 1 });
  assert.deepEqual((await admin.call("account", account)).usage, report.usage);
  assert.ok(f.state.bytes >= total);
  const lookup = await b.index.storageResolver(b.first, b.host,
    scope => scope.actor === null && scope.action === "serve" && scope.object === b.wasm.id);
  const projection = f.open(null, {
    resolvePublished: binding => lookup(null, binding, "serve"),
    authorizePublic: scope => scope.account === account && scope.namespace === namespace &&
      scope.binding === b.first.binding && scope.object === b.wasm.id,
  });
  const publicPath = origin + "/published/" + b.first.binding + "/";
  const get = item => projection.fetchPublished(new Request(publicPath + item.id, { credentials: "omit" }));
  assert.equal((await get(b.source)).status, 404);
  const binary = await get(b.wasm);
  assert.equal(binary.status, 200);
  assert.equal(createHash("sha256").update(new Uint8Array(await binary.arrayBuffer())).digest("hex"), sha);
  const final = await user.call("namespace", namespace);
  assert.deepEqual(final.usage, { ...report.usage, egressBytes: report.usage.egressBytes + bytes.length });
  assert.deepEqual((await admin.call("account", account)).usage, final.usage);
  t.diagnostic(JSON.stringify({ sha, ...final.usage, anonymousBytes: bytes.length }));
});

test("published files have anonymous read-only metering, with a separate grant for each member", async t => {
  const { builtIn } = await import("./builtin-fixture.mjs");
  const b = await builtIn(t);
  const f = await storageFixture(t, b.db);
  const user = await session(f, false, b.first.publisher), admin = await session(f, true);
  const { id: account, namespace } = user;
  const { binding } = b.first;
  await b.index.promote(b.first, b.host, null);
  let live = true;
  const lookup = await b.index.storageResolver(b.first, b.host,
    scope => live && scope.actor === null && scope.action === "serve", { dependencies: [b.art.id, b.source.id] });
  const resolvePublished = (id, object) => lookup(null, id, "serve", object === b.wasm.id ? null : object);
  const reviewed = new Set([b.art.id, b.source.id]);
  const authorizePublic = scope => scope.user === null && scope.action === "serve" &&
    scope.account === account && scope.namespace === namespace &&
    scope.binding === binding && reviewed.has(scope.object);
  const service = f.open(null, { resolvePublished, authorizePublic });
  const get = (item, init, server = service, pin = binding) =>
    server.fetchPublished(new Request(origin + "/published/" + pin + "/" + item.id, init));
  const persist = item => user.data.store(namespace, { object: item.id, file: item.file, bytes: item.bytes });
  persist(b.source);
  f.state.classification = "public";
  persist(b.wasm);
  persist(b.art);
  const report = () => user.call("namespace", namespace);
  for (const server of [f.host, f.open(null, { resolvePublished }), f.open(null, { authorizePublic })])
    assert.equal((await get(b.art, {}, server)).status, 404);
  for (const init of [{ method: "POST" }, { headers: { range: "bytes=0-1" } },
    { headers: { cookie: user.request(null).headers.get("cookie") } }, { headers: { authorization: "invalid" } }])
    assert.equal((await get(b.art, init)).status, 404);
  assert.equal((await get(b.art, {}, service, b.wasm.id)).status, 404);
  assert.equal((await get(b.wasm)).status, 404);
  assert.equal((await get(b.source)).status, 404);
  f.state.classification = "private";
  assert.equal((await get(b.art)).status, 404);
  f.state.classification = "public";
  assert.equal((await report()).usage.egressBytes, 0);
  const delivered = await get(b.art);
  assert.equal(delivered.status, 200);
  assert.equal(delivered.headers.get("cache-control"), "private, no-store");
  assert.equal(delivered.headers.get("content-disposition"), "attachment");
  assert.deepEqual(new Uint8Array(await delivered.arrayBuffer()), b.art.bytes);
  const before = await report();
  assert.equal(before.usage.egressBytes, b.art.bytes.length);
  assert.equal(f.state.bytes, 0, "a direct attachment needs no internal bundle transfer");
  // The authenticated reader and the anonymous projection share the
  // publisher's actual balance and the same signed policy revision.
  const updated = await admin.call("configure", { account, namespace, version: before.version,
    limits: { ...defaults, egressBytes: b.art.bytes.length }, previous: null });
  assert.equal((await get(b.art)).status, 404);
  await assert.rejects(user.data.serve(namespace, b.wasm.id));
  assert.deepEqual((await report()).usage, before.usage);
  await admin.call("configure", { account, namespace, version: updated, limits: null, previous: updated });
  reviewed.add(b.wasm.id);
  const delayed = await get(b.wasm);
  assert.equal(delayed.status, 200);
  live = false;
  await assert.rejects(delayed.arrayBuffer(), /storage-unavailable/);
  assert.deepEqual((await report()).usage, before.usage);
  live = true;
  const next = await b.issue("3");
  await b.index.promote(next, b.host, binding);
  assert.equal((await get(b.art)).status, 404);
});

test("published chunk delivery checks the grant on each pull and never resumes a replaced holding", async t => {
  const f = await storageFixture(t), a = await session(f);
  f.state.classification = "public";
  const { id, bytes, file, parts } = await chunkFixture(290000);
  const store = async () => a.data.storeChunks(a.namespace, id, file, parts());
  await store();
  const binding = digest(Uint8Array.of(231));
  let allowed = true;
  const grant = { binding, object: id, namespace: a.namespace, file, current: () => allowed };
  const service = f.open(null, { resolvePublished: () => grant, authorizePublic: () => true });
  const read = (pin = binding) => service.fetchPublished(new Request(origin + "/published/" + pin + "/" + id));
  assert.equal((await read(id)).status, 404);
  const admin = await session(f, true);
  const change = (limits, previous) => admin.call("configure", {
    account: a.id, namespace: a.namespace, version: previous ?? f.initial.id, previous, limits,
  });
  const denied = await change({ ...defaults, egressBytes: file.size - 1 }, null);
  assert.equal((await read()).status, 404, "check capacity before returning headers");
  const none = await change({ ...defaults, requestsPerMinute: 0 }, denied);
  assert.equal((await read()).status, 404, "check rate before returning headers");
  const exact = await change({ ...defaults, egressBytes: file.size }, none);
  const waiting = await read();
  assert.equal(waiting.status, 200);
  assert.equal((await read()).status, 404, "a pending stream holds the full reservation");
  await waiting.body.cancel();
  assert.equal((await a.call("account", a.id)).usage.egressBytes, 0);
  const reader = (await read()).body.getReader();
  const part = await reader.read();
  assert.ok(part.value.length > 0 && part.value.length < bytes.length);
  allowed = false;
  await assert.rejects(reader.read(), /storage-unavailable/);
  allowed = true;
  await change(null, exact);
  const delayed = (await read()).body.getReader();
  a.data.drop(a.namespace, id);
  await store();
  await assert.rejects(delayed.read(), /storage-unavailable/);
  const report = await a.call("account", a.id);
  assert.equal(report.usage.egressBytes, part.value.length);
  assert.equal(report.usage.storedBytes, bytes.length);
});
