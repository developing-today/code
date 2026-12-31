// Zero-dependency Streamable-HTTP MCP proxy helper for upstream MCP servers
// (e.g., Atlas Search POST /mcp). Enforces header stripping, auth injection,
// redirect: "manual", bounded timeouts, bounded response sizes, tool-name
// prefixing/unprefixing, and secret scrubbing.

import { scrubJsonSecrets, scrubSecrets, type UpstreamEnvSecrets } from "./upstream-registry";

export const DEFAULT_PROXY_TIMEOUT_MS = 10_000;
export const MAX_PROXY_TIMEOUT_MS = 30_000;
export const DEFAULT_MAX_RESPONSE_BYTES = 2 * 1024 * 1024; // 2 MiB

const STRIPPED_HEADER_EXACT = new Set([
  "authorization",
  "cookie",
  "host",
  "content-length",
]);

export interface UpstreamProxyConfig {
  /** Base URL of the upstream MCP server (e.g. "https://atlas-search.example.workers.dev"). */
  baseUrl: string;
  /** Optional MCP endpoint path; defaults to "/mcp". */
  mcpPath?: string;
  /** Tool-name prefix applied on tools/list and stripped on tools/call (e.g. "atlas."). */
  prefix: string;
  /** Optional upstream auth headers to inject (never leaked to caller). */
  authHeaders?: Record<string, string>;
  /** Request timeout in milliseconds (clamped to <= MAX_PROXY_TIMEOUT_MS). */
  timeoutMs?: number;
  /** Maximum response body size in bytes. */
  maxResponseBytes?: number;
  /** Optional env object used by scrubSecrets. */
  env?: UpstreamEnvSecrets | Record<string, unknown> | null;
  /** Additional secret strings to redact from errors and returned payloads. */
  extraSecrets?: readonly (string | null | undefined)[];
  /** Optional fetch implementation (for tests or Cloudflare Service Bindings). */
  fetchImpl?: (input: RequestInfo | URL, init?: RequestInit) => Promise<Response>;
}

export interface ProxiedToolSchema {
  name: string;
  description?: string;
  inputSchema?: Record<string, unknown>;
  [key: string]: unknown;
}

export type ProxyToolsListResult =
  | { ok: true; tools: ProxiedToolSchema[] }
  | { ok: false; status: number; error: string; message: string };

export type ProxyToolCallResult =
  | { ok: true; result: unknown; isError: boolean }
  | { ok: false; status: number; error: string; message: string };

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function shouldStripHeader(name: string): boolean {
  const lower = name.toLowerCase();
  if (STRIPPED_HEADER_EXACT.has(lower)) return true;
  if (lower.startsWith("cf-access-")) return true;
  if (lower.startsWith("x-fleet-")) return true;
  if (lower.startsWith("x-mcp-")) return true;
  return false;
}

export function buildUpstreamHeaders(
  callerHeaders?: HeadersInit,
  authHeaders?: Record<string, string>,
): Headers {
  const out = new Headers();
  if (callerHeaders) {
    const incoming = new Headers(callerHeaders);
    incoming.forEach((value, key) => {
      if (!shouldStripHeader(key)) {
        out.set(key, value);
      }
    });
  }
  out.set("content-type", "application/json");
  out.set("accept", "application/json, text/event-stream");
  if (authHeaders) {
    for (const [k, v] of Object.entries(authHeaders)) {
      if (v) out.set(k, v);
    }
  }
  return out;
}

export function resolveMcpEndpointUrl(baseUrl: string, mcpPath = "/mcp"): URL | null {
  try {
    const base = new URL(baseUrl);
    if (base.protocol !== "https:" && base.protocol !== "http:") return null;
    const normalizedPath = mcpPath.startsWith("/") ? mcpPath : `/${mcpPath}`;
    return new URL(normalizedPath, base.origin);
  } catch {
    return null;
  }
}

export function prefixToolName(prefix: string, name: string): string {
  if (!prefix) return name;
  return name.startsWith(prefix) ? name : `${prefix}${name}`;
}

