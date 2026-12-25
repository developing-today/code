/**
 * Oracle: CF-7 (#14947) indexed heavy-surface projections for /sessions,
 * /discuss/:ref, and read-only /conflicts. Verifies:
 *   1. Honest 503 with null freshness before the first rebuild (#14065).
 *   2. Transactional rebuild idempotency & accurate watermarks (sync + async).
 *   3. Exact filtering, ordering, pagination clamping, and total counts.
 *   4. /conflicts stays strictly read-only (POST/DELETE rejected, policy field set).
 *   5. Malformed percent-encoding on /api/discuss/:ref.json returns 400.
 *   6. Sync and async read API handlers serve byte-identical payloads.
 *   7. Query plans use indexed projection tables, never unbounded source scans.
 */
import { describe, expect, test } from "bun:test";
import { createReadApiHandler } from "../src/read-api/api.ts";
import { createAsyncReadApiHandler } from "../src/read-api/async-api.ts";
import {
  CONFLICTS_RESOLUTION_POLICY,
  HEAVY_DEFAULT_LIMIT,
  HEAVY_MAX_LIMIT,
  clampProjectionLimit,
  clampProjectionOffset,
  rebuildConflictsProjectionAsync,
  rebuildDiscussProjectionAsync,
  rebuildHeavySurfaceProjections,
  rebuildSessionsProjectionAsync,
} from "../src/read-api/heavy-projections.ts";
import type { AsyncAtomicSqlDb } from "../src/tenant-store/atomic.ts";
import type { AsyncSqlDb, AsyncSqlValue } from "../src/tenant-store/libsql-http.ts";
import { tenantStoreMigrations } from "../src/tenant-store/load.ts";
import { applyMigrations, type SqlDb } from "../src/tenant-store/migrate.ts";
import { openTenantDb } from "../src/tenant-store/sqlite.ts";

const REPO = "developing-today/code";
const T0 = "2026-12-21T10:00:00.000Z";
const T1 = "2026-12-21T10:30:00.000Z";
const T2 = "2026-12-21T11:00:00.000Z";

function seedFixtures(sql: SqlDb) {
  sql.run(
    `INSERT INTO pm_boards (board_id, org, number, node_id, url, role, parent_board_id, sibling_order, title, recorded_at)
     VALUES ('b1', 'developing-today', 1, 'PVT_1', 'https://github.com/orgs/developing-today/projects/1', 'overall', NULL, 0, 'Overall', ?)`,
    [T0],
  );
  sql.run(
    `INSERT INTO pm_snapshots (snapshot_id, board_id, generated_at, reported_total, emitted_entries, writer, epoch, audit_json, recorded_at)
     VALUES ('snap-1', 'b1', ?, 2, 2, 'hosted', 1, '{}', ?)`,
    [T0, T0],
  );
  const insertItem = (id: string, num: number, title: string, state: string, status: string, updatedAt: string) => {
    const ref = `${REPO}#${num}`;
    const url = `https://github.com/${REPO}/issues/${num}`;
    sql.run(
      `INSERT INTO pm_items (
        board_id, item_id, snapshot_id, ref, repo, number, content_kind, state, draft, title,
        url, project_url, issue_url, status, item_updated_at, item_json, recorded_at
      ) VALUES ('b1', ?, 'snap-1', ?, ?, ?, 'issue', ?, 0, ?, ?, 'https://github.com/orgs/developing-today/projects/1', ?, ?, ?, '{}', ?)`,
      [id, ref, REPO, num, state, title, url, url, status, updatedAt, T0],
    );
  };
  insertItem("PVTI_1", 101, "Alpha item", "open", "In Progress", "2026-12-21T09:00:00.000Z");
  insertItem("PVTI_2", 102, "Beta closed item", "closed", "Done", "2026-12-21T09:30:00.000Z");

  const insertMeta = (num: number, sessionId: string | null, lane: string, queueId: string, recordedAt: string) => {
    sql.run(
      `INSERT INTO pm_item_metadata (
        ref, repo, number, kind, pm_meta, provenance_session_id, provenance_lane, provenance_queue_id,
        provenance_json, metadata_json, recorded_at
      ) VALUES (?, ?, ?, 'issue', 1, ?, ?, ?, '{}', '{}', ?)`,
      [`${REPO}#${num}`, REPO, num, sessionId, lane, queueId, recordedAt],
    );
  };
  insertMeta(101, "ses_alpha", "lane-1", "q-1", "2026-12-21T10:10:00.000Z");
  insertMeta(102, "ses_beta", "lane-2", "q-2", "2026-12-21T10:20:00.000Z");
  insertMeta(103, "ses_orphan", "lane-3", "q-3", "2026-12-21T10:25:00.000Z");
  insertMeta(104, null, "lane-none", "q-4", "2026-12-21T10:26:00.000Z");

  sql.run(
    `INSERT INTO pm_links (
      link_id, source_kind, source_ref, target_kind, target_ref, target_repo, target_number,
      relation, status, since, provenance_json, recorded_at
    ) VALUES ('lnk-1', 'item', ?, 'item', ?, ?, 102, 'blocks', 'active', ?, '{}', ?)`,
    [`${REPO}#101`, `${REPO}#102`, REPO, T0, "2026-12-21T10:15:00.000Z"],
  );

  sql.run(
    `INSERT INTO pm_reconcile_findings (
      finding_id, board_id, kind, severity, subject_ref, summary, detail_json, writer, epoch, recorded_at, resolved_at
    ) VALUES ('f-1', 'b1', 'primary-parent-drift', 'error', ?, 'Primary parent mismatch', '{"expected":"100"}', 'hosted', 1, ?, NULL)`,
    [`${REPO}#101`, "2026-12-21T10:18:00.000Z"],
  );
  sql.run(
    `INSERT INTO pm_reconcile_findings (
      finding_id, board_id, kind, severity, subject_ref, summary, detail_json, writer, epoch, recorded_at, resolved_at
    ) VALUES ('f-2', 'b1', 'lease-drift', 'warning', ?, 'Old lease warning', '{"old":true}', 'laptop', 0, ?, ?)`,
    [`${REPO}#102`, "2026-12-21T09:50:00.000Z", "2026-12-21T10:05:00.000Z"],
  );
}

