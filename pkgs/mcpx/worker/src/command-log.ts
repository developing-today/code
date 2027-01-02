/**
 * Live command log (#36123): every JSON-RPC command that arrives at
 * the /mcp door is noted — when, who sent it, which method/tool, how
 * it came out, how long it took — and handed to pm-service through
 * the PM_MANAGED_AUTHORITY binding for the PM Console's Live view.
 *
 * Parameters and the response result/error are recorded redacted
 * and capped (#37134, standard meta) so an event can be opened in
 * the console. Every trim/redaction is described by a redaction
 * tree in `meta.redaction`, nested by attribute name / array index,
 * so the console can show exactly what was cut and where. Secret
 * values are never stored: a secret-named key's value becomes
 * "[redacted]" and its leaf is marked `secret: true`, separate from
 * any trim range (the secret's length is not recorded either).
 * Recording runs after the response is on its way (waitUntil) and
 * must never delay or break a command; every failure here is
 * swallowed. At most MAX_PER_REQUEST commands from one request are
 * noted, so a batch cannot flood the log.
 */
import { authenticateAccessToken, type OAuthEnv } from "./oauth";
import { managedBearer } from "./managed-mcp";

export type CommandLogAuthMethod = "oauth" | "machine_bearer" | "managed" | "none";

/** Who the caller authenticated as, from the token record's claims.
 * Managed and unauthenticated callers are named by `authMethod`
 * alone — their identity is resolved inside the managed door (or
 * does not exist) and is not visible here. The bearer value itself
 * is never recorded. */
export interface CommandLogClient {
  authMethod: CommandLogAuthMethod;
  clientId: string | null;
  seat: string | null;
  agentId: string | null;
  scopes: string[];
  resource: string | null;
}

export type RedactionKind = "string" | "array" | "object" | "depth" | "secret" | "whole";

/**
 * One node of a redaction tree. A leaf describes one cut:
 * `trimmed` holds the dropped [start, end) ranges in the original
 * value (characters for a string, items for an array, keys for an
 * object, serialized characters for the whole-value cap under the
 * "$" key), `originalLength` is the original size in the same
 * unit, and `kind` says which rule cut it. A secret leaf carries
 * only `{ kind: "secret", secret: true }` — no range, no length.
 * A node can be both a leaf and a branch: an over-long array whose
 * kept items were themselves trimmed has `trimmed` beside its
 * index-keyed children.
 */
export interface RedactionNode {
  trimmed?: [number, number][];
  originalLength?: number;
  kind?: RedactionKind;
  secret?: true;
  [key: string]: RedactionNode | [number, number][] | number | RedactionKind | true | undefined;
}

/** The standard meta block every entry carries. `paramsBytes` /
 * `responseBytes` are the serialized lengths after per-value
 * trimming and before the whole-value cap (0 when nothing was
 * recorded); `responseRecorded` is false for streamed (non-JSON)
 * answers and for JSON answers with no message matching the
 * command's id. */
export interface CommandLogMeta {
  requestId: string | number | null;
  client: CommandLogClient;
  redaction: { params: RedactionNode; response: RedactionNode };
  paramsBytes: number;
  responseBytes: number;
  responseRecorded: boolean;
}

export interface CommandLogEntry {
  at: number;
  who: string;
  method: string;
  tool: string | null;
  status: number;
  outcome: "done" | "refused" | "failed";
  latencyMs: number;
  /** The JSON-RPC id, bounded for storage; null when absent. */
  requestId: string | number | null;
  /** Redacted, capped JSON-RPC params (#37134); null when none. */
  params: unknown;
  paramsBytes: number;
  /** Redacted, capped `{ result }` or `{ error }` from the JSON
   * answer for this command's id; null when not recorded. */
  response: unknown;
  meta: CommandLogMeta;
}

export interface CommandLogBinding {
  recordMcpCommands?(entries: CommandLogEntry[]): Promise<unknown>;
}

export const MAX_COMMANDS_PER_REQUEST = 20;
export const MAX_PARAMS_BYTES = 8192;
export const MAX_RESPONSE_BYTES = 8192;
export const MAX_STRING_CHARS = 512;
export const MAX_ARRAY_ITEMS = 50;
export const MAX_OBJECT_KEYS = 100;
export const MAX_DEPTH = 6;

interface RpcMessageLike {
  id?: unknown;
  method?: unknown;
  params?: Record<string, unknown>;
}

const text = (value: unknown, max: number): string =>
  typeof value === "string"
    ? value
        .replace(/[\u0000-\u001f\u007f]/g, " ")
        .trim()
        .slice(0, max)
    : "";

