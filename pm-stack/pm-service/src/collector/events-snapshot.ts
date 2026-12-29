import type { AsyncAtomicSqlDb, SqlStatement } from "../tenant-store/atomic.ts";
import type { SqlDb } from "../tenant-store/migrate.ts";

/** One verbatim source page is stored as an immutable point-in-time copy. */
export interface EventsSnapshotInput {
  snapshotId: string;
  generatedAt: string;
  source: string;
  page: unknown;
  recordedAt: string;
}

const INSERT_EVENTS_SNAPSHOT_SQL = `INSERT INTO pm_events_snapshots
  (snapshot_id, generated_at, source, events_json, recorded_at)
  VALUES (?, ?, ?, ?, ?)`;

function normalizedUtcTimestamp(value: string, field: string): string {
  if (typeof value !== "string" || !/(?:Z|[+-]\d{2}:\d{2})$/i.test(value)) {
    throw new Error(`${field} must be an ISO-8601 timestamp with an explicit UTC offset`);
  }
  const milliseconds = Date.parse(value);
  if (!Number.isFinite(milliseconds)) throw new Error(`${field} is not a valid timestamp`);
  return new Date(milliseconds).toISOString();
}

function snapshotStatement(input: EventsSnapshotInput): SqlStatement {
  if (!input.snapshotId.trim()) throw new Error("events snapshot ID must not be empty");
  if (!input.source.trim()) throw new Error("events snapshot source must not be empty");
  if (
    typeof input.page !== "object" ||
    input.page === null ||
    Array.isArray(input.page) ||
    !Array.isArray((input.page as Record<string, unknown>).events)
  ) {
    throw new Error("events snapshot page must be an object with an events array");
  }
  const eventsJson = JSON.stringify(input.page);
  if (eventsJson === undefined) throw new Error("events snapshot page is not JSON serializable");
  return {
    sql: INSERT_EVENTS_SNAPSHOT_SQL,
    params: [
      input.snapshotId,
      normalizedUtcTimestamp(input.generatedAt, "generatedAt"),
      input.source,
      eventsJson,
      normalizedUtcTimestamp(input.recordedAt, "recordedAt"),
    ],
  };
}

/** Insert one page in a synchronous transaction (local/test adapter). */
export function landEventsSnapshot(db: SqlDb, input: EventsSnapshotInput): void {
  const statement = snapshotStatement(input);
  db.transaction(() => db.run(statement.sql, statement.params));
}

/** Insert one page through the tenant store's real all-or-nothing batch. */
export async function landEventsSnapshotAsync(db: AsyncAtomicSqlDb, input: EventsSnapshotInput): Promise<void> {
  await db.batch([snapshotStatement(input)]);
}
