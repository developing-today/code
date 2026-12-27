// Per-tenant sync coordination persisted beside the tenant's event store.
// SyncCoord owns presence and resume watermarks only; event bytes and
// acceptance decisions remain with BridgeStore and its signed-event ingress.

import type { SqlStorageLike } from "./bridge-store.ts";

export interface SyncWatermark {
  author: string;
  next_seq: number;
  head: string | null;
}

export interface SyncCoordRow {
  tenant_id: string;
  peer_id: string;
  session_id: string;
  state: "active" | "idle";
  watermark: SyncWatermark[];
  started_ms: number;
  updated_ms: number;
}

export class SyncCoordConflict extends Error {
  constructor() {
    super("another live sync session owns this tenant/peer pair");
    this.name = "SyncCoordConflict";
  }
}

/** The tenant database schema for SyncCoord. No event content is stored here. */
export const SYNC_COORD_SCHEMA = [
  `CREATE TABLE IF NOT EXISTS sync_coord (
     tenant_id TEXT NOT NULL,
     peer_id TEXT NOT NULL,
     session_id TEXT NOT NULL,
     state TEXT NOT NULL CHECK (state IN ('active', 'idle')),
     watermark TEXT NOT NULL,
     started_ms INTEGER NOT NULL,
     updated_ms INTEGER NOT NULL,
     PRIMARY KEY (tenant_id, peer_id))`,
  `CREATE INDEX IF NOT EXISTS sync_coord_session ON sync_coord(session_id)`,
  `CREATE INDEX IF NOT EXISTS sync_coord_tenant_state_updated ON sync_coord(tenant_id, state, updated_ms DESC, peer_id ASC)`,
  // #30582: the watermark, one row per author, so no row grows with the
  // tenant. sync_coord.watermark holds "[]" once a peer's entries live
  // here; a row written before keeps its JSON until its next write.
  `CREATE TABLE IF NOT EXISTS sync_coord_heads (
     tenant_id TEXT NOT NULL,
     peer_id TEXT NOT NULL,
     author TEXT NOT NULL,
     next_seq INTEGER NOT NULL,
     head TEXT,
     PRIMARY KEY (tenant_id, peer_id, author))`,
];

export const LIVE_SESSION_TTL_MS = 24 * 60 * 60 * 1000;
const DEFAULT_ACTIVE_LIST_LIMIT = 100;
const MAX_ACTIVE_LIST_LIMIT = 500;

/**
 * Serializes one live session per (tenant, peer), while retaining the last
 * agreed watermark after the session ends. The owning UserDO's SQLite is the
 * tenant database, so coordination and the watermark commit with tenant data.
 */
export class SyncCoord {
  constructor(
    private sql: SqlStorageLike,
    private tenantId: string,
    private now: () => number = Date.now,
  ) {}

  /** Claim or refresh a session after its peer has authenticated. */
  own(peerId: string, sessionId: string, watermark: SyncWatermark[]): SyncCoordRow {
    if (!peerId || !peerId.trim() || !sessionId || !sessionId.trim()) {
      throw new Error("invalid sync peer or session id");
    }
    const now = requireTimestamp(this.now());
    const raw = this.coordRow(peerId);
    const prior = raw === null ? null : parseSyncCoordRow({ ...raw, watermark: "[]" });
    if (
      prior &&
      prior.state === "active" &&
      prior.session_id !== sessionId &&
      now - prior.updated_ms < LIVE_SESSION_TTL_MS
    ) {
      throw new SyncCoordConflict();
    }
    const sameSession = prior?.session_id === sessionId;
    const started = sameSession ? prior.started_ms : now;
    // A newly owned session resumes from the database's last durable
    // watermark. Only advance() may replace that point after progress.
    if (prior && !sameSession) {
      // Its entries are already stored: only the coordinator row moves.
      const durable = canonicalWatermark(this.storedHeads(peerId, raw?.watermark));
      return this.persistActive(peerId, sessionId, durable, started, now, raw?.watermark, durable);
    }
    // With no coordinator row there are no stored entries to read.
    return this.persistActive(
      peerId,
      sessionId,
      watermark,
      started,
      now,
      raw?.watermark,
      raw === null ? [] : undefined,
    );
  }