/** The JSON-RPC id as stored: strings bounded, numbers kept,
 * anything else (absent, object, boolean) recorded as null. */
export function requestIdOf(id: unknown): string | number | null {
  if (typeof id === "string") return id.replace(/[\u0000-\u001f\u007f]/g, " ").slice(0, MAX_STRING_CHARS);
  if (typeof id === "number" && Number.isFinite(id)) return id;
  return null;
}

const SECRET_KEY = /(token|secret|password|passwd|api[-_]?key|authorization|credential|private[-_]?key|bearer)/i;

/**
 * A value made safe to store, plus the redaction tree describing
 * every cut. Rules: strings keep 512 chars; arrays keep 50 items;
 * objects keep 100 keys; an array/object at depth >= 6 becomes
 * "[deep]"; a secret-named key's value becomes "[redacted]" with a
 * `secret: true` leaf, at any depth, whatever its type. The tree
 * nests by attribute name / array index, e.g. trimming
 * `arguments.longattr` (1234 chars) yields
 * `{ arguments: { longattr: { trimmed: [[512, 1234]],
 * originalLength: 1234, kind: "string" } } }`.
 */
export function trimValue(value: unknown, depth = 0): { value: unknown; redaction: RedactionNode } {
  if (typeof value === "string") {
    if (value.length <= MAX_STRING_CHARS) return { value, redaction: {} };
    return {
      value: value.slice(0, MAX_STRING_CHARS),
      redaction: { trimmed: [[MAX_STRING_CHARS, value.length]], originalLength: value.length, kind: "string" },
    };
  }
  if (Array.isArray(value)) {
    if (depth >= MAX_DEPTH) {
      return {
        value: "[deep]",
        redaction: { trimmed: [[0, value.length]], originalLength: value.length, kind: "depth" },
      };
    }
    const redaction: RedactionNode = {};
    const out = value.slice(0, MAX_ARRAY_ITEMS).map((item, index) => {
      const child = trimValue(item, depth + 1);
      if (Object.keys(child.redaction).length > 0) redaction[String(index)] = child.redaction;
      return child.value;
    });
    if (value.length > MAX_ARRAY_ITEMS) {
      redaction.trimmed = [[MAX_ARRAY_ITEMS, value.length]];
      redaction.originalLength = value.length;
      redaction.kind = "array";
    }
    return { value: out, redaction };
  }
  if (value && typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>);
    if (depth >= MAX_DEPTH) {
      return {
        value: "[deep]",
        redaction: { trimmed: [[0, entries.length]], originalLength: entries.length, kind: "depth" },
      };
    }
    const redaction: RedactionNode = {};
    const out: Record<string, unknown> = {};
    for (const [key, item] of entries.slice(0, MAX_OBJECT_KEYS)) {
      if (SECRET_KEY.test(key)) {
        out[key] = "[redacted]";
        redaction[key] = { kind: "secret", secret: true };
        continue;
      }
      const child = trimValue(item, depth + 1);
      out[key] = child.value;
      if (Object.keys(child.redaction).length > 0) redaction[key] = child.redaction;
    }
    if (entries.length > MAX_OBJECT_KEYS) {
      redaction.trimmed = [[MAX_OBJECT_KEYS, entries.length]];
      redaction.originalLength = entries.length;
      redaction.kind = "object";
    }
    return { value: out, redaction };
  }
  if (typeof value === "number" || typeof value === "boolean") return { value, redaction: {} };
  return { value: null, redaction: {} };
}

/** Params made safe to store (value only; see trimValue for the
 * redaction tree that describes the cuts). */
export function redactParams(value: unknown, depth = 0): unknown {
  return trimValue(value, depth).value;
}

/** Trim, then cap the whole serialized value: past `cap` the stored
 * value is a truncation note holding the first `cap` serialized
 * characters, and the redaction tree gains a "$" leaf with the
 * dropped range. The preview is cut from the already-redacted
 * serialization, so it cannot leak a secret. */
export function cappedValue(raw: unknown, cap: number): { value: unknown; bytes: number; redaction: RedactionNode } {
  if (raw === undefined) return { value: null, bytes: 0, redaction: {} };
  const trimmed = trimValue(raw);
  const json = JSON.stringify(trimmed.value) ?? "null";
  if (json.length <= cap) return { value: trimmed.value, bytes: json.length, redaction: trimmed.redaction };
  const existing = trimmed.redaction["$"];
  const redaction: RedactionNode = {
    ...trimmed.redaction,
    $: {
      ...(existing && typeof existing === "object" && !Array.isArray(existing) ? existing : {}),
      trimmed: [[cap, json.length]],
      originalLength: json.length,
      kind: "whole",
    },
  };
  return { value: { truncated: true, preview: json.slice(0, cap) }, bytes: json.length, redaction };
}

