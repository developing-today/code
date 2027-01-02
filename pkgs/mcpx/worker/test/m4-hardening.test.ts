import { afterEach, describe, expect, it, vi } from "vitest";
import worker, { RESERVED_TOOL_PREFIXES, mergeToolLists, type Env } from "../src/index";
import { MCP_TOOLS_CAPABILITY, handleFleetInitialize, negotiateProtocolVersion } from "../src/fleet-mcp";
import { MANAGED_RESOURCE, type PmManagedAuthorityBinding } from "../src/managed-mcp";
import type { TokenRecord } from "../src/oauth";
import { MemoryKV } from "./memory-kv";

async function sha256Hex(input: string): Promise<string> {
  const buf = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(input));
  return [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function makeEnv(kv: MemoryKV, overrides: Partial<Env> = {}): Env {
  return {
    OAUTH_KV: kv as unknown as KVNamespace,
    ACCESS_AUD: "aud-test",
    ACCESS_TEAM_DOMAIN: "example.cloudflareaccess.com",
    BRIDGE_BASE: "https://mcpx-link.security.cab",
    ACCESS_CLIENT_ID: "cf-id",
    ACCESS_CLIENT_SECRET: "cf-secret",
    MACHINE_BEARER: "machine-secret",
    FLEET_HOSTED_BASE: "https://fleet-hosted.internal",
    FLEET_HOSTED_SERVICE_TOKEN: "fleet-svc-secret",
    ...overrides,
  };
}

async function seedToken(kv: MemoryKV, raw: string, overrides: Partial<TokenRecord> = {}): Promise<void> {
  const now = Math.floor(Date.now() / 1000);
  const record: TokenRecord = {
    client_id: "client-m4",
    agent_id: "agent-m4",
    seat: "seat-m4",
    resource: "https://mcpx.security.cab/mcp",
    scope: "mcpx fleet:read",
    repos: ["developing-today/code"],
    installations: [],
    capabilities: ["mcpx:discovery", "fleet.enrollment.status"],
    family_id: "fam-m4",
    issued_at: now,
    expires_at: now + 3600,
    ...overrides,
  };
  await kv.put(`at:${await sha256Hex(raw)}`, JSON.stringify(record));
}

function mcpPost(body: unknown, token: string): Request {
  return new Request("https://mcpx.security.cab/mcp", {
    method: "POST",
    headers: {
      authorization: `Bearer ${token}`,
      "content-type": "application/json",
    },
    body: JSON.stringify(body),
  });
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("M4 front-door hardening (#32388)", () => {
  it("reserves fleet., launchpad., id., and cloudflare. prefixes and deduplicates hosted schemas", () => {
    expect(RESERVED_TOOL_PREFIXES).toEqual([
      "fleet.",
      "host.",
      "pool.",
      "agent.",
      "pm.",
      "launchpad.",
      "id.",
      "cloudflare.",
      "turso.",
      "atlas.",
      "cf.",
      "git.",
      "ai.",
    ]);
    const merged = mergeToolLists(
      [
        { name: "fleet.enrollment.status", description: "shadow" },
        { name: "launchpad.catalog.search", description: "shadow" },
        { name: "id.nav", description: "shadow" },
        { name: "cloudflare.workers.delete", description: "shadow" },
        { name: "LOCAL.ECHO", description: "allowed" },
        { name: "local.echo", description: "dup" },
      ],
      [
        { name: "fleet.enrollment.status", description: "hosted" },
        { name: "launchpad.catalog.search", description: "hosted" },
        { name: "launchpad.catalog.search", description: "dup-hosted" },
      ],
    );
    expect(merged).toEqual([
      { name: "fleet.enrollment.status", description: "hosted" },
      { name: "launchpad.catalog.search", description: "hosted" },
      { name: "LOCAL.ECHO", description: "allowed" },
    ]);
  });

  it("shares protocolVersion negotiation, capabilities.tools, and error data shape across both doors", async () => {
    expect(negotiateProtocolVersion({ protocolVersion: "2025-03-26" })).toBe("2025-03-26");
    expect(negotiateProtocolVersion({ protocolVersion: "2025-06-18" })).toBe("2025-06-18");
    expect(negotiateProtocolVersion({ protocolVersion: "2025-11-25" })).toBe("2025-11-25");
    expect(negotiateProtocolVersion({ protocolVersion: "2099-01-01" })).toBe("2025-11-25");
    expect(negotiateProtocolVersion(undefined)).toBe("2025-11-25");

    const fleetInit = handleFleetInitialize({
      jsonrpc: "2.0",
      id: 1,
      method: "initialize",
      params: { protocolVersion: "1999-01-01" },
    });
    const token = "pmat_" + "c".repeat(43);
    const authority: PmManagedAuthorityBinding = {
      exchange: vi.fn(),
      discover: vi.fn(async () => ({ ok: true as const, aliases: [], tools: [] })),
      authorize: vi.fn(async () => ({ ok: false as const, reason: "not_allowed" })),
    };
    const env = makeEnv(new MemoryKV(), { PM_MANAGED_AUTHORITY: authority });
    const managedInitRes = await worker.fetch(
      mcpPost({ jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "1999-01-01" } }, token),
      env,
    );
    const managedInit = (await managedInitRes.json()) as {
      result: { protocolVersion: string; capabilities: { tools: unknown } };
    };
    expect(managedInit.result.protocolVersion).toBe("2025-11-25");
    expect(managedInit.result.capabilities.tools).toEqual(MCP_TOOLS_CAPABILITY);
    expect(fleetInit.message?.result).toMatchObject({
      protocolVersion: "2025-11-25",
      capabilities: { tools: MCP_TOOLS_CAPABILITY },
    });

    const managedErrRes = await worker.fetch(
      mcpPost({ jsonrpc: "2.0", id: 2, method: "tools/call", params: { name: "denied" } }, token),
      env,
    );
    expect(managedErrRes.status).toBe(403);
    expect(await managedErrRes.json()).toMatchObject({
      error: { data: { error: "forbidden_capability", status: 403 } },
    });
    expect(MANAGED_RESOURCE).toBe("https://mcpx.security.cab/mcp");
  });

  it("reports bridge 401/403 as bridge_tools_unauthorized in _meta.providers instead of offline degradation", async () => {
    const kv = new MemoryKV();
    const env = makeEnv(kv);
    const token = "tok_bridge_403";
    await seedToken(kv, token);

    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: unknown) => {
        const url = String(input);
        if (url.startsWith("https://mcpx-link.security.cab")) {
          return new Response(JSON.stringify({ error: "forbidden" }), {
            status: 403,
            headers: { "content-type": "application/json" },
          });
        }
        return Response.json({ tools: [{ name: "fleet.enrollment.status" }] });
      }),
    );

    const res = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 1, method: "tools/list" }, token), env);
    expect(res.status).toBe(200);
    const body = (await res.json()) as {
      result: { tools: Array<{ name: string }>; _meta: Record<string, unknown> };
    };
    expect(body.result.tools.map((t) => t.name)).toEqual(["fleet.enrollment.status"]);
    expect(body.result._meta).toEqual({
      bridge_tools_error: "bridge_tools_unauthorized",
      bridge_tools_status: 403,
      providers: [
        { provider: "bridge", status: "unauthorized", error: "bridge_tools_unauthorized", http_status: 403 },
        { provider: "fleet", status: "ok" },
      ],
    });
  });

  it("passes an AbortSignal timeout on dual-scope bridge tools/call", async () => {
    const kv = new MemoryKV();
    const env = makeEnv(kv);
    const token = "tok_bridge_timeout";
    await seedToken(kv, token, {
      scope: "mcpx fleet:read",
      capabilities: ["ns:local", "fleet.enrollment.status"],
    });

    let capturedSignal: AbortSignal | null | undefined;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: unknown, init?: RequestInit) => {
        if (String(input).startsWith("https://mcpx-link.security.cab")) {
          capturedSignal = init?.signal;
          return Response.json({ jsonrpc: "2.0", id: 1, result: { content: [] } });
        }
        return Response.json({ tools: [] });
      }),
    );

    const res = await worker.fetch(
      new Request("https://mcpx.security.cab/mcp?ns=local", {
        method: "POST",
        headers: {
          authorization: `Bearer ${token}`,
          "content-type": "application/json",
        },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          method: "tools/call",
          params: { name: "mcpx_search", arguments: {} },
        }),
      }),
      env,
    );
    expect(res.status).toBe(200);
    expect(capturedSignal).toBeInstanceOf(AbortSignal);
  });

  it("routes id.nav through worker.fetch with owner grant gating and fail-closed 503 when unconfigured", async () => {
    const kv = new MemoryKV();
    const env = makeEnv(kv);
    const token = "tok_id_nav_unconfigured";
    await seedToken(kv, token, {
      scope: "id:nav:read",
      capabilities: ["id.nav"],
      id_owner_grant: true,
    });

    const listRes = await worker.fetch(mcpPost({ jsonrpc: "2.0", id: 1, method: "tools/list" }, token), env);
    expect(listRes.status).toBe(200);
    const listBody = (await listRes.json()) as { result: { tools: Array<{ name: string }> } };
    expect(listBody.result.tools.map((t) => t.name)).toEqual(["id.nav"]);

    const callRes = await worker.fetch(
      mcpPost(
        {
          jsonrpc: "2.0",
          id: 2,
          method: "tools/call",
          params: { name: "id.nav", arguments: { op: "neighbors", id: "abc" } },
        },
        token,
      ),
      env,
    );
    expect(callRes.status).toBe(503);
    expect(await callRes.json()).toMatchObject({
      error: { data: { error: "id_nav_unconfigured", status: 503 } },
    });
  });
});
