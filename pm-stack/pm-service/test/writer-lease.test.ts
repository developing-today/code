/**
 * Writer-of-record lease store tests (#12831 slice 1).
 *
 * Oracle: component A design §5 — one lease row per board; the epoch
 * is a fencing counter that increments on every flip; a writer that
 * is not the recorded writer at the current epoch is fenced out (its
 * conditional heartbeat matches no row). The store under test is the
 * AsyncSqlDb surface in src/tenant-store/d1.ts, driven here by a
 * bun:sqlite-backed AsyncSqlDb over the real migrations, so the
 * statements run against the shipped schema, not a fixture copy.
 */
import { describe, expect, test } from "bun:test";
import { acquireWriterLease, currentWriterLease, heartbeatWriterLease } from "../src/tenant-store/d1.ts";
import type { AsyncSqlDb } from "../src/tenant-store/libsql-http.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations, type SqlDb } from "../src/tenant-store/migrate.ts";
import { validateWriterLease } from "../src/tenant-store/schema.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";

const T0 = "2026-12-03T06:00:00.000Z";
const T1 = "2026-12-03T06:05:00.000Z";
const T2 = "2026-12-03T06:10:00.000Z";

async function leaseDb(): Promise<{ sql: SqlDb; db: AsyncSqlDb }> {
  const { sql } = openTenantDb();
  applyMigrations(sql, await tenantStoreMigrations(), () => T0);
  sql.run(
    `INSERT INTO pm_boards (board_id, org, number, node_id, url, role, parent_board_id, sibling_order, title, recorded_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    [
      "devtoday-main",
      "developing-today",
      4,
      "PVT_test",
      "https://example.invalid/board",
      "overall",
      null,
      0,
      "Test board",
      T0,
    ],
  );
  const db: AsyncSqlDb = {
    all: async <T>(statement: string, params: readonly (string | number | null)[] = []) =>
      sql.all<T>(statement, params),
  };
  return { sql, db };
}

describe("writer-of-record lease store (component A design §5)", () => {
  test("first acquire creates the lease at epoch 1; current reads it back", async () => {
    const { db } = await leaseDb();
    expect(await currentWriterLease(db, "devtoday-main")).toBeNull();

    const lease = await acquireWriterLease(db, "devtoday-main", "laptop", T0);
    expect(lease).toEqual({ boardId: "devtoday-main", writer: "laptop", epoch: 1, heartbeatAt: T0 });
    expect(validateWriterLease(lease)).toEqual([]);
    expect(await currentWriterLease(db, "devtoday-main")).toEqual(lease);
  });

  test("a flip is one atomic step: writer changes and epoch increments together, one row per board", async () => {
    const { sql, db } = await leaseDb();
    await acquireWriterLease(db, "devtoday-main", "laptop", T0);

    const flipped = await acquireWriterLease(db, "devtoday-main", "hosted", T1);
    expect(flipped).toEqual({ boardId: "devtoday-main", writer: "hosted", epoch: 2, heartbeatAt: T1 });

    const again = await acquireWriterLease(db, "devtoday-main", "laptop", T2);
    expect(again.epoch).toEqual(3);
    expect(sql.all("SELECT board_id FROM pm_writer_leases")).toHaveLength(1);
    expect(await currentWriterLease(db, "devtoday-main")).toEqual(again);
  });

  test("heartbeat renews only for the recorded writer at its acquired epoch", async () => {
    const { db } = await leaseDb();
    const lease = await acquireWriterLease(db, "devtoday-main", "laptop", T0);

    expect(await heartbeatWriterLease(db, "devtoday-main", "laptop", lease.epoch, T1)).toBe(true);
    expect((await currentWriterLease(db, "devtoday-main"))?.heartbeatAt).toEqual(T1);

    // Wrong writer, and right writer at a stale epoch: both fenced out.
    expect(await heartbeatWriterLease(db, "devtoday-main", "hosted", lease.epoch, T2)).toBe(false);
    expect(await heartbeatWriterLease(db, "devtoday-main", "laptop", lease.epoch + 1, T2)).toBe(false);
    expect((await currentWriterLease(db, "devtoday-main"))?.heartbeatAt).toEqual(T1);
  });

  test("after a flip, the previous holder's heartbeat cannot resurrect its claim", async () => {
    const { db } = await leaseDb();
    const first = await acquireWriterLease(db, "devtoday-main", "laptop", T0);
    const second = await acquireWriterLease(db, "devtoday-main", "hosted", T1);

    expect(await heartbeatWriterLease(db, "devtoday-main", "laptop", first.epoch, T2)).toBe(false);
    expect(await heartbeatWriterLease(db, "devtoday-main", "hosted", second.epoch, T2)).toBe(true);
    expect(await currentWriterLease(db, "devtoday-main")).toEqual({
      boardId: "devtoday-main",
      writer: "hosted",
      epoch: 2,
      heartbeatAt: T2,
    });
  });

  test("heartbeat and current on a board with no lease are a clean fence-out / null", async () => {
    const { db } = await leaseDb();
    expect(await heartbeatWriterLease(db, "devtoday-main", "laptop", 1, T0)).toBe(false);
    expect(await currentWriterLease(db, "no-such-board")).toBeNull();
  });

  test("invalid inputs are rejected before any statement runs", async () => {
    const { db } = await leaseDb();
    await expect(acquireWriterLease(db, "", "laptop", T0)).rejects.toThrow("invalid writer lease input");
    await expect(acquireWriterLease(db, "devtoday-main", "laptop", "not-a-date")).rejects.toThrow(
      "invalid writer lease input",
    );
    await expect(heartbeatWriterLease(db, "devtoday-main", "laptop", 0, T0)).rejects.toThrow(
      "invalid writer lease input",
    );
    expect(await currentWriterLease(db, "devtoday-main")).toBeNull();
  });
});