describe("CF-7 heavy surface projections (#14947)", () => {
  test("clamps pagination parameters cleanly", () => {
    expect(clampProjectionLimit(null)).toBe(HEAVY_DEFAULT_LIMIT);
    expect(clampProjectionLimit("")).toBe(HEAVY_DEFAULT_LIMIT);
    expect(clampProjectionLimit("0")).toBe(HEAVY_DEFAULT_LIMIT);
    expect(clampProjectionLimit("-5")).toBe(HEAVY_DEFAULT_LIMIT);
    expect(clampProjectionLimit("abc")).toBe(HEAVY_DEFAULT_LIMIT);
    expect(clampProjectionLimit("10")).toBe(10);
    expect(clampProjectionLimit("9999")).toBe(HEAVY_MAX_LIMIT);
    expect(clampProjectionOffset(null)).toBe(0);
    expect(clampProjectionOffset("-1")).toBe(0);
    expect(clampProjectionOffset("25.8")).toBe(25);
  });

  test("returns honest 503 before first rebuild, then serves parity responses after rebuild", async () => {
    const { db, sql } = openTenantDb(":memory:");
    try {
      applyMigrations(sql, await tenantStoreMigrations(), () => T0);
      seedFixtures(sql);

      const asyncDb: AsyncSqlDb = {
        all: async <T>(query: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> => sql.all<T>(query, params),
      };
      const now = () => T2;
      const syncHandler = createReadApiHandler({ db: sql, now });
      const asyncHandler = createAsyncReadApiHandler({ db: asyncDb, now });
      const handlers = [syncHandler, asyncHandler];

      // Before rebuild: honest 503 on all three surfaces
      for (const handler of handlers) {
        for (const [path, name] of [
          ["/api/sessions.json", "sessions"],
          [`/api/discuss/${encodeURIComponent(`${REPO}#101`)}.json`, "discuss"],
          ["/api/conflicts.json", "conflicts"],
        ] as const) {
          const res = await handler(new Request(`https://pm.test${path}`));
          expect(res.status).toBe(503);
          expect(await res.json()).toEqual({
            error: `${name} projection is not rebuilt`,
            freshness: { rebuiltAt: null, sourceRowCount: null, projectedRowCount: null },
          });
        }
      }

      // Rebuild synchronously and verify watermarks
      const first = rebuildHeavySurfaceProjections(sql, () => T1);
      expect(first.sessions).toEqual({
        projection: "sessions",
        rebuiltAt: T1,
        sourceRowCount: 3,
        projectedRowCount: 3,
      });
      expect(first.discuss).toEqual({
        projection: "discuss",
        rebuiltAt: T1,
        sourceRowCount: 6, // 2 items + 1 outbound link + 1 inbound link + 2 findings
        projectedRowCount: 6,
      });
      expect(first.conflicts).toEqual({
        projection: "conflicts",
        rebuiltAt: T1,
        sourceRowCount: 2,
        projectedRowCount: 2,
      });

      // Rebuilding via async atomic batches is idempotent
      const atomicDb: AsyncAtomicSqlDb = {
        all: async <T>(query: string, params: readonly AsyncSqlValue[] = []): Promise<T[]> => sql.all<T>(query, params),
        batch: async (stmts) =>
          sql.transaction(() => {
            for (const stmt of stmts) sql.run(stmt.sql, stmt.params);
          }),
      };
      expect(await rebuildSessionsProjectionAsync(atomicDb, () => T1)).toEqual(first.sessions);
      expect(await rebuildDiscussProjectionAsync(atomicDb, () => T1)).toEqual(first.discuss);
      expect(await rebuildConflictsProjectionAsync(atomicDb, () => T1)).toEqual(first.conflicts);

      // Parity check across both sync and async handlers
      const encodedRef = encodeURIComponent(`${REPO}#101`);
      for (const path of [
        "/api/sessions.json",
        "/api/sessions.json?state=open",
        "/api/sessions.json?state=unknown",
        `/api/sessions.json?ref=${encodedRef}&limit=1&offset=0`,
        `/api/discuss/${encodedRef}.json`,
        `/api/discuss/${encodedRef}.json?limit=2&offset=0`,
        `/api/discuss/${encodeURIComponent(`${REPO}#999`)}.json`,
        "/api/conflicts.json",
        "/api/conflicts.json?status=open",
        `/api/conflicts.json?status=resolved&ref=${encodeURIComponent(`${REPO}#102`)}`,
        "/api/conflicts.json?status=invalid",
      ]) {
        const sRes = await syncHandler(new Request(`https://pm.test${path}`));
        const aRes = await asyncHandler(new Request(`https://pm.test${path}`));
        expect(aRes.status).toBe(sRes.status);
        expect(await aRes.json()).toEqual(await sRes.json());
      }

      // Inspect /sessions content & filtering
      const sessionsAll = await (await asyncHandler(new Request("https://pm.test/api/sessions.json"))).json();
      expect(sessionsAll.total).toBe(3);
      expect(sessionsAll.items.map((r: { sessionId: string }) => r.sessionId)).toEqual([
        "ses_orphan",
        "ses_beta",
        "ses_alpha",
      ]);
      const sessionsOpen = await (
        await asyncHandler(new Request("https://pm.test/api/sessions.json?state=open"))
      ).json();
      expect(sessionsOpen.total).toBe(1);
      expect(sessionsOpen.items[0].ref).toBe(`${REPO}#101`);
      const sessionsUnknown = await (
        await asyncHandler(new Request("https://pm.test/api/sessions.json?state=unknown"))
      ).json();
      expect(sessionsUnknown.total).toBe(1);
      expect(sessionsUnknown.items[0].sessionId).toBe("ses_orphan");

      // Inspect /discuss/:ref content, pagination, 404, and malformed encoding
      const discuss101 = await (
        await asyncHandler(new Request(`https://pm.test/api/discuss/${encodedRef}.json`))
      ).json();
      expect(discuss101.total).toBe(3); // item + outbound link + open finding
      expect(discuss101.items.map((r: { entryId: string }) => r.entryId)).toEqual([
        "finding:f-1",
        "link:out:lnk-1",
        `item:${REPO}#101`,
      ]);
      const discussMissing = await asyncHandler(
        new Request(`https://pm.test/api/discuss/${encodeURIComponent(`${REPO}#999`)}.json`),
      );
      expect(discussMissing.status).toBe(404);
      const discussBadEnc = await asyncHandler(new Request("https://pm.test/api/discuss/%E0%A4%A.json"));
      expect(discussBadEnc.status).toBe(400);

      // Inspect read-only /conflicts contract
      const conflictsAll = await (await asyncHandler(new Request("https://pm.test/api/conflicts.json"))).json();
      expect(conflictsAll.readOnly).toBe(true);
      expect(conflictsAll.resolutionPolicy).toBe(CONFLICTS_RESOLUTION_POLICY);
      expect(conflictsAll.total).toBe(2);
      expect(conflictsAll.items[0].findingId).toBe("f-1");
      expect(conflictsAll.items[0].detail).toEqual({ expected: "100" });

      const conflictsBadStatus = await asyncHandler(new Request("https://pm.test/api/conflicts.json?status=ignored"));
      expect(conflictsBadStatus.status).toBe(400);

      // Non-GET methods rejected cleanly (read-only guarantee)
      for (const method of ["POST", "PUT", "PATCH", "DELETE"]) {
        const res = await asyncHandler(new Request("https://pm.test/api/conflicts.json", { method }));
        expect(res.status).toBe(404);
      }

      // Query-plan verification: readers hit the projection indexes
      const discussPlan = sql.all<{ detail: string }>(
        "EXPLAIN QUERY PLAN SELECT entry_id FROM pm_discuss_projection WHERE ref = ? ORDER BY recorded_at DESC, entry_kind ASC, entry_id ASC LIMIT 50",
        [`${REPO}#101`],
      );
      expect(discussPlan.some((row) => row.detail.includes("pm_discuss_projection_ref_idx"))).toBe(true);

      const conflictsPlan = sql.all<{ detail: string }>(
        "EXPLAIN QUERY PLAN SELECT finding_id FROM pm_conflicts_projection WHERE status = 'open' ORDER BY severity ASC, recorded_at DESC, finding_id ASC LIMIT 50",
      );
      expect(conflictsPlan.some((row) => row.detail.includes("pm_conflicts_projection_status_idx"))).toBe(true);

      const sessionsPlan = sql.all<{ detail: string }>(
        "EXPLAIN QUERY PLAN SELECT session_id FROM pm_sessions_projection WHERE state = 'open' ORDER BY recorded_at DESC, session_id ASC, ref ASC LIMIT 50",
      );
      expect(sessionsPlan.some((row) => row.detail.includes("pm_sessions_projection_state_idx"))).toBe(true);
    } finally {
      db.close();
    }
  });
});
