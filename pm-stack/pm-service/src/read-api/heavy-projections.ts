/**
 * Indexed projections for the remaining PM heavy surfaces (CF-7, #14947; #14107 M7):
 *   - GET /api/sessions.json?state=&ref=&session_id=&limit=&offset=
 *   - GET /api/discuss/<ref>.json?limit=&offset=
 *   - GET /api/conflicts.json?status=&ref=&limit=&offset=  (strictly read-only per #1282)
 *
 * Each projection table is defined in migration 0005_pm_heavy_surface_projections.sql.
 * Readers run strictly bounded, indexed SELECTs + COUNT(*) queries and return an
 * honest 503 until the projection's watermark row is written by its transactional
 * rebuilder (matching #14065 / events-projection.ts / quotaJson).
 *
 * Rebuilders work on both SqlDb (bun:sqlite) and AsyncAtomicSqlDb (D1 / atomic
 * batches) using the same shared SQL statements so sync and hosted editions stay
 * in lockstep.
 */
import type { AsyncAtomicSqlDb, SqlStatement } from "../tenant-store/atomic.ts";
import type { AsyncSqlValue } from "../tenant-store/libsql-http.ts";
import type { SqlDb } from "../tenant-store/migrate.ts";

export type ProjectionName = "sessions" | "discuss" | "conflicts";

export const HEAVY_DEFAULT_LIMIT = 50;
export const HEAVY_MAX_LIMIT = 200;

export const CONFLICTS_RESOLUTION_POLICY = "blocked on #1282 trust rulings";

export interface ProjectionReaderDb {
  all<T>(sql: string, params?: readonly AsyncSqlValue[]): T[] | Promise<T[]>;
}

interface WatermarkRow {
  rebuilt_at: string;
  source_row_count: number;
  projected_row_count: number;
}

export interface ProjectionFreshness {
  rebuiltAt: string;
  sourceRowCount: number;
  projectedRowCount: number;
}

export interface SessionProjectionRow {
  sessionId: string;
  ref: string;
  boardId: string | null;
  title: string | null;
  state: string;
  status: string | null;
  lane: string | null;
  queueId: string | null;
  url: string | null;
  recordedAt: string;
}

export interface DiscussProjectionRow {
  ref: string;
  entryId: string;
  entryKind: "item" | "link" | "finding";
  direction: "self" | "outbound" | "inbound" | null;
  relation: string | null;
  relatedRef: string | null;
  status: string | null;
  severity: string | null;
  summary: string;
  detail: unknown;
  recordedAt: string;
}

export interface ConflictProjectionRow {
  findingId: string;
  boardId: string | null;
  kind: string;
  severity: "info" | "warning" | "error";
  status: "open" | "resolved";
  subjectRef: string | null;
  summary: string;
  detail: unknown;
  writer: "laptop" | "hosted" | null;
  epoch: number | null;
  recordedAt: string;
  resolvedAt: string | null;
}

interface RawDiscussRow extends Omit<DiscussProjectionRow, "detail"> {
  detailJson: string;
}

interface RawConflictRow extends Omit<ConflictProjectionRow, "detail"> {
  detailJson: string;
}

export interface RebuildSummary {
  projection: ProjectionName;
  rebuiltAt: string;
  sourceRowCount: number;
  projectedRowCount: number;
}

const WATERMARK_SQL = `SELECT rebuilt_at, source_row_count, projected_row_count
FROM pm_projection_watermarks
WHERE projection_name = ?`;

const UPSERT_WATERMARK_PREFIX = `INSERT INTO pm_projection_watermarks (projection_name, rebuilt_at, source_row_count, projected_row_count) VALUES`;

function watermarkUpsert(
  name: ProjectionName,
  rebuiltAt: string,
  sourceCountSql: string,
  projectedCountSql: string,
): SqlStatement {
  return {
    sql: `${UPSERT_WATERMARK_PREFIX} (?, ?, (${sourceCountSql}), (${projectedCountSql}))
ON CONFLICT (projection_name) DO UPDATE SET
  rebuilt_at = excluded.rebuilt_at,
  source_row_count = excluded.source_row_count,
  projected_row_count = excluded.projected_row_count`,
    params: [name, rebuiltAt],
  };
}

