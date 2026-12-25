// Consumer groups over the bridge log's commit order (#22870, slice 2;
// design doc/2026-12-23T21-08-00Z_design_hosted_journal_fanout_cursors,
// section 2).
//
// A group is a named reader of one tenant's log. Its cursor
// (`committed`) lives beside the log, in the Durable Object's SQLite
// or the tenant's D1 database, so it commits with the tenant's data
// and moves with it. One member at a time holds a lease on the next
// range of offsets; it processes them and commits, which advances the
// cursor and frees the lease. A member that dies loses its lease when
// it expires and the range is offered again: delivery is
// at-least-once, so readers apply by offset, idempotently.
//
// Nothing here reads or writes events. A poll returns offsets
// (author, seq, kind); the caller reads the entries it needs.

export interface LogEntryRef {
  offset: number;
  author: string;
  seq: number;
  kind: "event" | "fork";
}

type Awaitable<T> = T | Promise<T>;

/** The read side of a bridge store's commit order. */
export interface CommitOrderReader {
  logOffsetsReady(): Awaitable<boolean>;
  logHead(): Awaitable<number>;
  logOffsetsAfter(after: number, limit?: number): Awaitable<LogEntryRef[]>;
}

type Param = string | number | null;

/** The smallest SQL surface both stores offer. */
export interface ConsumerSql {
  all(query: string, ...params: Param[]): Promise<Record<string, unknown>[]>;
  run(query: string, ...params: Param[]): Promise<void>;
}

/** Durable Object SQLite (synchronous exec) as ConsumerSql. */
export function durableConsumerSql(sql: {
  exec(query: string, ...params: Param[]): { toArray(): Record<string, unknown>[] };
}): ConsumerSql {
  return {
    async all(query, ...params) {
      return sql.exec(query, ...params).toArray();
    },
    async run(query, ...params) {
      sql.exec(query, ...params);
    },
  };
}

/** A D1 binding as ConsumerSql. */
export function d1ConsumerSql(db: {
  prepare(query: string): {
    bind(...values: Param[]): {
      run(): Promise<unknown>;
      all<T extends Record<string, unknown>>(): Promise<{ results: T[] }>;
    };
  };
}): ConsumerSql {
  return {
    async all(query, ...params) {
      return (
        await db
          .prepare(query)
          .bind(...params)
          .all<Record<string, unknown>>()
      ).results;
    },
    async run(query, ...params) {
      await db
        .prepare(query)
        .bind(...params)
        .run();
    },
  };
}

export const CONSUMER_SCHEMA: readonly string[] = [
  `CREATE TABLE IF NOT EXISTS bridge_consumer_groups (
     group_id TEXT PRIMARY KEY,
     committed INTEGER NOT NULL,
     lease_id TEXT, lease_holder TEXT, lease_until INTEGER,
     lease_from INTEGER, lease_to INTEGER,
     created_ms INTEGER NOT NULL, updated_ms INTEGER NOT NULL)`,
];

/** Group names: short, lowercase, and safe in a URL path segment. */
export const GROUP_ID = /^[a-z0-9][a-z0-9:._-]{0,63}$/;
/** Member names are the caller's own label for a worker instance. */
export const MEMBER_ID = /^[A-Za-z0-9][A-Za-z0-9:._-]{0,127}$/;
export const MAX_POLL = 500;
export const DEFAULT_LEASE_MS = 30_000;
export const MAX_LEASE_MS = 10 * 60_000;

export type PollResult =
  | { status: "leased"; leaseId: string; from: number; to: number; until: number; entries: LogEntryRef[] }
  | { status: "caught_up"; committed: number; head: number }
  | { status: "busy"; holder: string; until: number }
  | { status: "not_ready" }
  | { status: "unknown_group" };

export type CommitResult =
  | { status: "committed"; committed: number }
  | { status: "lease_lost" }
  | { status: "out_of_range"; from: number; to: number }
  | { status: "unknown_group" };

export type RenewResult =
  | { status: "renewed"; until: number }
  | { status: "lease_lost" }
  | { status: "unknown_group" };

export type ReleaseResult =
  | { status: "released" }
  | { status: "lease_lost" }
  | { status: "unknown_group" };

export interface ConsumerFleetSummary {
  groupCount: number;
  activeLeaseCount: number;
  totalLag: number;
  maxLag: number;
  head: number;
}

export interface GroupState {
  group: string;
  committed: number;
  head: number;
  lag: number;
  leaseHolder: string | null;
  leaseUntil: number | null;
}

export class ConsumerError extends Error {
  constructor(
    readonly code: "invalid_group" | "invalid_member" | "invalid_limit" | "invalid_lease" | "invalid_offset",
    message: string,
  ) {
    super(message);
    this.name = "ConsumerError";
  }
}

