import { describe, expect, it } from "vitest";
import worker, { McpxBootstrapEntrypoint, type BootstrapMintInput, type Env } from "../src/index";
import { BOOTSTRAP_DEFAULT_TTL_S, BOOTSTRAP_MAX_TTL_S, RESOURCE, type AgentRecord } from "../src/oauth";
import { LAUNCHPAD_CATALOG_SCOPE, LAUNCHPAD_CATALOG_TOOL } from "../src/launchpad-mcp";
import { MemoryKV } from "./memory-kv";

async function sha256Hex(value: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

function makeEnv(kv = new MemoryKV()): { env: Env; kv: MemoryKV } {
  return {
    kv,
    env: {
      BRIDGE_BASE: "https://mcpx-link.example",
      ACCESS_CLIENT_ID: "fixture-id",
      ACCESS_CLIENT_SECRET: "fixture-secret",
      MACHINE_BEARER: "fixture-machine-bearer",
      OAUTH_KV: kv as unknown as KVNamespace,
      ACCESS_AUD: "fixture-aud",
      ACCESS_TEAM_DOMAIN: "fixture.cloudflareaccess.com",
    },
  };
}

function makeEntrypoint(env: Env): McpxBootstrapEntrypoint {
  return new McpxBootstrapEntrypoint({} as ExecutionContext, env);
}

describe("McpxBootstrapEntrypoint.mintBootstrapCode", () => {
  it("mints a hashed bootstrap code, persists agent and boot records in KV, and respects default TTL", async () => {
    const { env, kv } = makeEnv();
    const entrypoint = makeEntrypoint(env);

    const before = Math.floor(Date.now() / 1000);
    const result = await entrypoint.mintBootstrapCode({
      seat: "pm-app-seat",
      scope: "mcpx fleet:read",
      repos: ["developing-today/code"],
      installations: ["5612056"],
      capabilities: ["ns:codedb", "fleet.repo.pulls.list"],
      client_id: "pm-app-cli",
    });
    const after = Math.floor(Date.now() / 1000);

    expect(result.ok).toBe(true);
    if (!result.ok) throw new Error("expected ok result");
    expect(result.status).toBe(201);
    expect(result.body.bootstrap_token).toMatch(/^mcpx_boot_[0-9a-f]{64}$/);
    expect(result.body.expires_in).toBe(BOOTSTRAP_DEFAULT_TTL_S);
    expect(result.body.expires_at).toBeGreaterThanOrEqual(before + BOOTSTRAP_DEFAULT_TTL_S);
    expect(result.body.expires_at).toBeLessThanOrEqual(after + BOOTSTRAP_DEFAULT_TTL_S);
    expect(result.body.agent_id).toMatch(/^agt_[0-9a-f]{24}$/);
    expect(result.body.seat).toBe("pm-app-seat");
    expect(result.body.repos).toEqual(["developing-today/code"]);
    expect(result.body.installations).toEqual(["5612056"]);
    expect(result.body.capabilities).toEqual(["ns:codedb", "fleet.repo.pulls.list"]);
    expect(result.body.scope).toBe("mcpx fleet:read");
    expect(result.body.resource).toBe(RESOURCE);

    const agent = (await kv.get(`agent:${result.body.agent_id}`, "json")) as AgentRecord | null;
    expect(agent).not.toBeNull();
    expect(agent?.status).toBe("active");
    expect(agent?.client_id).toBe("pm-app-cli");
    expect(agent?.seat).toBe("pm-app-seat");

    const bootHash = await sha256Hex(result.body.bootstrap_token);
    const bootRecord = (await kv.get(`boot:${bootHash}`, "json")) as Record<string, unknown> | null;
    expect(bootRecord).not.toBeNull();
    expect(bootRecord?.agent_id).toBe(result.body.agent_id);
    expect(bootRecord?.client_id).toBe("pm-app-cli");
    expect(bootRecord?.used).toBe(false);
    expect(kv.keys().some((k) => k.includes(result.body.bootstrap_token))).toBe(false);
  });

  it("caps ttl_seconds to BOOTSTRAP_MAX_TTL_S and allows custom agent_id", async () => {
    const { env, kv } = makeEnv();
    const entrypoint = makeEntrypoint(env);

    const result = await entrypoint.mintBootstrapCode({
      seat: "capped-seat",
      agent_id: "agt_custom_01",
      ttl_seconds: 99_999,
    });

    expect(result.ok).toBe(true);
    if (!result.ok) throw new Error("expected ok result");
    expect(result.body.expires_in).toBe(BOOTSTRAP_MAX_TTL_S);
    expect(result.body.agent_id).toBe("agt_custom_01");
    expect(await kv.get("agent:agt_custom_01", "json")).not.toBeNull();
  });

  it("returns 400 validation errors without writing to KV", async () => {
    const cases: Array<{ name: string; input: unknown; expectedError: string }> = [
      { name: "missing seat", input: { seat: "" }, expectedError: "invalid_request" },
      { name: "invalid scope", input: { seat: "s1", scope: "bogus:scope" }, expectedError: "invalid_scope" },
      { name: "bad ttl", input: { seat: "s1", ttl_seconds: 0 }, expectedError: "invalid_request" },
      { name: "non-integer ttl", input: { seat: "s1", ttl_seconds: 12.5 }, expectedError: "invalid_request" },
      {
        name: "bad resource",
        input: { seat: "s1", resource: "https://evil.example/mcp" },
        expectedError: "invalid_target",
      },
      {
        name: "mismatched launchpad grant",
        input: { seat: "s1", scope: LAUNCHPAD_CATALOG_SCOPE, capabilities: [] },
        expectedError: "invalid_scope",
      },
      {
        name: "mismatched launchpad tool without scope",
        input: { seat: "s1", scope: "mcpx", capabilities: [LAUNCHPAD_CATALOG_TOOL] },
        expectedError: "invalid_scope",
      },
      { name: "non-object runtime input", input: null, expectedError: "invalid_request" },
    ];

    for (const tc of cases) {
      const { env, kv } = makeEnv();
      const entrypoint = makeEntrypoint(env);
      const res = await entrypoint.mintBootstrapCode(tc.input as BootstrapMintInput);
      expect(res.ok, tc.name).toBe(false);
      if (res.ok) throw new Error(`expected failure for ${tc.name}`);
      expect(res.status, tc.name).toBe(400);
      expect(res.error, tc.name).toBe(tc.expectedError);
      expect(res.error_description.length, tc.name).toBeGreaterThan(0);
      expect(kv.keys(), tc.name).toHaveLength(0);
    }
  });

  it("maps unexpected KV write failures to 500 server_error", async () => {
    const { env } = makeEnv();
    env.OAUTH_KV = {
      put: async () => {
        throw new Error("kv unavailable");
      },
    } as unknown as KVNamespace;
    const entrypoint = makeEntrypoint(env);

    const res = await entrypoint.mintBootstrapCode({ seat: "kv-fail-seat" });
    expect(res).toEqual({
      ok: false,
      status: 500,
      error: "server_error",
      error_description: "kv unavailable",
    });
  });

  it("keeps public POST /oauth/bootstrap/mint gated by owner Cloudflare Access JWT and exposes no RPC HTTP route", async () => {
    const { env, kv } = makeEnv();

    const noJwt = await worker.fetch(
      new Request("https://mcpx.security.cab/oauth/bootstrap/mint", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ seat: "public-attempt" }),
      }),
      env,
    );
    expect(noJwt.status).toBe(403);
    const body = (await noJwt.json()) as { error: string };
    expect(body.error).toBe("access_denied");

    for (const path of ["/McpxBootstrapEntrypoint", "/mintBootstrapCode", "/rpc/mintBootstrapCode"]) {
      const res = await worker.fetch(
        new Request(`https://mcpx.security.cab${path}`, {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ seat: "public-attempt" }),
        }),
        env,
      );
      expect(res.status, path).toBe(404);
    }
    expect(kv.keys()).toHaveLength(0);
  });
});
