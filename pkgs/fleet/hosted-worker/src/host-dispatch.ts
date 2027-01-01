// Remote transport dispatch, per-capability self-test engine, remote host
// configuration push, and uniform host/pool/commander/agent invocation.
//
// Supports all 4 remote configuration & connectivity transports:
//   1. cloudflare_tunnel
//   2. tailscale_relay (via another Cloudflare-reachable host with Tailscale)
//   3. ssh_relay (via another Cloudflare-reachable host with plain SSH)
//   4. desktop_commander (via Desktop Commander MCP endpoint)

import type { AuthDeps } from "./auth.ts";
import { recordHostSessionEvent, resolveHostSession, type WatchSpec } from "./host-sessions.ts";
import {
  type HostPurpose,
  type HostRecord,
  type HostTransport,
  type HostTransportKind,
  type HostsStore,
  MemoryHostsStore,
} from "./hosts.ts";
import { resolveHostTelemetryStore, type HostTelemetryStore } from "./host-telemetry-store.ts";

export interface CapabilitySelfTestResult {
  capability: string;
  ok: boolean;
  transport_used: HostTransportKind | null;
  latency_ms: number;
  detail: string;
  tested_at: string;
}

const defaultMemoryHosts = new MemoryHostsStore(true);

export function hostsStoreFrom(deps: AuthDeps): HostsStore {
  return deps.hostsStore ?? defaultMemoryHosts;
}

export function telemetryStoreFrom(deps: AuthDeps): HostTelemetryStore {
  return deps.hostTelemetryStore ?? resolveHostTelemetryStore({});
}

/**
 * laptop-agent (the daemon behind a cloudflare_tunnel transport) speaks
 * exactly: GET /health, POST /exec {cmds:[{shell|argv,cwd?}],timeout_s}
 * -> {results:[{stdout,stderr,exit,timeout,truncated,error}]}.
 * It has no /healthz, /v1/exec, /v1/dispatch, /v1/relay or /v1/configure
 * (#36394 — host-dispatch invented those and every tunnel call 404'd).
 */
export function laptopAgentExecBody(payload: Record<string, unknown>): Record<string, unknown> {
  const timeoutRaw = payload.timeout_s ?? payload.timeout_sec;
  const timeout_s = typeof timeoutRaw === "number" && timeoutRaw > 0 ? timeoutRaw : 60;
  if (Array.isArray(payload.cmds)) {
    return { cmds: payload.cmds, timeout_s };
  }
  const spec: Record<string, unknown> = { shell: String(payload.command ?? "") };
  if (typeof payload.cwd === "string" && payload.cwd) spec.cwd = payload.cwd;
  return { cmds: [spec], timeout_s };
}

export function unwrapLaptopAgentExec(parsed: unknown): { ok: boolean; result: Record<string, unknown> } {
  const obj =
    parsed && typeof parsed === "object" && !Array.isArray(parsed) ? (parsed as Record<string, unknown>) : null;
  const results = obj && Array.isArray(obj.results) ? obj.results : null;
  const first =
    results && results[0] && typeof results[0] === "object" && !Array.isArray(results[0])
      ? (results[0] as Record<string, unknown>)
      : null;
  if (!first) {
    return { ok: false, result: { message: "laptop-agent reply has no result", raw: parsed ?? null } };
  }
  const exit = typeof first.exit === "number" ? first.exit : null;
  const timedOut = first.timeout === true;
  const error = typeof first.error === "string" && first.error ? first.error : null;
  return {
    ok: exit === 0 && !timedOut && !error,
    result: {
      stdout: typeof first.stdout === "string" ? first.stdout : "",
      stderr: typeof first.stderr === "string" ? first.stderr : "",
      exit,
      timeout: timedOut,
      truncated: first.truncated === true,
      ...(error ? { error } : {}),
    },
  };
}

export function pickHostTransport(host: HostRecord, preferredKind?: HostTransportKind): HostTransport | null {
  const enabled = host.transports.filter((t) => t.enabled).sort((a, b) => a.priority - b.priority);
  if (preferredKind) {
    const match = enabled.find((t) => t.kind === preferredKind);
    if (match) return match;
  }
  return enabled[0] ?? null;
}

async function resolveSecretHeader(deps: AuthDeps, secretName: string | undefined): Promise<string | null> {
  if (!secretName || !deps.secretsStore) return null;
  try {
    const entry = await deps.secretsStore.get(secretName);
    return entry ?? null;
  } catch {
    return null;
  }
}

export async function buildTransportAuthHeaders(
  deps: AuthDeps,
  transport: HostTransport,
  baseHeaders: Record<string, string> = {},
): Promise<Record<string, string>> {
  const headers: Record<string, string> = { ...baseHeaders };
  const accessId = await resolveSecretHeader(deps, transport.access_client_id_secret);
  const accessSecret = await resolveSecretHeader(deps, transport.access_client_secret_secret);
  if (accessId && accessSecret) {
    headers["CF-Access-Client-Id"] = accessId;
    headers["CF-Access-Client-Secret"] = accessSecret;
  }
  const bearer = await resolveSecretHeader(deps, transport.bearer_secret);
  if (bearer) {
    // laptop-agent authenticates with X-Agent-Token, not Authorization
    // Bearer (#36394 — Bearer got 401 bad token from the daemon).
    if (transport.kind === "cloudflare_tunnel") {
      headers["x-agent-token"] = bearer;
    } else {
      headers["authorization"] = `Bearer ${bearer}`;
    }
  }
  return headers;
}

