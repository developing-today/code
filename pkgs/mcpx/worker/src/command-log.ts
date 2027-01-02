/**
 * Live command log (#36123): every JSON-RPC command that arrives at
 * the /mcp door is noted — when, who sent it, which method/tool, how
 * it came out, how long it took — and handed to pm-service through
 * the PM_MANAGED_AUTHORITY binding for the PM Console's Live view.
 *
 * Parameters are recorded redacted and capped (#37134) so an event
 * can be opened in the console; results are never recorded.
 * Recording runs after the response is on its way (waitUntil) and
 * must never delay or break a command; every failure here is
 * swallowed. At most MAX_PER_REQUEST commands from one request are
 * noted, so a batch cannot flood the log.
 */
import { authenticateAccessToken, type OAuthEnv } from "./oauth";
import { managedBearer } from "./managed-mcp";

export interface CommandLogEntry {
  at: number;
  who: string;
  method: string;
  tool: string | null;
  status: number;
  outcome: "done" | "refused" | "failed";
  latencyMs: number;
  /** Redacted, capped JSON-RPC params (#37134); null when none. */
  params: unknown;
  paramsBytes: number;
}

export interface CommandLogBinding {
  recordMcpCommands?(entries: CommandLogEntry[]): Promise<unknown>;
}

export const MAX_COMMANDS_PER_REQUEST = 20;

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

/** The commands in one request body: a single JSON-RPC message or a
 * batch. Anything unparseable, or without a method, is not a
 * command and is not noted. */
export const MAX_PARAMS_BYTES = 8192;
const SECRET_KEY = /(token|secret|password|passwd|api[-_]?key|authorization|credential|private[-_]?key|bearer)/i;

/** Params made safe to store: secret-named values redacted at any
 * depth, long strings and deep/wide structures capped, whole thing
 * dropped to a truncation note past MAX_PARAMS_BYTES. */
export function redactParams(value: unknown, depth = 0): unknown {
  if (typeof value === "string") return value.length > 512 ? value.slice(0, 512) + "…" : value;
  if (Array.isArray(value)) {
    if (depth >= 6) return "[deep]";
    return value.slice(0, 50).map((v) => redactParams(v, depth + 1));
  }
  if (value && typeof value === "object") {
    if (depth >= 6) return "[deep]";
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value as Record<string, unknown>).slice(0, 100)) {
      out[k] = SECRET_KEY.test(k) ? "[redacted]" : redactParams(v, depth + 1);
    }
    return out;
  }
  return value ?? null;
}

export function cappedParams(raw: unknown): { params: unknown; paramsBytes: number } {
  if (raw === undefined) return { params: null, paramsBytes: 0 };
  const redacted = redactParams(raw);
  const json = JSON.stringify(redacted) ?? "null";
  if (json.length <= MAX_PARAMS_BYTES) return { params: redacted, paramsBytes: json.length };
  return { params: { truncated: true, preview: json.slice(0, MAX_PARAMS_BYTES) }, paramsBytes: json.length };
}

export function commandsInBody(rawBody: string): { id: unknown; method: string; tool: string | null; params: unknown; paramsBytes: number }[] {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawBody);
  } catch {
    return [];
  }
  const messages = (Array.isArray(parsed) ? parsed : [parsed]) as RpcMessageLike[];
  const commands: { id: unknown; method: string; tool: string | null; params: unknown; paramsBytes: number }[] = [];
  for (const message of messages) {
    if (!message || typeof message !== "object") continue;
    const method = text(message.method, 80);
    if (!method) continue;
    const tool = method === "tools/call" ? text(message.params?.["name"], 160) || null : null;
    commands.push({ id: message.id ?? null, method, tool, ...cappedParams(message.params) });
    if (commands.length >= MAX_COMMANDS_PER_REQUEST) break;
  }
  return commands;
}

/** Who sent this, in plain words. Managed clients are named as
 * such — their identity is resolved inside the managed door and is
 * not visible here. A caller with no valid sign-in is "Not signed
 * in"; their commands are still noted, because a refused command
 * is still a command that came in. */
export async function whoSent(request: Request, env: OAuthEnv & { MACHINE_BEARER?: string }): Promise<string> {
  if (managedBearer(request) !== undefined) return "Managed client";
  try {
    const auth = await authenticateAccessToken(request, env);
    if (!auth.ok) return "Not signed in";
    if (auth.source === "machine_bearer") return "Machine sign-in";
    return (
      text(auth.token.seat, 120) || text(auth.token.agent_id, 120) || text(auth.token.client_id, 120) || "Signed in"
    );
  } catch {
    return "Not signed in";
  }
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

/**
 * Note the commands in `rawBody` once `response` is known. The
 * caller reads the body from a clone BEFORE the answer is sent —
 * the runtime refuses request-stream reads after that ("Can't read
 * from request stream after response has been sent", seen in
 * production 2027-01-01). `request` is only consulted for its
 * headers (who sent it). Returns a promise the caller hands to
 * waitUntil; it never rejects.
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
    const who = await whoSent(request, env);
    let errors = new Map<string, number>();
    const contentType = (response.headers.get("content-type") ?? "").toLowerCase();
    if (contentType.includes("application/json")) {
      errors = rpcErrorsInBody(await response.text());
    }
    const latencyMs = Math.max(0, Date.now() - startedAt);
    const entries: CommandLogEntry[] = commands.map((command) => ({
      at: startedAt,
      who,
      method: command.method,
      tool: command.tool,
      status: response.status,
      outcome: outcomeFor(response.status, errors.get(JSON.stringify(command.id ?? null))),
      latencyMs,
      params: command.params,
      paramsBytes: command.paramsBytes,
    }));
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
