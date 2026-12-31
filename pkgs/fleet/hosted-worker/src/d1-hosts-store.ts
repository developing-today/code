// Low-write D1 persistence for the multi-host control plane (hosts, pools,
// sticky sessions, and session event history). High-frequency telemetry NEVER
// touches D1 (see host-telemetry-store.ts).

import type { D1DatabaseLike } from "./d1-queue-store.ts";
import {
  buildDefaultAmdHost,
  type HostPool,
  type HostRecord,
  type HostSessionEvent,
  type HostSessionRecord,
  type HostsStore,
} from "./hosts.ts";

const DDL = [
  `CREATE TABLE IF NOT EXISTS fleet_hosts (
    host_id TEXT PRIMARY KEY,
    hostname TEXT NOT NULL,
    client_id TEXT,
    instance_id TEXT,
    record_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
  )`,
  `CREATE TABLE IF NOT EXISTS fleet_host_pools (
    pool_id TEXT PRIMARY KEY,
    record_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
  )`,
  `CREATE TABLE IF NOT EXISTS fleet_host_sessions (
    session_id TEXT PRIMARY KEY,
    pinned_host_id TEXT NOT NULL,
    pool_id TEXT,
    status TEXT NOT NULL,
    last_used_at TEXT NOT NULL,
    record_json TEXT NOT NULL
  )`,
  `CREATE TABLE IF NOT EXISTS fleet_host_session_events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL,
    host_id TEXT NOT NULL,
    pool_id TEXT,
    started_at TEXT NOT NULL,
    event_json TEXT NOT NULL
  )`,
  `CREATE INDEX IF NOT EXISTS idx_fleet_host_session_events_sid ON fleet_host_session_events(session_id, seq)`,
];

export class D1HostsStore implements HostsStore {
  private schemaReady: Promise<void> | null = null;

  constructor(private readonly db: D1DatabaseLike) {}

  private async queryRows<T>(sql: string, ...args: (string | number | null)[]): Promise<T[]> {
    const stmt = args.length > 0 ? this.db.prepare(sql).bind(...args) : this.db.prepare(sql);
    const res = await stmt.all();
    return (res.results ?? []) as T[];
  }

  private async execStmt(sql: string, ...args: (string | number | null)[]): Promise<{ changes: number; lastRowId?: number }> {
    const stmt = args.length > 0 ? this.db.prepare(sql).bind(...args) : this.db.prepare(sql);
    const res = await stmt.run();
    return {
      changes: typeof res.meta?.changes === "number" ? res.meta.changes : 0,
      lastRowId: typeof res.meta?.last_row_id === "number" ? res.meta.last_row_id : undefined,
    };
  }

  private ready(): Promise<void> {
    this.schemaReady ??= (async () => {
      for (const sql of DDL) {
        await this.execStmt(sql);
      }
      // Seed amd-6 reference host if table is empty.
      const rows = await this.queryRows<{ n?: number }>("SELECT COUNT(*) AS n FROM fleet_hosts");
      if ((Number(rows[0]?.n) || 0) === 0) {
        const amd = buildDefaultAmdHost();
        await this.execStmt(
          "INSERT OR IGNORE INTO fleet_hosts (host_id, hostname, client_id, instance_id, record_json, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
          amd.host_id,
          amd.hostname,
          amd.client_id ?? null,
          amd.instance_id ?? null,
          JSON.stringify(amd),
          amd.updated_at,
        );
      }
    })();
    return this.schemaReady;
  }

  async listHosts(): Promise<HostRecord[]> {
    await this.ready();
    const rows = await this.queryRows<{ record_json: string }>(
      "SELECT record_json FROM fleet_hosts ORDER BY host_id ASC",
    );
    return rows.map((r) => JSON.parse(r.record_json) as HostRecord);
  }

  async getHost(hostId: string): Promise<HostRecord | null> {
    await this.ready();
    const rows = await this.queryRows<{ record_json: string }>(
      "SELECT record_json FROM fleet_hosts WHERE host_id = ? LIMIT 1",
      hostId,
    );
    return rows[0]?.record_json ? (JSON.parse(rows[0].record_json) as HostRecord) : null;
  }

  async findHostByName(name: string): Promise<HostRecord | null> {
    await this.ready();
    const lower = name.trim().toLowerCase();
    const direct = await this.getHost(name.trim());
    if (direct) return direct;
    const all = await this.listHosts();
    return all.find((h) => h.host_id.toLowerCase() === lower || h.hostname.toLowerCase() === lower) ?? null;
  }

  async upsertHost(host: HostRecord): Promise<HostRecord> {
    await this.ready();
    await this.execStmt(
      `INSERT INTO fleet_hosts (host_id, hostname, client_id, instance_id, record_json, updated_at)
       VALUES (?, ?, ?, ?, ?, ?)
       ON CONFLICT(host_id) DO UPDATE SET
         hostname = excluded.hostname,
         client_id = excluded.client_id,
         instance_id = excluded.instance_id,
         record_json = excluded.record_json,
         updated_at = excluded.updated_at`,
      host.host_id,
      host.hostname,
      host.client_id ?? null,
      host.instance_id ?? null,
      JSON.stringify(host),
      host.updated_at,
    );
    return host;
  }

