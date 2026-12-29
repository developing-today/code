import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { deliverTransfer } from "../graph/transfer-delivery.mjs";
import { resolveTransferPolicy } from "../graph/transfer-policy.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { catalogRoot, initializeControl } from "../src/namespace-state.mjs";
import { isStorageAdmission, StorageUsage } from "../src/storage-usage.mjs";
import { transferMeter } from "../src/transfer-meter.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = value => digest(new TextEncoder().encode(String(value)));
const alice = "u-" + "a".repeat(64), bob = "u-" + "b".repeat(64), group = "group:" + id("group");
const first = id("first"), second = id("second"), third = id("third");
const bytes = new Uint8Array(8192).fill(123);
const file = { kind: "file", label: "private-source", format: "bytes", hash: digest(bytes), size: bytes.length, sources: [] };
const object = descriptor(file);
const allow = () => true;
const zero = { storedBytes: 0, egressBytes: 0, replicaRequests: 0, pinRequests: 0 };
const event = (key, kind, namespace = first) => ({ id: id(key), kind, namespace, object });

function fixture(t) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const state = { time: 1000 }, now = () => state.time;
  const owners = new Map([[first, alice], [second, alice], [third, group]]);
  const publisher = namespace => owners.get(namespace);
  const open = () => new StorageUsage(storage, { publisher, now, retentionMs: 10_000 });
  const meter = transferMeter({ storage, scope: "f".repeat(64), allowed: allow, now });
  return { storage, open, meter, owners, state, usage: open() };
}

test("storage: verify graph bytes and attribute from the current catalog, never from the upload", async t => {
  const { storage, meter } = fixture(t);
  const names = new NamespaceAuthority(storage);
  const { genesis } = await names.primary(alice);
  initializeControl(names.sql);
  const usage = new StorageUsage(storage, { publisher: namespace => catalogRoot(names.sql, namespace)?.owner });
  const put = { id: id("put"), namespace: genesis.id, object, bytes, file };
  const receipt = usage.store(put, allow, meter);
  assert.equal(receipt.account, alice);
  assert.equal(receipt.delta.storedBytes, bytes.length);
  assert.equal(usage.store(put, allow, meter).duplicate, true);
  assert.throws(() => usage.store({ ...put, id: id("tamper"), bytes: new Uint8Array(bytes.length) }, allow));
  assert.throws(() => usage.store({ ...put, id: id("wrong"), object: id("forged") }, allow));
  assert.throws(() => usage.apply({ ...event("inject", "pin", genesis.id), account: bob }, allow));
  assert.deepEqual(usage.namespace(genesis.id), { ...zero, storedBytes: bytes.length });
  assert.deepEqual(usage.account(alice), usage.namespace(genesis.id));
  assert.deepEqual(usage.account(bob), zero);
  assert.equal(meter.report().n, 1);
});

test("storage: live objects survive expiry and replayed receipts cannot remove new holdings", t => {
  const { usage, open, state, meter, storage } = fixture(t);
  const put = { ...event("add", "store"), bytes: 99 };
  usage.apply(put, allow, meter);
  usage.apply({ ...put, id: id("retry") }, allow, meter);
  assert.equal(usage.account(alice).storedBytes, 99);
  assert.throws(() => usage.apply({ ...put, id: id("resize"), bytes: 100 }, allow));
  usage.apply({ ...put, id: id("copy"), namespace: second }, allow);
  usage.apply({ ...put, id: id("team"), namespace: third }, allow);
  assert.equal(usage.account(alice).storedBytes, 198);
  assert.equal(usage.account(group).storedBytes, 99);
  const drop = event("release", "drop");
  assert.equal(usage.apply(drop, undefined, meter).delta.storedBytes, -99);
  usage.apply({ ...put, id: id("re-add") }, allow);
  const request = event("replicate", "replica");
  usage.apply(request, allow);
  state.time += 86_400_000;
  const restarted = open();
  restarted.prune();
  assert.equal(storage.sql.exec("SELECT count(*) AS n FROM storage_events").toArray()[0].n, 0);
  assert.equal(restarted.apply(request, allow).duplicate, true);
  assert.equal(restarted.apply(drop).duplicate, true);
  assert.equal(restarted.account(alice).replicaRequests, 0);
  assert.equal(restarted.namespace(first).storedBytes, 99);
  assert.equal(restarted.account(alice).storedBytes, 198);
  assert.throws(() => restarted.apply({ ...drop, namespace: second }));
});

