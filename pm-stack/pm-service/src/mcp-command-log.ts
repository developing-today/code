/**
 * Live MCP command log (#36123): one row per JSON-RPC command that
 * arrives at the mcpx door, recorded by mcpx through the
 * PM_MANAGED_AUTHORITY service binding and read back by the PM
 * Console's default (Live) view.
 *
 * Rows live in PM_AUTH_DB beside the other audit tables: metadata
 * (when, who, method/tool, outcome, latency) plus redacted, capped
 * parameters and response and a meta record (request id, the client
 * claims the caller presented, and what redaction/trimming removed)
 * so an event opens with everything it carried. Storage design +
 * cost model: pm-stack/docs/mcp-event-storage.md.
 * Retention is bounded: rows older than seven days are pruned on
 * write, and a single request can add at most MAX_PER_REQUEST rows.
 *
 * The binding caller is never trusted with what lands in the log:
 * params and response are re-trimmed and re-redacted here even
 * though mcpx already trimmed them, and the meta claims are
 * re-sanitized and capped. Redaction notes the caller recorded for
 * values it had already trimmed (so the original length is no
 * longer visible here) are kept after sanitizing, merged with the
 * notes this pass produces; a note can only ever say more was
 * removed, never put a value back.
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
  params_bytes INTEGER NOT NULL DEFAULT 0,
  response_json TEXT,
  response_bytes INTEGER NOT NULL DEFAULT 0,
  meta_json TEXT
)`;
export const MCP_COMMAND_LOG_INDEX_DDL =
  "CREATE INDEX IF NOT EXISTS pm_mcp_command_log_at ON pm_mcp_command_log (at DESC, seq DESC)";

export const MAX_COMMANDS_PER_REQUEST = 20;
export const COMMAND_LOG_RETENTION_MS = 7 * 24 * 60 * 60 * 1000;

/** The client identity the caller presented, as claims: recorded
 * for the detail view, never used to decide anything here. */
export interface McpCommandClientClaims {
  authMethod: string | null;
  clientId: string | null;
  seat: string | null;
  agentId: string | null;
  scopes: string[];
  resource: string | null;
}

/** What trimming/redaction did at one path. `trimmed` holds the
 * [start, end) ranges that were cut, in characters for a string,
 * items for an array, keys for an object, and JSON characters for
 * the whole payload at "$" when the byte cap cut it.
 * `originalLength` is the length before the cut, in the same unit. */
export interface McpRedactionNote {
  trimmed?: [number, number][];
  originalLength?: number;
  secret?: true;
  depth?: true;
  kind?: string;
}

/** Redaction notes as a tree mirroring the payload: the leaf for a
 * long attribute sits at its own name, e.g.
 * redaction.params.arguments.longattr.trimmed = [[512, 1234]] with
 * originalLength 1234. "$" is the whole-payload byte-cap cut.
 * Internally notes are handled as a path-keyed map and converted
 * at the boundary. */
export interface McpRedactionNode extends McpRedactionNote {
  [key: string]: unknown;
}
export type McpRedactionMap = Record<string, McpRedactionNode>;
type RedactionPathMap = Record<string, McpRedactionNote>;

export interface McpCommandMeta {
  requestId: string | number | null;
  client: McpCommandClientClaims;
  redaction: { params: McpRedactionMap; response: McpRedactionMap };
  /** Length of the redacted params JSON before the byte cap. */
  paramsBytes: number;
  /** Length of the redacted response JSON before the byte cap. */
  responseBytes: number;
  /** True when a response was captured (a recorded JSON null
   * counts); false when none was, so `response: null` on its own
   * never has to guess which it was. */
  responseRecorded: boolean;
}

export interface McpCommandEntry {
  at: number;
  who: string;
  method: string;
  tool: string | null;
  status: number;
  outcome: "done" | "refused" | "failed";
  latencyMs: number;
  requestId: string | number | null;
  params: unknown;
  paramsBytes: number;
  response: unknown;
  responseBytes: number;
  meta: McpCommandMeta;
}

/** One event in full, as the detail read answers it. `meta` is
 * null on rows recorded before meta was kept. */
export interface McpCommandRow extends Omit<McpCommandEntry, "meta"> {
  seq: number;
  meta: McpCommandMeta | null;
}

/** One event as the list answers it: lean, with no params,
 * response, or meta payloads — those load per event on open. */
