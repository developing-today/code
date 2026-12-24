// The stored-event count is kept by triggers in both bridge stores
// (#29927), so a paged export's watermark is one row read, not a
// count of every stored event on every page.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BRIDGE_SCHEMA } from "../src/bridge-store.ts";
import { D1_BRIDGE_SCHEMA } from "../src/d1-bridge-store.ts";

const insert =
  "INSERT INTO bridge_events (author, seq, id, bytes, checkpoint_header, checkpoint_seq) VALUES (?, ?, ?, x'00', NULL, NULL)";

for (const [name, schema] of [
  ["Durable Object", BRIDGE_SCHEMA],
  ["D1", D1_BRIDGE_SCHEMA],
] as const) {
  test(`the ${name} store keeps its stored-event count (#29927)`, () => {
    const db = new DatabaseSync(":memory:");
    db.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
    for (const statement of schema) db.exec(statement);
    const kept = () => Number((db.prepare("SELECT n FROM bridge_event_count WHERE k = 1").get() as { n: unknown }).n);
    const counted = () => Number((db.prepare("SELECT COUNT(*) AS n FROM bridge_events").get() as { n: unknown }).n);
    assert.equal(kept(), 0);
    for (let seq = 0; seq < 7; seq++) db.prepare(insert).run("a", seq, `a${seq}`);
    db.prepare(insert).run("b", 0, "b0");
    assert.equal(kept(), 8);
    db.exec("DELETE FROM bridge_events WHERE author = 'a' AND seq >= 5");
    assert.equal(kept(), counted());
    // A refused insert changes nothing.
    assert.throws(() => db.prepare(insert).run("b", 0, "b0-again"));
    assert.equal(kept(), counted());
    // Running the schema again keeps the count rather than reseeding it.
    for (const statement of schema) db.exec(statement);
    assert.equal(kept(), 6);
  });

  test(`the ${name} store seeds the count from events stored before it existed (#29927)`, () => {
    const db = new DatabaseSync(":memory:");
    db.exec("CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
    for (const statement of schema) db.exec(statement);
    db.exec("DROP TRIGGER bridge_count_events_ins");
    db.exec("DROP TRIGGER bridge_count_events_del");
    db.exec("DELETE FROM bridge_event_count");
    for (let seq = 0; seq < 4; seq++) db.prepare(insert).run("a", seq, `a${seq}`);
    for (const statement of schema) db.exec(statement);
    assert.equal(Number((db.prepare("SELECT n FROM bridge_event_count WHERE k = 1").get() as { n: unknown }).n), 4);
  });
}
