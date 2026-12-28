// Durable audit and idempotency store for typed fleet.* MCP tools (#32235).
// Follows the same D1 posture as D1MetadataStore / D1DecisionsStore:
// lazy CREATE TABLE IF NOT EXISTS on first use against the Worker's QUEUE_D1
// binding, parameterized queries only, no new Worker binding required.
//
// Idempotency semantics (IC-3):
//   - Claiming a fresh idempotency_key atomically inserts status = "in_progress"
//     with request_hash = SHA-256 of canonical { tool, args, repo, agent_id }.
//   - Retrying the same idempotency_key with the SAME request_hash returns the
//     cached result (if completed) or "in_progress" (if still executing).
//   - Reusing an idempotency_key with a DIFFERENT request_hash returns
//     "conflict" (caller responds 409 idempotency_conflict).

import { D1DatabaseClient, type D1Client, type D1DatabaseLike } from "./d1-queue-store.ts";

export const MCP_AUDIT_TABLE_DDL = `CREATE TABLE IF NOT EXISTS fleet_mcp_audit (
  idempotency_key TEXT PRIMARY KEY NOT NULL,
  request_hash TEXT NOT NULL,
  tool TEXT NOT NULL,
  agent_id TEXT NOT NULL,
  seat TEXT NOT NULL,
  repo TEXT,
  status TEXT NOT NULL CHECK (status IN ('in_progress', 'ok', 'error')),
  http_status INTEGER NOT NULL,
  result_hash TEXT,
  result_json TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
)`;

export const MCP_AUDIT_AGENT_INDEX_DDL =
  "CREATE INDEX IF NOT EXISTS fleet_mcp_audit_agent ON fleet_mcp_audit (agent_id, created_at)";

export interface McpAuditRecord {
  idempotencyKey: string;
  requestHash: string;
  tool: string;
  agentId: string;
  seat: string;
  repo: string | null;
  status: "in_progress" | "ok" | "error";
  httpStatus: number;
  resultHash: string | null;
  resultJson: string | null;
  createdAt: string;
  updatedAt: string;
}

export type ClaimResult =
  | { kind: "claimed" }
  | { kind: "replay"; record: McpAuditRecord }
  | { kind: "conflict"; existing: McpAuditRecord }
  | { kind: "in_progress"; existing: McpAuditRecord };

export interface McpAuditStore {
  claimIdempotency(input: {
    idempotencyKey: string;
    requestHash: string;
    tool: string;
    agentId: string;
    seat: string;
    repo: string | null;
    nowIso: string;
  }): Promise<ClaimResult>;

  completeIdempotency(input: {
    idempotencyKey: string;
    status: "ok" | "error";
    httpStatus: number;
    resultHash: string;
    resultJson: string;
    nowIso: string;
  }): Promise<void>;

  releaseIdempotency(idempotencyKey: string): Promise<void>;

  get(idempotencyKey: string): Promise<McpAuditRecord | null>;

  recordAuditOnly(record: Omit<McpAuditRecord, "updatedAt">): Promise<void>;

  listRecent(limit?: number): Promise<McpAuditRecord[]>;
}

function asString(v: unknown, col: string): string {
  if (typeof v !== "string") throw new Error(`mcp audit store (d1): column ${col} is not text`);
  return v;
}

function asStringOrNull(v: unknown, col: string): string | null {
  if (v === null || v === undefined) return null;
  if (typeof v !== "string") throw new Error(`mcp audit store (d1): column ${col} is not text/null`);
  return v;
}

