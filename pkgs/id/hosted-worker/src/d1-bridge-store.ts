// The D1-backed hosted event-store adapter (#15538 slice 3).
//
// One tenant database per tenant: the caller passes the tenant's own
// D1 binding in, and the adapter never names another tenant's
// database. Isolation is structural — there is no tenant selector,
// no cross-tenant query, and no credential to leak or replay. The
// only bearer credential in the system is the platform's
// account-level API token held by provisioning, never on this path.
//
// It covers the append/read/head seam (append one signed event's
// exact bytes under (author, seq, id), read it back, read the
// author's chain head), the pull leg's reads (known authors, heads,
// and a bounded page of the sync set beyond per-author frontiers in
// (author, seq) order, the order the Durable Object store's pull
// serves), and fork state: a recorded fork proof keeps both signed
// headers and freezes the author's chain at the lowest proof, as the
// Durable Object store does. Waiting events are held under the same
// limits, with their missing dependencies, until each dependency is
// present. `ingestBatch` runs the native decision procedure and
// release drain over all of it, step for step with `bridge-store.ts`
// (the parity suite drives both with the same signed events). Blobs
// and export stay on the Durable Object path.
//
// Oracle: the #15538 acceptance criterion — a D1 adapter appends and
// reads an event plus chain head through an explicit per-tenant D1
// binding, using D1's asynchronous binding API, with no Turso
// credential or broad tenant-path token.

import { CONSUMER_SCHEMA } from "./log-consumers.ts";
import {
  D1_RANGE_INDEX_SCHEMA,
  EVENT_COUNT_READ,
  RANGE_TOTAL_SCHEMA,
  RANGE_TOTAL_SEED,
  EVENT_COUNT_SCHEMA,
  RANGE_REBUILD_AUTHORS,
  DEFAULT_WAITING_LIMITS,
  RANGE_BUCKET_SHIFT,
  type HeldEvent,
  type IngestOutcome,
  type PullWindow,
  type RangeBucket,
  type WaitingLimits,
} from "./bridge-store.ts";
import type { AsyncRangeIndexSource } from "./range-index.ts";
import { bytesToHex } from "./ed25519.ts";
import { decodeEvent, parseEvent, type SignedEvent } from "./event.ts";
import { assertVerifiedBridgeBatch, type VerifiedBridgeBatch } from "./bridge-auth.ts";

function sameBytes(left: Uint8Array, right: Uint8Array): boolean {
  return left.length === right.length && left.every((byte, index) => byte === right[index]);
}

function encodeWireBatch(events: Uint8Array[]): Uint8Array {
  const size = 4 + events.reduce((sum, event) => sum + 4 + event.length, 0);
  const out = new Uint8Array(size);
  const view = new DataView(out.buffer);
  view.setUint32(0, events.length);
  let at = 4;
  for (const event of events) {
    view.setUint32(at, event.length);
    at += 4;
    out.set(event, at);
    at += event.length;
  }
  return out;
}

// The small async statement surface this adapter uses. It mirrors
// the D1 binding API (`prepare`/`bind`/`run`/`all`/`first`), so a
// real Worker passes `env.TENANT_DB` straight in and tests pass an
// in-memory fake.
export interface D1BoundStatement {
  bind(...values: Array<string | number | null | Uint8Array | ArrayBuffer>): D1BoundStatement;
  run(): Promise<unknown>;
  all<T extends Record<string, unknown>>(): Promise<{ results: T[] }>;
  first<T extends Record<string, unknown>>(): Promise<T | null>;
}

export interface D1Binding {
  prepare(query: string): D1BoundStatement;
  batch<T = unknown>(statements: D1BoundStatement[]): Promise<T[]>;
}

export interface D1StoredEvent {
  author: string;
  seq: number;
  id: string;
  bytes: Uint8Array;
}

/** A session checkpoint's identity, kept beside a stored event so a
 * later checkpoint can check its predecessor (decision step 5). */
interface D1Checkpoint {
  header: Uint8Array;
  seq: string;
}

type Decision =
  | { t: "duplicate" }
  | { t: "refuse"; reason: "frozen" | "malformed"; message: string }
  | { t: "fork"; first: D1ProofEvent; second: D1ProofEvent }
  | { t: "wait"; deps: string[] }
  | { t: "park" }
  // The probe's chain head and whether anything else waits (#29880),
  // so the append need not read them again.
  | { t: "store"; chain: D1ChainHead; quiet: boolean; unforked: boolean };

/** Events of one in-order run written in one batch (#29908): about
 * eight statements each, plus a guard per author, within the hundred a
 * D1 batch here keeps to. */
const RUN_CHUNK = 10;
/** At most this many events are taken into one run (#29978), and at
 * most this many authors' chains are read for it in one query. */
const RUN_MAX = 120;
const RUN_AUTHORS_PER_QUERY = 99;

/** The append guard's CHECK refused the write (#29880). D1 names
 * the constraint in its message, possibly on the error's cause; the
 * append writes no other CHECK that can fail, so the bare failure
 * counts too. */
function isGuardRefusal(error: unknown): boolean {
  for (let e: unknown = error, depth = 0; e instanceof Error && depth < 3; e = e.cause, depth++) {
    if (e.message.includes("bridge_append_guard") || /CHECK constraint failed/i.test(e.message)) return true;
  }
  return false;
}

/** At most this many dependencies are checked inside the decision
 * probe (#29880); D1 binds at most 100 values a query and the probe
 * itself binds 13. More go through `presentIds`. */
const PROBE_DEPS = 40;