  /** Advance the durable resume point after an accepted sync message. */
  advance(peerId: string, sessionId: string, watermark: SyncWatermark[]): SyncCoordRow {
    if (!peerId || !peerId.trim() || !sessionId || !sessionId.trim()) {
      throw new Error("invalid sync peer or session id");
    }
    const now = requireTimestamp(this.now());
    const raw = this.coordRow(peerId);
    const prior = raw === null ? null : parseSyncCoordRow({ ...raw, watermark: "[]" });
    if (
      !prior ||
      prior.session_id !== sessionId ||
      prior.state !== "active" ||
      now - prior.updated_ms >= LIVE_SESSION_TTL_MS
    ) {
      throw new SyncCoordConflict();
    }
    return this.persistActive(peerId, sessionId, watermark, prior.started_ms, now, raw?.watermark);
  }

  private persistActive(
    peerId: string,
    sessionId: string,
    watermark: SyncWatermark[],
    started: number,
    now: number,
    legacy: unknown,
    stored?: SyncWatermark[],
  ): SyncCoordRow {
    const canonical = canonicalWatermark(watermark);
    this.writeHeads(peerId, canonical, legacy, stored);
    this.sql.exec(
      `INSERT INTO sync_coord (tenant_id, peer_id, session_id, state, watermark, started_ms, updated_ms)
       VALUES (?, ?, ?, 'active', ?, ?, ?)
       ON CONFLICT(tenant_id, peer_id) DO UPDATE SET
         session_id = excluded.session_id,
         state = 'active',
         watermark = excluded.watermark,
         started_ms = excluded.started_ms,
         updated_ms = excluded.updated_ms`,
      this.tenantId,
      peerId,
      sessionId,
      "[]",
      started,
      now,
    );
    return {
      tenant_id: this.tenantId,
      peer_id: peerId,
      session_id: sessionId,
      state: "active",
      watermark: canonical,
      started_ms: started,
      updated_ms: now,
    };
  }

  /** The session that owns the peer's row, if any: read without the
   * watermark, which holds every author (#30258). */
  ownerOf(peerId: string): string | null {
    const rows = this.sql
      .exec("SELECT session_id FROM sync_coord WHERE tenant_id = ? AND peer_id = ?", this.tenantId, peerId)
      .toArray();
    return rows.length === 0 ? null : String(rows[0].session_id);
  }

  /** Keep the caller's live session alive when its watermark has not
   * changed (#30258): the same checks as `advance`, without rewriting
   * the watermark. */
  touch(peerId: string, sessionId: string): void {
    if (!peerId || !peerId.trim() || !sessionId || !sessionId.trim()) {
      throw new Error("invalid sync peer or session id");
    }
    const now = requireTimestamp(this.now());
    const rows = this.sql
      .exec(
        "SELECT session_id, state, updated_ms FROM sync_coord WHERE tenant_id = ? AND peer_id = ?",
        this.tenantId,
        peerId,
      )
      .toArray();
    const prior = rows[0];
    if (
      prior === undefined ||
      String(prior.session_id) !== sessionId ||
      prior.state !== "active" ||
      now - Number(prior.updated_ms) >= LIVE_SESSION_TTL_MS
    ) {
      throw new SyncCoordConflict();
    }
    this.sql.exec(
      "UPDATE sync_coord SET updated_ms = ? WHERE tenant_id = ? AND peer_id = ?",
      now,
      this.tenantId,
      peerId,
    );
  }

  /** End only the caller's session, preserving its last agreed watermark. */
  end(peerId: string, sessionId: string): void {
    this.sql.exec(
      `UPDATE sync_coord SET state = 'idle', updated_ms = ?
       WHERE tenant_id = ? AND peer_id = ? AND session_id = ? AND state = 'active'`,
      requireTimestamp(this.now()),
      this.tenantId,
      peerId,
      sessionId,
    );
  }

  /** The coordinator row as stored, its watermark column raw. */
  private coordRow(peerId: string): Record<string, unknown> | null {
    const rows = this.sql
      .exec(
        `SELECT tenant_id, peer_id, session_id, state, watermark, started_ms, updated_ms
         FROM sync_coord WHERE tenant_id = ? AND peer_id = ?`,
        this.tenantId,
        peerId,
      )
      .toArray();
    return rows[0] ?? null;
  }

  get(peerId: string): SyncCoordRow | null {
    const rows = this.sql
      .exec(
        `SELECT tenant_id, peer_id, session_id, state, watermark, started_ms, updated_ms
         FROM sync_coord WHERE tenant_id = ? AND peer_id = ?`,
        this.tenantId,
        peerId,
      )
      .toArray();
    if (rows.length === 0) return null;
    return this.withHeads(rows[0]);
  }