const SAFE_TARGET_ADDR_RE = /^[A-Za-z0-9][A-Za-z0-9._:-]{0,252}$/;
const SAFE_SSH_USER_RE = /^[a-z_][a-z0-9._-]{0,31}$/i;

type ValidatedRelayTarget =
  | { ok: true; kind: "tailscale_relay"; targetAddress: string; port: number }
  | { ok: true; kind: "ssh_relay"; sshHost: string; sshUser: string; sshPort: number }
  | { ok: false; detail: string };

function validatePort(raw: unknown, defaultPort: number): { ok: true; port: number } | { ok: false; detail: string } {
  if (raw === undefined || raw === null) {
    return { ok: true, port: defaultPort };
  }
  if (typeof raw !== "number" || !Number.isInteger(raw) || raw < 1 || raw > 65535) {
    return { ok: false, detail: `invalid port '${String(raw)}' (must be an integer in 1..65535)` };
  }
  return { ok: true, port: raw };
}

function validateRelayTarget(transport: HostTransport): ValidatedRelayTarget {
  if (transport.kind === "tailscale_relay") {
    const targetAddress = typeof transport.target_address === "string" ? transport.target_address.trim() : "";
    if (!targetAddress) {
      return { ok: false, detail: `tailscale_relay '${transport.id}' missing target_address` };
    }
    if (!SAFE_TARGET_ADDR_RE.test(targetAddress)) {
      return {
        ok: false,
        detail: `tailscale_relay '${transport.id}' rejected unsafe target_address '${targetAddress.slice(0, 64)}'`,
      };
    }
    const portCheck = validatePort(transport.port, 4799);
    if (!portCheck.ok) {
      return { ok: false, detail: `tailscale_relay '${transport.id}' has ${portCheck.detail}` };
    }
    return { ok: true, kind: "tailscale_relay", targetAddress, port: portCheck.port };
  }

  if (transport.kind === "ssh_relay") {
    const sshHost = typeof transport.ssh_host === "string" ? transport.ssh_host.trim() : "";
    if (!sshHost) {
      return { ok: false, detail: `ssh_relay '${transport.id}' missing ssh_host` };
    }
    if (!SAFE_TARGET_ADDR_RE.test(sshHost)) {
      return {
        ok: false,
        detail: `ssh_relay '${transport.id}' rejected unsafe ssh_host '${sshHost.slice(0, 64)}'`,
      };
    }
    let sshUser: string;
    if (transport.ssh_user === undefined || transport.ssh_user === null) {
      sshUser = "user";
    } else if (typeof transport.ssh_user !== "string") {
      return {
        ok: false,
        detail: `ssh_relay '${transport.id}' rejected non-string ssh_user`,
      };
    } else {
      sshUser = transport.ssh_user.trim();
    }
    if (!SAFE_SSH_USER_RE.test(sshUser)) {
      return {
        ok: false,
        detail: `ssh_relay '${transport.id}' rejected unsafe ssh_user '${sshUser.slice(0, 32)}'`,
      };
    }
    const rawPort = transport.ssh_port !== undefined ? transport.ssh_port : transport.port;
    const portCheck = validatePort(rawPort, 22);
    if (!portCheck.ok) {
      return { ok: false, detail: `ssh_relay '${transport.id}' has ${portCheck.detail}` };
    }
    return { ok: true, kind: "ssh_relay", sshHost, sshUser, sshPort: portCheck.port };
  }

  return { ok: false, detail: `transport '${transport.id}' is not a relay transport` };
}

