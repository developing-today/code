// Typed MCP tool definitions & dispatcher for multi-host (host.*), host pools
// (pool.*), coding agents-as-tools (agent.*), and hosted fleet CLI parity
// domains (fleet.dispatch.*, fleet.dispatch_test.*, fleet.orgs.*,
// fleet.deploy.*, fleet.cert.*, fleet.agent.*, fleet.remote.*).

import type { AuthDeps } from "./auth.ts";
import { FailClosed } from "./errors.ts";
import {
  addAgentShortlist,
  addFleetRemote,
  applyHostTransportSet,
  applyPoolMemberDrain,
  applyPoolUpdate,
  computeDeployPlan,
  dispatchTypedCommander,
  enqueueDispatch,
  explainCertInput,
  getAgentKinds,
  getAgentNext,
  getCertAlgorithms,
  getCertInventory,
  getCertProfile,
  getDeployRegistry,
  getDispatchStatus,
  getFleetRemoteStats,
  launchDispatch,
  listAgentShortlist,
  listFleetOrgs,
  listFleetRemotes,
  removeAgentShortlist,
  removeFleetRemote,
  runAgentDoctor,
  runCertDoctor,
  scanDispatchTest,
  showFleetRemote,
  submitDispatchTest,
  syncFleetOrgs,
  verifyCertSignature,
  type ParityCallerScope,
} from "./fleet-parity.ts";
import { dispatchHostAction, hostsStoreFrom, runCapabilitySelfTest, telemetryStoreFrom } from "./host-dispatch.ts";
import {
  DEFAULT_MAX_SESSION_AGE_SEC,
  HOST_PURPOSES,
  registerOrCheckinHost,
  sanitizeSlug,
  selectHostFromPool,
  type HostCheckinInput,
  type HostPool,
  type HostPurpose,
  type HostTransportKind,
} from "./hosts.ts";
import type { HostTelemetrySnapshot } from "./host-telemetry-store.ts";

export interface ExtendedToolDef {
  name: string;
  description: string;
  requiredScope: string;
  mutating: boolean;
  inputSchema: Record<string, unknown>;
}

const HOST_POOL_TARGET_PROPS: Record<string, unknown> = {
  host: { type: "string", description: "Direct host ID or hostname (e.g. amd-6)." },
  pool: { type: "string", description: "Host pool ID (least-busy round-robin selection)." },
  session_id: { type: "string", description: "Sticky session ID from a previous call." },
  max_session_age_sec: { type: "number", description: "Optional override for session staleness limit (seconds)." },
  watched_pid: { type: "number", description: "Optional PID to watch for liveness/reuse." },
  watched_pname: { type: "string", description: "Optional process name to watch." },
  allow_new_host: { type: "boolean", description: "Allow failover to another host if pinned host is offline." },
  allow_new: { type: "boolean", description: "Alias for allow_new_host." },
  allow_stale_session: { type: "boolean", description: "Allow resuming a session past max_session_age_sec." },
  allow_invalidated_watch: { type: "boolean", description: "Allow running even if watched PID/pname invalidated." },
  transport_kind: {
    type: "string",
    enum: ["cloudflare_tunnel", "tailscale_relay", "ssh_relay", "desktop_commander"],
  },
};

// ── host.local_mcp.* (#36467) ─────────────────────────────────────────────
// Host-local stdio MCP servers (the daemon on the host, e.g. amd-6's 17
// configured servers) reached through the hosted door: the client talks to
// Developing MCP, the host is only the execution host. Slice 1 wraps the
// daemon CLI over the existing host exec transports — no new tunnel
// hostname and no daemon network exposure. Caller input is validated and
// POSIX-quoted; no raw shell reaches the host.

const LOCAL_MCP_NAME_RE = /^[A-Za-z0-9][A-Za-z0-9_.-]{0,127}$/;

