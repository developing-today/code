import { chunkFixture } from "./chunk-storage-fixture.mjs";
import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest, MAX_PACK } from "../graph/pack.mjs";
import { resolveTransferPolicy } from "../graph/transfer-policy.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { sign } from "../src/payments/signing.mjs";
import { storageHost } from "../src/storage-host.mjs";
import { transferMeter } from "../src/transfer-meter.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const limits = { storedBytes: 2 << 20, egressBytes: 2 << 20, replicaRequests: 2, pinRequests: 2,
  requestsPerMinute: 30, uploadsPerMinute: 5 };
const fileOf = size => {
  const bytes = new Uint8Array(size).fill(39);
  const file = { kind: "file", format: "bytes", label: "private-item", size, hash: digest(bytes), sources: [] };
  return { file, bytes, object: descriptor(file) };
};

async function fixture(t, retentionMs) {
  const db = catalogDb();
  t.after(() => db.close());
  let at = Date.now();
  const now = () => at, advance = ms => { at += ms; };
  t.mock.method(Date, "now", now);
  const [a, b, admin] = await Promise.all([signer(), signer(), signer()]);
  const authority = new NamespaceAuthority(db);
  const user = "u-" + a.id, next = "u-" + b.id;
  const first = (await authority.primary(user)).genesis.id;
  await authority.primary(next);
  const normalize = raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() });
  const named = new NamedClaims(authority, { normalize, evidence: (actor, normalized, skeleton) => ({
    actor, owner: actor, normalized, skeleton, classification: "public", ceiling: "public", issued: at,
    expires: at + 86400000, standing: "good", gate: "standard", verification: null, minAgeMs: 0, minActivity: 1,
  }) });
  const second = (await named.claim(user, "Studio")).genesis.id;
  const control = new NamespaceControl(authority, { key: actor => actor.slice(2), ceiling: () => "public" });
  async function move() {
    const era = control.inspect(second, user).era;
    const act = async (by, operation, data) => control.commit(await signControl(by.key, {
      schema: "id.namespace.control/v1", namespace: second, actor: "u-" + by.id, era, operation,
      nonce: crypto.randomUUID(), at, data }));
    const offer = await act(a, "offer", { recipient: next });
    return act(b, "accept", { offer: offer.id });
  }
  const state = { active: true, readable: true, withdrawn: false, tier: "private", wire: 512 << 10, bytes: 0 };
  const policy = resolveTransferPolicy();
  const actor = session => state.active && (session === a ? user : session === b ? next : null);
  const meters = new Map();
  function meter(namespace, account) {
    const key = [namespace, account].join("/");
    if (!meters.has(key)) {
      const storage = catalogDb();
      t.after(() => storage.close());
      meters.set(key, transferMeter({ storage, scope: "f".repeat(64), allowed: () => true, now }));
    }
    return meters.get(key);
  }
  const open = () => storageHost(db, {
    authority, actor, operator: () => admin.id, now, retentionMs,
    access: (session, account) => session === admin ? "operator" : actor(session) === account ? "publisher" : null,
    authorize: (session, scope) => !state.withdrawn && (scope.action !== "serve" || state.readable),
    classification: () => state.tier, ceiling: () => "private",
    meter: (...args) => { if (state.lost) throw Error("observer unavailable"); return meter(...args); },
    transfer: () => ({ policy, expectedVersion: state.wrongVersion ? "0".repeat(64) : policy.version,
      bandwidthBytes: state.wire, inputs: { parallel: 2, overheadMs: 0, latencyMs: 3, bandwidth: 100,
        load: 0.3, assemblyMs: 2, bundleRatio: 0.9 },
      onBytes(n) { state.bytes += n; state.onBytes?.(); } }),
  });
  const host = open();
  async function configure(account, limits) {
    const previous = host.allowances.head(admin, account)?.id ?? null;
    const record = { previous, account, limits, actor: admin.id, at };
    return host.allowances.configure({ record, signature: await sign(admin.key, "storage-allowance", record) });
  }
  await configure(null, limits);
  return { host, db, state, first, second, user, next, a, b, admin, meter, open, configure, move, advance };
}

