/** CF-5d events page projection reader. This is not a ledger query service:
 * copied pagination/health are source evidence, not hosted guarantees. */
interface EventsProjectionRow {
  snapshot_id: string;
  generated_at: string;
  source: string;
  events_json: string;
}

export const LATEST_EVENTS_PROJECTION_SQL = `SELECT snapshot_id, generated_at, source, events_json
  FROM pm_events_snapshots
  ORDER BY generated_at DESC, recorded_at DESC, snapshot_id DESC LIMIT 1`;

export interface EventsProjectionDb {
  all<T>(sql: string): T[] | Promise<T[]>;
}

/** Shared by sync and hosted adapters; no runtime writes. Malformed snapshots
 * fail loudly instead of appearing as an empty but healthy event history. */
export async function eventsProjectionJson(db: EventsProjectionDb, params: URLSearchParams, now: () => string) {
  if (params.size > 0) {
    return {
      status: 400,
      body: { error: "events projection serves a captured page; query parameters are not supported" },
    };
  }
  const [row] = await db.all<EventsProjectionRow>(LATEST_EVENTS_PROJECTION_SQL);
  if (!row) {
    return { status: 503, body: { error: "events projection is not loaded", freshness: { latestSnapshotAt: null } } };
  }
  const page: unknown = JSON.parse(row.events_json);
  if (
    typeof page !== "object" ||
    page === null ||
    Array.isArray(page) ||
    !Array.isArray((page as Record<string, unknown>).events)
  ) {
    throw new Error("stored events projection is not a JSON page with an events array");
  }
  return {
    status: 200,
    body: {
      generatedAt: now(),
      source: row.source,
      freshness: { latestSnapshotAt: row.generated_at, snapshotId: row.snapshot_id },
      page,
    },
  };
}
