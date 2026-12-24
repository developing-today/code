import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  LIVE_SESSION_TTL_MS,
  SYNC_COORD_SCHEMA,
  SyncCoord,
  type SyncWatermark,
} from "../src/sync-coord.ts";
import type { SqlStorageLike } from "../src/bridge-store.ts";

function makeDbAndSql(): { db: DatabaseSync; sql: SqlStorageLike } {
  const db = new DatabaseSync(":memory:");
  for (const statement of SYNC_COORD_SCHEMA) db.exec(statement);
  const sql: SqlStorageLike = {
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
  return { db, sql };
}

const wmA: SyncWatermark[] = [{ author: "author-a", next_seq: 5, head: "evt-4" }];
const wmB: SyncWatermark[] = [{ author: "author-b", next_seq: 9, head: "evt-8" }];

test("SYNC_COORD_SCHEMA creates the composite tenant/state/updated index", () => {
  const { db } = makeDbAndSql();
  const rows = db
    .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'sync_coord_tenant_state_updated'")
    .all() as { name: string }[];
  assert.equal(rows.length, 1);
});

test("countStale and expireStale transition only expired tenant rows while preserving watermarks", () => {
  let now = 10_000;
  const { sql } = makeDbAndSql();
  const tenantA = new SyncCoord(sql, "tenant-a", () => now);
  const tenantB = new SyncCoord(sql, "tenant-b", () => now);

  tenantA.own("peer-old", "sess-old", wmA);
  tenantB.own("peer-other-tenant", "sess-b", wmB);

  now += 1_000;
  tenantA.own("peer-fresh", "sess-fresh", wmB);

  // Just before TTL expires for peer-old.
  const beforeExpiry = 10_000 + LIVE_SESSION_TTL_MS - 1;
  assert.equal(tenantA.countStale(beforeExpiry), 0);
  assert.equal(tenantA.expireStale(beforeExpiry), 0);
  assert.equal(tenantA.countActive(beforeExpiry), 2);

  // At exact TTL boundary for peer-old (and tenantB's peer), peer-fresh is still live.
  const atExpiry = 10_000 + LIVE_SESSION_TTL_MS;
  assert.equal(tenantA.countStale(atExpiry), 1);
  assert.equal(tenantA.countActive(atExpiry), 1);
  assert.equal(tenantA.expireStale(atExpiry), 1);

  // Second sweep is a no-op; watermark and updated_ms on expired peer are preserved.
  assert.equal(tenantA.countStale(atExpiry), 0);
  assert.equal(tenantA.expireStale(atExpiry), 0);

  const oldRow = tenantA.get("peer-old");
  assert.ok(oldRow);
  assert.equal(oldRow.state, "idle");
  assert.deepEqual(oldRow.watermark, wmA);
  assert.equal(oldRow.updated_ms, 10_000);

  const freshRow = tenantA.get("peer-fresh");
  assert.ok(freshRow);
  assert.equal(freshRow.state, "active");

  // Tenant B was untouched by Tenant A's expiry sweep.
  assert.equal(tenantB.countStale(atExpiry), 1);
  assert.equal(tenantB.get("peer-other-tenant")?.state, "active");
});
