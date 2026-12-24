// The sync watermark stored one row per author (#30582).
//
// Oracle: what get() reads back is the canonical watermark that was
// persisted, for any size, and a JSON watermark written before the
// change reads and carries over unchanged.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { SYNC_COORD_SCHEMA, SyncCoord, type SyncWatermark } from "../src/sync-coord.ts";

function sqlWithWrites() {
  const db = new DatabaseSync(":memory:");
  const writes: string[] = [];
  const sql = {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      if (/^\s*(INSERT|DELETE|UPDATE)/i.test(query) && /sync_coord_heads/.test(query))
        writes.push(query.trim().split(/\s+/)[0]!);
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  for (const statement of SYNC_COORD_SCHEMA) sql.exec(statement);
  return { db, sql, writes };
}

const hex = (n: number) => n.toString(16).padStart(64, "0");
const mark = (n: number, seq = 1): SyncWatermark => ({ author: hex(n), next_seq: seq, head: hex(n + 1) });

test("a 60,000-author watermark persists in rows and reads back exact", () => {
  const { db, sql } = sqlWithWrites();
  let now = 1_000;
  const coord = new SyncCoord(sql as never, "t", () => now);
  const big = Array.from({ length: 60_000 }, (_, i) => mark(60_000 - i));
  coord.own("peer", "s1", big);
  const row = coord.get("peer")!;
  assert.equal(row.watermark.length, 60_000);
  assert.deepEqual(
    row.watermark,
    [...big].sort((a, b) => a.author.localeCompare(b.author)),
  );
  const stored = db.prepare("SELECT MAX(length(watermark)) AS n FROM sync_coord").get() as { n: number };
  assert.equal(stored.n, 2, "the coordinator row holds no entries");
  now += 1;
  assert.equal(coord.advance("peer", "s1", big).watermark.length, 60_000);
});

test("a persist writes only the authors that changed or left", () => {
  const { sql, writes } = sqlWithWrites();
  let now = 1_000;
  const coord = new SyncCoord(sql as never, "t", () => now);
  const base = Array.from({ length: 50 }, (_, i) => mark(i));
  coord.own("peer", "s1", base);
  assert.equal(writes.length, 50);
  writes.length = 0;
  now += 1;
  const next = base.map((m, i) => (i === 7 ? { ...m, next_seq: 9 } : m)).filter((_, i) => i !== 20);
  const row = coord.advance("peer", "s1", [...next, mark(900)]);
  assert.deepEqual(writes.sort(), ["DELETE", "INSERT", "INSERT"]);
  assert.equal(row.watermark.length, 50);
  assert.deepEqual(coord.get("peer")!.watermark, row.watermark);
  // Another session takes the row over: the durable watermark stays,
  // and nothing is rewritten.
  coord.end("peer", "s1");
  writes.length = 0;
  now += 1;
  assert.deepEqual(coord.own("peer", "s2", [mark(1, 99)]).watermark, row.watermark);
  assert.deepEqual(writes, []);
});

test("a watermark written as JSON before the change reads and carries over", () => {
  const { db, sql, writes } = sqlWithWrites();
  let now = 1_000;
  const legacy = [mark(3), mark(1)];
  db.prepare(
    `INSERT INTO sync_coord (tenant_id, peer_id, session_id, state, watermark, started_ms, updated_ms)
     VALUES ('t', 'peer', 's0', 'idle', ?, 500, 900)`,
  ).run(JSON.stringify(legacy));
  const coord = new SyncCoord(sql as never, "t", () => now);
  const sorted = [mark(1), mark(3)];
  assert.deepEqual(coord.get("peer")!.watermark, sorted);
  assert.deepEqual(coord.listActive(), []);
  // A new session resumes from it; the entries move into rows.
  assert.deepEqual(coord.own("peer", "s1", []).watermark, sorted);
  assert.equal(writes.length, 2);
  const row = db.prepare("SELECT watermark FROM sync_coord").get() as { watermark: string };
  assert.equal(row.watermark, "[]");
  now += 1;
  assert.deepEqual(coord.get("peer")!.watermark, sorted);
  assert.deepEqual(
    coord.listActive().map((r) => r.watermark),
    [sorted],
  );
});