function isValidHttpUrl(raw: string | undefined): raw is string {
  if (!raw || typeof raw !== "string") return false;
  try {
    const parsed = new URL(raw);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

function pickDirectRelayTransport(relayHost: HostRecord): HostTransport | null {
  const enabled = relayHost.transports.filter((t) => t.enabled).sort((a, b) => a.priority - b.priority);
  const tunnel = enabled.find((t) => t.kind === "cloudflare_tunnel" && isValidHttpUrl(t.url));
  if (tunnel) return tunnel;
  const commander = enabled.find((t) => t.kind === "desktop_commander" && isValidHttpUrl(t.url));
  if (commander) return commander;
  return null;
}

export const MAX_RELAY_GRAPH_VISITS = 64;
const MAX_RELAY_GRAPH_EDGES = 256;

type RelayGraphCheckResult =
  | { status: "acyclic" }
  | { status: "cycle"; path: string }
  | { status: "budget_exceeded"; visits: number };

async function detectRelayChainCycle(
  store: HostsStore,
  host: HostRecord,
  visiting: Set<string>,
  cleared: Set<string>,
  chain: string[],
  resolvedCache: Map<string, HostRecord | null>,
  budget: { visits: number; edges: number },
): Promise<RelayGraphCheckResult> {
  const enabledRelays = host.transports
    .filter(
      (t) =>
        t.enabled &&
        (t.kind === "tailscale_relay" || t.kind === "ssh_relay") &&
        typeof t.relay_host_id === "string" &&
        t.relay_host_id.trim().length > 0,
    )
    .sort((a, b) => a.priority - b.priority);

  const seenTargets = new Set<string>();
  const seenResolvedIds = new Set<string>();

  for (const rel of enabledRelays) {
    const rawTarget = typeof rel.relay_host_id === "string" ? rel.relay_host_id.trim() : "";
    const targetKey = rawTarget.toLowerCase();
    if (seenTargets.has(targetKey)) continue;
    seenTargets.add(targetKey);

    if (budget.edges >= MAX_RELAY_GRAPH_EDGES) {
      return { status: "budget_exceeded", visits: budget.visits };
    }
    budget.edges += 1;

    if (cleared.has(rawTarget)) continue;

    let nextHost: HostRecord | null;
    if (resolvedCache.has(targetKey)) {
      nextHost = resolvedCache.get(targetKey) ?? null;
    } else {
      if (budget.visits >= MAX_RELAY_GRAPH_VISITS) {
        return { status: "budget_exceeded", visits: budget.visits };
      }
      budget.visits += 1;
      nextHost = await store.findHostByName(rawTarget);
      resolvedCache.set(targetKey, nextHost);
      if (nextHost) {
        resolvedCache.set(nextHost.host_id.toLowerCase(), nextHost);
      }
    }
    if (!nextHost) continue;
    if (seenResolvedIds.has(nextHost.host_id)) continue;
    seenResolvedIds.add(nextHost.host_id);

    if (visiting.has(nextHost.host_id)) {
      return { status: "cycle", path: [...chain, nextHost.host_id].join(" -> ") };
    }
    if (cleared.has(nextHost.host_id)) {
      continue;
    }

    visiting.add(nextHost.host_id);
    chain.push(nextHost.host_id);
    const sub = await detectRelayChainCycle(store, nextHost, visiting, cleared, chain, resolvedCache, budget);
    chain.pop();
    visiting.delete(nextHost.host_id);

    if (sub.status !== "acyclic") {
      return sub;
    }
  }

  cleared.add(host.host_id);
  return { status: "acyclic" };
}

export type ResolvedRelayHop =
  | { ok: true; relayHost: HostRecord; relayTransport: HostTransport & { url: string } }
  | { ok: false; errorCode: string; detail: string };

export async function resolveRelayHop(
  store: HostsStore,
  transport: HostTransport,
  visitedRelayIds: Set<string>,
): Promise<ResolvedRelayHop> {
  const relayHostId = typeof transport.relay_host_id === "string" ? transport.relay_host_id.trim() : "";
  if (!relayHostId) {
    return {
      ok: false,
      errorCode: "relay_host_unconfigured",
      detail: `${transport.kind} '${transport.id}' has no relay_host_id configured`,
    };
  }
  const relayHost = await store.findHostByName(relayHostId);
  if (!relayHost) {
    return {
      ok: false,
      errorCode: "relay_host_not_found",
      detail: `relay host '${relayHostId}' for ${transport.kind} '${transport.id}' was not found`,
    };
  }
  if (visitedRelayIds.has(relayHost.host_id)) {
    return {
      ok: false,
      errorCode: "relay_cycle_detected",
      detail: `relay cycle detected: host '${relayHost.host_id}' is already in the relay chain`,
    };
  }
  if (!relayHost.enabled) {
    return {
      ok: false,
      errorCode: "relay_host_disabled",
      detail: `relay host '${relayHost.host_id}' is disabled`,
    };
  }
  if (relayHost.status === "offline") {
    return {
      ok: false,
      errorCode: "relay_host_offline",
      detail: `relay host '${relayHost.host_id}' is offline`,
    };
  }
  if (!relayHost.purposes.relay) {
    return {
      ok: false,
      errorCode: "relay_purpose_disabled",
      detail: `relay host '${relayHost.host_id}' has relay purpose disabled`,
    };
  }

  const relayTransport = pickDirectRelayTransport(relayHost);
  if (!relayTransport || !isValidHttpUrl(relayTransport.url)) {
    const visiting = new Set(visitedRelayIds);
    visiting.add(relayHost.host_id);
    const cleared = new Set<string>();
    const resolvedCache = new Map<string, HostRecord | null>([
      [relayHostId.toLowerCase(), relayHost],
      [relayHost.host_id.toLowerCase(), relayHost],
    ]);
    const graphCheck = await detectRelayChainCycle(
      store,
      relayHost,
      visiting,
      cleared,
      [...visitedRelayIds, relayHost.host_id],
      resolvedCache,
      { visits: 1, edges: 0 },
    );
    if (graphCheck.status === "cycle") {
      return {
        ok: false,
        errorCode: "relay_cycle_detected",
        detail: `relay cycle detected (${graphCheck.path})`,
      };
    }
    if (graphCheck.status === "budget_exceeded") {
      return {
        ok: false,
        errorCode: "relay_graph_too_large",
        detail: `relay graph traversal exceeded safety limit of ${MAX_RELAY_GRAPH_VISITS} hops while validating relay host '${relayHost.host_id}'`,
      };
    }
    return {
      ok: false,
      errorCode: "relay_transport_unconfigured",
      detail: `relay host '${relayHost.host_id}' has no enabled cloudflare_tunnel or desktop_commander transport with a valid http(s) URL`,
    };
  }

  return {
    ok: true,
    relayHost,
    relayTransport: relayTransport as HostTransport & { url: string },
  };
}

function utf8ToBase64(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let bin = "";
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]!);
  }
  return btoa(bin);
}