interface GroupRow {
  committed: number;
  leaseId: string | null;
  leaseHolder: string | null;
  leaseUntil: number | null;
  leaseFrom: number | null;
  leaseTo: number | null;
}

export class LogConsumers {
  constructor(
    private readonly sql: ConsumerSql,
    private readonly log: CommitOrderReader,
    private readonly now: () => number = Date.now,
    private readonly newId: () => string = () => crypto.randomUUID(),
  ) {}

  async ensureSchema(): Promise<void> {
    for (const statement of CONSUMER_SCHEMA) await this.sql.run(statement);
  }

  /** Create a group reading from `from` (default 0, the beginning).
   * Creating an existing group changes nothing and returns false. */
  async create(group: string, from = 0): Promise<boolean> {
    checkGroup(group);
    if (!Number.isSafeInteger(from) || from < 0) throw new ConsumerError("invalid_offset", "from must be >= 0");
    if (await this.row(group)) return false;
    const at = this.now();
    await this.sql.run(
      `INSERT OR IGNORE INTO bridge_consumer_groups (group_id, committed, created_ms, updated_ms)
       VALUES (?, ?, ?, ?)`,
      group,
      from,
      at,
      at,
    );
    return true;
  }

  /** Lease the next range for `member`. A member that already holds
   * the live lease gets the same range back. */
  async poll(group: string, member: string, max = MAX_POLL, leaseMs = DEFAULT_LEASE_MS): Promise<PollResult> {
    checkGroup(group);
    checkMember(member);
    if (!Number.isSafeInteger(max) || max < 1 || max > MAX_POLL) {
      throw new ConsumerError("invalid_limit", `max must be 1..${MAX_POLL}`);
    }
    if (!Number.isSafeInteger(leaseMs) || leaseMs < 1 || leaseMs > MAX_LEASE_MS) {
      throw new ConsumerError("invalid_lease", `leaseMs must be 1..${MAX_LEASE_MS}`);
    }
    const [ready, row] = await Promise.all([this.log.logOffsetsReady(), this.row(group)]);
    if (!ready) return { status: "not_ready" };
    if (row === null) return { status: "unknown_group" };
    const now = this.now();
    const live = row.leaseUntil !== null && row.leaseUntil > now;
    if (live && row.leaseHolder !== member) {
      return { status: "busy", holder: row.leaseHolder ?? "", until: row.leaseUntil ?? now };
    }
    if (live && row.leaseHolder === member && row.leaseId !== null && row.leaseFrom !== null && row.leaseTo !== null) {
      const entries = await this.log.logOffsetsAfter(row.leaseFrom - 1, row.leaseTo - row.leaseFrom + 1);
      return {
        status: "leased",
        leaseId: row.leaseId,
        from: row.leaseFrom,
        to: row.leaseTo,
        until: row.leaseUntil ?? now,
        entries,
      };
    }
    const entries = await this.log.logOffsetsAfter(row.committed, max);
    if (entries.length === 0) {
      return { status: "caught_up", committed: row.committed, head: await this.log.logHead() };
    }
    const leaseId = this.newId();
    const from = entries[0]!.offset;
    const to = entries[entries.length - 1]!.offset;
    const until = now + leaseMs;
    // Take the lease only if it is still free (or ours) and the cursor
    // has not moved since it was read: one statement, so two members
    // racing in separate isolates cannot both win.
    await this.sql.run(
      `UPDATE bridge_consumer_groups
          SET lease_id = ?, lease_holder = ?, lease_until = ?, lease_from = ?, lease_to = ?, updated_ms = ?
        WHERE group_id = ? AND committed = ?
          AND (lease_until IS NULL OR lease_until <= ? OR lease_holder = ?)`,
      leaseId,
      member,
      until,
      from,
      to,
      now,
      group,
      row.committed,
      now,
      member,
    );
    const after = await this.row(group);
    if (after === null) return { status: "unknown_group" };
    if (after.leaseId !== leaseId) {
      return { status: "busy", holder: after.leaseHolder ?? "", until: after.leaseUntil ?? now };
    }
    return { status: "leased", leaseId, from, to, until, entries };
  }

