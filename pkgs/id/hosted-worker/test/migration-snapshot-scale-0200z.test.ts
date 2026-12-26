// Lane C (0200z) scale and hardening tests for src/migration-snapshot.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  CONTINUITY_META_KEYS,
  MAX_SNAPSHOT_BYTES,
  MIGRATED_TABLES,
  clearMigratedTables,
  clearMigrationContinuity,
  migratedTablesEmpty,
  migrationContinuityEmpty,
  parseSnapshot,
  readMigratedTables,
  readMigrationContinuity,
  readStagedTarget,
  snapshotDigest,
  writeMigratedTables,
  writeMigrationContinuity,
  type MigrationContinuity,
  type MigrationSnapshot,
  type MigratedTable,
  type SnapshotRow,
} from "../src/migration-snapshot.ts";
import { FailClosed } from "../src/routing.ts";

function makeSql() {
  const db = new DatabaseSync(":memory:");
  db.exec("CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT)");
  for (const table of MIGRATED_TABLES) {
    db.exec(`CREATE TABLE ${table} (id TEXT PRIMARY KEY, seq INTEGER, note TEXT, raw BLOB)`);
  }
  return {
    exec(query: string, ...params: (string | number | null | Uint8Array)[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function emptyTables(): Record<MigratedTable, SnapshotRow[]> {
  const tables = {} as Record<MigratedTable, SnapshotRow[]>;
  for (const t of MIGRATED_TABLES) tables[t] = [];
  return tables;
}

function assertFailClosed(fn: () => unknown, code: string, status?: number): void {
  assert.throws(fn, (err: unknown) => {
    if (!(err instanceof FailClosed)) return false;
    if (err.code !== code) return false;
    if (status !== undefined && err.status !== status) return false;
    return true;
  });
}

test("canonical table reads and snapshotDigest are order-independent across all 12 migrated tables at scale", async () => {
  const sqlA = makeSql();
  const sqlB = makeSql();
  assert.equal(migratedTablesEmpty(sqlA), true);

  const rowsPerTable = 25;
  for (let tIdx = 0; tIdx < MIGRATED_TABLES.length; tIdx++) {
    const table = MIGRATED_TABLES[tIdx];
    for (let i = 0; i < rowsPerTable; i++) {
      const payload = new Uint8Array([tIdx, i, (tIdx * 31 + i) & 0xff]);
      sqlA.exec(
        `INSERT INTO ${table} (id, seq, note, raw) VALUES (?, ?, ?, ?)`,
        `row-${i.toString().padStart(3, "0")}`,
        i,
        i % 3 === 0 ? null : `note-${tIdx}-${i}`,
        payload,
      );
    }
    // Insert in reverse order into sqlB.
    for (let i = rowsPerTable - 1; i >= 0; i--) {
      const payload = new Uint8Array([tIdx, i, (tIdx * 31 + i) & 0xff]);
      sqlB.exec(
        `INSERT INTO ${table} (id, seq, note, raw) VALUES (?, ?, ?, ?)`,
        `row-${i.toString().padStart(3, "0")}`,
        i,
        i % 3 === 0 ? null : `note-${tIdx}-${i}`,
        payload,
      );
    }
  }

  assert.equal(migratedTablesEmpty(sqlA), false);
  const tablesA = readMigratedTables(sqlA);
  const tablesB = readMigratedTables(sqlB);
  assert.deepEqual(tablesA, tablesB);

  const continuity: MigrationContinuity = {
    budget_step: "warning",
    d1_budget_step: "normal",
    event_log_residency: "d1",
    request_window_count: "42",
    request_window_start_ms: "1766620800000",
    requests: "1024",
    store_seq: "300",
    store_seq_at: "2026-12-25T02:00:00.000Z",
  };

  const digestA = await snapshotDigest("binding-a", true, 3, tablesA, continuity);
  const digestB = await snapshotDigest("binding-a", true, 3, tablesB, continuity);
  assert.equal(digestA, digestB);
  assert.match(digestA, /^[0-9a-f]{64}$/);

  // Digest changes on binding_id, CSE flag, schema_version, or continuity change.
  assert.notEqual(digestA, await snapshotDigest("binding-b", true, 3, tablesA, continuity));
  assert.notEqual(digestA, await snapshotDigest("binding-a", false, 3, tablesA, continuity));
  assert.notEqual(digestA, await snapshotDigest("binding-a", true, 4, tablesA, continuity));
  assert.notEqual(digestA, await snapshotDigest("binding-a", true, 3, tablesA, { ...continuity, requests: "1025" }));

  // Round-trip writeMigratedTables into a fresh DB reproduces identical canonical tables and digest.
  const sqlTarget = makeSql();
  writeMigratedTables(sqlTarget, tablesA);
  const tablesTarget = readMigratedTables(sqlTarget);
  assert.deepEqual(tablesTarget, tablesA);
  assert.equal(await snapshotDigest("binding-a", true, 3, tablesTarget, continuity), digestA);

  clearMigratedTables(sqlTarget);
  assert.equal(migratedTablesEmpty(sqlTarget), true);
  assert.equal(MAX_SNAPSHOT_BYTES, 96 * 1024 * 1024);
});

test("continuity metadata read/write/clear leaves non-whitelisted meta keys untouched", () => {
  const sql = makeSql();
  sql.exec("INSERT INTO meta (key, value) VALUES (?, ?)", "binding_id", "local-binding");
  sql.exec("INSERT INTO meta (key, value) VALUES (?, ?)", "migration_fence", "local-fence");
  assert.equal(migrationContinuityEmpty(sql), true);

  const continuity: MigrationContinuity = {
    budget_step: "degraded",
    d1_budget_step: "refused",
    event_log_residency: "do",
    request_window_count: "0",
    request_window_start_ms: "1766620800000",
    requests: "77",
    store_seq: "9",
    store_seq_at: "2026-12-25T02:00:00.000Z",
  };
  writeMigrationContinuity(sql, continuity);
  assert.equal(migrationContinuityEmpty(sql), false);
  assert.deepEqual(readMigrationContinuity(sql), continuity);
  assert.equal(CONTINUITY_META_KEYS.length, 8);

  clearMigrationContinuity(sql);
  assert.equal(migrationContinuityEmpty(sql), true);
  assert.deepEqual(readMigrationContinuity(sql), {});

  // Non-whitelisted meta rows remain intact.
  // node:sqlite rows have a null prototype; compare plain copies.
  const remaining = sql
    .exec("SELECT key, value FROM meta ORDER BY key")
    .toArray()
    .map((row) => ({ ...row }));
  assert.deepEqual(remaining, [
    { key: "binding_id", value: "local-binding" },
    { key: "migration_fence", value: "local-fence" },
  ]);
});

test("parseSnapshot enforces table, column, cell, continuity, and header invariants", () => {
  const base: MigrationSnapshot = {
    v: 1,
    migration_id: "mig-scale-0200z",
    routing_epoch: 2,
    binding_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    client_side_encryption: false,
    schema_version: 1,
    watermark: 12,
    tables: emptyTables(),
    continuity: {
      budget_step: "normal",
      d1_budget_step: "warning",
      event_log_residency: "d1",
      requests: "0",
      store_seq: "12",
    },
    digest: "ab".repeat(32),
  };

  const ok = parseSnapshot(base);
  assert.equal(ok.migration_id, "mig-scale-0200z");

  // Header rejections.
  assertFailClosed(() => parseSnapshot(null), "invalid_snapshot", 400);
  assertFailClosed(() => parseSnapshot({ ...base, v: 2 }), "invalid_snapshot", 400);
  assertFailClosed(() => parseSnapshot({ ...base, routing_epoch: 0 }), "invalid_snapshot", 400);
  assertFailClosed(() => parseSnapshot({ ...base, watermark: -1 }), "invalid_snapshot", 400);
  assertFailClosed(() => parseSnapshot({ ...base, digest: "not-hex" }), "invalid_snapshot", 400);

  // Table/column/cell rejections.
  assertFailClosed(
    () => parseSnapshot({ ...base, tables: { ...base.tables, extra_table: [] } }),
    "invalid_snapshot",
    400,
  );
  assertFailClosed(
    () => parseSnapshot({ ...base, tables: { ...base.tables, kv: [{ "BAD-COL": "x" }] } }),
    "invalid_snapshot",
    400,
  );
  assertFailClosed(
    () => parseSnapshot({ ...base, tables: { ...base.tables, kv: [{ k: 1.5 }] } }),
    "invalid_snapshot",
    400,
  );
  assertFailClosed(
    () => parseSnapshot({ ...base, tables: { ...base.tables, kv: [{ k: { b64: "AA==", extra: 1 } }] } }),
    "invalid_snapshot",
    400,
  );

  // Continuity rejections.
  assertFailClosed(() => parseSnapshot({ ...base, continuity: { unknown_key: "1" } }), "invalid_snapshot", 400);
  assertFailClosed(() => parseSnapshot({ ...base, continuity: { requests: "01" } }), "invalid_snapshot", 400);
  assertFailClosed(
    () => parseSnapshot({ ...base, continuity: { requests: "999999999999999999999" } }),
    "invalid_snapshot",
    400,
  );
  assertFailClosed(() => parseSnapshot({ ...base, continuity: { budget_step: "critical" } }), "invalid_snapshot", 400);
  assertFailClosed(
    () => parseSnapshot({ ...base, continuity: { event_log_residency: "r2" } }),
    "invalid_snapshot",
    400,
  );
});

test("readStagedTarget handles null, valid records, and fails closed on corrupt payloads", () => {
  assert.equal(readStagedTarget(null), null);

  const valid = {
    v: 1,
    migration_id: "mig-staged-1",
    routing_epoch: 3,
    digest: "cd".repeat(32),
    watermark: 0,
  };
  assert.deepEqual(readStagedTarget(JSON.stringify(valid)), valid);

  const corruptInputs = [
    "{not-json",
    JSON.stringify({ ...valid, v: 2 }),
    JSON.stringify({ ...valid, routing_epoch: 0 }),
    JSON.stringify({ ...valid, digest: "short" }),
    JSON.stringify({ ...valid, watermark: -1 }),
    JSON.stringify({ ...valid, migration_id: "" }),
  ];
  for (const raw of corruptInputs) {
    assertFailClosed(() => readStagedTarget(raw), "staged_target_corrupt", 500);
  }
});