function readRow(row: Record<string, unknown>): McpAuditRecord {
  const status = asString(row["status"], "status");
  if (status !== "in_progress" && status !== "ok" && status !== "error") {
    throw new Error(`mcp audit store (d1): unexpected status ${status}`);
  }
  const httpStatus = row["http_status"];
  if (typeof httpStatus !== "number" || !Number.isFinite(httpStatus)) {
    throw new Error("mcp audit store (d1): column http_status is not numeric");
  }
  return {
    idempotencyKey: asString(row["idempotency_key"], "idempotency_key"),
    requestHash: asString(row["request_hash"], "request_hash"),
    tool: asString(row["tool"], "tool"),
    agentId: asString(row["agent_id"], "agent_id"),
    seat: asString(row["seat"], "seat"),
    repo: asStringOrNull(row["repo"], "repo"),
    status,
    httpStatus,
    resultHash: asStringOrNull(row["result_hash"], "result_hash"),
    resultJson: asStringOrNull(row["result_json"], "result_json"),
    createdAt: asString(row["created_at"], "created_at"),
    updatedAt: asString(row["updated_at"], "updated_at"),
  };
}

export class D1McpAuditStore implements McpAuditStore {
  private ready: Promise<void> | null = null;

  constructor(private readonly client: D1Client) {}

  private ensure(): Promise<void> {
    this.ready ??= (async () => {
      await this.client.execute({ sql: MCP_AUDIT_TABLE_DDL, args: [] });
      await this.client.execute({ sql: MCP_AUDIT_AGENT_INDEX_DDL, args: [] });
    })().catch((err) => {
      this.ready = null;
      throw err;
    });
    return this.ready;
  }

  async claimIdempotency(input: {
    idempotencyKey: string;
    requestHash: string;
    tool: string;
    agentId: string;
    seat: string;
    repo: string | null;
    nowIso: string;
  }): Promise<ClaimResult> {
    await this.ensure();
    const res = await this.client.execute({
      sql: `INSERT INTO fleet_mcp_audit
        (idempotency_key, request_hash, tool, agent_id, seat, repo, status, http_status, result_hash, result_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, 'in_progress', 0, NULL, NULL, ?, ?)
        ON CONFLICT (idempotency_key) DO NOTHING`,
      args: [
        input.idempotencyKey,
        input.requestHash,
        input.tool,
        input.agentId,
        input.seat,
        input.repo,
        input.nowIso,
        input.nowIso,
      ],
    });
    if (res.affectedRowCount === 1) {
      return { kind: "claimed" };
    }
    const existing = await this.get(input.idempotencyKey);
    if (!existing) {
      throw new Error("mcp audit store (d1): conflict without existing row");
    }
    if (existing.requestHash !== input.requestHash) {
      return { kind: "conflict", existing };
    }
    if (existing.status === "in_progress") {
      return { kind: "in_progress", existing };
    }
    return { kind: "replay", record: existing };
  }

  async completeIdempotency(input: {
    idempotencyKey: string;
    status: "ok" | "error";
    httpStatus: number;
    resultHash: string;
    resultJson: string;
    nowIso: string;
  }): Promise<void> {
    await this.ensure();
    await this.client.execute({
      sql: `UPDATE fleet_mcp_audit
        SET status = ?, http_status = ?, result_hash = ?, result_json = ?, updated_at = ?
        WHERE idempotency_key = ?`,
      args: [input.status, input.httpStatus, input.resultHash, input.resultJson, input.nowIso, input.idempotencyKey],
    });
  }

  async releaseIdempotency(idempotencyKey: string): Promise<void> {
    await this.ensure();
    await this.client.execute({
      sql: `DELETE FROM fleet_mcp_audit WHERE idempotency_key = ? AND status = 'in_progress'`,
      args: [idempotencyKey],
    });
  }

  async get(idempotencyKey: string): Promise<McpAuditRecord | null> {
    await this.ensure();
    const res = await this.client.execute({
      sql: `SELECT idempotency_key, request_hash, tool, agent_id, seat, repo, status, http_status, result_hash, result_json, created_at, updated_at
        FROM fleet_mcp_audit WHERE idempotency_key = ?`,
      args: [idempotencyKey],
    });
    const row = res.rows[0];
    return row ? readRow(row) : null;
  }

