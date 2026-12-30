// Lane C (1027z) scale and hardening tests for src/migration-snapshot.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  CONTINUITY_META_KEYS,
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
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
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

test("round-trips multi-table binary payloads and continuity metadata with deterministic digest", async () => {
  const src = makeSql();
  const dst = makeSql();

  const tables = emptyTables();
  for (let i = 0; i < 60; i += 1) {
    tables.kv.push({
      id: `k-${String(i).padStart(3, "0")}`,
      note: i % 5 === 0 ? null : `val-${i}`,
      raw: { b64: Buffer.from(new Uint8Array([i, (i * 7) & 0xff, 0xaa])).toString("base64") },
      seq: i,
    });
    tables.bridge_events.push({
      id: `ev-${String(i).padStart(3, "0")}`,
      note: `event-${i}`,
      raw: null,
      seq: i + 1000,
    });
  }

  writeMigratedTables(src, tables);
  assert.equal(migratedTablesEmpty(src), false);

  const continuity: MigrationContinuity = {
    budget_step: "normal",
    d1_budget_step: "warning",
    event_log_residency: "do",
    request_window_count: "42",
    request_window_start_ms: "1700000000000",
    requests: "1234",
    store_seq: "99",
    store_seq_at: "2026-12-26T10:00:00.000Z",
  };
  writeMigrationContinuity(src, continuity);
  assert.equal(migrationContinuityEmpty(src), false);

  const readBackTables = readMigratedTables(src);
  const readBackContinuity = readMigrationContinuity(src);
  assert.equal(readBackTables.kv.length, 60);
  assert.equal(readBackTables.bridge_events.length, 60);
  for (const key of CONTINUITY_META_KEYS) {
    assert.equal(readBackContinuity[key], continuity[key]);
  }

  const header = {
    v: 1 as const,
    migration_id: "mig-1027z-0001",
    routing_epoch: 7,
    binding_id: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    client_side_encryption: false,
    schema_version: 3,
    watermark: 120,
    tables: readBackTables,
    continuity: readBackContinuity,
  };
  const digest = await snapshotDigest(header);
  const snap: MigrationSnapshot = { ...header, digest };
  const parsed = parseSnapshot(snap);
  assert.equal(parsed.digest, digest);

  writeMigratedTables(dst, parsed.tables);
  writeMigrationContinuity(dst, parsed.continuity ?? {});
  const dstDigest = await snapshotDigest({
    ...header,
    tables: readMigratedTables(dst),
    continuity: readMigrationContinuity(dst),
  });
  assert.equal(dstDigest, digest);

  clearMigratedTables(dst);
  clearMigrationContinuity(dst);
  assert.equal(migratedTablesEmpty(dst), true);
  assert.equal(migrationContinuityEmpty(dst), true);
});

test("parseSnapshot and readStagedTarget fail closed on malformed structures", () => {
  assert.equal(readStagedTarget(null), null);
  for (const corrupt of ["not-json", JSON.stringify({ v: 2 })]) {
    assert.throws(
      () => readStagedTarget(corrupt),
      (err: unknown) => err instanceof FailClosed && err.status === 500 && err.code === "staged_target_corrupt",
    );
  }

  const validStaged = readStagedTarget(
    JSON.stringify({
      v: 1,
      migration_id: "mig-1027z-0002",
      routing_epoch: 3,
      digest: "a".repeat(64),
      watermark: 5,
    }),
  );
  assert.ok(validStaged !== null);
  assert.equal(validStaged.routing_epoch, 3);

  assert.throws(
    () => parseSnapshot(null),
    (err: unknown) => err instanceof FailClosed,
  );
  assert.throws(
    () => parseSnapshot({ v: 99 }),
    (err: unknown) => err instanceof FailClosed,
  );
});