  /** Mark offsets up to `to` done and free the lease. `to` must lie in
   * the leased range; a shorter commit frees the rest for the next poll. */
  async commit(group: string, member: string, leaseId: string, to: number): Promise<CommitResult> {
    checkGroup(group);
    checkMember(member);
    if (!Number.isSafeInteger(to) || to < 1) throw new ConsumerError("invalid_offset", "to must be >= 1");
    const row = await this.row(group);
    if (row === null) return { status: "unknown_group" };
    const now = this.now();
    if (row.leaseId !== leaseId || row.leaseHolder !== member || row.leaseUntil === null || row.leaseUntil <= now) {
      return { status: "lease_lost" };
    }
    if (row.leaseFrom === null || row.leaseTo === null || to < row.leaseFrom || to > row.leaseTo) {
      return { status: "out_of_range", from: row.leaseFrom ?? 0, to: row.leaseTo ?? 0 };
    }
    await this.sql.run(
      `UPDATE bridge_consumer_groups
          SET committed = ?, lease_id = NULL, lease_holder = NULL, lease_until = NULL,
              lease_from = NULL, lease_to = NULL, updated_ms = ?
        WHERE group_id = ? AND lease_id = ? AND lease_until > ? AND committed < ?`,
      to,
      now,
      group,
      leaseId,
      now,
      to,
    );
    const after = await this.row(group);
    if (after === null) return { status: "unknown_group" };
    if (after.committed !== to || after.leaseId !== null) return { status: "lease_lost" };
    return { status: "committed", committed: to };
  }

  /** Extend a live lease held by `member` so long-running batches do not
   * expire mid-flight and trigger duplicate redelivery. */
  async renew(
    group: string,
    member: string,
    leaseId: string,
    leaseMs = DEFAULT_LEASE_MS,
  ): Promise<RenewResult> {
    checkGroup(group);
    checkMember(member);
    if (!Number.isSafeInteger(leaseMs) || leaseMs < 1 || leaseMs > MAX_LEASE_MS) {
      throw new ConsumerError("invalid_lease", `leaseMs must be 1..${MAX_LEASE_MS}`);
    }
    const row = await this.row(group);
    if (row === null) return { status: "unknown_group" };
    const now = this.now();
    if (row.leaseId !== leaseId || row.leaseHolder !== member || row.leaseUntil === null || row.leaseUntil <= now) {
      return { status: "lease_lost" };
    }
    const until = now + leaseMs;
    await this.sql.run(
      `UPDATE bridge_consumer_groups
          SET lease_until = ?, updated_ms = ?
        WHERE group_id = ? AND lease_id = ? AND lease_holder = ? AND lease_until > ?`,
      until,
      now,
      group,
      leaseId,
      member,
      now,
    );
    const after = await this.row(group);
    if (after === null) return { status: "unknown_group" };
    if (after.leaseId !== leaseId || after.leaseUntil !== until) return { status: "lease_lost" };
    return { status: "renewed", until };
  }

  /** Explicitly release a live lease held by `member` (e.g. on graceful
   * worker shutdown) so another member can poll immediately without waiting
   * for lease expiry. */
  async release(group: string, member: string, leaseId: string): Promise<ReleaseResult> {
    checkGroup(group);
    checkMember(member);
    const row = await this.row(group);
    if (row === null) return { status: "unknown_group" };
    const now = this.now();
    if (row.leaseId !== leaseId || row.leaseHolder !== member || row.leaseUntil === null || row.leaseUntil <= now) {
      return { status: "lease_lost" };
    }
    await this.sql.run(
      `UPDATE bridge_consumer_groups
          SET lease_id = NULL, lease_holder = NULL, lease_until = NULL,
              lease_from = NULL, lease_to = NULL, updated_ms = ?
        WHERE group_id = ? AND lease_id = ? AND lease_holder = ? AND lease_until > ?`,
      now,
      group,
      leaseId,
      member,
      now,
    );
    const after = await this.row(group);
    if (after === null) return { status: "unknown_group" };
    if (after.leaseId !== null) return { status: "lease_lost" };
    return { status: "released" };
  }

  /** Move a group's cursor (to rebuild a projection, or to skip) and
   * drop any lease. Operator-only: callers authorize before this. */
  async seek(group: string, offset: number): Promise<boolean> {
    checkGroup(group);
    if (!Number.isSafeInteger(offset) || offset < 0) throw new ConsumerError("invalid_offset", "offset must be >= 0");
    if ((await this.row(group)) === null) return false;
    const head = await this.log.logHead();
    if (offset > head) throw new ConsumerError("invalid_offset", `offset ${offset} is past the head ${head}`);
    await this.sql.run(
      `UPDATE bridge_consumer_groups
          SET committed = ?, lease_id = NULL, lease_holder = NULL, lease_until = NULL,
              lease_from = NULL, lease_to = NULL, updated_ms = ?
        WHERE group_id = ?`,
      offset,
      this.now(),
      group,
    );
    return true;
  }

  async state(group: string): Promise<GroupState | null> {
    checkGroup(group);
    const row = await this.row(group);
    if (row === null) return null;
    return this.describe(group, row, await this.log.logHead());
  }