export function cappedParams(raw: unknown): { params: unknown; paramsBytes: number; redaction: RedactionNode } {
  const capped = cappedValue(raw, MAX_PARAMS_BYTES);
  return { params: capped.value, paramsBytes: capped.bytes, redaction: capped.redaction };
}

export interface CommandInBody {
  id: unknown;
  requestId: string | number | null;
  method: string;
  tool: string | null;
  params: unknown;
  paramsBytes: number;
  paramsRedaction: RedactionNode;
}

/** The commands in one request body: a single JSON-RPC message or a
 * batch. Anything unparseable, or without a method, is not a
 * command and is not noted. */
export function commandsInBody(rawBody: string): CommandInBody[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawBody);
  } catch {
    return [];
  }
  const messages = (Array.isArray(parsed) ? parsed : [parsed]) as RpcMessageLike[];
  const commands: CommandInBody[] = [];
  for (const message of messages) {
    if (!message || typeof message !== "object") continue;
    const method = text(message.method, 80);
    if (!method) continue;
    const tool = method === "tools/call" ? text(message.params?.["name"], 160) || null : null;
    const capped = cappedParams(message.params);
    commands.push({
      id: message.id ?? null,
      requestId: requestIdOf(message.id),
      method,
      tool,
      params: capped.params,
      paramsBytes: capped.paramsBytes,
      paramsRedaction: capped.redaction,
    });
    if (commands.length >= MAX_COMMANDS_PER_REQUEST) break;
  }
  return commands;
}

const unnamedClient = (authMethod: CommandLogAuthMethod): CommandLogClient => ({
  authMethod,
  clientId: null,
  seat: null,
  agentId: null,
  scopes: [],
  resource: null,
});

/**
 * Who sent this, in plain words, and the client claims behind the
 * name. Managed clients are named as such — their identity is
 * resolved inside the managed door and is not visible here. A
 * caller with no valid sign-in is "Not signed in"; their commands
 * are still noted, because a refused command is still a command
 * that came in. Claims come from the authenticated token record
 * (client_id, seat, agent_id, scope split on whitespace, resource,
 * source); the bearer value is never copied out.
 */
export async function clientMetaFor(
  request: Request,
  env: OAuthEnv & { MACHINE_BEARER?: string },
): Promise<{ who: string; client: CommandLogClient }> {
  if (managedBearer(request) !== undefined) {
    return { who: "Managed client", client: unnamedClient("managed") };
  }
  try {
    const auth = await authenticateAccessToken(request, env);
    if (!auth.ok) return { who: "Not signed in", client: unnamedClient("none") };
    const client: CommandLogClient = {
      authMethod: auth.source,
      clientId: text(auth.token.client_id, 256) || null,
      seat: text(auth.token.seat, 256) || null,
      agentId: text(auth.token.agent_id, 256) || null,
      scopes: (typeof auth.token.scope === "string" ? auth.token.scope.split(/\s+/) : [])
        .map((scope) => text(scope, 120))
        .filter(Boolean)
        .slice(0, 64),
      resource: text(auth.token.resource, MAX_STRING_CHARS) || null,
    };
    const who =
      auth.source === "machine_bearer"
        ? "Machine sign-in"
        : text(auth.token.seat, 120) ||
          text(auth.token.agent_id, 120) ||
          text(auth.token.client_id, 120) ||
          "Signed in";
    return { who, client };
  } catch {
    return { who: "Not signed in", client: unnamedClient("none") };
  }
}

export async function whoSent(request: Request, env: OAuthEnv & { MACHINE_BEARER?: string }): Promise<string> {
  return (await clientMetaFor(request, env)).who;
}

/** How a command came out. The HTTP status says most of it; a
 * JSON-RPC error inside a 200 answer still counts as refused or
 * failed, by its error code. */
export function outcomeFor(status: number, rpcErrorCode?: number): CommandLogEntry["outcome"] {
  if (rpcErrorCode !== undefined) {
    return rpcErrorCode === -32001 || rpcErrorCode === -32004 ? "refused" : "failed";
  }
  if (status >= 200 && status < 300) return "done";
  if (status === 401 || status === 403) return "refused";
  return "failed";
}

/** Error codes by message id from a JSON answer body, when the
 * answer is plain JSON. Streams are left alone. */
export function rpcErrorsInBody(rawBody: string): Map<string, number> {
  const errors = new Map<string, number>();
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawBody);
  } catch {
    return errors;
  }
  const messages = (Array.isArray(parsed) ? parsed : [parsed]) as RpcMessageLike[];
  for (const message of messages) {
    if (!message || typeof message !== "object") continue;
    const error = (message as { error?: { code?: unknown } }).error;
    if (error && typeof error.code === "number") errors.set(JSON.stringify(message.id ?? null), error.code);
  }
  return errors;
}