export function unprefixToolName(prefix: string, name: string): string {
  if (!prefix) return name;
  return name.startsWith(prefix) ? name.slice(prefix.length) : name;
}

export async function readBoundedText(response: Response, maxBytes: number): Promise<{ ok: true; text: string } | { ok: false }> {
  const body = response.body;
  if (!body) return { ok: true, text: "" };
  const reader = body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: false });
  let total = 0;
  let result = "";
  try {
    for (;;) {
      const next = await reader.read();
      if (next.done) break;
      total += next.value.byteLength;
      if (total > maxBytes) {
        await reader.cancel().catch(() => {});
        return { ok: false };
      }
      result += decoder.decode(next.value, { stream: true });
    }
    result += decoder.decode();
    return { ok: true, text: result };
  } catch {
    return { ok: false };
  } finally {
    reader.releaseLock();
  }
}

function parseJsonRpcResponse(text: string, contentType: string): Record<string, unknown> | null {
  const isSse = contentType.toLowerCase().includes("text/event-stream");
  const candidates: string[] = [];
  if (isSse) {
    for (const line of text.split("\n")) {
      if (!line.startsWith("data:")) continue;
      const payload = line.slice("data:".length).trim();
      if (payload && payload !== "[DONE]") candidates.push(payload);
    }
  } else {
    candidates.push(text);
  }

  for (const candidate of candidates) {
    try {
      const parsed = JSON.parse(candidate) as unknown;
      const messages = Array.isArray(parsed) ? parsed : [parsed];
      for (const msg of messages) {
        if (isRecord(msg) && ("result" in msg || "error" in msg)) {
          return msg;
        }
      }
    } catch {
      // ignore unparseable chunk
    }
  }
  return null;
}

function extractHeaderSecrets(authHeaders?: Record<string, string>): string[] {
  if (!authHeaders) return [];
  const out: string[] = [];
  for (const val of Object.values(authHeaders)) {
    if (!val) continue;
    out.push(val);
    const stripped = val.replace(/^(Bearer|Basic)\s+/i, "").trim();
    if (stripped && stripped !== val) out.push(stripped);
  }
  return out;
}

async function sendUpstreamRpc(
  config: UpstreamProxyConfig,
  payload: Record<string, unknown>,
  callerHeaders?: HeadersInit,
): Promise<
  | { ok: true; message: Record<string, unknown> }
  | { ok: false; status: number; error: string; message: string }
> {
  const url = resolveMcpEndpointUrl(config.baseUrl, config.mcpPath);
  if (!url) {
    return {
      ok: false,
      status: 503,
      error: "upstream_unconfigured",
      message: "upstream MCP base URL is invalid or unconfigured",
    };
  }

  const injectedSecrets = extractHeaderSecrets(config.authHeaders);
  const extraSecrets = [...(config.extraSecrets ?? []), ...injectedSecrets];
  const timeoutMs = Math.min(
    Math.max(config.timeoutMs ?? DEFAULT_PROXY_TIMEOUT_MS, 100),
    MAX_PROXY_TIMEOUT_MS,
  );
  const maxBytes = config.maxResponseBytes ?? DEFAULT_MAX_RESPONSE_BYTES;
  const fetchFn = config.fetchImpl ?? fetch;

  let res: Response;
  try {
    res = await fetchFn(url.toString(), {
      method: "POST",
      headers: buildUpstreamHeaders(callerHeaders, config.authHeaders),
      body: JSON.stringify(payload),
      redirect: "manual",
      signal: AbortSignal.timeout(timeoutMs),
    });
  } catch (err) {
    const rawMsg = err instanceof Error ? err.message : "upstream request failed";
    return {
      ok: false,
      status: 503,
      error: "upstream_unavailable",
      message: scrubSecrets(rawMsg, config.env, extraSecrets),
    };
  }

  if (res.status >= 300 && res.status < 400) {
    return {
      ok: false,
      status: 502,
      error: "upstream_redirect_refused",
      message: `upstream MCP server returned redirect HTTP ${res.status}`,
    };
  }

  const bounded = await readBoundedText(res, maxBytes);
  if (!bounded.ok) {
    return {
      ok: false,
      status: 502,
      error: "upstream_response_too_large",
      message: `upstream MCP response exceeded ${maxBytes} bytes`,
    };
  }

  if (!res.ok) {
    const snippet = scrubSecrets(bounded.text.slice(0, 512), config.env, extraSecrets);
    return {
      ok: false,
      status: res.status >= 500 ? 502 : res.status,
      error: "upstream_http_error",
      message: snippet || `upstream MCP server returned HTTP ${res.status}`,
    };
  }

  const msg = parseJsonRpcResponse(bounded.text, res.headers.get("content-type") ?? "");
  if (!msg) {
    return {
      ok: false,
      status: 502,
      error: "upstream_invalid_response",
      message: "upstream MCP server returned an invalid JSON-RPC response",
    };
  }

  return { ok: true, message: msg };
}

