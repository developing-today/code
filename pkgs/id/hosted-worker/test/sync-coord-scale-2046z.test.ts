import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  LIVE_SESSION_TTL_MS,
  SYNC_COORD_SCHEMA,
  SyncCoord,
  SyncCoordConflict,
  type SyncWatermark,
} from "../src/sync-coord.ts";
import type { SqlStorageLike } from "../src/bridge-store.ts";

function makeSql(): SqlStorageLike {
  const db = new DatabaseSync(":memory:");
  for (const statement of SYNC_COORD_SCHEMA) db.exec(statement);
  return {
    exec(query, ...params) {
      const statement = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = statement.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      statement.run(...(params as never[]));
      return { toArray: () => [] };
    },
  };
}

test("SyncCoord enforces single live session per peer, touch keepalive, and TTL takeover preserving watermark", () => {
  let now = 100_000;
  const coord = new SyncCoord(makeSql(), "tenant-1", () => now);
  const initialWm: SyncWatermark[] = [{ author: "author-a", next_seq: 3, head: "evt-2" }];

  const owned = coord.own("peer-1", "sess-1", initialWm);
  assert.equal(owned.state, "active");
  assert.equal(coord.ownerOf("peer-1"), "sess-1");
  assert.deepEqual(coord.get("peer-1")?.watermark, initialWm);

  // Competing live session is rejected while within LIVE_SESSION_TTL_MS.
  assert.throws(() => coord.own("peer-1", "sess-2", []), SyncCoordConflict);

  // touch() refreshes updated_ms without modifying watermark.
  now += 5_000;
  coord.touch("peer-1", "sess-1");
  assert.equal(coord.get("peer-1")?.updated_ms, 105_000);
  assert.deepEqual(coord.get("peer-1")?.watermark, initialWm);

  // advance() updates durable watermark for the owning session only.
  const advancedWm: SyncWatermark[] = [
    { author: "author-a", next_seq: 7, head: "evt-6" },
    { author: "author-b", next_seq: 2, head: "evt-b1" },
  ];
  assert.throws(() => coord.advance("peer-1", "sess-wrong", advancedWm), SyncCoordConflict);
  const advanced = coord.advance("peer-1", "sess-1", advancedWm);
  assert.deepEqual(advanced.watermark, advancedWm);

  // After LIVE_SESSION_TTL_MS elapses, a new session takes over and resumes from the durable watermark.
  now += LIVE_SESSION_TTL_MS;
  assert.throws(() => coord.touch("peer-1", "sess-1"), SyncCoordConflict);
  const takenOver = coord.own("peer-1", "sess-2", []);
  assert.equal(takenOver.session_id, "sess-2");
  assert.equal(takenOver.state, "active");
  assert.deepEqual(takenOver.watermark, advancedWm);

  // end() transitions only the active owner to idle while keeping its watermark intact.
  coord.end("peer-1", "sess-1");
  assert.equal(coord.get("peer-1")?.state, "active");
  coord.end("peer-1", "sess-2");
  assert.equal(coord.get("peer-1")?.state, "idle");
  assert.deepEqual(coord.get("peer-1")?.watermark, advancedWm);
});

test("SyncCoord persists and reads back 100-author watermarks in sync_coord_heads", () => {
  const coord = new SyncCoord(makeSql(), "tenant-scale", () => 500_000);
  const wideWatermark: SyncWatermark[] = Array.from({ length: 100 }, (_, i) => ({
    author: `author-${String(i).padStart(3, "0")}`,
    next_seq: i + 1,
    head: `evt-${i}`,
  }));

  coord.own("peer-wide", "sess-wide", wideWatermark);
  const loaded = coord.get("peer-wide");
  assert.ok(loaded);
  assert.equal(loaded.watermark.length, 100);
  assert.deepEqual(loaded.watermark[0], { author: "author-000", next_seq: 1, head: "evt-0" });
  assert.deepEqual(loaded.watermark[99], { author: "author-099", next_seq: 100, head: "evt-99" });
});
