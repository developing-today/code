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

export function pickHostTransport(host: HostRecord, preferredKind?: HostTransportKind): HostTransport | null {
  const enabled = host.transports
    .filter((t) => t.enabled)
    .sort((a, b) => a.priority - b.priority);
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

async function probeTransport(
  transport: HostTransport,
  deps: AuthDeps,
  fetchFn: typeof fetch,
  timeoutMs = 6000,
): Promise<{ ok: boolean; latency_ms: number; detail: string }> {
  const start = Date.now();
  try {
    if (transport.kind === "cloudflare_tunnel" || transport.kind === "desktop_commander") {
      if (!transport.url) {
        return { ok: false, latency_ms: 0, detail: `transport '${transport.id}' has no url configured` };
      }
      const headers: Record<string, string> = { "user-agent": "fleet-hosted-selftest" };
      const accessId = await resolveSecretHeader(deps, transport.access_client_id_secret);
      const accessSecret = await resolveSecretHeader(deps, transport.access_client_secret_secret);
      if (accessId && accessSecret) {
        headers["CF-Access-Client-Id"] = accessId;
        headers["CF-Access-Client-Secret"] = accessSecret;
      }
      const bearer = await resolveSecretHeader(deps, transport.bearer_secret);
      if (bearer) {
        headers["authorization"] = `Bearer ${bearer}`;
      }
      const probeUrl =
        transport.kind === "desktop_commander"
          ? transport.url
          : `${transport.url.replace(/\/+$/, "")}/healthz`;
      const init: RequestInit =
        transport.kind === "desktop_commander"
          ? {
              method: "POST",
              headers: { ...headers, "content-type": "application/json", accept: "application/json, text/event-stream" },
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

    if (transport.kind === "tailscale_relay") {
      if (!transport.target_address) {
        return { ok: false, latency_ms: 0, detail: `tailscale_relay '${transport.id}' missing target_address` };
      }
      if (!transport.relay_host_id) {
        return {
          ok: false,
          latency_ms: 0,
          detail: `tailscale_relay '${transport.id}' has no relay_host_id configured (pick an online host with Tailscale)`,
        };
      }
      return {
        ok: true,
        latency_ms: Date.now() - start,
        detail: `tailscale_relay configured via '${transport.relay_host_id}' -> ${transport.target_address}:${transport.port ?? 22}`,
      };
    }

    if (transport.kind === "ssh_relay") {
      if (!transport.ssh_host) {
        return { ok: false, latency_ms: 0, detail: `ssh_relay '${transport.id}' missing ssh_host` };
      }
      if (!transport.relay_host_id) {
        return {
          ok: false,
          latency_ms: 0,
          detail: `ssh_relay '${transport.id}' has no relay_host_id configured (pick an online relay host with SSH)`,
        };
      }
      return {
        ok: true,
        latency_ms: Date.now() - start,
        detail: `ssh_relay configured via '${transport.relay_host_id}' -> ${transport.ssh_user ?? "user"}@${transport.ssh_host}:${transport.ssh_port ?? 22}`,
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

    const preferredKind: HostTransportKind | undefined =
      cap === "desktop_commander" ? "desktop_commander" : undefined;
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

    const probe = await probeTransport(transport, deps, fetchFn);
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
        remediation: "Enable a transport (cloudflare_tunnel, tailscale_relay, ssh_relay, or desktop_commander) on /settings/hosts.",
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
      const headers: Record<string, string> = {
        "content-type": "application/json",
        accept: "application/json, text/event-stream",
        "user-agent": "fleet-hosted",
      };
      const bearer = await resolveSecretHeader(deps, transport.bearer_secret);
      if (bearer) headers["authorization"] = `Bearer ${bearer}`;
      const res = await fetchFn(transport.url, {
        method: "POST",
        headers,
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: {
            name: String(input.payload.tool ?? "start_process"),
            arguments: input.payload.arguments ?? input.payload,
          },
        }),
        signal: AbortSignal.timeout(30_000),
      });
      const text = await res.text();
      ok = res.ok;
      if (!ok) errorCode = `transport_http_${res.status}`;
      try {
        result = JSON.parse(text);
      } catch {
        result = { raw: text.slice(0, 4096) };
      }
    } else if (transport.kind === "cloudflare_tunnel" && transport.url) {
      const headers: Record<string, string> = {
        "content-type": "application/json",
        "user-agent": "fleet-hosted",
      };
      const accessId = await resolveSecretHeader(deps, transport.access_client_id_secret);
      const accessSecret = await resolveSecretHeader(deps, transport.access_client_secret_secret);
      if (accessId && accessSecret) {
        headers["CF-Access-Client-Id"] = accessId;
        headers["CF-Access-Client-Secret"] = accessSecret;
      }
      const bearer = await resolveSecretHeader(deps, transport.bearer_secret);
      if (bearer) headers["authorization"] = `Bearer ${bearer}`;
      const endpointPath = String(input.payload.endpoint_path ?? "/v1/dispatch");
      const res = await fetchFn(`${transport.url.replace(/\/+$/, "")}${endpointPath}`, {
        method: "POST",
        headers,
        body: JSON.stringify(input.payload),
        signal: AbortSignal.timeout(30_000),
      });
      const text = await res.text();
      ok = res.ok;
      if (!ok) errorCode = `transport_http_${res.status}`;
      try {
        result = JSON.parse(text);
      } catch {
        result = { raw: text.slice(0, 4096) };
      }
    } else if (transport.kind === "tailscale_relay" || transport.kind === "ssh_relay") {
      const relayHost = transport.relay_host_id ? await store.getHost(transport.relay_host_id) : null;
      if (!relayHost || !relayHost.enabled || relayHost.status === "offline") {
        ok = false;
        errorCode = "relay_host_unavailable";
        result = {
          message: `Relay host '${transport.relay_host_id ?? "unset"}' for ${transport.kind} is offline or not configured.`,
        };
      } else {
        // Forward to the relay host's Cloudflare Tunnel or Desktop Commander door.
        const relayTransport = pickHostTransport(relayHost, "cloudflare_tunnel") ?? pickHostTransport(relayHost);
        if (!relayTransport || !relayTransport.url) {
          ok = false;
          errorCode = "relay_transport_unconfigured";
          result = { message: `Relay host '${relayHost.host_id}' has no reachable HTTP/MCP transport.` };
        } else {
          const res = await fetchFn(`${relayTransport.url.replace(/\/+$/, "")}/v1/relay`, {
            method: "POST",
            headers: { "content-type": "application/json", "user-agent": "fleet-hosted" },
            body: JSON.stringify({
              mode: transport.kind,
              target_host_id: host.host_id,
              target_address: transport.target_address ?? transport.ssh_host,
              port: transport.port ?? transport.ssh_port ?? 22,
              ssh_user: transport.ssh_user,
              payload: input.payload,
            }),
            signal: AbortSignal.timeout(30_000),
          });
          ok = res.ok;
          if (!ok) errorCode = `relay_http_${res.status}`;
          result = await res.json().catch(() => ({ status: res.status }));
        }
      }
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
    response_summary: ok ? "ok" : errorCode ?? "failed",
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
