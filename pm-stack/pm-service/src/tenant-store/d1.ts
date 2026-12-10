/** D1 adapter for the pm-service async read path.
 *
 * The PM read store issues SELECTs only. This adapter takes the tenant's
 * Worker D1 binding directly, so the query path needs no account token or
 * database URL. The Turso HTTP adapter remains available for compatibility
 * while existing data is copied and the binding is rolled out.
 *
 * This module also carries the writer-of-record lease store (component A
 * design §5, #12831 slice 1): the one write surface in the tenant store.
 * Every lease operation is a single statement with a RETURNING clause
 * issued through the same AsyncSqlDb `all` surface, so each one is atomic
 * on D1 and on the libSQL HTTP adapter alike — a flip can never be
 * observed half-applied, and two racing writers cannot both be handed
 * the same epoch.
 */
import type { AsyncSqlDb, AsyncSqlValue } from "./libsql-http.ts";
import { validateWriterLease, type WriterKind, type WriterLease } from "./schema.ts";

export interface D1PreparedStatementLike {
  bind(...values: AsyncSqlValue[]): D1PreparedStatementLike;
  all<T>(): Promise<{ success: boolean; results?: T[] }>;
}

export interface D1DatabaseLike {
  prepare(sql: string): D1PreparedStatementLike;
}

interface WriterLeaseRow {
  board_id: string;
  writer: WriterKind;
  epoch: number;
  heartbeat_at: string;
}

function toWriterLease(row: WriterLeaseRow): WriterLease {
  const lease: WriterLease = {
    boardId: row.board_id,
    writer: row.writer,
    epoch: row.epoch,
    heartbeatAt: row.heartbeat_at,
  };
  const problems = validateWriterLease(lease);
  if (problems.length > 0) throw new Error(`stored writer lease is malformed: ${problems.join("; ")}`);
  return lease;
}

function checkLeaseInput(boardId: string, writer: WriterKind, epoch: number, heartbeatAt: string): void {
  const problems = validateWriterLease({ boardId, writer, epoch, heartbeatAt });
  if (problems.length > 0) throw new Error(`invalid writer lease input: ${problems.join("; ")}`);
}

/** The board's current writer-of-record lease, or null when no writer
 * has ever acquired it. This is the read a reconcile run performs
 * before its first mutation (design §5): it proceeds only when the row
 * names it as the writer at the epoch it acquired. */
export async function currentWriterLease(db: AsyncSqlDb, boardId: string): Promise<WriterLease | null> {
  const rows = await db.all<WriterLeaseRow>(
    "SELECT board_id, writer, epoch, heartbeat_at FROM pm_writer_leases WHERE board_id = ?",
    [boardId],
  );
  const row = rows[0];
  return row ? toWriterLease(row) : null;
}

/** Acquire (or flip) the board's writer-of-record lease for `writer`,
 * as one atomic statement: the first acquire creates the row at epoch
 * 1; every later acquire — by either writer — increments the epoch in
 * the same statement that installs the new writer, so the returned
 * lease's epoch is the fencing token every later heartbeat and
 * reconcile re-check must present. The previous holder learns it was
 * fenced out at its next heartbeat or re-check, never by a torn read. */
export async function acquireWriterLease(
  db: AsyncSqlDb,
  boardId: string,
  writer: WriterKind,
  heartbeatAt: string,
): Promise<WriterLease> {
  checkLeaseInput(boardId, writer, 1, heartbeatAt);
  const rows = await db.all<WriterLeaseRow>(
    `INSERT INTO pm_writer_leases (board_id, writer, epoch, heartbeat_at, updated_at)
     VALUES (?, ?, 1, ?, ?)
     ON CONFLICT(board_id) DO UPDATE SET
       writer = excluded.writer,
       epoch = pm_writer_leases.epoch + 1,
       heartbeat_at = excluded.heartbeat_at,
       updated_at = excluded.updated_at
     RETURNING board_id, writer, epoch, heartbeat_at`,
    [boardId, writer, heartbeatAt, heartbeatAt],
  );
  const row = rows[0];
  if (!row) throw new Error(`acquireWriterLease returned no row for board ${boardId}`);
  return toWriterLease(row);
}

/** Renew the lease's heartbeat, conditional on the caller still being
 * the recorded writer at the epoch it acquired. Returns true when the
 * heartbeat landed; false means the caller has been fenced out (the
 * lease flipped, or the epoch moved) and it must stop before its next
 * mutation — the conditional UPDATE matched no row, so a fenced-out
 * writer's heartbeat can never resurrect its claim. */
export async function heartbeatWriterLease(
  db: AsyncSqlDb,
  boardId: string,
  writer: WriterKind,
  epoch: number,
  heartbeatAt: string,
): Promise<boolean> {
  checkLeaseInput(boardId, writer, epoch, heartbeatAt);
  const rows = await db.all<{ board_id: string }>(
    `UPDATE pm_writer_leases SET heartbeat_at = ?, updated_at = ?
     WHERE board_id = ? AND writer = ? AND epoch = ?
     RETURNING board_id`,
    [heartbeatAt, heartbeatAt, boardId, writer, epoch],
  );
  return rows.length === 1;
}

export function d1AsyncDb(database: D1DatabaseLike): AsyncSqlDb {
  return {
    async all<T>(sql: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> {
      const statement = database.prepare(sql);
      const prepared = params.length > 0 ? statement.bind(...params) : statement;
      const result = await prepared.all<T>();
      if (result.success !== true || !Array.isArray(result.results)) {
        throw new Error("D1 read failed or returned a malformed result");
      }
      return result.results;
    },
  };
}
