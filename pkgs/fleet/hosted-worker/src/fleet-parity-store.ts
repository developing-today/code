// Low-write D1 + in-memory persistence for hosted fleet parity domains:
//   - fleet_orgs_cache: cached GitHub App installations / organizations
//   - fleet_agent_shortlist: prioritized agent work intake shortlist

import type { AuthDeps } from "./auth.ts";
import type { D1DatabaseLike } from "./d1-queue-store.ts";

export interface FleetOrgCacheRecord {
  login: string;
  id: number | null;
  type: string;
  app_slug?: string;
  installation_id?: number;
  repositories_url?: string;
}

export interface AgentShortlistItem {
  id: string;
  title: string;
  repo?: string;
  issue_number?: number;
  task_id?: number;
  priority: number;
  notes?: string;
  added_by: string;
  created_at: string;
}

export interface AddShortlistInput {
  id?: string;
  title: string;
  repo?: string;
  issue_number?: number;
  task_id?: number;
  priority?: number;
  notes?: string;
  added_by: string;
  created_at: string;
}

export interface FleetParityStore {
  listCachedOrgs(): Promise<{ orgs: FleetOrgCacheRecord[]; synced_at: string | null }>;
  saveOrgs(orgs: FleetOrgCacheRecord[], syncedAt: string): Promise<void>;
  listShortlist(): Promise<AgentShortlistItem[]>;
  addShortlistItem(input: AddShortlistInput): Promise<AgentShortlistItem>;
  removeShortlistItem(id: string): Promise<boolean>;
}

const DDL = [
  `CREATE TABLE IF NOT EXISTS fleet_orgs_cache (
    login TEXT PRIMARY KEY,
    record_json TEXT NOT NULL,
    synced_at TEXT NOT NULL
  )`,
  `CREATE TABLE IF NOT EXISTS fleet_agent_shortlist (
    id TEXT PRIMARY KEY,
    priority INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    record_json TEXT NOT NULL
  )`,
  `CREATE INDEX IF NOT EXISTS idx_fleet_agent_shortlist_order ON fleet_agent_shortlist(priority ASC, created_at ASC, id ASC)`,
];

function mintShortlistId(): string {
  const bytes = new Uint8Array(8);
  crypto.getRandomValues(bytes);
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
  return `sl_${hex}`;
}

export class MemoryFleetParityStore implements FleetParityStore {
  private orgs: FleetOrgCacheRecord[] = [];
  private orgsSyncedAt: string | null = null;
  private readonly shortlist = new Map<string, AgentShortlistItem>();

  async listCachedOrgs(): Promise<{ orgs: FleetOrgCacheRecord[]; synced_at: string | null }> {
    return {
      orgs: this.orgs.map((o) => ({ ...o })),
      synced_at: this.orgsSyncedAt,
    };
  }

  async saveOrgs(orgs: FleetOrgCacheRecord[], syncedAt: string): Promise<void> {
    this.orgs = orgs
      .map((o) => ({ ...o }))
      .sort((a, b) => a.login.toLowerCase().localeCompare(b.login.toLowerCase()));
    this.orgsSyncedAt = syncedAt;
  }

  async listShortlist(): Promise<AgentShortlistItem[]> {
    return [...this.shortlist.values()]
      .sort((a, b) => a.priority - b.priority || a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id))
      .map((item) => ({ ...item }));
  }

  async addShortlistItem(input: AddShortlistInput): Promise<AgentShortlistItem> {
    const id = input.id?.trim() || mintShortlistId();
    const item: AgentShortlistItem = {
      id,
      title: input.title,
      ...(input.repo !== undefined ? { repo: input.repo } : {}),
      ...(input.issue_number !== undefined ? { issue_number: input.issue_number } : {}),
      ...(input.task_id !== undefined ? { task_id: input.task_id } : {}),
      priority: typeof input.priority === "number" && Number.isFinite(input.priority) ? Math.trunc(input.priority) : 100,
      ...(input.notes !== undefined ? { notes: input.notes } : {}),
      added_by: input.added_by,
      created_at: input.created_at,
    };
    this.shortlist.set(id, item);
    return { ...item };
  }

  async removeShortlistItem(id: string): Promise<boolean> {
    return this.shortlist.delete(id);
  }
}

export class D1FleetParityStore implements FleetParityStore {
  private schemaReady: Promise<void> | null = null;