export interface CapturedResponse {
  /** `{ result }` or `{ error }`, redacted and capped. */
  response: unknown;
  responseBytes: number;
  redaction: RedactionNode;
  errorCode?: number;
}

/** The result/error per message id from a JSON answer body, each
 * redacted and capped like params. A message with neither result
 * nor error captures nothing; an error wins over a result when a
 * malformed message carries both. Streams never reach here — the
 * caller only hands over JSON bodies. */
export function responsesInBody(rawBody: string): Map<string, CapturedResponse> {
  const responses = new Map<string, CapturedResponse>();
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawBody);
  } catch {
    return responses;
  }
  const messages = (Array.isArray(parsed) ? parsed : [parsed]) as Record<string, unknown>[];
  for (const message of messages) {
    if (!message || typeof message !== "object") continue;
    const hasError = Object.prototype.hasOwnProperty.call(message, "error");
    const hasResult = Object.prototype.hasOwnProperty.call(message, "result");
    if (!hasError && !hasResult) continue;
    const capped = cappedValue(
      hasError ? { error: message["error"] } : { result: message["result"] },
      MAX_RESPONSE_BYTES,
    );
    const error = message["error"] as { code?: unknown } | undefined;
    responses.set(JSON.stringify(message["id"] ?? null), {
      response: capped.value,
      responseBytes: capped.bytes,
      redaction: capped.redaction,
      ...(hasError && error && typeof error.code === "number" ? { errorCode: error.code } : {}),
    });
  }
  return responses;
}

/**
 * Note the commands in `rawBody` once `response` is known. The
 * caller reads the body from a clone BEFORE the answer is sent —
 * the runtime refuses request-stream reads after that ("Can't read
 * from request stream after response has been sent", seen in
 * production 2027-01-01). `request` is only consulted for its
 * headers (who sent it). A JSON answer's result/error is captured
 * per command id; a streamed answer records
 * `meta.responseRecorded: false` and no response. Returns a promise
 * the caller hands to waitUntil; it never rejects.
 */
export async function recordCommands(
  request: Request,
  rawBody: string,
  response: Response,
  env: OAuthEnv & { MACHINE_BEARER?: string; PM_MANAGED_AUTHORITY?: CommandLogBinding },
  startedAt: number,
): Promise<void> {
  try {
    const binding = env.PM_MANAGED_AUTHORITY;
    if (!binding || typeof binding.recordMcpCommands !== "function") {
      console.error(
        "mcp command log: PM_MANAGED_AUTHORITY.recordMcpCommands unavailable",
        typeof binding?.recordMcpCommands,
      );
      return;
    }
    if (request.method !== "POST") return;
    const commands = commandsInBody(rawBody);
    if (commands.length === 0) return;
    const { who, client } = await clientMetaFor(request, env);
    let responses = new Map<string, CapturedResponse>();
    const contentType = (response.headers.get("content-type") ?? "").toLowerCase();
    if (contentType.includes("application/json") || contentType.includes("+json")) {
      responses = responsesInBody(await response.text());
    }
    const latencyMs = Math.max(0, Date.now() - startedAt);
    const entries: CommandLogEntry[] = commands.map((command) => {
      const captured = responses.get(JSON.stringify(command.id ?? null));
      return {
        at: startedAt,
        who,
        method: command.method,
        tool: command.tool,
        status: response.status,
        outcome: outcomeFor(response.status, captured?.errorCode),
        latencyMs,
        requestId: command.requestId,
        params: command.params,
        paramsBytes: command.paramsBytes,
        response: captured ? captured.response : null,
        meta: {
          requestId: command.requestId,
          client,
          redaction: {
            params: command.paramsRedaction,
            response: captured ? captured.redaction : {},
          },
          paramsBytes: command.paramsBytes,
          responseBytes: captured ? captured.responseBytes : 0,
          responseRecorded: captured !== undefined,
        },
      };
    });
    const result = (await binding.recordMcpCommands(entries)) as { ok?: unknown } | undefined;
    if (!result || result.ok !== true) {
      console.error("mcp command log: pm-service did not record", JSON.stringify(result ?? null));
    }
  } catch (error) {
    // The log is a witness, never a gate: a recording failure must
    // not surface to the caller — but it must be visible in logs,
    // or a silent feed looks like a quiet door.
    console.error("mcp command log: recording failed", error instanceof Error ? error.message : String(error));
  }
}
