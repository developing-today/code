import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { LIVE_SESSION_TTL_MS, SYNC_COORD_SCHEMA, SyncCoord } from "../src/sync-coord.ts";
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

test("SyncCoord.expireStaleBatch transitions oldest expired sessions in bounded waves and sessionCounts tracks state", () => {
  let now = 1_000;
  const coord = new SyncCoord(makeSql(), "tenant-scale", () => now);

  coord.own("peer-1", "s1", [{ author: "a", next_seq: 1, head: "e1" }]);
  now += 100;
  coord.own("peer-2", "s2", [{ author: "a", next_seq: 2, head: "e2" }]);
  now += 100;
  coord.own("peer-3", "s3", [{ author: "a", next_seq: 3, head: "e3" }]);

  // Move past TTL for all 3, then refresh peer-3 so it stays live.
  now += LIVE_SESSION_TTL_MS + 1_000;
  coord.own("peer-3", "s3", [{ author: "a", next_seq: 3, head: "e3" }]);

  assert.deepEqual(coord.sessionCounts(now), { active: 1, stale: 2, idle: 0, total: 3 });

  // Expire 1 stale session at a time (oldest first: peer-1, then peer-2).
  assert.equal(coord.expireStaleBatch(1, now), 1);
  assert.equal(coord.get("peer-1")?.state, "idle");
  assert.equal(coord.get("peer-2")?.state, "active");
  assert.deepEqual(coord.sessionCounts(now), { active: 1, stale: 1, idle: 1, total: 3 });

  assert.equal(coord.expireStaleBatch(10, now), 1);
  assert.equal(coord.get("peer-2")?.state, "idle");
  assert.equal(coord.get("peer-3")?.state, "active");
  assert.deepEqual(coord.sessionCounts(now), { active: 1, stale: 0, idle: 2, total: 3 });
  assert.equal(coord.expireStaleBatch(10, now), 0);
});