  async list(): Promise<GroupState[]> {
    const [head, rows] = await Promise.all([
      this.log.logHead(),
      this.sql.all(
        `SELECT group_id, committed, lease_id, lease_holder, lease_until, lease_from, lease_to
           FROM bridge_consumer_groups ORDER BY group_id`,
      ),
    ]);
    const now = this.now();
    return rows.map((r) => this.describe(String(r.group_id), toRow(r), head, now));
  }

  /** Aggregate fleet observability metrics across all consumer groups in a
   * single concurrent read and timestamp snapshot. */
  async summary(): Promise<ConsumerFleetSummary> {
    const [head, rows] = await Promise.all([
      this.log.logHead(),
      this.sql.all(
        `SELECT committed, lease_until FROM bridge_consumer_groups`,
      ),
    ]);
    const now = this.now();
    let activeLeaseCount = 0;
    let totalLag = 0;
    let maxLag = 0;
    for (const r of rows) {
      const committed = Number(r.committed);
      const leaseUntil = r.lease_until === null || r.lease_until === undefined ? null : Number(r.lease_until);
      if (leaseUntil !== null && leaseUntil > now) activeLeaseCount += 1;
      const lag = Math.max(0, head - committed);
      totalLag += lag;
      if (lag > maxLag) maxLag = lag;
    }
    return {
      groupCount: rows.length,
      activeLeaseCount,
      totalLag,
      maxLag,
      head,
    };
  }

  /** Delete a decommissioned consumer group so its frozen cursor no longer
   * inflates fleet lag metrics. Returns true when a group was removed. */
  async deleteGroup(group: string): Promise<boolean> {
    checkGroup(group);
    if ((await this.row(group)) === null) return false;
    await this.sql.run(`DELETE FROM bridge_consumer_groups WHERE group_id = ?`, group);
    return true;
  }

  /** Return consumer groups with lag >= `minLag`, ordered by highest lag first
   * then group_id ascending, capped to `limit` (1..MAX_POLL) for operator triage. */
  async laggingGroups(minLag = 1, limit = MAX_POLL): Promise<GroupState[]> {
    if (!Number.isSafeInteger(minLag) || minLag < 0) {
      throw new ConsumerError("invalid_offset", "minLag must be a non-negative safe integer");
    }
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > MAX_POLL) {
      throw new ConsumerError("invalid_limit", `limit must be 1..${MAX_POLL}`);
    }
    const [head, rows] = await Promise.all([
      this.log.logHead(),
      this.sql.all(
        `SELECT group_id, committed, lease_id, lease_holder, lease_until, lease_from, lease_to
           FROM bridge_consumer_groups`,
      ),
    ]);
    const now = this.now();
    return rows
      .map((r) => this.describe(String(r.group_id), toRow(r), head, now))
      .filter((state) => state.lag >= minLag)
      .sort((a, b) => b.lag - a.lag || (a.group < b.group ? -1 : a.group > b.group ? 1 : 0))
      .slice(0, limit);
  }

  private describe(group: string, row: GroupRow, head: number, now = this.now()): GroupState {
    const live = row.leaseUntil !== null && row.leaseUntil > now;
    return {
      group,
      committed: row.committed,
      head,
      lag: Math.max(0, head - row.committed),
      leaseHolder: live ? row.leaseHolder : null,
      leaseUntil: live ? row.leaseUntil : null,
    };
  }

  private async row(group: string): Promise<GroupRow | null> {
    const rows = await this.sql.all(
      `SELECT committed, lease_id, lease_holder, lease_until, lease_from, lease_to
         FROM bridge_consumer_groups WHERE group_id = ?`,
      group,
    );
    return rows.length === 0 ? null : toRow(rows[0]!);
  }
}

function toRow(r: Record<string, unknown>): GroupRow {
  const num = (v: unknown) => (v === null || v === undefined ? null : Number(v));
  const str = (v: unknown) => (v === null || v === undefined ? null : String(v));
  return {
    committed: Number(r.committed),
    leaseId: str(r.lease_id),
    leaseHolder: str(r.lease_holder),
    leaseUntil: num(r.lease_until),
    leaseFrom: num(r.lease_from),
    leaseTo: num(r.lease_to),
  };
}

function checkGroup(group: string): void {
  if (typeof group !== "string" || !GROUP_ID.test(group)) {
    throw new ConsumerError("invalid_group", "group must match [a-z0-9][a-z0-9:._-]{0,63}");
  }
}

function checkMember(member: string): void {
  if (typeof member !== "string" || !MEMBER_ID.test(member)) {
    throw new ConsumerError("invalid_member", "member must match [A-Za-z0-9][A-Za-z0-9:._-]{0,127}");
  }
}
