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

const initial: SyncWatermark[] = [{ author: "author-a", next_seq: 3, head: "event-2" }];

test("SyncCoord owns a tenant/peer session and durably advances its watermark", () => {
  let now = 1000;
  const sql = makeSql();
  const first = new SyncCoord(sql, "tenant-a", () => now);
  const owned = first.own("peer-a", "session-1", initial);
  assert.equal(owned.tenant_id, "tenant-a");
  assert.equal(owned.state, "active");
  assert.deepEqual(owned.watermark, initial);

  assert.throws(() => first.own("peer-a", "session-2", []), SyncCoordConflict);

  now += 10;
  const advanced = first.advance("peer-a", "session-1", [{ author: "author-a", next_seq: 4, head: "event-3" }]);
  assert.deepEqual(advanced.watermark, [{ author: "author-a", next_seq: 4, head: "event-3" }]);
  first.end("peer-a", "session-1");

  // A new coordinator over the same tenant database observes the durable
  // resume point, and only the ended session may release its ownership.
  const restarted = new SyncCoord(sql, "tenant-a", () => now);
  const saved = restarted.get("peer-a");
  assert.equal(saved?.state, "idle");
  assert.deepEqual(saved?.watermark, [{ author: "author-a", next_seq: 4, head: "event-3" }]);
  assert.throws(() => restarted.advance("peer-a", "session-1", []), SyncCoordConflict);
  assert.equal(restarted.own("peer-a", "session-2", []).state, "active");
});

test("SyncCoord expires abandoned live ownership without losing its watermark", () => {
  let now = 1000;
  const coord = new SyncCoord(makeSql(), "tenant-a", () => now);
  coord.own("peer-a", "abandoned", initial);
  now += 24 * 60 * 60 * 1000 + 1;
  const replacement = coord.own("peer-a", "recovered", []);
  assert.equal(replacement.session_id, "recovered");
  assert.deepEqual(replacement.watermark, initial, "expired ownership does not discard the resume watermark");
});

test("SyncCoord.own and advance execute a single SELECT per call and match persisted state", () => {
  let now = 2000;
  let selectCount = 0;
  const baseSql = makeSql();
  const countingSql: SqlStorageLike = {
    exec(query, ...params) {
      if (/^\s*select/i.test(query)) selectCount++;
      return baseSql.exec(query, ...params);
    },
  };
  const coord = new SyncCoord(countingSql, "tenant-a", () => now);

  const owned = coord.own("peer-a", "session-1", [
    { author: "author-b", next_seq: 1, head: "event-b0" },
    { author: "author-a", next_seq: 3, head: "event-a2" },
  ]);
  assert.equal(selectCount, 1, "own() should perform only one SELECT");
  assert.deepEqual(owned, coord.get("peer-a"));

  selectCount = 0;
  now += 50;
  const advanced = coord.advance("peer-a", "session-1", [
    { author: "author-b", next_seq: 2, head: "event-b1" },
    { author: "author-a", next_seq: 4, head: "event-a3" },
  ]);
  // One for the coordinator row, one for the stored entries it diffs
  // against, so only changed authors are written (#30582).
  assert.equal(selectCount, 2, "advance() should perform two SELECTs");
  assert.equal(advanced.started_ms, 2000);
  assert.equal(advanced.updated_ms, 2050);
  assert.deepEqual(advanced, coord.get("peer-a"));
});

test("SyncCoord.countActive and listActive respect TTL expiry, bounds, and non-empty IDs", () => {
  let now = 10_000;
  const coord = new SyncCoord(makeSql(), "tenant-a", () => now);
  assert.throws(() => coord.own("", "s-1", []), /invalid sync peer or session id/);
  assert.throws(() => coord.own("peer-a", "   ", []), /invalid sync peer or session id/);
  coord.own("peer-a", "s-a", initial);
  now += 100;
  coord.own("peer-b", "s-b", initial);
  now += 100;
  coord.own("peer-c", "s-c", initial);
  coord.end("peer-b", "s-b");
  assert.equal(coord.countActive(), 2);
  assert.deepEqual(
    coord.listActive(1).map((r) => r.peer_id),
    ["peer-c"],
  );
  now += LIVE_SESSION_TTL_MS;
  assert.equal(coord.countActive(), 0);
  assert.deepEqual(coord.listActive(), []);
});

test("SyncCoord rejects non-finite timestamps across read and write paths", () => {
  let now = 5_000;
  const coord = new SyncCoord(makeSql(), "tenant-a", () => now);
  coord.own("peer-a", "s-1", initial);

  for (const bad of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY]) {
    assert.throws(() => coord.countActive(bad), /invalid sync timestamp/);
    assert.throws(() => coord.listActive(10, bad), /invalid sync timestamp/);
    now = bad;
    assert.throws(() => coord.own("peer-b", "s-2", []), /invalid sync timestamp/);
    assert.throws(() => coord.advance("peer-a", "s-1", initial), /invalid sync timestamp/);
    assert.throws(() => coord.end("peer-a", "s-1"), /invalid sync timestamp/);
    now = 5_000;
  }
  assert.equal(coord.countActive(5_000), 1);
});

test("SyncCoord rejects null, non-object, or blank-author watermark entries without TypeError", () => {
  const sql = makeSql();
  const coord = new SyncCoord(sql, "tenant-a", () => 1_000);
  for (const bad of [[null], ["not-an-object"], [{ author: "   ", next_seq: 0, head: null }]]) {
    assert.throws(() => coord.own("peer-a", "s-1", bad as unknown as SyncWatermark[]), /invalid sync watermark/);
  }

  sql.exec(
    `INSERT INTO sync_coord (tenant_id, peer_id, session_id, state, watermark, started_ms, updated_ms)
     VALUES ('tenant-a', 'peer-corrupt', 's-bad', 'active', '[null]', 1000, 1000)`,
  );
  assert.throws(() => coord.get("peer-corrupt"), /invalid sync watermark/);
});
