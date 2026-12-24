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
    const prior = this.get(peerId);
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
    const durableWatermark = prior && !sameSession ? prior.watermark : watermark;
    return this.persistActive(peerId, sessionId, durableWatermark, started, now);
  }

  /** Advance the durable resume point after an accepted sync message. */
  advance(peerId: string, sessionId: string, watermark: SyncWatermark[]): SyncCoordRow {
    if (!peerId || !peerId.trim() || !sessionId || !sessionId.trim()) {
      throw new Error("invalid sync peer or session id");
    }
    const now = requireTimestamp(this.now());
    const prior = this.get(peerId);
    if (
      !prior ||
      prior.session_id !== sessionId ||
      prior.state !== "active" ||
      now - prior.updated_ms >= LIVE_SESSION_TTL_MS
    ) {
      throw new SyncCoordConflict();
    }
    return this.persistActive(peerId, sessionId, watermark, prior.started_ms, now);
  }

  private persistActive(
    peerId: string,
    sessionId: string,
    watermark: SyncWatermark[],
    started: number,
    now: number,
  ): SyncCoordRow {
    const canonical = canonicalWatermark(watermark);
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
      JSON.stringify(canonical),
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
    return parseSyncCoordRow(rows[0]);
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
    return rows.map(parseSyncCoordRow);
  }

  /** Count expired active sessions whose TTL has elapsed for this tenant in O(1) memory. */
  countStale(nowMs: number = this.now()): number {
    const cutoff = requireTimestamp(nowMs) - LIVE_SESSION_TTL_MS;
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
    const ts = requireTimestamp(nowMs);
    const stale = this.countStale(ts);
    if (stale === 0) return 0;
    const cutoff = ts - LIVE_SESSION_TTL_MS;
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
