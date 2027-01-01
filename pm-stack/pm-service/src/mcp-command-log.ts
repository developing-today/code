/**
 * Live MCP command log (#36123): one row per JSON-RPC command that
 * arrives at the mcpx door, recorded by mcpx through the
 * PM_MANAGED_AUTHORITY service binding and read back by the PM
 * Console's default (Live) view.
 *
 * Rows live in PM_AUTH_DB beside the other audit tables. Only
 * metadata is kept — when, who, which method/tool, how it came out,
 * how long it took. Arguments and results are never recorded.
 * Retention is bounded: rows older than seven days are pruned on
 * write, and a single request can add at most MAX_PER_REQUEST rows.
 */
import type { BrowserOAuthD1Database } from "./browser-oauth-storage.ts";

export const MCP_COMMAND_LOG_DDL = `CREATE TABLE IF NOT EXISTS pm_mcp_command_log (
  seq INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  who TEXT NOT NULL,
  method TEXT NOT NULL,
  tool TEXT,
  status INTEGER NOT NULL,
  outcome TEXT NOT NULL CHECK (outcome IN ('done','refused','failed')),
  latency_ms INTEGER NOT NULL
)`;
export const MCP_COMMAND_LOG_INDEX_DDL =
  "CREATE INDEX IF NOT EXISTS pm_mcp_command_log_at ON pm_mcp_command_log (at DESC, seq DESC)";

export const MAX_COMMANDS_PER_REQUEST = 20;
export const COMMAND_LOG_RETENTION_MS = 7 * 24 * 60 * 60 * 1000;

export interface McpCommandEntry {
  at: number;
  who: string;
  method: string;
  tool: string | null;
  status: number;
  outcome: "done" | "refused" | "failed";
  latencyMs: number;
}

export interface McpCommandRow extends McpCommandEntry {
  seq: number;
}

const clean = (value: unknown, max: number): string =>
  typeof value === "string"
    ? value
        .replace(/[\u0000-\u001f\u007f]/g, " ")
        .trim()
        .slice(0, max)
    : "";

/** One entry as mcpx sent it, made safe to store; null when it is
 * not a command at all. Nothing here trusts the caller: every field
 * is re-checked and capped. */
export function cleanCommandEntry(raw: unknown, now: number): McpCommandEntry | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const entry = raw as Record<string, unknown>;
  const method = clean(entry.method, 80);
  if (!method) return null;
  const atRaw = typeof entry.at === "number" && Number.isFinite(entry.at) ? Math.floor(entry.at) : now;
  // A clock far in the future or past is a broken sender, not history.
  const at = Math.min(Math.max(atRaw, now - COMMAND_LOG_RETENTION_MS), now + 60_000);
  const statusRaw = typeof entry.status === "number" && Number.isFinite(entry.status) ? Math.floor(entry.status) : 0;
  const status = Math.min(Math.max(statusRaw, 0), 599);
  const outcome =
    entry.outcome === "done" || entry.outcome === "refused" || entry.outcome === "failed"
      ? entry.outcome
      : status >= 200 && status < 300
        ? "done"
        : status === 401 || status === 403
          ? "refused"
          : "failed";
  const latencyRaw =
    typeof entry.latencyMs === "number" && Number.isFinite(entry.latencyMs) ? Math.floor(entry.latencyMs) : 0;
  return {
    at,
    who: clean(entry.who, 120) || "Unknown",
    method,
    tool: clean(entry.tool, 160) || null,
    status,
    outcome,
    latencyMs: Math.min(Math.max(latencyRaw, 0), 600_000),
  };
}

interface Statement {
  bind(...values: (string | number | null)[]): Statement;
  all<T>(): Promise<{ success: boolean; results?: T[] }>;
  run(): Promise<{ success: boolean }>;
}
const stmt = (db: BrowserOAuthD1Database, sql: string, values: readonly (string | number | null)[]): Statement => {
  const prepared = db.prepare(sql) as unknown as Statement;
  return values.length === 0 ? prepared : prepared.bind(...values);
};

