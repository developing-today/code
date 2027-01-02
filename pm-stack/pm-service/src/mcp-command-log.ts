/**
 * Live MCP command log (#36123): one row per JSON-RPC command that
 * arrives at the mcpx door, recorded by mcpx through the
 * PM_MANAGED_AUTHORITY service binding and read back by the PM
 * Console's default (Live) view.
 *
 * Rows live in PM_AUTH_DB beside the other audit tables: metadata
 * (when, who, method/tool, outcome, latency) plus redacted, capped
 * parameters (#37134) so an event opens with everything it carried.
 * Results are never recorded. Storage design + cost model:
 * pm-stack/docs/mcp-event-storage.md.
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
  latency_ms INTEGER NOT NULL,
  params_json TEXT,
  params_bytes INTEGER NOT NULL DEFAULT 0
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
  params: unknown;
  paramsBytes: number;
}

export interface McpCommandRow extends McpCommandEntry {
  seq: number;
}

export const MAX_PARAMS_BYTES = 8192;
const SECRET_KEY = /(token|secret|password|passwd|api[-_]?key|authorization|credential|private[-_]?key|bearer)/i;
function redactParams(value: unknown, depth = 0): unknown {
  if (typeof value === "string") return value.length > 512 ? value.slice(0, 512) + "…" : value;
  if (Array.isArray(value)) return depth >= 6 ? "[deep]" : value.slice(0, 50).map((v) => redactParams(v, depth + 1));
  if (value && typeof value === "object") {
    if (depth >= 6) return "[deep]";
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>).slice(0, 100))
      out[k] = SECRET_KEY.test(k) ? "[redacted]" : redactParams(v, depth + 1);
    return out;
  }
  return value ?? null;
}
/** Params re-checked here even though mcpx already redacted them:
 * the binding caller is not trusted with what lands in the log. */
export function cleanParams(raw: unknown): { params: unknown; paramsBytes: number } {
  if (raw === undefined || raw === null) return { params: null, paramsBytes: 0 };
  const redacted = redactParams(raw);
  const json = JSON.stringify(redacted) ?? "null";
  if (json.length <= MAX_PARAMS_BYTES) return { params: redacted, paramsBytes: json.length };
  return { params: { truncated: true, preview: json.slice(0, MAX_PARAMS_BYTES) }, paramsBytes: json.length };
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
    ...cleanParams(entry.params),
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
  // Columns added after the table first shipped (#37134); adding an
  // existing column errors, which is the already-migrated case.
  for (const ddl of [
    "ALTER TABLE pm_mcp_command_log ADD COLUMN params_json TEXT",
    "ALTER TABLE pm_mcp_command_log ADD COLUMN params_bytes INTEGER NOT NULL DEFAULT 0",
  ]) {
    try { await stmt(db, ddl, []).run(); } catch { /* already there */ }
  }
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
        "INSERT INTO pm_mcp_command_log (at, who, method, tool, status, outcome, latency_ms, params_json, params_bytes) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        [entry.at, entry.who, entry.method, entry.tool, entry.status, entry.outcome, entry.latencyMs,
         entry.params === null ? null : JSON.stringify(entry.params), entry.paramsBytes],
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
            "SELECT seq, at, who, method, tool, status, outcome, latency_ms, params_bytes FROM pm_mcp_command_log WHERE seq < ? ORDER BY seq DESC LIMIT ?",
            [Math.floor(before), capped],
          ).all<Record<string, unknown>>()
        : await stmt(
            this.db,
            "SELECT seq, at, who, method, tool, status, outcome, latency_ms, params_bytes FROM pm_mcp_command_log ORDER BY seq DESC LIMIT ?",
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
      params: null,
      paramsBytes: Number(row.params_bytes ?? 0),
    }));
  }

  /** One event with its parameters, by seq — a point read. */
  async detail(seq: number): Promise<McpCommandRow | null> {
    await ensureTable(this.db);
    const rows = await stmt(
      this.db,
      "SELECT seq, at, who, method, tool, status, outcome, latency_ms, params_json, params_bytes FROM pm_mcp_command_log WHERE seq = ?",
      [Math.floor(seq)],
    ).all<Record<string, unknown>>();
    if (rows.success !== true || !Array.isArray(rows.results)) throw new Error("command log unavailable");
    const row = rows.results[0];
    if (!row) return null;
    let params: unknown = null;
    if (typeof row.params_json === "string") { try { params = JSON.parse(row.params_json); } catch { params = null; } }
    return {
      seq: Number(row.seq), at: Number(row.at), who: String(row.who), method: String(row.method),
      tool: row.tool === null || row.tool === undefined ? null : String(row.tool),
      status: Number(row.status),
      outcome: row.outcome === "refused" || row.outcome === "failed" ? row.outcome : "done",
      latencyMs: Number(row.latency_ms), params, paramsBytes: Number(row.params_bytes ?? 0),
    };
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
  const detailMatch = url.pathname.match(/^\/api\/mcp\/commands\/(\d+)$/);
  if (detailMatch) {
    try {
      const command = await new McpCommandLog(db).detail(Number(detailMatch[1]));
      return command ? json({ command }) : json({ error: "not_found" }, 404);
    } catch { return json({ error: "command_log_unavailable" }, 503); }
  }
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
