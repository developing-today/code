// Algebraic watermark-merge and SQLite-backed session scale tests for SyncCoord (#5199, #30582).
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import {
  isSessionLive,
  LIVE_SESSION_TTL_MS,
  mergeWatermarks,
  sessionTtlRemainingMs,
  SYNC_COORD_SCHEMA,
  SyncCoord,
  SyncCoordConflict,
  watermarkDepth,
  watermarkProgress,
  type SyncWatermark,
} from "../src/sync-coord.ts";

function memorySql() {
  const db = new DatabaseSync(":memory:");
  for (const stmt of SYNC_COORD_SCHEMA) {
    db.exec(stmt);
  }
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

test("mergeWatermarks is commutative, associative, and idempotent across 1,000 authors with tie-breaking", () => {
  const a: SyncWatermark[] = [];
  const b: SyncWatermark[] = [];
  const c: SyncWatermark[] = [];

  for (let i = 999; i >= 0; i--) {
    const author = `author-${String(i).padStart(4, "0")}`;
    a.push({ author, next_seq: i % 3 === 0 ? i + 10 : i, head: i % 5 === 0 ? null : `h-a-${i}` });
    b.push({ author, next_seq: i % 3 === 1 ? i + 10 : i, head: `h-b-${i}` });
    if (i % 2 === 0) {
      c.push({ author, next_seq: i + 10, head: `h-c-${i}` });
    }
  }

  const ab = mergeWatermarks(a, b);
  const ba = mergeWatermarks(b, a);
  assert.deepEqual(ab, ba);
  assert.deepEqual(mergeWatermarks(ab, ab), ab);
  assert.deepEqual(mergeWatermarks(ab, c), mergeWatermarks(a, mergeWatermarks(b, c)));

  assert.equal(ab.length, 1_000);
  for (let i = 1; i < ab.length; i++) {
    assert.ok(ab[i - 1]!.author < ab[i]!.author);
  }
  assert.equal(watermarkDepth(ab).authors, 1_000);
  assert.equal(watermarkDepth(ab).totalSeq, watermarkProgress(ab));
});

test("mergeWatermarks rejects duplicate authors and negative or non-safe-integer next_seq", () => {
  assert.throws(
    () =>
      mergeWatermarks(
        [
          { author: "dup", next_seq: 1, head: null },
          { author: "dup", next_seq: 2, head: null },
        ],
        [],
      ),
    /duplicate|author/i,
  );
  assert.throws(
    () => mergeWatermarks([{ author: "a", next_seq: -1, head: null }], []),
    /seq|watermark/i,
  );
  assert.throws(
    () => mergeWatermarks([{ author: "a", next_seq: 1.5, head: null }], []),
    /seq|watermark/i,
  );
});

test("isSessionLive and sessionTtlRemainingMs handle clock skew and exact TTL boundaries", () => {
  const updated = 1_750_000_000_000;
  const active = { state: "active" as const, updated_ms: updated };

  assert.equal(sessionTtlRemainingMs(active, 0), LIVE_SESSION_TTL_MS);
  assert.equal(isSessionLive(active, updated - 5_000), true);
  assert.equal(sessionTtlRemainingMs(active, updated - 5_000), LIVE_SESSION_TTL_MS);

  assert.equal(isSessionLive(active, updated + LIVE_SESSION_TTL_MS - 1), true);
  assert.equal(sessionTtlRemainingMs(active, updated + LIVE_SESSION_TTL_MS - 1), 1);

  assert.equal(isSessionLive(active, updated + LIVE_SESSION_TTL_MS), false);
  assert.equal(sessionTtlRemainingMs(active, updated + LIVE_SESSION_TTL_MS), 0);
});

test("SyncCoord enforces single-owner concurrency, TTL takeover with durable watermark preservation, and stale expiry", () => {
  let clock = 1_750_000_000_000;
  const sql = memorySql();
  const coord = new SyncCoord(sql, "tenant-scale-0714z", () => clock);

  const initial = coord.own("peer-1", "sess-1", [{ author: "a1", next_seq: 1, head: "h1" }]);
  assert.equal(initial.state, "active");
  assert.equal(coord.countActive(), 1);

  // Competing session is rejected while TTL is active.
  assert.throws(
    () => coord.own("peer-1", "sess-2", [{ author: "a1", next_seq: 99, head: "h99" }]),
    SyncCoordConflict,
  );

  // Owner advances durable watermark.
  const advanced = coord.advance("peer-1", "sess-1", [
    { author: "a1", next_seq: 5, head: "h5" },
    { author: "a2", next_seq: 2, head: "h2" },
  ]);
  assert.equal(advanced.watermark.length, 2);

  // Additional peers operate independently.
  for (let i = 2; i <= 25; i++) {
    coord.own(`peer-${i}`, `sess-${i}`, [{ author: "a1", next_seq: i, head: `h-${i}` }]);
  }
  assert.equal(coord.countActive(), 25);

  // Advance clock past TTL: takeover succeeds and preserves peer-1's durable watermark.
  clock += LIVE_SESSION_TTL_MS;
  const takenOver = coord.own("peer-1", "sess-2", [{ author: "a1", next_seq: 999, head: "ignored" }]);
  assert.equal(takenOver.session_id, "sess-2");
  assert.deepEqual(takenOver.watermark, [
    { author: "a1", next_seq: 5, head: "h5" },
    { author: "a2", next_seq: 2, head: "h2" },
  ]);

  // Expire the 24 remaining stale peers while keeping freshly taken-over peer-1 active.
  const expired = coord.expireStale();
  assert.equal(expired, 24);
  assert.equal(coord.countActive(), 1);
});