export function sessionsRebuildStatements(rebuiltAt: string): SqlStatement[] {
  return [
    { sql: "DELETE FROM pm_sessions_projection", params: [] },
    {
      sql: `WITH latest_items AS (
  SELECT ref, board_id, title, state, status, url,
         ROW_NUMBER() OVER (
           PARTITION BY ref
           ORDER BY COALESCE(item_updated_at, '') DESC, recorded_at DESC, board_id ASC
         ) AS rn
  FROM pm_items
)
INSERT INTO pm_sessions_projection (
  session_id, ref, board_id, title, state, status, lane, queue_id, url, recorded_at
)
SELECT
  m.provenance_session_id,
  m.ref,
  i.board_id,
  i.title,
  COALESCE(i.state, 'unknown'),
  i.status,
  m.provenance_lane,
  m.provenance_queue_id,
  i.url,
  m.recorded_at
FROM pm_item_metadata m
LEFT JOIN latest_items i ON i.ref = m.ref AND i.rn = 1
WHERE m.provenance_session_id IS NOT NULL AND trim(m.provenance_session_id) <> ''`,
      params: [],
    },
    watermarkUpsert(
      "sessions",
      rebuiltAt,
      "SELECT COUNT(*) FROM pm_item_metadata WHERE provenance_session_id IS NOT NULL AND trim(provenance_session_id) <> ''",
      "SELECT COUNT(*) FROM pm_sessions_projection",
    ),
  ];
}

export function discussRebuildStatements(rebuiltAt: string): SqlStatement[] {
  return [
    { sql: "DELETE FROM pm_discuss_projection", params: [] },
    {
      sql: `WITH latest_items AS (
  SELECT ref, board_id, title, state, status, url, recorded_at,
         ROW_NUMBER() OVER (
           PARTITION BY ref
           ORDER BY COALESCE(item_updated_at, '') DESC, recorded_at DESC, board_id ASC
         ) AS rn
  FROM pm_items
)
INSERT INTO pm_discuss_projection (
  ref, entry_id, entry_kind, direction, relation, related_ref, status, severity, summary, detail_json, recorded_at
)
SELECT
  ref,
  'item:' || ref,
  'item',
  'self',
  NULL,
  NULL,
  state,
  NULL,
  title,
  json_object('boardId', board_id, 'status', status, 'url', url),
  recorded_at
FROM latest_items
WHERE rn = 1`,
      params: [],
    },
    {
      sql: `INSERT INTO pm_discuss_projection (
  ref, entry_id, entry_kind, direction, relation, related_ref, status, severity, summary, detail_json, recorded_at
)
SELECT
  source_ref,
  'link:out:' || link_id,
  'link',
  'outbound',
  relation,
  target_ref,
  status,
  NULL,
  relation || ' -> ' || target_ref,
  json_object('linkId', link_id, 'since', since, 'until', until, 'reason', reason),
  recorded_at
FROM pm_links
WHERE source_kind = 'item' AND trim(source_ref) <> ''`,
      params: [],
    },
    {
      sql: `INSERT INTO pm_discuss_projection (
  ref, entry_id, entry_kind, direction, relation, related_ref, status, severity, summary, detail_json, recorded_at
)
SELECT
  target_ref,
  'link:in:' || link_id,
  'link',
  'inbound',
  relation,
  source_ref,
  status,
  NULL,
  source_ref || ' -> ' || relation,
  json_object('linkId', link_id, 'since', since, 'until', until, 'reason', reason),
  recorded_at
FROM pm_links
WHERE target_kind = 'item' AND trim(target_ref) <> ''`,
      params: [],
    },
    {
      sql: `INSERT INTO pm_discuss_projection (
  ref, entry_id, entry_kind, direction, relation, related_ref, status, severity, summary, detail_json, recorded_at
)
SELECT
  subject_ref,
  'finding:' || finding_id,
  'finding',
  NULL,
  kind,
  board_id,
  CASE WHEN resolved_at IS NULL THEN 'open' ELSE 'resolved' END,
  severity,
  summary,
  detail_json,
  recorded_at
FROM pm_reconcile_findings
WHERE subject_ref IS NOT NULL AND trim(subject_ref) <> ''`,
      params: [],
    },
    watermarkUpsert(
      "discuss",
      rebuiltAt,
      `(SELECT COUNT(DISTINCT ref) FROM pm_items)
        + (SELECT COUNT(*) FROM pm_links WHERE source_kind = 'item' AND trim(source_ref) <> '')
        + (SELECT COUNT(*) FROM pm_links WHERE target_kind = 'item' AND trim(target_ref) <> '')
        + (SELECT COUNT(*) FROM pm_reconcile_findings WHERE subject_ref IS NOT NULL AND trim(subject_ref) <> '')`,
      "SELECT COUNT(*) FROM pm_discuss_projection",
    ),
  ];
}

