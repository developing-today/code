// Scale, batch throughput, and lifecycle-gate hardening tests for
// src/blob-holder.ts (#20785).
// Exercises sharded batch admission/release, wrong-shard fail-closed checks,
// backfill & dry-sweep promotion gating, re-backfill reset to dry mode,
// and live GC reclamation across many deduplicated hashes.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  BlobHolderLedger,
  DRY_SWEEPS_BEFORE_LIVE,
  HOLDER_SHARD_HEX,
  holderShard,
  isValidHolderShard,
} from "../src/blob-holder.ts";
import { FailClosed } from "../src/routing.ts";

const T0 = "2026-12-25T00:00:00.000Z";
const DAY_MS = 24 * 60 * 60 * 1000;
const at = (offsetMs: number) => new Date(Date.parse(T0) + offsetMs).toISOString();

function makeHash(shard: string, idx: number): string {
  return shard + idx.toString(16).padStart(62, "0");
}

function makeBinding(idx: number): string {
  return `b${idx.toString(16).padStart(31, "0")}`;
}

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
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

function makeLedger(shard = "af", graceMs = 0) {
  let seq = 0;
  const bucket = fakeBucket();
  const ledger = new BlobHolderLedger(fakeSql(), {
    jurisdiction: "us",
    shard,
    bucket,
    policy: { graceMs },
    newId: () => (++seq).toString(16).padStart(32, "0"),
  });
  ledger.ensureSchema();
  return { ledger, bucket };
}

test("constructor and shard helpers fail closed on invalid jurisdiction, shard, or cross-shard hashes", () => {
  assert.equal(HOLDER_SHARD_HEX, 2);
  assert.equal(isValidHolderShard("af"), true);
  assert.equal(isValidHolderShard("AF"), false);
  assert.equal(isValidHolderShard("a"), false);
  assert.equal(isValidHolderShard("af0"), false);

  const bucket = fakeBucket();
  assert.throws(
    () => new BlobHolderLedger(fakeSql(), { jurisdiction: "bad" as never, shard: "af", bucket }),
    (err: unknown) => err instanceof FailClosed && err.code === "holder_unknown_jurisdiction",
  );
  assert.throws(
    () => new BlobHolderLedger(fakeSql(), { jurisdiction: "us", shard: "ZZ", bucket }),
    (err: unknown) => err instanceof FailClosed && err.code === "holder_invalid_shard",
  );

  const { ledger } = makeLedger("af");
  const wrongHash = makeHash("be", 1);
  assert.equal(holderShard(wrongHash), "be");
  assert.throws(
    () => ledger.admit(wrongHash, makeBinding(1), { now: T0 }),
    (err: unknown) => err instanceof FailClosed && err.code === "holder_wrong_shard",
  );
  assert.throws(
    () => ledger.release(wrongHash, makeBinding(1), { now: T0 }),
    (err: unknown) => err instanceof FailClosed && err.code === "holder_wrong_shard",
  );
  assert.throws(
    () => ledger.holderCount(wrongHash),
    (err: unknown) => err instanceof FailClosed && err.code === "holder_wrong_shard",
  );
});

test("promotion gate enforces backfill epoch, required dry sweeps, and resets to dry mode on re-backfill", async () => {
  const { ledger } = makeLedger("af");

  assert.throws(
    () => ledger.recordBackfill("   "),
    (err: unknown) => err instanceof FailClosed && err.code === "holder_invalid_backfill_epoch",
  );
  assert.throws(
    () => ledger.promote(),
    (err: unknown) => err instanceof FailClosed && err.code === "holder_backfill_missing",
  );

  ledger.recordBackfill("epoch-1");
  let st = ledger.status();
  assert.equal(st.mode, "dry");
  assert.equal(st.backfillEpoch, "epoch-1");
  assert.equal(st.drySweeps, 0);
  assert.equal(st.drySweepsRemaining, DRY_SWEEPS_BEFORE_LIVE);
  assert.equal(st.readyToPromote, false);

  await ledger.sweep({ now: T0 });
  assert.throws(
    () => ledger.promote(),
    (err: unknown) => err instanceof FailClosed && err.code === "holder_dry_sweeps_missing",
  );

  for (let i = 1; i < DRY_SWEEPS_BEFORE_LIVE; i++) {
    await ledger.sweep({ now: at(i * 1000) });
  }
  st = ledger.status();
  assert.equal(st.readyToPromote, true);
  assert.equal(st.drySweepsRemaining, 0);

  ledger.promote();
  assert.equal(ledger.status().mode, "live");

  // Re-recording a new backfill epoch must safely drop the shard back into dry mode.
  ledger.recordBackfill("epoch-2");
  const reset = ledger.status();
  assert.equal(reset.mode, "dry");
  assert.equal(reset.backfillEpoch, "epoch-2");
  assert.equal(reset.drySweeps, 0);
  assert.equal(reset.readyToPromote, false);
});