  async deleteHost(hostId: string): Promise<boolean> {
    await this.ready();
    const res = await this.execStmt("DELETE FROM fleet_hosts WHERE host_id = ?", hostId);
    const removed = res.changes > 0;
    if (removed) {
      const pools = await this.listPools();
      for (const pool of pools) {
        const nextMembers = pool.members.filter((m) => m.host_id !== hostId);
        if (nextMembers.length !== pool.members.length) {
          pool.members = nextMembers;
          pool.updated_at = new Date().toISOString();
          await this.upsertPool(pool);
        }
      }
    }
    return removed;
  }

  async listPools(): Promise<HostPool[]> {
    await this.ready();
    const rows = await this.queryRows<{ record_json: string }>(
      "SELECT record_json FROM fleet_host_pools ORDER BY pool_id ASC",
    );
    return rows.map((r) => JSON.parse(r.record_json) as HostPool);
  }

  async getPool(poolId: string): Promise<HostPool | null> {
    await this.ready();
    const rows = await this.queryRows<{ record_json: string }>(
      "SELECT record_json FROM fleet_host_pools WHERE pool_id = ? LIMIT 1",
      poolId,
    );
    return rows[0]?.record_json ? (JSON.parse(rows[0].record_json) as HostPool) : null;
  }

  async upsertPool(pool: HostPool): Promise<HostPool> {
    await this.ready();
    await this.execStmt(
      `INSERT INTO fleet_host_pools (pool_id, record_json, updated_at)
       VALUES (?, ?, ?)
       ON CONFLICT(pool_id) DO UPDATE SET
         record_json = excluded.record_json,
         updated_at = excluded.updated_at`,
      pool.pool_id,
      JSON.stringify(pool),
      pool.updated_at,
    );
    return pool;
  }

  async deletePool(poolId: string): Promise<boolean> {
    await this.ready();
    const res = await this.execStmt("DELETE FROM fleet_host_pools WHERE pool_id = ?", poolId);
    return res.changes > 0;
  }

  async advancePoolCursor(poolId: string): Promise<number> {
    await this.ready();
    const rows = await this.queryRows<{ cursor: number }>(
      `UPDATE fleet_host_pools
       SET record_json = json_set(record_json, '$.rr_cursor', COALESCE(CAST(json_extract(record_json, '$.rr_cursor') AS INTEGER), 0) + 1)
       WHERE pool_id = ?
       RETURNING CAST(json_extract(record_json, '$.rr_cursor') AS INTEGER) AS cursor`,
      poolId,
    );
    const next = Number(rows[0]?.cursor ?? 1);
    return Math.max(0, next - 1);
  }

  async listSessions(limit = 50): Promise<HostSessionRecord[]> {
    await this.ready();
    const bounded = Math.max(1, Math.min(limit, 200));
    const rows = await this.queryRows<{ record_json: string }>(
      "SELECT record_json FROM fleet_host_sessions ORDER BY last_used_at DESC LIMIT ?",
      bounded,
    );
    return rows.map((r) => JSON.parse(r.record_json) as HostSessionRecord);
  }

  async getSession(sessionId: string): Promise<HostSessionRecord | null> {
    await this.ready();
    const rows = await this.queryRows<{ record_json: string }>(
      "SELECT record_json FROM fleet_host_sessions WHERE session_id = ? LIMIT 1",
      sessionId,
    );
    return rows[0]?.record_json ? (JSON.parse(rows[0].record_json) as HostSessionRecord) : null;
  }

  async upsertSession(session: HostSessionRecord): Promise<HostSessionRecord> {
    await this.ready();
    await this.execStmt(
      `INSERT INTO fleet_host_sessions (session_id, pinned_host_id, pool_id, status, last_used_at, record_json)
       VALUES (?, ?, ?, ?, ?, ?)
       ON CONFLICT(session_id) DO UPDATE SET
         pinned_host_id = excluded.pinned_host_id,
         pool_id = excluded.pool_id,
         status = excluded.status,
         last_used_at = excluded.last_used_at,
         record_json = excluded.record_json`,
      session.session_id,
      session.pinned_host_id,
      session.pool_id,
      session.status,
      session.last_used_at,
      JSON.stringify(session),
    );
    return session;
  }

  async appendSessionEvent(event: HostSessionEvent): Promise<HostSessionEvent> {
    await this.ready();
    const res = await this.execStmt(
      `INSERT INTO fleet_host_session_events (session_id, host_id, pool_id, started_at, event_json)
       VALUES (?, ?, ?, ?, ?)`,
      event.session_id,
      event.host_id,
      event.pool_id,
      event.started_at,
      JSON.stringify(event),
    );
    return { ...event, seq: res.lastRowId };
  }

  async listSessionEvents(sessionId: string, limit = 100): Promise<HostSessionEvent[]> {
    await this.ready();
    const bounded = Math.max(1, Math.min(limit, 500));
    const rows = await this.queryRows<{ seq: number; event_json: string }>(
      `SELECT seq, event_json FROM fleet_host_session_events
       WHERE session_id = ? ORDER BY seq ASC LIMIT ?`,
      sessionId,
      bounded,
    );
    return rows.map((r) => ({ ...(JSON.parse(r.event_json) as HostSessionEvent), seq: Number(r.seq) }));
  }

  async countActiveSessionsByHost(): Promise<Map<string, number>> {
    await this.ready();
    const rows = await this.queryRows<{ pinned_host_id: string; n: number }>(
      `SELECT pinned_host_id, COUNT(*) AS n FROM fleet_host_sessions WHERE status = 'active' GROUP BY pinned_host_id`,
    );
    const out = new Map<string, number>();
    for (const r of rows) {
      out.set(r.pinned_host_id, Number(r.n) || 0);
    }
    return out;
  }
}
