// The hosted bridge store: pkgs/id's native ingest semantics
// (crates/id-events event_store::ingest + id-store waiting) mirrored
// onto the Durable Object's SQLite, the same mirror the #2276 proof
// of concept validated (tests/bridge_poc.rs `HostedStore`).
//
// The store is a chain store, not a snapshot: it keeps every stored
// event's original signed bytes, the fork proofs (two header byte
// strings per frozen point — the evidence, not a verdict), the proof
// headers' presence, and the waiting pool with its dependency edges.
// The applied prefix of an author's chain is derived from stored
// events and the lowest fork proof, so arrival order cannot change
// the result. Nothing here assigns order, re-signs, or vouches for
// content: it holds signed objects and proof-carrying evidence,
// exactly the bridge's contract from the #2046 investigation.
//
// The membership layer that voids stored bodies natively is not part
// of this store (it needs bodies and group resolution); presence —
// what dependency and fork decisions turn on — is unaffected.
//
// Oracle: the native decision procedure, transcribed step for step in
// `decide`; test/bridge-store.test.ts and the session acceptance
// tests compare this store's canonical shape against the semantics
// the Rust proof of concept pins.

import { assertVerifiedBridgeBatch, type VerifiedBridgeBatch } from "./bridge-auth.ts";
import { bytesToHex } from "./ed25519.ts";
import { decodeEvent, parseEvent, type SignedEvent } from "./event.ts";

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

import { CONSUMER_SCHEMA } from "./log-consumers.ts";

export interface SqlStorageLike {
  exec(
    query: string,
    ...params: (string | number | bigint | boolean | null | ArrayBuffer | Uint8Array)[]
  ): { toArray(): Record<string, unknown>[] };
}

/** Sequence numbers per range-index bucket, as a shift (#29782). */
export const RANGE_BUCKET_SHIFT = 8;

/** Eight hex digits of `col` from 1-based `start`, as an integer. */
export function hexWord(col: string, start: number): string {
  const terms: string[] = [];
  for (let k = 0; k < 8; k++) {
    terms.push(`(instr('0123456789abcdef', substr(${col}, ${start + k}, 1)) - 1) * ${16 ** (7 - k)}`);
  }
  return `(${terms.join(" + ")})`;
}

/** XOR `delta`'s id into its range bucket (#29782): the first 16
 * bytes of the id, the part a range fingerprint takes, as four 32-bit
 * words. `a XOR b` is written `(a | b) - (a & b)`, so no read comes
 * first. Adding and removing are the same update with `delta` +1 or
 * -1. */
function rangeBucketUpsert(author: string, seq: string, id: string, delta: string): string {
  return `INSERT INTO bridge_range_buckets (author, bucket, count, fa, fb, fc, fd)
     SELECT ${author}, ${seq} >> ${RANGE_BUCKET_SHIFT}, ${delta}, ${hexWord(id, 1)}, ${hexWord(id, 9)}, ${hexWord(id, 17)}, ${hexWord(id, 25)} WHERE true
     ON CONFLICT (author, bucket) DO UPDATE SET count = count + excluded.count, ${RANGE_XOR_SET}`;
}

/** The four 32-bit words of an id's first 16 bytes. */
export function idWords(id: string): [number, number, number, number] {
  return [0, 8, 16, 24].map((o) => Number.parseInt(id.slice(o, o + 8), 16)) as [number, number, number, number];
}

const RANGE_XOR_SET = ["fa", "fb", "fc", "fd"]
  .map((c) => `${c} = (${c} | excluded.${c}) - (${c} & excluded.${c})`)
  .join(", ");

/** `rangeBucketUpsert` with its values bound, for a proof header that
 * is new to the sync set. */
const RANGE_HEADER_ADD = `INSERT INTO bridge_range_buckets (author, bucket, count, fa, fb, fc, fd)
   SELECT ?, ?, 1, ?, ?, ?, ?
    WHERE ? NOT IN (SELECT id FROM bridge_events) AND ? NOT IN (SELECT id FROM bridge_proof_headers)
      AND ? NOT IN (SELECT id FROM bridge_waiting)
   ON CONFLICT (author, bucket) DO UPDATE SET count = count + excluded.count, ${RANGE_XOR_SET}`;

const notStored = (id: string) => `${id} NOT IN (SELECT id FROM bridge_events)`;
const notHeader = (id: string) => `${id} NOT IN (SELECT id FROM bridge_proof_headers)`;
const notWaiting = (id: string) => `${id} NOT IN (SELECT id FROM bridge_waiting)`;

/** The range index (#29782): each bucket's count and XOR fingerprint
 * over the sync set, kept as ids enter and leave the union of stored,
 * proof-header and waiting events. Stored and waiting events move it
 * by trigger; a proof header has no position column here, so
 * `recordFork` moves it. Not migrated: a store without its ready row
 * rebuilds it. */
export const RANGE_INDEX_SCHEMA: string[] = [
  `CREATE TABLE IF NOT EXISTS bridge_range_buckets (
     author TEXT NOT NULL, bucket INTEGER NOT NULL, count INTEGER NOT NULL,
     fa INTEGER NOT NULL, fb INTEGER NOT NULL, fc INTEGER NOT NULL, fd INTEGER NOT NULL,
     PRIMARY KEY (author, bucket))`,
  `CREATE TABLE IF NOT EXISTS bridge_range_index_state (k TEXT PRIMARY KEY)`,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_events_ins AFTER INSERT ON bridge_events
     WHEN ${notWaiting("NEW.id")} AND ${notHeader("NEW.id")} BEGIN
     ${rangeBucketUpsert("NEW.author", "NEW.seq", "NEW.id", "1")}; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_events_del AFTER DELETE ON bridge_events
     WHEN ${notWaiting("OLD.id")} AND ${notHeader("OLD.id")} BEGIN
     ${rangeBucketUpsert("OLD.author", "OLD.seq", "OLD.id", "-1")}; END`,
  // INSERT OR REPLACE removes the old row without a delete trigger, so
  // the row it replaces leaves first.
  `CREATE TRIGGER IF NOT EXISTS bridge_range_waiting_pre BEFORE INSERT ON bridge_waiting
     WHEN EXISTS (SELECT 1 FROM bridge_waiting WHERE id = NEW.id) AND ${notStored("NEW.id")} AND ${notHeader("NEW.id")} BEGIN
     ${rangeBucketUpsert("NEW.author", "NEW.seq", "NEW.id", "-1")}; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_waiting_ins AFTER INSERT ON bridge_waiting
     WHEN ${notStored("NEW.id")} AND ${notHeader("NEW.id")} BEGIN
     ${rangeBucketUpsert("NEW.author", "NEW.seq", "NEW.id", "1")}; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_waiting_del AFTER DELETE ON bridge_waiting
     WHEN ${notStored("OLD.id")} AND ${notHeader("OLD.id")} BEGIN
     ${rangeBucketUpsert("OLD.author", "OLD.seq", "OLD.id", "-1")}; END`,
];

/** XOR of a 32-bit integer column across a group, in SQL, which has
 * no XOR aggregate: each bit is set where an odd number of rows set
 * it. */
export function xorAggregate(col: string): string {
  const bits: string[] = [];
  for (let b = 0; b < 32; b++) bits.push(`((SUM((${col} >> ${b}) & 1) % 2) << ${b})`);
  return `(${bits.join(" + ")})`;
}

/** Recomputes the range buckets of the authors in `[from, to)` from
 * the sync set in one statement (#29782 slice 3b), after the caller
 * deletes theirs. One statement sees one state, so a write cannot land
 * between the read and the write, as it could for a rebuild that
 * reads in one call and writes in another. */
export const RANGE_REBUILD_AUTHORS = `INSERT INTO bridge_range_buckets (author, bucket, count, fa, fb, fc, fd)
  SELECT author, seq >> ${RANGE_BUCKET_SHIFT}, COUNT(*), ${xorAggregate("fa")}, ${xorAggregate("fb")}, ${xorAggregate("fc")}, ${xorAggregate("fd")}
    FROM (SELECT author, seq, ${hexWord("id", 1)} AS fa, ${hexWord("id", 9)} AS fb, ${hexWord("id", 17)} AS fc, ${hexWord("id", 25)} AS fd
            FROM (SELECT author, seq, id FROM bridge_events WHERE author >= ?1 AND author < ?2
                  UNION SELECT author, seq, id FROM bridge_proof_headers WHERE author >= ?1 AND author < ?2
                  UNION SELECT author, seq, id FROM bridge_waiting WHERE author >= ?1 AND author < ?2))
   GROUP BY author, seq >> ${RANGE_BUCKET_SHIFT}`;

/** The DO rebuild's statement (#29782): stored and waiting events
 * only, since the DO's proof header table has no position columns;
 * `rebuildRangeIndex` adds the headers after it. */
const DO_RANGE_REBUILD = `INSERT INTO bridge_range_buckets (author, bucket, count, fa, fb, fc, fd)
  SELECT author, seq >> ${RANGE_BUCKET_SHIFT}, COUNT(*), ${xorAggregate("fa")}, ${xorAggregate("fb")}, ${xorAggregate("fc")}, ${xorAggregate("fd")}
    FROM (SELECT author, seq, ${hexWord("id", 1)} AS fa, ${hexWord("id", 9)} AS fb, ${hexWord("id", 17)} AS fc, ${hexWord("id", 25)} AS fd
            FROM (SELECT author, seq, id FROM bridge_events UNION SELECT author, seq, id FROM bridge_waiting))
   GROUP BY author, seq >> ${RANGE_BUCKET_SHIFT}`;

/** A proof header's part of a rebuild: in the sync set unless it is
 * also stored or waiting, which the statement above counted. */
const RANGE_REBUILD_HEADER = `INSERT INTO bridge_range_buckets (author, bucket, count, fa, fb, fc, fd)
   SELECT ?, ?, 1, ?, ?, ?, ?
    WHERE ? NOT IN (SELECT id FROM bridge_events) AND ? NOT IN (SELECT id FROM bridge_waiting)
   ON CONFLICT (author, bucket) DO UPDATE SET count = count + excluded.count, ${RANGE_XOR_SET}`;

/** The range index for the D1 store (#29782 slice 3): its proof
 * header table has author and seq, so headers move the index by
 * trigger too. */
export const D1_RANGE_INDEX_SCHEMA: string[] = [
  ...RANGE_INDEX_SCHEMA,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_headers_ins AFTER INSERT ON bridge_proof_headers
     WHEN ${notStored("NEW.id")} AND ${notWaiting("NEW.id")} BEGIN
     ${rangeBucketUpsert("NEW.author", "NEW.seq", "NEW.id", "1")}; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_headers_del AFTER DELETE ON bridge_proof_headers
     WHEN ${notStored("OLD.id")} AND ${notWaiting("OLD.id")} BEGIN
     ${rangeBucketUpsert("OLD.author", "OLD.seq", "OLD.id", "-1")}; END`,
];

