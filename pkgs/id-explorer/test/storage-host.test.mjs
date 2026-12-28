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

async function fixture(t) {
  const db = catalogDb();
  t.after(() => db.close());
  const at = Date.now(), now = () => at;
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
    authority, actor, operator: () => admin.id, now,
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
  return { host, db, state, first, second, user, next, a, b, admin, meter, open, configure, move };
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
