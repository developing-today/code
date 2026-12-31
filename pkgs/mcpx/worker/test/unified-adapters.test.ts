import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import { handleManagedMcp, MANAGED_RESOURCE, type PmManagedAuthorityBinding } from "../src/managed-mcp";
import { sha256Hex, type TokenRecord } from "../src/oauth";
import { scrubSecrets } from "../src/upstream-registry";

const MANAGED_TOKEN = `pmat_${"a".repeat(43)}`;
const OAUTH_TOKEN = "oauth-test-unified-token-0001";
const TEST_KEK_B64 = btoa(String.fromCharCode(...new Uint8Array(32).fill(7)));

function createMemoryKv(): KVNamespace & { store: Map<string, string> } {
  const store = new Map<string, string>();
  return {
    store,
    async get(key: string, type?: string) {
      const val = store.get(key) ?? null;
      if (val === null) return null;
      return type === "json" ? JSON.parse(val) : val;
    },
    async put(key: string, value: string) {
      store.set(key, value);
    },
    async delete(key: string) {
      store.delete(key);
    },
    async list(opts?: { prefix?: string }) {
      const prefix = opts?.prefix ?? "";
      const keys = [...store.keys()].filter((k) => k.startsWith(prefix)).map((name) => ({ name }));
      return { keys, list_complete: true, cacheStatus: null };
    },
    async getWithMetadata() {
      return { value: null, metadata: null, cacheStatus: null };
    },
  } as unknown as KVNamespace & { store: Map<string, string> };
}

async function seedOAuthToken(
  kv: KVNamespace,
  rawToken: string,
  overrides: Partial<TokenRecord>,
): Promise<void> {
  const now = Math.floor(Date.now() / 1000);
  const record: TokenRecord = {
    client_id: "client-unified-01",
    agent_id: "agent-unified-01",
    seat: "admin",
    resource: MANAGED_RESOURCE,
    scope: "atlas:read cf:read turso:read git:replica:read id:read launchpad:read",
    repos: [],
    installations: [],
    capabilities: [],
    family_id: "fam-01",
    issued_at: now,
    expires_at: now + 3600,
    ...overrides,
  };
  const hash = await sha256Hex(rawToken);
  await kv.put(`at:${hash}`, JSON.stringify(record));
}

function makeEnv(kv: KVNamespace, overrides: Partial<Env> = {}): Env {
  return {
    OAUTH_KV: kv,
    ACCESS_AUD: "test-aud",
    ACCESS_TEAM_DOMAIN: "test.cloudflareaccess.com",
    BRIDGE_BASE: "",
    ACCESS_CLIENT_ID: "",
    ACCESS_CLIENT_SECRET: "",
    MACHINE_BEARER: "machine-secret-token-xyz",
    ID_KEY_VAULT_KEK: TEST_KEK_B64,
    ATLAS_SEARCH_BASE: "https://atlas.example.test",
    ATLAS_SEARCH_TOKEN: "atlas-secret-tok-1234",
    CF_API_TOKEN: "cf-secret-tok-5678",
    CF_ACCOUNT_ID: "acct-001",
    CF_API_BASE: "https://cf-mock.example.test/client/v4",
    TURSO_PLATFORM_API_TOKEN: "turso-secret-tok-9012",
    TURSO_ORG: "dezren39",
    TURSO_API_BASE: "https://turso-mock.example.test",
    LAUNCHPAD_ORIGIN: "https://id-launchpad.developing-today.workers.dev",
    ...overrides,
  };
}

const MANAGED_CLIENT_A = "mcpx_0123456789abcdef0123456789abcdef";
const MANAGED_CLIENT_B = "mcpx_fedcba9876543210fedcba9876543210";

function makeAuthority(
  tools: Array<{ alias: string; tool: string; params: string[] }>,
  clientId: string | null = MANAGED_CLIENT_A,
): PmManagedAuthorityBinding {
  return {
    async exchange() {
      return { ok: false, reason: "invalid_client" };
    },
    async discover() {
      return { ok: true, aliases: tools.map((t) => t.alias), tools };
    },
    async authorize(_token, _resource, alias, args) {
      const match = tools.find((t) => t.alias === alias);
      if (!match) return { ok: false, reason: "not_allowed" };
      const argObj =
        args && typeof args === "object" && !Array.isArray(args) ? (args as Record<string, unknown>) : {};
      return {
        ok: true,
        ...(clientId !== null ? { clientId } : {}),
        alias: match.alias,
        tool: match.tool,
        args: argObj,
      };
    },
  };
}

function rpcReq(method: string, params: Record<string, unknown>, bearer: string): Request {
  return new Request(MANAGED_RESOURCE, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      authorization: `Bearer ${bearer}`,
    },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
}