export async function proxyToolsList(
  config: UpstreamProxyConfig,
  id: unknown = 1,
  callerHeaders?: HeadersInit,
): Promise<ProxyToolsListResult> {
  const rpc = await sendUpstreamRpc(
    config,
    { jsonrpc: "2.0", id: id ?? 1, method: "tools/list", params: {} },
    callerHeaders,
  );
  if (!rpc.ok) return rpc;

  const injectedSecrets = extractHeaderSecrets(config.authHeaders);
  const extraSecrets = [...(config.extraSecrets ?? []), ...injectedSecrets];

  if (rpc.message["error"] !== undefined) {
    const errObj = isRecord(rpc.message["error"]) ? rpc.message["error"] : {};
    const errMsg = typeof errObj["message"] === "string" ? errObj["message"] : "upstream tools/list error";
    return {
      ok: false,
      status: 502,
      error: "upstream_rpc_error",
      message: scrubSecrets(errMsg, config.env, extraSecrets),
    };
  }

  const result = rpc.message["result"];
  const rawTools = isRecord(result) && Array.isArray(result["tools"]) ? result["tools"] : null;
  if (!rawTools) {
    return {
      ok: false,
      status: 502,
      error: "upstream_invalid_response",
      message: "upstream tools/list response omitted tools array",
    };
  }

  const tools: ProxiedToolSchema[] = [];
  for (const item of rawTools) {
    if (!isRecord(item) || typeof item["name"] !== "string" || !item["name"].trim()) continue;
    const prefixedName = prefixToolName(config.prefix, item["name"].trim());
    const scrubbed = scrubJsonSecrets(item, config.env, extraSecrets) as Record<string, unknown>;
    tools.push({
      ...scrubbed,
      name: prefixedName,
    });
  }

  return { ok: true, tools };
}

export async function proxyToolCall(
  config: UpstreamProxyConfig,
  toolName: string,
  args: Record<string, unknown>,
  id: unknown = 1,
  callerHeaders?: HeadersInit,
): Promise<ProxyToolCallResult> {
  const upstreamTool = unprefixToolName(config.prefix, toolName.trim());
  const rpc = await sendUpstreamRpc(
    config,
    {
      jsonrpc: "2.0",
      id: id ?? 1,
      method: "tools/call",
      params: { name: upstreamTool, arguments: args },
    },
    callerHeaders,
  );
  if (!rpc.ok) return rpc;

  const injectedSecrets = extractHeaderSecrets(config.authHeaders);
  const extraSecrets = [...(config.extraSecrets ?? []), ...injectedSecrets];

  if (rpc.message["error"] !== undefined) {
    const errObj = isRecord(rpc.message["error"]) ? rpc.message["error"] : {};
    const errMsg = typeof errObj["message"] === "string" ? errObj["message"] : "upstream tools/call error";
    return {
      ok: false,
      status: 502,
      error: "upstream_rpc_error",
      message: scrubSecrets(errMsg, config.env, extraSecrets),
    };
  }

  const scrubbedResult = scrubJsonSecrets(rpc.message["result"], config.env, extraSecrets);
  const isError = isRecord(scrubbedResult) && scrubbedResult["isError"] === true;
  return { ok: true, result: scrubbedResult, isError };
}
