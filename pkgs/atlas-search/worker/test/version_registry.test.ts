import { env } from "cloudflare:test";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { VersionRegistry, d1MigrationRow, sha256Hex, tursoSchemaRow, workerDeployRow } from "../src/version_registry";
import registrySql from "../migrations/0007_atlas_versions.sql?raw";
import firstMigrationSql from "../migrations/0001_hot_cache.sql?raw";

const db = (env as unknown as { HOT_CACHE: D1Database }).HOT_CACHE;
const registry = new VersionRegistry(db);

function statements(sql: string): string[] {
  return sql
    .split("\n")
    .filter((line) => !line.trim().startsWith("--"))
    .join("\n")
    .split(";")
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

beforeAll(async () => {
  for (const stmt of statements(registrySql)) {
    await db.prepare(stmt).run();
  }
});

beforeEach(async () => {
  await db.prepare("DELETE FROM atlas_versions").run();
});

const T0 = 1_700_000_000_000;

describe("atlas_versions registry (#18611, design #9099 §6.2)", () => {
  // Oracle: #18611 acceptance 1 — the registry digest changes exactly
  // when a migration is applied. Re-recording the identical applied
  // row is not a new application of anything, so it must not move the
  // digest; applying the next migration must.
  it("digest changes exactly when a migration is applied", async () => {
    const empty = await registry.digest();
    expect(empty).toBe(await sha256Hex(""));

    await registry.recordD1Migration("0001_hot_cache.sql", firstMigrationSql, T0, "test");
    const afterFirst = await registry.digest();
    expect(afterFirst).not.toBe(empty);

    await registry.recordD1Migration("0001_hot_cache.sql", firstMigrationSql, T0 + 60_000, "test");
    expect(await registry.digest()).toBe(afterFirst);

    await registry.recordD1Migration("0007_atlas_versions.sql", registrySql, T0 + 120_000, "test");
    const afterSecond = await registry.digest();
    expect(afterSecond).not.toBe(afterFirst);
  });

  // Oracle: #18611 body — a D1 row carries the applied file's SHA-256,
  // so the same migration number with changed file text is a different
  // current row and a different digest.
  it("a changed migration file changes the digest", async () => {
    await registry.recordD1Migration("0001_hot_cache.sql", firstMigrationSql, T0, "test");
    const original = await registry.digest();
    await registry.recordD1Migration("0001_hot_cache.sql", `${firstMigrationSql}\n-- amended\n`, T0 + 1, "test");
    expect(await registry.digest()).not.toBe(original);
  });

  // Oracle: #18611 acceptance 2 — Turso rows are written by the job
  // that applies the schema, one per *_vN.sql file, with the file's
  // SHA-256 and its _vN version.
  it("turso rows carry the _vN version and the file SHA-256", async () => {
    const sql = "CREATE TABLE stage (id TEXT);\n";
    const row = await tursoSchemaRow("atlas_stage_v1.sql", sql, T0, "test");
    expect(row.kind).toBe("turso-schema");
    expect(row.version).toBe("v1");
    expect(row.digest).toBe(await sha256Hex(sql));

    await registry.record(row);
    expect(await registry.currentRows()).toEqual([
      { kind: "turso-schema", name: "atlas_stage_v1.sql", version: "v1", digest: row.digest },
    ]);
  });

  // Oracle: design §6.2 — the table is append-only history and the
  // digest is over the current rows: a later row for the same
  // (kind, name) supersedes the earlier one without erasing it.
  it("current rows are the latest per (kind, name); history is kept", async () => {
    const first = await d1MigrationRow("0001_hot_cache.sql", firstMigrationSql, T0, "test");
    await registry.record(first);
    await registry.record({ ...first, version: "0001", digest: "f".repeat(64), applied_at_ms: T0 + 5 });

    expect(await registry.currentRows()).toEqual([
      { kind: "d1-schema", name: "0001_hot_cache.sql", version: "0001", digest: "f".repeat(64) },
    ]);
    const count = await db.prepare("SELECT COUNT(*) AS n FROM atlas_versions").first<{ n: number }>();
    expect(count?.n).toBe(2);
  });

  // Oracle: #18610 acceptance 2 / design §6.1 — one registry row per
  // upload, promotion and rollback, appended by the deploy step. A
  // new deploy moves the registry digest; re-recording the identical
  // deploy does not (it is not a new deploy of anything).
  it("worker deploys append one row per event and move the digest once", async () => {
    const upload = {
      worker: "atlas-search",
      versionId: "v-1",
      commit: "abc123",
      tag: "git-abc123",
      event: "upload" as const,
      atMs: T0,
    };
    const row = await registry.recordWorkerDeploy(upload);
    expect(row.kind).toBe("worker");
    expect(row.name).toBe("atlas-search");
    expect(row.version).toBe("v-1");
    expect(row.digest).toBe(await sha256Hex("worker\tatlas-search\tv-1\tabc123"));
    expect(JSON.parse(row.source)).toEqual({ commit: "abc123", tag: "git-abc123", event: "upload", rollback_of: null });

    const afterUpload = await registry.digest();
    await registry.recordWorkerDeploy(upload);
    expect(await registry.digest()).toBe(afterUpload);

    await registry.recordWorkerDeploy({ ...upload, event: "promotion", atMs: T0 + 1 });
    await registry.recordWorkerDeploy({
      worker: "atlas-search",
      versionId: "v-0",
      commit: "999fff",
      event: "rollback",
      rollbackOf: "v-1",
      atMs: T0 + 2,
    });
    const count = await db.prepare("SELECT COUNT(*) AS n FROM atlas_versions").first<{ n: number }>();
    expect(count?.n).toBe(4);
    // The current worker row is the latest event: the rollback.
    expect(await registry.currentRows()).toEqual([
      {
        kind: "worker",
        name: "atlas-search",
        version: "v-0",
        digest: await sha256Hex("worker\tatlas-search\tv-0\t999fff"),
      },
    ]);
  });

  // Oracle: §6.1 — a rollback row names what it rolls back from; a
  // rollback without it, and an unknown event, are refused before
  // anything is appended.
  it("worker deploy rows refuse a rollback without rollbackOf and unknown events", async () => {
    await expect(
      workerDeployRow({ worker: "atlas-search", versionId: "v-0", commit: "999fff", event: "rollback", atMs: T0 }),
    ).rejects.toThrow(/rollbackOf/);
    await expect(
      workerDeployRow({
        worker: "atlas-search",
        versionId: "v-0",
        commit: "999fff",
        event: "restart" as never,
        atMs: T0,
      }),
    ).rejects.toThrow(/unknown worker deploy event/);
    const count = await db.prepare("SELECT COUNT(*) AS n FROM atlas_versions").first<{ n: number }>();
    expect(count?.n).toBe(0);
  });
});