/** The range buckets of a sync set, computed directly. */
export function computeRangeBuckets(entries: { author: string; seq: number; id: string }[]): RangeBucket[] {
  const byKey = new Map<string, RangeBucket>();
  for (const e of entries) {
    const bucket = Math.floor(e.seq / 2 ** RANGE_BUCKET_SHIFT);
    const k = `${e.author}/${bucket}`;
    let b = byKey.get(k);
    if (!b) {
      b = { author: e.author, bucket, count: 0, fp: [0, 0, 0, 0] };
      byKey.set(k, b);
    }
    b.count += 1;
    const w = idWords(e.id);
    for (let i = 0; i < 4; i++) b.fp[i] = (b.fp[i] ^ w[i]) >>> 0;
  }
  return [...byKey.values()].sort((a, b) => (a.author < b.author ? -1 : a.author > b.author ? 1 : a.bucket - b.bucket));
}

/** One range-index bucket: its count and fingerprint words. */
export interface RangeBucket {
  author: string;
  bucket: number;
  count: number;
  fp: [number, number, number, number];
}

/** #29927: the stored-event count, in a one-row table kept by
 * triggers and seeded once from the rows already stored, so a paged
 * export's watermark is one row read, not a count of every stored
 * event on every page. Its own table, not a metadata row: a migration
 * target must start with empty metadata, and its triggers count the
 * events the import writes. Both stores use it. */
export const EVENT_COUNT_SCHEMA: readonly string[] = [
  `CREATE TABLE IF NOT EXISTS bridge_event_count (k INTEGER PRIMARY KEY CHECK (k = 1), n INTEGER NOT NULL)`,
  `CREATE TRIGGER IF NOT EXISTS bridge_count_events_ins AFTER INSERT ON bridge_events BEGIN
     UPDATE bridge_event_count SET n = n + 1 WHERE k = 1; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_count_events_del AFTER DELETE ON bridge_events BEGIN
     UPDATE bridge_event_count SET n = n - 1 WHERE k = 1; END`,
  // Counts the rows only when the table is new: the schema runs again
  // on every start.
  `INSERT INTO bridge_event_count (k, n)
     SELECT 1, (SELECT COUNT(*) FROM bridge_events) WHERE NOT EXISTS (SELECT 1 FROM bridge_event_count)`,
];

/** Each author's highest position across stored events, fork proofs
 * and the waiting pool, computed from the rows: the source the kept
 * tops are built from, and what they must always equal. */
const AUTHOR_TOP_ROWS = `SELECT a.author AS author, MAX(
     COALESCE((SELECT MAX(seq) FROM bridge_events e WHERE e.author = a.author), -1),
     COALESCE((SELECT MAX(seq) FROM bridge_forks f WHERE f.author = a.author), -1),
     COALESCE((SELECT MAX(seq) FROM bridge_waiting w WHERE w.author = a.author), -1)) AS top
   FROM (SELECT author FROM bridge_events UNION SELECT author FROM bridge_forks
         UNION SELECT author FROM bridge_waiting) a`;

/** One author's top recomputed after a row of theirs left: the row
 * goes when nothing of theirs is left. */
function authorTopRecompute(author: string): string {
  return `DELETE FROM bridge_author_tops WHERE author = ${author};
     INSERT INTO bridge_author_tops (author, top)
       SELECT author, top FROM (SELECT ${author} AS author, MAX(
         COALESCE((SELECT MAX(seq) FROM bridge_events e WHERE e.author = ${author}), -1),
         COALESCE((SELECT MAX(seq) FROM bridge_forks f WHERE f.author = ${author}), -1),
         COALESCE((SELECT MAX(seq) FROM bridge_waiting w WHERE w.author = ${author}), -1)) AS top)
        WHERE top >= 0`;
}

/** Kept per-author tops (#30211): a pull page reads one row per author
 * from here instead of three index probes per author. Inserts raise an
 * author's top; a delete recomputes that author's alone. INSERT OR
 * REPLACE fires no delete trigger, but a replaced fork or waiting row
 * has the same author and position as its replacement, so the top is
 * unchanged. Not migrated: a store without its ready row builds it on
 * the first pull. */
/** The authors a pull page covers (#31335): from `from` (inclusive) to
 * `until` (exclusive), either open. The caller's positions are the
 * whole truth inside it, an author it does not list being pulled from
 * zero, so it need send only that window's positions. */
export interface PullWindow {
  from?: string;
  until?: string;
}

/** How many kept tops a pull page reads at a time (#31312). */
export const AUTHOR_TOPS_CHUNK = 512;

export const AUTHOR_TOPS_SCHEMA: string[] = [
  `CREATE TABLE IF NOT EXISTS bridge_author_tops (author TEXT PRIMARY KEY, top INTEGER NOT NULL)`,
  `CREATE TABLE IF NOT EXISTS bridge_author_tops_state (k TEXT PRIMARY KEY)`,
  ...["events", "forks", "waiting"].flatMap((t) => [
    `CREATE TRIGGER IF NOT EXISTS bridge_tops_${t}_ins AFTER INSERT ON bridge_${t} BEGIN
       INSERT INTO bridge_author_tops (author, top) VALUES (NEW.author, NEW.seq)
         ON CONFLICT (author) DO UPDATE SET top = MAX(top, excluded.top); END`,
    `CREATE TRIGGER IF NOT EXISTS bridge_tops_${t}_del AFTER DELETE ON bridge_${t} BEGIN
       ${authorTopRecompute("OLD.author")}; END`,
  ]),
];

/** A counter bumped by every change to the rows `heads()` reads
 * (chains, the waiting pool and proof ids), so a caller can tell the
 * heads are unchanged without reading them (#30258). */
const HEADS_VERSION_BUMP = `INSERT INTO bridge_heads_version (k, v) VALUES (1, 1)
       ON CONFLICT (k) DO UPDATE SET v = v + 1`;

// Its own table, not bridge_meta: it is local and never migrated, like
// the other kept state, so an imported store starts counting afresh.
export const HEADS_VERSION_SCHEMA: string[] = [
  "CREATE TABLE IF NOT EXISTS bridge_heads_version (k INTEGER PRIMARY KEY CHECK (k = 1), v INTEGER NOT NULL)",
  ...["chains", "waiting", "proof_ids"].flatMap((t) =>
    ["INSERT", "UPDATE", "DELETE"].map(
      (op) =>
        `CREATE TRIGGER IF NOT EXISTS bridge_heads_version_${t}_${op.toLowerCase()} AFTER ${op} ON bridge_${t} BEGIN
       ${HEADS_VERSION_BUMP}; END`,
    ),
  ),
];

/** `a XOR b` for the non-negative 32-bit words SQLite holds. */
const sqlXor = (a: string, b: string) => `((${a}) | (${b})) - ((${a}) & (${b}))`;

/** The whole range index folded into one row (#31302): the count and
 * XOR fingerprint of every bucket, kept by triggers on the bucket
 * table, so the opening flight of a session that is already in sync
 * reads one row instead of every bucket. The triggers only update the
 * row; `rangeTotal` seeds it from the buckets when it is missing, so a
 * bucket change before the seed is in the seed. Not migrated. */