export function posixQuote(value: string): string {
  return `'${value.replaceAll("'", `'\\''`)}'`;
}

/** Shell command running the host's local MCP daemon CLI with fixed argv. */
export function localMcpCommand(argv: readonly string[]): string {
  const quoted = argv.map(posixQuote).join(" ");
  return (
    `MCPX_BIN="$(command -v mcpx 2>/dev/null || printf %s "$HOME/.local/state/mcpx/bin/mcpx")"; ` +
    `exec "$MCPX_BIN" --json ${quoted}`
  );
}

export function localMcpServersCommand(): string {
  return localMcpCommand(["ls"]);
}

export function localMcpSearchCommand(query: string): string {
  const q = query.trim();
  if (!q || q.length > 200) {
    throw new FailClosed(400, "invalid_query", "query must be 1-200 characters.");
  }
  return localMcpCommand(["search", q]);
}

export function localMcpCallCommand(server: string, tool: string, args: unknown): string {
  if (!LOCAL_MCP_NAME_RE.test(server) || server.includes("..")) {
    throw new FailClosed(
      400,
      "invalid_server",
      `server '${server.slice(0, 64)}' is not a valid local MCP server name.`,
    );
  }
  if (!LOCAL_MCP_NAME_RE.test(tool) || tool.includes("..")) {
    throw new FailClosed(400, "invalid_tool", `tool '${tool.slice(0, 64)}' is not a valid local MCP tool name.`);
  }
  const body = args === undefined ? {} : args;
  if (!body || typeof body !== "object" || Array.isArray(body)) {
    throw new FailClosed(400, "invalid_arguments", "arguments must be a JSON object.");
  }
  return localMcpCommand(["call", `${server}.${tool}`, JSON.stringify(body)]);
}

async function dispatchLocalMcp(
  deps: AuthDeps,
  args: Record<string, unknown>,
  toolName: string,
  command: string,
): Promise<{ status: number; body: Record<string, unknown> }> {
  const res = await dispatchHostAction(deps, {
    host: typeof args.host === "string" ? args.host : undefined,
    pool: typeof args.pool === "string" ? args.pool : undefined,
    session_id: typeof args.session_id === "string" ? args.session_id : undefined,
    capability: "mcpx_bridge",
    purpose: "mcpx_bridge",
    action: "exec",
    tool_name: toolName,
    transport_kind: typeof args.transport_kind === "string" ? (args.transport_kind as HostTransportKind) : undefined,
    payload: { endpoint_path: "/v1/exec", command, timeout_sec: args.timeout_sec },
    max_session_age_sec: typeof args.max_session_age_sec === "number" ? args.max_session_age_sec : undefined,
    allow_new_host: args.allow_new_host === true,
    allow_new: args.allow_new === true,
    allow_stale_session: args.allow_stale_session === true,
    allow_invalidated_watch: args.allow_invalidated_watch === true,
  });
  const body = { ...res.body };
  const result = body.result as Record<string, unknown> | undefined;
  if (res.status === 200 && result && typeof result.stdout === "string") {
    try {
      body.local_mcp = JSON.parse(result.stdout);
    } catch {
      // CLI printed non-JSON; raw stdout stays in result for the caller.
    }
  }
  if (res.status !== 200 && typeof body.message !== "string") {
    const hostId = typeof body.host_id === "string" ? body.host_id : "the host";
    body.message =
      `Local MCP servers on '${hostId}' could not be reached. ` +
      `They run on that machine, so it must be awake and its local MCP daemon running; ` +
      `hosted Developing MCP tools keep working while it sleeps.`;
  }
  return { status: res.status, body };
}

export const EXTENDED_HOST_POOL_AGENT_TOOLS: readonly ExtendedToolDef[] = [
  // ── host.* ──────────────────────────────────────────────────────────────
  {
    name: "host.list",
    description: "List all registered hosts, purposes, capabilities, transports, and warnings.",
    requiredScope: "hosts:read",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "host.get",
    description: "Get one host record and its latest telemetry snapshot.",
    requiredScope: "hosts:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { host: { type: "string" } },
      required: ["host"],
      additionalProperties: false,
    },
  },
  {
    name: "host.create",
    description: "Register a new host or check in a container host with deduplication.",
    requiredScope: "hosts:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        host_id: { type: "string" },
        hostname: { type: "string" },
        display_name: { type: "string" },
        client_id: { type: "string" },
        instance_id: { type: "string" },
        capabilities: { type: ["array", "object"] },
        expected_capabilities: { type: "array", items: { type: "string" } },
        disallow_extra_capabilities: { type: "boolean" },
        auto_pools: { type: "array", items: { type: "string" } },
        transports: { type: "array" },
        tags: { type: "array", items: { type: "string" } },
      },
      required: ["hostname"],
      additionalProperties: false,
    },
  },
  {
    name: "host.checkin",
    description: "Check in a host (supports shared client IDs, unique container IDs, and auto-pool enrollment).",
    requiredScope: "hosts:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        host_id: { type: "string" },
        hostname: { type: "string" },
        client_id: { type: "string" },
        instance_id: { type: "string" },
        status: { type: "string", enum: ["online", "offline", "degraded", "draining"] },
        capabilities: { type: ["array", "object"] },
        expected_capabilities: { type: "array", items: { type: "string" } },
        disallow_extra_capabilities: { type: "boolean" },
        auto_pools: { type: "array", items: { type: "string" } },
      },
      required: ["hostname"],
      additionalProperties: false,
    },
  },
  {
    name: "host.update",
    description: "Update host enabled state, status, purposes, capabilities, or tags.",
    requiredScope: "hosts:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        host: { type: "string" },
        enabled: { type: "boolean" },
        display_name: { type: "string" },
        status: { type: "string", enum: ["online", "offline", "degraded", "draining"] },
        disallow_extra_capabilities: { type: "boolean" },
        purposes: { type: "object" },
        capabilities: { type: "object" },
        transports: { type: "array" },
        tags: { type: "array", items: { type: "string" } },
      },
      required: ["host"],
      additionalProperties: false,
    },
  },
  {
    name: "host.purpose.set",
    description: "Enable or disable a single purpose on a host.",
    requiredScope: "hosts:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        host: { type: "string" },
        purpose: { type: "string", enum: [...HOST_PURPOSES] },
        enabled: { type: "boolean" },
      },
      required: ["host", "purpose", "enabled"],
      additionalProperties: false,
    },
  },
  {
    name: "host.capability.set",
    description: "Configure a single capability on a host (enabled, poolable, expected).",
    requiredScope: "hosts:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        host: { type: "string" },
        capability: { type: "string" },
        enabled: { type: "boolean" },
        poolable: { type: "boolean" },
        expected: { type: "boolean" },
        present: { type: "boolean" },
        config: { type: "object" },
      },
      required: ["host", "capability"],
      additionalProperties: false,
    },
  },
  {
    name: "host.transport.set",
    description: "Replace host transports[] or upsert/remove a single transport entry on a host.",
    requiredScope: "hosts:admin",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        host: { type: "string" },
        transports: { type: "array" },
        transport: { type: "object" },
        id: { type: "string" },
        kind: { type: "string", enum: ["cloudflare_tunnel", "tailscale_relay", "ssh_relay", "desktop_commander"] },
        enabled: { type: "boolean" },
        priority: { type: "number" },
        url: { type: "string" },
        tunnel_id: { type: "string" },
        relay_host_id: { type: "string" },
        target_address: { type: "string" },
        port: { type: "integer", minimum: 1, maximum: 65535 },
        ssh_user: { type: "string" },
        ssh_host: { type: "string" },
        ssh_port: { type: "integer", minimum: 1, maximum: 65535 },
        ssh_key_secret: { type: "string" },
        pinned_host_key: { type: "string" },
        access_client_id_secret: { type: "string" },
        access_client_secret_secret: { type: "string" },
        bearer_secret: { type: "string" },
        remove: { type: "boolean" },
      },
      required: ["host"],
      additionalProperties: false,
    },
  },
  {
    name: "host.delete",
    description: "Remove a host from the registry and all pools.",
    requiredScope: "hosts:admin",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: { host: { type: "string" } },
      required: ["host"],
      additionalProperties: false,
    },
  },
  {
    name: "host.selftest",
    description: "Run an independent capability self-test against a host over its configured transport.",
    requiredScope: "hosts:exec",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { host: { type: "string" }, capability: { type: "string" } },
      required: ["host"],
      additionalProperties: false,
    },
  },
  {
    name: "host.configure",
    description:
      "Push remote configuration or repair command to a host via Cloudflare Tunnel, Tailscale relay, SSH relay, or Desktop Commander.",
    requiredScope: "hosts:admin",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        host: { type: "string" },
        transport_kind: {
          type: "string",
          enum: ["cloudflare_tunnel", "tailscale_relay", "ssh_relay", "desktop_commander"],
        },
        config_patch: { type: "object" },
        repair: { type: "boolean" },
      },
      required: ["host"],
      additionalProperties: false,
    },
  },
  {
    name: "host.telemetry.get",
    description: "Get the latest telemetry snapshot for a host (from external telemetry DB, never D1/R2).",
    requiredScope: "hosts:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { host: { type: "string" } },
      required: ["host"],
      additionalProperties: false,
    },
  },
  {
    name: "host.telemetry.history",
    description: "Get recent telemetry samples for a host.",
    requiredScope: "hosts:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { host: { type: "string" }, limit: { type: "number" } },
      required: ["host"],
      additionalProperties: false,
    },
  },
  {
    name: "host.telemetry.ingest",
    description: "Ingest a host telemetry snapshot into the configured external telemetry store.",
    requiredScope: "hosts:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: { host: { type: "string" }, snapshot: { type: "object" } },
      required: ["host", "snapshot"],
      additionalProperties: false,
    },
  },
  {
    name: "host.exec",
    description: "Execute a command on a direct host or pool with sticky session affinity and watch checks.",
    requiredScope: "hosts:exec",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        command: { type: "string" },
        cwd: { type: "string" },
        timeout_sec: { type: "number" },
      },
      required: ["command"],
      additionalProperties: false,
    },
  },
  {
    name: "host.commander.call",
    description: "Invoke any Desktop Commander MCP tool on a host or pool with sticky session affinity.",
    requiredScope: "hosts:exec",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        tool: { type: "string" },
        arguments: { type: "object" },
      },
      required: ["tool"],
      additionalProperties: false,
    },
  },
  {
    name: "host.commander.exec",
    description: "Run a process via Desktop Commander start_process on a host or pool.",
    requiredScope: "hosts:exec",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        command: { type: "string" },
        timeout_ms: { type: "number" },
        shell: { type: "string" },
      },
      required: ["command"],
      additionalProperties: false,
    },
  },
  {
    name: "host.commander.read_file",
    description: "Read a file via Desktop Commander read_file on a host or pool.",
    requiredScope: "hosts:exec",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        path: { type: "string" },
        offset: { type: "number" },
        length: { type: "number" },
      },
      required: ["path"],
      additionalProperties: false,
    },
  },
  {
    name: "host.commander.write_file",
    description: "Write a file via Desktop Commander write_file on a host or pool.",
    requiredScope: "hosts:exec",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        path: { type: "string" },
        content: { type: "string" },
        mode: { type: "string", enum: ["rewrite", "append"] },
      },
      required: ["path", "content"],
      additionalProperties: false,
    },
  },
  {
    name: "host.commander.list_dir",
    description: "List directory entries via Desktop Commander list_directory on a host or pool.",
    requiredScope: "hosts:exec",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        path: { type: "string" },
        depth: { type: "number" },
      },
      required: ["path"],
      additionalProperties: false,
    },
  },
  {
    name: "host.commander.process_list",
    description: "List running processes via Desktop Commander list_processes on a host or pool.",
    requiredScope: "hosts:exec",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { ...HOST_POOL_TARGET_PROPS },
      additionalProperties: false,
    },
  },
  {
    name: "host.commander.process_kill",
    description: "Terminate a process by PID via Desktop Commander kill_process on a host or pool.",
    requiredScope: "hosts:exec",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        pid: { type: "integer", minimum: 1 },
      },
      required: ["pid"],
      additionalProperties: false,
    },
  },
  {
    name: "host.local_mcp.servers",
    description:
      "List the local MCP servers configured on a host (for example the laptop's stdio servers). Needs that host awake; hosted tools work while it sleeps.",
    requiredScope: "hosts:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { ...HOST_POOL_TARGET_PROPS, timeout_sec: { type: "number" } },
      additionalProperties: false,
    },
  },
  {
    name: "host.local_mcp.search",
    description: "Search the tools of a host's local MCP servers by name or description. Needs that host awake.",
    requiredScope: "hosts:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { ...HOST_POOL_TARGET_PROPS, query: { type: "string" }, timeout_sec: { type: "number" } },
      required: ["query"],
      additionalProperties: false,
    },
  },
  {
    name: "host.local_mcp.call",
    description:
      "Call one tool on a host's local MCP server (server + tool + arguments). Runs on that host, so it must be awake; arguments are checked, never raw shell.",
    requiredScope: "hosts:exec",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        server: { type: "string", description: "Local MCP server/namespace name on the host." },
        tool: { type: "string", description: "Tool name on that server." },
        arguments: { type: "object" },
        timeout_sec: { type: "number" },
      },
      required: ["server", "tool"],
      additionalProperties: false,
    },
  },
  {
    name: "host.session.list",
    description: "List sticky host/pool sessions.",
    requiredScope: "hosts:read",
    mutating: false,
    inputSchema: { type: "object", properties: { limit: { type: "number" } }, additionalProperties: false },
  },
  {
    name: "host.session.history",
    description: "Inspect request and machine history for a sticky session_id.",
    requiredScope: "hosts:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { session_id: { type: "string" }, limit: { type: "number" } },
      required: ["session_id"],
      additionalProperties: false,
    },
  },
  {
    name: "host.session.close",
    description: "Close an active sticky host/pool session.",
    requiredScope: "hosts:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: { session_id: { type: "string" } },
      required: ["session_id"],
      additionalProperties: false,
    },
  },

  // ── pool.* ──────────────────────────────────────────────────────────────
  {
    name: "pool.list",
    description: "List all host pools and their members.",
    requiredScope: "pools:read",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "pool.get",
    description: "Get one host pool by pool_id.",
    requiredScope: "pools:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { pool_id: { type: "string" } },
      required: ["pool_id"],
      additionalProperties: false,
    },
  },
  {
    name: "pool.create",
    description: "Create a host pool with required, wanted, and excluded capabilities.",
    requiredScope: "pools:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        pool_id: { type: "string" },
        name: { type: "string" },
        description: { type: "string" },
        required_capabilities: { type: "array", items: { type: "string" } },
        wanted_capabilities: { type: "array", items: { type: "string" } },
        excluded_capabilities: { type: "array", items: { type: "string" } },
        auto_enroll: { type: "boolean" },
        max_session_age_sec: { type: "number" },
      },
      required: ["name"],
      additionalProperties: false,
    },
  },
  {
    name: "pool.update",
    description: "Update host pool name, description, enabled state, auto-enroll, session age, or capability filters.",
    requiredScope: "pools:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        pool_id: { type: "string" },
        name: { type: "string" },
        description: { type: "string" },
        enabled: { type: "boolean" },
        auto_enroll: { type: "boolean" },
        max_session_age_sec: { type: "number" },
        required_capabilities: { type: "array", items: { type: "string" } },
        wanted_capabilities: { type: "array", items: { type: "string" } },
        excluded_capabilities: { type: "array", items: { type: "string" } },
      },
      required: ["pool_id"],
      additionalProperties: false,
    },
  },
  {
    name: "pool.delete",
    description: "Delete a host pool by pool_id.",
    requiredScope: "pools:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: { pool_id: { type: "string" } },
      required: ["pool_id"],
      additionalProperties: false,
    },
  },
  {
    name: "pool.member.add",
    description: "Add or update a host member in a pool.",
    requiredScope: "pools:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        pool_id: { type: "string" },
        host_id: { type: "string" },
        drained: { type: "boolean" },
        weight: { type: "number" },
      },
      required: ["pool_id", "host_id"],
      additionalProperties: false,
    },
  },
  {
    name: "pool.member.remove",
    description: "Remove a host member from a pool.",
    requiredScope: "pools:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: { pool_id: { type: "string" }, host_id: { type: "string" } },
      required: ["pool_id", "host_id"],
      additionalProperties: false,
    },
  },
  {
    name: "pool.member.drain",
    description: "Drain or undrain an existing host member in a pool.",
    requiredScope: "pools:write",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        pool_id: { type: "string" },
        host_id: { type: "string" },
        drained: { type: "boolean" },
      },
      required: ["pool_id", "host_id"],
      additionalProperties: false,
    },
  },
  {
    name: "pool.select_preview",
    description: "Preview which host a pool would pick next using least-busy round-robin scoring.",
    requiredScope: "pools:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { pool_id: { type: "string" }, capability: { type: "string" } },
      required: ["pool_id"],
      additionalProperties: false,
    },
  },

  // ── agent.* ─────────────────────────────────────────────────────────────
  {
    name: "agent.models",
    description: "List available coding agent models on a host or pool.",
    requiredScope: "agents:read",
    mutating: false,
    inputSchema: { type: "object", properties: HOST_POOL_TARGET_PROPS, additionalProperties: false },
  },
  {
    name: "agent.run",
    description: "Launch a coding agent task on a host or pool, accepting model, prompt, directory, and session_id.",
    requiredScope: "agents:run",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        prompt: { type: "string" },
        model: { type: "string" },
        directory: { type: "string" },
        title: { type: "string" },
      },
      required: ["prompt"],
      additionalProperties: false,
    },
  },
  {
    name: "agent.session.list",
    description: "List coding agent sessions on a host or pool.",
    requiredScope: "agents:read",
    mutating: false,
    inputSchema: { type: "object", properties: HOST_POOL_TARGET_PROPS, additionalProperties: false },
  },
  {
    name: "agent.session.get",
    description: "Get a coding agent session by ID on a host or pool.",
    requiredScope: "agents:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { ...HOST_POOL_TARGET_PROPS, agent_session_id: { type: "string" } },
      required: ["agent_session_id"],
      additionalProperties: false,
    },
  },
  {
    name: "agent.session.messages",
    description: "List messages in a coding agent session on a host or pool.",
    requiredScope: "agents:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { ...HOST_POOL_TARGET_PROPS, agent_session_id: { type: "string" } },
      required: ["agent_session_id"],
      additionalProperties: false,
    },
  },
  {
    name: "agent.session.prompt",
    description: "Send a follow-up prompt to a coding agent session on a host or pool.",
    requiredScope: "agents:run",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        agent_session_id: { type: "string" },
        text: { type: "string" },
        model: { type: "string" },
      },
      required: ["agent_session_id", "text"],
      additionalProperties: false,
    },
  },
  {
    name: "agent.session.interrupt",
    description: "Interrupt a running coding agent session on a host or pool.",
    requiredScope: "agents:run",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        ...HOST_POOL_TARGET_PROPS,
        agent_session_id: { type: "string" },
        force: { type: "boolean" },
      },
      required: ["agent_session_id"],
      additionalProperties: false,
    },
  },

  // ── Fleet binary parity domains ─────────────────────────────────────────
  {
    name: "fleet.remote.list",
    description: "List fleet remote targets (backed by the multi-host registry).",
    requiredScope: "fleet:remote",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.remote.show",
    description: "Show one fleet remote target by host ID or hostname.",
    requiredScope: "fleet:remote",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { name: { type: "string" } },
      required: ["name"],
      additionalProperties: false,
    },
  },
  {
    name: "fleet.remote.stats",
    description: "Show summary stats across all registered fleet remotes.",
    requiredScope: "fleet:remote",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.remote.add",
    description: "Register or update a fleet remote host target.",
    requiredScope: "fleet:remote",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        name: { type: "string" },
        host_id: { type: "string" },
        hostname: { type: "string" },
        display_name: { type: "string" },
        transports: { type: "array" },
        capabilities: { type: ["array", "object"] },
        tags: { type: "array", items: { type: "string" } },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.remote.remove",
    description: "Remove a fleet remote host target by host ID or hostname.",
    requiredScope: "fleet:remote",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: { name: { type: "string" } },
      required: ["name"],
      additionalProperties: false,
    },
  },
  {
    name: "fleet.orgs.list",
    description: "List GitHub organizations visible to the configured Fleet GitHub App pool (with D1 cache fallback).",
    requiredScope: "fleet:orgs",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { cached_only: { type: "boolean" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.orgs.sync",
    description: "Query live GitHub App installations and personal orgs, refreshing the D1 orgs cache.",
    requiredScope: "fleet:orgs",
    mutating: true,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.deploy.registry",
    description: "Return known Cloudflare Worker deployable units and health endpoints.",
    requiredScope: "fleet:deploy",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.deploy.plan",
    description: "Compute affected deployable units from a list of changed file paths.",
    requiredScope: "fleet:deploy",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { paths: { type: "array", items: { type: "string" } } },
      required: ["paths"],
      additionalProperties: false,
    },
  },
  {
    name: "fleet.cert.algorithms",
    description: "List supported PKI/WebCrypto signature and key algorithms.",
    requiredScope: "fleet:cert",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.cert.profile",
    description: "Describe the fleet PKI certificate profile for a named role.",
    requiredScope: "fleet:cert",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { role: { type: "string", enum: ["root", "issuer", "leaf", "client", "host"] } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.cert.inventory",
    description:
      "List configured verify key IDs, SHA-256 fingerprints, signing key IDs, and host cert reference names (never secret values).",
    requiredScope: "fleet:cert",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.cert.explain",
    description:
      "Parse and inspect a PEM block, v1.ed25519 stamp_sig, base64url Ed25519 public key, or configured key_id.",
    requiredScope: "fleet:cert",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: {
        pem: { type: "string" },
        stamp_sig: { type: "string" },
        public_key_b64url: { type: "string" },
        key_id: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.cert.verify",
    description: "Verify a stamp provenance object or raw Ed25519 signature via WebCrypto.",
    requiredScope: "fleet:cert",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: {
        provenance: { type: "object" },
        message: { type: "string" },
        encoding: { type: "string", enum: ["utf-8", "base64url"] },
        signature_b64url: { type: "string" },
        public_key_b64url: { type: "string" },
        key_id: { type: "string" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.cert.doctor",
    description: "Run PKI configuration and live WebCrypto Ed25519 sign/verify health checks.",
    requiredScope: "fleet:cert",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.agent.kinds",
    description: "List supported fleet agent enrollment kinds.",
    requiredScope: "fleet:read",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.agent.doctor",
    description: "Check hosted fleet control-plane health (hosts, pools, telemetry backend, queue, bridge, shortlist).",
    requiredScope: "fleet:read",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.agent.next",
    description:
      "Resolve the next piece of work down the intake ladder (unread bridge commands -> shortlist -> queued tasks).",
    requiredScope: "fleet:read",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { queue: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.agent.shortlist.list",
    description: "List prioritized items on the hosted agent work shortlist.",
    requiredScope: "fleet:read",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.agent.shortlist.add",
    description: "Add or update an item on the hosted agent work shortlist.",
    requiredScope: "fleet:queue",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        id: { type: "string" },
        title: { type: "string" },
        repo: { type: "string" },
        issue_number: { type: "integer", minimum: 1 },
        task_id: { type: "integer", minimum: 1 },
        priority: { type: "integer" },
        notes: { type: "string" },
      },
      required: ["title"],
      additionalProperties: false,
    },
  },
  {
    name: "fleet.agent.shortlist.remove",
    description: "Remove an item from the hosted agent work shortlist by id.",
    requiredScope: "fleet:queue",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: { id: { type: "string" } },
      required: ["id"],
      additionalProperties: false,
    },
  },
  {
    name: "fleet.dispatch.status",
    description: "Check hosted dispatch service status and active host pool readiness.",
    requiredScope: "fleet:dispatch",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.dispatch.launch",
    description: "Launch a GitHub Actions workflow dispatch OR execute a build command on an eligible host/pool.",
    requiredScope: "fleet:dispatch",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        repo: { type: "string" },
        workflow_id: { type: "string" },
        ref: { type: "string" },
        inputs: { type: "object" },
        host: { type: "string" },
        pool: { type: "string" },
        session_id: { type: "string" },
        transport_kind: {
          type: "string",
          enum: ["cloudflare_tunnel", "tailscale_relay", "ssh_relay", "desktop_commander"],
        },
        command: { type: "string" },
        cwd: { type: "string" },
        env: { type: "object" },
      },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.dispatch.enqueue",
    description: "Enqueue work onto the hosted Fleet Queue via dispatch.",
    requiredScope: "fleet:dispatch",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        queue: { type: "string" },
        repo: { type: "string" },
        title: { type: "string" },
        body: { type: "string" },
        priority: { type: "integer" },
        dedupe_key: { type: "string" },
        platform: { type: "string" },
        payload: { type: "object" },
      },
      additionalProperties: true,
    },
  },
  {
    name: "fleet.dispatch_test.status",
    description: "Check dispatch-test runner pool readiness.",
    requiredScope: "fleet:dispatch",
    mutating: false,
    inputSchema: { type: "object", properties: {}, additionalProperties: false },
  },
  {
    name: "fleet.dispatch_test.scan",
    description: "Scan online build hosts, enabled pools, and active GitHub Actions runs for free CI capacity.",
    requiredScope: "fleet:dispatch",
    mutating: false,
    inputSchema: {
      type: "object",
      properties: { repo: { type: "string" }, workflow_id: { type: "string" } },
      additionalProperties: false,
    },
  },
  {
    name: "fleet.dispatch_test.submit",
    description: "Submit a typed dispatch-test CI run via an allowlisted test profile or workflow_id.",
    requiredScope: "fleet:dispatch",
    mutating: true,
    inputSchema: {
      type: "object",
      properties: {
        repo: { type: "string" },
        profile: { type: "string" },
        workflow_id: { type: "string" },
        ref: { type: "string" },
        inputs: { type: "object" },
      },
      required: ["repo"],
      additionalProperties: false,
    },
  },
  {
    name: "ai.rerank",
    description: "Rerank documents against a query through the AI router pool (free tier first, cost recorded).",
    requiredScope: "ai:run",
    mutating: true,
    inputSchema: { type: "object", properties: {"query": {"type": "string"}, "documents": {"type": "array", "items": {"type": "string"}}, "top_k": {"type": "number"}}, required: ["query", "documents"], additionalProperties: false },
  },
  {
    name: "ai.embed",
    description: "Embed text through the AI router. Default space matches stored Atlas vectors; other spaces are shadow/migration only.",
    requiredScope: "ai:run",
    mutating: true,
    inputSchema: { type: "object", properties: {"text": {"type": "string"}, "texts": {"type": "array", "items": {"type": "string"}}, "space": {"type": "string"}}, required: [], additionalProperties: false },
  },
  {
    name: "ai.decision",
    description: "Ask typed decision questions about a state through the AI router pool (Clef/OpenCode/Groq/Jev/OpenAI/Anthropic; Gemini disabled).",
    requiredScope: "ai:run",
    mutating: true,
    inputSchema: { type: "object", properties: {"state": {}, "questions": {"type": "object"}, "quality": {"type": "string", "enum": ["fast", "precision"]}}, required: ["state", "questions"], additionalProperties: false },
  },
  {
    name: "ai.batch_submit",
    description: "Submit a batch of rerank/embed/decision items to the AI router; retrieve results later by job id.",
    requiredScope: "ai:run",
    mutating: true,
    inputSchema: { type: "object", properties: {"items": {"type": "array", "items": {"type": "object"}}}, required: ["items"], additionalProperties: false },
  },
  {
    name: "ai.batch_retrieve",
    description: "Retrieve an AI router batch job and its results by job id.",
    requiredScope: "ai:read",
    mutating: false,
    inputSchema: { type: "object", properties: {"job_id": {"type": "string"}}, required: ["job_id"], additionalProperties: false },
  },
  {
    name: "ai.usage",
    description: "Show AI router usage today: per-provider spend, calls, cooldowns, free tiers.",
    requiredScope: "ai:read",
    mutating: false,
    inputSchema: { type: "object", properties: {}, required: [], additionalProperties: false },
  },
  {
    name: "ai.pool",
    description: "Show the AI router provider pool: enabled, favor ratio, mode, free tiers, caps.",
    requiredScope: "ai:read",
    mutating: false,
    inputSchema: { type: "object", properties: {}, required: [], additionalProperties: false },
  },
  {
    name: "ai.pool_set",
    description: "Change AI router pool entries (enabled/favor/mode per provider); changes notify the Live feed. Gemini stays disabled.",
    requiredScope: "ai:run",
    mutating: true,
    inputSchema: { type: "object", properties: {"changes": {"type": "object"}}, required: ["changes"], additionalProperties: false },
  },
  {
    name: "ai.providers",
    description: "Check every AI provider: keyed, health, free-tier allowance and rollover period.",
    requiredScope: "ai:read",
    mutating: false,
    inputSchema: { type: "object", properties: {}, required: [], additionalProperties: false },
  },
  {
    name: "ai.queries",
    description: "List recent recorded AI router queries with provider, cost, and redacted parameters.",
    requiredScope: "ai:read",
    mutating: false,
    inputSchema: { type: "object", properties: {"limit": {"type": "number"}}, required: [], additionalProperties: false },
  },
  {
    name: "ai.events",
    description: "List recent AI pool events: free-tier rollovers, pool changes, cooldowns.",
    requiredScope: "ai:read",
    mutating: false,
    inputSchema: { type: "object", properties: {"limit": {"type": "number"}}, required: [], additionalProperties: false },
  },
];

const EXTENDED_TOOL_MAP = new Map(EXTENDED_HOST_POOL_AGENT_TOOLS.map((t) => [t.name, t]));

export function getExtendedToolDef(name: string): ExtendedToolDef | undefined {
  return EXTENDED_TOOL_MAP.get(name);
}


// ── ai.* (#37170): proxy to the ai-router Worker via service binding ──
async function dispatchAiRouter(deps: AuthDeps, path: string, method: string, body?: unknown) {
  const router = (deps as AuthDeps & { aiRouter?: { fetch: typeof fetch }; aiRouterToken?: string }).aiRouter;
  const token = (deps as AuthDeps & { aiRouterToken?: string }).aiRouterToken;
  if (!router || !token) throw new FailClosed(503, "ai_router_not_configured", "AI router binding/token is not configured on fleet-hosted");
  const resp = await router.fetch(new Request(`https://ai-router.internal${path}`, {
    method,
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  }));
  const parsed = (await resp.json().catch(() => ({}))) as Record<string, unknown>;
  return { status: resp.status, body: { ok: resp.ok, ...parsed } };
}