test("#32543 authenticated flat storage and pin/replica requests share the publisher's signed allowance", async t => {
  const { host, db, first, second, user, a, b, meter, open, configure, state } = await fixture(t);
  const item = fileOf(180000);
  assert.throws(() => host.store({}, first, item));
  assert.throws(() => host.store(b, first, item));
  assert.throws(() => host.store(a, first, { ...item, account: user }));
  let invoked = false;
  assert.throws(() => host.store(a, first, { ...item, get file() { invoked = true; return item.file; } }));
  assert.equal(invoked, false);
  const chunk = { ...item.file, label: "id.chunked/v1" };
  assert.throws(() => host.store(a, first, { ...item, file: chunk, object: descriptor(chunk) }));
  assert.throws(() => host.store(a, first, { ...item, bytes: new Uint8Array(item.bytes.length) }));
  assert.throws(() => host.store(a, first, { ...item, bytes: new Uint8Array(MAX_PACK + 1) }));
  const original = new Uint8Array(item.bytes);
  await configure(user, { ...limits, storedBytes: 359999, pinRequests: 1, replicaRequests: 1 });
  host.store(a, first, item);
  host.store(a, first, item);
  assert.equal(host.allowances.account(a, user).accountUsage.storedBytes, item.file.size);
  assert.throws(() => host.store(a, second, item), { code: "storage-denied" });
  await assert.rejects(host.serve(a, second, item.object));
  assert.equal(db.sql.exec("SELECT count(*) AS n FROM graph_holding_parts").toArray()[0].n, 2);
  await configure(user, { ...limits, pinRequests: 1, replicaRequests: 1 });
  host.store(a, second, item);
  item.bytes.fill(0);
  const restarted = open();
  const response = await restarted.serve(b, first, item.object);
  assert.deepEqual(response.bytes, original);
  assert.equal(response.observed, true);
  assert.equal(response.decision.actualBytes, state.bytes);
  assert.ok(state.bytes > original.length);
  assert.throws(() => host.request(b, first, item.object, "pin"));
  host.request(a, first, item.object, "pin");
  host.request(a, second, item.object, "replica");
  assert.throws(() => host.request(a, second, item.object, "pin"), { code: "storage-denied" });
  assert.throws(() => host.request(a, first, item.object, "replica"), { code: "storage-denied" });
  const report = host.allowances.namespace(a, second);
  assert.deepEqual(report.usage, { storedBytes: item.file.size, egressBytes: 0, replicaRequests: 1, pinRequests: 0 });
  assert.deepEqual(report.accountUsage, { storedBytes: 360000, egressBytes: state.bytes,
    replicaRequests: 1, pinRequests: 1 });
  assert.equal(report.rate.uploads, 3);
  assert.equal(meter(first, user).report().series.storage.at(-1).pinRequests, 1);
  assert.equal(meter(second, user).report().series.storage.at(-1).replicaRequests, 1);
  await configure(user, { ...limits, requestsPerMinute: 0, storedBytes: 0 });
  assert.throws(() => host.request(a, first, item.object, "replica"), { code: "storage-denied" });
  assert.equal(state.withdrawn, false);
  host.drop(a, first, item.object);
  assert.equal(host.allowances.account(a, user).accountUsage.storedBytes, 180000);
  await assert.rejects(host.serve(a, first, item.object));
  assert.equal(db.sql.exec("SELECT count(*) AS n FROM graph_holding_parts").toArray()[0].n, 2);
});

test("#32543 interrupted and revoked sends charge real wire bytes and never return the staged payload", async t => {
  const { host, first, user, a, b, meter, state, configure } = await fixture(t);
  const item = fileOf(180000);
  host.store(a, first, item);
  state.onBytes = () => { if (state.bytes > 4096) state.readable = false; };
  await assert.rejects(host.serve(b, first, item.object));
  const interrupted = state.bytes;
  assert.ok(interrupted > 4096 && interrupted < item.file.size);
  assert.equal(host.allowances.account(a, user).usage.egressBytes, interrupted);
  const log = meter(first, user).report({ decisions: true });
  assert.equal(log.decisions[0].completed, false);
  assert.equal(log.decisions[0].actualBytes, interrupted);
  assert.equal(log.series.storage.at(-1).egressBytes, interrupted);
  for (const value of [user, first, item.file.label, item.object]) assert.equal(JSON.stringify(log).includes(value), false);
  state.onBytes = null;
  state.readable = true;
  await configure(user, { ...limits, egressBytes: state.wire + interrupted });
  state.wrongVersion = true;
  await assert.rejects(host.serve(b, first, item.object));
  assert.equal(host.allowances.account(a, user).usage.egressBytes, interrupted);
  state.wrongVersion = false;
  state.lost = true;
  const sent = await host.serve(b, first, item.object);
  assert.equal(sent.observed, false);
  assert.equal(host.allowances.account(a, user).usage.egressBytes, state.bytes);
  await assert.rejects(host.serve(b, first, item.object), { code: "storage-denied" });
  assert.equal(state.withdrawn, false);
  state.withdrawn = true;
  await assert.rejects(host.serve(b, first, item.object), { code: "storage-unavailable" });
  assert.throws(() => host.request(a, first, item.object, "pin"), { code: "storage-unavailable" });
});