  async recordAuditOnly(record: Omit<McpAuditRecord, "updatedAt">): Promise<void> {
    await this.ensure();
    await this.client.execute({
      sql: `INSERT INTO fleet_mcp_audit
        (idempotency_key, request_hash, tool, agent_id, seat, repo, status, http_status, result_hash, result_json, created_at, updated_at)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT (idempotency_key) DO NOTHING`,
      args: [
        record.idempotencyKey,
        record.requestHash,
        record.tool,
        record.agentId,
        record.seat,
        record.repo,
        record.status,
        record.httpStatus,
        record.resultHash,
        record.resultJson,
        record.createdAt,
        record.createdAt,
      ],
    });
  }

  async listRecent(limit = 50): Promise<McpAuditRecord[]> {
    await this.ensure();
    const bounded = Math.max(1, Math.min(200, Math.floor(limit)));
    const res = await this.client.execute({
      sql: `SELECT idempotency_key, request_hash, tool, agent_id, seat, repo, status, http_status, result_hash, result_json, created_at, updated_at
        FROM fleet_mcp_audit ORDER BY created_at DESC LIMIT ?`,
      args: [bounded],
    });
    return res.rows.map(readRow);
  }
}

export class MemoryMcpAuditStore implements McpAuditStore {
  private readonly records = new Map<string, McpAuditRecord>();

  async claimIdempotency(input: {
    idempotencyKey: string;
    requestHash: string;
    tool: string;
    agentId: string;
    seat: string;
    repo: string | null;
    nowIso: string;
  }): Promise<ClaimResult> {
    const existing = this.records.get(input.idempotencyKey);
    if (!existing) {
      this.records.set(input.idempotencyKey, {
        idempotencyKey: input.idempotencyKey,
        requestHash: input.requestHash,
        tool: input.tool,
        agentId: input.agentId,
        seat: input.seat,
        repo: input.repo,
        status: "in_progress",
        httpStatus: 0,
        resultHash: null,
        resultJson: null,
        createdAt: input.nowIso,
        updatedAt: input.nowIso,
      });
      return { kind: "claimed" };
    }
    if (existing.requestHash !== input.requestHash) {
      return { kind: "conflict", existing: { ...existing } };
    }
    if (existing.status === "in_progress") {
      return { kind: "in_progress", existing: { ...existing } };
    }
    return { kind: "replay", record: { ...existing } };
  }

  async completeIdempotency(input: {
    idempotencyKey: string;
    status: "ok" | "error";
    httpStatus: number;
    resultHash: string;
    resultJson: string;
    nowIso: string;
  }): Promise<void> {
    const existing = this.records.get(input.idempotencyKey);
    if (!existing) return;
    existing.status = input.status;
    existing.httpStatus = input.httpStatus;
    existing.resultHash = input.resultHash;
    existing.resultJson = input.resultJson;
    existing.updatedAt = input.nowIso;
  }

  async releaseIdempotency(idempotencyKey: string): Promise<void> {
    const existing = this.records.get(idempotencyKey);
    if (existing && existing.status === "in_progress") {
      this.records.delete(idempotencyKey);
    }
  }

  async get(idempotencyKey: string): Promise<McpAuditRecord | null> {
    const existing = this.records.get(idempotencyKey);
    return existing ? { ...existing } : null;
  }

  async recordAuditOnly(record: Omit<McpAuditRecord, "updatedAt">): Promise<void> {
    if (!this.records.has(record.idempotencyKey)) {
      this.records.set(record.idempotencyKey, { ...record, updatedAt: record.createdAt });
    }
  }

  async listRecent(limit = 50): Promise<McpAuditRecord[]> {
    const bounded = Math.max(1, Math.min(200, Math.floor(limit)));
    return [...this.records.values()]
      .sort((a, b) => b.createdAt.localeCompare(a.createdAt))
      .slice(0, bounded)
      .map((r) => ({ ...r }));
  }
}

export function openD1McpAuditStore(db: D1DatabaseLike): D1McpAuditStore {
  return new D1McpAuditStore(new D1DatabaseClient(db));
}