  constructor(private readonly db: D1DatabaseLike) {}

  private async queryRows<T>(sql: string, ...args: (string | number | null)[]): Promise<T[]> {
    const stmt = args.length > 0 ? this.db.prepare(sql).bind(...args) : this.db.prepare(sql);
    const res = await stmt.all();
    return (res.results ?? []) as T[];
  }

  private async execStmt(sql: string, ...args: (string | number | null)[]): Promise<{ changes: number }> {
    const stmt = args.length > 0 ? this.db.prepare(sql).bind(...args) : this.db.prepare(sql);
    const res = await stmt.run();
    return {
      changes: typeof res.meta?.changes === "number" ? res.meta.changes : 0,
    };
  }

  private ready(): Promise<void> {
    this.schemaReady ??= (async () => {
      for (const sql of DDL) {
        await this.execStmt(sql);
      }
    })();
    return this.schemaReady;
  }

  async listCachedOrgs(): Promise<{ orgs: FleetOrgCacheRecord[]; synced_at: string | null }> {
    await this.ready();
    const rows = await this.queryRows<{ record_json: string; synced_at: string }>(
      "SELECT record_json, synced_at FROM fleet_orgs_cache ORDER BY LOWER(login) ASC",
    );
    let syncedAt: string | null = null;
    const orgs: FleetOrgCacheRecord[] = [];
    for (const row of rows) {
      if (syncedAt === null || row.synced_at > syncedAt) {
        syncedAt = row.synced_at;
      }
      orgs.push(JSON.parse(row.record_json) as FleetOrgCacheRecord);
    }
    return { orgs, synced_at: syncedAt };
  }

  async saveOrgs(orgs: FleetOrgCacheRecord[], syncedAt: string): Promise<void> {
    await this.ready();
    await this.execStmt("DELETE FROM fleet_orgs_cache");
    const sorted = [...orgs].sort((a, b) => a.login.toLowerCase().localeCompare(b.login.toLowerCase()));
    for (const org of sorted) {
      await this.execStmt(
        `INSERT INTO fleet_orgs_cache (login, record_json, synced_at)
         VALUES (?, ?, ?)
         ON CONFLICT(login) DO UPDATE SET record_json = excluded.record_json, synced_at = excluded.synced_at`,
        org.login,
        JSON.stringify(org),
        syncedAt,
      );
    }
  }

  async listShortlist(): Promise<AgentShortlistItem[]> {
    await this.ready();
    const rows = await this.queryRows<{ record_json: string }>(
      "SELECT record_json FROM fleet_agent_shortlist ORDER BY priority ASC, created_at ASC, id ASC",
    );
    return rows.map((r) => JSON.parse(r.record_json) as AgentShortlistItem);
  }

  async addShortlistItem(input: AddShortlistInput): Promise<AgentShortlistItem> {
    await this.ready();
    const id = input.id?.trim() || mintShortlistId();
    const priority =
      typeof input.priority === "number" && Number.isFinite(input.priority) ? Math.trunc(input.priority) : 100;
    const item: AgentShortlistItem = {
      id,
      title: input.title,
      ...(input.repo !== undefined ? { repo: input.repo } : {}),
      ...(input.issue_number !== undefined ? { issue_number: input.issue_number } : {}),
      ...(input.task_id !== undefined ? { task_id: input.task_id } : {}),
      priority,
      ...(input.notes !== undefined ? { notes: input.notes } : {}),
      added_by: input.added_by,
      created_at: input.created_at,
    };
    await this.execStmt(
      `INSERT INTO fleet_agent_shortlist (id, priority, created_at, record_json)
       VALUES (?, ?, ?, ?)
       ON CONFLICT(id) DO UPDATE SET priority = excluded.priority, created_at = excluded.created_at, record_json = excluded.record_json`,
      item.id,
      item.priority,
      item.created_at,
      JSON.stringify(item),
    );
    return item;
  }

  async removeShortlistItem(id: string): Promise<boolean> {
    await this.ready();
    const res = await this.execStmt("DELETE FROM fleet_agent_shortlist WHERE id = ?", id);
    return res.changes > 0;
  }
}

const defaultMemoryParityStore = new MemoryFleetParityStore();

export function fleetParityStoreFrom(deps: AuthDeps): FleetParityStore {
  return deps.fleetParityStore ?? defaultMemoryParityStore;
}