test("#32543 an expired flat send cannot spend the allowance reserved by a second namespace", async t => {
  const { host, first, second, user, a, b, state, configure, advance } = await fixture(t, 10);
  const item = fileOf(180000);
  await configure(user, { ...limits, egressBytes: state.wire });
  host.store(a, first, item);
  host.store(a, second, item);
  // The first request has reserved the account budget but has not yet
  // resumed from negotiation. The next request can use it only at expiry.
  const pending = host.serve(b, first, item.object);
  advance(9);
  const early = host.serve(b, second, item.object);
  advance(1);
  const replacement = host.serve(b, second, item.object);
  const [old, blocked, fresh] = await Promise.allSettled([pending, early, replacement]);
  assert.equal(old.status, "rejected");
  assert.equal(blocked.status, "rejected");
  assert.equal(blocked.reason.code, "storage-denied");
  assert.equal(fresh.status, "fulfilled");
  assert.deepEqual(fresh.value.bytes, item.bytes);
  assert.equal(fresh.value.decision.actualBytes, state.bytes);
  assert.equal(host.allowances.namespace(a, first).usage.egressBytes, 0);
  assert.equal(host.allowances.namespace(a, second).usage.egressBytes, state.bytes);
  assert.equal(host.allowances.account(a, user).usage.egressBytes, state.bytes);
});

test("#32543 a flat response expiring between frames charges only the bytes already sent", async t => {
  const { host, first, user, a, b, state, meter, advance } = await fixture(t, 10);
  const item = fileOf(180000);
  host.store(a, first, item);
  // Interrupt first between the two header frames, then during the body.
  // No later header, payload or failure marker may use the expired grant.
  for (const threshold of [0, 4096]) {
    state.bytes = 0;
    let prefix;
    state.onBytes = () => {
      if (state.bytes <= threshold) return;
      state.onBytes = null;
      prefix = state.bytes;
      advance(10);
    };
    await assert.rejects(host.serve(b, first, item.object));
    assert.ok(prefix > threshold && prefix < item.file.size);
    assert.equal(state.bytes, prefix);
    assert.equal(host.allowances.account(a, user).usage.egressBytes, prefix);
    const log = meter(first, user).report({ decisions: true });
    assert.equal(log.decisions.at(-1).completed, false);
    assert.equal(log.decisions.at(-1).actualBytes, prefix);
    assert.equal(log.series.storage.at(-1).egressBytes, prefix);
  }
});

test("#32543 a signed namespace transfer changes new charges and preserves previous holding attribution", async t => {
  const { host, second, user, next, a, b, admin, state, meter, move } = await fixture(t);
  const item = fileOf(5000);
  host.store(a, second, item);
  await move();
  assert.throws(() => host.drop(a, second, item.object));
  assert.throws(() => host.request(a, second, item.object, "replica"));
  assert.throws(() => host.allowances.namespace(a, second));
  assert.equal(host.allowances.namespace(b, second).usage.storedBytes, 0);
  assert.equal(host.allowances.namespace(admin, second).usage.storedBytes, item.file.size);
  host.request(b, second, item.object, "pin");
  state.tier = "public";
  await assert.rejects(host.serve(b, second, item.object));
  state.tier = "private";
  await host.serve(b, second, item.object);
  assert.equal(host.allowances.account(b, next).usage.egressBytes, state.bytes);
  assert.equal(host.allowances.account(a, user).usage.egressBytes, 0);
  host.drop(b, second, item.object);
  assert.equal(host.allowances.account(a, user).usage.storedBytes, 0);
  assert.equal(meter(second, user).report().series.storage.at(-1).storedBytes, -item.file.size);
  assert.equal(meter(second, next).report().series.storage[0].pinRequests, 1);
});