  /** The peer's stored watermark entries: the rows, or a row's JSON
   * written before #30582. */
  private storedHeads(peerId: string, legacy: unknown): SyncWatermark[] {
    const json = JSON.parse(String(legacy ?? "[]")) as unknown;
    if (!Array.isArray(json)) throw new Error("invalid SyncCoord watermark");
    if (json.length > 0) return json as SyncWatermark[];
    return this.sql
      .exec(
        "SELECT author, next_seq, head FROM sync_coord_heads WHERE tenant_id = ? AND peer_id = ?",
        this.tenantId,
        peerId,
      )
      .toArray()
      .map((r) => ({
        author: String(r.author),
        next_seq: Number(r.next_seq),
        head: r.head === null ? null : String(r.head),
      }));
  }

  private withHeads(row: Record<string, unknown>): SyncCoordRow {
    return parseSyncCoordRow({
      ...row,
      watermark: JSON.stringify(this.storedHeads(String(row.peer_id), row.watermark)),
    });
  }

  /** Writes only the entries that changed, and removes the authors that
   * left, so a persist costs what changed rather than every author. */
  private writeHeads(peerId: string, watermark: SyncWatermark[], legacy: unknown, stored?: SyncWatermark[]): void {
    // A row still holding JSON has no entry rows yet: write them all.
    const fromJson = legacy !== undefined && legacy !== null && String(legacy) !== "[]";
    const prior = new Map(
      (fromJson ? [] : (stored ?? this.storedHeads(peerId, "[]"))).map((h) => [h.author, h] as const),
    );
    for (const h of watermark) {
      const was = prior.get(h.author);
      prior.delete(h.author);
      if (was !== undefined && was.next_seq === h.next_seq && was.head === h.head) continue;
      this.sql.exec(
        `INSERT INTO sync_coord_heads (tenant_id, peer_id, author, next_seq, head) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (tenant_id, peer_id, author) DO UPDATE SET next_seq = excluded.next_seq, head = excluded.head`,
        this.tenantId,
        peerId,
        h.author,
        h.next_seq,
        h.head,
      );
    }
    for (const author of prior.keys()) {
      this.sql.exec(
        "DELETE FROM sync_coord_heads WHERE tenant_id = ? AND peer_id = ? AND author = ?",
        this.tenantId,
        peerId,
        author,
      );
    }
  }

  /** Count live, non-expired active peer sessions for this tenant in O(1) memory. */
  countActive(nowMs: number = this.now()): number {
    const cutoff = requireTimestamp(nowMs) - LIVE_SESSION_TTL_MS;
    const rows = this.sql
      .exec(
        `SELECT COUNT(*) AS n FROM sync_coord
         WHERE tenant_id = ? AND state = 'active' AND updated_ms > ?`,
        this.tenantId,
        cutoff,
      )
      .toArray();
    return rows.length > 0 ? Number(rows[0].n) : 0;
  }

  /** List live, non-expired active peer sessions ordered by most recently updated. */
  listActive(limit: number = DEFAULT_ACTIVE_LIST_LIMIT, nowMs: number = this.now()): SyncCoordRow[] {
    const bounded = Number.isInteger(limit)
      ? Math.min(Math.max(limit, 1), MAX_ACTIVE_LIST_LIMIT)
      : DEFAULT_ACTIVE_LIST_LIMIT;
    const cutoff = requireTimestamp(nowMs) - LIVE_SESSION_TTL_MS;
    const rows = this.sql
      .exec(
        `SELECT tenant_id, peer_id, session_id, state, watermark, started_ms, updated_ms
         FROM sync_coord
         WHERE tenant_id = ? AND state = 'active' AND updated_ms > ?
         ORDER BY updated_ms DESC, peer_id ASC
         LIMIT ?`,
        this.tenantId,
        cutoff,
        bounded,
      )
      .toArray();
    return rows.map((row) => this.withHeads(row));
  }

  /** Count expired active sessions whose TTL has elapsed for this tenant in O(1) memory. */
  countStale(nowMs: number = this.now()): number {
    const cutoff = nowMs - LIVE_SESSION_TTL_MS;
    const rows = this.sql
      .exec(
        `SELECT COUNT(*) AS n FROM sync_coord
         WHERE tenant_id = ? AND state = 'active' AND updated_ms <= ?`,
        this.tenantId,
        cutoff,
      )
      .toArray();
    return rows.length > 0 ? Number(rows[0].n) : 0;
  }