async function ensureTable(db: BrowserOAuthD1Database): Promise<void> {
  const created = await stmt(db, MCP_COMMAND_LOG_DDL, []).run();
  if (created.success !== true) throw new Error("command log unavailable");
  const indexed = await stmt(db, MCP_COMMAND_LOG_INDEX_DDL, []).run();
  if (indexed.success !== true) throw new Error("command log unavailable");
}

export class McpCommandLog {
  constructor(private readonly db: BrowserOAuthD1Database) {}

  /** Record the commands from one mcpx request. Returns how many
   * rows were kept. Prunes past the retention window in the same
   * pass so the table cannot grow without bound. */
  async record(rawEntries: unknown, now = Date.now()): Promise<number> {
    if (!Array.isArray(rawEntries)) return 0;
    const entries = rawEntries
      .slice(0, MAX_COMMANDS_PER_REQUEST)
      .map((raw) => cleanCommandEntry(raw, now))
      .filter((entry): entry is McpCommandEntry => entry !== null);
    if (entries.length === 0) return 0;
    await ensureTable(this.db);
    for (const entry of entries) {
      const inserted = await stmt(
        this.db,
        "INSERT INTO pm_mcp_command_log (at, who, method, tool, status, outcome, latency_ms) VALUES (?, ?, ?, ?, ?, ?, ?)",
        [entry.at, entry.who, entry.method, entry.tool, entry.status, entry.outcome, entry.latencyMs],
      ).run();
      if (inserted.success !== true) throw new Error("command log unavailable");
    }
    await stmt(this.db, "DELETE FROM pm_mcp_command_log WHERE at < ?", [now - COMMAND_LOG_RETENTION_MS]).run();
    return entries.length;
  }

  /** Newest first. `before` is the last seq already seen, for
   * reading further back. */
  async list(limit = 100, before?: number): Promise<McpCommandRow[]> {
    await ensureTable(this.db);
    const capped = Math.min(Math.max(Math.floor(limit) || 100, 1), 200);
    const rows =
      before !== undefined && Number.isFinite(before)
        ? await stmt(
            this.db,
            "SELECT seq, at, who, method, tool, status, outcome, latency_ms FROM pm_mcp_command_log WHERE seq < ? ORDER BY seq DESC LIMIT ?",
            [Math.floor(before), capped],
          ).all<Record<string, unknown>>()
        : await stmt(
            this.db,
            "SELECT seq, at, who, method, tool, status, outcome, latency_ms FROM pm_mcp_command_log ORDER BY seq DESC LIMIT ?",
            [capped],
          ).all<Record<string, unknown>>();
    if (rows.success !== true || !Array.isArray(rows.results)) throw new Error("command log unavailable");
    return rows.results.map((row) => ({
      seq: Number(row.seq),
      at: Number(row.at),
      who: String(row.who),
      method: String(row.method),
      tool: row.tool === null || row.tool === undefined ? null : String(row.tool),
      status: Number(row.status),
      outcome: row.outcome === "refused" || row.outcome === "failed" ? row.outcome : "done",
      latencyMs: Number(row.latency_ms),
    }));
  }
}

export const MCP_COMMANDS_PATH = "/api/mcp/commands";

/** The console's read of the feed. The caller (worker.ts) has
 * already signed the person in and checked their standing; this
 * only answers with the newest commands. */
export async function handleMcpCommandsRead(req: Request, db: BrowserOAuthD1Database | undefined): Promise<Response> {
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), {
      status,
      headers: { "content-type": "application/json", "cache-control": "no-store" },
    });
  if (req.method !== "GET") return json({ error: "method_not_allowed" }, 405);
  if (!db) return json({ error: "command_log_unavailable" }, 503);
  const url = new URL(req.url);
  const limit = Number(url.searchParams.get("limit") ?? "100");
  const beforeRaw = url.searchParams.get("before");
  const before = beforeRaw === null ? undefined : Number(beforeRaw);
  try {
    const commands = await new McpCommandLog(db).list(
      Number.isFinite(limit) ? limit : 100,
      before !== undefined && Number.isFinite(before) ? before : undefined,
    );
    return json({ commands, asOf: Date.now() });
  } catch {
    return json({ error: "command_log_unavailable" }, 503);
  }
}
