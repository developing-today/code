// The D1 home of the decisions door (#18224, a slice of the
// #14866 Cloudflare-first programme), behind the DecisionsStore
// interface in src/decisions-door.ts — no route changes;
// buildDeps resolves it whenever the Worker's QUEUE_D1 binding is
// present: the D1 database fleet-hosted is already bound to
// (fleet-queue), which also holds the queue tables, fleet_sessions
// (#12584) and the #15456 metadata/backfill tables. Why not a new
// database: the binding is already in the deployed shape, so the
// slice is code + one additive tenancy secret, with no new binding
// surgery; the decisions_ prefix keeps the namespace cleanly
// separable when a dedicated database is ever warranted.
//
// Each set row keeps the whole record as JSON beside the columns
// the store selects by (set_id, created_at, retired_at), so a
// record reads back exactly as written — the #15456 metadata-store
// pattern. Events are append-only rows in decisions_events. The
// DDL is CREATE TABLE IF NOT EXISTS, applied lazily on first use
// (the D1QueueStore posture). A row whose JSON does not decode to
// the record shape (hand-edited or foreign) fails closed rather
// than answering from data the service did not write.

import { D1DatabaseClient, type D1Client, type D1DatabaseLike } from "./d1-queue-store.ts";
import type { DecisionEvent, DecisionsStore, StoredDecisionSet } from "./decisions-door.ts";

export const DECISIONS_SETS_TABLE_DDL = `CREATE TABLE IF NOT EXISTS decisions_sets (
  set_id TEXT PRIMARY KEY,
  created_at TEXT NOT NULL,
  retired_at TEXT,
  record_json TEXT NOT NULL
)`;

export const DECISIONS_EVENTS_TABLE_DDL = `CREATE TABLE IF NOT EXISTS decisions_events (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  set_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  at TEXT NOT NULL,
  record_json TEXT NOT NULL
)`;

export const DECISIONS_EVENTS_SET_INDEX_DDL =
  "CREATE INDEX IF NOT EXISTS decisions_events_set ON decisions_events (set_id, seq)";

function fail(message: string): never {
  throw new Error(`decisions store (d1): ${message}`);
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseJsonColumn(row: Record<string, unknown>): unknown {
  const raw = row["record_json"];
  if (typeof raw !== "string") {
    fail(`column record_json is ${raw === null ? "null" : typeof raw}, expected text`);
  }
  try {
    return JSON.parse(raw);
  } catch {
    return fail("column record_json is not JSON");
  }
}

/** Decode one decisions_sets row, refusing a record shape the
 * store did not write. */
export function readDecisionSetRow(row: Record<string, unknown>): StoredDecisionSet {
  const rec = parseJsonColumn(row);
  if (
    !isObject(rec) ||
    typeof rec["setId"] !== "string" ||
    typeof rec["title"] !== "string" ||
    typeof rec["token"] !== "string" ||
    typeof rec["createdAt"] !== "string" ||
    typeof rec["source"] !== "string" ||
    !Array.isArray(rec["items"])
  ) {
    fail("record_json is not a decision set record");
  }
  return rec as unknown as StoredDecisionSet;
}

/** Decode one decisions_events row, refusing a record shape the
 * store did not write. */
export function readDecisionEventRow(row: Record<string, unknown>): DecisionEvent {
  const rec = parseJsonColumn(row);
  if (
    !isObject(rec) ||
    typeof rec["setId"] !== "string" ||
    typeof rec["kind"] !== "string" ||
    typeof rec["at"] !== "string"
  ) {
    fail("record_json is not a decision event record");
  }
  return rec as unknown as DecisionEvent;
}

/** Lazy one-time DDL for the store: the statements run in order
 * on the first call, and every later call awaits the same promise
 * (the d1-metadata-stores posture, including the retry reset on
 * failure). */
function lazySchema(client: D1Client, ddl: string[]): () => Promise<void> {
  let ready: Promise<void> | null = null;
  return () => {
    ready ??= (async () => {
      for (const sql of ddl) await client.execute({ sql, args: [] });
    })().catch((error) => {
      ready = null;
      throw error;
    });
    return ready;
  };
}

export class D1DecisionsStore implements DecisionsStore {
  private readonly ready: () => Promise<void>;

  constructor(private readonly client: D1Client) {
    this.ready = lazySchema(client, [
      DECISIONS_SETS_TABLE_DDL,
      DECISIONS_EVENTS_TABLE_DDL,
      DECISIONS_EVENTS_SET_INDEX_DDL,
    ]);
  }

  async getSet(setId: string): Promise<StoredDecisionSet | null> {
    await this.ready();
    const res = await this.client.execute({
      sql: "SELECT record_json FROM decisions_sets WHERE set_id = ?",
      args: [setId],
    });
    const row = res.rows[0];
    return row ? readDecisionSetRow(row) : null;
  }

  async putSet(set: StoredDecisionSet): Promise<void> {
    await this.ready();
    await this.client.execute({
      sql: `INSERT INTO decisions_sets (set_id, created_at, retired_at, record_json) VALUES (?, ?, ?, ?)
            ON CONFLICT (set_id) DO UPDATE SET
              created_at = excluded.created_at, retired_at = excluded.retired_at,
              record_json = excluded.record_json`,
      args: [set.setId, set.createdAt, set.retiredAt ?? null, JSON.stringify(set)],
    });
  }

  async listSets(): Promise<StoredDecisionSet[]> {
    await this.ready();
    const res = await this.client.execute({
      sql: "SELECT record_json FROM decisions_sets ORDER BY rowid",
      args: [],
    });
    return res.rows.map(readDecisionSetRow);
  }

  async appendEvent(event: DecisionEvent): Promise<void> {
    await this.ready();
    await this.client.execute({
      sql: "INSERT INTO decisions_events (set_id, kind, at, record_json) VALUES (?, ?, ?, ?)",
      args: [event.setId, event.kind, event.at, JSON.stringify(event)],
    });
  }

  async listEvents(setId: string): Promise<DecisionEvent[]> {
    await this.ready();
    const res = await this.client.execute({
      sql: "SELECT record_json FROM decisions_events WHERE set_id = ? ORDER BY seq",
      args: [setId],
    });
    return res.rows.map(readDecisionEventRow);
  }
}

/** Open the decisions store over a QUEUE_D1 binding. */
export function openD1DecisionsStore(db: D1DatabaseLike): D1DecisionsStore {
  return new D1DecisionsStore(new D1DatabaseClient(db));
}
