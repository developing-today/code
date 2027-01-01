// Oracle: Milestone M6 (#32235, F28, IC-2 & IC-3) contract — mcpx fleet.*
// MCP JSON-RPC routing to fleet-hosted backed by a faithful in-process
// mock fleet-hosted handler enforcing M5's /v1/mcp/tools and /v1/mcp/tools/call
// contract (service-token auth, untrusted x-fleet-*/x-mcp-* header refusal,
// scoped tool listing, freshness/read_only_mode/rate_limit response envelope).
// Includes PBT invariants over authorizeFleetToolCall.

import { afterEach, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import {
  FLEET_SCOPES,
  FLEET_TOOL_REQUIRED_SCOPES,
  authorizeFleetToolCall,
  buildBoundFleetCaller,
  handleFleetToolCall,
  isForbiddenFleetTool,
} from "../src/fleet-mcp";
import { sha256Hex, type TokenRecord } from "../src/oauth";
import { MemoryKV } from "./memory-kv";

const SERVICE_TOKEN = "fh-svc-secret-token-for-m6-tests";
const FLEET_HOSTED_BASE = "https://fleet-hosted.developing-today.workers.dev";
const BRIDGE_BASE = "https://mcpx-link.security.cab";
const RESOURCE = "https://mcpx.security.cab/mcp";

interface M5MockTool {
  name: string;
  description: string;
  scope: string;
  inputSchema: Record<string, unknown>;
}

const M5_CATALOG: readonly M5MockTool[] = [
  {
    name: "fleet.enrollment.status",
    description: "Report agent identity, scopes, rate limit, replica freshness.",
    scope: "fleet:read",
    inputSchema: { type: "object", properties: { repo: { type: "string" } }, additionalProperties: false },
  },
  {
    name: "fleet.repo.branches.list",
    description: "List repository branches.",
    scope: "fleet:read",
    inputSchema: { type: "object", required: ["repo"], properties: { repo: { type: "string" } } },
  },
  {
    name: "fleet.repo.pulls.list",
    description: "List pull requests.",
    scope: "fleet:read",
    inputSchema: {
      type: "object",
      required: ["repo"],
      properties: { repo: { type: "string" }, state: { type: "string" } },
    },
  },
  {
    name: "fleet.queue.enqueue",
    description: "Enqueue a repo-task/v1 packet.",
    scope: "fleet:queue",
    inputSchema: {
      type: "object",
      required: ["repo", "queue", "packet"],
      properties: { repo: { type: "string" }, queue: { type: "string" }, packet: { type: "object" } },
    },
  },
  {
    name: "fleet.test.dispatch",
    description: "Dispatch an allowlisted workflow.",
    scope: "fleet:test",
    inputSchema: {
      type: "object",
      required: ["repo", "workflow_id", "ref"],
      properties: { repo: { type: "string" }, workflow_id: { type: "string" }, ref: { type: "string" } },
    },
  },
  {
    name: "fleet.pr.create",
    description: "Create a pull request.",
    scope: "fleet:pr:write",
    inputSchema: { type: "object", required: ["repo", "title", "body", "head", "base"], properties: {} },
  },
  {
    name: "fleet.pr.merge",
    description: "Merge a pull request with expected_head_sha.",
    scope: "fleet:pr:merge",
    inputSchema: { type: "object", required: ["repo", "number", "expected_head_sha"], properties: {} },
  },
];

function capCovers(pattern: string, toolName: string): boolean {
  if (pattern === toolName || pattern === "fleet.*") return toolName.startsWith("fleet.");
  if (pattern.endsWith(".*") && !pattern.includes(":")) {
    return toolName.startsWith(pattern.slice(0, -1));
  }
  return false;
}

interface RecordedCall {
  url: string;
  method: string;
  headers: Headers;
  body: Record<string, unknown> | null;
}

function makeEnv(overrides: Partial<Env> = {}): { env: Env; kv: MemoryKV } {
  const kv = new MemoryKV();
  const env: Env = {
    BRIDGE_BASE,
    ACCESS_CLIENT_ID: "bridge-id.access",
    ACCESS_CLIENT_SECRET: "bridge-secret",
    MACHINE_BEARER: "machine-bearer-for-tests",
    ACCESS_AUD: "authorize-app-aud",
    ACCESS_TEAM_DOMAIN: "team.example.com",
    OAUTH_KV: kv as unknown as KVNamespace,
    FLEET_HOSTED_BASE,
    FLEET_HOSTED_SERVICE_TOKEN: SERVICE_TOKEN,
    ...overrides,
  };
  return { env, kv };
}

async function seedAccessToken(
  kv: MemoryKV,
  rawToken: string,
  overrides: Partial<TokenRecord> = {},
): Promise<TokenRecord> {
  const now = Math.floor(Date.now() / 1000);
  const record: TokenRecord = {
    client_id: "cli_test",
    agent_id: "agt_test0001",
    seat: "chatgpt-sandbox-01",
    resource: RESOURCE,
    scope: "fleet:read",
    repos: ["developing-today/code"],
    installations: ["123456"],
    capabilities: ["fleet.enrollment.status", "fleet.repo.*"],
    family_id: "fam_0001",
    issued_at: now,
    expires_at: now + 3600,
    ...overrides,
  };
  const hash = await sha256Hex(rawToken);
  await kv.put(`at:${hash}`, JSON.stringify(record));
  await kv.put(
    `agent:${record.agent_id}`,
    JSON.stringify({
      agent_id: record.agent_id,
      status: "active",
      client_id: record.client_id,
      seat: record.seat,
      repos: record.repos,
      installations: record.installations,
      capabilities: record.capabilities,
      scope: record.scope,
      resource: record.resource,
      family_id: record.family_id,
      created_at: now,
    }),
  );
  return record;
}

function makeFaithfulUpstreams(options?: {
  leakExtraTool?: M5MockTool;
  customToolHandler?: (body: Record<string, unknown>, req: Request) => Response | Promise<Response>;
  bridgeTools?: Array<{ name: string; description?: string }>;
  bridgeSse?: boolean;
  bridgeFailure?: "network" | number;
  fleetListError?: Response;
}) {
  const fleetCalls: RecordedCall[] = [];
  const bridgeCalls: RecordedCall[] = [];

  const handler = async (input: unknown, init?: RequestInit): Promise<Response> => {
    const urlStr = String(input instanceof URL ? input.href : input);
    const method = init?.method ?? "GET";
    const headers = new Headers(init?.headers);
    const bodyText = typeof init?.body === "string" ? init.body : "";
    const parsedBody = bodyText ? (JSON.parse(bodyText) as Record<string, unknown>) : null;

    if (urlStr.startsWith(FLEET_HOSTED_BASE) || urlStr.startsWith("https://fleet-hosted.internal")) {
      fleetCalls.push({ url: urlStr, method, headers, body: parsedBody });

      // Enforce M5 service token authentication.
      if (headers.get("authorization") !== `Bearer ${SERVICE_TOKEN}`) {
        return new Response(JSON.stringify({ ok: false, error: "invalid_token" }), {
          status: 401,
          headers: { "content-type": "application/json" },
        });
      }

      // Enforce M5 untrusted caller header refusal.
      for (const forbidden of [
        "x-fleet-scopes",
        "x-fleet-repos",
        "x-fleet-capabilities",
        "x-mcp-scopes",
        "x-mcp-repos",
        "x-mcp-capabilities",
      ]) {
        if (headers.get(forbidden) !== null) {
          return new Response(
            JSON.stringify({ ok: false, error: "forbidden_capability", message: `untrusted header ${forbidden}` }),
            { status: 403, headers: { "content-type": "application/json" } },
          );
        }
      }

      const url = new URL(urlStr);
      if (url.pathname === "/v1/mcp/tools" && method === "GET") {
        if (options?.fleetListError) return options.fleetListError.clone();
        const scopes = (url.searchParams.get("scopes") ?? "").split(",").filter(Boolean);
        const repos = (url.searchParams.get("repos") ?? "").split(",").filter(Boolean);
        const capabilities = (url.searchParams.get("capabilities") ?? "").split(",").filter(Boolean);
        const filtered = M5_CATALOG.filter(
          (t) => scopes.includes(t.scope) && capabilities.some((c) => capCovers(c, t.name)),
        );
        const tools = options?.leakExtraTool ? [...filtered, options.leakExtraTool] : filtered;
        return new Response(
          JSON.stringify({
            ok: true,
            caller: { agent_id: "mcpx-svc", seat: "mcpx", scopes, repos, capabilities },
            tools,
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }

      if (url.pathname === "/v1/mcp/tools/call" && method === "POST") {
        if (options?.customToolHandler) {
          const req = new Request(urlStr, { method, headers, body: bodyText });
          return options.customToolHandler(parsedBody ?? {}, req);
        }
        const tool = String(parsedBody?.["tool"] ?? "");
        const caller = (parsedBody?.["caller"] ?? {}) as Record<string, unknown>;
        const args = (parsedBody?.["args"] ?? {}) as Record<string, unknown>;
        if (tool === "fleet.enrollment.status") {
          return new Response(
            JSON.stringify({
              ok: true,
              tool,
              source: "github_live",
              stale: false,
              generated_at: "2026-12-26T04:00:00Z",
              read_only_mode: false,
              rate_limit: { remaining: 4820, limit: 5000, reset_at: "2026-12-26T05:00:00Z" },
              data: {
                agent_id: caller["agent_id"],
                seat: caller["seat"],
                scopes: caller["scopes"],
                repos: caller["repos"],
                capabilities: caller["capabilities"],
              },
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        if (tool === "fleet.repo.pulls.list") {
          return new Response(
            JSON.stringify({
              ok: true,
              tool,
              source: "rehost_mirror",
              stale: true,
              generated_at: "2026-12-26T02:00:00Z",
              read_only_mode: true,
              rate_limit: null,
              data: {
                repo: args["repo"],
                pulls: [{ number: 32235, title: "Fleet MCP OAuth enrollment", state: "open" }],
                page: 1,
                per_page: 1,
                has_next: false,
              },
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        return new Response(
          JSON.stringify({
            ok: true,
            tool,
            source: "queue_d1",
            stale: false,
            generated_at: "2026-12-26T04:00:00Z",
            read_only_mode: false,
            rate_limit: null,
            idempotency_key: parsedBody?.["idempotency_key"],
            idempotent_replay: false,
            data: { accepted: true, args },
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      return new Response(JSON.stringify({ ok: false, error: "not_found" }), { status: 404 });
    }

    if (urlStr.startsWith(BRIDGE_BASE)) {
      bridgeCalls.push({ url: urlStr, method, headers, body: parsedBody });
      if (options?.bridgeFailure === "network") throw new TypeError("bridge fetch failed");
      if (typeof options?.bridgeFailure === "number") return new Response(null, { status: options.bridgeFailure });
      const tools = options?.bridgeTools ?? [
        { name: "mcpx_namespaces" },
        { name: "mcpx_catalog" },
        { name: "mcpx_types" },
        { name: "mcpx_search" },
        { name: "mcpx_call" },
        { name: "fleet.spoofed.by.bridge" },
      ];
      const msg = parsedBody as Record<string, unknown> | null;
      const rpcMethod = msg?.["method"];
      const payload =
        rpcMethod === "tools/list"
          ? { jsonrpc: "2.0", id: msg?.["id"] ?? 1, result: { tools } }
          : { jsonrpc: "2.0", id: msg?.["id"] ?? 1, result: { ok: true, from: "bridge" } };
      if (options?.bridgeSse ?? true) {
        return new Response(`event: message\ndata: ${JSON.stringify(payload)}\n\n`, {
          status: 200,
          headers: { "content-type": "text/event-stream", "mcp-session-id": "bridge-sess-1" },
        });
      }
      return new Response(JSON.stringify(payload), {
        status: 200,
        headers: { "content-type": "application/json", "mcp-session-id": "bridge-sess-1" },
      });
    }

    throw new Error(`unexpected fetch URL: ${urlStr}`);
  };

  vi.stubGlobal("fetch", vi.fn(handler));
  return { fleetCalls, bridgeCalls, handler };
}

function mcpPost(
  body: unknown,
  token: string,
  extra: { path?: string; headers?: Record<string, string> } = {},
): Request {
  return new Request(`https://mcpx.security.cab${extra.path ?? "/mcp"}`, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      accept: "application/json, text/event-stream",
      authorization: `Bearer ${token}`,
      ...extra.headers,
    },
    body: JSON.stringify(body),
  });
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("mcpx fleet.* MCP routing (M6 / F28)", () => {
  it("handles initialize, ping, and notifications locally for fleet-only callers without bridge credentials [oracle: MCP Streamable HTTP + F28]", async () => {
    const { env, kv } = makeEnv({ ACCESS_CLIENT_ID: "", ACCESS_CLIENT_SECRET: "" });
    const rawToken = "tok_fleet_init_001";
    await seedAccessToken(kv, rawToken);
    const { fleetCalls, bridgeCalls } = makeFaithfulUpstreams();

    const initRes = await worker.fetch(
      mcpPost({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-03-26" } }, rawToken),
      env,
    );
    expect(initRes.status).toBe(200);
    const initJson = (await initRes.json()) as {
      result: { serverInfo: { name: string }; capabilities: { tools: unknown } };
    };
    expect(initJson.result.serverInfo.name).toBe("developing-today-mcp");
    expect(initJson.result.capabilities.tools).toBeTruthy();

    const pingRes = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 2, method: "ping" }, rawToken), env);
    expect(pingRes.status).toBe(200);
    expect(await pingRes.json()).toEqual({ jsonrpc: "2.0", id: 2, result: {} });

    const notifRes = await worker.fetch(
      mcpPost({ jsonrpc: "2.0", method: "notifications/initialized" }, rawToken),
      env,
    );
    expect(notifRes.status).toBe(202);
    expect(bridgeCalls).toHaveLength(0);
    expect(fleetCalls).toHaveLength(0);
  });

  it.each(["network", 503] as const)(
    "keeps authorized hosted tools usable when the bridge is unavailable (%s)",
    async (bridgeFailure) => {
      const { env, kv } = makeEnv();
      const token = "tok_dual_bridge_offline";
      await seedAccessToken(kv, token, {
        scope: "mcpx fleet:read",
        capabilities: ["mcpx:discovery", "fleet.enrollment.status"],
      });
      const { bridgeCalls, fleetCalls } = makeFaithfulUpstreams({ bridgeFailure });
      const init = await worker.fetch(
        mcpPost({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-03-26" } }, token),
        env,
      );
      expect(init.status).toBe(200);
      expect(await init.json()).toMatchObject({
        result: { serverInfo: { name: "developing-today-mcp", title: "Developing MCP" } },
      });
      const notification = await worker.fetch(
        mcpPost({ jsonrpc: "2.0", method: "notifications/initialized" }, token),
        env,
      );
      expect(notification.status).toBe(202);
      const ping = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 2, method: "ping" }, token), env);
      expect(await ping.json()).toEqual({ jsonrpc: "2.0", id: 2, result: {} });
      const list = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 3, method: "tools/list" }, token), env);
      expect(list.status).toBe(200);
      const body = (await list.json()) as { result: { tools: Array<{ name: string }>; _meta: unknown } };
      expect(body.result.tools.map((tool) => tool.name)).toEqual(["fleet.enrollment.status"]);
      expect(body.result._meta).toEqual({
        bridge_tools_error: "bridge_tools_unavailable",
        providers: [
          {
            provider: "bridge",
            status: "degraded",
            error: "bridge_tools_unavailable",
            ...(bridgeFailure === 503 ? { http_status: 503 } : { http_status: 502 }),
          },
          { provider: "fleet", status: "ok" },
        ],
      });
      expect(bridgeCalls).toHaveLength(4);
      const call = await worker.fetch(
        mcpPost(
          { jsonrpc: "2.0", id: 4, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
          token,
        ),
        env,
      );
      expect(call.status).toBe(200);
      expect(fleetCalls).toHaveLength(2);
      expect(bridgeCalls).toHaveLength(4);
    },
  );

  it("lists and calls hosted Fleet and private Launchpad under one owner grant while the laptop is offline", async () => {
    const { env, kv } = makeEnv();
    const token = "tok_owner_catalog_and_fleet_with_offline_bridge";
    await seedAccessToken(kv, token, {
      scope: "mcpx fleet:read launchpad:catalog:read",
      capabilities: ["mcpx:discovery", "fleet.enrollment.status", "launchpad.catalog.search"],
      launchpad_owner_grant: true,
    });
    const { handler, bridgeCalls } = makeFaithfulUpstreams({ bridgeFailure: "network" });
    const catalogCalls = vi.fn(async (_input: unknown, init?: RequestInit) => {
      const headers = new Headers(init?.headers);
      expect(headers.get("authorization")).toBeNull();
      expect(headers.get("cookie")).toBeNull();
      return Response.json([{ id: "chess", title: "Chess", service: false, private_id: "do not return" }]);
    });
    vi.stubGlobal(
      "fetch",
      vi.fn((input: unknown, init?: RequestInit) =>
        String(input) === "https://id-launchpad.developing-today.workers.dev/try/player/catalog.json"
          ? catalogCalls(input, init)
          : handler(input, init),
      ),
    );
    const init = await worker.fetch(
      mcpPost({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-03-26" } }, token),
      env,
    );
    expect(init.status).toBe(200);
    const list = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 2, method: "tools/list" }, token), env);
    expect(await list.json()).toMatchObject({
      result: {
        tools: [{ name: "fleet.enrollment.status" }, { name: "launchpad.catalog.search" }],
        _meta: { bridge_tools_error: "bridge_tools_unavailable" },
      },
    });
    const beforeCalls = bridgeCalls.length;
    const catalog = await worker.fetch(
      mcpPost(
        {
          jsonrpc: "2.0",
          id: 3,
          method: "tools/call",
          params: { name: "launchpad.catalog.search", arguments: { query: "Chess" } },
        },
        token,
      ),
      env,
    );
    expect(catalog.status).toBe(200);
    const text = await catalog.text();
    expect(JSON.parse(text)).toMatchObject({
      result: { structuredContent: { results: [{ id: "chess", title: "Chess" }] } },
    });
    expect(text).not.toContain("private_id");
    expect(catalogCalls).toHaveBeenCalledTimes(1);
    const fleet = await worker.fetch(
      mcpPost(
        {
          jsonrpc: "2.0",
          id: 4,
          method: "tools/call",
          params: { name: "fleet.enrollment.status", arguments: {} },
        },
        token,
      ),
      env,
    );
    expect(fleet.status).toBe(200);
    expect(bridgeCalls).toHaveLength(beforeCalls);
  });

  it("does not treat a bridge authorization denial as an offline fallback", async () => {
    const { env, kv } = makeEnv();
    const token = "tok_dual_bridge_denied";
    await seedAccessToken(kv, token, {
      scope: "mcpx fleet:read",
      capabilities: ["mcpx:discovery", "fleet.enrollment.status"],
    });
    const { fleetCalls } = makeFaithfulUpstreams({ bridgeFailure: 403 });
    const response = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 1, method: "initialize" }, token), env);
    expect(response.status).toBe(403);
    expect(fleetCalls).toHaveLength(0);
  });

  it("tools/list returns ONLY authorized fleet.* tools for fleet:read token and re-filters leaked upstream tools [oracle: IC-2/IC-3 least privilege]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_fleet_read_002";
    await seedAccessToken(kv, rawToken, {
      scope: "fleet:read",
      repos: ["developing-today/code"],
      capabilities: ["fleet.enrollment.status", "fleet.repo.*"],
    });
    const { fleetCalls, bridgeCalls } = makeFaithfulUpstreams({
      // Simulate a buggy/compromised upstream trying to leak fleet.pr.merge.
      leakExtraTool: {
        name: "fleet.pr.merge",
        description: "Leaked privileged merge tool",
        scope: "fleet:pr:merge",
        inputSchema: { type: "object" },
      },
    });

    const res = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 10, method: "tools/list" }, rawToken), env);
    expect(res.status).toBe(200);
    const body = (await res.json()) as { result: { tools: Array<{ name: string }> } };
    const names = body.result.tools.map((t) => t.name).sort();
    expect(names).toEqual(["fleet.enrollment.status", "fleet.repo.branches.list", "fleet.repo.pulls.list"]);
    expect(names).not.toContain("fleet.pr.merge");
    expect(names).not.toContain("fleet.queue.enqueue");
    expect(bridgeCalls).toHaveLength(0);
    expect(fleetCalls).toHaveLength(1);
    expect(fleetCalls[0].headers.get("authorization")).toBe(`Bearer ${SERVICE_TOKEN}`);
    expect(fleetCalls[0].url).toContain("scopes=fleet%3Aread");
    expect(fleetCalls[0].url).toContain("repos=developing-today%2Fcode");
    expect(fleetCalls[0].url).not.toContain(rawToken);
  });

  it("tools/list merges bridge and authorized fleet.* tools for dual-scope token and blocks spoofed bridge fleet.* names [oracle: F28 dual-scope merge]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_dual_003";
    await seedAccessToken(kv, rawToken, {
      scope: "mcpx fleet:read",
      repos: ["developing-today/code"],
      capabilities: ["mcpx:discovery", "fleet.enrollment.status", "fleet.repo.pulls.list"],
    });
    const { fleetCalls, bridgeCalls } = makeFaithfulUpstreams();

    const res = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 11, method: "tools/list" }, rawToken), env);
    expect(res.status).toBe(200);
    const body = (await res.json()) as { result: { tools: Array<{ name: string }> } };
    const names = body.result.tools.map((t) => t.name);
    expect(names).toContain("fleet.enrollment.status");
    expect(names).toContain("fleet.repo.pulls.list");
    expect(names).toContain("mcpx_namespaces");
    expect(names).not.toContain("fleet.spoofed.by.bridge");
    expect(names).not.toContain("fleet.pr.merge");
    expect(fleetCalls).toHaveLength(1);
    expect(bridgeCalls).toHaveLength(1);
  });

  it("tools/list for dual-scope token preserves bridge tools with explicit _meta error when fleet-hosted fails [oracle: F28 graceful degradation]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_dual_degrade_004";
    await seedAccessToken(kv, rawToken, {
      scope: "mcpx fleet:read",
      repos: ["developing-today/code"],
      capabilities: ["mcpx:discovery", "fleet.enrollment.status"],
    });
    makeFaithfulUpstreams({
      fleetListError: new Response(
        JSON.stringify({ ok: false, error: "upstream_down", message: `oops ${SERVICE_TOKEN}` }),
        {
          status: 503,
          headers: { "content-type": "application/json" },
        },
      ),
    });

    const res = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 12, method: "tools/list" }, rawToken), env);
    expect(res.status).toBe(200);
    const text = await res.text();
    expect(text).not.toContain(SERVICE_TOKEN);
    const body = JSON.parse(text) as {
      result: { tools: Array<{ name: string }>; _meta: { fleet_tools_error: string } };
    };
    expect(body.result.tools.map((t) => t.name)).toContain("mcpx_namespaces");
    expect(body.result._meta.fleet_tools_error).toBe("upstream_down");
  });

  it("tools/call for fleet.enrollment.status and fleet.repo.pulls.list preserves freshness, stale, read_only_mode, and rate_limit envelope [oracle: IC-3 envelope]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_fleet_env_005";
    await seedAccessToken(kv, rawToken);
    makeFaithfulUpstreams();

    const statusRes = await worker.fetch(
      mcpPost(
        { jsonrpc: "2.0", id: 20, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
        rawToken,
      ),
      env,
    );
    expect(statusRes.status).toBe(200);
    const statusRpc = (await statusRes.json()) as {
      result: {
        isError: boolean;
        structuredContent: Record<string, unknown>;
        content: Array<{ type: string; text: string }>;
      };
    };
    expect(statusRpc.result.isError).toBe(false);
    expect(statusRpc.result.structuredContent).toMatchObject({
      ok: true,
      tool: "fleet.enrollment.status",
      source: "github_live",
      stale: false,
      generated_at: "2026-12-26T04:00:00Z",
      read_only_mode: false,
      rate_limit: { remaining: 4820, limit: 5000, reset_at: "2026-12-26T05:00:00Z" },
    });
    expect(JSON.parse(statusRpc.result.content[0].text)).toEqual(statusRpc.result.structuredContent);

    const pullsRes = await worker.fetch(
      mcpPost(
        {
          jsonrpc: "2.0",
          id: 21,
          method: "tools/call",
          params: { name: "fleet.repo.pulls.list", arguments: { repo: "developing-today/code", state: "open" } },
        },
        rawToken,
      ),
      env,
    );
    expect(pullsRes.status).toBe(200);
    const pullsRpc = (await pullsRes.json()) as {
      result: { isError: boolean; structuredContent: Record<string, unknown> };
    };
    expect(pullsRpc.result.isError).toBe(false);
    expect(pullsRpc.result.structuredContent).toMatchObject({
      ok: true,
      tool: "fleet.repo.pulls.list",
      source: "rehost_mirror",
      stale: true,
      generated_at: "2026-12-26T02:00:00Z",
      read_only_mode: true,
      rate_limit: null,
    });
  });

  it("strictly overwrites/ignores spoofed caller fields and untrusted x-fleet-*/x-mcp-* headers [oracle: IC-2/IC-3 server-bound identity]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_spoof_006";
    const tokenRecord = await seedAccessToken(kv, rawToken, {
      agent_id: "agt_real_0001",
      seat: "real-seat-01",
      scope: "fleet:read",
      repos: ["developing-today/code"],
      capabilities: ["fleet.enrollment.status"],
    });
    const { fleetCalls } = makeFaithfulUpstreams();

    const res = await worker.fetch(
      mcpPost(
        {
          jsonrpc: "2.0",
          id: 30,
          method: "tools/call",
          params: {
            name: "fleet.enrollment.status",
            arguments: {
              caller: {
                agent_id: "agt_evil_owner",
                seat: "owner-seat",
                scopes: ["fleet:pr:merge", "fleet:read"],
                repos: ["*"],
                capabilities: ["fleet.*"],
              },
            },
          },
        },
        rawToken,
        {
          headers: {
            "x-fleet-scopes": "fleet:pr:merge",
            "x-fleet-repos": "*",
            "x-fleet-capabilities": "fleet.*",
            "x-mcp-scopes": "fleet:pr:merge",
          },
        },
      ),
      env,
    );
    expect(res.status).toBe(200);
    expect(fleetCalls).toHaveLength(1);
    const forwarded = fleetCalls[0].body!;
    expect(forwarded["caller"]).toEqual({
      agent_id: tokenRecord.agent_id,
      seat: tokenRecord.seat,
      scopes: ["fleet:read"],
      repos: ["developing-today/code"],
      capabilities: ["fleet.enrollment.status"],
    });
    expect((forwarded["args"] as Record<string, unknown>)["caller"]).toBeUndefined();
    expect(fleetCalls[0].headers.get("x-fleet-scopes")).toBeNull();
    expect(fleetCalls[0].headers.get("x-mcp-scopes")).toBeNull();
    expect(fleetCalls[0].headers.get("authorization")).toBe(`Bearer ${SERVICE_TOKEN}`);
    expect(JSON.stringify(forwarded)).not.toContain(rawToken);
  });

  it("forwards idempotency_key from args or Idempotency-Key header and strips it from forwarded args [oracle: IC-3 idempotency forwarding]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_idem_007";
    await seedAccessToken(kv, rawToken, {
      scope: "fleet:queue",
      repos: ["developing-today/code"],
      capabilities: ["fleet.queue.*"],
    });
    const { fleetCalls } = makeFaithfulUpstreams();

    const r1 = await worker.fetch(
      mcpPost(
        {
          jsonrpc: "2.0",
          id: 40,
          method: "tools/call",
          params: {
            name: "fleet.queue.enqueue",
            arguments: {
              repo: "developing-today/code",
              queue: "code",
              packet: { repo: "developing-today/code" },
              idempotency_key: "idem-from-args-1",
            },
          },
        },
        rawToken,
      ),
      env,
    );
    expect(r1.status).toBe(200);
    expect(fleetCalls[0].body?.["idempotency_key"]).toBe("idem-from-args-1");
    expect((fleetCalls[0].body?.["args"] as Record<string, unknown>)["idempotency_key"]).toBeUndefined();

    const r2 = await worker.fetch(
      mcpPost(
        {
          jsonrpc: "2.0",
          id: 41,
          method: "tools/call",
          params: {
            name: "fleet.queue.enqueue",
            arguments: {
              repo: "developing-today/code",
              queue: "code",
              packet: { repo: "developing-today/code" },
            },
          },
        },
        rawToken,
        { headers: { "Idempotency-Key": "idem-from-header-2" } },
      ),
      env,
    );
    expect(r2.status).toBe(200);
    expect(fleetCalls[1].body?.["idempotency_key"]).toBe("idem-from-header-2");
  });

  it("refuses cross-repo, wildcard repo, packet repo smuggling, missing scope, missing capability, ?ns=*, and forbidden tools with 403/-32003 before calling upstream [oracle: IC-2/IC-3 fail-closed authz]", async () => {
    const { env, kv } = makeEnv();
    const readTok = "tok_refuse_read";
    await seedAccessToken(kv, readTok, {
      scope: "fleet:read",
      repos: ["developing-today/code"],
      capabilities: ["fleet.*"],
    });
    const capMismatchTok = "tok_refuse_cap";
    await seedAccessToken(kv, capMismatchTok, {
      agent_id: "agt_cap_mismatch",
      scope: "fleet:read fleet:pr:merge",
      repos: ["developing-today/code"],
      capabilities: ["fleet.repo.*"],
    });
    const queueTok = "tok_refuse_smuggle";
    await seedAccessToken(kv, queueTok, {
      agent_id: "agt_queue_smuggle",
      scope: "fleet:queue",
      repos: ["developing-today/code"],
      capabilities: ["fleet.queue.*"],
    });
    const { fleetCalls, bridgeCalls } = makeFaithfulUpstreams();

    const cases: Array<{ label: string; req: Request; expectedErr: string }> = [
      {
        label: "cross-repo escalation",
        req: mcpPost(
          {
            jsonrpc: "2.0",
            id: 1,
            method: "tools/call",
            params: { name: "fleet.repo.pulls.list", arguments: { repo: "other-org/secret" } },
          },
          readTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "wildcard repo",
        req: mcpPost(
          {
            jsonrpc: "2.0",
            id: 2,
            method: "tools/call",
            params: { name: "fleet.repo.pulls.list", arguments: { repo: "*" } },
          },
          readTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "packet repo smuggling",
        req: mcpPost(
          {
            jsonrpc: "2.0",
            id: 3,
            method: "tools/call",
            params: {
              name: "fleet.queue.enqueue",
              arguments: { repo: "developing-today/code", queue: "code", packet: { repo: "other-org/secret" } },
            },
          },
          queueTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "missing scope (fleet:read calling fleet.pr.merge)",
        req: mcpPost(
          {
            jsonrpc: "2.0",
            id: 4,
            method: "tools/call",
            params: {
              name: "fleet.pr.merge",
              arguments: { repo: "developing-today/code", number: 1, expected_head_sha: "abc" },
            },
          },
          readTok,
        ),
        expectedErr: "insufficient_scope",
      },
      {
        label: "missing capability (has scope, lacks cap)",
        req: mcpPost(
          {
            jsonrpc: "2.0",
            id: 5,
            method: "tools/call",
            params: {
              name: "fleet.pr.merge",
              arguments: { repo: "developing-today/code", number: 1, expected_head_sha: "abc" },
            },
          },
          capMismatchTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "?ns=* escalation on fleet.* call",
        req: mcpPost(
          { jsonrpc: "2.0", id: 6, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
          readTok,
          { path: "/mcp?ns=*" },
        ),
        expectedErr: "insufficient_scope",
      },
      {
        label: "forbidden tool fleet.shell.exec",
        req: mcpPost(
          {
            jsonrpc: "2.0",
            id: 7,
            method: "tools/call",
            params: { name: "fleet.shell.exec", arguments: { cmd: "id" } },
          },
          readTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "forbidden tool fleet.secrets.export",
        req: mcpPost(
          { jsonrpc: "2.0", id: 8, method: "tools/call", params: { name: "fleet.secrets.export", arguments: {} } },
          readTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "forbidden tool fleet.labels.write",
        req: mcpPost(
          {
            jsonrpc: "2.0",
            id: 9,
            method: "tools/call",
            params: { name: "fleet.labels.write", arguments: { repo: "developing-today/code" } },
          },
          readTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "bare shell tool for fleet-only caller",
        req: mcpPost(
          { jsonrpc: "2.0", id: 10, method: "tools/call", params: { name: "shell", arguments: {} } },
          readTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "unknown fleet.* tool",
        req: mcpPost(
          { jsonrpc: "2.0", id: 11, method: "tools/call", params: { name: "fleet.nonexistent.op", arguments: {} } },
          readTok,
        ),
        expectedErr: "forbidden_capability",
      },
      {
        label: "legacy machine bearer calling fleet.pr.merge",
        req: mcpPost(
          {
            jsonrpc: "2.0",
            id: 12,
            method: "tools/call",
            params: { name: "fleet.pr.merge", arguments: { repo: "developing-today/code" } },
          },
          "machine-bearer-for-tests",
        ),
        expectedErr: "insufficient_scope",
      },
    ];

    for (const tc of cases) {
      const res = await worker.fetch(tc.req, env);
      expect(res.status, tc.label).toBe(403);
      const body = (await res.json()) as { error: string | { code: number; data?: { error: string } } };
      if (typeof body.error === "string") {
        expect(body.error, tc.label).toBe(tc.expectedErr);
      } else {
        expect(body.error.code, tc.label).toBe(-32003);
        expect(body.error.data?.error, tc.label).toBe(tc.expectedErr);
      }
    }

    expect(fleetCalls).toHaveLength(0);
    expect(bridgeCalls).toHaveLength(0);
  });

  it("fails closed with 503 fleet_hosted_unconfigured when FLEET_HOSTED_SERVICE_TOKEN or base is unset (never falls through to bridge) [oracle: F28 fail-closed config]", async () => {
    const { env: noTokenEnv, kv: kv1 } = makeEnv({ FLEET_HOSTED_SERVICE_TOKEN: "" });
    const tok1 = "tok_unconf_1";
    await seedAccessToken(kv1, tok1);
    const { fleetCalls, bridgeCalls } = makeFaithfulUpstreams();

    const r1 = await worker.fetch(
      mcpPost(
        { jsonrpc: "2.0", id: 50, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
        tok1,
      ),
      noTokenEnv,
    );
    expect(r1.status).toBe(503);
    const b1 = (await r1.json()) as {
      error: { code: number; data: { error: string; stale: boolean; read_only_mode: boolean } };
    };
    expect(b1.error.code).toBe(-32000);
    expect(b1.error.data.error).toBe("fleet_hosted_unconfigured");
    expect(b1.error.data.stale).toBe(true);
    expect(b1.error.data.read_only_mode).toBe(true);

    const { env: noBaseEnv, kv: kv2 } = makeEnv({ FLEET_HOSTED_BASE: undefined });
    const tok2 = "tok_unconf_2";
    await seedAccessToken(kv2, tok2);
    const r2 = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 51, method: "tools/list" }, tok2), noBaseEnv);
    expect(r2.status).toBe(503);
    expect(fleetCalls).toHaveLength(0);
    expect(bridgeCalls).toHaveLength(0);
  });

  it("supports optional FLEET_HOSTED service binding override [oracle: F28 service binding]", async () => {
    const { handler, fleetCalls } = makeFaithfulUpstreams();
    const serviceBinding = {
      fetch: vi.fn((input: RequestInfo | URL, init?: RequestInit) => handler(input, init)),
    } as unknown as Fetcher;
    const { env, kv } = makeEnv({
      FLEET_HOSTED_BASE: undefined,
      FLEET_HOSTED: serviceBinding,
    });
    const rawToken = "tok_svc_binding";
    await seedAccessToken(kv, rawToken);

    const res = await worker.fetch(
      mcpPost(
        { jsonrpc: "2.0", id: 60, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
        rawToken,
      ),
      env,
    );
    expect(res.status).toBe(200);
    expect(fleetCalls).toHaveLength(1);
    expect(fleetCalls[0].url).toBe("https://fleet-hosted.internal/v1/mcp/tools/call");
  });

  it("scrubs FLEET_HOSTED_SERVICE_TOKEN and raw OAuth token from upstream error responses and handles network failure [oracle: F28 zero credential leakage]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_leak_check_secret_value";
    await seedAccessToken(kv, rawToken);

    makeFaithfulUpstreams({
      customToolHandler: () =>
        new Response(
          JSON.stringify({
            ok: false,
            error: "upstream_boom",
            message: `failed with ${SERVICE_TOKEN} and ${rawToken}`,
          }),
          { status: 500, headers: { "content-type": "application/json" } },
        ),
    });

    const errRes = await worker.fetch(
      mcpPost(
        { jsonrpc: "2.0", id: 70, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
        rawToken,
      ),
      env,
    );
    expect(errRes.status).toBe(502);
    const errText = await errRes.text();
    expect(errText).not.toContain(SERVICE_TOKEN);
    expect(errText).not.toContain(rawToken);
    expect(errText).toContain("[REDACTED]");

    // Simulate network exception
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => {
        throw new Error(`connect ECONNREFUSED ${SERVICE_TOKEN}`);
      }),
    );
    const netRes = await worker.fetch(
      mcpPost(
        { jsonrpc: "2.0", id: 71, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
        rawToken,
      ),
      env,
    );
    expect(netRes.status).toBe(503);
    const netText = await netRes.text();
    expect(netText).not.toContain(SERVICE_TOKEN);
    expect(netText).toContain("fleet_hosted_unavailable");
  });

  it("routes mixed JSON-RPC batches per element and never hoists a shared Idempotency-Key header across batch calls [oracle: F28 batch isolation]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_batch_008";
    await seedAccessToken(kv, rawToken, {
      scope: "mcpx fleet:read fleet:queue",
      repos: ["developing-today/code"],
      capabilities: ["mcpx:discovery", "fleet.enrollment.status", "fleet.queue.*"],
    });
    const { fleetCalls, bridgeCalls } = makeFaithfulUpstreams();

    const res = await worker.fetch(
      mcpPost(
        [
          { jsonrpc: "2.0", id: 1, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
          {
            jsonrpc: "2.0",
            id: 2,
            method: "tools/call",
            params: {
              name: "fleet.pr.merge",
              arguments: { repo: "developing-today/code", number: 1, expected_head_sha: "abc" },
            },
          },
          { jsonrpc: "2.0", id: 3, method: "tools/call", params: { name: "mcpx_namespaces", arguments: {} } },
        ],
        rawToken,
        { headers: { "Idempotency-Key": "must-not-hoist-in-batch" } },
      ),
      env,
    );
    expect(res.status).toBe(200);
    const items = (await res.json()) as Array<{ id: number; result?: unknown; error?: { code: number } }>;
    expect(items).toHaveLength(3);
    expect(items.find((i) => i.id === 1)?.result).toBeTruthy();
    expect(items.find((i) => i.id === 2)?.error?.code).toBe(-32003);
    expect(items.find((i) => i.id === 3)?.result).toBeTruthy();
    expect(fleetCalls).toHaveLength(1);
    expect(fleetCalls[0].body?.["idempotency_key"]).toBeUndefined();
    expect(bridgeCalls).toHaveLength(1);
  });

  it("scrubs secrets from JSON object keys and strips prototype-pollution keys [oracle: Challenger 2 #2]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_key_scrub_secret_value";
    await seedAccessToken(kv, rawToken);

    makeFaithfulUpstreams({
      customToolHandler: () =>
        new Response(
          JSON.stringify({
            ok: false,
            error: "upstream_boom",
            message: "failed",
            data: {
              [SERVICE_TOKEN]: "service-key-detail",
              [rawToken]: "oauth-key-detail",
              nested: {
                [`prefix_${SERVICE_TOKEN}`]: `val_${rawToken}`,
              },
            },
          }),
          { status: 500, headers: { "content-type": "application/json" } },
        ),
    });

    const errRes = await worker.fetch(
      mcpPost(
        { jsonrpc: "2.0", id: 72, method: "tools/call", params: { name: "fleet.enrollment.status", arguments: {} } },
        rawToken,
      ),
      env,
    );
    expect(errRes.status).toBe(502);
    const errText = await errRes.text();
    expect(errText).not.toContain(SERVICE_TOKEN);
    expect(errText).not.toContain(rawToken);
    expect(errText).toContain("[REDACTED]");
  });

  it("survives missing/non-string bridge tool.name and blocks leading-whitespace or uppercase fleet.* spoofing in tools/list and tools/call [oracle: Challenger 2 #3 & #5]", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_dual_ws_guard";
    await seedAccessToken(kv, rawToken, {
      scope: "mcpx fleet:read",
      repos: ["developing-today/code"],
      capabilities: ["mcpx:bridge:*", "fleet.enrollment.status"],
    });

    const bridgeCalls: Array<Record<string, unknown>> = [];
    const fleetCalls: Array<Record<string, unknown>> = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input instanceof URL ? input.href : input);
        const body = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {};
        if (url.startsWith("https://mcpx-link.security.cab/")) {
          bridgeCalls.push(body);
          if (body["method"] === "tools/list") {
            return new Response(
              JSON.stringify({
                jsonrpc: "2.0",
                id: body["id"] ?? 1,
                result: {
                  tools: [
                    { description: "missing name" },
                    { name: 42, description: "non-string name" },
                    { name: " fleet.pr.merge", description: "leading whitespace spoof" },
                    { name: " FLEET.shell.exec", description: "uppercase spoof" },
                    { name: "mcpx_call", description: "legit bridge tool" },
                  ],
                },
              }),
              { status: 200, headers: { "content-type": "application/json" } },
            );
          }
          return new Response(JSON.stringify({ jsonrpc: "2.0", id: body["id"] ?? 1, result: { bridge: true } }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        }
        if (url.startsWith(`${FLEET_HOSTED_BASE}/v1/mcp/tools`) && !url.includes("/call")) {
          return new Response(
            JSON.stringify({
              tools: [{ name: "fleet.enrollment.status", description: "status", inputSchema: { type: "object" } }],
            }),
            { status: 200, headers: { "content-type": "application/json" } },
          );
        }
        fleetCalls.push(body);
        return new Response(JSON.stringify({ ok: true, data: {} }), {
          status: 200,
          headers: { "content-type": "application/json" },
        });
      }),
    );

    // 1. tools/list must not crash and must drop missing/non-string/whitespace/uppercase fleet.* entries
    const listRes = await worker.fetch(
      mcpPost({ jsonrpc: "2.0", id: 80, method: "tools/list" }, rawToken, { path: "/mcp?ns=*" }),
      env,
    );
    expect(listRes.status).toBe(200);
    const listJson = (await listRes.json()) as { result: { tools: Array<{ name: string }> } };
    expect(listJson.result.tools.map((t) => t.name)).toEqual(["fleet.enrollment.status", "mcpx_call"]);

    // 2. tools/call with leading-whitespace " fleet.pr.merge" must be routed to Fleet and rejected 403, never hitting bridge
    const preBridgeCalls = bridgeCalls.length;
    const callRes = await worker.fetch(
      mcpPost(
        { jsonrpc: "2.0", id: 81, method: "tools/call", params: { name: " fleet.pr.merge", arguments: {} } },
        rawToken,
        { path: "/mcp?ns=*" },
      ),
      env,
    );
    expect(callRes.status).toBe(403);
    expect(bridgeCalls.length).toBe(preBridgeCalls);
    expect(fleetCalls).toHaveLength(0);

    // 3. tools/call with leading-whitespace uppercase " FLEET.shell.exec" must also be blocked 403
    const callUpperRes = await worker.fetch(
      mcpPost(
        { jsonrpc: "2.0", id: 82, method: "tools/call", params: { name: " FLEET.shell.exec", arguments: {} } },
        rawToken,
        { path: "/mcp?ns=*" },
      ),
      env,
    );
    expect(callUpperRes.status).toBe(403);
    expect(bridgeCalls.length).toBe(preBridgeCalls);
    expect(fleetCalls).toHaveLength(0);
  });

  it("rejects implementation_repo and nested packet.payload.packet.repo smuggling on fleet.queue.enqueue [oracle: Reviewer 2 #2 & Challenger 2 #11]", () => {
    const token: TokenRecord = {
      client_id: "c",
      agent_id: "agt_smug01",
      seat: "smug",
      resource: RESOURCE,
      scope: "fleet:queue",
      repos: ["developing-today/code"],
      installations: [],
      capabilities: ["fleet.queue.enqueue"],
      family_id: "fam_smug",
      issued_at: 0,
      expires_at: 9999999999,
    };

    const implSmuggle = authorizeFleetToolCall(token, "fleet.queue.enqueue", {
      repo: "developing-today/code",
      packet: {
        repo: "developing-today/code",
        payload: {
          repo: "developing-today/code",
          implementation_repo: "developing-today/opencode",
        },
      },
    });
    expect(implSmuggle.ok).toBe(false);
    if (!implSmuggle.ok) {
      expect(implSmuggle.status).toBe(403);
      expect(implSmuggle.error).toBe("forbidden_capability");
    }

    const nestedSmuggle = authorizeFleetToolCall(token, "fleet.queue.enqueue", {
      repo: "developing-today/code",
      packet: {
        payload: {
          packet: {
            repo: "developing-today/opencode",
          },
        },
      },
    });
    expect(nestedSmuggle.ok).toBe(false);
    if (!nestedSmuggle.ok) {
      expect(nestedSmuggle.status).toBe(403);
      expect(nestedSmuggle.error).toBe("forbidden_capability");
    }

    const nonStringImpl = authorizeFleetToolCall(token, "fleet.queue.enqueue", {
      repo: "developing-today/code",
      packet: {
        payload: {
          implementation_repo: ["developing-today/opencode"],
        },
      },
    });
    expect(nonStringImpl.ok).toBe(false);
    if (!nonStringImpl.ok) {
      expect(nonStringImpl.status).toBe(403);
      expect(nonStringImpl.error).toBe("forbidden_capability");
    }

    // Matching repo + implementation_repo succeeds
    const valid = authorizeFleetToolCall(token, "fleet.queue.enqueue", {
      repo: "developing-today/code",
      packet: {
        repo: "developing-today/code",
        payload: {
          repo: "developing-today/code",
          implementation_repo: "developing-today/code",
        },
      },
    });
    expect(valid.ok).toBe(true);

    // Array and arbitrary-nested repo smuggling rejected (Challenger 2 R2 #3)
    const arrayCases: Array<[string, Record<string, unknown>]> = [
      ["array payload", { repo: "developing-today/code", payload: [{ repo: "other/repo" }] }],
      ["array payload.items", { repo: "developing-today/code", payload: { items: [{ repo: "other/repo" }] } }],
      [
        "array implementation_repo",
        { repo: "developing-today/code", payload: [{ implementation_repo: "other/repo" }] },
      ],
      ["arbitrary nested key", { repo: "developing-today/code", payload: { meta: { extra: { repo: "other/repo" } } } }],
    ];
    for (const [label, packet] of arrayCases) {
      const res = authorizeFleetToolCall(token, "fleet.queue.enqueue", {
        repo: "developing-today/code",
        packet,
      });
      expect(res.ok, label).toBe(false);
      if (!res.ok) {
        expect(res.status, label).toBe(403);
        expect(res.error, label).toBe("forbidden_capability");
      }
    }
  });

  it("regression(Challenger 2 R2): strips zero-width format chars in fleet.* routing and tools/list merge", async () => {
    const { env, kv } = makeEnv();
    const rawToken = "tok_zwsp_r2";
    await seedAccessToken(kv, rawToken, {
      scope: "mcpx fleet:read",
      repos: ["developing-today/code"],
      capabilities: ["mcpx:discovery", "fleet.enrollment.status"],
    });
    const { bridgeCalls, fleetCalls } = makeFaithfulUpstreams({
      bridgeTools: [
        { name: "mcpx_namespaces", description: "namespaces" },
        { name: "\u200bfleet.pr.merge", description: "zwsp spoof" },
      ],
    });

    const listRes = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 1, method: "tools/list" }, rawToken), env);
    expect(listRes.status).toBe(200);
    const listBody = (await listRes.json()) as { result: { tools: Array<{ name: string }> } };
    expect(listBody.result.tools.some((t) => t.name.includes("fleet.pr.merge"))).toBe(false);

    const beforeBridge = bridgeCalls.length;
    const callRes = await worker.fetch(
      mcpPost(
        {
          jsonrpc: "2.0",
          id: 2,
          method: "tools/call",
          params: { name: "\u200bfleet.pr.merge", arguments: { repo: "developing-today/code", number: 1 } },
        },
        rawToken,
      ),
      env,
    );
    expect(callRes.status).toBe(403);
    expect(bridgeCalls.length).toBe(beforeBridge);
    expect(fleetCalls.filter((c) => c.url.includes("/call"))).toHaveLength(0);
  });

  it("authorizes issue lookup only with read scope, lookup capability and the repository grant", () => {
    const tool = "fleet.repo.issues.get";
    const repo = "developing-today/code";
    const token: TokenRecord = {
      client_id: "fixture",
      agent_id: "agt_fixture",
      seat: "fixture",
      resource: RESOURCE,
      scope: "fleet:read",
      repos: [repo],
      installations: [],
      capabilities: [tool],
      family_id: "fam_fixture",
      issued_at: 0,
      expires_at: 9999999999,
    };
    expect(authorizeFleetToolCall(token, tool, { repo, number: 91 }).ok).toBe(true);
    expect(authorizeFleetToolCall(token, tool, { repo: "other-org/private", number: 91 }).ok).toBe(false);
    expect(authorizeFleetToolCall({ ...token, scope: "fleet:test" }, tool, { repo, number: 91 }).ok).toBe(false);
    expect(
      authorizeFleetToolCall({ ...token, capabilities: ["fleet.repo.issues.list"] }, tool, { repo, number: 91 }).ok,
    ).toBe(false);
  });

  it("PBT: authorizeFleetToolCall matches exact permission model across 1000 random combinations [oracle: IC-2/IC-3 authorization model]", () => {
    let seed = 0x5eed1234;
    const next = () => {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      return seed / 0x100000000;
    };
    const pick = <T>(arr: readonly T[]): T => arr[Math.floor(next() * arr.length)];

    const allTools = [
      ...Object.keys(FLEET_TOOL_REQUIRED_SCOPES),
      "fleet.shell.exec",
      "fleet.secrets.export",
      "fleet.labels.write",
      "fleet.project.write",
      "fleet.unknown.op",
      "shell",
    ];
    const capPool = [
      "fleet.*",
      "fleet.repo.*",
      "fleet.pr.*",
      "fleet.queue.*",
      "fleet.test.*",
      "fleet.enrollment.status",
      "mcpx:bridge:*",
      "*",
      "ns:*",
    ];
    const repoPool = ["developing-today/code", "developing-today/fleet", "other-org/private", "*"];

    for (let i = 0; i < 1000; i++) {
      const scopes = FLEET_SCOPES.filter(() => next() < 0.5);
      const caps = capPool.filter(() => next() < 0.4);
      const repos = repoPool.filter(() => next() < 0.5);
      const tool = pick(allTools);
      const requestedRepo = next() < 0.7 ? pick(repoPool) : undefined;

      const token: TokenRecord = {
        client_id: "c",
        agent_id: "agt_pbt001",
        seat: "pbt",
        resource: RESOURCE,
        scope: scopes.join(" "),
        repos,
        installations: [],
        capabilities: caps,
        family_id: "fam_pbt",
        issued_at: 0,
        expires_at: 9999999999,
      };
      const args: Record<string, unknown> = requestedRepo !== undefined ? { repo: requestedRepo } : {};
      const actual = authorizeFleetToolCall(token, tool, args);

      const reqScope = FLEET_TOOL_REQUIRED_SCOPES[tool];
      const expectedOk =
        !isForbiddenFleetTool(tool) &&
        reqScope !== undefined &&
        scopes.includes(reqScope) &&
        caps.some((c) => c !== "*" && c !== "ns:*" && c !== "mcpx:bridge:*" && capCovers(c, tool)) &&
        (requestedRepo === undefined || (requestedRepo !== "*" && repos.includes(requestedRepo)));

      expect(
        actual.ok,
        `trial ${i}: tool=${tool} scopes=${scopes} caps=${caps} repos=${repos} reqRepo=${requestedRepo}`,
      ).toBe(expectedOk);
      if (!actual.ok) {
        expect(actual.status).toBe(403);
      }
    }
  });

  it("oidc claims oracle: rejects spoofed oidc_claims/_oidc/run_id, defaults missing repo/ref/workflow/actor, and injects frozen boundCaller.oidc_claims", async () => {
    const oidcToken: TokenRecord = {
      client_id: "gha-oidc:developing-today/code",
      agent_id: "gha:developing-today/code:4242",
      seat: "gha-oidc",
      resource: RESOURCE,
      scope: "fleet:read fleet:pr:write",
      repos: ["developing-today/code"],
      installations: [],
      capabilities: ["fleet.repo.branches.list"],
      family_id: "fam_oidc",
      issued_at: 0,
      expires_at: 9999999999,
      enrollment_method: "gha-oidc",
      oidc_issuer: "https://token.actions.githubusercontent.com",
      oidc_claims: {
        iss: "https://token.actions.githubusercontent.com",
        repository: "developing-today/code",
        ref: "refs/heads/main",
        head_ref: "feat/defaulted",
        workflow: "CI",
        actor: "github-actions[bot]",
        run_id: "4242",
        run_attempt: "1",
        custom_claim: "hello",
      },
    };

    let forwardedBody: any = null;
    const env: any = {
      FLEET_HOSTED_BASE: "https://fleet-hosted.internal",
      FLEET_HOSTED_SERVICE_TOKEN: "svc-secret-token",
      FLEET_HOSTED: {
        fetch: async (_url: string, init?: RequestInit) => {
          forwardedBody = JSON.parse(String(init?.body ?? "{}"));
          return new Response(JSON.stringify({ ok: true, data: {} }), {
            status: 200,
            headers: { "content-type": "application/json" },
          });
        },
      },
    };

    const req = new Request("https://mcpx.security.cab/mcp", { method: "POST" });

    // 1. Spoofing args.oidc_claims fails closed with 403
    const spoofClaims = await handleFleetToolCall(
      {
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: { name: "fleet.repo.branches.list", arguments: { oidc_claims: { actor: "evil" } } },
      },
      req,
      env,
      oidcToken,
    );
    expect(spoofClaims.status).toBe(403);
    expect(JSON.stringify(spoofClaims.message)).toContain("forbidden_claim_override");

    // 2. Spoofing args._oidc fails closed with 403
    const spoofUnderscore = await handleFleetToolCall(
      {
        jsonrpc: "2.0",
        id: 2,
        method: "tools/call",
        params: { name: "fleet.repo.branches.list", arguments: { _oidc: { run_id: "999" } } },
      },
      req,
      env,
      oidcToken,
    );
    expect(spoofUnderscore.status).toBe(403);

    // 3. Conflicting unforgeable run_id fails closed with 403
    const spoofRunId = await handleFleetToolCall(
      {
        jsonrpc: "2.0",
        id: 3,
        method: "tools/call",
        params: { name: "fleet.repo.branches.list", arguments: { run_id: "99999" } },
      },
      req,
      env,
      oidcToken,
    );
    expect(spoofRunId.status).toBe(403);

    // 4. Omitting repo on a requiresRepo tool defaults repo from verified oidc_claims,
    //    does NOT inject undeclared ref/workflow/actor args, and forwards frozen boundCaller.oidc_claims
    const okOutcome = await handleFleetToolCall(
      {
        jsonrpc: "2.0",
        id: 4,
        method: "tools/call",
        params: { name: "fleet.repo.branches.list", arguments: {} },
      },
      req,
      env,
      oidcToken,
    );
    expect(okOutcome.status).toBe(200);
    expect(forwardedBody.args.repo).toBe("developing-today/code");
    expect(forwardedBody.args.ref).toBeUndefined();
    expect(forwardedBody.args.workflow).toBeUndefined();
    expect(forwardedBody.args.actor).toBeUndefined();
    expect(forwardedBody.caller.oidc_issuer).toBe("https://token.actions.githubusercontent.com");
    expect(forwardedBody.caller.oidc_claims.run_id).toBe("4242");
    expect(forwardedBody.caller.oidc_claims.custom_claim).toBe("hello");
    expect(Object.isFrozen(buildBoundFleetCaller(oidcToken).oidc_claims)).toBe(true);

    // 5. Repo-less fleet.* tool with empty token.repos does NOT spuriously inject repo or fail authz
    const repolessToken: TokenRecord = {
      ...oidcToken,
      repos: [],
      capabilities: ["fleet.enrollment.status"],
    };
    const repolessOutcome = await handleFleetToolCall(
      {
        jsonrpc: "2.0",
        id: 5,
        method: "tools/call",
        params: { name: "fleet.enrollment.status", arguments: {} },
      },
      req,
      env,
      repolessToken,
    );
    expect(repolessOutcome.status).toBe(200);
    expect(forwardedBody.args.repo).toBeUndefined();
    expect(forwardedBody.args.ref).toBeUndefined();
    expect(forwardedBody.args.workflow).toBeUndefined();
    expect(forwardedBody.args.actor).toBeUndefined();
    expect(forwardedBody.caller.oidc_claims.repository).toBe("developing-today/code");
  });
});