  /**
   * Transition expired active sessions for this tenant to `idle` while
   * preserving their durable watermarks and last-progress timestamps.
   * Returns the number of sessions transitioned.
   */
  expireStale(nowMs: number = this.now()): number {
    const stale = this.countStale(nowMs);
    if (stale === 0) return 0;
    const cutoff = nowMs - LIVE_SESSION_TTL_MS;
    this.sql.exec(
      `UPDATE sync_coord SET state = 'idle'
       WHERE tenant_id = ? AND state = 'active' AND updated_ms <= ?`,
      this.tenantId,
      cutoff,
    );
    return stale;
  }

  /**
   * Transition at most `limit` (clamped to 1..500) expired active sessions to
   * `idle`, oldest first, to bound SQLite write-lock duration on large tenants.
   */
  expireStaleBatch(limit: number = DEFAULT_ACTIVE_LIST_LIMIT, nowMs: number = this.now()): number {
    const bounded = Number.isInteger(limit)
      ? Math.min(Math.max(limit, 1), MAX_ACTIVE_LIST_LIMIT)
      : DEFAULT_ACTIVE_LIST_LIMIT;
    const cutoff = requireTimestamp(nowMs) - LIVE_SESSION_TTL_MS;
    const rows = this.sql
      .exec(
        `SELECT peer_id FROM sync_coord
         WHERE tenant_id = ? AND state = 'active' AND updated_ms <= ?
         ORDER BY updated_ms ASC, peer_id ASC
         LIMIT ?`,
        this.tenantId,
        cutoff,
        bounded,
      )
      .toArray();
    if (rows.length === 0) return 0;
    const placeholders = rows.map(() => "?").join(", ");
    this.sql.exec(
      `UPDATE sync_coord SET state = 'idle'
       WHERE tenant_id = ? AND state = 'active' AND updated_ms <= ? AND peer_id IN (${placeholders})`,
      this.tenantId,
      cutoff,
      ...rows.map((row) => String(row.peer_id)),
    );
    return rows.length;
  }

  /** Single-query breakdown of live active, expired stale, and idle peer sessions. */
  sessionCounts(nowMs: number = this.now()): { active: number; stale: number; idle: number; total: number } {
    const cutoff = requireTimestamp(nowMs) - LIVE_SESSION_TTL_MS;
    const rows = this.sql
      .exec(
        `SELECT
           COALESCE(SUM(CASE WHEN state = 'active' AND updated_ms > ? THEN 1 ELSE 0 END), 0) AS active_n,
           COALESCE(SUM(CASE WHEN state = 'active' AND updated_ms <= ? THEN 1 ELSE 0 END), 0) AS stale_n,
           COALESCE(SUM(CASE WHEN state = 'idle' THEN 1 ELSE 0 END), 0) AS idle_n,
           COUNT(*) AS total_n
         FROM sync_coord
         WHERE tenant_id = ?`,
        cutoff,
        cutoff,
        this.tenantId,
      )
      .toArray();
    if (rows.length === 0) return { active: 0, stale: 0, idle: 0, total: 0 };
    return {
      active: Number(rows[0].active_n),
      stale: Number(rows[0].stale_n),
      idle: Number(rows[0].idle_n),
      total: Number(rows[0].total_n),
    };
  }

  /** Indexed O(1) lookup by session id using `sync_coord_session`. */
  getBySession(sessionId: string): SyncCoordRow | null {
    if (!sessionId || !sessionId.trim()) return null;
    const rows = this.sql
      .exec(
        `SELECT tenant_id, peer_id, session_id, state, watermark, started_ms, updated_ms
         FROM sync_coord WHERE tenant_id = ? AND session_id = ? LIMIT 1`,
        this.tenantId,
        sessionId,
      )
      .toArray();
    if (rows.length === 0) return null;
    return parseSyncCoordRow(rows[0]);
  }

