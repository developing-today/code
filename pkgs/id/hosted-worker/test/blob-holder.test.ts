// #29536 slice 1: the plaintext blob holder ledger. Proven against the
// real ReferenceStore, ReferenceIndex and GcSweeper on in-memory SQLite
// (node:sqlite), with a fake R2 bucket, in the harness shape of
// test/gc-sweep.test.ts. Oracle: the "Verified when" list of
// doc/2026-12-23T19-55-00Z_design_hosted_plaintext_blob_gc.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BareHashBlobAdapter, BlobHolderLedger, DRY_SWEEPS_BEFORE_LIVE, holderShard } from "../src/blob-holder.ts";
import { FailClosed } from "../src/routing.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const H1 = "ab" + "01".repeat(31);
const H2 = "ab" + "02".repeat(31);
const OTHER_SHARD = "cd" + "01".repeat(31);
const T0 = "2026-12-23T00:00:00.000Z";
const DAY = 24 * 60 * 60 * 1000;
const at = (ms: number) => new Date(Date.parse(T0) + ms).toISOString();

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function fakeBucket() {
  const objects = new Map<string, Uint8Array>();
  return {
    objects,
    async head(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(_key: string) {
      return null;
    },
    async put(key: string, value: ArrayBuffer | Uint8Array) {
      objects.set(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

function makeLedger(bucket = fakeBucket(), shard = "ab") {
  let n = 0;
  const ledger = new BlobHolderLedger(fakeSql(), {
    jurisdiction: "us",
    shard,
    bucket,
    newId: () => (++n).toString(16).padStart(32, "0"),
  });
  ledger.ensureSchema();
  return { ledger, bucket };
}

/** Backfill, then the dry sweeps that allow `live`, then promote. */
async function goLive(ledger: BlobHolderLedger, now: string) {
  ledger.recordBackfill("backfill-1");
  for (let i = 0; i < DRY_SWEEPS_BEFORE_LIVE; i++) await ledger.sweep({ now });
  ledger.promote();
}

test("the shard is the first two hex characters of the hash", () => {
  assert.equal(holderShard(H1), "ab");
  assert.equal(holderShard(OTHER_SHARD), "cd");
  assert.throws(() => holderShard("not-a-hash"), FailClosed);
});

test("a blob held by two users survives one release and is reclaimed after the second plus grace", async () => {
  const { ledger, bucket } = makeLedger();
  await bucket.put(H1, new Uint8Array([1]));
  assert.deepEqual(ledger.admit(H1, A, { now: T0 }), { action: "proceed", created: true });
  assert.deepEqual(ledger.admit(H1, B, { now: T0 }), { action: "proceed", created: true });
  assert.deepEqual(ledger.admit(H1, A, { now: T0 }), { action: "proceed", created: false }, "admit is idempotent");
  await goLive(ledger, T0);

  assert.equal(ledger.release(H1, A, { now: at(DAY) }), true);
  assert.equal(ledger.holderCount(H1), 1);
  let s = await ledger.sweep({ now: at(30 * DAY) });
  assert.deepEqual(s.deleted, [], "B still holds the hash");
  assert.ok(bucket.objects.has(H1));

  assert.equal(ledger.release(H1, B, { now: at(31 * DAY) }), true);
  assert.equal(ledger.release(H1, B, { now: at(31 * DAY) }), false, "release is idempotent");
  s = await ledger.sweep({ now: at(32 * DAY) });
  assert.equal(s.marked, 1);
  assert.deepEqual(s.deleted, [], "inside the 7-day grace nothing is deleted");
  assert.ok(bucket.objects.has(H1));

  s = await ledger.sweep({ now: at(40 * DAY) });
  assert.equal(s.mode, "live");
  assert.deepEqual(s.deleted, [H1]);
  assert.ok(!bucket.objects.has(H1), "the bare-hash object is gone");
});

test("a new holder inside the grace period rescues the hash", async () => {
  const { ledger, bucket } = makeLedger();
  await bucket.put(H1, new Uint8Array([1]));
  ledger.admit(H1, A, { now: T0 });
  await goLive(ledger, T0);
  ledger.release(H1, A, { now: at(DAY) });
  await ledger.sweep({ now: at(2 * DAY) });
  ledger.admit(H1, B, { now: at(3 * DAY) });
  const s = await ledger.sweep({ now: at(20 * DAY) });
  assert.deepEqual(s.deleted, []);
  assert.ok(bucket.objects.has(H1));
});

test("an upload after the fenced delete is told to restage, and is collected again later", async () => {
  const { ledger, bucket } = makeLedger();
  await bucket.put(H1, new Uint8Array([1]));
  ledger.admit(H1, A, { now: T0 });
  await goLive(ledger, T0);
  ledger.release(H1, A, { now: at(DAY) });
  await ledger.sweep({ now: at(2 * DAY) });
  assert.deepEqual((await ledger.sweep({ now: at(10 * DAY) })).deleted, [H1]);

  const again = ledger.admit(H1, B, { now: at(11 * DAY) });
  assert.deepEqual(again, { action: "restage", created: true }, "the writer must put the bytes again");
  await bucket.put(H1, new Uint8Array([1]));

  ledger.release(H1, B, { now: at(12 * DAY) });
  await ledger.sweep({ now: at(13 * DAY) });
  assert.deepEqual((await ledger.sweep({ now: at(21 * DAY) })).deleted, [H1], "re-staged bytes are collectable again");
  assert.ok(!bucket.objects.has(H1));
});

test("a dry ledger never deletes, and cannot go live without a backfill and two dry sweeps", async () => {
  const { ledger, bucket } = makeLedger();
  await bucket.put(H1, new Uint8Array([1]));
  ledger.admit(H1, A, { now: T0 });
  ledger.release(H1, A, { now: T0 });
  await ledger.sweep({ now: at(DAY) });
  const s = await ledger.sweep({ now: at(30 * DAY) });
  assert.equal(s.mode, "dry");
  assert.equal(s.due, 1, "the dry report counts what a live sweep would collect");
  assert.deepEqual(s.deleted, []);
  assert.ok(bucket.objects.has(H1));

  assert.throws(
    () => ledger.promote(),
    (e: unknown) => e instanceof FailClosed && e.code === "holder_backfill_missing",
  );
  ledger.recordBackfill("backfill-1");
  assert.throws(
    () => ledger.promote(),
    (e: unknown) => e instanceof FailClosed && e.code === "holder_dry_sweeps_missing",
  );
  await ledger.sweep({ now: at(31 * DAY) });
  assert.throws(
    () => ledger.promote(),
    (e: unknown) => e instanceof FailClosed && e.code === "holder_dry_sweeps_missing",
  );
  await ledger.sweep({ now: at(32 * DAY) });
  ledger.promote();
  assert.equal(ledger.mode(), "live");
  assert.deepEqual((await ledger.sweep({ now: at(33 * DAY) })).deleted, [H1]);
});

test("a hash never admitted to the ledger is never collected", async () => {
  const { ledger, bucket } = makeLedger();
  await bucket.put(H2, new Uint8Array([2]));
  await goLive(ledger, T0);
  const s = await ledger.sweep({ now: at(60 * DAY) });
  assert.equal(s.marked, 0);
  assert.ok(bucket.objects.has(H2), "pre-ledger bytes with no holder history are left alone");
});

test("a ledger refuses another shard's hashes and malformed inputs", () => {
  const { ledger } = makeLedger();
  for (const call of [
    () => ledger.admit(OTHER_SHARD, A),
    () => ledger.release(OTHER_SHARD, A),
    () => ledger.holderCount(OTHER_SHARD),
  ]) {
    assert.throws(call, (e: unknown) => e instanceof FailClosed && e.code === "holder_wrong_shard");
  }
  assert.throws(() => ledger.admit(H1, "not-a-binding"), FailClosed);
  assert.throws(() => ledger.admit("AB" + "01".repeat(31), A), FailClosed);
  assert.throws(
    () => makeLedger(fakeBucket(), "zz"),
    (e: unknown) => e instanceof FailClosed && e.code === "holder_invalid_shard",
  );
  assert.throws(
    () => new BlobHolderLedger(fakeSql(), { jurisdiction: "mars" as never, shard: "ab", bucket: fakeBucket() }),
    (e: unknown) => e instanceof FailClosed && e.code === "holder_unknown_jurisdiction",
  );
});

test("the bare-hash adapter deletes only the bare-hash key and reports whether it existed", async () => {
  const bucket = fakeBucket();
  const adapter = new BareHashBlobAdapter(bucket, { jurisdiction: "us", tier: "tenant-private" });
  await bucket.put(H1, new Uint8Array([1]));
  await bucket.put(`cse/${A}/${H1}`, new Uint8Array([2]));
  const fence = { epoch: "e1", reverifiedAt: T0 };
  assert.deepEqual(await adapter.deleteReplica(H1, fence), { deleted: true });
  assert.deepEqual(await adapter.deleteReplica(H1, fence), { deleted: false });
  assert.ok(bucket.objects.has(`cse/${A}/${H1}`), "binding-scoped ciphertext is never this adapter's to delete");
  await assert.rejects(adapter.deleteReplica(`cse/${A}/${H1}`, fence), FailClosed);
});

test("recording a new backfill on a live ledger resets mode to dry until two new dry sweeps run", async () => {
  const { ledger, bucket } = makeLedger();
  await bucket.put(H1, new Uint8Array([1]));
  ledger.admit(H1, A, { now: T0 });
  await goLive(ledger, T0);
  assert.equal(ledger.mode(), "live");

  ledger.release(H1, A, { now: at(DAY) });
  await ledger.sweep({ now: at(2 * DAY) });

  // Re-backfilling a live shard must re-arm the dry-run gate before any deletes run.
  ledger.recordBackfill("backfill-2");
  assert.equal(ledger.mode(), "dry");
  const dry1 = await ledger.sweep({ now: at(20 * DAY) });
  assert.equal(dry1.mode, "dry");
  assert.deepEqual(dry1.deleted, []);
  assert.ok(bucket.objects.has(H1));
  assert.throws(
    () => ledger.promote(),
    (e: unknown) => e instanceof FailClosed && e.code === "holder_dry_sweeps_missing",
  );

  const dry2 = await ledger.sweep({ now: at(21 * DAY) });
  assert.equal(dry2.mode, "dry");
  assert.deepEqual(dry2.deleted, []);
  ledger.promote();
  assert.equal(ledger.mode(), "live");
  assert.deepEqual((await ledger.sweep({ now: at(22 * DAY) })).deleted, [H1]);
  assert.ok(!bucket.objects.has(H1));
});