function parseJsonOrSse(text: string): unknown {
  const trimmed = text.trim();
  if (!trimmed) return null;
  try {
    return JSON.parse(trimmed);
  } catch {
    // Handle streamable-HTTP SSE responses (`data: {...}`).
    const lines = trimmed.split(/\r?\n/);
    for (let i = lines.length - 1; i >= 0; i--) {
      const line = lines[i]!.trim();
      if (line.startsWith("data:")) {
        const payload = line.slice(5).trim();
        if (!payload || payload === "[DONE]") continue;
        try {
          return JSON.parse(payload);
        } catch {
          // continue searching earlier data lines
        }
      }
    }
    return null;
  }
}

function inspectDesktopCommanderRpcResponse(
  res: Response,
  text: string,
): { ok: boolean; errorCode: string | null; detail: string; result: unknown } {
  const parsed = parseJsonOrSse(text);
  const result = parsed ?? { raw: text.slice(0, 4096) };
  if (!res.ok) {
    return {
      ok: false,
      errorCode: `relay_http_${res.status}`,
      detail: `desktop_commander relay returned HTTP ${res.status}`,
      result,
    };
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return {
      ok: false,
      errorCode: "relay_invalid_jsonrpc",
      detail: "desktop_commander relay returned non-JSON-RPC payload",
      result,
    };
  }
  const obj = parsed as Record<string, unknown>;
  if (obj.error !== undefined && obj.error !== null) {
    const errObj =
      typeof obj.error === "object" && !Array.isArray(obj.error) ? (obj.error as Record<string, unknown>) : null;
    const msg = typeof errObj?.message === "string" ? errObj.message : JSON.stringify(obj.error);
    return {
      ok: false,
      errorCode: "relay_rpc_error",
      detail: `desktop_commander relay JSON-RPC error: ${msg}`,
      result,
    };
  }
  const rpcResult =
    obj.result && typeof obj.result === "object" && !Array.isArray(obj.result)
      ? (obj.result as Record<string, unknown>)
      : null;
  if (rpcResult) {
    if (rpcResult.isError === true) {
      let errText = "desktop_commander tool returned isError=true";
      if (Array.isArray(rpcResult.content)) {
        const parts = rpcResult.content
          .map((c) =>
            c && typeof c === "object" && typeof (c as Record<string, unknown>).text === "string"
              ? String((c as Record<string, unknown>).text)
              : "",
          )
          .filter(Boolean);
        if (parts.length > 0) errText = parts.join(" | ").slice(0, 512);
      }
      return {
        ok: false,
        errorCode: "relay_tool_error",
        detail: errText,
        result,
      };
    }
    const exitCode =
      typeof rpcResult.exitCode === "number"
        ? rpcResult.exitCode
        : typeof rpcResult.exit_code === "number"
          ? rpcResult.exit_code
          : null;
    if (exitCode !== null && exitCode !== 0) {
      return {
        ok: false,
        errorCode: "relay_nonzero_exit",
        detail: `desktop_commander relay command exited with code ${exitCode}`,
        result,
      };
    }
    if (rpcResult.ok === false) {
      return {
        ok: false,
        errorCode: "relay_execution_failed",
        detail: typeof rpcResult.detail === "string" ? rpcResult.detail : "desktop_commander relay reported ok=false",
        result,
      };
    }
  }
  return { ok: true, errorCode: null, detail: "desktop_commander relay succeeded", result };
}

/**
 * Call one Desktop Commander tool through its MCP endpoint.
 * The endpoint is supergateway in stateful streamable-HTTP mode: a
 * bare tools/call is refused 400 "No valid session ID provided"
 * (live 2027-01-01, host.commander.call). Handshake first —
 * initialize, capture Mcp-Session-Id, notifications/initialized —
 * then tools/call inside that session.
 */
export async function commanderToolsCall(
  fetchFn: typeof fetch,
  url: string,
  headers: Record<string, string>,
  tool: string,
  args: unknown,
  timeoutMs = 30_000,
): Promise<{ res: Response; text: string }> {
  const post = (body: unknown, sessionId?: string | null) =>
    fetchFn(url, {
      method: "POST",
      headers: {
        ...headers,
        "content-type": "application/json",
        accept: "application/json, text/event-stream",
        ...(sessionId ? { "mcp-session-id": sessionId } : {}),
      },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(timeoutMs),
    });
  const initRes = await post({
    jsonrpc: "2.0",
    id: 1,
    method: "initialize",
    params: {
      protocolVersion: "2025-03-26",
      capabilities: {},
      clientInfo: { name: "fleet-hosted", version: "1.0" },
    },
  });
  const sessionId = initRes.headers.get("mcp-session-id");
  const initText = await initRes.text();
  if (!initRes.ok) {
    return { res: initRes, text: initText };
  }
  if (sessionId) {
    const noteRes = await post({ jsonrpc: "2.0", method: "notifications/initialized" }, sessionId);
    await noteRes.text();
  }
  const res = await post(
    { jsonrpc: "2.0", id: 2, method: "tools/call", params: { name: tool, arguments: args } },
    sessionId,
  );
  return { res, text: await res.text() };
}

