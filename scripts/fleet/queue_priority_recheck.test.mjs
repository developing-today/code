import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import test from "node:test";
import { LIBSQL_QUEUE_SCHEMA } from "../../pkgs/fleet/hosted-worker/src/libsql-queue-store.ts";
import { recover } from "./queue_priority_recheck.mjs";

test("oracle: one valid incident release and one audit event across retries, other waits retained", async () => {
  const db = new DatabaseSync(":memory:");
  for (const sql of LIBSQL_QUEUE_SCHEMA) db.exec(sql);
  const reason = "quarantined by claim path: packet failed validation (#5444): packet.priority: 15 is not on the design scale [10, 20, 30, 40, 50, 70, 90]";
  const stamp = "2026-12-17T00:00:00Z";
  for (const id of [28856, 28740, 28870, 28513]) {
    const payload = {
      schema: "repo-task/v1", kind: "small_fix", repo: "developing-today/code",
      issue: { number: id }, problem: "broken", priority_reason: "urgent",
      evidence: ["example"], acceptance: ["works"], tests: ["npm test"], context_refs: [],
      scope: { include: ["src"], exclude: ["docs"] }, risk: { level: "low", flags: [] },
      timebox_minutes: 45, dedupe: { checked_at: stamp, basis: "fixture" },
    };
    db.prepare(`INSERT INTO tasks(id,queue,title,payload,dedupe_key,priority,status,last_error,
      ready_condition,created_at,updated_at) VALUES (?,'code','test',?,?,15,'blocked',?,?,?,?)`)
      .run(id, JSON.stringify(payload), "repo-health:v1:fix:developing-today/code:issue:"+id, reason,
           id === 28740 ? '{"kind":"external"}' : null, stamp, stamp);
    db.prepare("INSERT INTO events(task_id,kind,detail,created_at) VALUES (?,'blocked',?,?)")
      .run(id, JSON.stringify({via: id === 28870 ? "lane" : "claim_payload_quarantine"}), stamp);
  }
  const query = async (sql, args) => {
    if (sql.startsWith("SELECT ")) return {rows: db.prepare(sql).all(...args)};
    const result = db.prepare(sql).run(...args);
    return {rows: [], affectedRowCount: result.changes, lastInsertRowId: result.lastInsertRowid};
  };
  await recover(query);
  await recover(query);
  assert.deepEqual(db.prepare("SELECT id FROM tasks WHERE status='queued' AND priority=15").all().map(x=>x.id), [28856]);
  assert.equal(db.prepare("SELECT count(*) n FROM events WHERE kind='unblocked'").get().n, 1);
  assert.equal(db.prepare("SELECT count(*) n FROM tasks WHERE status='blocked'").get().n, 3);
  db.close();
});