  /**
   * Delete at most `limit` (clamped to 1..500) long-idle peer rows whose
   * `updated_ms <= nowMs - olderThanMs`, oldest first, to bound SQLite
   * write-lock duration and metadata growth on high-churn tenants.
   */
  pruneIdleBatch(
    olderThanMs: number,
    limit: number = DEFAULT_ACTIVE_LIST_LIMIT,
    nowMs: number = this.now(),
  ): number {
    if (!Number.isFinite(olderThanMs) || olderThanMs < 0) {
      throw new Error("invalid idle retention window");
    }
    const bounded = Number.isInteger(limit)
      ? Math.min(Math.max(limit, 1), MAX_ACTIVE_LIST_LIMIT)
      : DEFAULT_ACTIVE_LIST_LIMIT;
    const cutoff = requireTimestamp(nowMs) - olderThanMs;
    const rows = this.sql
      .exec(
        `SELECT peer_id FROM sync_coord
         WHERE tenant_id = ? AND state = 'idle' AND updated_ms <= ?
         ORDER BY updated_ms ASC, peer_id ASC
         LIMIT ?`,
        this.tenantId,
        cutoff,
        bounded,
      )
      .toArray();
    if (rows.length === 0) return 0;
    const placeholders = rows.map(() => "?").join(", ");
    this.sql.exec(
      `DELETE FROM sync_coord
       WHERE tenant_id = ? AND state = 'idle' AND updated_ms <= ? AND peer_id IN (${placeholders})`,
      this.tenantId,
      cutoff,
      ...rows.map((row) => String(row.peer_id)),
    );
    return rows.length;
  }

  /** Fast O(1) primary-key check for whether `peerId` currently holds a non-expired active lease. */
  isPeerLive(peerId: string, nowMs: number = this.now()): boolean {
    const row = this.get(peerId);
    return row !== null && isSessionLive(row, nowMs);
  }

  /** List expired active sessions oldest-first (clamped to 1..500) for operator inspection. */
  listStale(limit: number = DEFAULT_ACTIVE_LIST_LIMIT, nowMs: number = this.now()): SyncCoordRow[] {
    const bounded = Number.isInteger(limit)
      ? Math.min(Math.max(limit, 1), MAX_ACTIVE_LIST_LIMIT)
      : DEFAULT_ACTIVE_LIST_LIMIT;
    const cutoff = requireTimestamp(nowMs) - LIVE_SESSION_TTL_MS;
    const rows = this.sql
      .exec(
        `SELECT tenant_id, peer_id, session_id, state, watermark, started_ms, updated_ms
         FROM sync_coord
         WHERE tenant_id = ? AND state = 'active' AND updated_ms <= ?
         ORDER BY updated_ms ASC, peer_id ASC
         LIMIT ?`,
        this.tenantId,
        cutoff,
        bounded,
      )
      .toArray();
    return rows.map(parseSyncCoordRow);
  }

  /**
   * Age in milliseconds of the oldest expired active session for this tenant,
   * or null when no sessions are stale. Enables O(1) expiry-sweep SLA alerting.
   */
  oldestStaleAgeMs(nowMs: number = this.now()): number | null {
    const ts = requireTimestamp(nowMs);
    const cutoff = ts - LIVE_SESSION_TTL_MS;
    const rows = this.sql
      .exec(
        `SELECT MIN(updated_ms) AS oldest_ms FROM sync_coord
         WHERE tenant_id = ? AND state = 'active' AND updated_ms <= ?`,
        this.tenantId,
        cutoff,
      )
      .toArray();
    if (rows.length === 0 || rows[0].oldest_ms === null || rows[0].oldest_ms === undefined) {
      return null;
    }
    return Math.max(0, ts - Number(rows[0].oldest_ms));
  }

  /**
   * Delete at most `limit` (clamped to 1..500) idle peer rows whose last
   * update is at or before `cutoffMs`, oldest first, bounding DO SQLite
   * storage growth and write-lock duration on high-churn tenants.
   */
  pruneIdleOlderThan(cutoffMs: number, limit: number = DEFAULT_ACTIVE_LIST_LIMIT): number {
    const cutoff = requireTimestamp(cutoffMs);
    const bounded = Number.isInteger(limit)
      ? Math.min(Math.max(limit, 1), MAX_ACTIVE_LIST_LIMIT)
      : DEFAULT_ACTIVE_LIST_LIMIT;
    const rows = this.sql
      .exec(
        `SELECT peer_id FROM sync_coord
         WHERE tenant_id = ? AND state = 'idle' AND updated_ms <= ?
         ORDER BY updated_ms ASC, peer_id ASC
         LIMIT ?`,
        this.tenantId,
        cutoff,
        bounded,
      )
      .toArray();
    if (rows.length === 0) return 0;
    const placeholders = rows.map(() => "?").join(", ");
    this.sql.exec(
      `DELETE FROM sync_coord
       WHERE tenant_id = ? AND state = 'idle' AND updated_ms <= ? AND peer_id IN (${placeholders})`,
      this.tenantId,
      cutoff,
      ...rows.map((row) => String(row.peer_id)),
    );
    return rows.length;
  }
}