export interface McpCommandListRow {
  seq: number;
  at: number;
  who: string;
  method: string;
  tool: string | null;
  status: number;
  outcome: "done" | "refused" | "failed";
  latencyMs: number;
  paramsBytes: number;
  responseBytes: number;
}

export const MAX_PARAMS_BYTES = 8192;
export const MAX_RESPONSE_BYTES = 8192;
const MAX_STRING_CHARS = 512;
const MAX_ARRAY_ITEMS = 50;
const MAX_OBJECT_KEYS = 100;
const MAX_DEPTH = 6;
const MAX_KEY_CHARS = 128;
const MAX_REDACTION_NOTES = 256;
const MAX_SCOPES = 64;
const SECRET_KEY = /(token|secret|password|passwd|api[-_]?key|authorization|credential|private[-_]?key|bearer)/i;

const isRecord = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === "object" && !Array.isArray(value);

const clean = (value: unknown, max: number): string =>
  typeof value === "string"
    ? value
        .replace(/[\u0000-\u001f\u007f]/g, " ")
        .trim()
        .slice(0, max)
    : "";

const cleanOrNull = (value: unknown, max: number): string | null => clean(value, max) || null;

/** A caller-claimed count, made safe to store and show. */
const cleanCount = (value: unknown): number =>
  typeof value === "number" && Number.isFinite(value) ? Math.min(Math.max(Math.floor(value), 0), 1_000_000_000) : 0;

function cleanRequestId(value: unknown): string | number | null {
  if (typeof value === "number" && Number.isFinite(value)) return value;
  return cleanOrNull(value, 128);
}