test("admitBatch and releaseBatch scale across 120 deduplicated blobs and live sweep reclaims only unreferenced hashes", async () => {
  const { ledger, bucket } = makeLedger("af", 0);

  assert.deepEqual(ledger.admitBatch([], { now: T0 }), []);
  assert.deepEqual(ledger.releaseBatch([], { now: T0 }), { released: 0, results: [] });

  const hashes = Array.from({ length: 120 }, (_, i) => makeHash("af", i + 1));
  for (const h of hashes) {
    await bucket.put(h, new Uint8Array([1, 2, 3, 4]));
  }
  // Shared plaintext blobs live under their bare hash, the key the
  // ledger's sweep deletes through BareHashBlobAdapter.
  assert.equal(bucket.objects.has(`us/tenant-private/x/${hashes[0]}`), false);
  assert.equal(bucket.objects.get(hashes[0])?.byteLength, 4);

  const b1 = makeBinding(1);
  const b2 = makeBinding(2);

  // All 120 hashes held by b1; even-indexed hashes also held by b2.
  const entries = [
    ...hashes.map((contentId) => ({ contentId, binding: b1 })),
    ...hashes.filter((_, idx) => idx % 2 === 0).map((contentId) => ({ contentId, binding: b2 })),
  ];
  const admitted = ledger.admitBatch(entries, { now: T0 });
  assert.equal(admitted.length, 180);
  assert.equal(
    admitted.every((r) => r.action === "proceed" && r.created),
    true,
  );

  // Promote ledger to live mode.
  ledger.recordBackfill("epoch-scale-1");
  for (let i = 0; i < DRY_SWEEPS_BEFORE_LIVE; i++) {
    await ledger.sweep({ now: at(i * 1000) });
  }
  ledger.promote();

  // Release b1 across all 120 hashes: odd hashes now have 0 holders, even hashes retain b2 (1 holder).
  const released = ledger.releaseBatch(
    hashes.map((contentId) => ({ contentId, binding: b1 })),
    { now: at(DAY_MS) },
  );
  assert.equal(released.released, 120);
  assert.equal(released.results.length, 120);
  assert.equal(released.results.every(Boolean), true);

  for (let i = 0; i < hashes.length; i++) {
    assert.equal(ledger.holderCount(hashes[i]), i % 2 === 0 ? 1 : 0);
  }

  // Two live sweep passes (mark + grace=0 delete) reclaim the 60 odd hashes while preserving the 60 even hashes.
  await ledger.sweep({ now: at(DAY_MS + 1000) });
  await ledger.sweep({ now: at(DAY_MS + 2000) });

  let surviving = 0;
  let reclaimed = 0;
  for (let i = 0; i < hashes.length; i++) {
    const present = bucket.objects.has(hashes[i]);
    if (i % 2 === 0) {
      assert.equal(present, true, `even hash ${i} still held by b2 must survive`);
      surviving++;
    } else {
      assert.equal(present, false, `odd hash ${i} with 0 holders must be reclaimed`);
      reclaimed++;
    }
  }
  assert.equal(surviving, 60);
  assert.equal(reclaimed, 60);
});
