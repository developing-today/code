// Tests for the batch-job snapshot store selection (#13591 follow-up).
// Oracle: store-backend.ts's single-switch contract — file mode reads
// the directory, turso mode reads only Turso and never falls back.
import { describe, expect, test } from "bun:test";
import { mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { selectSnapshotStore } from "./snapshot-store-backend.ts";
import type { SqlClient } from "./sql-client.ts";

const LINE = {
  ts: "2026-12-04T09:15:38.479Z",
  serviceId: "opendesign",
  metricId: "5h",
  value: 17.5,
  unit: "pct",
  limit: 100,
  resetsAt: "2026-12-04T10:44:41.320Z",
  source: "api",
  observedBy: "quota-gatherer",
};

async function storeDirWithOneLine(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "snapshot-store-backend-"));
  await writeFile(join(dir, "usage-2026-12.jsonl"), `${JSON.stringify(LINE)}\n`, "utf8");
  return dir;
}

describe("selectSnapshotStore", () => {
  test("file mode (the default) reads the directory", async () => {
    const dir = await storeDirWithOneLine();
    const selected = selectSnapshotStore(dir, {});
    expect(selected.backend).toBe("file");
    expect(selected.describe).toContain(dir);
    const records = await selected.store.readAll();
    expect(records.length).toBe(1);
    expect(records[0]?.ts).toBe(LINE.ts);
  });

  test("turso mode reads Turso, not the directory", async () => {
    const dir = await storeDirWithOneLine();
    const queries: string[] = [];
    const client = {
      ref: "fake",
      async query<T>(sql: string): Promise<T[]> {
        queries.push(sql);
        return [] as T[];
      },
    } as unknown as SqlClient;
    const selected = selectSnapshotStore(dir, { PM_AGG_STORE_BACKEND: "turso" }, async () => client);
    expect(selected.backend).toBe("turso");
    expect(await selected.store.readAll()).toEqual([]);
    expect(queries.length).toBe(1);
    expect(queries[0]).toContain("agg_usage_snapshots");
  });

  test("turso mode with no client fails instead of reading the directory", async () => {
    const dir = await storeDirWithOneLine();
    const selected = selectSnapshotStore(dir, { PM_AGG_STORE_BACKEND: "turso" }, async () => null);
    await expect(selected.store.readAll()).rejects.toThrow(/refusing to fall back/);
  });

  test("an unknown backend value throws", () => {
    expect(() => selectSnapshotStore("/nonexistent", { PM_AGG_STORE_BACKEND: "supabase" })).toThrow(
      /Invalid PM_AGG_STORE_BACKEND/,
    );
  });
});
