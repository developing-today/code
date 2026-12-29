import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { StorageAllowances } from "../src/storage-allowances.mjs";
import { StorageUsage } from "../src/storage-usage.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const id = value => commitment("quota-test", value);
const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64), group = "group:" + id("team");
const personal = id("alice"), alias = id("also alice"), other = id("bob"), team = id("collective");
const defaults = { storedBytes: 10, egressBytes: 10, replicaRequests: 1, pinRequests: 1,
  requestsPerMinute: 6, uploadsPerMinute: 2 };
const zero = Object.fromEntries(Object.keys(defaults).map(name => [name, 0]));

async function fixture(t) {
  const db = catalogDb();
  t.after(() => db.close());
  const [admin, next] = await Promise.all([signer(), signer()]);
  const state = { now: 1_000_000, operator: admin.id, member: true };
  const owners = new Map([[personal, alice], [alias, alice], [other, bob], [team, group]]);
  const now = () => state.now, publisher = namespace => owners.get(namespace);
  const access = (session, account, namespace) => {
    if (session === state.operator) return "operator";
    if (namespace !== null && account !== publisher(namespace)) return null;
    if (session === account && [alice, bob].includes(account)) return "publisher";
    if (session === alice && account === group && state.member) return "publisher";
    return null;
  };
  const usage = new StorageUsage(db, { publisher, now, retentionMs: 120_000 });
  const options = { usage, publisher, operator: () => state.operator, access, now };
  const restart = () => new StorageAllowances(db, options);
  const limits = restart();
  async function signed(account, values, key = admin, patch = {}) {
    const previous = limits.head(state.operator, account)?.id ?? null;
    const record = { actor: key.id, account, previous, at: now(), limits: values, ...patch };
    return { record, signature: await sign(key.key, "storage-allowance", record) };
  }
  const configure = async (...args) => limits.configure(await signed(...args));
  let seq = 0;
  const hit = (namespace, kind, object = id("object"), bytes = 1) => usage.apply({
    id: id(++seq), namespace, kind, object, ...(kind === "store" && { bytes }),
  }, limits.admit);
  const transfer = (namespace, bytes) => usage.meter({ id: id(++seq), namespace, bytes,
    meter: { observe: () => false } }, limits.admit);
  return { admin, next, state, db, owners, usage, options, restart, limits, configure, signed, hit, transfer };
}

test("#32543 signed defaults, stale-key and predecessor guards survive restart", async t => {
  const { db, limits, restart, state, admin, next, signed, configure, hit } = await fixture(t);
  assert.equal(limits.head(admin.id, null), null);
  assert.throws(() => hit(personal, "pin"));
  await assert.rejects(configure(alice, defaults));
  await assert.rejects(configure(null, defaults, next));
  const first = await signed(null, defaults);
  await assert.rejects(limits.configure({ ...first, record: { ...first.record, limits: zero } }));
  const one = await limits.configure(first);
  assert.deepEqual(await restart().configure(first), one);
  assert.ok(Object.isFrozen(one.record.limits));
  assert.throws(() => db.sql.exec("DELETE FROM storage_allowances"));
  assert.throws(() => db.sql.exec("UPDATE storage_allowances SET data='{}'"));
  for (const values of [null, { ...defaults, pinRequests: -1 }, { ...defaults, paid: true },
    { ...defaults, storedBytes: Number.MAX_SAFE_INTEGER + 1 }]) {
    const input = { ...first.record, previous: one.id, limits: values };
    await assert.rejects(limits.configure({ record: input, signature: first.signature }));
  }
  const old = await signed(null, { ...defaults, pinRequests: 4 });
  await configure(null, { ...defaults, pinRequests: 2 });
  await assert.rejects(limits.configure(old));
  const updating = limits.configure(await signed(null, defaults));
  state.operator = next.id;
  await assert.rejects(updating);
  assert.throws(() => limits.head(admin.id, null));
  assert.throws(() => hit(alias, "pin"));
  await configure(null, defaults, next);
  assert.equal(restart().account(alice, alice).limits.pinRequests, 1);
  assert.equal(hit(alias, "pin").delta.pinRequests, 1);
});

test("#32543 independent user and group overrides include zero and explicit reset without forgiving usage", async t => {
  const { limits, admin, configure, hit, restart, state } = await fixture(t);
  const initial = await configure(null, defaults);
  await configure(alice, { ...defaults, storedBytes: 20 });
  await configure(group, zero);
  assert.throws(() => hit(team, "store"), /storage-denied/);
  assert.throws(() => hit(team, "pin"), /storage-denied/);
  hit(personal, "store", id("a"), 9);
  hit(alias, "store", id("b"), 10);
  assert.equal(limits.namespace(alice, alias).usage.storedBytes, 10);
  assert.equal(limits.namespace(alice, alias).accountUsage.storedBytes, 19);
  assert.equal(limits.account(alice, alice).scope, "account");
  assert.equal(limits.account(admin.id, group).limits.storedBytes, 0);
  assert.throws(() => limits.account(bob, alice));
  assert.throws(() => limits.head(alice, alice));
  assert.throws(() => limits.namespace(alice, other));
  assert.throws(() => limits.namespace(bob, team));
  assert.equal(limits.account(alice, group).limits.pinRequests, 0);
  state.member = false;
  assert.throws(() => limits.account(alice, group));
  await configure(group, null);
  hit(team, "store", id("team"), 10);
  hit(other, "store", id("other"), 10);
  const reset = await configure(alice, null);
  assert.equal(restart().head(admin.id, alice).id, reset.id);
  assert.equal(limits.account(alice, alice).version, initial.id);
  assert.equal(limits.account(alice, alice).scope, "default");
  state.now += 60_000;
  assert.throws(() => hit(alias, "store", id("c"), 1), /storage-denied/);
  hit(alias, "drop", id("b"));
  hit(alias, "store", id("c"), 1);
  assert.equal(limits.account(alice, alice).usage.storedBytes, 10);
});