test("#32543 failed SQLite writes roll back admission and an active session cannot survive revocation", async t => {
  const { db, host, first, user, a, state } = await fixture(t);
  const item = fileOf(8000);
  db.sql.exec("CREATE TRIGGER inject BEFORE INSERT ON graph_holding_parts BEGIN SELECT RAISE(ABORT,'fault'); END");
  assert.throws(() => host.store(a, first, item), /fault/);
  assert.equal(host.allowances.account(a, user).rate.uploads, 0);
  assert.equal(db.sql.exec("SELECT count(*) AS n FROM graph_holdings").toArray()[0].n, 0);
  db.sql.exec("DROP TRIGGER inject");
  host.store(a, first, item);
  state.onBytes = () => { state.active = false; };
  await assert.rejects(host.serve(a, first, item.object));
  assert.throws(() => host.allowances.account(a, user));
  state.active = true;
  assert.ok(state.bytes > 0);
  assert.equal(host.allowances.account(a, user).usage.egressBytes, state.bytes);
});

test("#32543 chunked files reserve once and charge only verified payload delivered across a restart", async t => {
  const { host, a, b, first, user, configure, open, meter, db, state } = await fixture(t);
  const size = MAX_PACK + 769;
  const { id, file, bytes, parts } = await chunkFixture(size);
  const store = source => host.storeChunks(a, first, id, file, source);
  let pulled = false;
  await assert.rejects(store((function* () { pulled = true; yield bytes; })()), { code: "storage-denied" });
  assert.equal(pulled, false);
  await configure(user, { ...limits, storedBytes: size, egressBytes: size + 600000, uploadsPerMinute: 1 });
  await store((async function* () {
    assert.equal(host.allowances.namespace(a, first).usage.storedBytes, 0);
    await assert.rejects(host.readChunks(b, first, id).next());
    yield* parts();
  })());
  assert.equal(host.allowances.account(a, user).rate.uploads, 1);
  assert.equal(host.allowances.namespace(a, first).usage.storedBytes, size);
  await assert.rejects(host.serve(a, first, id));
  const restarted = open();
  restarted.request(a, first, id, "replica");
  restarted.request(a, first, id, "pin");
  let offset = 0;
  for await (const part of restarted.readChunks(b, first, id)) {
    assert.ok(part.byteLength <= 256 << 10);
    assert.deepEqual(part, bytes.subarray(offset, offset + part.length));
    offset += part.length;
  }
  assert.equal(offset, size);
  assert.equal(meter(first, user).report().series.storage.at(-1).egressBytes, size);
  await assert.rejects(restarted.readChunks(b, first, id).next(), { code: "storage-denied" });
  const start = 262143, end = start + 9;
  const range = [];
  for await (const part of restarted.readChunks(b, first, id, { start, end })) {
    assert.equal(part.buffer.byteLength, part.length);
    range.push(...part);
  }
  assert.deepEqual(range, [...bytes.subarray(start, end)]);
  state.lost = true;
  for await (const part of restarted.readChunks(b, first, id, { end: 500000 })) {
    offset += part.length;
    break;
  }
  const stream = restarted.readChunks(b, first, id, { end: 300000 });
  offset += (await stream.next()).value.length;
  state.withdrawn = true;
  await assert.rejects(stream.next());
  state.withdrawn = false;
  assert.deepEqual(restarted.allowances.namespace(a, first).usage,
    { storedBytes: size, egressBytes: offset + 9, pinRequests: 1, replicaRequests: 1 });
  restarted.drop(a, first, id);
  assert.equal(db.sql.exec("SELECT count(*) AS n FROM graph_holding_chunks").toArray()[0].n, 0);
  assert.equal(restarted.allowances.account(a, user).accountUsage.storedBytes, 0);
});