export async function callExtendedHostPoolAgentTool(
  deps: AuthDeps,
  name: string,
  args: Record<string, unknown>,
  caller?: ParityCallerScope,
): Promise<{ status: number; body: Record<string, unknown> }> {
  const store = hostsStoreFrom(deps);
  const telemetry = telemetryStoreFrom(deps);

  switch (name) {
    case "ai.rerank": return dispatchAiRouter(deps, "/rerank", "POST", args);
    case "ai.embed": return dispatchAiRouter(deps, "/embed", "POST", args);
    case "ai.decision": return dispatchAiRouter(deps, "/decision", "POST", args);
    case "ai.batch_submit": return dispatchAiRouter(deps, "/batch/submit", "POST", args);
    case "ai.batch_retrieve": return dispatchAiRouter(deps, `/batch/${encodeURIComponent(String(args.job_id ?? ""))}/retrieve`, "POST", {});
    case "ai.usage": return dispatchAiRouter(deps, "/usage", "POST", {});
    case "ai.pool": return dispatchAiRouter(deps, "/pool", "GET");
    case "ai.pool_set": return dispatchAiRouter(deps, "/pool", "POST", (args.changes ?? {}) as Record<string, unknown>);
    case "ai.providers": return dispatchAiRouter(deps, "/providers", "GET");
    case "ai.queries": return dispatchAiRouter(deps, `/queries?limit=${Number(args.limit ?? 50) || 50}`, "GET");
    case "ai.events": return dispatchAiRouter(deps, `/events?limit=${Number(args.limit ?? 50) || 50}`, "GET");
    case "host.list": {
      const hosts = await store.listHosts();
      return { status: 200, body: { ok: true, telemetry_backend: telemetry.backend, hosts } };
    }
    case "host.get": {
      const host = await store.findHostByName(String(args.host ?? ""));
      if (!host) throw new FailClosed(404, "host_not_found", `host '${String(args.host)}' not found`);
      // Telemetry is decoration on the host record: an outage returns
      // the record with telemetry null, never a 502 (live 2027-01-01).
      let snapshot: Awaited<ReturnType<typeof telemetry.latest>> = null;
      let telemetryError: string | undefined;
      try {
        snapshot = await telemetry.latest(host.host_id);
      } catch (err) {
        telemetryError = err instanceof Error ? err.message : "telemetry_unavailable";
      }
      return {
        status: 200,
        body: {
          ok: true,
          host,
          telemetry: snapshot,
          telemetry_backend: telemetry.backend,
          ...(telemetryError ? { telemetry_error: telemetryError } : {}),
        },
      };
    }
    case "host.create":
    case "host.checkin": {
      const { client_secret: _strippedSecret, ...cleanArgs } = args;
      const res = await registerOrCheckinHost(store, cleanArgs as unknown as HostCheckinInput);
      return { status: res.created ? 201 : 200, body: { ok: true, ...res } };
    }
    case "host.update": {
      const host = await store.findHostByName(String(args.host ?? ""));
      if (!host) throw new FailClosed(404, "host_not_found", `host '${String(args.host)}' not found`);
      if (typeof args.enabled === "boolean") host.enabled = args.enabled;
      if (typeof args.display_name === "string") host.display_name = args.display_name;
      if (
        args.status === "online" ||
        args.status === "offline" ||
        args.status === "degraded" ||
        args.status === "draining"
      ) {
        host.status = args.status;
      }
      if (typeof args.disallow_extra_capabilities === "boolean") {
        host.disallow_extra_capabilities = args.disallow_extra_capabilities;
      }
      if (args.purposes && typeof args.purposes === "object" && !Array.isArray(args.purposes)) {
        for (const [k, v] of Object.entries(args.purposes as Record<string, unknown>)) {
          if ((HOST_PURPOSES as readonly string[]).includes(k) && typeof v === "boolean") {
            host.purposes[k as HostPurpose] = v;
          }
        }
      }
      if (args.capabilities && typeof args.capabilities === "object" && !Array.isArray(args.capabilities)) {
        Object.assign(host.capabilities, args.capabilities);
      }
      if (Array.isArray(args.transports)) host.transports = args.transports as typeof host.transports;
      if (Array.isArray(args.tags)) host.tags = args.tags.filter((t): t is string => typeof t === "string");
      host.updated_at = new Date().toISOString();
      await store.upsertHost(host);
      return { status: 200, body: { ok: true, host } };
    }
    case "host.purpose.set": {
      const host = await store.findHostByName(String(args.host ?? ""));
      if (!host) throw new FailClosed(404, "host_not_found", `host '${String(args.host)}' not found`);
      const purpose = String(args.purpose ?? "") as HostPurpose;
      if (!(HOST_PURPOSES as readonly string[]).includes(purpose)) {
        throw new FailClosed(400, "invalid_purpose", `unknown purpose '${purpose}'`);
      }
      host.purposes[purpose] = args.enabled === true;
      host.updated_at = new Date().toISOString();
      await store.upsertHost(host);
      return { status: 200, body: { ok: true, host } };
    }
    case "host.capability.set": {
      const host = await store.findHostByName(String(args.host ?? ""));
      if (!host) throw new FailClosed(404, "host_not_found", `host '${String(args.host)}' not found`);
      const cap = String(args.capability ?? "").trim();
      const prev = host.capabilities[cap] ?? { enabled: true, poolable: true, expected: false, present: true };
      host.capabilities[cap] = {
        ...prev,
        ...(typeof args.enabled === "boolean" ? { enabled: args.enabled } : {}),
        ...(typeof args.poolable === "boolean" ? { poolable: args.poolable } : {}),
        ...(typeof args.expected === "boolean" ? { expected: args.expected } : {}),
        ...(typeof args.present === "boolean" ? { present: args.present } : {}),
        ...(args.config && typeof args.config === "object" && !Array.isArray(args.config)
          ? { config: args.config as Record<string, unknown> }
          : {}),
      };
      host.updated_at = new Date().toISOString();
      await store.upsertHost(host);
      return { status: 200, body: { ok: true, host } };
    }
    case "host.transport.set": {
      const host = await applyHostTransportSet(store, String(args.host ?? ""), args);
      return { status: 200, body: { ok: true, host } };
    }
    case "host.delete": {
      const deleted = await store.deleteHost(String(args.host ?? ""));
      if (!deleted) throw new FailClosed(404, "host_not_found", `host '${String(args.host)}' not found`);
      return { status: 200, body: { ok: true, deleted: String(args.host) } };
    }
    case "host.selftest": {
      const res = await runCapabilitySelfTest(
        deps,
        String(args.host ?? ""),
        typeof args.capability === "string" ? args.capability : undefined,
      );
      if (!res) throw new FailClosed(404, "host_not_found", `host '${String(args.host)}' not found`);
      return { status: 200, body: { ok: true, host_id: res.host.host_id, results: res.results } };
    }
    case "host.configure": {
      return dispatchHostAction(deps, {
        host: String(args.host ?? ""),
        action: "configure",
        tool_name: "host.configure",
        transport_kind:
          typeof args.transport_kind === "string" ? (args.transport_kind as HostTransportKind) : undefined,
        payload: {
          endpoint_path: "/v1/configure",
          config_patch: args.config_patch ?? {},
          repair: args.repair === true,
        },
      });
    }
    case "host.telemetry.get": {
      const id = String(args.host ?? "");
      try {
        return {
          status: 200,
          body: { ok: true, host_id: id, telemetry_backend: telemetry.backend, telemetry: await telemetry.latest(id) },
        };
      } catch (err) {
        return {
          status: 503,
          body: {
            ok: false,
            error: "telemetry_unavailable",
            message: `Telemetry backend (${telemetry.backend}) could not be read: ${err instanceof Error ? err.message : "unknown error"}`,
            host_id: id,
            telemetry_backend: telemetry.backend,
          },
        };
      }
    }
    case "host.telemetry.history": {
      const id = String(args.host ?? "");
      const limit = typeof args.limit === "number" ? args.limit : 20;
      try {
        return {
          status: 200,
          body: {
            ok: true,
            host_id: id,
            telemetry_backend: telemetry.backend,
            samples: await telemetry.history(id, limit),
          },
        };
      } catch (err) {
        return {
          status: 503,
          body: {
            ok: false,
            error: "telemetry_unavailable",
            message: `Telemetry backend (${telemetry.backend}) could not be read: ${err instanceof Error ? err.message : "unknown error"}`,
            host_id: id,
            telemetry_backend: telemetry.backend,
          },
        };
      }
    }
    case "host.telemetry.ingest": {
      const id = String(args.host ?? "");
      const snap = (args.snapshot ?? {}) as Partial<HostTelemetrySnapshot>;
      await telemetry.ingest({
        ...snap,
        host_id: id,
        hostname: typeof snap.hostname === "string" ? snap.hostname : id,
        captured_at: typeof snap.captured_at === "string" ? snap.captured_at : new Date().toISOString(),
      });
      return { status: 200, body: { ok: true, host_id: id, telemetry_backend: telemetry.backend } };
    }
    case "host.exec":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "shell",
        purpose: "shell",
        action: "exec",
        tool_name: "host.exec",
        transport_kind:
          typeof args.transport_kind === "string" ? (args.transport_kind as HostTransportKind) : undefined,
        payload: { endpoint_path: "/v1/exec", command: args.command, cwd: args.cwd, timeout_sec: args.timeout_sec },
        watch:
          args.watched_pid !== undefined || args.watched_pname !== undefined
            ? { pid: args.watched_pid as number | undefined, pname: args.watched_pname as string | undefined }
            : undefined,
        max_session_age_sec: typeof args.max_session_age_sec === "number" ? args.max_session_age_sec : undefined,
        allow_new_host: args.allow_new_host === true,
        allow_new: args.allow_new === true,
        allow_stale_session: args.allow_stale_session === true,
        allow_invalidated_watch: args.allow_invalidated_watch === true,
      });
    case "host.commander.call":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "desktop_commander",
        purpose: "desktop_commander",
        tool_name: `host.commander.${String(args.tool ?? "call")}`,
        transport_kind: "desktop_commander",
        payload: { tool: args.tool, arguments: args.arguments ?? {} },
        watch:
          args.watched_pid !== undefined || args.watched_pname !== undefined
            ? { pid: args.watched_pid as number | undefined, pname: args.watched_pname as string | undefined }
            : undefined,
        max_session_age_sec: typeof args.max_session_age_sec === "number" ? args.max_session_age_sec : undefined,
        allow_new_host: args.allow_new_host === true,
        allow_new: args.allow_new === true,
        allow_stale_session: args.allow_stale_session === true,
        allow_invalidated_watch: args.allow_invalidated_watch === true,
      });
    case "host.commander.exec":
      return dispatchTypedCommander(deps, "exec", args);
    case "host.commander.read_file":
      return dispatchTypedCommander(deps, "read_file", args);
    case "host.commander.write_file":
      return dispatchTypedCommander(deps, "write_file", args);
    case "host.commander.list_dir":
      return dispatchTypedCommander(deps, "list_dir", args);
    case "host.commander.process_list":
      return dispatchTypedCommander(deps, "process_list", args);
    case "host.commander.process_kill":
      return dispatchTypedCommander(deps, "process_kill", args);
    case "host.local_mcp.servers":
      return dispatchLocalMcp(deps, args, "host.local_mcp.servers", localMcpServersCommand());
    case "host.local_mcp.search":
      return dispatchLocalMcp(deps, args, "host.local_mcp.search", localMcpSearchCommand(String(args.query ?? "")));
    case "host.local_mcp.call":
      return dispatchLocalMcp(
        deps,
        args,
        "host.local_mcp.call",
        localMcpCallCommand(String(args.server ?? ""), String(args.tool ?? ""), args.arguments),
      );
    case "host.session.list":
      return {
        status: 200,
        body: { ok: true, sessions: await store.listSessions(typeof args.limit === "number" ? args.limit : 50) },
      };
    case "host.session.history": {
      const sid = String(args.session_id ?? "");
      const session = await store.getSession(sid);
      if (!session) throw new FailClosed(404, "session_not_found", `session '${sid}' not found`);
      return {
        status: 200,
        body: {
          ok: true,
          session,
          events: await store.listSessionEvents(sid, typeof args.limit === "number" ? args.limit : 100),
        },
      };
    }
    case "host.session.close": {
      const sid = String(args.session_id ?? "");
      const session = await store.getSession(sid);
      if (!session) throw new FailClosed(404, "session_not_found", `session '${sid}' not found`);
      session.status = "closed";
      session.last_used_at = new Date().toISOString();
      await store.upsertSession(session);
      return { status: 200, body: { ok: true, session } };
    }

    // ── Pools ──────────────────────────────────────────────────────────────
    case "pool.list":
      return { status: 200, body: { ok: true, pools: await store.listPools() } };
    case "pool.get": {
      const pool = await store.getPool(String(args.pool_id ?? ""));
      if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${String(args.pool_id)}' not found`);
      return { status: 200, body: { ok: true, pool } };
    }
    case "pool.create": {
      const nowIso = new Date().toISOString();
      const rawName = String(args.name ?? args.pool_id ?? "").trim();
      const poolId = sanitizeSlug(String(args.pool_id ?? rawName), "pool");
      const pool: HostPool = {
        pool_id: poolId,
        name: rawName || poolId,
        description: typeof args.description === "string" ? args.description : "",
        enabled: true,
        required_capabilities: Array.isArray(args.required_capabilities)
          ? (args.required_capabilities as string[])
          : [],
        wanted_capabilities: Array.isArray(args.wanted_capabilities) ? (args.wanted_capabilities as string[]) : [],
        excluded_capabilities: Array.isArray(args.excluded_capabilities)
          ? (args.excluded_capabilities as string[])
          : [],
        selection_strategy: "least_busy_rr",
        auto_enroll: args.auto_enroll === true,
        max_session_age_sec:
          typeof args.max_session_age_sec === "number" ? args.max_session_age_sec : DEFAULT_MAX_SESSION_AGE_SEC,
        members: [],
        created_at: nowIso,
        updated_at: nowIso,
      };
      await store.upsertPool(pool);
      return { status: 201, body: { ok: true, pool } };
    }
    case "pool.update": {
      const pool = await applyPoolUpdate(store, String(args.pool_id ?? ""), args);
      return { status: 200, body: { ok: true, pool } };
    }
    case "pool.delete": {
      const deleted = await store.deletePool(String(args.pool_id ?? ""));
      if (!deleted) throw new FailClosed(404, "pool_not_found", `pool '${String(args.pool_id)}' not found`);
      return { status: 200, body: { ok: true, deleted: String(args.pool_id) } };
    }
    case "pool.member.add": {
      const pool = await store.getPool(String(args.pool_id ?? ""));
      if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${String(args.pool_id)}' not found`);
      const hostId = String(args.host_id ?? "");
      const existing = pool.members.find((m) => m.host_id === hostId);
      if (existing) {
        if (typeof args.drained === "boolean") existing.drained = args.drained;
        if (typeof args.weight === "number") existing.weight = args.weight;
      } else {
        pool.members.push({
          host_id: hostId,
          drained: args.drained === true,
          weight: typeof args.weight === "number" ? args.weight : 1,
          auto_enrolled: false,
          added_at: new Date().toISOString(),
        });
      }
      pool.updated_at = new Date().toISOString();
      await store.upsertPool(pool);
      return { status: 200, body: { ok: true, pool } };
    }
    case "pool.member.remove": {
      const pool = await store.getPool(String(args.pool_id ?? ""));
      if (!pool) throw new FailClosed(404, "pool_not_found", `pool '${String(args.pool_id)}' not found`);
      pool.members = pool.members.filter((m) => m.host_id !== String(args.host_id ?? ""));
      pool.updated_at = new Date().toISOString();
      await store.upsertPool(pool);
      return { status: 200, body: { ok: true, pool } };
    }
    case "pool.member.drain": {
      const pool = await applyPoolMemberDrain(
        store,
        String(args.pool_id ?? ""),
        String(args.host_id ?? ""),
        args.drained !== false,
      );
      return { status: 200, body: { ok: true, pool } };
    }
    case "pool.select_preview": {
      const sel = await selectHostFromPool(store, telemetry, String(args.pool_id ?? ""), {
        capability: typeof args.capability === "string" ? args.capability : undefined,
        advanceCursor: false,
      });
      if (!sel.ok) return { status: sel.status, body: { ...sel } };
      return {
        status: 200,
        body: {
          ok: true,
          selected_host_id: sel.host.host_id,
          score: sel.score,
          rr_cursor: sel.rr_cursor,
          strategy: sel.strategy,
          candidates: sel.candidates,
        },
      };
    }

    // ── Agents ─────────────────────────────────────────────────────────────
    case "agent.models":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.models",
        payload: { endpoint_path: "/v1/agent/models" },
      });
    case "agent.run":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.run",
        payload: {
          endpoint_path: "/v1/agent/run",
          prompt: args.prompt,
          model: args.model,
          directory: args.directory,
          title: args.title,
        },
        watch:
          args.watched_pid !== undefined || args.watched_pname !== undefined
            ? { pid: args.watched_pid as number | undefined, pname: args.watched_pname as string | undefined }
            : undefined,
        allow_new_host: args.allow_new_host === true,
        allow_new: args.allow_new === true,
        allow_stale_session: args.allow_stale_session === true,
        allow_invalidated_watch: args.allow_invalidated_watch === true,
      });
    case "agent.session.list":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.list",
        payload: { endpoint_path: "/v1/agent/sessions" },
      });
    case "agent.session.get":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.get",
        payload: { endpoint_path: `/v1/agent/sessions/${encodeURIComponent(String(args.agent_session_id ?? ""))}` },
      });
    case "agent.session.messages":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.messages",
        payload: {
          endpoint_path: `/v1/agent/sessions/${encodeURIComponent(String(args.agent_session_id ?? ""))}/messages`,
        },
      });
    case "agent.session.prompt":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.prompt",
        payload: {
          endpoint_path: `/v1/agent/sessions/${encodeURIComponent(String(args.agent_session_id ?? ""))}/prompt`,
          text: args.text,
          model: args.model,
        },
      });
    case "agent.session.interrupt":
      return dispatchHostAction(deps, {
        host: typeof args.host === "string" ? args.host : undefined,
        pool: typeof args.pool === "string" ? args.pool : undefined,
        session_id: typeof args.session_id === "string" ? args.session_id : undefined,
        capability: "opencode",
        purpose: "opencode",
        tool_name: "agent.session.interrupt",
        payload: {
          endpoint_path: `/v1/agent/sessions/${encodeURIComponent(String(args.agent_session_id ?? ""))}/interrupt`,
          force: args.force === true,
        },
      });

    // ── Fleet binary parity domains ────────────────────────────────────────
    case "fleet.remote.list":
      return { status: 200, body: await listFleetRemotes(deps) };
    case "fleet.remote.show":
      return { status: 200, body: await showFleetRemote(deps, args.name) };
    case "fleet.remote.stats":
      return { status: 200, body: await getFleetRemoteStats(deps) };
    case "fleet.remote.add":
      return addFleetRemote(deps, args);
    case "fleet.remote.remove":
      return { status: 200, body: await removeFleetRemote(deps, args.name) };
    case "fleet.orgs.list":
      return { status: 200, body: await listFleetOrgs(deps, { cachedOnly: args.cached_only === true }) };
    case "fleet.orgs.sync":
      return { status: 200, body: await syncFleetOrgs(deps) };
    case "fleet.deploy.registry":
      return { status: 200, body: getDeployRegistry() };
    case "fleet.deploy.plan":
      return { status: 200, body: computeDeployPlan(args.paths) };
    case "fleet.cert.algorithms":
      return { status: 200, body: getCertAlgorithms() };
    case "fleet.cert.profile":
      return { status: 200, body: getCertProfile(args.role) };
    case "fleet.cert.inventory":
      return { status: 200, body: await getCertInventory(deps) };
    case "fleet.cert.explain":
      return { status: 200, body: await explainCertInput(deps, args) };
    case "fleet.cert.verify":
      return { status: 200, body: await verifyCertSignature(deps, args) };
    case "fleet.cert.doctor":
      return { status: 200, body: await runCertDoctor(deps) };
    case "fleet.agent.kinds":
      return { status: 200, body: getAgentKinds() };
    case "fleet.agent.doctor":
      return { status: 200, body: await runAgentDoctor(deps) };
    case "fleet.agent.next":
      return {
        status: 200,
        body: await getAgentNext(
          deps,
          typeof args.queue === "string" && args.queue.trim() ? { queue: args.queue.trim() } : {},
        ),
      };
    case "fleet.agent.shortlist.list":
      return { status: 200, body: await listAgentShortlist(deps) };
    case "fleet.agent.shortlist.add":
      return {
        status: 201,
        body: await addAgentShortlist(deps, args, caller?.agentId ?? "mcp", caller),
      };
    case "fleet.agent.shortlist.remove":
      return { status: 200, body: await removeAgentShortlist(deps, args.id) };
    case "fleet.dispatch.status":
    case "fleet.dispatch_test.status":
      return { status: 200, body: await getDispatchStatus(deps) };
    case "fleet.dispatch.launch":
      return launchDispatch(deps, args, caller);
    case "fleet.dispatch.enqueue":
      return {
        status: 200,
        body: await enqueueDispatch(deps, args, caller?.bindingId ?? "00000000000000000000000000000000", caller),
      };
    case "fleet.dispatch_test.scan":
      return {
        status: 200,
        body: await scanDispatchTest(
          deps,
          {
            ...(typeof args.repo === "string" && args.repo.trim() ? { repo: args.repo.trim() } : {}),
            ...(typeof args.workflow_id === "string" && args.workflow_id.trim()
              ? { workflow_id: args.workflow_id.trim() }
              : {}),
          },
          caller,
        ),
      };
    case "fleet.dispatch_test.submit":
      return { status: 200, body: await submitDispatchTest(deps, args, caller) };
    default:
      throw new FailClosed(404, "unknown_tool", `unknown extended tool '${name}'`);
  }
}