export function conflictsRebuildStatements(rebuiltAt: string): SqlStatement[] {
  return [
    { sql: "DELETE FROM pm_conflicts_projection", params: [] },
    {
      sql: `INSERT INTO pm_conflicts_projection (
  finding_id, board_id, kind, severity, status, subject_ref, summary, detail_json, writer, epoch, recorded_at, resolved_at
)
SELECT
  finding_id,
  board_id,
  kind,
  severity,
  CASE WHEN resolved_at IS NULL THEN 'open' ELSE 'resolved' END,
  subject_ref,
  summary,
  detail_json,
  writer,
  epoch,
  recorded_at,
  resolved_at
FROM pm_reconcile_findings`,
      params: [],
    },
    watermarkUpsert(
      "conflicts",
      rebuiltAt,
      "SELECT COUNT(*) FROM pm_reconcile_findings",
      "SELECT COUNT(*) FROM pm_conflicts_projection",
    ),
  ];
}

function readWatermarkSync(db: SqlDb, name: ProjectionName): RebuildSummary {
  const [row] = db.all<WatermarkRow>(WATERMARK_SQL, [name]);
  if (!row) throw new Error(`watermark missing immediately after rebuilding ${name} projection`);
  return {
    projection: name,
    rebuiltAt: row.rebuilt_at,
    sourceRowCount: row.source_row_count,
    projectedRowCount: row.projected_row_count,
  };
}

async function readWatermark(db: ProjectionReaderDb, name: ProjectionName): Promise<ProjectionFreshness | null> {
  const [row] = await db.all<WatermarkRow>(WATERMARK_SQL, [name]);
  if (!row) return null;
  return {
    rebuiltAt: row.rebuilt_at,
    sourceRowCount: row.source_row_count,
    projectedRowCount: row.projected_row_count,
  };
}

function runStatementsSync(db: SqlDb, name: ProjectionName, statements: readonly SqlStatement[]): RebuildSummary {
  return db.transaction(() => {
    for (const stmt of statements) db.run(stmt.sql, stmt.params);
    return readWatermarkSync(db, name);
  });
}

async function runStatementsAsync(
  db: AsyncAtomicSqlDb,
  name: ProjectionName,
  statements: readonly SqlStatement[],
): Promise<RebuildSummary> {
  await db.batch(statements);
  const freshness = await readWatermark(db, name);
  if (!freshness) throw new Error(`watermark missing immediately after rebuilding ${name} projection`);
  return { projection: name, ...freshness };
}

export function rebuildSessionsProjection(
  db: SqlDb,
  now: () => string = () => new Date().toISOString(),
): RebuildSummary {
  return runStatementsSync(db, "sessions", sessionsRebuildStatements(now()));
}

export function rebuildDiscussProjection(
  db: SqlDb,
  now: () => string = () => new Date().toISOString(),
): RebuildSummary {
  return runStatementsSync(db, "discuss", discussRebuildStatements(now()));
}

export function rebuildConflictsProjection(
  db: SqlDb,
  now: () => string = () => new Date().toISOString(),
): RebuildSummary {
  return runStatementsSync(db, "conflicts", conflictsRebuildStatements(now()));
}