test("storage: admission checks both scopes, rolls back denial and expires requests on the exact boundary", t => {
  const { storage, usage, owners, state } = fixture(t);
  storage.sql.exec("CREATE TABLE permit_spend(n INTEGER)");
  const request = event("request", "pin");
  assert.throws(() => usage.apply(request, () => {
    storage.sql.exec("INSERT INTO permit_spend VALUES(1)");
    return false;
  }), { code: "storage-denied" });
  assert.equal(storage.sql.exec("SELECT * FROM permit_spend").toArray().length, 0);
  assert.throws(() => usage.apply(request, async () => true));
  assert.throws(() => usage.apply(request));
  assert.throws(() => usage.apply(request, () => { owners.set(first, bob); return true; }));
  owners.set(first, alice);
  assert.deepEqual(usage.account(alice), zero);
  const gate = ({ accountUsage, namespaceUsage, delta }) => {
    assert.equal(Object.isFrozen(accountUsage), true);
    return namespaceUsage.pinRequests + delta.pinRequests <= 1 &&
      accountUsage.pinRequests + delta.pinRequests <= 1;
  };
  usage.apply(request, gate);
  assert.equal(usage.apply(request, assert.fail).duplicate, true);
  assert.throws(() => usage.apply(event("another", "pin", second), gate));
  usage.apply(event("group", "pin", third), gate);
  state.time++;
  usage.apply(event("replica", "replica"), gate);
  state.time += 9999;
  assert.deepEqual(usage.account(alice), { ...zero, replicaRequests: 1 });
  assert.deepEqual(usage.account(group), zero);
  usage.apply(event("another", "pin", second), gate);
  state.time++;
  assert.deepEqual(usage.account(alice), { ...zero, pinRequests: 1 });
});

test("storage: another namespace cannot exceed a shared reservation or double-complete it after restart", t => {
  const { open, usage, meter, owners } = fixture(t);
  const permit = ({ accountUsage, delta }) => accountUsage.egressBytes + delta.egressBytes <= 100;
  const transfer = { id: id("one"), namespace: first, bytes: 70, meter };
  usage.meter(transfer, permit);
  assert.deepEqual(usage.account(alice), zero);
  assert.equal(usage.account(alice, { reserved: true }).egressBytes, 70);
  assert.throws(() => usage.meter(transfer, permit));
  const other = { ...transfer, id: id("two"), namespace: second, bytes: 40 };
  assert.throws(() => usage.meter(other, permit));
  const restarted = open();
  owners.set(first, bob);
  const completion = { id: transfer.id, namespace: first, bytes: 24 };
  assert.throws(() => restarted.reconcile({ ...completion, namespace: second }));
  assert.equal(restarted.reconcile(completion), true);
  assert.equal(restarted.reconcile(completion), false);
  assert.throws(() => restarted.reconcile({ ...completion, bytes: 0 }));
  assert.equal(restarted.account(alice).egressBytes, 24);
  assert.equal(restarted.account(bob).egressBytes, 0);
  restarted.meter(other, permit);
  assert.equal(restarted.account(alice, { reserved: true }).egressBytes, 64);
});

test("storage: admission authority expires with the write and ownership changes do not leak historical usage", t => {
  const { storage, usage, owners, open } = fixture(t);
  const another = open();
  let captured;
  usage.apply(event("request", "replica"), request => {
    captured = request;
    assert.equal(isStorageAdmission(usage, storage, request), true);
    assert.equal(isStorageAdmission(another, storage, request), false);
    assert.equal(isStorageAdmission(usage, { ...storage }, request), false);
    assert.equal(isStorageAdmission(usage, storage, { ...request }), false);
    return true;
  });
  assert.equal(isStorageAdmission(usage, storage, captured), false);
  assert.equal(usage.windowMs, 10_000);
  owners.set(first, bob);
  usage.apply(event("changed", "pin"), allow);
  assert.deepEqual(usage.namespace(first, { account: bob }), { ...zero, pinRequests: 1 });
  assert.deepEqual(usage.namespace(first, { account: alice }), { ...zero, replicaRequests: 1 });
  assert.deepEqual(usage.namespace(first), { ...zero, replicaRequests: 1, pinRequests: 1 });
});