/** The two lowest distinct ids among the candidates: the fork proof. */
function twoLowest(candidates: D1ProofEvent[]): { first: D1ProofEvent; second: D1ProofEvent } {
  const byId = new Map<string, D1ProofEvent>();
  for (const c of candidates) byId.set(c.id, c);
  const sorted = [...byId.values()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  return { first: sorted[0], second: sorted[1] };
}

/** The canonical shape the Durable Object store's `canonical()`
 * returns, compared across stores and against replay. */
export interface D1CanonicalShape {
  chains: Record<string, { next_seq: number; head: string | null; frozen: boolean }>;
  applied: Record<string, string[]>;
  waiting: string[];
  proofs: string[];
}

export interface D1ChainHead {
  next_seq: number;
  head: string | null;
}

/** One author's chain head, as the pull and HELLO legs report it. */
export interface D1AuthorHead extends D1ChainHead {
  author: string;
}

/** An open fork, in the Durable Object store's report shape. */
export interface D1ConflictReport {
  id: string;
  author: string;
  seq: number;
  event_ids: [string, string];
}

/** One signed header of a fork proof pair. */
export interface D1ProofEvent {
  id: string;
  bytes: Uint8Array;
}

/** An event held until its dependencies are present. */
export interface D1WaitingEvent extends D1StoredEvent {
  /** Ids this event still waits for. */
  deps: string[];
  /** Parked events wait for a rule outside their dependencies (a
   * checkpoint predecessor that is present but not yet applied). */
  parked: boolean;
  arrivedAt: number;
  /** Monotonic arrival order within this store. */
  arrival: number;
}

export type D1HoldOutcome = "held" | "already" | "full";

/** A bounded page of stored events beyond the caller's frontiers.
 * `more` is true when at least one further event was left out. */
export interface D1EventPage {
  events: D1StoredEvent[];
  more: boolean;
}

export type D1UnsupportedStoreTraitOperation =
  | "prune_entries_tx"
  | "associate_tx"
  | "remove_tx"
  | "resolve_topics"
  | "topics";

const UNSUPPORTED_STORE_TRAIT_REASONS: Record<D1UnsupportedStoreTraitOperation, string> = {
  prune_entries_tx: "pruning is an open design question (task 10): headers or only bodies",
  associate_tx: "a topic's membership is each event's group, written by ingest",
  remove_tx: "a topic's membership is each event's group, written by ingest",
  resolve_topics: "reverse topic lookup is not needed by `TopicLogSync`",
  topics: "listing all topics is not needed by `TopicLogSync`",
};

/** A hosted adapter refusal that matches the native `TraitStoreError::Unsupported` contract. */
export class UnsupportedStoreTraitOperationError extends Error {
  readonly code = "STORE_OPERATION_UNSUPPORTED" as const;

  constructor(
    readonly operation: D1UnsupportedStoreTraitOperation,
    readonly reason: string,
  ) {
    super(`not implemented: ${reason}`);
    this.name = "UnsupportedStoreTraitOperationError";
  }
}

function blobToBytes(value: unknown): Uint8Array {
  if (value instanceof Uint8Array) return value;
  if (value instanceof ArrayBuffer) return new Uint8Array(value);
  if (Array.isArray(value)) return Uint8Array.from(value as number[]);
  throw new Error("D1 event bytes did not return bytes");
}

export const D1_BRIDGE_SCHEMA: readonly string[] = [
  `CREATE TABLE IF NOT EXISTS bridge_events (
     author TEXT NOT NULL, seq INTEGER NOT NULL, id TEXT NOT NULL,
     bytes BLOB NOT NULL,
     checkpoint_header BLOB, checkpoint_seq TEXT,
     PRIMARY KEY (author, seq))`,
  `CREATE UNIQUE INDEX IF NOT EXISTS bridge_events_by_id ON bridge_events(id)`,
  `CREATE TABLE IF NOT EXISTS bridge_topic_members (
     topic TEXT NOT NULL, author TEXT NOT NULL, seq INTEGER NOT NULL,
     PRIMARY KEY (author, seq))`,
  `CREATE INDEX IF NOT EXISTS bridge_topic_members_by_topic ON bridge_topic_members(topic, author)`,
  `CREATE TABLE IF NOT EXISTS bridge_chains (
     author TEXT PRIMARY KEY, next_seq INTEGER NOT NULL,
     head TEXT)`,
  `CREATE TABLE IF NOT EXISTS bridge_forks (
     author TEXT NOT NULL, seq INTEGER NOT NULL,
     first_id TEXT NOT NULL, second_id TEXT NOT NULL,
     PRIMARY KEY (author, seq))`,
  // A proof header carries its own author and seq, so reading it
  // back needs no event parser on this path.
  `CREATE TABLE IF NOT EXISTS bridge_proof_headers (
     id TEXT PRIMARY KEY, author TEXT NOT NULL, seq INTEGER NOT NULL,
     bytes BLOB NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS bridge_proof_headers_author_seq ON bridge_proof_headers(author, seq)`,
  `CREATE TABLE IF NOT EXISTS bridge_waiting (
     id TEXT PRIMARY KEY, author TEXT NOT NULL, seq INTEGER NOT NULL,
     bytes BLOB NOT NULL, arrived_at INTEGER NOT NULL,
     arrival INTEGER NOT NULL, parked INTEGER NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS bridge_waiting_author_seq ON bridge_waiting(author, seq)`,
  // The missing dependencies are rows, not a JSON list: an id that
  // becomes present is one DELETE, and "releasable" is a NOT EXISTS.
  `CREATE TABLE IF NOT EXISTS bridge_waiting_by_dep (
     dep TEXT NOT NULL, id TEXT NOT NULL, PRIMARY KEY (dep, id))`,
  `CREATE INDEX IF NOT EXISTS bridge_waiting_by_dep_id ON bridge_waiting_by_dep(id)`,
  // #29890: the held events that can be released (not parked, nothing
  // missing), kept by triggers so the release drain seeks the next one
  // instead of reading the whole waiting set (up to 8192 rows) on every
  // append. Seeded from the rows already held.
  `CREATE TABLE IF NOT EXISTS bridge_waiting_ready (id TEXT PRIMARY KEY, arrival INTEGER NOT NULL)`,
  `CREATE INDEX IF NOT EXISTS bridge_waiting_ready_by_arrival ON bridge_waiting_ready(arrival)`,
  `CREATE INDEX IF NOT EXISTS bridge_waiting_by_age ON bridge_waiting(arrived_at)`,
  // A REPLACE fires no delete trigger, so clear the row first.
  `CREATE TRIGGER IF NOT EXISTS bridge_ready_waiting_pre BEFORE INSERT ON bridge_waiting BEGIN
     DELETE FROM bridge_waiting_ready WHERE id = NEW.id;
   END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_ready_waiting_ins AFTER INSERT ON bridge_waiting
     WHEN NEW.parked = 0 AND NOT EXISTS (SELECT 1 FROM bridge_waiting_by_dep WHERE id = NEW.id) BEGIN
     INSERT OR REPLACE INTO bridge_waiting_ready (id, arrival) VALUES (NEW.id, NEW.arrival);
   END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_ready_waiting_del AFTER DELETE ON bridge_waiting BEGIN
     DELETE FROM bridge_waiting_ready WHERE id = OLD.id;
   END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_ready_dep_ins AFTER INSERT ON bridge_waiting_by_dep BEGIN
     DELETE FROM bridge_waiting_ready WHERE id = NEW.id;
   END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_ready_dep_del AFTER DELETE ON bridge_waiting_by_dep
     WHEN NOT EXISTS (SELECT 1 FROM bridge_waiting_by_dep WHERE id = OLD.id) BEGIN
     INSERT OR REPLACE INTO bridge_waiting_ready (id, arrival)
       SELECT id, arrival FROM bridge_waiting WHERE id = OLD.id AND parked = 0;
   END`,
  `INSERT OR IGNORE INTO bridge_waiting_ready (id, arrival)
     SELECT id, arrival FROM bridge_waiting w
      WHERE w.parked = 0 AND NOT EXISTS (SELECT 1 FROM bridge_waiting_by_dep d WHERE d.id = w.id)`,
  `CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL)`,
  // #22870 slice 1: the log's dense commit order, as in BridgeStore.
  `CREATE TABLE IF NOT EXISTS bridge_log_offsets (
     log_offset INTEGER PRIMARY KEY,
     author TEXT NOT NULL, seq INTEGER NOT NULL,
     kind TEXT NOT NULL CHECK (kind IN ('event', 'fork')),
     UNIQUE (author, seq, kind))`,
  // #29940: how many entries (stored events and fork proofs) have no
  // offset yet, kept by triggers whatever order a batch writes the
  // entry and its offset in, and seeded once from the rows. Readiness
  // reads this row; counting it afresh read every stored event, and the
  // UserDO opens a store per request, so that ran on every push and
  // poll. An entry a writer without offsets appends still counts.
  `CREATE TABLE IF NOT EXISTS bridge_unnumbered (k INTEGER PRIMARY KEY CHECK (k = 1), n INTEGER NOT NULL)`,
  `CREATE TRIGGER IF NOT EXISTS bridge_unnumbered_events_ins AFTER INSERT ON bridge_events BEGIN
     UPDATE bridge_unnumbered SET n = n + NOT EXISTS (SELECT 1 FROM bridge_log_offsets o WHERE o.author = NEW.author AND o.seq = NEW.seq AND o.kind = 'event') WHERE k = 1; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_unnumbered_events_del AFTER DELETE ON bridge_events BEGIN
     UPDATE bridge_unnumbered SET n = n - NOT EXISTS (SELECT 1 FROM bridge_log_offsets o WHERE o.author = OLD.author AND o.seq = OLD.seq AND o.kind = 'event') WHERE k = 1; END`,
  // A fork proof is written with INSERT OR REPLACE, which fires no
  // delete trigger: the replaced row's share comes off first.
  `CREATE TRIGGER IF NOT EXISTS bridge_unnumbered_forks_pre BEFORE INSERT ON bridge_forks BEGIN
     UPDATE bridge_unnumbered SET n = n - (EXISTS (SELECT 1 FROM bridge_forks f WHERE f.author = NEW.author AND f.seq = NEW.seq)
                                           AND NOT EXISTS (SELECT 1 FROM bridge_log_offsets o WHERE o.author = NEW.author AND o.seq = NEW.seq AND o.kind = 'fork')) WHERE k = 1; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_unnumbered_forks_ins AFTER INSERT ON bridge_forks BEGIN
     UPDATE bridge_unnumbered SET n = n + NOT EXISTS (SELECT 1 FROM bridge_log_offsets o WHERE o.author = NEW.author AND o.seq = NEW.seq AND o.kind = 'fork') WHERE k = 1; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_unnumbered_forks_del AFTER DELETE ON bridge_forks BEGIN
     UPDATE bridge_unnumbered SET n = n - NOT EXISTS (SELECT 1 FROM bridge_log_offsets o WHERE o.author = OLD.author AND o.seq = OLD.seq AND o.kind = 'fork') WHERE k = 1; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_unnumbered_offsets_ins AFTER INSERT ON bridge_log_offsets BEGIN
     UPDATE bridge_unnumbered SET n = n - CASE NEW.kind
       WHEN 'event' THEN EXISTS (SELECT 1 FROM bridge_events e WHERE e.author = NEW.author AND e.seq = NEW.seq)
       ELSE EXISTS (SELECT 1 FROM bridge_forks f WHERE f.author = NEW.author AND f.seq = NEW.seq) END WHERE k = 1; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_unnumbered_offsets_del AFTER DELETE ON bridge_log_offsets BEGIN
     UPDATE bridge_unnumbered SET n = n + CASE OLD.kind
       WHEN 'event' THEN EXISTS (SELECT 1 FROM bridge_events e WHERE e.author = OLD.author AND e.seq = OLD.seq)
       ELSE EXISTS (SELECT 1 FROM bridge_forks f WHERE f.author = OLD.author AND f.seq = OLD.seq) END WHERE k = 1; END`,
  // Counts the rows only when the table is new: the schema runs again
  // on every start.
  `INSERT INTO bridge_unnumbered (k, n)
     SELECT 1, (SELECT COUNT(*) FROM bridge_events e WHERE NOT EXISTS (SELECT 1 FROM bridge_log_offsets o WHERE o.author = e.author AND o.seq = e.seq AND o.kind = 'event'))
             + (SELECT COUNT(*) FROM bridge_forks f WHERE NOT EXISTS (SELECT 1 FROM bridge_log_offsets o WHERE o.author = f.author AND o.seq = f.seq AND o.kind = 'fork'))
      WHERE NOT EXISTS (SELECT 1 FROM bridge_unnumbered)`,
  // #22870 slice 2: consumer-group cursors live beside the log.
  ...CONSUMER_SCHEMA,
  // The stored-bytes meter, kept by triggers so the storage ladder
  // reads one row instead of summing every event on every write. The
  // triggers live in the database, so every writer keeps it, whatever
  // code it runs. A waiting row replaced in place (INSERT OR REPLACE)
  // subtracts the old bytes first: REPLACE fires no delete trigger.
  `CREATE TRIGGER IF NOT EXISTS bridge_bytes_events_ins AFTER INSERT ON bridge_events BEGIN
     UPDATE bridge_meta SET value = value + LENGTH(NEW.bytes) WHERE key = 'stored_bytes'; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_bytes_events_del AFTER DELETE ON bridge_events BEGIN
     UPDATE bridge_meta SET value = value - LENGTH(OLD.bytes) WHERE key = 'stored_bytes'; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_bytes_proofs_ins AFTER INSERT ON bridge_proof_headers BEGIN
     UPDATE bridge_meta SET value = value + LENGTH(NEW.bytes) WHERE key = 'stored_bytes'; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_bytes_proofs_del AFTER DELETE ON bridge_proof_headers BEGIN
     UPDATE bridge_meta SET value = value - LENGTH(OLD.bytes) WHERE key = 'stored_bytes'; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_bytes_waiting_pre BEFORE INSERT ON bridge_waiting BEGIN
     UPDATE bridge_meta SET value = value - COALESCE((SELECT LENGTH(bytes) FROM bridge_waiting WHERE id = NEW.id), 0)
      WHERE key = 'stored_bytes'; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_bytes_waiting_ins AFTER INSERT ON bridge_waiting BEGIN
     UPDATE bridge_meta SET value = value + LENGTH(NEW.bytes) WHERE key = 'stored_bytes'; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_bytes_waiting_del AFTER DELETE ON bridge_waiting BEGIN
     UPDATE bridge_meta SET value = value - LENGTH(OLD.bytes) WHERE key = 'stored_bytes'; END`,
  // Seeded once, from the rows already present, after the triggers exist.
  `INSERT INTO bridge_meta (key, value)
     SELECT 'stored_bytes',
            (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_events)
          + (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_waiting)
          + (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_proof_headers)
      WHERE NOT EXISTS (SELECT 1 FROM bridge_meta WHERE key = 'stored_bytes')`,
  // #29880: an append decided from the probe rechecks what it read
  // inside its own write, through this always-empty table: a row of 0
  // fails the CHECK and rolls the write back.
  `CREATE TABLE IF NOT EXISTS bridge_append_guard (ok INTEGER NOT NULL CONSTRAINT bridge_append_guard CHECK (ok = 1))`,
  ...EVENT_COUNT_SCHEMA,
  // #29782 slice 3: the range index over the sync set. An empty store
  // has an exact (empty) index, so it is marked ready there, with any
  // stale buckets cleared in the same transaction.
  ...D1_RANGE_INDEX_SCHEMA,
  // #31321: the whole index in one row, for an in-sync session's open.
  ...RANGE_TOTAL_SCHEMA,
  `DELETE FROM bridge_range_buckets
    WHERE NOT EXISTS (SELECT 1 FROM bridge_range_index_state WHERE k = 'ready')
      AND NOT EXISTS (SELECT 1 FROM bridge_events) AND NOT EXISTS (SELECT 1 FROM bridge_proof_headers)
      AND NOT EXISTS (SELECT 1 FROM bridge_waiting)`,
  `INSERT OR IGNORE INTO bridge_range_index_state (k)
     SELECT 'ready' WHERE NOT EXISTS (SELECT 1 FROM bridge_events) AND NOT EXISTS (SELECT 1 FROM bridge_proof_headers)
       AND NOT EXISTS (SELECT 1 FROM bridge_waiting)`,
];

/** About how many sync-set rows one range-index rebuild statement
 * recomputes (#29782 slice 3b). */
const RANGE_REBUILD_ROWS = 20_000;

/** Buckets one `bucketKeysMany` query reads: twelve bound values a
 * bucket, under D1's 100. */
// Each (group, author, bucket) is bound once in a VALUES list the three
// tables read through (#30012), within D1's 100 bound values.
const BUCKETS_PER_QUERY = 33;

/** One entry of the log's commit order (#22870). */
export interface D1LogOffset {
  offset: number;
  author: string;
  seq: number;
  kind: "event" | "fork";
}

/** The columns `logOffsetsReady` reads from the kept count (#29940). */
const KEPT_READINESS = `(SELECT n FROM bridge_unnumbered WHERE k = 1) AS unnumbered,
  (SELECT value FROM bridge_meta WHERE key = 'log_offset_backfill_end') AS reserved_end,
  EXISTS (SELECT 1 FROM bridge_log_offsets
           WHERE log_offset = (SELECT value FROM bridge_meta WHERE key = 'log_offset_backfill_end')) AS end_taken`;

/** Entries the backfill numbers per ingest batch. */
export const D1_LOG_OFFSET_BACKFILL_PAGE = 256;

// Number up to ? entries without an offset, in (author, seq) order,
// into the reserved range 1..end. The next reserved offset is derived
// from the rows (offsets inside the range are taken contiguously from
// 1), so concurrent writers never need a shared cursor: each batch is
// one D1 transaction and reads the state the previous one left.
const RESERVED_COUNT = `(SELECT COUNT(*) FROM bridge_log_offsets
   WHERE log_offset <= (SELECT value FROM bridge_meta WHERE key = 'log_offset_backfill_end'))`;
const numberReserved = (table: "bridge_events" | "bridge_forks", kind: "event" | "fork") => `
  INSERT OR IGNORE INTO bridge_log_offsets (log_offset, author, seq, kind)
  SELECT n, author, seq, '${kind}' FROM (
    SELECT ${RESERVED_COUNT} + ROW_NUMBER() OVER (ORDER BY t.author, t.seq) AS n, t.author, t.seq
      FROM ${table} t
     WHERE NOT EXISTS (SELECT 1 FROM bridge_log_offsets o
                        WHERE o.author = t.author AND o.seq = t.seq AND o.kind = '${kind}')
     ORDER BY t.author, t.seq LIMIT ?)
  WHERE n <= (SELECT value FROM bridge_meta WHERE key = 'log_offset_backfill_end')`;
// Once the reserved range is full, an entry still without an offset
// (one a writer without offsets appended) takes the next live ones.
const numberStragglers = (table: "bridge_events" | "bridge_forks", kind: "event" | "fork") => `
  INSERT OR IGNORE INTO bridge_log_offsets (log_offset, author, seq, kind)
  SELECT (SELECT value FROM bridge_meta WHERE key = 'log_offset')
         + ROW_NUMBER() OVER (ORDER BY t.author, t.seq), t.author, t.seq, '${kind}'
    FROM ${table} t
   WHERE ${RESERVED_COUNT} >= (SELECT value FROM bridge_meta WHERE key = 'log_offset_backfill_end')
     AND NOT EXISTS (SELECT 1 FROM bridge_log_offsets o
                      WHERE o.author = t.author AND o.seq = t.seq AND o.kind = '${kind}')
   ORDER BY t.author, t.seq LIMIT ?`;
const RAISE_HEAD = `UPDATE bridge_meta
   SET value = MAX(value, (SELECT COALESCE(MAX(log_offset), 0) FROM bridge_log_offsets))
 WHERE key = 'log_offset'`;

// The sync set for one author beyond a frontier: stored events, fork
// proof headers and waiting events, keyed once by id. The author and
// frontier are the numbered parameters `?a` and `?f`, which all three
// tables reuse (#30045).
function syncFrom(a: number, f: number): string {
  return `
  SELECT seq, id, bytes FROM bridge_events WHERE author = ?${a} AND seq >= ?${f}
  UNION ALL
  SELECT seq, id, bytes FROM bridge_proof_headers
   WHERE author = ?${a} AND seq >= ?${f} AND id NOT IN (SELECT id FROM bridge_events)
  UNION ALL
  SELECT seq, id, bytes FROM bridge_waiting
   WHERE author = ?${a} AND seq >= ?${f}
     AND id NOT IN (SELECT id FROM bridge_events)
     AND id NOT IN (SELECT id FROM bridge_proof_headers)
  ORDER BY seq, id`;
}

/** Authors one page query reads: the page limit is bound once as
 * `?1`, and each author binds only its author and frontier, under
 * D1's 100 bound parameters (#30045; 12 when every table bound them). */
export const SYNC_AUTHORS_PER_QUERY = 49;

/** Every author the log knows, sorted. See knownAuthors. */
const KNOWN_AUTHORS =
  "SELECT author FROM bridge_chains UNION SELECT author FROM bridge_proof_headers UNION SELECT author FROM bridge_waiting ORDER BY author";

/** Bindings whose schema this isolate has already ensured. */
const schemaEnsured = new WeakMap<D1Binding, Promise<void>>();

/** Whether any author sorted after `after` holds an entry at or
 * beyond the caller's frontier for it. */
function anyBeyond(tops: ReadonlyMap<string, number>, positions: ReadonlyMap<string, number>, after: string): boolean {
  for (const [author, top] of tops) {
    if (author <= after) continue;
    if (top >= Math.max(0, positions.get(author) ?? 0)) return true;
  }
  return false;
}

/** Ids one `heldIds` query checks. D1 allows at most 100 bound
 * parameters a query; each id is bound once, as a numbered parameter
 * every table's list reuses (#29915), where binding it once a table
 * held a query to 33. */
export const HELD_IDS_PER_QUERY = 99;

/** `?1, ?2, ... ?n`: numbered parameters a query can name again. */
function numberedMarks(n: number): string {
  return Array.from({ length: n }, (_, i) => `?${i + 1}`).join(", ");
}

export class D1BridgeStore {
  private offsetsBackfilled = false;

  constructor(
    private readonly db: D1Binding,
    private readonly limits: WaitingLimits = DEFAULT_WAITING_LIMITS,
  ) {
    if (!db || typeof db.prepare !== "function") {
      throw new Error("D1BridgeStore requires a per-tenant D1 binding");
    }
  }

  async ensureSchema(): Promise<void> {
    await this.db.batch(D1_BRIDGE_SCHEMA.map((statement) => this.db.prepare(statement)));
    schemaEnsured.set(this.db, Promise.resolve());
  }

  /** Create any table added since this tenant's database was first
   * set up (the commit-order and consumer tables of #22870 arrived
   * after the first rehomes), once per binding per isolate. Every
   * method that touches those tables awaits it, because the UserDO
   * opens the store per request without calling `ensureSchema`. */
  ensureSchemaOnce(): Promise<void> {
    let ready = schemaEnsured.get(this.db);
    if (ready === undefined) {
      ready = this.db.batch(D1_BRIDGE_SCHEMA.map((statement) => this.db.prepare(statement))).then(() => undefined);
      ready.catch(() => schemaEnsured.delete(this.db));
      schemaEnsured.set(this.db, ready);
    }
    return ready;
  }

  // ----- commit order (#22870) -------------------------------------

  /** Whether every entry has its offset; readers wait until it is. */
  async logOffsetsReady(): Promise<boolean> {
    await this.ensureSchemaOnce();
    if (this.offsetsBackfilled) return true;
    // The kept count of entries without an offset, and whether the
    // reservation's last offset is taken (#29940): the reserved range
    // fills contiguously from 1, so its last offset stands for all of
    // it. One row read each, where the check below reads every entry.
    const kept = await this.db
      .prepare(`SELECT ${KEPT_READINESS}`)
      .bind()
      .first<{ unnumbered: unknown; reserved_end: unknown; end_taken: unknown }>();
    if (kept !== null && kept.unnumbered !== null && kept.unnumbered !== undefined) {
      return this.keptReady(kept);
    }
    const row = await this.db
      .prepare(
        `SELECT (SELECT value FROM bridge_meta WHERE key = 'log_offset_backfill_end') AS reserved_end,
                ${RESERVED_COUNT} AS reserved_taken,
                (SELECT COUNT(*) FROM bridge_events e WHERE NOT EXISTS (SELECT 1 FROM bridge_log_offsets o
                   WHERE o.author = e.author AND o.seq = e.seq AND o.kind = 'event'))
              + (SELECT COUNT(*) FROM bridge_forks f WHERE NOT EXISTS (SELECT 1 FROM bridge_log_offsets o
                   WHERE o.author = f.author AND o.seq = f.seq AND o.kind = 'fork')) AS missing`,
      )
      .bind()
      .first<{ reserved_end: unknown; reserved_taken: unknown; missing: unknown }>();
    if (row === null || row.reserved_end === null || row.reserved_end === undefined) return false;
    this.offsetsBackfilled = Number(row.missing) === 0 && Number(row.reserved_taken) >= Number(row.reserved_end);
    return this.offsetsBackfilled;
  }

  /** Readiness from the kept count (#29940), recorded when it holds.
   * False also when the count is missing; the caller then checks the
   * full way. */
  private keptReady(kept: { unnumbered: unknown; reserved_end: unknown; end_taken: unknown }): boolean {
    if (kept.unnumbered === null || kept.unnumbered === undefined) return false;
    if (kept.reserved_end === null || kept.reserved_end === undefined) return false;
    this.offsetsBackfilled =
      Number(kept.unnumbered) === 0 && (Number(kept.reserved_end) === 0 || Number(kept.end_taken) !== 0);
    return this.offsetsBackfilled;
  }

  /** The highest offset taken so far (0 for an empty log). */
  async logHead(): Promise<number> {
    await this.ensureSchemaOnce();
    const row = await this.db
      .prepare("SELECT value FROM bridge_meta WHERE key = 'log_offset'")
      .bind()
      .first<{ value: unknown }>();
    return row === null ? 0 : Number(row.value);
  }

  /** Commit-order entries after `after`, oldest first. */
  async logOffsetsAfter(after: number, limit = 500): Promise<D1LogOffset[]> {
    await this.ensureSchemaOnce();
    const rows = await this.db
      .prepare(
        "SELECT log_offset, author, seq, kind FROM bridge_log_offsets WHERE log_offset > ? ORDER BY log_offset LIMIT ?",
      )
      .bind(after, limit)
      .all<{ log_offset: unknown; author: unknown; seq: unknown; kind: unknown }>();
    return rows.results.map((r) => ({
      offset: Number(r.log_offset),
      author: String(r.author),
      seq: Number(r.seq),
      kind: r.kind === "fork" ? "fork" : "event",
    }));
  }

  /** Reserve 1..N for the N entries already in the log (once), then
   * number one page of entries without an offset: reserved ones first,
   * by (author, seq) with events before forks, then any left over from
   * a writer without offsets. One D1 transaction. */
  async backfillLogOffsets(limit = D1_LOG_OFFSET_BACKFILL_PAGE): Promise<boolean> {
    await this.ensureSchemaOnce();
    await this.db.batch([
      this.db.prepare(
        `INSERT OR IGNORE INTO bridge_meta (key, value)
           SELECT 'log_offset_backfill_end', (SELECT COUNT(*) FROM bridge_events) + (SELECT COUNT(*) FROM bridge_forks)`,
      ),
      this.db.prepare(
        `INSERT OR IGNORE INTO bridge_meta (key, value)
           SELECT 'log_offset', value FROM bridge_meta WHERE key = 'log_offset_backfill_end'`,
      ),
      this.db.prepare(numberReserved("bridge_events", "event")).bind(limit),
      this.db.prepare(numberReserved("bridge_forks", "fork")).bind(limit),
      this.db.prepare(numberStragglers("bridge_events", "event")).bind(limit),
      this.db.prepare(RAISE_HEAD),
      this.db.prepare(numberStragglers("bridge_forks", "fork")).bind(limit),
      this.db.prepare(RAISE_HEAD),
    ]);
    return this.logOffsetsReady();
  }

  /** Take over another store's commit order wholesale: the D1 rehome
   * (#15538) replays a Durable Object log in its own order, then calls
   * this so every offset a reader already holds keeps its meaning. The
   * rows must describe exactly this store's entries (the rehome has
   * verified the logs match). Idempotent: a second call rewrites the
   * same rows. */
  async replaceLogOffsets(rows: readonly D1LogOffset[], head: number, reservedEnd: number): Promise<void> {
    await this.ensureSchemaOnce();
    this.offsetsBackfilled = false;
    await this.db.batch([
      this.db.prepare("DELETE FROM bridge_log_offsets"),
      this.db.prepare("INSERT OR REPLACE INTO bridge_meta (key, value) VALUES ('log_offset', ?)").bind(head),
      this.db
        .prepare("INSERT OR REPLACE INTO bridge_meta (key, value) VALUES ('log_offset_backfill_end', ?)")
        .bind(reservedEnd),
    ]);
    // D1 binds at most 100 parameters per statement: 25 rows of 4.
    const perStatement = 25;
    const statementsPerBatch = 20;
    const statements: D1BoundStatement[] = [];
    for (let i = 0; i < rows.length; i += perStatement) {
      const chunk = rows.slice(i, i + perStatement);
      statements.push(
        this.db
          .prepare(
            `INSERT INTO bridge_log_offsets (log_offset, author, seq, kind) VALUES ${chunk.map(() => "(?, ?, ?, ?)").join(", ")}`,
          )
          .bind(...chunk.flatMap((r) => [r.offset, r.author, r.seq, r.kind])),
      );
    }
    for (let i = 0; i < statements.length; i += statementsPerBatch) {
      await this.db.batch(statements.slice(i, i + statementsPerBatch));
    }
  }

  /** Take over consumer-group cursors from the store this log was
   * rehomed from. Leases are not carried: a member re-polls. */
  async importConsumerGroups(rows: readonly { group: string; committed: number }[], nowMs: number): Promise<void> {
    await this.ensureSchemaOnce();
    if (rows.length === 0) return;
    await this.db.batch(
      rows.map((r) =>
        this.db
          .prepare(
            `INSERT INTO bridge_consumer_groups (group_id, committed, created_ms, updated_ms) VALUES (?, ?, ?, ?)
             ON CONFLICT(group_id) DO UPDATE SET committed = excluded.committed, lease_id = NULL,
               lease_holder = NULL, lease_until = NULL, lease_from = NULL, lease_to = NULL,
               updated_ms = excluded.updated_ms`,
          )
          .bind(r.group, r.committed, nowMs, nowMs),
      ),
    );
  }

  /** The two statements that give one entry the next offset, once. */
  private assignLogOffset(author: string, seq: number, kind: "event" | "fork"): D1BoundStatement[] {
    return [
      this.db
        .prepare(
          `UPDATE bridge_meta SET value = value + 1
            WHERE key = 'log_offset'
              AND NOT EXISTS (SELECT 1 FROM bridge_log_offsets WHERE author = ? AND seq = ? AND kind = ?)`,
        )
        .bind(author, seq, kind),
      this.db
        .prepare(
          `INSERT OR IGNORE INTO bridge_log_offsets (log_offset, author, seq, kind)
             SELECT value, ?, ?, ? FROM bridge_meta WHERE key = 'log_offset'`,
        )
        .bind(author, seq, kind),
    ];
  }

  /** The hosted boundary uses the same explicit unsupported result as native traits. These
   * methods let callers handle that result uniformly without checking whether storage is hosted. */
  async pruneEntriesTx(_author: string, _until: number): Promise<never> {
    return this.unsupportedTrait("prune_entries_tx");
  }

  async associateTx(_topic: Uint8Array, _author: string): Promise<never> {
    return this.unsupportedTrait("associate_tx");
  }

  async removeTx(_topic: Uint8Array, _author: string): Promise<never> {
    return this.unsupportedTrait("remove_tx");
  }

  async resolveTopics(_author: string): Promise<never> {
    return this.unsupportedTrait("resolve_topics");
  }

  async topics(): Promise<never> {
    return this.unsupportedTrait("topics");
  }

  private unsupportedTrait(operation: D1UnsupportedStoreTraitOperation): never {
    throw new UnsupportedStoreTraitOperationError(operation, UNSUPPORTED_STORE_TRAIT_REASONS[operation]);
  }

  /** Append one signed event's exact bytes. The sequence must extend
   * the author's stored prefix; anything else is a verification
   * refusal, never a silent overwrite. */
  async appendEvent(
    event: D1StoredEvent,
    checkpoint: D1Checkpoint | null = null,
    topic: Uint8Array | null = null,
  ): Promise<D1ChainHead> {
    await this.ensureSchemaOnce();
    if (!event.author || !event.id || !Number.isSafeInteger(event.seq) || event.seq < 0) {
      throw new Error("malformed event: author, seq and id are required");
    }
    if (!(event.bytes instanceof Uint8Array) || event.bytes.length === 0) {
      throw new Error("malformed event: bytes are required");
    }
    // The author's lowest fork proof and chain head in one read
    // (#29755): D1 runs a database's queries one at a time.
    const { proof, head } = await this.appendState(event.author);
    if (proof !== null && event.seq >= proof.seq) {
      throw new Error(`frozen: author ${event.author} is frozen at sequence ${proof.seq}`);
    }
    if (event.seq !== head.next_seq) {
      throw new Error(`sequence_gap: author ${event.author} is at ${head.next_seq}, append names ${event.seq}`);
    }
    const next: D1ChainHead = { next_seq: event.seq + 1, head: event.id };
    await this.db.batch(this.appendStatements(event, checkpoint, topic, next));
    return next;
  }

  /** Append an event whose decision probe read its chain at `chain`
   * (#29880), without reading it again: the write itself checks that
   * the chain still ends there, unfrozen, and, when `quiet`, that
   * nothing else waits, so the caller may skip the release drain.
   * Returns null when the write found the store moved on and wrote
   * nothing; the caller then appends the plain way. */
  private async appendDecided(
    event: D1StoredEvent,
    checkpoint: D1Checkpoint | null,
    topic: Uint8Array | null,
    chain: D1ChainHead,
    quiet: boolean,
  ): Promise<D1ChainHead | null> {
    if (event.seq !== chain.next_seq) return null;
    const next: D1ChainHead = { next_seq: event.seq + 1, head: event.id };
    try {
      await this.db.batch([
        this.db
          .prepare(
            `INSERT INTO bridge_append_guard (ok)
               SELECT COALESCE((SELECT next_seq FROM bridge_chains WHERE author = ?1), 0) = ?2
                  AND NOT EXISTS (SELECT 1 FROM bridge_forks WHERE author = ?1 AND seq <= ?2)
                  AND (?3 = 0 OR NOT EXISTS (SELECT 1 FROM bridge_waiting WHERE id != ?4))`,
          )
          .bind(event.author, event.seq, quiet ? 1 : 0, event.id),
        this.db.prepare("DELETE FROM bridge_append_guard").bind(),
        ...this.appendStatements(event, checkpoint, topic, next),
      ]);
    } catch (error) {
      if (isGuardRefusal(error)) return null;
      throw error;
    }
    return next;
  }

  private appendStatements(
    event: D1StoredEvent,
    checkpoint: D1Checkpoint | null,
    topic: Uint8Array | null,
    next: D1ChainHead,
  ): D1BoundStatement[] {
    return [
      this.db
        .prepare(
          "INSERT INTO bridge_events (author, seq, id, bytes, checkpoint_header, checkpoint_seq) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(event.author, event.seq, event.id, event.bytes, checkpoint?.header ?? null, checkpoint?.seq ?? null),
      this.db
        .prepare("INSERT OR REPLACE INTO bridge_chains (author, next_seq, head) VALUES (?, ?, ?)")
        .bind(event.author, next.next_seq, next.head),
      ...(topic === null
        ? []
        : [
            this.db
              .prepare("INSERT INTO bridge_topic_members (topic, author, seq) VALUES (?, ?, ?)")
              .bind(bytesToHex(topic), event.author, event.seq),
          ]),
      // An applied event is no longer waiting, and is no longer
      // anyone's missing dependency.
      ...this.leaveWaiting(event.id),
      ...this.markPresent(event.id),
      ...this.assignLogOffset(event.author, event.seq, "event"),
    ];
  }

  async storedEvent(author: string, seq: number): Promise<D1StoredEvent | null> {
    const row = await this.db
      .prepare("SELECT id, bytes FROM bridge_events WHERE author = ? AND seq = ?")
      .bind(author, seq)
      .first<{ id: unknown; bytes: unknown }>();
    if (row === null) return null;
    return { author, seq, id: String(row.id), bytes: blobToBytes(row.bytes) };
  }

  /** The stored events numbered `from`..`to` in the log, by offset,
   * in one query (#29679): a consumer poll leases a dense offset range,
   * so its bytes come back in one D1 round trip, not one per entry. */
  async eventsInOffsetRange(from: number, to: number): Promise<Map<number, { id: string; bytes: Uint8Array }>> {
    await this.ensureSchemaOnce();
    const { results } = await this.db
      .prepare(
        `SELECT o.log_offset, e.id, e.bytes FROM bridge_log_offsets o
           JOIN bridge_events e ON e.author = o.author AND e.seq = o.seq
          WHERE o.kind = 'event' AND o.log_offset BETWEEN ? AND ?`,
      )
      .bind(from, to)
      .all<{ log_offset: unknown; id: unknown; bytes: unknown }>();
    const out = new Map<number, { id: string; bytes: Uint8Array }>();
    for (const r of results) out.set(Number(r.log_offset), { id: String(r.id), bytes: blobToBytes(r.bytes) });
    return out;
  }

  /** Every stored chain event with its exact signed bytes, in
   * (author, seq) order — `BridgeStore.appliedEvents`, the event
   * source of a two-source export once the log is D1-resident. */
  async appliedEvents(): Promise<D1StoredEvent[]> {
    const { results } = await this.db
      .prepare("SELECT author, seq, id, bytes FROM bridge_events ORDER BY author, seq")
      .bind()
      .all<{ author: unknown; seq: unknown; id: unknown; bytes: unknown }>();
    return results.map((r) => ({
      author: String(r.author),
      seq: Number(r.seq),
      id: String(r.id),
      bytes: blobToBytes(r.bytes),
    }));
  }

  /** Applied events after `cursor` in `(author, seq)` order, at most
   * `limit`, for a paged export (#29830), and how many there are. */
  async appliedEventsAfter(cursor: { author: string; seq: number } | null, limit: number): Promise<D1StoredEvent[]> {
    const statement =
      cursor === null
        ? this.db.prepare("SELECT author, seq, id, bytes FROM bridge_events ORDER BY author, seq LIMIT ?").bind(limit)
        : this.db
            .prepare(
              "SELECT author, seq, id, bytes FROM bridge_events WHERE author > ? OR (author = ? AND seq > ?) ORDER BY author, seq LIMIT ?",
            )
            .bind(cursor.author, cursor.author, cursor.seq, limit);
    const { results } = await statement.all<{ author: unknown; seq: unknown; id: unknown; bytes: unknown }>();
    return results.map((r) => ({
      author: String(r.author),
      seq: Number(r.seq),
      id: String(r.id),
      bytes: blobToBytes(r.bytes),
    }));
  }

  /** Stored events, from the trigger-kept count (#29927). */
  async appliedCount(): Promise<number> {
    await this.ensureSchemaOnce();
    const row = await this.db.prepare(EVENT_COUNT_READ).bind().first<{ n: unknown }>();
    return Number(row?.n ?? 0);
  }

  /** Authors with an applied event in the topic, matching the native
   * `TopicStore::resolve` contract. Stored events at or past the first
   * fork are deliberately excluded by the applied chain head. */
  async authorsIn(topic: Uint8Array): Promise<string[]> {
    if (!(topic instanceof Uint8Array) || topic.length !== 32) {
      throw new Error("topic must be a 32-byte hash");
    }
    const { results } = await this.db
      .prepare(
        `SELECT DISTINCT members.author
           FROM bridge_topic_members AS members
           JOIN bridge_chains AS chains ON chains.author = members.author
          WHERE members.topic = ? AND members.seq < chains.next_seq
          ORDER BY members.author`,
      )
      .bind(bytesToHex(topic))
      .all<{ author: unknown }>();
    return results.map((row) => String(row.author));
  }

  /** Bytes this store holds, for the tenant D1 plane of the budget
   * ladder (#15538) — `BridgeStore.storedBytes`, measured the same
   * way: the signed bytes of stored, waiting and proof-header events. */
  async storedBytes(): Promise<number> {
    await this.ensureSchemaOnce();
    const meter = await this.db
      .prepare("SELECT value FROM bridge_meta WHERE key = 'stored_bytes'")
      .bind()
      .first<{ value: unknown }>();
    if (meter !== null) return Number(meter.value);
    return this.sumStoredBytes();
  }

  /** The stored-bytes meter recomputed from every row: the check the
   * trigger-kept meter must always agree with. */
  async sumStoredBytes(): Promise<number> {
    const row = await this.db
      .prepare(
        `SELECT
         (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_events) AS events,
         (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_waiting) AS waiting,
         (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_proof_headers) AS proofs`,
      )
      .bind()
      .first<{ events: unknown; waiting: unknown; proofs: unknown }>();
    return row === null ? 0 : Number(row.events) + Number(row.waiting) + Number(row.proofs);
  }

  /** Events in the waiting pool (delivery pending), as
   * `BridgeStore.waitingCount` counts them for the custody surface. */
  async waitingCount(): Promise<number> {
    const row = await this.db.prepare("SELECT COUNT(*) AS n FROM bridge_waiting").bind().first<{ n: unknown }>();
    return row === null ? 0 : Number(row.n);
  }

  /** Every author this store holds a chain or an event for, sorted. */
  async knownAuthors(): Promise<string[]> {
    const { results } = await this.db
      .prepare(
        // Every stored event's author has a chain row (appendEvent and
        // recordFork write both in one batch), so bridge_events adds no
        // author and is left out: a UNION over it read every event.
        KNOWN_AUTHORS,
      )
      .bind()
      .all<{ author: unknown }>();
    return results.map((row) => String(row.author));
  }

  /** Chain heads for the given authors, or for every known author. */
  async heads(authors?: string[]): Promise<D1AuthorHead[]> {
    if (authors === undefined) {
      const [list, { results }] = await Promise.all([
        this.knownAuthors(),
        this.db
          .prepare("SELECT author, next_seq, head FROM bridge_chains")
          .bind()
          .all<{ author: unknown; next_seq: unknown; head: unknown }>(),
      ]);
      const byAuthor = new Map<string, D1ChainHead>();
      for (const row of results) {
        byAuthor.set(String(row.author), {
          next_seq: Number(row.next_seq),
          head: row.head === null ? null : String(row.head),
        });
      }
      return list.map((author) => ({ author, ...(byAuthor.get(author) ?? { next_seq: 0, head: null }) }));
    }
    if (authors.length === 0) return [];
    if (authors.length === 1) {
      return [{ author: authors[0], ...(await this.chainHead(authors[0])) }];
    }
    const unique = [...new Set(authors)];
    const byAuthor = new Map<string, D1ChainHead>();
    const CHUNK_SIZE = 90;
    for (let offset = 0; offset < unique.length; offset += CHUNK_SIZE) {
      const chunk = unique.slice(offset, offset + CHUNK_SIZE);
      const placeholders = chunk.map(() => "?").join(", ");
      const { results } = await this.db
        .prepare(`SELECT author, next_seq, head FROM bridge_chains WHERE author IN (${placeholders})`)
        .bind(...chunk)
        .all<{ author: unknown; next_seq: unknown; head: unknown }>();
      for (const row of results) {
        byAuthor.set(String(row.author), {
          next_seq: Number(row.next_seq),
          head: row.head === null ? null : String(row.head),
        });
      }
    }
    return authors.map((author) => ({ author, ...(byAuthor.get(author) ?? { next_seq: 0, head: null }) }));
  }

  /** Stored events at or beyond each author's frontier (an author
   * the caller has not seen starts at 0), in (author, seq) order and
   * at most `maxEvents` of them. Frontiers are the resumption
   * mechanism: a caller that lost its state passes none and replays
   * from the start. */
  async eventsFrom(
    positions: ReadonlyMap<string, number>,
    maxEvents: number,
    window: PullWindow = {},
  ): Promise<D1EventPage> {
    if (!Number.isSafeInteger(maxEvents) || maxEvents < 1) {
      throw new Error("maxEvents must be a positive integer");
    }
    const events: D1StoredEvent[] = [];
    // #31335: only the caller's window, and whether any author lies
    // past it, which the caller then pulls with the next window.
    const tops = await this.syncTops(window.from, window.until);
    const beyond = window.until === undefined ? false : await this.anyAuthorFrom(window.until);
    // An author the caller already holds through its highest entry
    // has nothing to send: it is not read at all (#22870's sync note).
    const wanted: { author: string; from: number; estimate: number }[] = [];
    for (const [author, top] of tops) {
      const from = Math.max(0, positions.get(author) ?? 0);
      if (top >= from) wanted.push({ author, from, estimate: top - from + 1 });
    }
    // Authors are read a group per query (#29765): D1 runs a database's
    // queries one at a time, so a page spread over many authors was
    // one round trip each. A group takes authors until their entries
    // (as the sequence tops count them) would fill the page. Each
    // author's part is the query it used to run alone, bounded by the
    // page's room at the group's start, which only ever reads as far
    // as the old per-author query or further; the walk below takes
    // exactly what that query would have.
    let next = 0;
    while (next < wanted.length) {
      const remaining = maxEvents - events.length;
      const group: typeof wanted = [];
      let estimated = 0;
      while (
        next < wanted.length &&
        group.length < SYNC_AUTHORS_PER_QUERY &&
        (group.length === 0 || estimated < remaining)
      ) {
        estimated += wanted[next].estimate;
        group.push(wanted[next]);
        next += 1;
      }
      // The group tag is the part's index, written in as a number.
      const parts = group.map(
        (_, g) => `SELECT ${g} AS g, seq, id, bytes FROM (${syncFrom(2 + 2 * g, 3 + 2 * g)} LIMIT ?1)`,
      );
      const binds = [remaining + 1, ...group.flatMap((w) => [w.author, w.from])];
      const { results } = await this.db
        .prepare(`${parts.join(" UNION ALL ")} ORDER BY g, seq, id`)
        .bind(...binds)
        .all<{ g: unknown; seq: unknown; id: unknown; bytes: unknown }>();
      const byGroup = group.map(() => [] as { seq: unknown; id: unknown; bytes: unknown }[]);
      for (const row of results) byGroup[Number(row.g)].push(row);
      for (let g = 0; g < group.length; g++) {
        const { author } = group[g];
        for (const row of byGroup[g]) {
          if (events.length === maxEvents) return { events, more: true };
          events.push({ author, seq: Number(row.seq), id: String(row.id), bytes: blobToBytes(row.bytes) });
        }
        if (events.length === maxEvents) {
          // The page is full exactly at this author's end; anything a
          // later author holds beyond its frontier is still more.
          return { events, more: beyond || anyBeyond(tops, positions, author) };
        }
      }
    }
    return { events, more: beyond };
  }

  /** Whether the store knows any author at or after `from`. */
  private async anyAuthorFrom(from: string): Promise<boolean> {
    const row = await this.db
      .prepare(`SELECT 1 AS x FROM (${KNOWN_AUTHORS}) a WHERE a.author >= ? LIMIT 1`)
      .bind(from)
      .first();
    return row !== null;
  }

  /** Each author's highest sequence number across the sync set
   * (stored events, proof headers, waiting events), in author order.
   * One query, so a pull costs one read per author that has
   * something to send, not one per author it knows. */
  private async syncTops(from?: string, until?: string): Promise<Map<string, number>> {
    // Per-author MAX on each table's (author, seq) index: a seek per
    // author, not a scan of every event. -1 marks an author with no
    // entry, which no frontier can be behind.
    const { results } = await this.db
      .prepare(
        `SELECT a.author AS author, MAX(
           COALESCE((SELECT MAX(seq) FROM bridge_events e WHERE e.author = a.author), -1),
           COALESCE((SELECT MAX(seq) FROM bridge_proof_headers p WHERE p.author = a.author), -1),
           COALESCE((SELECT MAX(seq) FROM bridge_waiting w WHERE w.author = a.author), -1)) AS top
         FROM (${KNOWN_AUTHORS}) a WHERE a.author >= ? AND (? IS NULL OR a.author < ?) ORDER BY a.author`,
      )
      .bind(from ?? "", until ?? null, until ?? null)
      .all<{ author: unknown; top: unknown }>();
    return new Map(results.map((r) => [String(r.author), Number(r.top)]));
  }

  /** Record a fork proof: both signed headers are kept as evidence
   * and the author's chain freezes at the lowest proof. The applied
   * prefix is capped there; stored events past it stay stored, as
   * in the Durable Object store, and no later append is accepted. */
  async recordFork(author: string, seq: number, first: D1ProofEvent, second: D1ProofEvent): Promise<D1ChainHead> {
    await this.ensureSchemaOnce();
    if (!author || !Number.isSafeInteger(seq) || seq < 0) {
      throw new Error("malformed fork: author and seq are required");
    }
    for (const proofEvent of [first, second]) {
      if (!proofEvent.id || !(proofEvent.bytes instanceof Uint8Array) || proofEvent.bytes.length === 0) {
        throw new Error("malformed fork: both proof headers need an id and bytes");
      }
    }
    if (first.id === second.id) throw new Error("malformed fork: the proof needs two distinct events");
    // The lowest proof, the stored run and the head the chain is cut
    // back to, in one read (#29968). Appends are contiguous from 0, so
    // the run is one past the highest stored sequence.
    const state = await this.db
      .prepare(
        `SELECT lowest, run, (SELECT id FROM bridge_events
                               WHERE author = ?1 AND seq = MIN(run, COALESCE(MIN(lowest, ?2), ?2)) - 1) AS head
           FROM (SELECT (SELECT seq FROM bridge_forks WHERE author = ?1 ORDER BY seq ASC LIMIT 1) AS lowest,
                        COALESCE((SELECT MAX(seq) + 1 FROM bridge_events WHERE author = ?1), 0) AS run)`,
      )
      .bind(author, seq)
      .first<{ lowest: unknown; run: unknown; head: unknown }>();
    const freezeAt = state === null || state.lowest === null ? seq : Math.min(Number(state.lowest), seq);
    const next = Math.min(state === null ? 0 : Number(state.run), freezeAt);
    const head = next > 0 && state !== null && state.head !== null ? String(state.head) : null;
    const statements = [
      this.db
        .prepare("INSERT OR REPLACE INTO bridge_forks (author, seq, first_id, second_id) VALUES (?, ?, ?, ?)")
        .bind(author, seq, first.id, second.id),
      ...[first, second].map((proofEvent) =>
        this.db
          .prepare("INSERT OR IGNORE INTO bridge_proof_headers (id, author, seq, bytes) VALUES (?, ?, ?, ?)")
          .bind(proofEvent.id, author, seq, proofEvent.bytes),
      ),
      this.db
        .prepare("INSERT OR REPLACE INTO bridge_chains (author, next_seq, head) VALUES (?, ?, ?)")
        .bind(author, next, head),
      // A proof header is present (native `present`).
      ...this.markPresent(first.id),
      ...this.markPresent(second.id),
      // Its offset is when the store first learned of a fork here.
      ...this.assignLogOffset(author, seq, "fork"),
    ];
    await this.db.batch(statements);
    return { next_seq: next, head };
  }

  /** The sync set as keys: stored events, fork proof headers and
   * waiting events, each id once — `BridgeStore.syncEntries`. */
  async syncEntries(): Promise<{ author: string; seq: number; id: string }[]> {
    const { results } = await this.db
      .prepare(
        `SELECT author, seq, id FROM bridge_events
         UNION SELECT author, seq, id FROM bridge_proof_headers
         UNION SELECT author, seq, id FROM bridge_waiting`,
      )
      .bind()
      .all<{ author: unknown; seq: unknown; id: unknown }>();
    const byId = new Map<string, { author: string; seq: number; id: string }>();
    for (const r of results) {
      const id = String(r.id);
      if (!byId.has(id)) byId.set(id, { author: String(r.author), seq: Number(r.seq), id });
    }
    return [...byId.values()];
  }

  /** An event held in any form (stored, proof header, waiting), with
   * its exact signed bytes — `BridgeStore.heldEvent`. */
  async heldEvent(id: string): Promise<{ author: string; seq: number; id: string; bytes: Uint8Array } | null> {
    const row = await this.db
      .prepare(
        `SELECT 1 AS ord, author, seq, bytes FROM bridge_events WHERE id = ?
         UNION ALL
         SELECT 2 AS ord, author, seq, bytes FROM bridge_proof_headers WHERE id = ?
         UNION ALL
         SELECT 3 AS ord, author, seq, bytes FROM bridge_waiting WHERE id = ?
         ORDER BY ord LIMIT 1`,
      )
      .bind(id, id, id)
      .first<{ author: unknown; seq: unknown; bytes: unknown }>();
    if (row === null) return null;
    return { author: String(row.author), seq: Number(row.seq), id, bytes: blobToBytes(row.bytes) };
  }

  /** The ids among `ids` held in any form (stored, proof header,
   * waiting), without their bytes. One query answers up to
   * `HELD_IDS_PER_QUERY` ids, where `heldEvent` would take one query
   * each (#29742): D1 runs a database's queries one at a time, so a
   * 64-event push checked event by event waited on 64 round trips. */
  async heldIds(ids: readonly string[]): Promise<Set<string>> {
    const held = new Set<string>();
    const unique = [...new Set(ids)];
    for (let i = 0; i < unique.length; i += HELD_IDS_PER_QUERY) {
      const chunk = unique.slice(i, i + HELD_IDS_PER_QUERY);
      const marks = numberedMarks(chunk.length);
      const { results } = await this.db
        .prepare(
          `SELECT id FROM bridge_events WHERE id IN (${marks})
           UNION SELECT id FROM bridge_proof_headers WHERE id IN (${marks})
           UNION SELECT id FROM bridge_waiting WHERE id IN (${marks})`,
        )
        .bind(...chunk)
        .all<{ id: unknown }>();
      for (const row of results) held.add(String(row.id));
    }
    return held;
  }

  /** The events among `ids` held in any form, each with its exact
   * signed bytes, as `heldEvent` reads one: a stored event before a
   * proof header before a waiting one. One query answers up to
   * `HELD_IDS_PER_QUERY` ids (#29745), so a session answering a
   * 512-id want reads 6 times, not 512. Absent ids are not in the
   * map. */
  async heldEventsById(ids: readonly string[]): Promise<Map<string, HeldEvent>> {
    const found = new Map<string, HeldEvent & { ord: number }>();
    const unique = [...new Set(ids)];
    for (let i = 0; i < unique.length; i += HELD_IDS_PER_QUERY) {
      const chunk = unique.slice(i, i + HELD_IDS_PER_QUERY);
      const marks = numberedMarks(chunk.length);
      const { results } = await this.db
        .prepare(
          `SELECT 1 AS ord, id, author, seq, bytes FROM bridge_events WHERE id IN (${marks})
           UNION ALL SELECT 2 AS ord, id, author, seq, bytes FROM bridge_proof_headers WHERE id IN (${marks})
           UNION ALL SELECT 3 AS ord, id, author, seq, bytes FROM bridge_waiting WHERE id IN (${marks})`,
        )
        .bind(...chunk)
        .all<{ ord: unknown; id: unknown; author: unknown; seq: unknown; bytes: unknown }>();
      for (const row of results) {
        const id = String(row.id);
        const ord = Number(row.ord);
        const prior = found.get(id);
        if (prior !== undefined && prior.ord <= ord) continue;
        found.set(id, { ord, id, author: String(row.author), seq: Number(row.seq), bytes: blobToBytes(row.bytes) });
      }
    }
    const out = new Map<string, HeldEvent>();
    for (const [id, { author, seq, bytes }] of found) out.set(id, { author, seq, id, bytes });
    return out;
  }

  /** The range index as `AsyncIndexedRangeParty` reads it (#29782).
   * A store whose schema was set up empty is ready from the start (new
   * tenants, rehome targets); one that held a sync set before the
   * index existed is rebuilt first, once. */
  async rangeIndex(): Promise<AsyncRangeIndexSource> {
    await this.ensureSchemaOnce();
    const ready = await this.db.prepare("SELECT 1 AS x FROM bridge_range_index_state WHERE k = 'ready'").bind().first();
    if (ready === null) await this.rebuildRangeIndex();
    return {
      async: true,
      rangeBuckets: () => this.rangeBuckets(),
      rangeBucketsWithin: (from, to) => this.rangeBucketsWithin(from, to),
      rangeTotal: () => this.rangeTotal(),
      bucketKeysMany: (pairs) => this.bucketKeysMany(pairs),
    };
  }

  /** Rebuilds the range index (#29782 slice 3b) a run of authors at a
   * time, each run's delete and recomputation in one transaction and
   * the recomputation one statement, so a write from another request
   * is either in it or applied after it by the triggers. Two rebuilds
   * at once agree. Marks the index ready when every run is done. */
  async rebuildRangeIndex(rowsPerRun = RANGE_REBUILD_ROWS): Promise<void> {
    const tops = await this.syncTops();
    const authors = [...tops.keys()];
    let start = 0;
    while (start < authors.length) {
      let end = start;
      let rows = 0;
      while (end < authors.length && (end === start || rows < rowsPerRun)) {
        rows += (tops.get(authors[end]) ?? 0) + 1;
        end += 1;
      }
      const from = start === 0 ? "" : authors[start];
      const to = end < authors.length ? authors[end] : "~";
      await this.db.batch([
        this.db.prepare("DELETE FROM bridge_range_buckets WHERE author >= ? AND author < ?").bind(from, to),
        this.db.prepare(RANGE_REBUILD_AUTHORS).bind(from, to),
      ]);
      start = end;
    }
    await this.db.prepare("INSERT OR IGNORE INTO bridge_range_index_state (k) VALUES ('ready')").bind().run();
  }

  /** The count and fingerprint of the whole range index, from its kept
   * row (#31321), seeded from the buckets first if it is missing. */
  async rangeTotal(): Promise<{ count: number; fp: [number, number, number, number] }> {
    const read = () =>
      this.db
        .prepare("SELECT count, fa, fb, fc, fd FROM bridge_range_total WHERE k = 1")
        .bind()
        .first<{ count: unknown; fa: unknown; fb: unknown; fc: unknown; fd: unknown }>();
    let row = await read();
    if (row === null) {
      await this.db.prepare(RANGE_TOTAL_SEED).bind().run();
      row = await read();
    }
    if (row === null) throw new Error("the range total could not be seeded");
    return { count: Number(row.count), fp: [Number(row.fa), Number(row.fb), Number(row.fc), Number(row.fd)] };
  }

  /** The range index's buckets with entries whose author is within
   * `from`..`to` (inclusive, null for no bound), in key order: what a
   * flight's compared ranges reach (#31321). */
  async rangeBucketsWithin(from: string | null, to: string | null): Promise<RangeBucket[]> {
    const where = ["count != 0"];
    const binds: string[] = [];
    if (from !== null) {
      where.push("author >= ?");
      binds.push(from);
    }
    if (to !== null) {
      where.push("author <= ?");
      binds.push(to);
    }
    const { results } = await this.db
      .prepare(
        `SELECT author, bucket, count, fa, fb, fc, fd FROM bridge_range_buckets WHERE ${where.join(" AND ")} ORDER BY author, bucket`,
      )
      .bind(...binds)
      .all<{ author: unknown; bucket: unknown; count: unknown; fa: unknown; fb: unknown; fc: unknown; fd: unknown }>();
    return results.map((r) => ({
      author: String(r.author),
      bucket: Number(r.bucket),
      count: Number(r.count),
      fp: [Number(r.fa), Number(r.fb), Number(r.fc), Number(r.fd)],
    }));
  }

  /** The range index's buckets with entries, in key order. */
  async rangeBuckets(): Promise<RangeBucket[]> {
    const { results } = await this.db
      .prepare(
        "SELECT author, bucket, count, fa, fb, fc, fd FROM bridge_range_buckets WHERE count != 0 ORDER BY author, bucket",
      )
      .bind()
      .all<{ author: unknown; bucket: unknown; count: unknown; fa: unknown; fb: unknown; fc: unknown; fd: unknown }>();
    return results.map((r) => ({
      author: String(r.author),
      bucket: Number(r.bucket),
      count: Number(r.count),
      fp: [Number(r.fa), Number(r.fb), Number(r.fc), Number(r.fd)],
    }));
  }

  /** The sync-set keys of each `(author, bucket)`, keyed `author/bucket`,
   * 33 buckets a query. Each id once, as `syncEntries` lists it. */
  async bucketKeysMany(
    pairs: readonly { author: string; bucket: number }[],
  ): Promise<Map<string, { author: string; seq: number; id: string }[]>> {
    const out = new Map<string, { author: string; seq: number; id: string }[]>();
    const span = 2 ** RANGE_BUCKET_SHIFT;
    for (let i = 0; i < pairs.length; i += BUCKETS_PER_QUERY) {
      const chunk = pairs.slice(i, i + BUCKETS_PER_QUERY);
      const values = chunk.map((_, g) => `(?${3 * g + 1}, ?${3 * g + 2}, ?${3 * g + 3})`).join(", ");
      const binds = chunk.flatMap((p, g) => [g, p.author, p.bucket * span]);
      // The pairs drive each read (a CROSS JOIN keeps that order), so
      // every part is a seek on its table's (author, seq) index.
      const part = (table: string) =>
        `SELECT p.g AS g, t.seq AS seq, t.id AS id FROM p CROSS JOIN ${table} t
          WHERE t.author = p.author AND t.seq >= p.lo AND t.seq < p.lo + ${span}`;
      const { results } = await this.db
        .prepare(
          `WITH p(g, author, lo) AS (VALUES ${values})
           ${["bridge_events", "bridge_proof_headers", "bridge_waiting"].map(part).join(" UNION ALL ")}`,
        )
        .bind(...binds)
        .all<{ g: unknown; seq: unknown; id: unknown }>();
      const seen = chunk.map(() => new Map<string, { author: string; seq: number; id: string }>());
      for (const r of results) {
        const g = Number(r.g);
        const id = String(r.id);
        if (!seen[g].has(id)) seen[g].set(id, { author: chunk[g].author, seq: Number(r.seq), id });
      }
      chunk.forEach((p, g) => out.set(`${p.author}/${p.bucket}`, [...seen[g].values()]));
    }
    return out;
  }

  /** Open fork reports, sorted by (author, seq). No branch is
   * selected: each report names both signed event ids. */
  async conflictReports(authors?: readonly string[]): Promise<D1ConflictReport[]> {
    type Row = { author: unknown; seq: unknown; first_id: unknown; second_id: unknown };
    let results: Row[];
    if (authors === undefined) {
      ({ results } = await this.db
        .prepare("SELECT author, seq, first_id, second_id FROM bridge_forks ORDER BY author, seq")
        .bind()
        .all<Row>());
    } else {
      // Given authors, only theirs (#30230), in sorted chunks under
      // D1's 100 bound parameters, so the chunks stay in author order.
      const unique = [...new Set(authors)].sort();
      results = [];
      for (let i = 0; i < unique.length; i += 99) {
        const chunk = unique.slice(i, i + 99);
        const page = await this.db
          .prepare(
            `SELECT author, seq, first_id, second_id FROM bridge_forks WHERE author IN (${chunk.map(() => "?").join(", ")}) ORDER BY author, seq`,
          )
          .bind(...chunk)
          .all<Row>();
        results.push(...page.results);
      }
    }
    return results.map((row) => {
      const author = String(row.author);
      const seq = Number(row.seq);
      const event_ids = [String(row.first_id), String(row.second_id)].sort() as [string, string];
      return { id: `fork:${author}:${seq}:${event_ids[0]}:${event_ids[1]}`, author, seq, event_ids };
    });
  }

  /** Whether any author has an applied event, as one row (#30230). */
  async hasAppliedChain(): Promise<boolean> {
    return (
      (await this.db.prepare("SELECT 1 AS x FROM bridge_chains WHERE next_seq > 0 LIMIT 1").bind().first()) !== null
    );
  }

  /** Whether the author's chain is frozen by a recorded fork. */
  async isFrozen(author: string): Promise<boolean> {
    return (await this.lowestProof(author)) !== null;
  }

  /** Present: stored, or a fork proof header. */
  async isPresent(id: string): Promise<boolean> {
    const row = await this.db
      .prepare(
        "SELECT 1 AS x FROM bridge_events WHERE id = ? UNION ALL SELECT 1 AS x FROM bridge_proof_headers WHERE id = ?",
      )
      .bind(id, id)
      .first<{ x: unknown }>();
    return row !== null;
  }

  /** Hold an event until `deps` are present, under the Durable
   * Object store's waiting limits. Dependencies already present are
   * dropped here, so a held event waits only for what is missing. */
  async holdEvent(
    event: D1StoredEvent,
    deps: readonly string[],
    parked: boolean,
    nowMs: number,
    limits: WaitingLimits = this.limits,
  ): Promise<D1HoldOutcome> {
    if (!event.author || !event.id || !Number.isSafeInteger(event.seq) || event.seq < 0) {
      throw new Error("malformed event: author, seq and id are required");
    }
    if (!(event.bytes instanceof Uint8Array) || event.bytes.length === 0) {
      throw new Error("malformed event: bytes are required");
    }
    if (!Number.isSafeInteger(nowMs)) throw new Error("nowMs must be an integer");
    // Whether it is held already and both waiting-set counts, in one
    // read, and its dependencies' presence in one more (#29935): D1
    // runs a database's queries one at a time, and these were three
    // plus one per dependency.
    const state = await this.db
      .prepare(
        `SELECT EXISTS (SELECT 1 FROM bridge_waiting WHERE id = ?) AS existing,
                (SELECT COUNT(*) FROM bridge_waiting WHERE author = ?) AS by_author,
                (SELECT COUNT(*) FROM bridge_waiting) AS total`,
      )
      .bind(event.id, event.author)
      .first<{ existing: unknown; by_author: unknown; total: unknown }>();
    if (Number(state?.existing ?? 0) !== 0) return "already";
    if (Number(state?.by_author ?? 0) >= limits.perAuthor) return "full";
    if (Number(state?.total ?? 0) >= limits.total) return "full";
    const wanted = [...new Set(deps)].filter((dep) => dep !== event.id);
    const present = wanted.length > 0 ? await this.presentIds(wanted) : new Set<string>();
    const missing = wanted.filter((dep) => !present.has(dep));
    await this.db.batch([
      this.db
        .prepare(
          "INSERT INTO bridge_meta (key, value) VALUES ('arrival', 1) ON CONFLICT(key) DO UPDATE SET value = value + 1",
        )
        .bind(),
      this.db
        .prepare(
          "INSERT INTO bridge_waiting (id, author, seq, bytes, arrived_at, arrival, parked) VALUES (?, ?, ?, ?, ?, (SELECT value FROM bridge_meta WHERE key = 'arrival'), ?)",
        )
        .bind(event.id, event.author, event.seq, event.bytes, nowMs, parked ? 1 : 0),
      ...missing.map((dep) =>
        this.db.prepare("INSERT OR IGNORE INTO bridge_waiting_by_dep (dep, id) VALUES (?, ?)").bind(dep, event.id),
      ),
    ]);
    return "held";
  }

  /** One held event with the dependencies it still waits for. */
  async waitingEvent(id: string): Promise<D1WaitingEvent | null> {
    const row = await this.db
      .prepare("SELECT author, seq, bytes, arrived_at, arrival, parked FROM bridge_waiting WHERE id = ?")
      .bind(id)
      .first<Record<string, unknown>>();
    if (row === null) return null;
    const { results } = await this.db
      .prepare("SELECT dep FROM bridge_waiting_by_dep WHERE id = ? ORDER BY dep")
      .bind(id)
      .all<{ dep: unknown }>();
    return {
      author: String(row.author),
      seq: Number(row.seq),
      id,
      bytes: blobToBytes(row.bytes),
      deps: results.map((r) => String(r.dep)),
      parked: Number(row.parked) !== 0,
      arrivedAt: Number(row.arrived_at),
      arrival: Number(row.arrival),
    };
  }

  /** Held events with no missing dependency and not parked, in
   * arrival order: the candidates a release pass tries next. */
  async releasable(): Promise<D1WaitingEvent[]> {
    const { results } = await this.db
      .prepare(
        `SELECT w.id, w.author, w.seq, w.bytes, w.arrived_at, w.arrival, w.parked
           FROM bridge_waiting_ready r CROSS JOIN bridge_waiting w ON w.id = r.id
          WHERE w.parked = 0
            AND NOT EXISTS (SELECT 1 FROM bridge_waiting_by_dep d WHERE d.id = w.id)
          ORDER BY r.arrival`,
      )
      .bind()
      .all<Record<string, unknown>>();
    return results.map((row) => ({
      author: String(row.author),
      seq: Number(row.seq),
      id: String(row.id),
      bytes: blobToBytes(row.bytes),
      deps: [],
      parked: false,
      arrivedAt: Number(row.arrived_at),
      arrival: Number(row.arrival),
    }));
  }

  /** Stop holding an event (released elsewhere, or refused). */
  async dropWaiting(id: string): Promise<void> {
    await this.db.batch(this.leaveWaiting(id));
  }

  /** Drop every held event that arrived `maxAgeMs` or more before
   * `nowMs`; returns their ids. */
  async expireWaiting(nowMs: number, maxAgeMs: number = this.limits.maxAgeMs): Promise<string[]> {
    const { results } = await this.db
      .prepare("SELECT id FROM bridge_waiting WHERE arrived_at <= ? - ? ORDER BY arrival")
      .bind(nowMs, maxAgeMs)
      .all<{ id: unknown }>();
    const ids = results.map((r) => String(r.id));
    if (ids.length > 0) await this.db.batch(ids.flatMap((id) => this.leaveWaiting(id)));
    return ids;
  }

  // ----- ingest ----------------------------------------------------

  /** One batch, decided in order (the native ingest_batch), exactly
   * as `BridgeStore.ingestBatch` decides it. Entries are verified
   * events, or a decode refusal recorded in place. */
  async ingestBatch(entries: (SignedEvent | { malformed: string })[], nowMs: number): Promise<IngestOutcome[]> {
    await this.ensureSchemaOnce();
    // Log-offset readiness and the expired held events in one read
    // (#29993), the two checks every batch makes before deciding.
    const pre = await this.db
      .prepare(
        `SELECT ${KEPT_READINESS},
                (SELECT json_group_array(id) FROM
                   (SELECT id FROM bridge_waiting WHERE arrived_at <= ?1 - ?2 ORDER BY arrival)) AS expired`,
      )
      .bind(nowMs, this.limits.maxAgeMs)
      .first<{ unnumbered: unknown; reserved_end: unknown; end_taken: unknown; expired: unknown }>();
    const ready = this.offsetsBackfilled || (pre !== null && this.keptReady(pre));
    if (!ready && !(await this.logOffsetsReady())) await this.backfillLogOffsets();
    const expired = pre === null ? [] : (JSON.parse(String(pre.expired ?? "[]")) as string[]);
    if (expired.length > 0) await this.db.batch(expired.flatMap((id) => this.leaveWaiting(id)));
    const outcomes: IngestOutcome[] = [];
    for (let i = 0; i < entries.length; ) {
      const entry = entries[i];
      if ("malformed" in entry) {
        outcomes.push({ kind: "refused", reason: "malformed", message: entry.malformed });
        i += 1;
        continue;
      }
      const decision = await this.decide(entry);
      // An in-order run (#29908): when the first event extends an
      // unforked chain with nothing else waiting, each next event that
      // links straight to the one before it, with no checkpoint and no
      // dependency outside the run, decides to store as well, and
      // nothing it stores can release anything. Those are written a
      // chunk per batch, each rechecking the chain inside its write.
      if (decision.t === "store" && decision.quiet && decision.unforked) {
        const run = await this.inOrderRun(entries, i);
        if (run.length > 1) {
          const written = await this.storeRun(run);
          for (const event of run.slice(0, written)) outcomes.push({ kind: "accepted", id: event.id, released: [] });
          if (written > 0) {
            i += written;
            continue;
          }
        }
      }
      outcomes.push(await this.applyDecision(entry, decision, nowMs));
      i += 1;
    }
    return outcomes;
  }

  /** The longest run from `entries[start]` that decides to store, event
   * by event, without a decision read each (#29908, #29978). Each event
   * after the first must be its author's next on an unforked chain,
   * linked to that chain's head (or the first of a chain), with no
   * checkpoint and every dependency earlier in the run. The first
   * event was decided by its probe; the other authors' chains are read
   * in one query. The run stops at the first event that does not
   * qualify, so it is a prefix of what deciding one at a time would
   * store. */
  private async inOrderRun(
    entries: readonly (SignedEvent | { malformed: string })[],
    start: number,
  ): Promise<SignedEvent[]> {
    const first = entries[start] as SignedEvent;
    const candidates: SignedEvent[] = [];
    for (let j = start + 1; j < entries.length && candidates.length < RUN_MAX - 1; j++) {
      const next = entries[j];
      if ("malformed" in next || next.checkpoint) break;
      candidates.push(next);
    }
    if (candidates.length === 0) return [first];
    const chains = new Map<string, { next_seq: number; head: string | null; forked: boolean }>();
    chains.set(first.authorHex, { next_seq: first.seq + 1, head: first.id, forked: false });
    const others = [...new Set(candidates.map((event) => event.authorHex))].filter(
      (author) => author !== first.authorHex,
    );
    for (let i = 0; i < others.length; i += RUN_AUTHORS_PER_QUERY) {
      const chunk = others.slice(i, i + RUN_AUTHORS_PER_QUERY);
      const { results } = await this.db
        .prepare(
          `WITH a(author) AS (VALUES ${chunk.map((_, k) => `(?${k + 1})`).join(", ")})
           SELECT a.author AS author, COALESCE(c.next_seq, 0) AS next_seq, c.head AS head,
                  EXISTS (SELECT 1 FROM bridge_forks f WHERE f.author = a.author) AS forked
             FROM a LEFT JOIN bridge_chains c ON c.author = a.author`,
        )
        .bind(...chunk)
        .all<{ author: unknown; next_seq: unknown; head: unknown; forked: unknown }>();
      for (const row of results) {
        chains.set(String(row.author), {
          next_seq: Number(row.next_seq),
          head: row.head === null ? null : String(row.head),
          forked: Number(row.forked) !== 0,
        });
      }
    }
    const run: SignedEvent[] = [first];
    const ids = new Set([first.id]);
    for (const next of candidates) {
      const chain = chains.get(next.authorHex);
      if (
        chain === undefined ||
        chain.forked ||
        next.seq !== chain.next_seq ||
        (next.seq > 0 && next.backlinkHex !== chain.head) ||
        ids.has(next.id) ||
        !next.afterHex.every((dep) => ids.has(dep))
      ) {
        break;
      }
      run.push(next);
      ids.add(next.id);
      chain.next_seq = next.seq + 1;
      chain.head = next.id;
    }
    return run;
  }

  /** Append an in-order run a chunk per batch (#29908, #29978). Each
   * batch first checks, inside its own transaction and for each author
   * in the chunk, that the chain still ends just below the author's
   * first event in it, unforked, with nothing stored there or beyond,
   * and that nothing waits but the chunk's own events; a failed check
   * writes nothing. Returns how many events were written, from the
   * start. */
  private async storeRun(run: readonly SignedEvent[]): Promise<number> {
    await this.ensureSchemaOnce();
    let written = 0;
    while (written < run.length) {
      const chunk = run.slice(written, written + RUN_CHUNK);
      const firstSeq = new Map<string, number>();
      for (const event of chunk) if (!firstSeq.has(event.authorHex)) firstSeq.set(event.authorHex, event.seq);
      const statements: D1BoundStatement[] = [];
      for (const [author, seq] of firstSeq) {
        statements.push(
          this.db
            .prepare(
              `INSERT INTO bridge_append_guard (ok)
                 SELECT COALESCE((SELECT next_seq FROM bridge_chains WHERE author = ?1), 0) = ?2
                    AND NOT EXISTS (SELECT 1 FROM bridge_forks WHERE author = ?1)
                    AND NOT EXISTS (SELECT 1 FROM bridge_events WHERE author = ?1 AND seq >= ?2)`,
            )
            .bind(author, seq),
        );
      }
      statements.push(
        this.db
          .prepare(
            `INSERT INTO bridge_append_guard (ok)
               SELECT NOT EXISTS (SELECT 1 FROM bridge_waiting WHERE id NOT IN (${numberedMarks(chunk.length)}))`,
          )
          .bind(...chunk.map((event) => event.id)),
        this.db.prepare("DELETE FROM bridge_append_guard").bind(),
      );
      for (const event of chunk) {
        statements.push(
          ...this.appendStatements(
            { author: event.authorHex, seq: event.seq, id: event.id, bytes: event.bytes },
            event.checkpoint
              ? { header: event.checkpoint.headerEncoding, seq: event.checkpoint.segmentSeq.toString() }
              : null,
            event.group,
            { next_seq: event.seq + 1, head: event.id },
          ),
        );
      }
      try {
        await this.db.batch(statements);
      } catch (error) {
        if (isGuardRefusal(error)) return written;
        throw error;
      }
      written += chunk.length;
    }
    return written;
  }

  /** Production Bridge ingress: require authenticated receipt evidence
   * for this binding, topic, and exact wire batch before any mutation. */
  async ingestVerifiedBatch(
    receipt: VerifiedBridgeBatch,
    bindingId: string,
    topic: "push" | "ws",
    wireBatch: Uint8Array,
    rawEvents: Uint8Array[],
    nowMs: number,
  ): Promise<IngestOutcome[]> {
    assertVerifiedBridgeBatch(receipt, bindingId, topic, wireBatch);
    if (!sameBytes(encodeWireBatch(rawEvents), wireBatch)) {
      throw new Error("Bridge events do not match the receipted batch");
    }
    const entries: SignedEvent[] = [];
    for (const bytes of rawEvents) {
      try {
        entries.push(await decodeEvent(bytes));
      } catch (error) {
        throw new Error(
          `the entire Bridge batch is refused before mutation: ${error instanceof Error ? error.message : String(error)}`,
        );
      }
    }
    return this.ingestBatch(entries, nowMs);
  }

  /** The canonical shape, comparable with `BridgeStore.canonical()`. */
  async canonical(): Promise<D1CanonicalShape> {
    const chains: D1CanonicalShape["chains"] = {};
    const applied: Record<string, string[]> = {};
    for (const author of await this.knownAuthors()) {
      const head = await this.chainHead(author);
      chains[author] = { ...head, frozen: await this.isFrozen(author) };
      // One read per author, not one per event: the rehome verify
      // calls this on whole logs.
      applied[author] =
        head.next_seq <= 0
          ? []
          : (
              await this.db
                .prepare("SELECT id FROM bridge_events WHERE author = ? AND seq < ? ORDER BY seq")
                .bind(author, head.next_seq)
                .all<{ id: unknown }>()
            ).results.map((r) => String(r.id));
    }
    const waiting = (
      await this.db.prepare("SELECT id FROM bridge_waiting ORDER BY id").bind().all<{ id: unknown }>()
    ).results.map((r) => String(r.id));
    const proofs = (
      await this.db
        .prepare("SELECT author, seq, first_id, second_id FROM bridge_forks ORDER BY author, seq")
        .bind()
        .all<{ author: unknown; seq: unknown; first_id: unknown; second_id: unknown }>()
    ).results.map((r) => `${String(r.author)}:${Number(r.seq)}:${String(r.first_id)}:${String(r.second_id)}`);
    return { chains, applied, waiting, proofs };
  }

  private async applyDecision(event: SignedEvent, decision: Decision, nowMs: number): Promise<IngestOutcome> {
    switch (decision.t) {
      case "duplicate":
        return { kind: "duplicate", id: event.id };
      case "refuse":
        return { kind: "refused", reason: decision.reason, message: decision.message };
      case "fork":
        await this.recordFork(event.authorHex, event.seq, decision.first, decision.second);
        await this.drain([]);
        return { kind: "fork", author: event.authorHex, seq: event.seq };
      case "store": {
        const { quiet } = await this.storeSigned(event, decision);
        const released: string[] = [];
        // Nothing else waited, checked inside the write: nothing to
        // release (#29880).
        if (!quiet) await this.drain(released);
        return { kind: "accepted", id: event.id, released };
      }
      case "wait":
      case "park": {
        const held = await this.holdEvent(
          { author: event.authorHex, seq: event.seq, id: event.id, bytes: event.bytes },
          decision.t === "wait" ? decision.deps : [],
          decision.t === "park",
          nowMs,
        );
        if (held === "full") {
          return { kind: "refused", reason: "waiting_full", message: "the waiting set is full" };
        }
        return { kind: "waiting", id: event.id };
      }
    }
  }

  /** The native decision procedure (ingest.rs `decide_in`), step for
   * step with `BridgeStore`. Reads only; the caller applies it. */
  private async decide(event: SignedEvent): Promise<Decision> {
    const author = event.authorHex;
    // One read gathers what steps (1) to (3) and (6) ask of the store
    // (#29749): D1 runs a database's queries one at a time, and these
    // were six.
    const probe = await this.probe(author, event.seq, event.id, event.afterHex);
    // (1) Already stored, or itself a fork proof header: a duplicate.
    if (probe.duplicate) {
      return { t: "duplicate" };
    }
    const proof = probe.proof;
    // (2) Conflicts at this position: a stored event, or a held rival.
    const conflicts: D1ProofEvent[] = [];
    const stored = probe.atSeq;
    if (stored && stored.id !== event.id) conflicts.push({ id: stored.id, bytes: stored.bytes });
    for (const rival of probe.rivals) conflicts.push(rival);
    if (proof) {
      const frozen = (): Decision => ({
        t: "refuse",
        reason: "frozen",
        message: `the author's chain is frozen at sequence ${proof.seq}`,
      });
      if (event.seq > proof.seq) return frozen();
      if (event.seq === proof.seq) {
        const pair = twoLowest([
          ...conflicts,
          { id: proof.first_id, bytes: await this.bytesOf(proof.first_id) },
          { id: proof.second_id, bytes: await this.bytesOf(proof.second_id) },
          { id: event.id, bytes: event.bytes },
        ]);
        if (pair.first.id === proof.first_id && pair.second.id === proof.second_id) return frozen();
        return { t: "fork", first: pair.first, second: pair.second };
      }
    }
    // (3) A conflict at an unfrozen position: the two lowest ids are
    // the fork proof.
    if (conflicts.length > 0) {
      const pair = twoLowest([...conflicts, { id: event.id, bytes: event.bytes }]);
      return { t: "fork", first: pair.first, second: pair.second };
    }
    // (4) Dependencies: `after` hashes that are not present.
    const present = probe.present ?? (await this.presentIds(event.afterHex));
    const waits: string[] = [];
    for (const dep of event.afterHex) {
      if (!present.has(dep)) waits.push(dep);
    }
    // (5) A session checkpoint depends on its predecessor, which must
    // be the previous segment of the same session.
    if (event.checkpoint && event.checkpoint.prev) {
      const prevHex = bytesToHex(event.checkpoint.prev);
      const storedPrev = await this.storedCheckpoint(prevHex);
      if (storedPrev) {
        const sameSession =
          storedPrev.author === event.authorHex &&
          storedPrev.header !== null &&
          bytesToHex(storedPrev.header) === bytesToHex(event.checkpoint.headerEncoding);
        const previousSegment = storedPrev.seq !== null && BigInt(storedPrev.seq) + 1n === event.checkpoint.segmentSeq;
        if (!sameSession || !previousSegment) {
          return {
            t: "refuse",
            reason: "malformed",
            message: "the previous checkpoint is not the previous segment of this session",
          };
        }
      } else if (await this.isPresent(prevHex)) {
        return { t: "park" };
      } else {
        waits.push(prevHex);
      }
    }
    // (6) The backlink must name the stored event just below.
    if (event.seq > 0) {
      const linked = probe.belowId !== null && probe.belowId === event.backlinkHex;
      if (!linked) {
        if (event.backlinkHex && !(await this.isPresent(event.backlinkHex))) {
          waits.push(event.backlinkHex);
        } else {
          return { t: "park" };
        }
      }
    }
    if (waits.length > 0) return { t: "wait", deps: waits };
    return { t: "store", chain: probe.chain, quiet: !probe.othersWaiting, unforked: proof === null };
  }

  /** Re-decide held events with nothing missing, in arrival order,
   * until none are ready — the native release drain. Applied ids are
   * collected in application order. */
  private async drain(released: string[]): Promise<void> {
    for (;;) {
      const next = await this.db
        .prepare(
          // The ready set seeks the next one (#29890), read first: a
          // CROSS JOIN keeps that order without table statistics. The
          // predicate stays as the check it always was.
          `SELECT w.id, w.author, w.seq, w.bytes, w.arrived_at, w.arrival
             FROM bridge_waiting_ready r CROSS JOIN bridge_waiting w ON w.id = r.id
            WHERE w.parked = 0
              AND NOT EXISTS (SELECT 1 FROM bridge_waiting_by_dep d WHERE d.id = w.id)
            ORDER BY r.arrival LIMIT 1`,
        )
        .bind()
        .first<Record<string, unknown>>();
      if (next === null) return;
      const row = {
        id: String(next.id),
        author: String(next.author),
        seq: Number(next.seq),
        bytes: blobToBytes(next.bytes),
        arrivedAt: Number(next.arrived_at),
        arrival: Number(next.arrival),
      };
      // The row stays held while it is decided (#29899): the decision
      // ignores the event's own row, and each outcome below takes it
      // out or puts it back in the write it makes anyway, so a stored
      // release costs no write of its own.
      // The bytes were signature-verified when they first arrived.
      const event = parseEvent(row.bytes);
      const decision = await this.decide(event);
      switch (decision.t) {
        case "duplicate":
        case "refuse":
          // A proof header is never dropped: it parks, so later
          // arrivals at its position still conflict with it.
          if (await this.isProofHeaderOf(row.author, row.id)) await this.rehold(row, [], true);
          else await this.db.batch(this.leaveWaiting(row.id));
          break;
        case "fork":
          await this.db.batch(this.leaveWaiting(row.id));
          await this.recordFork(row.author, row.seq, decision.first, decision.second);
          break;
        case "store": {
          // The append returns the head it wrote (#29755).
          const { head, quiet } = await this.storeSigned(event, decision);
          if (row.seq < head.next_seq) released.push(row.id);
          // Nothing else waits: the drain is done (#29880).
          if (quiet) return;
          break;
        }
        case "wait":
          await this.rehold(row, decision.deps, false);
          break;
        case "park":
          await this.rehold(row, [], true);
          break;
      }
    }
  }

  /** Append a decided event. `quiet` says the write found nothing
   * else waiting, so no release can follow. */
  private async storeSigned(
    event: SignedEvent,
    decided: Extract<Decision, { t: "store" }>,
  ): Promise<{ head: D1ChainHead; quiet: boolean }> {
    const stored = { author: event.authorHex, seq: event.seq, id: event.id, bytes: event.bytes };
    const checkpoint = event.checkpoint
      ? { header: event.checkpoint.headerEncoding, seq: event.checkpoint.segmentSeq.toString() }
      : null;
    await this.ensureSchemaOnce();
    const head = await this.appendDecided(stored, checkpoint, event.group, decided.chain, decided.quiet);
    if (head !== null) return { head, quiet: decided.quiet };
    // The store moved on since the probe: append the plain way, which
    // reads the chain again and refuses as it always has.
    return { head: await this.appendEvent(stored, checkpoint, event.group), quiet: false };
  }

  /** Put a drained event back, keeping its arrival and age. */
  private async rehold(
    row: { id: string; author: string; seq: number; bytes: Uint8Array; arrivedAt: number; arrival: number },
    deps: readonly string[],
    parked: boolean,
  ): Promise<void> {
    await this.db.batch([
      // Its earlier missing dependencies give way to these.
      this.db.prepare("DELETE FROM bridge_waiting_by_dep WHERE id = ?").bind(row.id),
      this.db
        .prepare(
          "INSERT OR REPLACE INTO bridge_waiting (id, author, seq, bytes, arrived_at, arrival, parked) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(row.id, row.author, row.seq, row.bytes, row.arrivedAt, row.arrival, parked ? 1 : 0),
      ...[...new Set(deps)].map((dep) =>
        this.db.prepare("INSERT OR IGNORE INTO bridge_waiting_by_dep (dep, id) VALUES (?, ?)").bind(dep, row.id),
      ),
    ]);
  }

  /** What `decide` reads of the store, but for dependencies and
   * checkpoints, in one query: whether `id` is stored or is one of
   * the author's proof headers, the author's lowest fork proof, the
   * event stored at `seq`, the waiting rivals at `seq` in arrival
   * order, and the id stored just below `seq`. Each part is the
   * query its step used to run on its own. */
  private async probe(
    author: string,
    seq: number,
    id: string,
    deps: readonly string[] = [],
  ): Promise<{
    duplicate: boolean;
    proof: { seq: number; first_id: string; second_id: string } | null;
    atSeq: { id: string; bytes: Uint8Array } | null;
    rivals: D1ProofEvent[];
    belowId: string | null;
    chain: D1ChainHead;
    othersWaiting: boolean;
    present: Set<string> | null;
  }> {
    // The chain head, whether anything else waits, and which of a few
    // dependencies are present ride along (#29880), for the append and
    // the release drain.
    const unique = [...new Set(deps)];
    const checkDeps = unique.length > 0 && unique.length <= PROBE_DEPS;
    const marks = unique.map(() => "?").join(", ");
    const depRows = checkDeps
      ? `
         UNION ALL SELECT 'dep', NULL, id, NULL, NULL, NULL FROM bridge_events WHERE id IN (${marks})
         UNION ALL SELECT 'dep', NULL, id, NULL, NULL, NULL FROM bridge_proof_headers WHERE id IN (${marks})`
      : "";
    const { results } = await this.db
      .prepare(
        `SELECT 'stored' AS k, NULL AS seq, NULL AS id, NULL AS bytes, NULL AS arrival, NULL AS second_id
           FROM bridge_events WHERE id = ?
         UNION ALL SELECT 'header', NULL, NULL, NULL, NULL, NULL
           FROM bridge_proof_headers WHERE author = ? AND id = ?
         UNION ALL SELECT 'proof', seq, first_id, NULL, NULL, second_id
           FROM (SELECT seq, first_id, second_id FROM bridge_forks WHERE author = ? ORDER BY seq ASC LIMIT 1)
         UNION ALL SELECT 'at_seq', NULL, id, bytes, NULL, NULL
           FROM bridge_events WHERE author = ? AND seq = ?
         UNION ALL SELECT 'rival', NULL, id, bytes, arrival, NULL
           FROM bridge_waiting WHERE author = ? AND seq = ? AND id != ?
         UNION ALL SELECT 'below', NULL, id, NULL, NULL, NULL
           FROM bridge_events WHERE author = ? AND seq = ?
         UNION ALL SELECT 'chain', next_seq, head, NULL, NULL, NULL
           FROM bridge_chains WHERE author = ?
         UNION ALL SELECT 'others', NULL, NULL, NULL, NULL, NULL
           FROM (SELECT 1 FROM bridge_waiting WHERE id != ? LIMIT 1)${depRows}`,
      )
      .bind(
        id,
        author,
        id,
        author,
        author,
        seq,
        author,
        seq,
        id,
        author,
        seq - 1,
        author,
        id,
        ...(checkDeps ? [...unique, ...unique] : []),
      )
      .all<{ k: unknown; seq: unknown; id: unknown; bytes: unknown; arrival: unknown; second_id: unknown }>();
    let duplicate = false;
    let proof: { seq: number; first_id: string; second_id: string } | null = null;
    let atSeq: { id: string; bytes: Uint8Array } | null = null;
    let belowId: string | null = null;
    let chain: D1ChainHead = { next_seq: 0, head: null };
    let othersWaiting = false;
    const present = checkDeps || unique.length === 0 ? new Set<string>() : null;
    const rivals: { arrival: number; event: D1ProofEvent }[] = [];
    for (const row of results) {
      switch (String(row.k)) {
        case "stored":
        case "header":
          duplicate = true;
          break;
        case "proof":
          proof = { seq: Number(row.seq), first_id: String(row.id), second_id: String(row.second_id) };
          break;
        case "at_seq":
          atSeq = { id: String(row.id), bytes: blobToBytes(row.bytes) };
          break;
        case "below":
          belowId = String(row.id);
          break;
        case "chain":
          chain = { next_seq: Number(row.seq), head: row.id === null ? null : String(row.id) };
          break;
        case "others":
          othersWaiting = true;
          break;
        case "dep":
          present?.add(String(row.id));
          break;
        case "rival":
          rivals.push({ arrival: Number(row.arrival), event: { id: String(row.id), bytes: blobToBytes(row.bytes) } });
          break;
      }
    }
    rivals.sort((a, b) => a.arrival - b.arrival);
    return { duplicate, proof, atSeq, belowId, chain, othersWaiting, present, rivals: rivals.map((r) => r.event) };
  }

  /** The ids among `ids` stored or held as a proof header (what
   * `isPresent` answers for one), in one query per 99 ids (#29915). */
  private async presentIds(ids: readonly string[]): Promise<Set<string>> {
    const present = new Set<string>();
    const unique = [...new Set(ids)];
    for (let i = 0; i < unique.length; i += HELD_IDS_PER_QUERY) {
      const chunk = unique.slice(i, i + HELD_IDS_PER_QUERY);
      const marks = numberedMarks(chunk.length);
      const { results } = await this.db
        .prepare(
          `SELECT id FROM bridge_events WHERE id IN (${marks})
           UNION SELECT id FROM bridge_proof_headers WHERE id IN (${marks})`,
        )
        .bind(...chunk)
        .all<{ id: unknown }>();
      for (const row of results) present.add(String(row.id));
    }
    return present;
  }

  private async isProofHeaderOf(author: string, id: string): Promise<boolean> {
    return (
      (await this.db
        .prepare("SELECT 1 AS x FROM bridge_proof_headers WHERE author = ? AND id = ?")
        .bind(author, id)
        .first()) !== null
    );
  }

  /** A held event's bytes: stored, a proof header, or waiting. */
  private async bytesOf(id: string): Promise<Uint8Array> {
    for (const table of ["bridge_events", "bridge_proof_headers", "bridge_waiting"]) {
      const row = await this.db.prepare(`SELECT bytes FROM ${table} WHERE id = ?`).bind(id).first<{ bytes: unknown }>();
      if (row !== null) return blobToBytes(row.bytes);
    }
    throw new Error(`proof header bytes missing for ${id}`);
  }

  private async storedCheckpoint(
    id: string,
  ): Promise<{ author: string; header: Uint8Array | null; seq: string | null } | null> {
    const row = await this.db
      .prepare("SELECT author, checkpoint_header, checkpoint_seq FROM bridge_events WHERE id = ?")
      .bind(id)
      .first<{ author: unknown; checkpoint_header: unknown; checkpoint_seq: unknown }>();
    if (row === null) return null;
    return {
      author: String(row.author),
      header: row.checkpoint_header ? blobToBytes(row.checkpoint_header) : null,
      seq: (row.checkpoint_seq as string | null) ?? null,
    };
  }

  private leaveWaiting(id: string): D1BoundStatement[] {
    return [
      this.db.prepare("DELETE FROM bridge_waiting WHERE id = ?").bind(id),
      this.db.prepare("DELETE FROM bridge_waiting_by_dep WHERE id = ?").bind(id),
    ];
  }

  /** An id became present: it stops being a dependency anywhere. */
  private markPresent(id: string): D1BoundStatement[] {
    return [this.db.prepare("DELETE FROM bridge_waiting_by_dep WHERE dep = ?").bind(id)];
  }

  /** `lowestProof` and `chainHead` for one author, in one query. */
  private async appendState(author: string): Promise<{ proof: { seq: number } | null; head: D1ChainHead }> {
    const row = await this.db
      .prepare(
        `SELECT (SELECT seq FROM bridge_forks WHERE author = ? ORDER BY seq ASC LIMIT 1) AS proof_seq,
                c.next_seq AS next_seq, c.head AS head
           FROM (SELECT 1) LEFT JOIN bridge_chains c ON c.author = ?`,
      )
      .bind(author, author)
      .first<{ proof_seq: unknown; next_seq: unknown; head: unknown }>();
    const proof = row === null || row.proof_seq === null ? null : { seq: Number(row.proof_seq) };
    const head: D1ChainHead =
      row === null || row.next_seq === null
        ? { next_seq: 0, head: null }
        : { next_seq: Number(row.next_seq), head: (row.head as string | null) ?? null };
    return { proof, head };
  }
  private async lowestProof(author: string): Promise<{ seq: number } | null> {
    const row = await this.db
      .prepare("SELECT seq FROM bridge_forks WHERE author = ? ORDER BY seq ASC LIMIT 1")
      .bind(author)
      .first<{ seq: unknown }>();
    return row === null ? null : { seq: Number(row.seq) };
  }

  async chainHead(author: string): Promise<D1ChainHead> {
    const row = await this.db
      .prepare("SELECT next_seq, head FROM bridge_chains WHERE author = ?")
      .bind(author)
      .first<{ next_seq: unknown; head: unknown }>();
    if (row === null) return { next_seq: 0, head: null };
    return { next_seq: Number(row.next_seq), head: (row.head as string | null) ?? null };
  }
}