export function rebuildHeavySurfaceProjections(
  db: SqlDb,
  now: () => string = () => new Date().toISOString(),
): { sessions: RebuildSummary; discuss: RebuildSummary; conflicts: RebuildSummary } {
  const stamp = now();
  const fixedNow = () => stamp;
  return db.transaction(() => ({
    sessions: rebuildSessionsProjection(db, fixedNow),
    discuss: rebuildDiscussProjection(db, fixedNow),
    conflicts: rebuildConflictsProjection(db, fixedNow),
  }));
}

export async function rebuildSessionsProjectionAsync(
  db: AsyncAtomicSqlDb,
  now: () => string = () => new Date().toISOString(),
): Promise<RebuildSummary> {
  return runStatementsAsync(db, "sessions", sessionsRebuildStatements(now()));
}

export async function rebuildDiscussProjectionAsync(
  db: AsyncAtomicSqlDb,
  now: () => string = () => new Date().toISOString(),
): Promise<RebuildSummary> {
  return runStatementsAsync(db, "discuss", discussRebuildStatements(now()));
}

export async function rebuildConflictsProjectionAsync(
  db: AsyncAtomicSqlDb,
  now: () => string = () => new Date().toISOString(),
): Promise<RebuildSummary> {
  return runStatementsAsync(db, "conflicts", conflictsRebuildStatements(now()));
}

/** Clamp caller-provided page sizes into [1, HEAVY_MAX_LIMIT] with default HEAVY_DEFAULT_LIMIT. */
export function clampProjectionLimit(raw: string | null): number {
  if (raw === null || raw.trim() === "") return HEAVY_DEFAULT_LIMIT;
  const n = Number(raw);
  if (!Number.isFinite(n) || n < 1) return HEAVY_DEFAULT_LIMIT;
  return Math.min(Math.floor(n), HEAVY_MAX_LIMIT);
}

export function clampProjectionOffset(raw: string | null): number {
  if (raw === null || raw.trim() === "") return 0;
  const n = Number(raw);
  if (!Number.isFinite(n) || n < 0) return 0;
  return Math.floor(n);
}

function unbuiltResponse(name: ProjectionName) {
  return {
    status: 503,
    body: {
      error: `${name} projection is not rebuilt`,
      freshness: { rebuiltAt: null, sourceRowCount: null, projectedRowCount: null },
    },
  };
}

function parseDetailJson(raw: string): unknown {
  try {
    return JSON.parse(raw);
  } catch {
    return { raw };
  }
}

export async function sessionsProjectionJson(
  db: ProjectionReaderDb,
  params: URLSearchParams,
  now: () => string,
): Promise<{ status: number; body: unknown }> {
  const freshness = await readWatermark(db, "sessions");
  if (!freshness) return unbuiltResponse("sessions");

  const clauses: string[] = [];
  const bindings: AsyncSqlValue[] = [];
  const state = params.get("state")?.trim();
  const ref = params.get("ref")?.trim();
  const sessionId = params.get("session_id")?.trim();
  if (state) {
    clauses.push("state = ?");
    bindings.push(state);
  }
  if (ref) {
    clauses.push("ref = ?");
    bindings.push(ref);
  }
  if (sessionId) {
    clauses.push("session_id = ?");
    bindings.push(sessionId);
  }
  const where = clauses.length > 0 ? `WHERE ${clauses.join(" AND ")}` : "";
  const limit = clampProjectionLimit(params.get("limit"));
  const offset = clampProjectionOffset(params.get("offset"));

  const [countRows, items] = await Promise.all([
    db.all<{ n: number }>(`SELECT COUNT(*) AS n FROM pm_sessions_projection ${where}`, bindings),
    db.all<SessionProjectionRow>(
      `SELECT session_id AS sessionId, ref, board_id AS boardId, title, state, status, lane,
              queue_id AS queueId, url, recorded_at AS recordedAt
       FROM pm_sessions_projection
       ${where}
       ORDER BY recorded_at DESC, session_id ASC, ref ASC
       LIMIT ? OFFSET ?`,
      [...bindings, limit, offset],
    ),
  ]);

  return {
    status: 200,
    body: {
      generatedAt: now(),
      source: "pm_sessions_projection",
      freshness,
      total: countRows[0]?.n ?? 0,
      limit,
      offset,
      items,
    },
  };
}