test("storage: #32489 actual wire bytes, including interrupted transfers, feed the redacted #32474 series", async t => {
  const { usage, meter } = fixture(t);
  const policy = resolveTransferPolicy();
  async function transfer(name, interrupted) {
    const handle = usage.meter({ id: id(name), namespace: first, bytes: 64 << 10, meter }, allow);
    let measured = 0, active = true;
    const send = deliverTransfer({
      meter: handle, budget: handle.budget, items: [{ object, file, ratio: 1 }], store: new Map(),
      authorize: () => active ? "public" : false,
      policy, expectedVersion: policy.version,
      inputs: { load: 0.3, parallel: 2, overheadMs: 0, latencyMs: 3, bandwidth: 100, assemblyMs: 2, bundleRatio: 0.9 },
      source() { if (interrupted) active = false; return bytes; },
      onBytes(n) { measured += n; },
    });
    if (interrupted) await assert.rejects(send);
    else {
      const { observed, decision } = await send;
      assert.equal(observed, true);
      assert.equal(decision.actualBytes, measured);
    }
    return measured;
  }
  const firstSend = await transfer("success", false);
  const interrupted = await transfer("partial", true);
  assert.ok(firstSend >= bytes.length);
  assert.equal(usage.account(alice).egressBytes, firstSend + interrupted);
  usage.apply(event("pin", "pin"), allow, meter);
  usage.apply(event("replica", "replica"), allow, meter);
  usage.store({ namespace: first, id: id("write"), file, bytes, object }, allow, meter);
  usage.apply(event("drop", "drop"), undefined, meter);
  const evidence = meter.report({ decisions: true });
  assert.deepEqual(evidence.decisions.map(d => d.completed), [true, false]);
  assert.deepEqual(evidence.series.storage.map(row => row.egressBytes), [firstSend, interrupted, 0, 0, 0, 0]);
  assert.deepEqual(evidence.series.storage.map(row => row.storedBytes), [0, 0, 0, 0, bytes.length, -bytes.length]);
  assert.equal(evidence.series.storage[2].pinRequests, 1);
  assert.equal(evidence.series.storage[3].replicaRequests, 1);
  for (const privateData of [object, first, alice, file.label, id("success")])
    assert.equal(JSON.stringify(evidence).includes(privateData), false);
});

test("storage: a lost observer never excuses consumed bytes, and untrusted or unsafe counters fail closed", t => {
  const { usage, owners, meter } = fixture(t);
  const unavailable = { observe() { throw Error("telemetry unavailable"); } };
  const handle = usage.meter({ id: id("serve"), namespace: first, bytes: 40, meter: unavailable }, allow);
  assert.equal(handle.observe({ decision: { estimatedBytes: 5 } }), false);
  assert.equal(usage.namespace(first, { reserved: true }).egressBytes, 40);
  assert.equal(handle.observe({ decision: { actualBytes: 19, completed: false } }), false);
  assert.equal(usage.namespace(first).egressBytes, 19);
  assert.equal(usage.namespace(first, { reserved: true }).egressBytes, 19);
  for (const bytes of [-1, NaN, 1.5, Number.MAX_SAFE_INTEGER]) {
    assert.throws(() => usage.apply({ id: id(bytes), namespace: first, kind: "egress", bytes }));
  }
  assert.equal(meter.observe({ storage: { ...zero, pinRequests: 2 } }), false);
  assert.equal(meter.observe({ storage: { ...zero, egressBytes: -1 } }), false);
  assert.throws(() => usage.apply(event("foreign", "pin", id("unregistered")), allow));
  owners.set(first, "u-" + "0".repeat(64));
  assert.throws(() => usage.apply(event("guest", "pin"), allow));
});
