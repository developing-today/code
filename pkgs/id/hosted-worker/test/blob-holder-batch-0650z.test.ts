import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  BlobHolderLedger,
  DRY_SWEEPS_BEFORE_LIVE,
  holderShard,
  isValidHolderShard,
} from "../src/blob-holder.ts";

function makeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*SELECT\b/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] };
    },
  };
}

function makeBucket() {
  const blobs = new Map<string, Uint8Array>();
  return {
    blobs,
    async head(key: string) {
      const v = blobs.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(key: string) {
      const v = blobs.get(key);
      if (!v) return null;
      return {
        size: v.byteLength,
        body: new ReadableStream({
          start(c) {
            c.enqueue(v);
            c.close();
          },
        }),
      };
    },
    async put(key: string, value: ArrayBuffer | Uint8Array) {
      blobs.set(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    async delete(key: string) {
      blobs.delete(key);
    },
  };
}

test("isValidHolderShard validates two lowercase hex chars", () => {
  assert.equal(isValidHolderShard("ab"), true);
  assert.equal(isValidHolderShard("0f"), true);
  assert.equal(isValidHolderShard("AB"), false);
  assert.equal(isValidHolderShard("abc"), false);
  assert.equal(isValidHolderShard(null), false);
});

test("BlobHolderLedger status, admitBatch, and releaseBatch amortize index updates and track promotion readiness", async () => {
  const sql = makeSql();
  const bucket = makeBucket();
  const ledger = new BlobHolderLedger(sql, { jurisdiction: "us", shard: "aa", bucket });
  ledger.ensureSchema();

  const s0 = ledger.status();
  assert.equal(s0.mode, "dry");
  assert.equal(s0.backfillEpoch, null);
  assert.equal(s0.drySweeps, 0);
  assert.equal(s0.drySweepsRemaining, DRY_SWEEPS_BEFORE_LIVE);
  assert.equal(s0.readyToPromote, false);

  const c1 = "aa" + "1".repeat(62);
  const c2 = "aa" + "2".repeat(62);
  const b1 = "b".repeat(32);
  const b2 = "c".repeat(32);
  assert.equal(holderShard(c1), "aa");

  const admitted = ledger.admitBatch(
    [
      { contentId: c1, binding: b1 },
      { contentId: c1, binding: b2 },
      { contentId: c2, binding: b1 },
    ],
    { now: "2026-12-24T00:00:00.000Z" },
  );
  assert.equal(admitted.length, 3);
  assert.equal(ledger.holderCount(c1), 2);
  assert.equal(ledger.holderCount(c2), 1);

  const rel = ledger.releaseBatch(
    [
      { contentId: c1, binding: b1 },
      { contentId: c2, binding: b2 },
    ],
    { now: "2026-12-24T00:01:00.000Z" },
  );
  assert.equal(rel.released, 1);
  assert.deepEqual(rel.results, [true, false]);
  assert.equal(ledger.holderCount(c1), 1);

  ledger.recordBackfill("epoch-1");
  await ledger.sweep({ now: "2026-12-24T00:02:00.000Z" });
  assert.equal(ledger.status().readyToPromote, false);
  await ledger.sweep({ now: "2026-12-24T00:03:00.000Z" });
  const ready = ledger.status();
  assert.equal(ready.drySweeps, 2);
  assert.equal(ready.drySweepsRemaining, 0);
  assert.equal(ready.readyToPromote, true);
});