export async function discussProjectionJson(
  db: ProjectionReaderDb,
  ref: string,
  params: URLSearchParams,
  now: () => string,
): Promise<{ status: number; body: unknown }> {
  const freshness = await readWatermark(db, "discuss");
  if (!freshness) return unbuiltResponse("discuss");

  const trimmedRef = ref.trim();
  if (!trimmedRef) {
    return { status: 400, body: { error: "ref: an item ref is required" } };
  }
  const limit = clampProjectionLimit(params.get("limit"));
  const offset = clampProjectionOffset(params.get("offset"));

  const [countRows, rawRows] = await Promise.all([
    db.all<{ n: number }>("SELECT COUNT(*) AS n FROM pm_discuss_projection WHERE ref = ?", [trimmedRef]),
    db.all<RawDiscussRow>(
      `SELECT ref, entry_id AS entryId, entry_kind AS entryKind, direction, relation,
              related_ref AS relatedRef, status, severity, summary,
              detail_json AS detailJson, recorded_at AS recordedAt
       FROM pm_discuss_projection
       WHERE ref = ?
       ORDER BY recorded_at DESC, entry_kind ASC, entry_id ASC
       LIMIT ? OFFSET ?`,
      [trimmedRef, limit, offset],
    ),
  ]);

  const total = countRows[0]?.n ?? 0;
  if (total === 0) {
    return {
      status: 404,
      body: { error: `no discuss projection entries for ref ${trimmedRef}`, ref: trimmedRef, freshness },
    };
  }
  const items: DiscussProjectionRow[] = rawRows.map(({ detailJson, ...rest }) => ({
    ...rest,
    detail: parseDetailJson(detailJson),
  }));

  return {
    status: 200,
    body: {
      generatedAt: now(),
      source: "pm_discuss_projection",
      ref: trimmedRef,
      freshness,
      total,
      limit,
      offset,
      items,
    },
  };
}

export async function conflictsProjectionJson(
  db: ProjectionReaderDb,
  params: URLSearchParams,
  now: () => string,
): Promise<{ status: number; body: unknown }> {
  const freshness = await readWatermark(db, "conflicts");
  if (!freshness) return unbuiltResponse("conflicts");

  const statusParam = params.get("status")?.trim();
  if (statusParam && statusParam !== "open" && statusParam !== "resolved") {
    return { status: 400, body: { error: "status must be 'open' or 'resolved'" } };
  }
  const ref = params.get("ref")?.trim();

  const clauses: string[] = [];
  const bindings: AsyncSqlValue[] = [];
  if (statusParam) {
    clauses.push("status = ?");
    bindings.push(statusParam);
  }
  if (ref) {
    clauses.push("subject_ref = ?");
    bindings.push(ref);
  }
  const where = clauses.length > 0 ? `WHERE ${clauses.join(" AND ")}` : "";
  const limit = clampProjectionLimit(params.get("limit"));
  const offset = clampProjectionOffset(params.get("offset"));

  const [countRows, rawRows] = await Promise.all([
    db.all<{ n: number }>(`SELECT COUNT(*) AS n FROM pm_conflicts_projection ${where}`, bindings),
    db.all<RawConflictRow>(
      `SELECT finding_id AS findingId, board_id AS boardId, kind, severity, status,
              subject_ref AS subjectRef, summary, detail_json AS detailJson,
              writer, epoch, recorded_at AS recordedAt, resolved_at AS resolvedAt
       FROM pm_conflicts_projection
       ${where}
       ORDER BY recorded_at DESC, finding_id ASC
       LIMIT ? OFFSET ?`,
      [...bindings, limit, offset],
    ),
  ]);

  const items: ConflictProjectionRow[] = rawRows.map(({ detailJson, ...rest }) => ({
    ...rest,
    detail: parseDetailJson(detailJson),
  }));

  return {
    status: 200,
    body: {
      generatedAt: now(),
      source: "pm_conflicts_projection",
      readOnly: true,
      resolutionPolicy: CONFLICTS_RESOLUTION_POLICY,
      freshness,
      total: countRows[0]?.n ?? 0,
      limit,
      offset,
      items,
    },
  };
}
