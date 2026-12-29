// The waiting set's hot reads seek, not scan (#29890): the release
// drain runs after appends and the expiry before every ingest batch,
// and the waiting set holds up to 8192 events. These read each store's
// query plan off its real schema.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA } from "../src/bridge-store.ts";
import { D1_BRIDGE_SCHEMA } from "../src/d1-bridge-store.ts";

function plan(db: DatabaseSync, query: string, ...values: (string | number)[]): string {
  return (db.prepare(`EXPLAIN QUERY PLAN ${query}`).all(...values) as { detail: string }[])
    .map((row) => row.detail)
    .join("; ");
}

test("the Durable Object store's release drain and expiry use indexes (#29890)", () => {
  const db = new DatabaseSync(":memory:");
  db.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
  for (const statement of BRIDGE_SCHEMA) db.exec(statement);
  const drain = plan(db, "SELECT * FROM bridge_waiting WHERE parked = 0 AND deps = '[]' ORDER BY arrival ASC LIMIT 1");
  assert.match(drain, /USING INDEX bridge_waiting_ready/);
  assert.doesNotMatch(drain, /TEMP B-TREE/);
  const expiry = plan(db, "SELECT 1 AS x FROM bridge_waiting WHERE arrived_at <= ? - ? LIMIT 1", 10, 5);
  assert.match(expiry, /USING (COVERING )?INDEX bridge_waiting_by_age/);
});

test("the D1 store's release drain seeks its ready set and its expiry uses an index (#29890)", () => {
  const db = new DatabaseSync(":memory:");
  for (const statement of D1_BRIDGE_SCHEMA) db.exec(statement);
  const drain = plan(
    db,
    `SELECT w.id FROM bridge_waiting_ready r CROSS JOIN bridge_waiting w ON w.id = r.id
      WHERE w.parked = 0 AND NOT EXISTS (SELECT 1 FROM bridge_waiting_by_dep d WHERE d.id = w.id)
      ORDER BY r.arrival LIMIT 1`,
  );
  assert.match(drain, /SCAN r USING (COVERING )?INDEX bridge_waiting_ready_by_arrival/);
  assert.match(drain, /SEARCH w USING INDEX sqlite_autoindex_bridge_waiting_1/);
  const expiry = plan(db, "SELECT id FROM bridge_waiting WHERE arrived_at <= ? - ? ORDER BY arrival", 10, 5);
  assert.match(expiry, /USING INDEX bridge_waiting_by_age/);
});

test("the D1 ready set follows holds, releases, reholds and expiry (#29890)", () => {
  const db = new DatabaseSync(":memory:");
  for (const statement of D1_BRIDGE_SCHEMA) db.exec(statement);
  const ready = () =>
    (db.prepare("SELECT id FROM bridge_waiting_ready ORDER BY arrival").all() as { id: string }[]).map((r) => r.id);
  const hold = db.prepare(
    "INSERT OR REPLACE INTO bridge_waiting (id, author, seq, bytes, arrived_at, arrival, parked) VALUES (?, 'a', ?, x'00', 0, ?, ?)",
  );
  const dep = db.prepare("INSERT OR IGNORE INTO bridge_waiting_by_dep (dep, id) VALUES (?, ?)");
  // Held before its dependency row lands, as holdEvent writes it.
  hold.run("x", 1, 1, 0);
  dep.run("d1", "x");
  dep.run("d2", "x");
  hold.run("p", 2, 2, 1); // parked: never ready
  assert.deepEqual(ready(), []);
  db.exec("DELETE FROM bridge_waiting_by_dep WHERE dep = 'd1'");
  assert.deepEqual(ready(), [], "one dependency is still missing");
  db.exec("DELETE FROM bridge_waiting_by_dep WHERE dep = 'd2'");
  assert.deepEqual(ready(), ["x"]);
  // A rehold as parked takes it out; a rehold unparked puts it back.
  hold.run("x", 1, 1, 1);
  assert.deepEqual(ready(), []);
  hold.run("x", 1, 1, 0);
  assert.deepEqual(ready(), ["x"]);
  // Leaving the waiting set takes it out, whatever the order.
  db.exec("DELETE FROM bridge_waiting WHERE id = 'x'");
  db.exec("DELETE FROM bridge_waiting_by_dep WHERE id = 'x'");
  assert.deepEqual(ready(), []);
  // A database held before the ready set existed is seeded from it.
  const older = new DatabaseSync(":memory:");
  for (const statement of D1_BRIDGE_SCHEMA) older.exec(statement);
  for (const name of ["pre", "ins", "del"]) older.exec(`DROP TRIGGER bridge_ready_waiting_${name}`);
  for (const name of ["ins", "del"]) older.exec(`DROP TRIGGER bridge_ready_dep_${name}`);
  older.exec("DROP TABLE bridge_waiting_ready");
  older.exec(
    "INSERT INTO bridge_waiting (id, author, seq, bytes, arrived_at, arrival, parked) VALUES ('y', 'a', 1, x'00', 0, 5, 0)",
  );
  for (const statement of D1_BRIDGE_SCHEMA) older.exec(statement);
  assert.deepEqual(
    (older.prepare("SELECT id FROM bridge_waiting_ready").all() as { id: string }[]).map((r) => r.id),
    ["y"],
  );
});