export async function probeTransport(
  transport: HostTransport,
  deps: AuthDeps,
  fetchFn: typeof fetch,
  timeoutMs = 6000,
  host?: HostRecord,
  visitedRelayIds?: Set<string>,
): Promise<{ ok: boolean; latency_ms: number; detail: string }> {
  const start = Date.now();
  try {
    if (transport.kind === "cloudflare_tunnel" || transport.kind === "desktop_commander") {
      if (!transport.url) {
        return { ok: false, latency_ms: 0, detail: `transport '${transport.id}' has no url configured` };
      }
      const headers = await buildTransportAuthHeaders(deps, transport, { "user-agent": "fleet-hosted-selftest" });
      const probeUrl =
        transport.kind === "desktop_commander" ? transport.url : `${transport.url.replace(/\/+$/, "")}/health`;
      const init: RequestInit =
        transport.kind === "desktop_commander"
          ? {
              method: "POST",
              headers: {
                ...headers,
                "content-type": "application/json",
                accept: "application/json, text/event-stream",
              },
              body: JSON.stringify({
                jsonrpc: "2.0",
                id: 1,
                method: "initialize",
                params: {
                  protocolVersion: "2025-03-26",
                  capabilities: {},
                  clientInfo: { name: "fleet-selftest", version: "1.0" },
                },
              }),
              signal: AbortSignal.timeout(timeoutMs),
            }
          : { method: "GET", headers, signal: AbortSignal.timeout(timeoutMs) };

      const res = await fetchFn(probeUrl, init);
      const latency = Date.now() - start;
      if (res.ok || (transport.kind === "desktop_commander" && res.status === 401)) {
        return {
          ok: res.ok,
          latency_ms: latency,
          detail: res.ok
            ? `${transport.kind} reachable (HTTP ${res.status})`
            : `${transport.kind} reachable but returned HTTP ${res.status} (check bearer secret '${transport.bearer_secret ?? "unset"}')`,
        };
      }
      return { ok: false, latency_ms: latency, detail: `${transport.kind} returned HTTP ${res.status}` };
    }

    if (transport.kind === "tailscale_relay" || transport.kind === "ssh_relay") {
      const target = validateRelayTarget(transport);
      if (!target.ok) {
        return { ok: false, latency_ms: Date.now() - start, detail: target.detail };
      }
      const visited = new Set<string>(visitedRelayIds ?? []);
      if (host) visited.add(host.host_id);
      const hop = await resolveRelayHop(hostsStoreFrom(deps), transport, visited);
      if (!hop.ok) {
        return { ok: false, latency_ms: Date.now() - start, detail: hop.detail };
      }

      if (hop.relayTransport.kind === "cloudflare_tunnel") {
        // laptop-agent has no relay-probe endpoint (#36394). The honest
        // probe is GET /health on the relay hop itself; the final
        // target leg is only proven when hop and target are one host.
        const headers = await buildTransportAuthHeaders(deps, hop.relayTransport, {
          "user-agent": "fleet-hosted-selftest",
        });
        const res = await fetchFn(`${hop.relayTransport.url.replace(/\/+$/, "")}/health`, {
          method: "GET",
          headers,
          signal: AbortSignal.timeout(timeoutMs),
        });
        const latency = Date.now() - start;
        if (!res.ok) {
          return {
            ok: false,
            latency_ms: latency,
            detail: `${transport.kind} relay probe via '${hop.relayHost.host_id}' returned HTTP ${res.status}`,
          };
        }
        const sameHost = host !== undefined && hop.relayHost.host_id === host.host_id;
        return {
          ok: true,
          latency_ms: latency,
          detail: sameHost
            ? `${transport.kind} relay hop '${hop.relayHost.host_id}' healthy (HTTP ${res.status})`
            : `${transport.kind} relay hop '${hop.relayHost.host_id}' healthy (HTTP ${res.status}); target leg not probed — laptop-agent has no relay endpoint`,
        };
      }

      // desktop_commander relay probe via JSON-RPC start_process with bounded non-interactive command.
      const headers = await buildTransportAuthHeaders(deps, hop.relayTransport, {
        "content-type": "application/json",
        accept: "application/json, text/event-stream",
        "user-agent": "fleet-hosted-selftest",
      });
      const command =
        target.kind === "tailscale_relay"
          ? `tailscale ping -c 1 --timeout=5s ${target.targetAddress}`
          : `ssh -o BatchMode=yes -o ConnectTimeout=5 -o StrictHostKeyChecking=accept-new -p ${target.sshPort} ${target.sshUser}@${target.sshHost} true`;
      const res = await fetchFn(hop.relayTransport.url, {
        method: "POST",
        headers,
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: {
            name: "start_process",
            arguments: { command, timeout_ms: 10000 },
          },
        }),
        signal: AbortSignal.timeout(Math.max(timeoutMs, 12_000)),
      });
      const latency = Date.now() - start;
      const text = await res.text();
      const inspected = inspectDesktopCommanderRpcResponse(res, text);
      if (!inspected.ok) {
        return {
          ok: false,
          latency_ms: latency,
          detail: `${transport.kind} probe via desktop_commander '${hop.relayHost.host_id}' failed: ${inspected.detail}`,
        };
      }
      return {
        ok: true,
        latency_ms: latency,
        detail: `${transport.kind} probe succeeded via desktop_commander on '${hop.relayHost.host_id}'`,
      };
    }

    return { ok: false, latency_ms: Date.now() - start, detail: `unknown transport kind` };
  } catch (err) {
    return {
      ok: false,
      latency_ms: Date.now() - start,
      detail: `${transport.kind} probe failed: ${err instanceof Error ? err.message : String(err)}`,
    };
  }
}

