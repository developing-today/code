// Scale TTL boundary and watermark-merge invariants for sync-coord (#20785).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  isSessionLive,
  LIVE_SESSION_TTL_MS,
  mergeWatermarks,
  sessionTtlRemainingMs,
  watermarkDepth,
  watermarkProgress,
  type SyncWatermark,
} from "../src/sync-coord.ts";

test("isSessionLive and sessionTtlRemainingMs enforce exact LIVE_SESSION_TTL_MS boundaries", () => {
  assert.equal(LIVE_SESSION_TTL_MS, 24 * 60 * 60 * 1000);
  const base = 1_700_000_000_000;
  const active = { state: "active" as const, updated_ms: base };
  const idle = { state: "idle" as const, updated_ms: base };

  assert.equal(isSessionLive(active, base), true);
  assert.equal(sessionTtlRemainingMs(active, base), LIVE_SESSION_TTL_MS);

  assert.equal(isSessionLive(active, base + LIVE_SESSION_TTL_MS - 1), true);
  assert.equal(sessionTtlRemainingMs(active, base + LIVE_SESSION_TTL_MS - 1), 1);

  assert.equal(isSessionLive(active, base + LIVE_SESSION_TTL_MS), false);
  assert.equal(sessionTtlRemainingMs(active, base + LIVE_SESSION_TTL_MS), 0);

  assert.equal(isSessionLive(idle, base), false);
  assert.equal(sessionTtlRemainingMs(idle, base), 0);

  assert.throws(() => isSessionLive(active, Number.NaN), /invalid sync timestamp/);
  assert.throws(() => sessionTtlRemainingMs(active, Number.POSITIVE_INFINITY), /invalid sync timestamp/);
});

test("mergeWatermarks is commutative, idempotent, and canonically sorted across 500 authors", () => {
  const left: SyncWatermark[] = [];
  const right: SyncWatermark[] = [];
  for (let i = 499; i >= 0; i--) {
    const author = `author-${String(i).padStart(4, "0")}`;
    if (i % 3 === 0) {
      // Equal next_seq: non-null head beats null head.
      left.push({ author, next_seq: i + 1, head: null });
      right.push({ author, next_seq: i + 1, head: `evt-${i}-b` });
    } else if (i % 3 === 1) {
      // Equal next_seq: lexicographically greater head wins.
      left.push({ author, next_seq: i + 1, head: `evt-${i}-a` });
      right.push({ author, next_seq: i + 1, head: `evt-${i}-z` });
    } else {
      // Higher next_seq wins regardless of head.
      left.push({ author, next_seq: i + 5, head: `evt-${i}-hi` });
      right.push({ author, next_seq: i + 2, head: `evt-${i}-lo` });
    }
  }

  const ab = mergeWatermarks(left, right);
  const ba = mergeWatermarks(right, left);
  assert.deepEqual(ab, ba);
  assert.deepEqual(mergeWatermarks(ab, ab), ab);
  assert.equal(ab.length, 500);
  assert.equal(ab[0]?.author, "author-0000");
  assert.equal(ab[0]?.head, "evt-0-b");
  assert.equal(ab[1]?.head, "evt-1-z");
  assert.equal(ab[2]?.next_seq, 7);

  const depth = watermarkDepth(ab);
  assert.equal(depth.authors, 500);
  assert.equal(depth.totalSeq, watermarkProgress(ab));

  assert.throws(
    () => watermarkProgress([{ author: "bad", next_seq: -1, head: null }]),
    /invalid sync watermark/,
  );
  assert.throws(
    () =>
      mergeWatermarks(
        [
          { author: "dup", next_seq: 1, head: null },
          { author: "dup", next_seq: 2, head: null },
        ],
        [],
      ),
    /duplicate author in sync watermark/,
  );
});