describe("unified M2 + M3 adapter wiring", () => {
  const originalFetch = globalThis.fetch;

  beforeEach(() => {
    vi.restoreAllMocks();
  });

  afterEach(() => {
    globalThis.fetch = originalFetch;
  });

  function installMockUpstreams() {
    globalThis.fetch = vi.fn(async (input: RequestInfo | URL) => {
      const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
      if (url.startsWith("https://atlas.example.test/mcp")) {
        return new Response(
          JSON.stringify({
            jsonrpc: "2.0",
            id: 1,
            result: {
              structuredContent: { hits: [{ id: "doc-1", score: 0.99 }] },
              content: [{ type: "text", text: "ok" }],
            },
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.startsWith("https://cf-mock.example.test/client/v4/zones")) {
        return new Response(
          JSON.stringify({ success: true, result: [{ id: "z-1", name: "security.cab" }] }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.startsWith("https://turso-mock.example.test/v1/organizations/dezren39/databases")) {
        return new Response(
          JSON.stringify({ databases: [{ Name: "fleet-queue" }] }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      if (url.startsWith("https://git.security.cab/api/v1/repos")) {
        return new Response(
          JSON.stringify([{ full_name: "developing-today/code" }]),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      throw new Error(`Unexpected fetch URL: ${url}`);
    }) as typeof fetch;
  }

  it("discovers and calls every namespace through OAuth /mcp and auto-provisions real Ed25519 identity", async () => {
    installMockUpstreams();
    const kv = createMemoryKv();
    const env = makeEnv(kv);
    await seedOAuthToken(kv, OAUTH_TOKEN, {});

    // tools/list returns all wired namespaces
    const listRes = await worker.fetch(rpcReq("tools/list", {}, OAUTH_TOKEN), env);
    expect(listRes.status).toBe(200);
    const listBody = (await listRes.json()) as { result: { tools: Array<{ name: string }> } };
    const names = new Set(listBody.result.tools.map((t) => t.name));
    expect(names.has("atlas.search")).toBe(true);
    expect(names.has("cf.zones.list")).toBe(true);
    expect(names.has("turso.databases.list")).toBe(true);
    expect(names.has("git.replica.repos.list")).toBe(true);
    expect(names.has("id.whoami")).toBe(true);
    expect(names.has("launchpad.auth.status")).toBe(true);
    // Write tools excluded without write scope
    expect(names.has("cf.dns.create")).toBe(false);
    expect(names.has("turso.databases.create")).toBe(false);

    // Call each namespace
    const atlasRes = await worker.fetch(
      rpcReq("tools/call", { name: "atlas.search", arguments: { query: "mcpx" } }, OAUTH_TOKEN),
      env,
    );
    expect(atlasRes.status).toBe(200);

    const cfRes = await worker.fetch(
      rpcReq("tools/call", { name: "cf.zones.list", arguments: {} }, OAUTH_TOKEN),
      env,
    );
    expect(cfRes.status).toBe(200);

    const tursoRes = await worker.fetch(
      rpcReq("tools/call", { name: "turso.databases.list", arguments: {} }, OAUTH_TOKEN),
      env,
    );
    expect(tursoRes.status).toBe(200);

    const gitRes = await worker.fetch(
      rpcReq("tools/call", { name: "git.replica.repos.list", arguments: {} }, OAUTH_TOKEN),
      env,
    );
    expect(gitRes.status).toBe(200);

    // Auto-provision Ed25519 user graph ID via id.whoami
    const idRes = await worker.fetch(
      rpcReq("tools/call", { name: "id.whoami", arguments: {} }, OAUTH_TOKEN),
      env,
    );
    expect(idRes.status).toBe(200);
    const idBody = (await idRes.json()) as { result: { structuredContent: Record<string, unknown> } };
    const idText = JSON.stringify(idBody);
    expect(idBody.result.structuredContent["public_id"]).toMatch(/^u-[0-9a-f]{64}$/);
    expect(idBody.result.structuredContent["public_hex"]).toMatch(/^[0-9a-f]{64}$/);
    expect(idText).not.toContain("wrapped_seed");
    expect(idText).not.toContain("private");
    expect(idText).not.toContain(TEST_KEK_B64);

    // Stored KV record is envelope-encrypted with no plaintext seed
    const storedRaw = kv.store.get("id_key:client-unified-01");
    expect(storedRaw).toBeDefined();
    const stored = JSON.parse(storedRaw!) as Record<string, unknown>;
    expect(stored["public_id"]).toBe(idBody.result.structuredContent["public_id"]);
    expect(stored["wrapped_seed_b64"]).toBeTypeOf("string");
    expect(stored["iv_b64"]).toBeTypeOf("string");

    // launchpad.auth.status reuses the exact same provisioned identity
    const lpRes = await worker.fetch(
      rpcReq("tools/call", { name: "launchpad.auth.status", arguments: {} }, OAUTH_TOKEN),
      env,
    );
    expect(lpRes.status).toBe(200);
    const lpBody = (await lpRes.json()) as { result: { structuredContent: { public_id: string } } };
    expect(lpBody.result.structuredContent.public_id).toBe(idBody.result.structuredContent["public_id"]);
  });

  it("discovers and calls every namespace through managed-mcp (pmat_*)", async () => {
    installMockUpstreams();
    const kv = createMemoryKv();
    const env = makeEnv(kv);
    const authority = makeAuthority([
      { alias: "atlas_all", tool: "atlas.*", params: [] },
      { alias: "cf_all", tool: "cf.*", params: [] },
      { alias: "turso_all", tool: "turso.*", params: [] },
      { alias: "git_all", tool: "git.replica.*", params: [] },
      { alias: "id_whoami", tool: "id.whoami", params: [] },
      { alias: "lp_status", tool: "launchpad.auth.status", params: [] },
      { alias: "atlas.search", tool: "atlas.search", params: ["query"] },
      { alias: "cf.zones.list", tool: "cf.zones.list", params: [] },
      { alias: "turso.databases.list", tool: "turso.databases.list", params: [] },
      { alias: "git.replica.repos.list", tool: "git.replica.repos.list", params: [] },
    ]);

    const listRes = await handleManagedMcp(rpcReq("tools/list", {}, MANAGED_TOKEN), MANAGED_TOKEN, authority, env);
    expect(listRes.status).toBe(200);
    const listBody = (await listRes.json()) as { result: { tools: Array<{ name: string }> } };
    const names = new Set(listBody.result.tools.map((t) => t.name));
    expect(names.has("atlas.search")).toBe(true);
    expect(names.has("cf.zones.list")).toBe(true);
    expect(names.has("turso.databases.list")).toBe(true);
    expect(names.has("git.replica.repos.list")).toBe(true);
    expect(names.has("id_whoami")).toBe(true);
    expect(names.has("lp_status")).toBe(true);

    for (const [name, args] of [
      ["atlas.search", { query: "fleet" }],
      ["cf.zones.list", {}],
      ["turso.databases.list", {}],
      ["git.replica.repos.list", {}],
      ["id_whoami", {}],
      ["lp_status", {}],
    ] as const) {
      const res = await handleManagedMcp(
        rpcReq("tools/call", { name, arguments: args }, MANAGED_TOKEN),
        MANAGED_TOKEN,
        authority,
        env,
      );
      expect(res.status, `managed call ${name}`).toBe(200);
    }

    const idKey = kv.store.get(`id_key:${MANAGED_CLIENT_A}`);
    expect(idKey).toBeDefined();
    expect(kv.store.get("id_key:pm-managed")).toBeUndefined();
  });

  it("isolates per-client Ed25519 keys across managed clients and rejects missing or pm-managed sentinel clientId [oracle: id-key-vault.ts per-client custody invariant]", async () => {
    const kv = createMemoryKv();
    const env = makeEnv(kv);
    const tools = [
      { alias: "id_whoami", tool: "id.whoami", params: [] },
      { alias: "lp_status", tool: "launchpad.auth.status", params: [] },
    ];

    const authA = makeAuthority(tools, MANAGED_CLIENT_A);
    const authB = makeAuthority(tools, MANAGED_CLIENT_B);
    const authMissing = makeAuthority(tools, null);
    const authEmpty = makeAuthority(tools, "");
    const authSentinel = makeAuthority(tools, "pm-managed");
    const authSentinelUpper = makeAuthority(tools, "PM-MANAGED");

    const resA = await handleManagedMcp(
      rpcReq("tools/call", { name: "id_whoami", arguments: {} }, MANAGED_TOKEN),
      MANAGED_TOKEN,
      authA,
      env,
    );
    expect(resA.status).toBe(200);
    const bodyA = (await resA.json()) as { result: { structuredContent: { public_id: string } } };

    const resB = await handleManagedMcp(
      rpcReq("tools/call", { name: "id_whoami", arguments: {} }, MANAGED_TOKEN),
      MANAGED_TOKEN,
      authB,
      env,
    );
    expect(resB.status).toBe(200);
    const bodyB = (await resB.json()) as { result: { structuredContent: { public_id: string } } };

    expect(bodyA.result.structuredContent.public_id).toMatch(/^u-[0-9a-f]{64}$/);
    expect(bodyB.result.structuredContent.public_id).toMatch(/^u-[0-9a-f]{64}$/);
    expect(bodyA.result.structuredContent.public_id).not.toBe(bodyB.result.structuredContent.public_id);
    expect(kv.store.get(`id_key:${MANAGED_CLIENT_A}`)).toBeDefined();
    expect(kv.store.get(`id_key:${MANAGED_CLIENT_B}`)).toBeDefined();

    // Missing/empty clientId and shared "pm-managed" sentinel MUST fail closed 403 without writing id_key:pm-managed.
    for (const badAuth of [authMissing, authEmpty, authSentinel, authSentinelUpper]) {
      for (const toolAlias of ["id_whoami", "lp_status"]) {
        const res = await handleManagedMcp(
          rpcReq("tools/call", { name: toolAlias, arguments: {} }, MANAGED_TOKEN),
          MANAGED_TOKEN,
          badAuth,
          env,
        );
        expect(res.status, `${toolAlias} with invalid clientId must be 403`).toBe(403);
      }
    }
    expect(kv.store.get("id_key:pm-managed")).toBeUndefined();
  });

  it("fails closed with 503 <ns>_unconfigured when adapter env vars are missing", async () => {
    const kv = createMemoryKv();
    const env = makeEnv(kv, {
      ATLAS_SEARCH_BASE: undefined,
      ATLAS_SEARCH_TOKEN: undefined,
      CF_API_TOKEN: undefined,
      TURSO_PLATFORM_API_TOKEN: undefined,
      ID_KEY_VAULT_KEK: undefined,
    });
    await seedOAuthToken(kv, OAUTH_TOKEN, {});

    for (const [tool, expectedError] of [
      ["atlas.search", "atlas_unconfigured"],
      ["cf.zones.list", "cf_unconfigured"],
      ["turso.databases.list", "turso_unconfigured"],
    ] as const) {
      const res = await worker.fetch(
        rpcReq("tools/call", { name: tool, arguments: tool === "atlas.search" ? { query: "x" } : {} }, OAUTH_TOKEN),
        env,
      );
      expect(res.status, `${tool} status`).toBe(503);
      const body = (await res.json()) as { error: { data: { error: string } } };
      expect(body.error.data.error).toBe(expectedError);
    }
  });

  it("rejects calls with missing scope and preserves legacy launchpad/id grant isolation", async () => {
    const kv = createMemoryKv();
    const env = makeEnv(kv);
    await seedOAuthToken(kv, "legacy-tok", {
      scope: "launchpad:catalog:read id:nav:read",
      capabilities: ["launchpad.catalog.search", "id.nav"],
      launchpad_owner_grant: true,
      id_owner_grant: true,
    });

    // Legacy token sees catalog/nav only, NOT id.whoami or launchpad.auth.status
    const listRes = await worker.fetch(rpcReq("tools/list", {}, "legacy-tok"), env);
    expect(listRes.status).toBe(200);
    const listBody = (await listRes.json()) as { result: { tools: Array<{ name: string }> } };
    const names = new Set(listBody.result.tools.map((t) => t.name));
    expect(names.has("launchpad.catalog.search")).toBe(true);
    expect(names.has("id.nav")).toBe(true);
    expect(names.has("id.whoami")).toBe(false);
    expect(names.has("launchpad.auth.status")).toBe(false);

    // Calling unauthorized namespaces returns 403
    for (const tool of ["atlas.search", "cf.zones.list", "turso.databases.list", "id.whoami", "launchpad.auth.status"]) {
      const res = await worker.fetch(rpcReq("tools/call", { name: tool, arguments: {} }, "legacy-tok"), env);
      expect(res.status, `${tool} must be 403`).toBe(403);
    }
  });

  it("scrubs all M2 + M3 secret env keys centrally", () => {
    const env = {
      ATLAS_SEARCH_TOKEN: "sec-atlas-1111",
      CF_API_TOKEN: "sec-cf-2222",
      TURSO_PLATFORM_API_TOKEN: "sec-turso-3333",
      TURSO_FLEET_QUEUE_TOKEN: "sec-turso-fq-4444",
      TURSO_ATLAS_RO_TOKEN: "sec-turso-ar-5555",
      TURSO_SQL_TOKEN: "sec-turso-sql-6666",
      ID_KEY_VAULT_KEK: "sec-kek-7777",
    };
    const text = Object.values(env).join(" ");
    const scrubbed = scrubSecrets(text, env);
    for (const val of Object.values(env)) {
      expect(scrubbed).not.toContain(val);
    }
  });
});