test("#32543 interrupted, corrupt and superseded chunk uploads release their own reservation", async t => {
  const { host, a, first, user, configure, db, state } = await fixture(t);
  const { id, file, parts, bytes } = await chunkFixture(370000);
  const store = source => host.storeChunks(a, first, id, file, source);
  const empty = () => {
    for (const table of ["storage_uploads", "graph_holding_chunks", "graph_holdings", "storage_items"])
      assert.equal(db.sql.exec("SELECT count(*) AS n FROM " + table).toArray()[0].n, 0);
  };
  await configure(user, { ...limits, storedBytes: file.size });
  await assert.rejects(store((async function* () {
    assert.throws(() => host.store(a, first, fileOf(1)), { code: "storage-denied" });
    yield* parts();
    state.withdrawn = true;
  })()));
  state.withdrawn = false;
  empty();
  await assert.rejects(store([bytes.slice(1)]));
  empty();
  await assert.rejects(store((async function* () {
    yield* parts();
    await configure(user, { ...limits, storedBytes: 0 });
  })()), { code: "storage-denied" });
  empty();
  await configure(user, { ...limits, storedBytes: file.size });
  await store(parts());
  db.sql.exec("UPDATE graph_holding_chunks SET payload=? WHERE length(payload)>1000", new Uint8Array(1));
  await assert.rejects(host.readChunks(a, first, id).next());
  assert.equal(host.allowances.namespace(a, first).usage.egressBytes, 0);
  host.drop(a, first, id);
  empty();
});

test("#32543 stale generation cannot commit or delete a replacement, even after expiry", async t => {
  const { host, open, a, first, user, db } = await fixture(t);
  const { id, file, parts } = await chunkFixture(530000);
  const arrived = Promise.withResolvers(), resume = Promise.withResolvers();
  const stalled = host.storeChunks(a, first, id, file, (async function* () {
    yield* parts();
    arrived.resolve();
    await resume.promise;
  })());
  await arrived.promise;
  try {
    assert.equal(host.pruneUploads(), 0);
    assert.equal(host.allowances.namespace(a, first).usage.storedBytes, 0);
    assert.ok(db.sql.exec("SELECT count(*) AS n FROM graph_holding_chunks").toArray()[0].n > 0);
    db.sql.exec("UPDATE storage_uploads SET expires=?", Date.now());
    const fresh = open();
    assert.equal(db.sql.exec("SELECT count(*) AS n FROM graph_holding_chunks").toArray()[0].n, 0);
    await fresh.storeChunks(a, first, id, file, parts());
    assert.equal(fresh.allowances.account(a, user).accountUsage.storedBytes, file.size);
  } finally { resume.resolve(); }
  await assert.rejects(stalled);
  const stream = host.readChunks(a, first, id);
  const sent = (await stream.next()).value.length;
  host.drop(a, first, id);
  await host.storeChunks(a, first, id, file, parts());
  await assert.rejects(stream.next());
  assert.equal(host.allowances.namespace(a, first).usage.egressBytes, sent);
  assert.equal(host.allowances.namespace(a, first).usage.storedBytes, file.size);
});

test("#32543 a flat upload reclaims an expired stream's capacity without a host restart", async t => {
  const { host, first, second, a, user, configure, db, advance } = await fixture(t);
  const { id, file, parts } = await chunkFixture(370000);
  await configure(user, { ...limits, storedBytes: file.size });
  const ready = Promise.withResolvers(), resume = Promise.withResolvers();
  const stalled = host.storeChunks(a, first, id, file, (async function* () {
    yield* parts();
    ready.resolve();
    await resume.promise;
  })());
  await ready.promise;
  const item = fileOf(file.size);
  try {
    advance(899_999);
    assert.throws(() => host.store(a, second, item), { code: "storage-denied" });
    assert.ok(db.sql.exec("SELECT 1 FROM graph_holding_chunks LIMIT 1").toArray().length);
    advance(1);
    host.store(a, second, item);
    assert.equal(db.sql.exec("SELECT 1 FROM graph_holding_chunks LIMIT 1").toArray().length, 0);
    assert.equal(db.sql.exec("SELECT 1 FROM storage_uploads LIMIT 1").toArray().length, 0);
  } finally {
    resume.resolve();
    await assert.rejects(stalled, { code: "storage-unavailable" });
  }
  assert.equal(host.allowances.namespace(a, second).usage.storedBytes, item.bytes.length);
  assert.deepEqual((await host.serve(a, second, item.object)).bytes, item.bytes);
});
