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
// Durable Object store does. Deciding which pair is the proof,
// waiting events, blobs and export stay in `bridge-store.ts`.
//
// Oracle: the #15538 acceptance criterion — a D1 adapter appends and
// reads an event plus chain head through an explicit per-tenant D1
// binding, using D1's asynchronous binding API, with no Turso
// credential or broad tenant-path token.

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

/** A bounded page of stored events beyond the caller's frontiers.
 * `more` is true when at least one further event was left out. */
export interface D1EventPage {
  events: D1StoredEvent[];
  more: boolean;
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
     PRIMARY KEY (author, seq))`,
  `CREATE UNIQUE INDEX IF NOT EXISTS bridge_events_by_id ON bridge_events(id)`,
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
];

// The sync set for one author beyond a frontier: stored events plus
// fork proof headers that are not also stored, keyed once by id.
const SYNC_FROM = `
  SELECT seq, id, bytes FROM bridge_events WHERE author = ? AND seq >= ?
  UNION ALL
  SELECT seq, id, bytes FROM bridge_proof_headers
   WHERE author = ? AND seq >= ? AND id NOT IN (SELECT id FROM bridge_events)
  ORDER BY seq, id`;

export class D1BridgeStore {
  constructor(private readonly db: D1Binding) {
    if (!db || typeof db.prepare !== "function") {
      throw new Error("D1BridgeStore requires a per-tenant D1 binding");
    }
  }

  async ensureSchema(): Promise<void> {
    for (const statement of D1_BRIDGE_SCHEMA) {
      await this.db.prepare(statement).run();
    }
  }

  /** Append one signed event's exact bytes. The sequence must extend
   * the author's stored prefix; anything else is a verification
   * refusal, never a silent overwrite. */
  async appendEvent(event: D1StoredEvent): Promise<D1ChainHead> {
    if (!event.author || !event.id || !Number.isSafeInteger(event.seq) || event.seq < 0) {
      throw new Error("malformed event: author, seq and id are required");
    }
    if (!(event.bytes instanceof Uint8Array) || event.bytes.length === 0) {
      throw new Error("malformed event: bytes are required");
    }
    const proof = await this.lowestProof(event.author);
    if (proof !== null && event.seq >= proof.seq) {
      throw new Error(`frozen: author ${event.author} is frozen at sequence ${proof.seq}`);
    }
    const head = await this.chainHead(event.author);
    if (event.seq !== head.next_seq) {
      throw new Error(`sequence_gap: author ${event.author} is at ${head.next_seq}, append names ${event.seq}`);
    }
    const next: D1ChainHead = { next_seq: event.seq + 1, head: event.id };
    await this.db.batch([
      this.db
        .prepare("INSERT INTO bridge_events (author, seq, id, bytes) VALUES (?, ?, ?, ?)")
        .bind(event.author, event.seq, event.id, event.bytes),
      this.db
        .prepare("INSERT OR REPLACE INTO bridge_chains (author, next_seq, head) VALUES (?, ?, ?)")
        .bind(event.author, next.next_seq, next.head),
    ]);
    return next;
  }

  async storedEvent(author: string, seq: number): Promise<D1StoredEvent | null> {
    const row = await this.db
      .prepare("SELECT id, bytes FROM bridge_events WHERE author = ? AND seq = ?")
      .bind(author, seq)
      .first<{ id: unknown; bytes: unknown }>();
    if (row === null) return null;
    return { author, seq, id: String(row.id), bytes: blobToBytes(row.bytes) };
  }

  /** Every author this store holds a chain or an event for, sorted. */
  async knownAuthors(): Promise<string[]> {
    const { results } = await this.db
      .prepare(
        "SELECT author FROM bridge_chains UNION SELECT author FROM bridge_events UNION SELECT author FROM bridge_proof_headers ORDER BY author",
      )
      .bind()
      .all<{ author: unknown }>();
    return results.map((row) => String(row.author));
  }

  /** Chain heads for the given authors, or for every known author. */
  async heads(authors?: string[]): Promise<D1AuthorHead[]> {
    const list = authors ?? (await this.knownAuthors());
    const out: D1AuthorHead[] = [];
    for (const author of list) {
      out.push({ author, ...(await this.chainHead(author)) });
    }
    return out;
  }

  /** Stored events at or beyond each author's frontier (an author
   * the caller has not seen starts at 0), in (author, seq) order and
   * at most `maxEvents` of them. Frontiers are the resumption
   * mechanism: a caller that lost its state passes none and replays
   * from the start. */
  async eventsFrom(positions: ReadonlyMap<string, number>, maxEvents: number): Promise<D1EventPage> {
    if (!Number.isSafeInteger(maxEvents) || maxEvents < 1) {
      throw new Error("maxEvents must be a positive integer");
    }
    const events: D1StoredEvent[] = [];
    for (const author of await this.knownAuthors()) {
      const from = positions.get(author) ?? 0;
      const remaining = maxEvents - events.length;
      // One row past the page tells us whether more remain.
      const { results } = await this.db
        .prepare(`${SYNC_FROM} LIMIT ?`)
        .bind(author, Math.max(0, from), author, Math.max(0, from), remaining + 1)
        .all<{ seq: unknown; id: unknown; bytes: unknown }>();
      for (const row of results) {
        if (events.length === maxEvents) return { events, more: true };
        events.push({ author, seq: Number(row.seq), id: String(row.id), bytes: blobToBytes(row.bytes) });
      }
      if (events.length === maxEvents) {
        // The page is full exactly at this author's end; anything a
        // later author holds beyond its frontier is still more.
        return { events, more: await this.anyBeyond(positions, author) };
      }
    }
    return { events, more: false };
  }

  /** Whether any author sorted after `after` holds an event at or
   * beyond its frontier. */
  private async anyBeyond(positions: ReadonlyMap<string, number>, after: string): Promise<boolean> {
    for (const author of await this.knownAuthors()) {
      if (author <= after) continue;
      const from = Math.max(0, positions.get(author) ?? 0);
      const row = await this.db
        .prepare(`${SYNC_FROM} LIMIT 1`)
        .bind(author, from, author, from)
        .first<{ id: unknown }>();
      if (row !== null) return true;
    }
    return false;
  }

  /** Record a fork proof: both signed headers are kept as evidence
   * and the author's chain freezes at the lowest proof. The applied
   * prefix is capped there; stored events past it stay stored, as
   * in the Durable Object store, and no later append is accepted. */
  async recordFork(author: string, seq: number, first: D1ProofEvent, second: D1ProofEvent): Promise<D1ChainHead> {
    if (!author || !Number.isSafeInteger(seq) || seq < 0) {
      throw new Error("malformed fork: author and seq are required");
    }
    for (const proofEvent of [first, second]) {
      if (!proofEvent.id || !(proofEvent.bytes instanceof Uint8Array) || proofEvent.bytes.length === 0) {
        throw new Error("malformed fork: both proof headers need an id and bytes");
      }
    }
    if (first.id === second.id) throw new Error("malformed fork: the proof needs two distinct events");
    const lowest = await this.lowestProof(author);
    const freezeAt = lowest === null ? seq : Math.min(lowest.seq, seq);
    const run = await this.storedRun(author);
    const next = Math.min(run, freezeAt);
    const head = next > 0 ? ((await this.storedEvent(author, next - 1))?.id ?? null) : null;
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
    ];
    await this.db.batch(statements);
    return { next_seq: next, head };
  }

  /** Open fork reports, sorted by (author, seq). No branch is
   * selected: each report names both signed event ids. */
  async conflictReports(): Promise<D1ConflictReport[]> {
    const { results } = await this.db
      .prepare("SELECT author, seq, first_id, second_id FROM bridge_forks ORDER BY author, seq")
      .bind()
      .all<{ author: unknown; seq: unknown; first_id: unknown; second_id: unknown }>();
    return results.map((row) => {
      const author = String(row.author);
      const seq = Number(row.seq);
      const event_ids = [String(row.first_id), String(row.second_id)].sort() as [string, string];
      return { id: `fork:${author}:${seq}:${event_ids[0]}:${event_ids[1]}`, author, seq, event_ids };
    });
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

  private async lowestProof(author: string): Promise<{ seq: number } | null> {
    const row = await this.db
      .prepare("SELECT seq FROM bridge_forks WHERE author = ? ORDER BY seq ASC LIMIT 1")
      .bind(author)
      .first<{ seq: unknown }>();
    return row === null ? null : { seq: Number(row.seq) };
  }

  /** Appends are contiguous from 0, so the stored run is the count. */
  private async storedRun(author: string): Promise<number> {
    const row = await this.db
      .prepare("SELECT COUNT(*) AS n FROM bridge_events WHERE author = ?")
      .bind(author)
      .first<{ n: unknown }>();
    return row === null ? 0 : Number(row.n);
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
