/**
 * The async twin of the read API's store layer (CF-5c, #14969):
 * the same loads as store.ts, over an AsyncSqlDb (the
 * libSQL/Turso HTTP adapter) instead of the synchronous SqlDb.
 *
 * Every query string and every row→shape mapping is imported from
 * store.ts / collector/store.ts — this module contributes only the
 * awaiting. The served shapes are therefore identical by
 * construction, and the parity suite (test/read-api-async.test.ts)
 * pins that claim against the synchronous handler route by route.
 */
import { REGISTRY_SQL, registryFromRows, type BoardRow } from "../collector/store.ts";
import type { ProjectPoolItem } from "../collector/pool.ts";
import type { AsyncSqlDb } from "../tenant-store/libsql-http.ts";
import type { BoardDef } from "../tenant-store/schema.ts";
import type { RoadmapRow } from "./genealogy.ts";
import type { ReleaseSnapshot } from "./releases.ts";
import {
  boardSummaryFromRow,
  LATEST_QUOTA_PROJECTION_SQL,
  poolFromRows,
  quotaProjectionFromRows,
  releaseSnapshotsFromRows,
  roadmapRowsFromRows,
  DESIGN_MATCH_SQL,
  ITEM_COPIES_SQL,
  LATEST_SNAPSHOT_SQL,
  POOL_SQL,
  PRIMARY_EPIC_SQL,
  RELEASE_SNAPSHOTS_SQL,
  ROADMAP_SQL,
  poolItemCopyFromRow,
  type BoardSummary,
  type PoolItemCopy,
  type PoolItemRow,
  type QuotaProjectionRow,
  type QuotaProjectionSnapshot,
  type RoadmapRowRow,
  type SnapshotRow,
  type StoredSnapshotRow,
} from "./store.ts";

export async function loadRegistryAsync(db: AsyncSqlDb): Promise<BoardDef[]> {
  return registryFromRows(await db.all<BoardRow>(REGISTRY_SQL));
}

export async function loadBoardSummariesAsync(db: AsyncSqlDb): Promise<BoardSummary[]> {
  const boards = await loadRegistryAsync(db);
  const summaries: BoardSummary[] = [];
  for (const board of boards) {
    const rows = await db.all<SnapshotRow>(LATEST_SNAPSHOT_SQL, [board.id]);
    summaries.push(boardSummaryFromRow(board, rows[0]));
  }
  return summaries;
}

export async function loadPoolAsync(db: AsyncSqlDb): Promise<ProjectPoolItem[]> {
  return poolFromRows(await db.all<{ item_json: string }>(POOL_SQL));
}

export async function loadRoadmapRowsAsync(db: AsyncSqlDb, pool: readonly ProjectPoolItem[]): Promise<RoadmapRow[]> {
  return roadmapRowsFromRows(await db.all<RoadmapRowRow>(ROADMAP_SQL), pool);
}

export async function loadReleaseSnapshotsAsync(
  db: AsyncSqlDb,
  pool: readonly ProjectPoolItem[],
): Promise<ReleaseSnapshot[]> {
  return releaseSnapshotsFromRows(await db.all<StoredSnapshotRow>(RELEASE_SNAPSHOTS_SQL), pool);
}

export async function loadQuotaProjectionAsync(db: AsyncSqlDb): Promise<QuotaProjectionSnapshot | null> {
  return quotaProjectionFromRows(await db.all<QuotaProjectionRow>(LATEST_QUOTA_PROJECTION_SQL));
}

/** Every board copy of one ref, in pool order (CF-7, #14947). */
export async function loadItemCopiesAsync(db: AsyncSqlDb, ref: string): Promise<PoolItemCopy[]> {
  return (await db.all<PoolItemRow>(ITEM_COPIES_SQL, [ref])).map(poolItemCopyFromRow);
}

/** The derivation's primary-parent find as a bounded read: the first
 * pool row carrying `epicLabel` with Kind Epic, or undefined. */
export async function loadPrimaryEpicAsync(db: AsyncSqlDb, epicLabel: string): Promise<PoolItemCopy | undefined> {
  const rows = await db.all<PoolItemRow>(PRIMARY_EPIC_SQL, [epicLabel]);
  return rows[0] ? poolItemCopyFromRow(rows[0]) : undefined;
}

/** The derivation's spawned-by fallback find as a bounded read: the
 * first pool row carrying `designLabel` with a design marker. */
export async function loadDesignMatchAsync(db: AsyncSqlDb, designLabel: string): Promise<PoolItemCopy | undefined> {
  const rows = await db.all<PoolItemRow>(DESIGN_MATCH_SQL, [designLabel]);
  return rows[0] ? poolItemCopyFromRow(rows[0]) : undefined;
}
