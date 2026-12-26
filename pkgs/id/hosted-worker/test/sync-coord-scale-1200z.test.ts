// Scale TTL boundary, watermark-merge, and schema invariants for sync-coord (Refs #5199).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  isSessionLive,
  LIVE_SESSION_TTL_MS,
  mergeWatermarks,
  sessionTtlRemainingMs,
  SYNC_COORD_SCHEMA,
  SyncCoordConflict,
  watermarkDepth,
  watermarkProgress,
  type SyncWatermark,
} from "../src/sync-coord.ts";

test("SYNC_COORD_SCHEMA declares expected tables and indexes and SyncCoordConflict has stable metadata", () => {
  const joined = SYNC_COORD_SCHEMA.join("\n");
  assert.match(joined, /CREATE TABLE IF NOT EXISTS sync_coord\b/);
  assert.match(joined, /CREATE INDEX IF NOT EXISTS sync_coord_session\b/);
  assert.match(joined, /CREATE INDEX IF NOT EXISTS sync_coord_tenant_state_updated\b/);
  assert.match(joined, /CREATE TABLE IF NOT EXISTS sync_coord_heads\b/);

  const conflict = new SyncCoordConflict();
  assert.equal(conflict.name, "SyncCoordConflict");
  assert.match(conflict.message, /another live sync session/);
});

test("isSessionLive and sessionTtlRemainingMs enforce exact TTL boundaries and clock guards", () => {
  assert.equal(LIVE_SESSION_TTL_MS, 24 * 60 * 60 * 1000);
  const t0 = 1_750_000_000_000;
  const active = { state: "active" as const, updated_ms: t0 };
  const idle = { state: "idle" as const, updated_ms: t0 };

  assert.equal(isSessionLive(active, t0), true);
  assert.equal(sessionTtlRemainingMs(active, t0), LIVE_SESSION_TTL_MS);

  assert.equal(isSessionLive(active, t0 + LIVE_SESSION_TTL_MS - 1), true);
  assert.equal(sessionTtlRemainingMs(active, t0 + LIVE_SESSION_TTL_MS - 1), 1);

  assert.equal(isSessionLive(active, t0 + LIVE_SESSION_TTL_MS), false);
  assert.equal(sessionTtlRemainingMs(active, t0 + LIVE_SESSION_TTL_MS), 0);

  assert.equal(isSessionLive(active, t0 + LIVE_SESSION_TTL_MS + 60_000), false);
  assert.equal(sessionTtlRemainingMs(active, t0 + LIVE_SESSION_TTL_MS + 60_000), 0);

  assert.equal(isSessionLive(idle, t0), false);
  assert.equal(sessionTtlRemainingMs(idle, t0), 0);

  for (const badNow of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
    assert.throws(() => isSessionLive(active, badNow), /invalid sync timestamp/);
    assert.throws(() => sessionTtlRemainingMs(active, badNow), /invalid sync timestamp/);
  }
});

test("mergeWatermarks is commutative, associative, idempotent, and canonically sorted across 600 authors", () => {
  const a: SyncWatermark[] = [];
  const b: SyncWatermark[] = [];
  const c: SyncWatermark[] = [];

  for (let i = 599; i >= 0; i--) {
    const author = `author-${String(i).padStart(4, "0")}`;
    if (i % 4 === 0) {
      a.push({ author, next_seq: i + 1, head: null });
      b.push({ author, next_seq: i + 1, head: `h-${i}-b` });
      c.push({ author, next_seq: i + 1, head: `h-${i}-a` });
    } else if (i % 4 === 1) {
      a.push({ author, next_seq: i + 10, head: `h-${i}-high` });
      b.push({ author, next_seq: i + 3, head: `h-${i}-zzz` });
      c.push({ author, next_seq: i + 5, head: null });
    } else if (i % 4 === 2) {
      a.push({ author, next_seq: i + 2, head: `h-${i}-a` });
      c.push({ author, next_seq: i + 2, head: `h-${i}-z` });
    } else {
      b.push({ author, next_seq: i + 4, head: `h-${i}-only-b` });
    }
  }

  const ab = mergeWatermarks(a, b);
  const ba = mergeWatermarks(b, a);
  assert.deepEqual(ab, ba);
  assert.deepEqual(mergeWatermarks(ab, ab), ab);

  const abcLeft = mergeWatermarks(ab, c);
  const abcRight = mergeWatermarks(a, mergeWatermarks(b, c));
  assert.deepEqual(abcLeft, abcRight);
  assert.equal(abcLeft.length, 600);

  for (let i = 1; i < abcLeft.length; i++) {
    assert.ok(abcLeft[i - 1]!.author < abcLeft[i]!.author, "merged watermark must be strictly sorted by author");
  }

  assert.equal(abcLeft[0]!.head, "h-0-b");
  assert.equal(abcLeft[1]!.next_seq, 11);
  assert.equal(abcLeft[2]!.head, "h-2-z");
  assert.equal(abcLeft[3]!.head, "h-3-only-b");

  const depth = watermarkDepth(abcLeft);
  assert.equal(depth.authors, 600);
  assert.equal(depth.totalSeq, watermarkProgress(abcLeft));
});

test("watermarkProgress and mergeWatermarks reject malformed entries and duplicate authors", () => {
  assert.throws(
    () => watermarkProgress([{ author: "a", next_seq: -1, head: null }]),
    /invalid sync watermark/,
  );
  assert.throws(
    () => watermarkProgress([{ author: "a", next_seq: 1.5, head: null }]),
    /invalid sync watermark/,
  );
  assert.throws(
    () =>
      mergeWatermarks(
        [
          { author: "dup", next_seq: 1, head: null },
          { author: "dup", next_seq: 2, head: "h2" },
        ],
        [],
      ),
    /duplicate sync watermark author|invalid sync watermark/,
  );
});
