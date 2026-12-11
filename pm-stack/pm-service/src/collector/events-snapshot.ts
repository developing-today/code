import type { SqlDb } from "../tenant-store/migrate.ts";
import type { AsyncAtomicSqlDb } from "../tenant-store/atomic.ts";

export interface EventsSnapshotInput {
  snapshotId: string;
  generatedAt: string;
  source: string;
  page: unknown;
  recordedAt: string;
}

export function landEventsSnapshot(_db: SqlDb, _input: EventsSnapshotInput): void {
  throw new Error("events snapshot writer is not implemented");
}

export async function landEventsSnapshotAsync(_db: AsyncAtomicSqlDb, _input: EventsSnapshotInput): Promise<void> {
  throw new Error("events snapshot writer is not implemented");
}