/** True when a coordination row represents a non-expired active lease at `nowMs`. */
export function isSessionLive(row: Pick<SyncCoordRow, "state" | "updated_ms">, nowMs: number): boolean {
  const ts = requireTimestamp(nowMs);
  return row.state === "active" && ts - row.updated_ms < LIVE_SESSION_TTL_MS;
}

/** Remaining lease TTL in milliseconds (`0` when idle or expired). */
export function sessionTtlRemainingMs(row: Pick<SyncCoordRow, "state" | "updated_ms">, nowMs: number): number {
  const ts = requireTimestamp(nowMs);
  if (row.state !== "active") return 0;
  // If a clock steps backwards, never advertise more than one full lease.
  const remaining = LIVE_SESSION_TTL_MS - Math.max(0, ts - row.updated_ms);
  return remaining > 0 ? remaining : 0;
}

/** Content-free watermark depth summary (author count and summed next_seq). */
export function watermarkDepth(watermark: readonly SyncWatermark[]): { authors: number; totalSeq: number } {
  let totalSeq = 0;
  for (const entry of watermark) {
    totalSeq += entry.next_seq;
  }
  return { authors: watermark.length, totalSeq };
}

function parseSyncCoordRow(row: Record<string, unknown>): SyncCoordRow {
  const state = String(row.state);
  if (state !== "active" && state !== "idle") throw new Error("invalid SyncCoord state");
  const watermark = JSON.parse(String(row.watermark)) as unknown;
  if (!Array.isArray(watermark)) throw new Error("invalid SyncCoord watermark");
  return {
    tenant_id: String(row.tenant_id),
    peer_id: String(row.peer_id),
    session_id: String(row.session_id),
    state,
    watermark: canonicalWatermark(watermark as SyncWatermark[]),
    started_ms: Number(row.started_ms),
    updated_ms: Number(row.updated_ms),
  };
}

function requireTimestamp(ms: number): number {
  if (!Number.isFinite(ms)) throw new Error("invalid sync timestamp");
  return ms;
}

function canonicalWatermark(watermark: SyncWatermark[]): SyncWatermark[] {
  if (!Array.isArray(watermark)) throw new Error("invalid sync watermark");
  const seen = new Set<string>();
  const result = watermark.map((head) => {
    if (
      head === null ||
      typeof head !== "object" ||
      Array.isArray(head) ||
      typeof head.author !== "string" ||
      head.author.trim() === "" ||
      !Number.isSafeInteger(head.next_seq) ||
      head.next_seq < 0 ||
      (head.head !== null && typeof head.head !== "string")
    ) {
      throw new Error("invalid sync watermark");
    }
    if (seen.has(head.author)) throw new Error("duplicate author in sync watermark");
    seen.add(head.author);
    return { author: head.author, next_seq: head.next_seq, head: head.head };
  });
  return result.sort((a, b) => a.author.localeCompare(b.author));
}
/** Total `next_seq` progress across all authors in a sync watermark. */
export function watermarkProgress(watermark: readonly SyncWatermark[]): number {
  let total = 0;
  for (const entry of watermark) {
    if (!Number.isSafeInteger(entry.next_seq) || entry.next_seq < 0) {
      throw new Error("invalid sync watermark");
    }
    total += entry.next_seq;
  }
  return total;
}

/** Deterministic component-wise max merge of two watermarks by author, sorted canonically. */
export function mergeWatermarks(
  a: readonly SyncWatermark[],
  b: readonly SyncWatermark[],
): SyncWatermark[] {
  const left = canonicalWatermark([...a]);
  const right = canonicalWatermark([...b]);
  const merged = new Map<string, SyncWatermark>();
  for (const entry of left) {
    merged.set(entry.author, entry);
  }
  for (const entry of right) {
    const existing = merged.get(entry.author);
    if (!existing) {
      merged.set(entry.author, entry);
      continue;
    }
    if (entry.next_seq > existing.next_seq) {
      merged.set(entry.author, entry);
    } else if (entry.next_seq === existing.next_seq) {
      if (existing.head === null && entry.head !== null) {
        merged.set(entry.author, entry);
      } else if (existing.head !== null && entry.head !== null && entry.head.localeCompare(existing.head) > 0) {
        merged.set(entry.author, entry);
      }
    }
  }
  return Array.from(merged.values()).sort((x, y) => x.author.localeCompare(y.author));
}