function cleanClientClaims(raw: unknown): McpCommandClientClaims {
  const client = isRecord(raw) ? raw : {};
  const scopes: string[] = [];
  if (Array.isArray(client.scopes)) {
    for (const scope of client.scopes) {
      const cleaned = clean(scope, 128);
      if (cleaned && !scopes.includes(cleaned)) scopes.push(cleaned);
      if (scopes.length >= MAX_SCOPES) break;
    }
  }
  // The resource is an audience URL; a query or fragment on it is
  // not part of the claim and could carry something private.
  const resource = clean(client.resource, 512).split(/[?#]/)[0] || null;
  return {
    authMethod: cleanOrNull(client.authMethod ?? client.auth_method, 64),
    clientId: cleanOrNull(client.clientId ?? client.client_id, 160),
    seat: cleanOrNull(client.seat, 120),
    agentId: cleanOrNull(client.agentId ?? client.agent_id, 160),
    scopes,
    resource,
  };
}

/** Caller-recorded redaction notes, kept only in the shape this
 * log itself writes: bounded paths, bounded ranges, no extra
 * fields riding along into storage. */
function cleanRedactionMap(raw: unknown): RedactionPathMap {
  const out: RedactionPathMap = {};
  if (!isRecord(raw)) return out;
  for (const [path, value] of Object.entries(raw)) {
    if (Object.keys(out).length >= MAX_REDACTION_NOTES) break;
    if (path.length > 512 || !/^\$(?:\.|\[|$)/.test(path) || !isRecord(value)) continue;
    const note: McpRedactionNote = {};
    if (Array.isArray(value.trimmed)) {
      const ranges: [number, number][] = [];
      for (const range of value.trimmed.slice(0, 8)) {
        if (!Array.isArray(range) || range.length !== 2) continue;
        const start = cleanCount(range[0]);
        const end = cleanCount(range[1]);
        if (end > start) ranges.push([start, end]);
      }
      if (ranges.length) note.trimmed = ranges;
    }
    const originalLength = cleanCount(value.originalLength);
    if (originalLength > 0) note.originalLength = originalLength;
    if (value.secret === true) note.secret = true;
    if (value.depth === true) note.depth = true;
    const kind = clean(value.kind, 32);
    if (kind) note.kind = kind;
    if (Object.keys(note).length) out[path] = note;
  }
  return out;
}

/** Caller notes (for cuts already made before the payload reached
 * here) merged with this pass's notes: ranges union, the larger
 * original length wins, secret/depth stick. */
function mergeRedaction(incoming: RedactionPathMap, own: RedactionPathMap): RedactionPathMap {
  const out: RedactionPathMap = { ...incoming };
  for (const [path, note] of Object.entries(own)) {
    const prior = out[path];
    if (!prior) {
      if (Object.keys(out).length < MAX_REDACTION_NOTES || path === "$") out[path] = note;
      continue;
    }
    const merged: McpRedactionNote = { ...prior, ...note };
    const ranges = [...(prior.trimmed ?? []), ...(note.trimmed ?? [])].sort((a, b) => a[0] - b[0]);
    if (ranges.length) {
      const union: [number, number][] = [];
      for (const range of ranges) {
        const last = union[union.length - 1];
        if (last && range[0] <= last[1]) last[1] = Math.max(last[1], range[1]);
        else union.push([...range]);
      }
      merged.trimmed = union;
    }
    const originalLength = Math.max(prior.originalLength ?? 0, note.originalLength ?? 0);
    if (originalLength > 0) merged.originalLength = originalLength;
    else delete merged.originalLength;
    if (prior.secret || note.secret) merged.secret = true;
    if (prior.depth || note.depth) merged.depth = true;
    out[path] = merged;
  }
  return out;
}

/** Nested tree (wire/storage shape) -> path map (internal). */
function flattenRedaction(raw: unknown, path = "$", depth = 0, out: RedactionPathMap = {}): RedactionPathMap {
  if (!isRecord(raw) || depth > 8 || Object.keys(out).length >= MAX_REDACTION_NOTES) return out;
  const note: McpRedactionNote = {};
  if (Array.isArray(raw.trimmed)) {
    const ranges: [number, number][] = [];
    for (const range of raw.trimmed.slice(0, 8)) {
      if (!Array.isArray(range) || range.length !== 2) continue;
      const start = cleanCount(range[0]);
      const end = cleanCount(range[1]);
      if (end > start) ranges.push([start, end]);
    }
    if (ranges.length) note.trimmed = ranges;
  }
  const originalLength = cleanCount(raw.originalLength);
  if (originalLength > 0) note.originalLength = originalLength;
  if (raw.secret === true) note.secret = true;
  if (raw.depth === true) note.depth = true;
  const kind = clean(raw.kind, 32);
  if (kind) note.kind = kind;
  if (Object.keys(note).length && path !== "$") out[path] = note;
  if (Object.keys(note).length && path === "$" && depth > 0) out[path] = note;
  for (const [key, value] of Object.entries(raw)) {
    if (["trimmed", "originalLength", "secret", "depth", "kind"].includes(key)) continue;
    if (key === "$" && path === "$") {
      flattenRedaction(value, "$", depth + 1, out);
      const n = out["$"];
      if (!n && isRecord(value)) {
        const m: McpRedactionNote = {};
        if (Array.isArray(value.trimmed)) m.trimmed = value.trimmed as [number, number][];
        const ol = cleanCount(value.originalLength);
        if (ol) m.originalLength = ol;
        const k = clean(value.kind, 32);
        if (k) m.kind = k;
        if (Object.keys(m).length) out["$"] = m;
      }
      continue;
    }
    flattenRedaction(value, childPath(path, key.slice(0, MAX_KEY_CHARS)), depth + 1, out);
  }
  return out;
}

/** Path map (internal) -> nested tree (wire/storage shape). */
function nestRedaction(map: RedactionPathMap): McpRedactionMap {
  const root: McpRedactionMap = {};
  for (const [path, note] of Object.entries(map)) {
    if (path === "$") {
      root["$"] = { ...note };
      continue;
    }
    const parts: string[] = [];
    const re = /\.([A-Za-z_$][A-Za-z0-9_$]*)|\[("(?:[^"\\]|\\.)*"|\d+)\]/g;
    let m: RegExpExecArray | null;
    while ((m = re.exec(path))) parts.push(m[1] ?? (m[2].startsWith('"') ? JSON.parse(m[2]) : m[2]));
    let node: Record<string, unknown> = root;
    for (const part of parts.slice(0, -1)) {
      if (!isRecord(node[part])) node[part] = {};
      node = node[part] as Record<string, unknown>;
    }
    const leaf = parts[parts.length - 1];
    if (leaf) node[leaf] = { ...(isRecord(node[leaf]) ? node[leaf] : {}), ...note };
  }
  return root;
}

const childPath = (path: string, key: string): string =>
  /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(key) ? `${path}.${key}` : `${path}[${JSON.stringify(key)}]`;

function trimValue(value: unknown, path: string, depth: number, notes: RedactionPathMap): unknown {
  const note = (entry: McpRedactionNote) => {
    const key = path.length > 512 ? path.slice(0, 512) : path;
    if (notes[key] || Object.keys(notes).length < MAX_REDACTION_NOTES) notes[key] = entry;
  };
  if (typeof value === "string") {
    if (value.length <= MAX_STRING_CHARS) return value;
    note({ trimmed: [[MAX_STRING_CHARS, value.length]], originalLength: value.length });
    return value.slice(0, MAX_STRING_CHARS);
  }
  if (Array.isArray(value)) {
    if (depth >= MAX_DEPTH) {
      note({
        ...(value.length ? { trimmed: [[0, value.length]] as [number, number][], originalLength: value.length } : {}),
        depth: true,
      });
      return "[deep]";
    }
    if (value.length > MAX_ARRAY_ITEMS)
      note({ trimmed: [[MAX_ARRAY_ITEMS, value.length]], originalLength: value.length });
    return value.slice(0, MAX_ARRAY_ITEMS).map((item, index) => trimValue(item, `${path}[${index}]`, depth + 1, notes));
  }
  if (isRecord(value)) {
    const entries = Object.entries(value);
    if (depth >= MAX_DEPTH) {
      note({
        ...(entries.length
          ? { trimmed: [[0, entries.length]] as [number, number][], originalLength: entries.length }
          : {}),
        depth: true,
      });
      return "[deep]";
    }
    if (entries.length > MAX_OBJECT_KEYS)
      note({ trimmed: [[MAX_OBJECT_KEYS, entries.length]], originalLength: entries.length });
    const out: Record<string, unknown> = {};
    for (const [rawKey, item] of entries.slice(0, MAX_OBJECT_KEYS)) {
      const key = rawKey.slice(0, MAX_KEY_CHARS);
      const at = childPath(path, key);
      if (SECRET_KEY.test(rawKey)) {
        out[key] = "[redacted]";
        const secretPath = at.length > 512 ? at.slice(0, 512) : at;
        if (notes[secretPath] || Object.keys(notes).length < MAX_REDACTION_NOTES) notes[secretPath] = { secret: true };
      } else {
        out[key] = trimValue(item, at, depth + 1, notes);
      }
    }
    return out;
  }
  if (typeof value === "number") return Number.isFinite(value) ? value : null;
  if (typeof value === "boolean" || value === null) return value;
  return null;
}

/** A payload the caller already byte-capped arrives as
 * {truncated, preview}; the preview is JSON text, so secret-named
 * values inside it are scrubbed by pattern before it is kept. */
function scrubPreview(preview: string): string {
  return preview.replace(
    /("(?:[^"\\]|\\.)*(?:token|secret|password|passwd|api[-_]?key|authorization|credential|private[-_]?key|bearer)(?:[^"\\]|\\.)*"\s*:\s*)("(?:[^"\\]|\\.)*"|-?\d+(?:\.\d+)?|true|false|null)/gi,
    '$1"[redacted]"',
  );
}

interface CleanPayload {
  value: unknown;
  bytes: number;
  redaction: RedactionPathMap;
}

/** One payload (params or response) re-trimmed here: strings cut
 * at 512, arrays at 50, objects at 100 keys, nesting at depth 6,
 * secret-named values replaced, and the whole redacted JSON capped
 * at 8192 with the cut recorded at "$". `bytes` is the redacted
 * JSON length before that cap. */
function cleanPayload(raw: unknown, incomingRedaction: unknown, incomingBytes: unknown): CleanPayload {
  const incoming = mergeRedaction(cleanRedactionMap(incomingRedaction), flattenRedaction(incomingRedaction));
  if (
    isRecord(raw) &&
    raw.truncated === true &&
    typeof raw.preview === "string" &&
    Object.keys(raw).every((key) => key === "truncated" || key === "preview" || key === "originalLength")
  ) {
    const preview = scrubPreview(raw.preview).slice(0, MAX_PARAMS_BYTES);
    const originalLength = Math.max(
      preview.length,
      cleanCount(raw.originalLength),
      cleanCount(incomingBytes),
      incoming.$?.originalLength ?? 0,
    );
    const own: RedactionPathMap =
      originalLength > MAX_PARAMS_BYTES || preview.length >= MAX_PARAMS_BYTES
        ? { $: { trimmed: [[MAX_PARAMS_BYTES, originalLength]], originalLength } }
        : {};
    return {
      value: { truncated: true, preview },
      bytes: originalLength,
      redaction: mergeRedaction(incoming, own),
    };
  }
  const notes: RedactionPathMap = {};
  const trimmed = trimValue(raw, "$", 0, notes);
  const json = JSON.stringify(trimmed) ?? "null";
  if (json.length <= MAX_PARAMS_BYTES)
    return { value: trimmed, bytes: json.length, redaction: mergeRedaction(incoming, notes) };
  notes.$ = { trimmed: [[MAX_PARAMS_BYTES, json.length]], originalLength: json.length };
  return {
    value: { truncated: true, preview: json.slice(0, MAX_PARAMS_BYTES) },
    bytes: json.length,
    redaction: mergeRedaction(incoming, notes),
  };
}

/** Params re-checked here even though mcpx already redacted them:
 * the binding caller is not trusted with what lands in the log. */
export function cleanParams(
  raw: unknown,
  incomingRedaction?: unknown,
  incomingBytes?: unknown,
): { params: unknown; paramsBytes: number; redaction: McpRedactionMap } {
  if (raw === undefined || raw === null) return { params: null, paramsBytes: 0, redaction: {} };
  const cleaned = cleanPayload(raw, incomingRedaction, incomingBytes);
  return { params: cleaned.value, paramsBytes: cleaned.bytes, redaction: nestRedaction(cleaned.redaction) };
}

/** The response, re-checked the same way. Absent (undefined) is
 * not recorded; an explicit JSON null is. */
export function cleanResponse(
  raw: unknown,
  incomingRedaction?: unknown,
  incomingBytes?: unknown,
): { response: unknown; responseBytes: number; redaction: McpRedactionMap; responseRecorded: boolean } {
  if (raw === undefined) return { response: null, responseBytes: 0, redaction: {}, responseRecorded: false };
  const cleaned = cleanPayload(raw, incomingRedaction, incomingBytes);
  return {
    response: cleaned.value,
    responseBytes: cleaned.bytes,
    redaction: nestRedaction(cleaned.redaction),
    responseRecorded: true,
  };
}

/** One entry as mcpx sent it, made safe to store; null when it is
 * not a command at all. Nothing here trusts the caller: every field
 * is re-checked and capped, the client claims are sanitized, and
 * the meta record is assembled here from those claims plus the
 * redaction this pass actually performed. */
export function cleanCommandEntry(raw: unknown, now: number): McpCommandEntry | null {
  if (!isRecord(raw)) return null;
  const entry = raw;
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
  const incomingMeta = isRecord(entry.meta) ? entry.meta : {};
  const incomingRedaction = isRecord(incomingMeta.redaction) ? incomingMeta.redaction : {};
  const requestId = cleanRequestId(
    entry.requestId ?? incomingMeta.requestId ?? entry.request_id ?? incomingMeta.request_id,
  );
  const params = cleanParams(entry.params, incomingRedaction.params, incomingMeta.paramsBytes ?? entry.paramsBytes);
  const response = cleanResponse(
    entry.response,
    incomingRedaction.response,
    incomingMeta.responseBytes ?? entry.responseBytes,
  );
  return {
    at,
    who: clean(entry.who, 120) || "Unknown",
    method,
    tool: clean(entry.tool, 160) || null,
    status,
    outcome,
    latencyMs: Math.min(Math.max(latencyRaw, 0), 600_000),
    requestId,
    params: params.params,
    paramsBytes: params.paramsBytes,
    response: response.response,
    responseBytes: response.responseBytes,
    meta: {
      requestId,
      client: cleanClientClaims(incomingMeta.client ?? entry.client),
      redaction: { params: params.redaction, response: response.redaction },
      paramsBytes: params.paramsBytes,
      responseBytes: response.responseBytes,
      responseRecorded: response.responseRecorded,
    },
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
  // Columns added after the table first shipped (params #37134,
  // then response + meta); adding an existing column errors, which
  // is the already-migrated case.
  for (const ddl of [
    "ALTER TABLE pm_mcp_command_log ADD COLUMN params_json TEXT",
    "ALTER TABLE pm_mcp_command_log ADD COLUMN params_bytes INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE pm_mcp_command_log ADD COLUMN response_json TEXT",
    "ALTER TABLE pm_mcp_command_log ADD COLUMN response_bytes INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE pm_mcp_command_log ADD COLUMN meta_json TEXT",
  ]) {
    try {
      await stmt(db, ddl, []).run();
    } catch {
      /* already there */
    }
  }
}

const parseJson = (value: unknown): unknown => {
  if (typeof value !== "string") return null;
  try {
    return JSON.parse(value);
  } catch {
    return null;
  }
};

/** A stored meta record read back through the same sanitizers that
 * wrote it, with the byte counts and response-recorded flag taken
 * from the columns, which are the authoritative copy. Null when
 * the row predates meta (or the record cannot be read). */
function storedMeta(
  metaJson: unknown,
  paramsBytes: number,
  responseBytes: number,
  responseRecorded: boolean,
): McpCommandMeta | null {
  const parsed = parseJson(metaJson);
  if (!isRecord(parsed)) return null;
  const redaction = isRecord(parsed.redaction) ? parsed.redaction : {};
  return {
    requestId: cleanRequestId(parsed.requestId),
    client: cleanClientClaims(parsed.client),
    redaction: {
      params: nestRedaction(mergeRedaction(cleanRedactionMap(redaction.params), flattenRedaction(redaction.params))),
      response: nestRedaction(
        mergeRedaction(cleanRedactionMap(redaction.response), flattenRedaction(redaction.response)),
      ),
    },
    paramsBytes,
    responseBytes,
    responseRecorded,
  };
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
        "INSERT INTO pm_mcp_command_log (at, who, method, tool, status, outcome, latency_ms, params_json, params_bytes, response_json, response_bytes, meta_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        [
          entry.at,
          entry.who,
          entry.method,
          entry.tool,
          entry.status,
          entry.outcome,
          entry.latencyMs,
          entry.params === null ? null : JSON.stringify(entry.params),
          entry.paramsBytes,
          entry.meta.responseRecorded ? JSON.stringify(entry.response) : null,
          entry.responseBytes,
          JSON.stringify(entry.meta),
        ],
      ).run();
      if (inserted.success !== true) throw new Error("command log unavailable");
    }
    await stmt(this.db, "DELETE FROM pm_mcp_command_log WHERE at < ?", [now - COMMAND_LOG_RETENTION_MS]).run();
    return entries.length;
  }

  /** Newest first, lean: no params, response, or meta payloads.
   * `before` is the last seq already seen, for reading further
   * back. */
  async list(limit = 100, before?: number): Promise<McpCommandListRow[]> {
    await ensureTable(this.db);
    const capped = Math.min(Math.max(Math.floor(limit) || 100, 1), 200);
    const rows =
      before !== undefined && Number.isFinite(before)
        ? await stmt(
            this.db,
            "SELECT seq, at, who, method, tool, status, outcome, latency_ms, params_bytes, response_bytes FROM pm_mcp_command_log WHERE seq < ? ORDER BY seq DESC LIMIT ?",
            [Math.floor(before), capped],
          ).all<Record<string, unknown>>()
        : await stmt(
            this.db,
            "SELECT seq, at, who, method, tool, status, outcome, latency_ms, params_bytes, response_bytes FROM pm_mcp_command_log ORDER BY seq DESC LIMIT ?",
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
      paramsBytes: Number(row.params_bytes ?? 0),
      responseBytes: Number(row.response_bytes ?? 0),
    }));
  }

  /** One event in full — params, response, and meta — by seq, a
   * point read. Rows recorded before meta was kept answer with
   * `meta: null` and no response. */
  async detail(seq: number): Promise<McpCommandRow | null> {
    await ensureTable(this.db);
    const rows = await stmt(
      this.db,
      "SELECT seq, at, who, method, tool, status, outcome, latency_ms, params_json, params_bytes, response_json, response_bytes, meta_json FROM pm_mcp_command_log WHERE seq = ?",
      [Math.floor(seq)],
    ).all<Record<string, unknown>>();
    if (rows.success !== true || !Array.isArray(rows.results)) throw new Error("command log unavailable");
    const row = rows.results[0];
    if (!row) return null;
    const paramsBytes = Number(row.params_bytes ?? 0);
    const responseBytes = Number(row.response_bytes ?? 0);
    const responseRecorded = typeof row.response_json === "string";
    const meta = storedMeta(row.meta_json, paramsBytes, responseBytes, responseRecorded);
    return {
      seq: Number(row.seq),
      at: Number(row.at),
      who: String(row.who),
      method: String(row.method),
      tool: row.tool === null || row.tool === undefined ? null : String(row.tool),
      status: Number(row.status),
      outcome: row.outcome === "refused" || row.outcome === "failed" ? row.outcome : "done",
      latencyMs: Number(row.latency_ms),
      requestId: meta?.requestId ?? null,
      params: parseJson(row.params_json),
      paramsBytes,
      response: responseRecorded ? parseJson(row.response_json) : null,
      responseBytes,
      meta,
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
    } catch {
      return json({ error: "command_log_unavailable" }, 503);
    }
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