test("#32543 rolling account request and upload rates span aliases and count accepted operations only", async t => {
  const { configure, limits, usage, hit, transfer, restart, state } = await fixture(t);
  await configure(null, { ...defaults, requestsPerMinute: 3, uploadsPerMinute: 1 });
  const bytes = new Uint8Array([1, 2, 3]);
  const file = { kind: "file", format: "record", label: "fixture", size: bytes.length, hash: digest(bytes), sources: [] };
  const put = { id: id("put"), namespace: personal, object: descriptor(file), file, bytes };
  usage.store(put, limits.admit);
  assert.equal(usage.store(put, limits.admit).duplicate, true);
  assert.throws(() => hit(alias, "store"), /storage-denied/);
  hit(personal, "pin");
  assert.throws(() => hit(alias, "pin"), /storage-denied/);
  hit(alias, "replica");
  assert.throws(() => transfer(alias, 1), /storage-denied/);
  assert.deepEqual(restart().account(alice, alice).rate, { requests: 3, uploads: 1 });
  hit(other, "pin");
  state.now += 59_999;
  assert.throws(() => hit(alias, "store"), /storage-denied/);
  state.now++;
  hit(alias, "store");
  assert.throws(() => hit(personal, "replica"), /storage-denied/);
  assert.deepEqual(limits.namespace(alice, alias).rate, { requests: 1, uploads: 1 });
  state.now += 60_000;
  hit(alias, "replica");
  assert.equal(limits.account(alice, alice).usage.replicaRequests, 1);
});

test("#32543 reserve concurrent egress before sending and redact the prior publisher after transfer", async t => {
  const { configure, limits, transfer, state, owners, admin } = await fixture(t);
  await configure(null, defaults);
  const first = transfer(personal, 6);
  assert.throws(() => transfer(alias, 5), /storage-denied/);
  assert.equal(first.observe({ decision: { actualBytes: 3 } }), false);
  const second = transfer(alias, 7);
  second.observe({ decision: { actualBytes: 7 } });
  assert.throws(() => transfer(personal, 1), /storage-denied/);
  assert.equal(limits.account(alice, alice).usage.egressBytes, 10);
  owners.set(personal, bob);
  assert.throws(() => limits.namespace(alice, personal));
  assert.equal(limits.namespace(bob, personal).usage.egressBytes, 0);
  assert.equal(limits.namespace(admin.id, personal).usage.egressBytes, 3);
  transfer(personal, 5).observe({ decision: { actualBytes: 5 } });
  assert.equal(limits.namespace(bob, personal).usage.egressBytes, 5);
  assert.equal(limits.account(alice, alice).usage.egressBytes, 10);
  state.now += 120_000;
  assert.equal(limits.namespace(admin.id, personal).usage.egressBytes, 0);
  assert.equal(limits.account(alice, alice).windowMs, 120_000);
});

test("#32543 allowance writes roll back with a publisher change and stale or copied callbacks refuse", async t => {
  const { configure, limits, owners, usage, options } = await fixture(t);
  await configure(null, defaults);
  const input = { id: id("once"), namespace: personal, object: id("payload"), kind: "pin" };
  let saved;
  assert.throws(() => usage.apply(input, event => {
    saved = event;
    assert.throws(() => limits.admit({ ...event }));
    const admitted = limits.admit(event);
    owners.set(personal, bob);
    return admitted;
  }), /storage-publisher/);
  owners.set(personal, alice);
  assert.throws(() => limits.admit(saved));
  assert.equal(limits.account(alice, alice).rate.requests, 0);
  const otherDb = catalogDb();
  t.after(() => otherDb.close());
  const wrong = new StorageAllowances(otherDb, options);
  assert.throws(() => usage.apply(input, wrong.admit));
  assert.equal(usage.apply(input, limits.admit).delta.pinRequests, 1);
});

test("#32543 namespace, account and rate counters use one report cutoff", async t => {
  const { configure, limits, state, hit } = await fixture(t);
  await configure(null, defaults);
  hit(personal, "pin");
  state.now += 60_000;
  hit(personal, "replica");
  let next = state.now + 59_999;
  Object.defineProperty(state, "now", { get: () => next++ });
  const before = limits.namespace(alice, personal);
  assert.equal(before.asOf, 1_119_999);
  assert.equal(before.usage.pinRequests, 1);
  assert.deepEqual(before.usage, before.accountUsage);
  assert.equal(before.rate.requests, 1);
  const after = limits.namespace(alice, personal);
  assert.equal(after.asOf, 1_120_000);
  assert.equal(after.usage.pinRequests, 0);
  assert.equal(after.usage.replicaRequests, 1);
  assert.deepEqual(after.usage, after.accountUsage);
  assert.equal(after.rate.requests, 0);
});

test("#32543 account access must still cover the namespace report at delivery", async t => {
  const { configure, options, db } = await fixture(t);
  await configure(null, defaults);
  let checks = 0;
  const limits = new StorageAllowances(db, { ...options, access(session, account, namespace) {
    if (namespace === null && ++checks > 1) return null;
    return options.access(session, account, namespace);
  } });
  assert.throws(() => limits.namespace(alice, personal), { code: "storage-allowance" });
});