export async function runCapabilitySelfTest(
  deps: AuthDeps,
  hostIdOrName: string,
  capability?: string,
  fetchFn: typeof fetch = globalThis.fetch,
): Promise<{ host: HostRecord; results: CapabilitySelfTestResult[] } | null> {
  const store = hostsStoreFrom(deps);
  const host = await store.findHostByName(hostIdOrName);
  if (!host) return null;

  const capsToTest = capability ? [capability] : Object.keys(host.capabilities);
  const testedAt = new Date().toISOString();
  const results: CapabilitySelfTestResult[] = [];

  for (const cap of capsToTest) {
    const capState = host.capabilities[cap];
    if (!capState) {
      results.push({
        capability: cap,
        ok: false,
        transport_used: null,
        latency_ms: 0,
        detail: `Capability '${cap}' is not declared on host '${host.host_id}'.`,
        tested_at: testedAt,
      });
      continue;
    }
    if (!capState.enabled || !capState.present) {
      results.push({
        capability: cap,
        ok: false,
        transport_used: null,
        latency_ms: 0,
        detail: !capState.present
          ? `Capability '${cap}' is not present on host '${host.host_id}'.`
          : `Capability '${cap}' is disabled on host '${host.host_id}'.`,
        tested_at: testedAt,
      });
      continue;
    }

    const preferredKind: HostTransportKind | undefined = cap === "desktop_commander" ? "desktop_commander" : undefined;
    const transport = pickHostTransport(host, preferredKind);
    if (!transport) {
      results.push({
        capability: cap,
        ok: false,
        transport_used: null,
        latency_ms: 0,
        detail: `No enabled transport configured on host '${host.host_id}'.`,
        tested_at: testedAt,
      });
      continue;
    }

    const probe = await probeTransport(transport, deps, fetchFn, 6000, host, new Set<string>([host.host_id]));
    capState.last_selftest_at = testedAt;
    capState.last_selftest_ok = probe.ok;
    capState.last_selftest_detail = probe.detail;
    capState.last_selftest_latency_ms = probe.latency_ms;
    results.push({
      capability: cap,
      ok: probe.ok,
      transport_used: transport.kind,
      latency_ms: probe.latency_ms,
      detail: probe.detail,
      tested_at: testedAt,
    });
  }

  host.updated_at = testedAt;
  await store.upsertHost(host);
  return { host, results };
}

export interface DispatchHostActionInput {
  host?: string;
  pool?: string;
  session_id?: string;
  capability?: string;
  purpose?: HostPurpose;
  action?: "exec" | "configure";
  tool_name: string;
  transport_kind?: HostTransportKind;
  payload: Record<string, unknown>;
  watch?: WatchSpec;
  max_session_age_sec?: number;
  allow_new_host?: boolean;
  allow_new?: boolean;
  allow_stale_session?: boolean;
  allow_invalidated_watch?: boolean;
  fetchFn?: typeof fetch;
}

export interface DispatchHostActionResponse {
  status: number;
  body: Record<string, unknown>;
}

/**
 * Uniform executor for host.exec, host.commander.*, and agent.* calls across
 * either a direct `host` OR a `pool`, enforcing sticky session affinity,
 * staleness, and PID/pname watch invalidation.
 */
