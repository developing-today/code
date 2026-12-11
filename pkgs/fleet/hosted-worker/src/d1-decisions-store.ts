// D1DecisionsStore: the D1 implementation of the decisions door's
// store seam (src/decisions-door.ts, #18224), over the QUEUE_D1
// binding's database — the same database the queue store and the
// fleet-metadata stores (src/d1-metadata-stores.ts, #15456) share,
// with the decisions door's own namespaced decisions_* tables, so
// the door adds no new binding to the deployed Worker shape: the
// slice is code plus one additive tenancy secret.
//
// Whole set records ride as JSON in record_json beside their key
// columns — the #15456 generic-metadata precedent, right for this
// slice's volume (a handful of sets, at most 64 items each) and for
// a contract whose shape is still the aggregator's to evolve. The
// door event log is its own append-only table: set.created rows are
// the one-push-per-fresh-set evidence the submit contract promises.
//
// Same construction rules as the sibling D1 stores:
//   - lazy, idempotent CREATE TABLE IF NOT EXISTS on first use;
//   - every statement parameterized (args), never interpolated;
//   - a missing decisions_sets row reads back as null — unknown set
//     is a value, not an exception.

import type { DecisionDraft, DecisionsDoorEvent, DecisionsStore, StoredDecisionSet } from "./decisions-door.ts";
import { D1DatabaseClient, type D1DatabaseLike } from "./d1-queue-store.ts";

const SETS_DDL =
  "CREATE TABLE IF NOT EXISTS decisions_sets (" +
  "set_id TEXT PRIMARY KEY, " +
  "created_at TEXT NOT NULL, " +
  "retired_at TEXT, " +
  "record_json TEXT NOT NULL)";

const EVENTS_DDL =
  "CREATE TABLE IF NOT EXISTS decisions_events (" +
  "seq INTEGER PRIMARY KEY AUTOINCREMENT, " +
  "set_id TEXT NOT NULL, " +
  "kind TEXT NOT NULL, " +
  "at TEXT NOT NULL, " +
  "record_json TEXT NOT NULL)";

// Drafts (the decisions-store migration's hosted draft home): one
// row per set, the laptop store's draft record riding verbatim as
// JSON beside its key and its updated_at stamp.
const DRAFTS_DDL =
  "CREATE TABLE IF NOT EXISTS decisions_drafts (" +
  "set_id TEXT PRIMARY KEY, " +
  "updated_at TEXT NOT NULL, " +
  "record_json TEXT NOT NULL)";

function rowString(row: Record<string, unknown>, column: string): string {
  const value = row[column];
  if (typeof value !== "string") {
    throw new Error(`decisions store: column ${column} is not a string`);
  }
  return value;
}

export class D1DecisionsStore implements DecisionsStore {
  private readonly client: D1DatabaseClient;
  private ensured: Promise<void> | null = null;

  constructor(db: D1DatabaseLike) {
    this.client = new D1DatabaseClient(db);
  }

  private ensure(): Promise<void> {
    if (!this.ensured) {
      this.ensured = (async () => {
        await this.client.execute({ sql: SETS_DDL, args: [] });
        await this.client.execute({ sql: EVENTS_DDL, args: [] });
        await this.client.execute({ sql: DRAFTS_DDL, args: [] });
      })();
    }
    return this.ensured;
  }

  async getSet(setId: string): Promise<StoredDecisionSet | null> {
    await this.ensure();
    const res = await this.client.execute({
      sql: "SELECT record_json FROM decisions_sets WHERE set_id = ?",
      args: [setId],
    });
    if (!res.rows.length) return null;
    return JSON.parse(rowString(res.rows[0]!, "record_json")) as StoredDecisionSet;
  }

  async putSet(set: StoredDecisionSet): Promise<void> {
    await this.ensure();
    await this.client.execute({
      sql:
        "INSERT INTO decisions_sets (set_id, created_at, retired_at, record_json) VALUES (?, ?, ?, ?) " +
        "ON CONFLICT(set_id) DO UPDATE SET created_at = excluded.created_at, retired_at = excluded.retired_at, record_json = excluded.record_json",
      args: [set.setId, set.createdAt, set.retiredAt ?? null, JSON.stringify(set)],
    });
  }

  async listSets(): Promise<StoredDecisionSet[]> {
    await this.ensure();
    const res = await this.client.execute({
      sql: "SELECT record_json FROM decisions_sets ORDER BY created_at, set_id",
      args: [],
    });
    return res.rows.map((r) => JSON.parse(rowString(r, "record_json")) as StoredDecisionSet);
  }

  async getDraft(setId: string): Promise<DecisionDraft | null> {
    await this.ensure();
    const res = await this.client.execute({
      sql: "SELECT record_json FROM decisions_drafts WHERE set_id = ?",
      args: [setId],
    });
    if (!res.rows.length) return null;
    return JSON.parse(rowString(res.rows[0]!, "record_json")) as DecisionDraft;
  }

  async putDraft(setId: string, draft: DecisionDraft): Promise<void> {
    await this.ensure();
    await this.client.execute({
      sql:
        "INSERT INTO decisions_drafts (set_id, updated_at, record_json) VALUES (?, ?, ?) " +
        "ON CONFLICT(set_id) DO UPDATE SET updated_at = excluded.updated_at, record_json = excluded.record_json",
      args: [setId, draft.updatedAt, JSON.stringify(draft)],
    });
  }

  async listDrafts(): Promise<{ setId: string; draft: DecisionDraft }[]> {
    await this.ensure();
    const res = await this.client.execute({
      sql: "SELECT set_id, record_json FROM decisions_drafts ORDER BY set_id",
      args: [],
    });
    return res.rows.map((r) => ({
      setId: rowString(r, "set_id"),
      draft: JSON.parse(rowString(r, "record_json")) as DecisionDraft,
    }));
  }

  async appendEvent(event: DecisionsDoorEvent): Promise<void> {
    await this.ensure();
    await this.client.execute({
      sql: "INSERT INTO decisions_events (set_id, kind, at, record_json) VALUES (?, ?, ?, ?)",
      args: [event.setId, event.kind, event.at, JSON.stringify(event.record)],
    });
  }

  async listEvents(setId?: string): Promise<DecisionsDoorEvent[]> {
    await this.ensure();
    const res = await this.client.execute({
      sql:
        setId === undefined
          ? "SELECT set_id, kind, at, record_json FROM decisions_events ORDER BY seq"
          : "SELECT set_id, kind, at, record_json FROM decisions_events WHERE set_id = ? ORDER BY seq",
      args: setId === undefined ? [] : [setId],
    });
    return res.rows.map((r) => ({
      setId: rowString(r, "set_id"),
      kind: rowString(r, "kind") as DecisionsDoorEvent["kind"],
      at: rowString(r, "at"),
      record: JSON.parse(rowString(r, "record_json")) as Record<string, unknown>,
    }));
  }
}

/** Open the D1 decisions store over a QUEUE_D1-shaped binding. */
export function openD1DecisionsStore(db: D1DatabaseLike): D1DecisionsStore {
  return new D1DecisionsStore(db);
}
