import assert from "node:assert/strict";
import { test } from "node:test";
import { pipeline } from "../src/hrana.js";
import {
  bucketArgs,
  cacheRuleFor,
  cachedRead,
  resetReadCacheForTests,
} from "../src/read-cache.js";
import { FakeD1 } from "./fake-d1.mjs";

const T = (value) => ({ type: "text", value });
const exec = (sql, args = []) => ({ type: "execute", stmt: { sql, args } });

test("allowlist matches only the measured scan shapes", () => {
  assert.equal(
    cacheRuleFor("SELECT queue, status, COUNT(*) AS n FROM tasks GROUP BY queue, status")?.name,
    "tasks-queue-status-counts",
  );
  assert.equal(
    cacheRuleFor(
      "select snapshot_key, ts from agg_usage_snapshots order by ts asc",
    )?.name,
    "agg-usage-snapshots-all",
  );
  assert.equal(
    cacheRuleFor("SELECT (SELECT COUNT(*) FROM pragma_table_info('github_mirror_issues'))")?.name,
    "mirror-schema-probe",
  );
  // 2027-01-02 measured shapes (#37270).
  assert.equal(
    cacheRuleFor("SELECT state, created_at FROM placement_claims LIMIT ?")?.name,
    "placement-claims-state-list",
  );
  assert.equal(
    cacheRuleFor(
      "SELECT handle FROM placement_claims WHERE state = 'confirmed' AND kind = 'github-actions' ORDER BY updated_at LIMIT ?",
    )?.name,
    "placement-claims-confirmed-actions",
  );
  assert.equal(
    cacheRuleFor("SELECT COUNT(*) FROM events WHERE kind = ? AND id > ?")?.name,
    "events-kind-count",
  );
  assert.equal(
    cacheRuleFor(
      "SELECT task_id FROM reprioritize_sync_outbox WHERE state = 'pending' AND available_at <= ? ORDER BY id LIMIT ?",
    )?.name,
    "reprioritize-sync-outbox-poll",
  );
  assert.equal(
    cacheRuleFor("SELECT definitions FROM decision_set_definitions WHERE set_id = ?")?.name,
    "decision-set-definitions",
  );
  assert.equal(cacheRuleFor("SELECT * FROM artifacts WHERE hash = ?")?.name, "artifacts-by-hash");
  // Claim picks, point reads, and writes never cache.
  assert.equal(cacheRuleFor("SELECT id FROM tasks WHERE status IN ('queued') LIMIT 1"), null);
  assert.equal(cacheRuleFor("SELECT * FROM tasks WHERE id = ?"), null);
  assert.equal(cacheRuleFor("UPDATE tasks SET status = 'claimed' WHERE id = ?"), null);
  assert.equal(cacheRuleFor("INSERT INTO events (kind) VALUES (?)"), null);
});

test("timestamp args bucket to the TTL window", () => {
  const a = bucketArgs(["2027-01-02T00:00:01Z", "queued", 3], 15);
  const b = bucketArgs(["2027-01-02T00:00:14Z", "queued", 3], 15);
  const c = bucketArgs(["2027-01-02T00:00:16Z", "queued", 3], 15);
  assert.deepEqual(a, b);
  assert.notDeepEqual(a, c);
});

test("cachedRead coalesces identical polls and isolates databases", async () => {
  resetReadCacheForTests();
  const sql = "SELECT queue, status, COUNT(*) AS n FROM tasks GROUP BY queue, status";
  let runs = 0;
  const produce = async () => ({ n: ++runs });
  assert.deepEqual(await cachedRead("fleet-queue", sql, [], produce), { n: 1 });
  assert.deepEqual(await cachedRead("fleet-queue", sql, [], produce), { n: 1 });
  assert.deepEqual(await cachedRead("other-db", sql, [], produce), { n: 2 });
  // Non-allowlisted statements always run.
  assert.deepEqual(await cachedRead("fleet-queue", "SELECT id FROM tasks WHERE id = ?", [1], produce), { n: 3 });
  assert.deepEqual(await cachedRead("fleet-queue", "SELECT id FROM tasks WHERE id = ?", [1], produce), { n: 4 });
});

test("pipeline serves the aggregate from cache within the TTL", async () => {
  resetReadCacheForTests();
  const db = new FakeD1();
  await pipeline(db, {
    requests: [
      exec("CREATE TABLE tasks (id INTEGER PRIMARY KEY, queue TEXT, status TEXT, created_at TEXT)"),
      exec("INSERT INTO tasks (queue, status, created_at) VALUES ('q', 'queued', '2027-01-02T00:00:00Z')"),
    ],
  });
  const sql =
    "SELECT queue, status, COUNT(*) AS n, MIN(CASE WHEN status = 'queued' THEN created_at END) AS oldest_queued_at FROM tasks GROUP BY queue, status ORDER BY queue, status";
  const first = await pipeline(db, { requests: [exec(sql)] }, () => {}, { dbName: "fleet-queue" });
  assert.equal(first.results[0].response.result.rows[0][2].value, "1");
  // A write lands, but the aggregate is inside its 15s TTL: the
  // second poll answers from cache instead of rescanning tasks.
  await pipeline(db, {
    requests: [exec("INSERT INTO tasks (queue, status, created_at) VALUES ('q', 'queued', '2027-01-02T00:01:00Z')")],
  });
  const second = await pipeline(db, { requests: [exec(sql)] }, () => {}, { dbName: "fleet-queue" });
  assert.equal(second.results[0].response.result.rows[0][2].value, "1");
  // Without a cache context (direct callers/tests) reads stay fresh.
  const fresh = await pipeline(db, { requests: [exec(sql)] });
  assert.equal(fresh.results[0].response.result.rows[0][2].value, "2");
  // Point reads through the same context are never cached.
  const point = "SELECT COUNT(*) AS n FROM tasks WHERE queue = ?";
  const p1 = await pipeline(db, { requests: [exec(point, [T("q")])] }, () => {}, { dbName: "fleet-queue" });
  assert.equal(p1.results[0].response.result.rows[0][0].value, "2");
});

test("schema-ensure DDL memoizes per database within the TTL", async () => {
  resetReadCacheForTests();
  const db = new FakeD1();
  const ddl = "CREATE TABLE IF NOT EXISTS widgets (id INTEGER PRIMARY KEY)";
  const ctx = { dbName: "fleet-queue" };
  await pipeline(db, { requests: [exec(ddl)] }, () => {}, ctx);
  // Drop out-of-band: the memo answers the repeat ensure as a no-op
  // (the documented TTL bound), so the table stays dropped here...
  await pipeline(db, { requests: [exec("DROP TABLE widgets")] }, () => {}, ctx);
  await pipeline(db, { requests: [exec(ddl)] }, () => {}, ctx);
  await assert.rejects(
    pipeline(db, { requests: [exec("SELECT id FROM widgets")] }, () => {}, ctx).then((r) => {
      if (r.results[0].type === "error") throw new Error(r.results[0].error.message);
      return r;
    }),
  );
  // ...while another database and plain CREATE are never memoized.
  await pipeline(db, { requests: [exec(ddl)] }, () => {}, { dbName: "other-db" });
  const rows = await pipeline(db, { requests: [exec("SELECT id FROM widgets")] }, () => {}, ctx);
  assert.equal(rows.results[0].type, "ok");
});