export const RANGE_TOTAL_SCHEMA: string[] = [
  `CREATE TABLE IF NOT EXISTS bridge_range_total (
     k INTEGER PRIMARY KEY CHECK (k = 1), count INTEGER NOT NULL,
     fa INTEGER NOT NULL, fb INTEGER NOT NULL, fc INTEGER NOT NULL, fd INTEGER NOT NULL)`,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_total_ins AFTER INSERT ON bridge_range_buckets BEGIN
     UPDATE bridge_range_total SET count = count + NEW.count,
       ${["fa", "fb", "fc", "fd"].map((c) => `${c} = ${sqlXor(c, `NEW.${c}`)}`).join(", ")} WHERE k = 1; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_total_upd AFTER UPDATE ON bridge_range_buckets BEGIN
     UPDATE bridge_range_total SET count = count - OLD.count + NEW.count,
       ${["fa", "fb", "fc", "fd"].map((c) => `${c} = ${sqlXor(sqlXor(c, `OLD.${c}`), `NEW.${c}`)}`).join(", ")} WHERE k = 1; END`,
  `CREATE TRIGGER IF NOT EXISTS bridge_range_total_del AFTER DELETE ON bridge_range_buckets BEGIN
     UPDATE bridge_range_total SET count = count - OLD.count,
       ${["fa", "fb", "fc", "fd"].map((c) => `${c} = ${sqlXor(c, `OLD.${c}`)}`).join(", ")} WHERE k = 1; END`,
];

/** Seeds the kept total from the buckets, once: one statement, so it
 * sees one state of the bucket table, and the triggers carry every
 * later change. */
export const RANGE_TOTAL_SEED = `INSERT OR IGNORE INTO bridge_range_total (k, count, fa, fb, fc, fd)
  SELECT 1, COALESCE(SUM(count), 0), ${["fa", "fb", "fc", "fd"].map((c) => `COALESCE(${xorAggregate(c)}, 0)`).join(", ")}
    FROM bridge_range_buckets`;

/** The kept count, or a count of the rows where it is missing. */
export const EVENT_COUNT_READ = `SELECT COALESCE((SELECT n FROM bridge_event_count WHERE k = 1),
  (SELECT COUNT(*) FROM bridge_events)) AS n`;

export const BRIDGE_SCHEMA: string[] = [
  `CREATE TABLE IF NOT EXISTS bridge_events (
     author TEXT NOT NULL, seq INTEGER NOT NULL, id TEXT NOT NULL,
     bytes BLOB NOT NULL,
     checkpoint_header BLOB, checkpoint_seq TEXT,
     PRIMARY KEY (author, seq))`,
  `CREATE UNIQUE INDEX IF NOT EXISTS bridge_events_by_id ON bridge_events(id)`,
  `CREATE TABLE IF NOT EXISTS bridge_chains (
     author TEXT PRIMARY KEY, next_seq INTEGER NOT NULL,
     head TEXT, frozen INTEGER NOT NULL)`,
  `CREATE TABLE IF NOT EXISTS bridge_forks (
     author TEXT NOT NULL, seq INTEGER NOT NULL,
     first_id TEXT NOT NULL, second_id TEXT NOT NULL,
     PRIMARY KEY (author, seq))`,
  `CREATE TABLE IF NOT EXISTS bridge_proof_ids (
     id TEXT PRIMARY KEY, author TEXT NOT NULL)`,
  // #30211: an author's proof headers are read on every pull page and
  // range bucket that reaches the author; without this each read
  // scanned every fork's proof ids.
  `CREATE INDEX IF NOT EXISTS bridge_proof_ids_author ON bridge_proof_ids(author)`,
  `CREATE TABLE IF NOT EXISTS bridge_proof_headers (
     id TEXT PRIMARY KEY, bytes BLOB NOT NULL)`,
  `CREATE TABLE IF NOT EXISTS bridge_waiting (
     id TEXT PRIMARY KEY, author TEXT NOT NULL, seq INTEGER NOT NULL,
     bytes BLOB NOT NULL,
     arrived_at INTEGER NOT NULL, arrival INTEGER NOT NULL,
     deps TEXT NOT NULL, parked INTEGER NOT NULL,
     checkpoint_header BLOB, checkpoint_seq TEXT)`,
  `CREATE INDEX IF NOT EXISTS bridge_waiting_author_seq ON bridge_waiting(author, seq)`,
  // #29890: the release drain and the expiry read only what they
  // need, not the whole waiting set (up to 8192 rows) on every append.
  `CREATE INDEX IF NOT EXISTS bridge_waiting_ready ON bridge_waiting(arrival) WHERE parked = 0 AND deps = '[]'`,
  `CREATE INDEX IF NOT EXISTS bridge_waiting_by_age ON bridge_waiting(arrived_at)`,
  `CREATE TABLE IF NOT EXISTS bridge_waiting_by_dep (
     dep TEXT NOT NULL, id TEXT NOT NULL, PRIMARY KEY (dep, id))`,
  `CREATE INDEX IF NOT EXISTS bridge_waiting_by_dep_id ON bridge_waiting_by_dep(id)`,
  `CREATE TABLE IF NOT EXISTS bridge_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)`,
  ...EVENT_COUNT_SCHEMA,
  // #22870 slice 1: a dense tenant-wide commit order over the log, for
  // fan-out readers (design doc/2026-12-23T21-08-00Z_design_hosted_
  // journal_fanout_cursors). Local commit metadata only: never signed,
  // never part of peer sync.
  `CREATE TABLE IF NOT EXISTS bridge_log_offsets (
     log_offset INTEGER PRIMARY KEY,
     author TEXT NOT NULL, seq INTEGER NOT NULL,
     kind TEXT NOT NULL CHECK (kind IN ('event', 'fork')),
     UNIQUE (author, seq, kind))`,
  // #22870 slice 2: consumer-group cursors live beside the log.
  ...CONSUMER_SCHEMA,
  ...RANGE_INDEX_SCHEMA,
  ...RANGE_TOTAL_SCHEMA,
  ...AUTHOR_TOPS_SCHEMA,
  ...HEADS_VERSION_SCHEMA,
];

/** One entry of the log's commit order (#22870). */
export interface LogOffset {
  offset: number;
  author: string;
  seq: number;
  kind: "event" | "fork";
}

/** Entries the backfill numbers per ingest batch, so a large existing
 * log is numbered across many batches instead of inside one. */
export const LOG_OFFSET_BACKFILL_PAGE = 256;

export interface WaitingLimits {
  perAuthor: number;
  total: number;
  maxAgeMs: number;
}

/** crates/id-core waiting::WaitingLimits::default. */
export const DEFAULT_WAITING_LIMITS: WaitingLimits = {
  perAuthor: 256,
  total: 8192,
  maxAgeMs: 7 * 24 * 3600 * 1000,
};

export type IngestOutcome =
  | { kind: "accepted"; id: string; released: string[] }
  | { kind: "duplicate"; id: string }
  | { kind: "fork"; author: string; seq: number }
  | { kind: "waiting"; id: string }
  | { kind: "refused"; reason: "malformed" | "frozen" | "waiting_full"; message: string };

export interface ChainState {
  next_seq: number;
  head: string | null;
  frozen: boolean;
}

/** Durable report of a fork the chain store refused to choose between. */
export interface ConflictReport {
  id: string;
  author: string;
  seq: number;
  event_ids: [string, string];
}

export interface HeldEvent {
  author: string;
  seq: number;
  id: string;
  bytes: Uint8Array;
}

type Decision =
  | { t: "duplicate" }
  | { t: "refuse"; reason: "frozen" | "malformed"; message: string }
  | { t: "fork"; first: { id: string; bytes: Uint8Array }; second: { id: string; bytes: Uint8Array } }
  | { t: "wait"; deps: string[] }
  | { t: "park" }
  | { t: "store" };

interface WaitingRow {
  id: string;
  author: string;
  seq: number;
  bytes: Uint8Array;
  arrived_at: number;
  arrival: number;
  deps: string[];
  parked: boolean;
  checkpoint_header: Uint8Array | null;
  checkpoint_seq: string | null;
}

function blobBytes(value: unknown): Uint8Array {
  if (value instanceof Uint8Array) return value;
  if (value instanceof ArrayBuffer) return new Uint8Array(value);
  if (Array.isArray(value)) return new Uint8Array(value as number[]);
  throw new Error("blob column did not return bytes");
}

function twoLowest(candidates: { id: string; bytes: Uint8Array }[]): {
  first: { id: string; bytes: Uint8Array };
  second: { id: string; bytes: Uint8Array };
} {
  const byId = new Map<string, { id: string; bytes: Uint8Array }>();
  for (const c of candidates) byId.set(c.id, c);
  const sorted = [...byId.values()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));
  return { first: sorted[0], second: sorted[1] };
}

/** Named authors up to this many are read one key each by `heads`;
 * locally, 1,024 keyed reads took a fifth of one 20,000-chain scan. */
export const HEADS_BY_KEY_MAX = 4096;

export class BridgeStore {
  private offsetsBackfilled = false;
  private authorTopsReady = false;

  constructor(
    private sql: SqlStorageLike,
    private limits: WaitingLimits = DEFAULT_WAITING_LIMITS,
  ) {}

  // ----- commit order (#22870) -------------------------------------

  /** Whether every entry has its offset. Readers of the commit order
   * must wait until it is, because the backfill fills offsets below
   * ones that appends already took. */
  logOffsetsReady(): boolean {
    if (this.offsetsBackfilled) return true;
    const meta = this.backfillMeta();
    if (meta === null) return false;
    this.offsetsBackfilled = meta.next > meta.end;
    return this.offsetsBackfilled;
  }

  /** The highest offset taken so far (0 for an empty log). */
  logHead(): number {
    const rows = this.sql.exec("SELECT value FROM bridge_meta WHERE key = 'log_offset'").toArray();
    return rows.length > 0 ? Number(rows[0].value) : 0;
  }

  /** The first offset after the range reserved for entries that were
   * in the log before offsets existed, minus one (0 when none were). */
  logReservedEnd(): number {
    return this.backfillMeta()?.end ?? 0;
  }

  /** Each consumer group's cursor, for the D1 rehome to carry over. */
  consumerGroupCursors(): { group: string; committed: number }[] {
    return this.sql
      .exec("SELECT group_id, committed FROM bridge_consumer_groups ORDER BY group_id")
      .toArray()
      .map((r) => ({ group: String(r.group_id), committed: Number(r.committed) }));
  }

  /** Commit-order entries after `after`, oldest first. */
  logOffsetsAfter(after: number, limit = 500): LogOffset[] {
    return this.sql
      .exec(
        "SELECT log_offset, author, seq, kind FROM bridge_log_offsets WHERE log_offset > ? ORDER BY log_offset LIMIT ?",
        after,
        limit,
      )
      .toArray()
      .map((r) => ({
        offset: Number(r.log_offset),
        author: String(r.author),
        seq: Number(r.seq),
        kind: r.kind === "fork" ? "fork" : "event",
      }));
  }

  /** Number up to `limit` of the entries that were in the log when the
   * offsets were reserved: events by (author, seq), then forks. Once
   * the reserved range is full, an entry still without an offset (one
   * that a writer without offsets appended) takes a new one from the
   * head instead, so nothing is left out. Returns how many were
   * numbered and whether the backfill is done. */
  backfillLogOffsets(limit = LOG_OFFSET_BACKFILL_PAGE): { numbered: number; done: boolean } {
    let meta = this.backfillMeta();
    if (meta === null) {
      this.reserveLogOffsets();
      meta = this.backfillMeta();
      if (meta === null) return { numbered: 0, done: false };
    }
    let next = meta.next;
    let numbered = 0;
    for (const kind of ["event", "fork"] as const) {
      if (numbered >= limit) break;
      const table = kind === "event" ? "bridge_events" : "bridge_forks";
      const rows = this.sql
        .exec(
          `SELECT t.author, t.seq FROM ${table} t
             LEFT JOIN bridge_log_offsets o ON o.author = t.author AND o.seq = t.seq AND o.kind = ?
            WHERE o.log_offset IS NULL ORDER BY t.author, t.seq LIMIT ?`,
          kind,
          limit - numbered,
        )
        .toArray();
      for (const r of rows) {
        if (next <= meta.end) {
          this.sql.exec(
            "INSERT INTO bridge_log_offsets (log_offset, author, seq, kind) VALUES (?, ?, ?, ?)",
            next,
            String(r.author),
            Number(r.seq),
            kind,
          );
          next += 1;
        } else {
          this.assignLogOffset(String(r.author), Number(r.seq), kind);
        }
        numbered += 1;
      }
    }
    if (numbered < limit && next <= meta.end) {
      // Fewer entries than were reserved: a drain or a repair removed
      // some. The gap stays a gap; offsets are never reused.
      next = meta.end + 1;
    }
    this.sql.exec("UPDATE bridge_meta SET value = ? WHERE key = 'log_offset_backfill_next'", String(next));
    const done = next > meta.end && numbered < limit;
    if (done) this.offsetsBackfilled = true;
    return { numbered, done };
  }

  /** Reserve offsets 1..N for the N entries already in the log, once,
   * so appends number from N + 1 while the backfill pages through the
   * old ones. A fresh log reserves nothing (N = 0). The rows live in
   * bridge_meta, which a migration carries with bridge_log_offsets. */
  private reserveLogOffsets(): void {
    this.sql.exec(
      `INSERT OR IGNORE INTO bridge_meta (key, value)
         SELECT 'log_offset_backfill_end',
                CAST((SELECT COUNT(*) FROM bridge_events) + (SELECT COUNT(*) FROM bridge_forks) AS TEXT)`,
    );
    this.sql.exec("INSERT OR IGNORE INTO bridge_meta (key, value) VALUES ('log_offset_backfill_next', '1')");
    this.sql.exec(
      `INSERT OR IGNORE INTO bridge_meta (key, value)
         SELECT 'log_offset', value FROM bridge_meta WHERE key = 'log_offset_backfill_end'`,
    );
  }

  private backfillMeta(): { next: number; end: number } | null {
    const rows = this.sql
      .exec("SELECT key, value FROM bridge_meta WHERE key IN ('log_offset_backfill_next', 'log_offset_backfill_end')")
      .toArray();
    let next: number | null = null;
    let end: number | null = null;
    for (const r of rows) {
      if (r.key === "log_offset_backfill_next") next = Number(r.value);
      if (r.key === "log_offset_backfill_end") end = Number(r.value);
    }
    return next === null || end === null ? null : { next, end };
  }

  /** Give one entry the next offset, once: the counter moves only when
   * the entry has none yet, and the insert reads the moved counter. */
  private assignLogOffset(author: string, seq: number, kind: "event" | "fork"): void {
    this.sql.exec(
      `UPDATE bridge_meta SET value = CAST(CAST(value AS INTEGER) + 1 AS TEXT)
        WHERE key = 'log_offset'
          AND NOT EXISTS (SELECT 1 FROM bridge_log_offsets WHERE author = ? AND seq = ? AND kind = ?)`,
      author,
      seq,
      kind,
    );
    this.sql.exec(
      `INSERT OR IGNORE INTO bridge_log_offsets (log_offset, author, seq, kind)
         SELECT CAST(value AS INTEGER), ?, ?, ? FROM bridge_meta WHERE key = 'log_offset'`,
      author,
      seq,
      kind,
    );
  }

  // ----- reads -----------------------------------------------------

  chainOf(author: string): ChainState {
    const rows = this.sql.exec("SELECT next_seq, head, frozen FROM bridge_chains WHERE author = ?", author).toArray();
    if (rows.length === 0) return { next_seq: 0, head: null, frozen: false };
    return {
      next_seq: Number(rows[0].next_seq),
      head: (rows[0].head as string | null) ?? null,
      frozen: Number(rows[0].frozen) !== 0,
    };
  }

  /** Chain heads for the given authors (or every author the store
   * knows) — the HELLO announcement and the pull frontier source. */
  heads(authors?: string[]): { author: string; next_seq: number; head: string | null }[] {
    const list = authors ?? this.knownAuthors();
    if (list.length === 0) return [];
    if (list.length === 1) {
      const chain = this.chainOf(list[0]);
      return [{ author: list[0], next_seq: chain.next_seq, head: chain.head }];
    }
    // Named authors are read by key (#30246): a batch push's or a
    // resume's few authors were answered by reading every chain. Only
    // a list about as large as the store reads them all at once.
    if (authors !== undefined && authors.length <= HEADS_BY_KEY_MAX) {
      const seen = new Map<string, ChainState>();
      return authors.map((author) => {
        let chain = seen.get(author);
        if (chain === undefined) {
          chain = this.chainOf(author);
          seen.set(author, chain);
        }
        return { author, next_seq: chain.next_seq, head: chain.head };
      });
    }
    const byAuthor = this.allChains();
    return list.map((author) => {
      const chain = byAuthor.get(author);
      return { author, next_seq: chain?.next_seq ?? 0, head: chain?.head ?? null };
    });
  }

  private allChains(): Map<string, ChainState> {
    const map = new Map<string, ChainState>();
    for (const row of this.sql.exec("SELECT author, next_seq, head, frozen FROM bridge_chains").toArray()) {
      map.set(row.author as string, {
        next_seq: Number(row.next_seq),
        head: (row.head as string | null) ?? null,
        frozen: Number(row.frozen) !== 0,
      });
    }
    return map;
  }

  /** The heads version (#30258): it changes whenever `heads()` could,
   * and is null on a store that has not changed since it gained the
   * counter, where nothing can be told from it. */
  headsVersion(): string | null {
    const rows = this.sql.exec("SELECT v FROM bridge_heads_version WHERE k = 1").toArray();
    return rows.length === 0 ? null : String(rows[0].v);
  }

  /** Open fork reports, reconstructed from the tenant DB's fork proof rows.
   * No branch is selected: the report names both signed event IDs.
   * Given authors, only theirs, each read by the fork key (#30230). */
  conflictReports(authors?: readonly string[]): ConflictReport[] {
    const rows =
      authors === undefined
        ? this.sql.exec("SELECT author, seq, first_id, second_id FROM bridge_forks ORDER BY author, seq").toArray()
        : [...new Set(authors)]
            .sort()
            .flatMap((author) =>
              this.sql
                .exec("SELECT author, seq, first_id, second_id FROM bridge_forks WHERE author = ? ORDER BY seq", author)
                .toArray(),
            );
    return rows.map((row) => {
      const author = String(row.author);
      const seq = Number(row.seq);
      const event_ids = [String(row.first_id), String(row.second_id)].sort() as [string, string];
      return {
        id: `fork:${author}:${seq}:${event_ids[0]}:${event_ids[1]}`,
        author,
        seq,
        event_ids,
      };
    });
  }

  /** Whether any author has an applied event: the custody surface's
   * accepted test, read as one row instead of every chain (#30230). */
  hasAppliedChain(): boolean {
    return this.sql.exec("SELECT 1 AS x FROM bridge_chains WHERE next_seq > 0 LIMIT 1").toArray().length > 0;
  }

  /** Waiting event ids in arrival order: the order a replay must
   * hold them in to rebuild the same pool (#15538 rehome). */
  waitingByArrival(): string[] {
    return this.sql
      .exec("SELECT id FROM bridge_waiting ORDER BY arrival ASC")
      .toArray()
      .map((r) => r.id as string);
  }

  /** Events currently in the waiting pool (delivery pending: their
   * dependencies are unmet). Read by the custody surface (#19097). */
  waitingCount(): number {
    const rows = this.sql.exec("SELECT COUNT(*) AS n FROM bridge_waiting").toArray();
    return rows.length === 0 ? 0 : Number(rows[0].n);
  }

  knownAuthors(): string[] {
    const rows = this.sql
      .exec(
        // Every stored event's author has a chain row (refreshAuthor
        // runs on every store and fork), so bridge_events adds none and
        // is left out: a UNION over it read every event on each HELLO.
        `SELECT author FROM bridge_chains
       UNION SELECT author FROM bridge_waiting
       UNION SELECT author FROM bridge_proof_ids
       ORDER BY author`,
      )
      .toArray();
    return rows.map((r) => r.author as string);
  }

  isStored(id: string): boolean {
    return this.sql.exec("SELECT 1 AS x FROM bridge_events WHERE id = ?", id).toArray().length > 0;
  }

  isProofHeader(author: string, id: string): boolean {
    return (
      this.sql.exec("SELECT 1 AS x FROM bridge_proof_ids WHERE author = ? AND id = ?", author, id).toArray().length > 0
    );
  }

  /** present(native): stored, or a fork proof header. A waiting
   * event is not present. */
  isPresent(id: string): boolean {
    return (
      this.sql
        .exec(
          `SELECT 1 AS x FROM bridge_events WHERE id = ?
           UNION ALL
           SELECT 1 AS x FROM bridge_proof_ids WHERE id = ?
           LIMIT 1`,
          id,
          id,
        )
        .toArray().length > 0
    );
  }

  storedAt(author: string, seq: number): { id: string; bytes: Uint8Array } | null {
    const rows = this.sql
      .exec("SELECT id, bytes FROM bridge_events WHERE author = ? AND seq = ?", author, seq)
      .toArray();
    if (rows.length === 0) return null;
    return { id: rows[0].id as string, bytes: blobBytes(rows[0].bytes) };
  }

  /** The sync set (stored events, fork proof headers, and waiting
   * events — the bridge's set, see the design note) as range keys
   * and as fetchable held events. */
  syncEntries(): { author: string; seq: number; id: string }[] {
    // A set of keys, not a list of rows: an event that is both
    // stored and a fork proof header (the applied-then-forked case)
    // is one key, as in the native sync set.
    const byId = new Map<string, { author: string; seq: number; id: string }>();
    const add = (author: string, seq: number, id: string) => {
      if (!byId.has(id)) byId.set(id, { author, seq, id });
    };
    for (const r of this.sql.exec("SELECT author, seq, id FROM bridge_events").toArray()) {
      add(r.author as string, Number(r.seq), r.id as string);
    }
    // Every proof header, a superseded one included, as the native
    // sync set has it (#29766): a fork replaced by a lower pair keeps
    // the earlier pair's header, and a peer that advertises it must
    // find it here too, or the range never agrees.
    for (const h of this.proofHeaders()) add(h.author, h.seq, h.id);
    for (const r of this.sql.exec("SELECT author, seq, id FROM bridge_waiting").toArray()) {
      add(r.author as string, Number(r.seq), r.id as string);
    }
    return [...byId.values()];
  }

  /** Whether the range index covers the whole sync set (#29782). A
   * store that had a sync set before the index existed, or that a
   * migration filled, has none until `rebuildRangeIndex` runs. */
  rangeIndexReady(): boolean {
    return this.sql.exec("SELECT 1 AS x FROM bridge_range_index_state WHERE k = 'ready'").toArray().length > 0;
  }

  /** Recomputes the range index from the sync set and marks it ready. */
  rebuildRangeIndex(): void {
    // In SQL, so the rebuild holds no list of the sync set: stored and
    // waiting events in one statement, then each proof header (few)
    // from its signed bytes. Synchronous, so no write interleaves.
    this.sql.exec("DELETE FROM bridge_range_buckets");
    this.sql.exec(DO_RANGE_REBUILD);
    for (const h of this.proofHeaders()) {
      this.sql.exec(
        RANGE_REBUILD_HEADER,
        h.author,
        Math.floor(h.seq / 2 ** RANGE_BUCKET_SHIFT),
        ...idWords(h.id),
        h.id,
        h.id,
      );
    }
    this.sql.exec("INSERT OR IGNORE INTO bridge_range_index_state (k) VALUES ('ready')");
  }

  /** The sync-set keys of one range-index bucket (#29782): each id
   * once, as `syncEntries` lists it. */
  bucketKeys(author: string, bucket: number): { author: string; seq: number; id: string }[] {
    const from = bucket * 2 ** RANGE_BUCKET_SHIFT;
    const to = from + 2 ** RANGE_BUCKET_SHIFT;
    const byId = new Map<string, { author: string; seq: number; id: string }>();
    const add = (seq: number, id: string) => {
      if (!byId.has(id)) byId.set(id, { author, seq, id });
    };
    for (const table of ["bridge_events", "bridge_waiting"]) {
      for (const r of this.sql
        .exec(`SELECT seq, id FROM ${table} WHERE author = ? AND seq >= ? AND seq < ?`, author, from, to)
        .toArray()) {
        add(Number(r.seq), String(r.id));
      }
    }
    for (const h of this.proofHeaders(author)) if (h.seq >= from && h.seq < to) add(h.seq, h.id);
    return [...byId.values()];
  }

  /** The range index as `IndexedRangeParty` reads it, built first if
   * the store has none yet. */
  rangeIndex(): this {
    if (!this.rangeIndexReady()) {
      // An empty sync set needs no rebuild: the triggers kept it.
      const empty =
        this.sql
          .exec(
            "SELECT 1 AS x FROM bridge_events UNION ALL SELECT 1 FROM bridge_proof_headers UNION ALL SELECT 1 FROM bridge_waiting LIMIT 1",
          )
          .toArray().length === 0;
      if (empty) {
        // Clear anything the triggers kept before the index was whole.
        this.sql.exec("DELETE FROM bridge_range_buckets");
        this.sql.exec("INSERT OR IGNORE INTO bridge_range_index_state (k) VALUES ('ready')");
      } else {
        this.rebuildRangeIndex();
      }
    }
    return this;
  }

  /** The count and fingerprint of the whole range index, from its kept
   * row (#31302), seeded from the buckets first if it is missing. */
  rangeTotal(): { count: number; fp: [number, number, number, number] } {
    let rows = this.sql.exec("SELECT count, fa, fb, fc, fd FROM bridge_range_total WHERE k = 1").toArray();
    if (rows.length === 0) {
      // Synchronous, so no bucket write interleaves with the seed.
      this.sql.exec(RANGE_TOTAL_SEED);
      rows = this.sql.exec("SELECT count, fa, fb, fc, fd FROM bridge_range_total WHERE k = 1").toArray();
    }
    const r = rows[0]!;
    return { count: Number(r.count), fp: [Number(r.fa), Number(r.fb), Number(r.fc), Number(r.fd)] };
  }

  /** The range index's buckets with entries, in key order. */
  rangeBuckets(): RangeBucket[] {
    return this.sql
      .exec(
        "SELECT author, bucket, count, fa, fb, fc, fd FROM bridge_range_buckets WHERE count != 0 ORDER BY author, bucket",
      )
      .toArray()
      .map((r) => ({
        author: String(r.author),
        bucket: Number(r.bucket),
        count: Number(r.count),
        fp: [Number(r.fa), Number(r.fb), Number(r.fc), Number(r.fd)],
      }));
  }

  /** The range index's buckets with entries whose author is within
   * `from`..`to` (inclusive, null for no bound), in key order: what a
   * flight's compared ranges reach (#30222). */
  rangeBucketsWithin(from: string | null, to: string | null): RangeBucket[] {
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
    return this.sql
      .exec(
        `SELECT author, bucket, count, fa, fb, fc, fd FROM bridge_range_buckets WHERE ${where.join(" AND ")} ORDER BY author, bucket`,
        ...binds,
      )
      .toArray()
      .map((r) => ({
        author: String(r.author),
        bucket: Number(r.bucket),
        count: Number(r.count),
        fp: [Number(r.fa), Number(r.fb), Number(r.fc), Number(r.fd)],
      }));
  }

  /** The buckets where the index differs from a recomputation over
   * the sync set, by `author/bucket`: empty when the index is right. */
  checkRangeIndex(): string[] {
    const key = (b: RangeBucket) => `${b.author}/${b.bucket}`;
    const want = new Map(computeRangeBuckets(this.syncEntries()).map((b) => [key(b), b]));
    const have = new Map(this.rangeBuckets().map((b) => [key(b), b]));
    const wrong: string[] = [];
    for (const k of new Set([...want.keys(), ...have.keys()])) {
      const a = want.get(k);
      const b = have.get(k);
      if (!a || !b || a.count !== b.count || a.fp.some((w, i) => w !== b.fp[i])) wrong.push(k);
    }
    return wrong.sort();
  }

  /** The sync set beyond the caller's per-author frontiers, in
   * (author, seq, id) order, at most `maxEvents` entries with their
   * bytes, and whether more remain: the `/v1/bridge/pull` page, as
   * `D1BridgeStore.eventsFrom` serves it. Reads only the authors with
   * something at or past their frontier, by index, instead of the
   * whole sync set. */
  eventsFrom(
    positions: ReadonlyMap<string, number>,
    maxEvents: number,
    window: PullWindow = {},
  ): { events: HeldEvent[]; more: boolean } {
    if (!Number.isSafeInteger(maxEvents) || maxEvents < 1) throw new Error("maxEvents must be a positive integer");
    const until = window.until;
    const events: HeldEvent[] = [];
    // #31312: the kept tops are read a chunk at a time, in author
    // order, so a page that fills early reads only the authors it
    // reached, not every author the store holds.
    const chunks = this.authorTopChunks(AUTHOR_TOPS_CHUNK, window.from);
    for (let next = chunks.next(); !next.done; next = chunks.next()) {
      const { author, top } = next.value;
      // #31335: past the caller's window its positions are unknown, so
      // the page ends there and the caller sends the next window.
      if (until !== undefined && author >= until) return { events, more: true };
      const from = Math.max(0, positions.get(author) ?? 0);
      if (top < from) continue;
      const remaining = maxEvents - events.length;
      // Each id once, with its bytes from the table heldEvent would
      // read it from first: stored, then proof header, then waiting.
      // Proof headers carry their seq only in their bytes, and an
      // author has few, so they are read whole and merged in (#29766).
      const headers = this.proofHeaders(author).filter(
        (h) =>
          h.seq >= from && this.sql.exec("SELECT 1 AS x FROM bridge_events WHERE id = ?", h.id).toArray().length === 0,
      );
      const rows: Record<string, unknown>[] = this.sql
        .exec(
          `SELECT seq, id, bytes FROM bridge_events WHERE author = ? AND seq >= ?
           UNION ALL
           SELECT seq, id, bytes FROM bridge_waiting
            WHERE author = ? AND seq >= ?
              AND id NOT IN (SELECT id FROM bridge_events)
              AND id NOT IN (SELECT id FROM bridge_proof_headers)
           ORDER BY seq, id LIMIT ?`,
          author,
          from,
          author,
          from,
          remaining + 1 + headers.length,
        )
        .toArray();
      if (headers.length > 0) {
        rows.push(...headers.map((h) => ({ seq: h.seq, id: h.id, bytes: h.bytes })));
        rows.sort((a, b) => Number(a.seq) - Number(b.seq) || (String(a.id) < String(b.id) ? -1 : 1));
        rows.length = Math.min(rows.length, remaining + 1);
      }
      for (const row of rows) {
        if (events.length === maxEvents) return { events, more: true };
        events.push({ author, seq: Number(row.seq), id: String(row.id), bytes: blobBytes(row.bytes) });
      }
      if (events.length === maxEvents) {
        for (let later = chunks.next(); !later.done; later = chunks.next()) {
          if (until !== undefined && later.value.author >= until) return { events, more: true };
          if (later.value.top >= Math.max(0, positions.get(later.value.author) ?? 0)) return { events, more: true };
        }
        return { events, more: false };
      }
    }
    return { events, more: false };
  }

  /** Each author with something stored, forked or waiting, and their
   * highest position, in author order: the kept tops, built from the
   * rows first if this store has none yet. */
  authorTops(): { author: string; top: number }[] {
    return [...this.authorTopChunks()];
  }

  /** The kept tops in author order, read `chunk` rows at a time
   * (#31312), built from the rows first if this store has none yet. */
  *authorTopChunks(chunk = AUTHOR_TOPS_CHUNK, from?: string): Generator<{ author: string; top: number }> {
    this.ensureAuthorTops();
    let after: string | null = null;
    for (;;) {
      const rows: Record<string, unknown>[] =
        after === null
          ? this.sql
              .exec(
                "SELECT author, top FROM bridge_author_tops WHERE author >= ? ORDER BY author LIMIT ?",
                from ?? "",
                chunk,
              )
              .toArray()
          : this.sql
              .exec("SELECT author, top FROM bridge_author_tops WHERE author > ? ORDER BY author LIMIT ?", after, chunk)
              .toArray();
      for (const r of rows) yield { author: String(r.author), top: Number(r.top) };
      if (rows.length < chunk) return;
      after = String(rows[rows.length - 1]!.author);
    }
  }

  private ensureAuthorTops(): void {
    if (!this.authorTopsReady) {
      if (this.sql.exec("SELECT 1 AS x FROM bridge_author_tops_state WHERE k = 'ready'").toArray().length === 0) {
        // Synchronous, so no write interleaves with the build.
        this.sql.exec("DELETE FROM bridge_author_tops");
        this.sql.exec(
          `INSERT INTO bridge_author_tops (author, top) SELECT author, top FROM (${AUTHOR_TOP_ROWS}) WHERE top >= 0`,
        );
        this.sql.exec("INSERT OR IGNORE INTO bridge_author_tops_state (k) VALUES ('ready')");
      }
      this.authorTopsReady = true;
    }
  }

  /** The authors whose kept top differs from a recomputation over the
   * rows, by `author:kept:want`: empty when the kept tops are right. */
  checkAuthorTops(): string[] {
    const want = new Map(
      this.sql
        .exec(`SELECT author, top FROM (${AUTHOR_TOP_ROWS}) WHERE top >= 0`)
        .toArray()
        .map((r) => [String(r.author), Number(r.top)]),
    );
    const kept = new Map(this.authorTops().map((t) => [t.author, t.top]));
    const bad: string[] = [];
    for (const author of new Set([...want.keys(), ...kept.keys()])) {
      if (want.get(author) !== kept.get(author)) bad.push(`${author}:${kept.get(author)}:${want.get(author)}`);
    }
    return bad.sort();
  }

  /** Every proof header (an author's alone, given one) with the
   * position its signed bytes name. */
  private proofHeaders(author?: string): { author: string; seq: number; id: string; bytes: Uint8Array }[] {
    const rows =
      author === undefined
        ? this.sql
            .exec(
              "SELECT p.author AS author, h.id AS id, h.bytes AS bytes FROM bridge_proof_headers h JOIN bridge_proof_ids p ON p.id = h.id",
            )
            .toArray()
        : this.sql
            .exec(
              "SELECT p.author AS author, h.id AS id, h.bytes AS bytes FROM bridge_proof_headers h JOIN bridge_proof_ids p ON p.id = h.id WHERE p.author = ?",
              author,
            )
            .toArray();
    return rows.map((r) => {
      const bytes = blobBytes(r.bytes);
      return { author: String(r.author), seq: parseEvent(bytes).seq, id: String(r.id), bytes };
    });
  }

  heldEvent(id: string): HeldEvent | null {
    let rows = this.sql.exec("SELECT author, seq, bytes FROM bridge_events WHERE id = ?", id).toArray();
    if (rows.length > 0) {
      return { author: rows[0].author as string, seq: Number(rows[0].seq), id, bytes: blobBytes(rows[0].bytes) };
    }
    rows = this.sql.exec("SELECT bytes FROM bridge_proof_headers WHERE id = ?", id).toArray();
    if (rows.length > 0) {
      const parsed = parseEvent(blobBytes(rows[0].bytes));
      return { author: parsed.authorHex, seq: parsed.seq, id, bytes: parsed.bytes };
    }
    rows = this.sql.exec("SELECT author, seq, bytes FROM bridge_waiting WHERE id = ?", id).toArray();
    if (rows.length > 0) {
      return { author: rows[0].author as string, seq: Number(rows[0].seq), id, bytes: blobBytes(rows[0].bytes) };
    }
    return null;
  }

  heldEvents(): HeldEvent[] {
    return this.syncEntries()
      .map((e) => this.heldEvent(e.id))
      .filter((e): e is HeldEvent => e !== null);
  }

  /** The applied chain events — the graph itself, in (author, seq)
   * order. The §6 export set (export.ts) is exactly these: waiting
   * events are not yet graph objects (their dependencies are unmet)
   * and fork-proof headers are evidence about the graph, not part
   * of it, so neither is enumerated here. */
  appliedEvents(): HeldEvent[] {
    return this.sql
      .exec("SELECT author, seq, id, bytes FROM bridge_events ORDER BY author, seq")
      .toArray()
      .map((r) => ({
        author: r.author as string,
        seq: Number(r.seq),
        id: r.id as string,
        bytes: blobBytes(r.bytes),
      }));
  }

  /** Applied events after `cursor` in `(author, seq)` order, at most
   * `limit`, for a paged export (#29830), and how many there are. */
  appliedEventsAfter(cursor: { author: string; seq: number } | null, limit: number): HeldEvent[] {
    const rows =
      cursor === null
        ? this.sql
            .exec("SELECT author, seq, id, bytes FROM bridge_events ORDER BY author, seq LIMIT ?", limit)
            .toArray()
        : this.sql
            .exec(
              "SELECT author, seq, id, bytes FROM bridge_events WHERE author > ? OR (author = ? AND seq > ?) ORDER BY author, seq LIMIT ?",
              cursor.author,
              cursor.author,
              cursor.seq,
              limit,
            )
            .toArray();
    return rows.map((r) => ({
      author: String(r.author),
      seq: Number(r.seq),
      id: String(r.id),
      bytes: blobBytes(r.bytes),
    }));
  }

  /** Stored events, from the trigger-kept count (#29927). */
  appliedCount(): number {
    return Number(this.sql.exec(EVENT_COUNT_READ).toArray()[0].n);
  }

  /** Bytes stored by this store, for the storage ceiling. */
  storedBytes(): number {
    const rows = this.sql
      .exec(
        `SELECT
         (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_events) AS events,
         (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_waiting) AS waiting,
         (SELECT COALESCE(SUM(LENGTH(bytes)), 0) FROM bridge_proof_headers) AS proofs`,
      )
      .toArray();
    return Number(rows[0].events) + Number(rows[0].waiting) + Number(rows[0].proofs);
  }

  /** The canonical shape tests compare across stores and against
   * replay: chains, the applied event ids per author, the waiting
   * ids, and the fork proofs. A pure function of what arrived. */
  canonical(): {
    chains: Record<string, ChainState>;
    applied: Record<string, string[]>;
    waiting: string[];
    proofs: string[];
  } {
    const chains: Record<string, ChainState> = {};
    const applied: Record<string, string[]> = {};
    const chainMap = this.allChains();
    for (const author of this.knownAuthors()) {
      const chain = chainMap.get(author) ?? { next_seq: 0, head: null, frozen: false };
      chains[author] = chain;
      if (chain.next_seq <= 0) {
        applied[author] = [];
        continue;
      }
      applied[author] = this.sql
        .exec("SELECT id FROM bridge_events WHERE author = ? AND seq < ? ORDER BY seq ASC", author, chain.next_seq)
        .toArray()
        .map((r) => r.id as string);
    }
    const waiting = this.sql
      .exec("SELECT id FROM bridge_waiting ORDER BY id")
      .toArray()
      .map((r) => r.id as string);
    const proofs = this.sql
      .exec("SELECT author, seq, first_id, second_id FROM bridge_forks ORDER BY author, seq")
      .toArray()
      .map((r) => `${r.author}:${Number(r.seq)}:${r.first_id}:${r.second_id}`);
    return { chains, applied, waiting, proofs };
  }

  // ----- ingest ----------------------------------------------------

  /** One batch, decided in order (the native ingest_batch). Entries
   * are verified events, or a decode refusal recorded in place. */
  ingestBatch(entries: (SignedEvent | { malformed: string })[], nowMs: number): IngestOutcome[] {
    if (!this.logOffsetsReady()) this.backfillLogOffsets();
    this.expire(nowMs);
    const outcomes: IngestOutcome[] = [];
    for (const entry of entries) {
      if ("malformed" in entry) {
        outcomes.push({ kind: "refused", reason: "malformed", message: entry.malformed });
        continue;
      }
      outcomes.push(this.ingestOne(entry, nowMs));
    }
    return outcomes;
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

  private ingestOne(event: SignedEvent, nowMs: number): IngestOutcome {
    const decision = this.decide(event);
    switch (decision.t) {
      case "duplicate":
        return { kind: "duplicate", id: event.id };
      case "refuse":
        return { kind: "refused", reason: decision.reason, message: decision.message };
      case "fork": {
        this.storeFork(event.authorHex, event.seq, decision.first, decision.second);
        this.refreshAuthor(event.authorHex);
        const released: string[] = [];
        this.drain(nowMs, released);
        return { kind: "fork", author: event.authorHex, seq: event.seq };
      }
      case "store": {
        this.storeEvent(event);
        this.markPresent(event.id);
        this.refreshAuthor(event.authorHex);
        const released: string[] = [];
        this.drain(nowMs, released);
        return { kind: "accepted", id: event.id, released };
      }
      case "wait":
      case "park": {
        const held = this.hold(event, decision.t === "wait" ? decision.deps : [], decision.t === "park", nowMs);
        if (held === "full") {
          return {
            kind: "refused",
            reason: "waiting_full",
            message: "the waiting set is full",
          };
        }
        return { kind: "waiting", id: event.id };
      }
    }
  }

  /** The native decision procedure (ingest.rs `decide_in`), step for
   * step. Reads only; the caller applies the decision. */
  private decide(event: SignedEvent): Decision {
    const author = event.authorHex;
    // (1) Already stored, or itself a fork proof header: a duplicate.
    if (this.isStored(event.id) || this.isProofHeader(author, event.id)) {
      return { t: "duplicate" };
    }
    const proof = this.lowestProof(author);
    // (2) Conflicts at this position: a stored event, or a held rival.
    const conflicts: { id: string; bytes: Uint8Array }[] = [];
    const stored = this.storedAt(author, event.seq);
    if (stored && stored.id !== event.id) conflicts.push(stored);
    for (const rival of this.heldRivals(author, event.seq, event.id)) {
      conflicts.push({ id: rival.id, bytes: rival.bytes });
    }
    if (proof) {
      if (event.seq > proof.seq) {
        return {
          t: "refuse",
          reason: "frozen",
          message: `the author's chain is frozen at sequence ${proof.seq}`,
        };
      }
      if (event.seq === proof.seq) {
        // The contest is among everything known at the fork point:
        // the proof pair, any stored or held rival, and this event.
        const pair = twoLowest([
          ...conflicts,
          { id: proof.first_id, bytes: this.bytesOf(proof.first_id) },
          { id: proof.second_id, bytes: this.bytesOf(proof.second_id) },
          { id: event.id, bytes: event.bytes },
        ]);
        if (pair.first.id === proof.first_id && pair.second.id === proof.second_id) {
          return {
            t: "refuse",
            reason: "frozen",
            message: `the author's chain is frozen at sequence ${proof.seq}`,
          };
        }
        return { t: "fork", first: pair.first, second: pair.second };
      }
    }
    // (3) A conflict at an unfrozen position: the two lowest IDs are
    // the fork proof; the rest are refused by the freeze from now on.
    if (conflicts.length > 0) {
      const pair = twoLowest([...conflicts, { id: event.id, bytes: event.bytes }]);
      return { t: "fork", first: pair.first, second: pair.second };
    }
    // (4) Dependencies: `after` hashes that are not present.
    const waits: string[] = [];
    for (const dep of event.afterHex) {
      if (!this.isPresent(dep)) waits.push(dep);
    }
    // (5) A session checkpoint depends on its predecessor, which
    // must be the previous segment of the same session.
    if (event.checkpoint && event.checkpoint.prev) {
      const prevHex = bytesToHex(event.checkpoint.prev);
      const storedPrev = this.storedCheckpoint(prevHex);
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
      } else if (this.isPresent(prevHex)) {
        return { t: "park" };
      } else {
        waits.push(prevHex);
      }
    }
    // (6) The backlink must name the stored event just below.
    if (event.seq > 0) {
      const below = this.storedAt(author, event.seq - 1);
      const linked = below !== null && below.id === event.backlinkHex;
      if (!linked) {
        if (event.backlinkHex && !this.isPresent(event.backlinkHex)) {
          waits.push(event.backlinkHex);
        } else {
          // Present somewhere else, or itself a proof header: the
          // chain can never link through it. Park.
          return { t: "park" };
        }
      }
    }
    if (waits.length > 0) return { t: "wait", deps: waits };
    return { t: "store" };
  }

  /** Re-decides held events whose dependencies are all present, in
   * arrival order, until none are ready — the native release drain.
   * Applied ids are collected in application order. */
  private drain(nowMs: number, released: string[]): void {
    for (;;) {
      const rows = this.sql
        .exec(
          `SELECT * FROM bridge_waiting WHERE parked = 0 AND deps = '[]'
         ORDER BY arrival ASC LIMIT 1`,
        )
        .toArray();
      if (rows.length === 0) return;
      const row = this.waitingRow(rows[0]);
      this.deleteWaiting(row.id);
      // The bytes were signature-verified when they first arrived.
      const event = parseEvent(row.bytes);
      const decision = this.decide(event);
      switch (decision.t) {
        case "duplicate":
        case "refuse":
          // A proof header is never dropped: it parks, so later
          // arrivals at its position still conflict with it.
          if (this.isProofHeader(row.author, row.id)) {
            this.insertWaiting(row, [], true);
          }
          break;
        case "fork":
          this.storeFork(row.author, row.seq, decision.first, decision.second);
          this.refreshAuthor(row.author);
          break;
        case "store": {
          this.storeEvent(event);
          this.markPresent(row.id);
          const chain = this.refreshAuthor(row.author);
          if (row.seq < chain.next_seq) released.push(row.id);
          break;
        }
        case "wait":
          this.insertWaiting(row, decision.deps, false);
          break;
        case "park":
          this.insertWaiting(row, [], true);
          break;
      }
    }
  }

  // ----- writes ----------------------------------------------------

  private storeEvent(event: SignedEvent): void {
    this.sql.exec(
      `INSERT INTO bridge_events (author, seq, id, bytes, checkpoint_header, checkpoint_seq)
       VALUES (?, ?, ?, ?, ?, ?)`,
      event.authorHex,
      event.seq,
      event.id,
      event.bytes,
      event.checkpoint ? event.checkpoint.headerEncoding : null,
      event.checkpoint ? event.checkpoint.segmentSeq.toString() : null,
    );
    this.assignLogOffset(event.authorHex, event.seq, "event");
  }

  private storeFork(
    author: string,
    seq: number,
    first: { id: string; bytes: Uint8Array },
    second: { id: string; bytes: Uint8Array },
  ): void {
    this.sql.exec(
      `INSERT OR REPLACE INTO bridge_forks (author, seq, first_id, second_id)
       VALUES (?, ?, ?, ?)`,
      author,
      seq,
      first.id,
      second.id,
    );
    // A fork pair can be replaced by a lower pair later; its offset is
    // when the store first learned of a fork at this position.
    this.assignLogOffset(author, seq, "fork");
    for (const proofEvent of [first, second]) {
      this.sql.exec("INSERT OR IGNORE INTO bridge_proof_ids (id, author) VALUES (?, ?)", proofEvent.id, author);
      // A header that brings its id into the sync set moves the range
      // index here, where its position is known (#29782).
      this.sql.exec(
        RANGE_HEADER_ADD,
        author,
        Math.floor(seq / 2 ** RANGE_BUCKET_SHIFT),
        ...idWords(proofEvent.id),
        proofEvent.id,
        proofEvent.id,
        proofEvent.id,
      );
      this.sql.exec(
        "INSERT OR IGNORE INTO bridge_proof_headers (id, bytes) VALUES (?, ?)",
        proofEvent.id,
        proofEvent.bytes,
      );
      this.markPresent(proofEvent.id);
    }
  }

  private hold(event: SignedEvent, deps: string[], parked: boolean, nowMs: number): "held" | "already" | "full" {
    const existing = this.sql.exec("SELECT 1 AS x FROM bridge_waiting WHERE id = ?", event.id).toArray();
    if (existing.length > 0) return "already";
    const byAuthor = this.sql
      .exec("SELECT COUNT(*) AS n FROM bridge_waiting WHERE author = ?", event.authorHex)
      .toArray();
    if (Number(byAuthor[0].n) >= this.limits.perAuthor) return "full";
    const total = this.sql.exec("SELECT COUNT(*) AS n FROM bridge_waiting").toArray();
    if (Number(total[0].n) >= this.limits.total) return "full";
    const row: WaitingRow = {
      id: event.id,
      author: event.authorHex,
      seq: event.seq,
      bytes: event.bytes,
      arrived_at: nowMs,
      arrival: this.nextArrival(),
      deps,
      parked,
      checkpoint_header: event.checkpoint ? event.checkpoint.headerEncoding : null,
      checkpoint_seq: event.checkpoint ? event.checkpoint.segmentSeq.toString() : null,
    };
    this.insertWaiting(row, deps, parked);
    return "held";
  }

  private insertWaiting(row: WaitingRow, deps: string[], parked: boolean): void {
    this.sql.exec(
      `INSERT OR REPLACE INTO bridge_waiting
         (id, author, seq, bytes, arrived_at, arrival, deps, parked, checkpoint_header, checkpoint_seq)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      row.id,
      row.author,
      row.seq,
      row.bytes,
      row.arrived_at,
      row.arrival,
      JSON.stringify(deps),
      parked ? 1 : 0,
      row.checkpoint_header,
      row.checkpoint_seq,
    );
    this.sql.exec("DELETE FROM bridge_waiting_by_dep WHERE id = ?", row.id);
    for (const dep of deps) {
      this.sql.exec("INSERT OR IGNORE INTO bridge_waiting_by_dep (dep, id) VALUES (?, ?)", dep, row.id);
    }
  }

  private deleteWaiting(id: string): void {
    this.sql.exec("DELETE FROM bridge_waiting WHERE id = ?", id);
    this.sql.exec("DELETE FROM bridge_waiting_by_dep WHERE id = ?", id);
  }

  /** An id became present: it stops being a dependency anywhere. */
  private markPresent(id: string): void {
    const waiting = this.sql.exec("SELECT id FROM bridge_waiting_by_dep WHERE dep = ?", id).toArray();
    this.sql.exec("DELETE FROM bridge_waiting_by_dep WHERE dep = ?", id);
    for (const w of waiting) {
      const rows = this.sql.exec("SELECT deps FROM bridge_waiting WHERE id = ?", w.id as string).toArray();
      if (rows.length === 0) continue;
      const deps = (JSON.parse(rows[0].deps as string) as string[]).filter((d) => d !== id);
      this.sql.exec("UPDATE bridge_waiting SET deps = ? WHERE id = ?", JSON.stringify(deps), w.id as string);
    }
  }

  /** The applied prefix is a pure function of stored events and the
   * lowest fork proof; recompute the author's chain row from them. */
  private refreshAuthor(author: string): ChainState {
    // Every seq below the stored next_seq is present (events are never
    // removed but by the drain, which drops the chain row too), so the
    // contiguous run is found by reading only from there: one or two
    // rows per append, not the author's whole chain.
    const prior = this.chainOf(author);
    const rows = this.sql
      .exec("SELECT seq, id FROM bridge_events WHERE author = ? AND seq >= ? ORDER BY seq ASC", author, prior.next_seq)
      .toArray();
    let run = prior.next_seq;
    const idAt = new Map<number, string>();
    for (const row of rows) {
      if (Number(row.seq) !== run) break;
      idAt.set(run, row.id as string);
      run += 1;
    }
    const proof = this.lowestProof(author);
    const next = proof ? Math.min(run, proof.seq) : run;
    // A fork below the old next_seq freezes the chain lower down: its
    // head is then an event the forward read did not cover.
    const head =
      next === 0
        ? null
        : next === prior.next_seq
          ? prior.head
          : next > prior.next_seq
            ? (idAt.get(next - 1) ?? null)
            : (this.storedAt(author, next - 1)?.id ?? null);
    const chain: ChainState = { next_seq: next, head, frozen: proof !== null };
    this.sql.exec(
      `INSERT OR REPLACE INTO bridge_chains (author, next_seq, head, frozen)
       VALUES (?, ?, ?, ?)`,
      author,
      chain.next_seq,
      chain.head,
      chain.frozen ? 1 : 0,
    );
    return chain;
  }

  private expire(nowMs: number): void {
    const rows = this.sql
      .exec("SELECT 1 AS x FROM bridge_waiting WHERE arrived_at <= ? - ? LIMIT 1", nowMs, this.limits.maxAgeMs)
      .toArray();
    if (rows.length === 0) return;
    this.sql.exec(
      "DELETE FROM bridge_waiting_by_dep WHERE id IN (SELECT id FROM bridge_waiting WHERE arrived_at <= ? - ?)",
      nowMs,
      this.limits.maxAgeMs,
    );
    this.sql.exec("DELETE FROM bridge_waiting WHERE arrived_at <= ? - ?", nowMs, this.limits.maxAgeMs);
  }

  // ----- helpers ---------------------------------------------------

  private lowestProof(author: string): { seq: number; first_id: string; second_id: string } | null {
    const rows = this.sql
      .exec(
        `SELECT seq, first_id, second_id FROM bridge_forks
       WHERE author = ? ORDER BY seq ASC LIMIT 1`,
        author,
      )
      .toArray();
    if (rows.length === 0) return null;
    return {
      seq: Number(rows[0].seq),
      first_id: rows[0].first_id as string,
      second_id: rows[0].second_id as string,
    };
  }

  private heldRivals(author: string, seq: number, excludeId: string): WaitingRow[] {
    const rows = this.sql
      .exec("SELECT * FROM bridge_waiting WHERE author = ? AND seq = ? AND id != ?", author, seq, excludeId)
      .toArray();
    return rows.map((r) => this.waitingRow(r));
  }

  private storedCheckpoint(id: string): { author: string; header: Uint8Array | null; seq: string | null } | null {
    const rows = this.sql
      .exec("SELECT author, checkpoint_header, checkpoint_seq FROM bridge_events WHERE id = ?", id)
      .toArray();
    if (rows.length === 0) return null;
    return {
      author: rows[0].author as string,
      header: rows[0].checkpoint_header ? blobBytes(rows[0].checkpoint_header) : null,
      seq: (rows[0].checkpoint_seq as string | null) ?? null,
    };
  }

  private bytesOf(id: string): Uint8Array {
    const held = this.heldEvent(id);
    if (!held) throw new Error(`proof header bytes missing for ${id}`);
    return held.bytes;
  }

  private waitingRow(r: Record<string, unknown>): WaitingRow {
    return {
      id: r.id as string,
      author: r.author as string,
      seq: Number(r.seq),
      bytes: blobBytes(r.bytes),
      arrived_at: Number(r.arrived_at),
      arrival: Number(r.arrival),
      deps: JSON.parse(r.deps as string) as string[],
      parked: Number(r.parked) !== 0,
      checkpoint_header: r.checkpoint_header ? blobBytes(r.checkpoint_header) : null,
      checkpoint_seq: (r.checkpoint_seq as string | null) ?? null,
    };
  }

  private nextArrival(): number {
    const rows = this.sql.exec("SELECT value FROM bridge_meta WHERE key = 'arrival'").toArray();
    const next = (rows.length > 0 ? Number(rows[0].value) : 0) + 1;
    this.sql.exec("INSERT OR REPLACE INTO bridge_meta (key, value) VALUES ('arrival', ?)", String(next));
    return next;
  }

  /** Empty the event-log tables: stored events, chains, fork proofs,
   * proof headers and the waiting pool with its arrival counter.
   * Nonce and resume-token rows in bridge_meta stay: they belong to
   * the session legs, not the log. Only the #15538 drain calls this,
   * after the log has moved to D1 and one retention interval has
   * passed (d1-drain.ts holds those checks). */
  drainEventLog(): { events: number; proofHeaders: number; waiting: number } {
    const count = (table: string) => Number(this.sql.exec(`SELECT COUNT(*) AS n FROM ${table}`).toArray()[0].n);
    const report = {
      events: count("bridge_events"),
      proofHeaders: count("bridge_proof_headers"),
      waiting: count("bridge_waiting"),
    };
    for (const table of [
      "bridge_waiting_by_dep",
      "bridge_waiting",
      "bridge_proof_headers",
      "bridge_proof_ids",
      "bridge_forks",
      "bridge_chains",
      "bridge_events",
      "bridge_log_offsets",
    ]) {
      this.sql.exec(`DELETE FROM ${table}`);
    }
    this.sql.exec("DELETE FROM bridge_meta WHERE key = 'arrival' OR key LIKE 'log_offset%'");
    this.offsetsBackfilled = false;
    return report;
  }

  /** Nonce and resume-token storage for the authenticated legs. */
  metaGet(key: string): string | null {
    const rows = this.sql.exec("SELECT value FROM bridge_meta WHERE key = ?", key).toArray();
    return rows.length > 0 ? (rows[0].value as string) : null;
  }

  metaSet(key: string, value: string): void {
    this.sql.exec("INSERT OR REPLACE INTO bridge_meta (key, value) VALUES (?, ?)", key, value);
  }

  metaDelete(key: string): void {
    this.sql.exec("DELETE FROM bridge_meta WHERE key = ?", key);
  }

  /** Remove expired JSON records (carrying numeric `expiresAt`) under a
   * prefix and cap remaining live rows to `maxKeep` (evicting earliest expiry). */
  pruneMetaByPrefix(prefix: string, nowMs: number, maxKeep = 32): void {
    const escaped = prefix.replace(/[\\%_]/g, "\\$&");
    const rows = this.sql
      .exec("SELECT key, value FROM bridge_meta WHERE key LIKE ? ESCAPE '\\'", `${escaped}%`)
      .toArray();
    const live: { key: string; expiresAt: number }[] = [];
    for (const row of rows) {
      const key = String(row.key);
      let expiresAt = Number.NaN;
      try {
        const parsed = JSON.parse(String(row.value)) as { expiresAt?: unknown };
        if (typeof parsed.expiresAt === "number" && Number.isFinite(parsed.expiresAt)) {
          expiresAt = parsed.expiresAt;
        }
      } catch {
        expiresAt = Number.NaN;
      }
      if (!Number.isFinite(expiresAt) || nowMs > expiresAt) {
        this.metaDelete(key);
      } else {
        live.push({ key, expiresAt });
      }
    }
    if (live.length > maxKeep) {
      live.sort((a, b) => a.expiresAt - b.expiresAt);
      const drop = live.length - maxKeep;
      for (let i = 0; i < drop; i++) this.metaDelete(live[i].key);
    }
  }
}