export async function dispatchHostAction(
  deps: AuthDeps,
  input: DispatchHostActionInput,
): Promise<DispatchHostActionResponse> {
  const store = hostsStoreFrom(deps);
  const telemetryStore = telemetryStoreFrom(deps);
  const fetchFn = input.fetchFn ?? globalThis.fetch;
  const startedMs = Date.now();
  const startedAt = new Date(startedMs).toISOString();

  const resolved = await resolveHostSession(store, telemetryStore, {
    host: input.host,
    pool: input.pool,
    session_id: input.session_id,
    capability: input.capability,
    purpose: input.purpose,
    watch: input.watch,
    max_session_age_sec: input.max_session_age_sec,
    allow_new_host: input.allow_new_host,
    allow_new: input.allow_new,
    allow_stale_session: input.allow_stale_session,
    allow_invalidated_watch: input.allow_invalidated_watch,
    nowMs: startedMs,
  });

  if (!resolved.ok) {
    return {
      status: resolved.status,
      body: {
        ok: false,
        error: resolved.error,
        message: resolved.message,
        remediation: resolved.remediation,
        details: resolved.details,
      },
    };
  }

  const { session, host, created, failed_over, watch } = resolved;
  const transport = pickHostTransport(host, input.transport_kind);
  if (!transport) {
    const completedAt = new Date().toISOString();
    await recordHostSessionEvent(store, {
      session_id: session.session_id,
      host_id: host.host_id,
      pool_id: session.pool_id,
      tool_name: input.tool_name,
      transport_kind: null,
      ok: false,
      error_code: "no_enabled_transport",
      watch_checked: watch.checked,
      watch_valid: watch.valid,
      started_at: startedAt,
      completed_at: completedAt,
      duration_ms: Date.now() - startedMs,
      request_summary: input.tool_name,
      response_summary: "no enabled transport on host",
    });
    return {
      status: 503,
      body: {
        ok: false,
        error: "no_enabled_transport",
        message: `Host '${host.host_id}' has no enabled transport${input.transport_kind ? ` matching '${input.transport_kind}'` : ""}.`,
        remediation:
          "Enable a transport (cloudflare_tunnel, tailscale_relay, ssh_relay, or desktop_commander) on /settings/hosts.",
        session_id: session.session_id,
        host_id: host.host_id,
        pool_id: session.pool_id,
      },
    };
  }

  // Build remote execution call over the selected transport.
  let ok = false;
  let errorCode: string | null = null;
  let result: unknown = null;

  try {
    if (transport.kind === "desktop_commander" && transport.url) {
      const headers = await buildTransportAuthHeaders(deps, transport, {
        "user-agent": "fleet-hosted",
      });
      const { res, text } = await commanderToolsCall(
        fetchFn,
        transport.url,
        headers,
        String(input.payload.tool ?? "start_process"),
        input.payload.arguments ?? input.payload,
      );
      const inspected = inspectDesktopCommanderRpcResponse(res, text);
      ok = inspected.ok;
      if (!ok) errorCode = inspected.errorCode?.replace(/^relay_/, "transport_") ?? `transport_http_${res.status}`;
      result = inspected.ok ? inspected.result : { detail: inspected.detail, response: inspected.result };
    } else if (transport.kind === "cloudflare_tunnel" && transport.url) {
      // laptop-agent API (#36394): POST /exec {cmds,timeout_s}. There is
      // no /v1/exec, /v1/dispatch or /v1/configure on the daemon.
      const isConfigure =
        input.action === "configure" ||
        input.tool_name === "host.configure" ||
        input.payload.endpoint_path === "/v1/configure";
      if (isConfigure) {
        ok = false;
        errorCode = "configure_unsupported_on_laptop_agent";
        result = {
          message:
            "host.configure has no laptop-agent endpoint; configuration push over cloudflare_tunnel is not implemented. Use the desktop_commander transport or apply the change on the host.",
        };
      } else {
        const headers = await buildTransportAuthHeaders(deps, transport, {
          "content-type": "application/json",
          "user-agent": "fleet-hosted",
        });
        const execBody = laptopAgentExecBody(input.payload);
        const timeoutMs = Math.min(120_000, (Number(execBody.timeout_s) + 15) * 1000);
        const res = await fetchFn(`${transport.url.replace(/\/+$/, "")}/exec`, {
          method: "POST",
          headers,
          body: JSON.stringify(execBody),
          signal: AbortSignal.timeout(timeoutMs),
        });
        const text = await res.text();
        let parsed: unknown = null;
        try {
          parsed = JSON.parse(text);
        } catch {
          parsed = null;
        }
        if (!res.ok) {
          ok = false;
          errorCode = `transport_http_${res.status}`;
          result = parsed ?? { raw: text.slice(0, 4096) };
        } else {
          const unwrapped = unwrapLaptopAgentExec(parsed);
          ok = unwrapped.ok;
          if (!ok) errorCode = "command_failed";
          result = unwrapped.result;
        }
      }
    } else if (transport.kind === "tailscale_relay" || transport.kind === "ssh_relay") {
      const target = validateRelayTarget(transport);
      if (!target.ok) {
        ok = false;
        errorCode = "invalid_relay_target";
        result = { message: target.detail };
      } else {
        const hop = await resolveRelayHop(store, transport, new Set<string>([host.host_id]));
        if (!hop.ok) {
          ok = false;
          errorCode = hop.errorCode;
          result = { message: hop.detail };
        } else {
          const safeAction: "exec" | "configure" =
            input.action === "configure" ||
            input.tool_name === "host.configure" ||
            input.payload.endpoint_path === "/v1/configure"
              ? "configure"
              : "exec";

          if (hop.relayTransport.kind === "cloudflare_tunnel") {
            // laptop-agent has no /v1/relay endpoint (#36394). Exec over
            // the hop's /exec is only correct when hop and target are the
            // same host; otherwise fail honestly instead of running the
            // command on the wrong machine.
            if (safeAction === "configure") {
              ok = false;
              errorCode = "configure_unsupported_on_laptop_agent";
              result = {
                message:
                  "host.configure has no laptop-agent endpoint; configuration push over a tunnel relay is not implemented.",
              };
            } else if (hop.relayHost.host_id !== host.host_id) {
              ok = false;
              errorCode = "relay_exec_unsupported";
              result = {
                message: `laptop-agent on relay host '${hop.relayHost.host_id}' has no relay endpoint to reach '${host.host_id}'; use a desktop_commander relay or a direct transport on the target host.`,
              };
            } else {
              const headers = await buildTransportAuthHeaders(deps, hop.relayTransport, {
                "content-type": "application/json",
                "user-agent": "fleet-hosted",
              });
              const execBody = laptopAgentExecBody(input.payload);
              const timeoutMs = Math.min(120_000, (Number(execBody.timeout_s) + 15) * 1000);
              const res = await fetchFn(`${hop.relayTransport.url.replace(/\/+$/, "")}/exec`, {
                method: "POST",
                headers,
                body: JSON.stringify(execBody),
                signal: AbortSignal.timeout(timeoutMs),
              });
              const text = await res.text();
              let parsed: unknown = null;
              try {
                parsed = JSON.parse(text);
              } catch {
                parsed = null;
              }
              if (!res.ok) {
                ok = false;
                errorCode = `relay_http_${res.status}`;
                result = parsed ?? { raw: text.slice(0, 4096) };
              } else {
                const unwrapped = unwrapLaptopAgentExec(parsed);
                ok = unwrapped.ok;
                if (!ok) errorCode = "command_failed";
                result = unwrapped.result;
              }
            }
          } else {
            // desktop_commander relay: base64-encode JSON payload cleanly (zero raw payload shell interpolation).
            const headers = await buildTransportAuthHeaders(deps, hop.relayTransport, {
              "user-agent": "fleet-hosted",
            });
            let command: string;
            if (safeAction === "configure") {
              // No configure endpoint exists on laptop-agent (#36394);
              // report honestly instead of curling a 404.
              command = `printf '%s' '{"ok":false,"error":"configure_unsupported_on_laptop_agent","message":"host.configure has no laptop-agent endpoint; configuration push over a relay is not implemented."}'`;
            } else if (target.kind === "tailscale_relay") {
              // Target leg is the target host's laptop-agent: POST /exec
              // with the translated {cmds,timeout_s} body.
              const payloadB64 = utf8ToBase64(JSON.stringify(laptopAgentExecBody(input.payload)));
              const urlHost = target.targetAddress.includes(":") ? `[${target.targetAddress}]` : target.targetAddress;
              command = `printf '%s' '${payloadB64}' | base64 -d | curl -g -fsS --max-time 25 -X POST -H 'content-type: application/json' --data-binary @- 'http://${urlHost}:${target.port}/exec'`;
            } else {
              // No `fleet host relay-apply` verb exists (#36394). Run the
              // command itself over ssh: base64 on the relay host, decoded
              // into bash -s on the target — no raw shell interpolation.
              const shellText = typeof input.payload.command === "string" ? input.payload.command : "";
              const cwdPrefix =
                typeof input.payload.cwd === "string" && input.payload.cwd
                  ? `cd ${JSON.stringify(input.payload.cwd)} || exit 126; `
                  : "";
              const commandB64 = utf8ToBase64(cwdPrefix + shellText);
              command = `printf '%s' '${commandB64}' | base64 -d | ssh -o BatchMode=yes -o ConnectTimeout=10 -o StrictHostKeyChecking=accept-new -p ${target.sshPort} ${target.sshUser}@${target.sshHost} bash -s`;
            }
            const { res, text } = await commanderToolsCall(
              fetchFn,
              hop.relayTransport.url,
              headers,
              "start_process",
              { command, timeout_ms: 30000 },
              35_000,
            );
            const inspected = inspectDesktopCommanderRpcResponse(res, text);
            ok = inspected.ok;
            errorCode = inspected.errorCode;
            result = inspected.ok ? inspected.result : { detail: inspected.detail, response: inspected.result };
          }
        }
      }
    } else {
      ok = false;
      errorCode = "transport_unconfigured";
      result = { message: `Transport '${transport.id}' (${transport.kind}) is missing required configuration.` };
    }
  } catch (err) {
    ok = false;
    errorCode = "transport_error";
    result = { message: err instanceof Error ? err.message : String(err) };
  }

  const completedAt = new Date().toISOString();
  await recordHostSessionEvent(store, {
    session_id: session.session_id,
    host_id: host.host_id,
    pool_id: session.pool_id,
    tool_name: input.tool_name,
    transport_kind: transport.kind,
    ok,
    error_code: errorCode,
    watch_checked: watch.checked,
    watch_valid: watch.valid,
    started_at: startedAt,
    completed_at: completedAt,
    duration_ms: Date.now() - startedMs,
    request_summary: `${input.tool_name} (${Object.keys(input.payload).slice(0, 6).join(",")})`,
    response_summary: ok ? "ok" : (errorCode ?? "failed"),
  });

  return {
    status: ok ? 200 : 502,
    body: {
      ok,
      session_id: session.session_id,
      session_created: created,
      failed_over,
      host_id: host.host_id,
      pool_id: session.pool_id,
      transport_used: transport.kind,
      watch,
      ...(errorCode ? { error: errorCode } : {}),
      result,
    },
  };
}
