import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { renderMultiArchInstallerScript, matchPublicEnrollLinkPath } from "../src/enroll-links.ts";
import { renderHostsPage } from "../src/hosts-ui.ts";
import { renderPoolsPage } from "../src/pools-ui.ts";
import { renderEnrollPage } from "../src/enroll-ui.ts";
import { safeReturnPath } from "../src/oauth-pkce.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";

const OWNER: ResolvedPrincipal = {
  accountId: "acc-owner",
  bindingId: "bind-owner",
  providerSub: "sub-owner",
  issuer: "https://accounts.google.com",
  roles: ["owner"],
  authMethod: "google",
} as ResolvedPrincipal;

const CAN_MANAGE = { canManage: (p: ResolvedPrincipal) => p.roles.includes("owner") };

test("oracle: multi-arch shortlink installer detects linux/darwin & x86_64/arm64, enforces requirements, verifies sha256, and runs fleet enroll", () => {
  const script = renderMultiArchInstallerScript(
    {
      slug: "gpu-box",
      kind: "host",
      label: "GPU Box",
      clientNamePrefix: "gpu",
      scopes: ["mcpx", "hosts:read"],
      expectedCapabilities: ["shell", "gpu"],
      disallowExtraCapabilities: false,
      autoPools: ["gpu-pool"],
      systemReqs: { min_ram_mb: 4096, min_disk_gb: 20, required_bins: ["git"], allowed_arches: ["x86_64", "aarch64"] },
      maxUses: 5,
      usesCount: 0,
      expiresAt: 9999999999,
      revokedAt: null,
      createdAt: 1,
      curlUrl: "https://mcpx.security.cab/e/gpu-box",
      browserUrl: "https://pm.security.cab/e/gpu-box",
      curlCommand: "curl -fsSL https://mcpx.security.cab/e/gpu-box | sh",
    },
    "https://mcpx.security.cab",
  );
  expect(script).toContain("#!/bin/sh");
  expect(script).toContain('x86_64|amd64) ARCH="x86_64"');
  expect(script).toContain('aarch64|arm64) ARCH="aarch64"');
  expect(script).toContain("MIN_RAM_MB=4096");
  expect(script).toContain("MIN_DISK_GB=20");
  expect(script).toContain("SHA-256 mismatch");
  expect(script).toContain("--host");
  expect(script).toContain("host connect --autosync --once");
  expect(matchPublicEnrollLinkPath("/e/gpu-box")).toEqual({ slug: "gpu-box", redeem: false });
  expect(matchPublicEnrollLinkPath("/e/gpu-box/redeem")).toEqual({ slug: "gpu-box", redeem: true });
});

test("oracle: /settings/{hosts,pools,enroll} UI pages enforce nonce CSP, zero innerHTML, zero web storage, and camera QR button", async () => {
  const origin = "https://pm.security.cab";
  const pages = [
    renderHostsPage(new Request(`${origin}/settings/hosts`), OWNER, CAN_MANAGE, origin),
    renderPoolsPage(new Request(`${origin}/settings/pools`), OWNER, CAN_MANAGE, origin),
    renderEnrollPage(new Request(`${origin}/settings/enroll?user_code=ABCD-EFGH`), OWNER, CAN_MANAGE, origin),
  ];
  for (const res of pages) {
    expect(res.status).toBe(200);
    expect(res.headers.get("cache-control")).toBe("no-store");
    const csp = res.headers.get("content-security-policy") ?? "";
    expect(csp).toContain("default-src 'none'");
    expect(csp).toContain("script-src 'nonce-");
    const html = await res.text();
    expect(html).not.toMatch(/\.innerHTML\s*=/);
    expect(html).not.toMatch(/\.outerHTML\s*=/);
    expect(html).not.toMatch(/insertAdjacentHTML/);
    expect(html).not.toContain("localStorage");
    expect(html).not.toContain("sessionStorage");
    expect(html).not.toContain("indexedDB");
  }
  const enrollHtml = await renderEnrollPage(
    new Request(`${origin}/settings/enroll?user_code=ABCD-EFGH`),
    OWNER,
    CAN_MANAGE,
    origin,
  ).text();
  expect(enrollHtml).toContain("Scan QR with camera");
  expect(enrollHtml).toContain("getUserMedia");
  expect(enrollHtml).toContain("ABCD-EFGH");

  expect(safeReturnPath("/settings/hosts")).toBe("/settings/hosts");
  expect(safeReturnPath("/settings/pools")).toBe("/settings/pools");
  expect(safeReturnPath("/settings/enroll")).toBe("/settings/enroll");

  const workerSrc = readFileSync(fileURLToPath(new URL("../src/worker.ts", import.meta.url).href), "utf8");
  expect(workerSrc).not.toContain("cloudflare:workers");
});

test("oracle: normalizeHostConfig validates allowAsHost, expectedCapabilities, disallowExtraCapabilities, autoPools, and rejects non-boolean flags fail-closed", async () => {
  const { normalizeHostConfig } = await import("../src/mcpx-host-config.ts");
  expect(
    normalizeHostConfig({
      allowAsHost: true,
      expectedCapabilities: ["shell", "opencode", "shell"],
      disallowExtraCapabilities: true,
      autoPools: ["builders"],
    }),
  ).toEqual({
    allowAsHost: true,
    expectedCapabilities: ["shell", "opencode"],
    disallowExtraCapabilities: true,
    autoPools: ["builders"],
  });
  expect(normalizeHostConfig({ expectedCapabilities: ["../bad"] })).toBeNull();
  expect(normalizeHostConfig({ expectedCapabilities: null })).toBeNull();
  expect(normalizeHostConfig({ autoPools: null })).toBeNull();
  expect(normalizeHostConfig({ allowAsHost: "yes" })).toBeNull();
  expect(normalizeHostConfig({ allow_as_host: 1 })).toBeNull();
  expect(normalizeHostConfig({ allowAsHost: null })).toBeNull();
  expect(normalizeHostConfig({ disallowExtraCapabilities: 1 })).toBeNull();
  expect(normalizeHostConfig({ disallow_extra_capabilities: "true" })).toBeNull();
  expect(normalizeHostConfig({ disallowExtraCapabilities: null })).toBeNull();
  expect(normalizeHostConfig({ allowAsHost: true, allow_as_host: false })).toBeNull();
  expect(normalizeHostConfig(null)).toBeNull();
});

test("oracle: P0-1 handleHostsPoolsAdmin requires FLEET_HOSTS_TOKEN (never falls back to FLEET_SECRETS_DOOR_TOKEN), prefers FLEET_HOSTED binding, and allows bodyless DELETE", async () => {
  const { handleHostsPoolsAdmin } = await import("../src/hosts-admin.ts");
  const origin = "https://pm.security.cab";
  const originalFetch = globalThis.fetch;
  let globalCalls = 0;
  globalThis.fetch = (async () => {
    globalCalls++;
    return new Response(JSON.stringify({ ok: true, via: "global" }), { status: 200 });
  }) as unknown as typeof fetch;

  try {
    // Missing FLEET_HOSTS_TOKEN must fail closed 503 even if FLEET_SECRETS_DOOR_TOKEN is present on env!
    const envOnlyDoor = {
      FLEET_HOSTED_BASE: "https://fleet.example.test",
      FLEET_SECRETS_DOOR_TOKEN: "wrong-door-token",
    } as unknown as Parameters<typeof handleHostsPoolsAdmin>[4];
    const unconfigured = await handleHostsPoolsAdmin(
      new Request(`${origin}/api/hosts`),
      OWNER,
      CAN_MANAGE,
      origin,
      envOnlyDoor,
    );
    expect(unconfigured.status).toBe(503);
    expect(await unconfigured.json()).toEqual({ error: "hosts_admin_unconfigured" });
    expect(globalCalls).toBe(0);

    // Prefer FLEET_HOSTED Service Binding when present, sending Bearer FLEET_HOSTS_TOKEN
    const bindingCalls: Array<{
      url: string;
      method?: string;
      auth?: string | null;
      contentType?: string | null;
      body?: RequestInit["body"];
    }> = [];
    const fleetHostedBinding = {
      fetch: async (input: RequestInfo | URL, init?: RequestInit) => {
        const hdrs = new Headers(init?.headers);
        bindingCalls.push({
          url: String(input),
          method: init?.method,
          auth: hdrs.get("authorization"),
          contentType: hdrs.get("content-type"),
          body: init?.body,
        });
        return new Response(JSON.stringify({ ok: true, via: "service-binding" }), { status: 200 });
      },
    };
    const env = {
      FLEET_HOSTED_BASE: "https://fleet.example.test",
      FLEET_HOSTS_TOKEN: "hosts-door-token-fixture",
      FLEET_HOSTED: fleetHostedBinding,
    };

    const getRes = await handleHostsPoolsAdmin(new Request(`${origin}/api/hosts`), OWNER, CAN_MANAGE, origin, env);
    expect(getRes.status).toBe(200);
    expect(await getRes.json()).toEqual({ ok: true, via: "service-binding" });
    expect(globalCalls).toBe(0);

    // Bodyless DELETE succeeds with Origin + x-pm-mcpx-admin: 1 + same-origin sec-fetch-site and passes body: undefined
    const delOk = await handleHostsPoolsAdmin(
      new Request(`${origin}/api/pools/builders/members/amd-6`, {
        method: "DELETE",
        headers: { origin, "x-pm-mcpx-admin": "1", "sec-fetch-site": "same-origin" },
      }),
      OWNER,
      CAN_MANAGE,
      origin,
      env,
    );
    expect(delOk.status).toBe(200);

    const delPoolOk = await handleHostsPoolsAdmin(
      new Request(`${origin}/api/pools/builders`, {
        method: "DELETE",
        headers: { origin, "x-pm-mcpx-admin": "1", "sec-fetch-site": "same-origin" },
      }),
      OWNER,
      CAN_MANAGE,
      origin,
      env,
    );
    expect(delPoolOk.status).toBe(200);

    // DELETE with non-JSON content-type is still rejected (403)
    const delBadCt = await handleHostsPoolsAdmin(
      new Request(`${origin}/api/pools/builders`, {
        method: "DELETE",
        headers: { origin, "x-pm-mcpx-admin": "1", "content-type": "text/plain" },
      }),
      OWNER,
      CAN_MANAGE,
      origin,
      env,
    );
    expect(delBadCt.status).toBe(403);

    // POST without application/json content-type is rejected (403)
    const postBadCt = await handleHostsPoolsAdmin(
      new Request(`${origin}/api/pools`, {
        method: "POST",
        headers: { origin, "x-pm-mcpx-admin": "1" },
        body: "{}",
      }),
      OWNER,
      CAN_MANAGE,
      origin,
      env,
    );
    expect(postBadCt.status).toBe(403);

    // Cross-site sec-fetch-site is rejected (403)
    const crossSite = await handleHostsPoolsAdmin(
      new Request(`${origin}/api/pools/builders`, {
        method: "DELETE",
        headers: { origin, "x-pm-mcpx-admin": "1", "sec-fetch-site": "cross-site" },
      }),
      OWNER,
      CAN_MANAGE,
      origin,
      env,
    );
    expect(crossSite.status).toBe(403);

    expect(bindingCalls).toEqual([
      {
        url: "https://fleet.example.test/v1/hosts",
        method: "GET",
        auth: "Bearer hosts-door-token-fixture",
        contentType: null,
        body: undefined,
      },
      {
        url: "https://fleet.example.test/v1/pools/builders/members/amd-6",
        method: "DELETE",
        auth: "Bearer hosts-door-token-fixture",
        contentType: null,
        body: undefined,
      },
      {
        url: "https://fleet.example.test/v1/pools/builders",
        method: "DELETE",
        auth: "Bearer hosts-door-token-fixture",
        contentType: null,
        body: undefined,
      },
    ]);
  } finally {
    globalThis.fetch = originalFetch;
  }
});

test("oracle: P0-1 handleEnrollDeviceAdmin validates and forwards all 5 device approval override fields to env.MCPX", async () => {
  const { handleEnrollDeviceAdmin, ENROLL_DEVICE_API_PATH } = await import("../src/hosts-admin.ts");
  const origin = "https://pm.security.cab";
  const forwarded: unknown[] = [];
  const mcpx = {
    async approveDeviceCode(input: unknown) {
      forwarded.push(input);
      return { ok: true, status: 200, user_code: "ABCD-EFGH", agent_id: "agent-1" };
    },
  };

  const okRes = await handleEnrollDeviceAdmin(
    new Request(`${origin}${ENROLL_DEVICE_API_PATH}`, {
      method: "POST",
      headers: { origin, "x-pm-mcpx-admin": "1", "content-type": "application/json", "sec-fetch-site": "same-origin" },
      body: JSON.stringify({
        user_code: "ABCD-EFGH",
        decision: "approve",
        scope: "mcpx hosts:read hosts:write",
        ttl_seconds: 86400,
        expected_capabilities: ["shell", "opencode", "shell"],
        disallow_extra_capabilities: true,
        auto_pools: ["builders"],
      }),
    }),
    OWNER,
    CAN_MANAGE,
    origin,
    mcpx,
  );
  expect(okRes.status).toBe(200);
  expect(forwarded).toEqual([
    {
      user_code: "ABCD-EFGH",
      approved_by: `pm:${OWNER.accountId}`,
      ttl_seconds: 86400,
      scope: "mcpx hosts:read hosts:write",
      expected_capabilities: ["shell", "opencode"],
      disallow_extra_capabilities: true,
      auto_pools: ["builders"],
    },
  ]);

  // Invalid override payloads fail closed with 400 before invoking RPC
  for (const badPayload of [
    { user_code: "ABCD-EFGH", ttl_seconds: -5 },
    { user_code: "ABCD-EFGH", expected_capabilities: ["../bad"] },
    { user_code: "ABCD-EFGH", disallow_extra_capabilities: "yes" },
    { user_code: "ABCD-EFGH", auto_pools: ["bad pool"] },
  ]) {
    const badRes = await handleEnrollDeviceAdmin(
      new Request(`${origin}${ENROLL_DEVICE_API_PATH}`, {
        method: "POST",
        headers: { origin, "x-pm-mcpx-admin": "1", "content-type": "application/json" },
        body: JSON.stringify(badPayload),
      }),
      OWNER,
      CAN_MANAGE,
      origin,
      mcpx,
    );
    expect(badRes.status).toBe(400);
  }
  expect(forwarded).toHaveLength(1);
});

test("oracle: handleEnrollDeviceAdmin enforces MAX_DEVICE_APPROVAL_TTL_SECONDS (86400s), canonical AuthZ scopes, fail-closed decision, 32 KiB body bound, and top-level key allowlist", async () => {
  const { handleEnrollDeviceAdmin, ENROLL_DEVICE_API_PATH, MAX_DEVICE_APPROVAL_TTL_SECONDS } = await import(
    "../src/hosts-admin.ts"
  );
  const { MAX_AUTHZ_SCOPES } = await import("../../../pkgs/hosted-primitives/src/authz.ts");
  const origin = "https://pm.security.cab";
  expect(MAX_DEVICE_APPROVAL_TTL_SECONDS).toBe(86400);

  const approved: unknown[] = [];
  const denied: string[] = [];
  const mcpx = {
    async approveDeviceCode(input: unknown) {
      approved.push(input);
      return { ok: true, status: 200, user_code: "ABCD-EFGH", agent_id: "agent-1" };
    },
    async denyDeviceCode(code: string) {
      denied.push(code);
      return { ok: true, status: 200, user_code: code };
    },
  };
  const postRaw = (rawBody: string) =>
    handleEnrollDeviceAdmin(
      new Request(`${origin}${ENROLL_DEVICE_API_PATH}`, {
        method: "POST",
        headers: {
          origin,
          "x-pm-mcpx-admin": "1",
          "content-type": "application/json",
          "sec-fetch-site": "same-origin",
        },
        body: rawBody,
      }),
      OWNER,
      CAN_MANAGE,
      origin,
      mcpx,
    );
  const post = (payload: unknown) => postRaw(JSON.stringify(payload));

  // 1. Valid boundaries: ttl_seconds=86400, canonical + tenant:<id> scope (normalized/deduped), decision=approve/undefined/deny
  const okExactCap = await post({
    user_code: "ABCD-EFGH",
    ttl_seconds: MAX_DEVICE_APPROVAL_TTL_SECONDS,
    scope: "  fleet:read   hosts:read\tfleet:read  tenant:org-42 ",
  });
  expect(okExactCap.status).toBe(200);
  expect(approved.at(-1)).toEqual({
    user_code: "ABCD-EFGH",
    approved_by: `pm:${OWNER.accountId}`,
    ttl_seconds: 86400,
    scope: "fleet:read hosts:read tenant:org-42",
  });

  const okApproveExplicit = await post({ user_code: "ABCD-EFGH", decision: "approve" });
  expect(okApproveExplicit.status).toBe(200);
  const okDeny = await post({ user_code: "ABCD-EFGH", decision: "deny" });
  expect(okDeny.status).toBe(200);
  expect(approved).toHaveLength(2);
  expect(denied).toEqual(["ABCD-EFGH"]);

  // 2. Blocking #1: ttl_seconds upper bound (>86400) & invalid numeric values fail closed 400 with 0 RPC calls
  for (const badTtl of [0, -1, 1.5, 86401, 365 * 86400 + 1, Number.MAX_SAFE_INTEGER, "86400", null]) {
    const res = await post({ user_code: "ABCD-EFGH", ttl_seconds: badTtl });
    expect(res.status).toBe(400);
    expect(await res.json()).toEqual({ error: "invalid_device_approval_params" });
  }

  // 3. Blocking #2: wildcard, unknown, empty, >1024-char, >MAX_AUTHZ_SCOPES-token, and non-string scopes fail closed 400
  const overMaxScopeTokens = Array.from({ length: MAX_AUTHZ_SCOPES + 1 }, () => "mcpx").join(" ");
  expect(overMaxScopeTokens.length).toBeLessThanOrEqual(1024);
  const overMaxScopeChars = "mcpx " + "fleet:read ".repeat(100);
  expect(overMaxScopeChars.length).toBeGreaterThan(1024);
  for (const badScope of [
    "*",
    "tenant:*",
    "mcpx tenant:*",
    "fleet:read unknown:scope",
    "tenant:../escape",
    "",
    "   \t\n ",
    overMaxScopeChars,
    overMaxScopeTokens,
    123,
    null,
    ["mcpx"],
  ]) {
    const res = await post({ user_code: "ABCD-EFGH", scope: badScope });
    expect(res.status).toBe(400);
    expect(await res.json()).toEqual({ error: "invalid_device_approval_params" });
  }

  // 4. Blocking #3: unrecognized decision values fail closed 400 with 0 approve OR deny RPC calls
  for (const badDecision of ["reject", "DENY", "APPROVE", "cancel", false, true, 123, "", null, {}]) {
    const res = await post({ user_code: "ABCD-EFGH", decision: badDecision });
    expect(res.status).toBe(400);
    expect(await res.json()).toEqual({ error: "invalid_device_approval_params" });
  }

  // 5. Hardening #4: unknown top-level keys (including __proto__) and oversized (>32 KiB) / non-object bodies fail closed
  for (const badRaw of [
    JSON.stringify({ user_code: "ABCD-EFGH", approved_by: "attacker" }),
    JSON.stringify({ user_code: "ABCD-EFGH", unexpected_key: true }),
    '{"__proto__":{"admin":true},"user_code":"ABCD-EFGH"}',
  ]) {
    const res = await postRaw(badRaw);
    expect(res.status).toBe(400);
    expect(await res.json()).toEqual({ error: "invalid_device_approval_params" });
  }

  const oversizedBody = JSON.stringify({ user_code: "ABCD-EFGH", scope: "a".repeat(33 * 1024) });
  expect(new TextEncoder().encode(oversizedBody).byteLength).toBeGreaterThan(32 * 1024);
  const overRes = await postRaw(oversizedBody);
  expect(overRes.status).toBe(400);
  expect(await overRes.json()).toEqual({ error: "invalid_body" });

  const nonObjectRes = await postRaw(JSON.stringify(["ABCD-EFGH"]));
  expect(nonObjectRes.status).toBe(400);
  expect(await nonObjectRes.json()).toEqual({ error: "invalid_body" });

  // Confirm ZERO additional approve or deny RPC calls occurred across every single invalid request above
  expect(approved).toHaveLength(2);
  expect(denied).toEqual(["ABCD-EFGH"]);
});

test("oracle: P0-2 mintManagedClientFromShortlink compiles valid catalog policy passing McpxManagedAuthority exchange/discover/authorize and writes exactly 1 created audit row with or without SQLite triggers", async () => {
  const { Database } = await import("bun:sqlite");
  const { mintManagedClientFromShortlink } = await import("../src/mcpx-host-config.ts");
  const { MCPX_ADMIN_CATALOG } = await import("../src/mcpx-client-configuration.ts");
  const { compileMcpxPolicy } = await import("../src/mcpx-client-policy.ts");
  const { MCPX_RESOURCE, McpxClientRegistry } = await import("../src/mcpx-client-registry.ts");
  const { McpxManagedAuthority } = await import("../src/mcpx-managed-authority.ts");
  type D1 = import("../src/browser-oauth-storage.ts").BrowserOAuthD1Database;

  const clientMigration = await Bun.file(new URL("../migrations/0002_mcpx_clients.sql", import.meta.url)).text();
  const tokenMigration = await Bun.file(new URL("../migrations/0003_mcpx_access_tokens.sql", import.meta.url)).text();

  const makeAdapter = (db: InstanceType<typeof Database>): D1 =>
    ({
      prepare(sql: string) {
        return {
          bind(...values: (string | number | null)[]) {
            return {
              async all<T>() {
                return { success: true, results: db.query(sql).all(...values) as T[] };
              },
            };
          },
        };
      },
    }) as unknown as D1;

  // 1. Trigger-backed schema (production D1 `0002_mcpx_clients.sql` + `0003_mcpx_access_tokens.sql`)
  const now = 1_800_000_000;
  const triggerDb = new Database(":memory:");
  triggerDb.exec(clientMigration);
  triggerDb.exec(tokenMigration);
  const triggerAdapter = makeAdapter(triggerDb);

  const minted = await mintManagedClientFromShortlink(
    triggerAdapter,
    {
      ownerAccount: OWNER.accountId,
      ownerBinding: OWNER.bindingId,
      kind: "host",
      label: "GPU\x00 Box\n01",
      scopes: ["mcpx", "hosts:read", "unknown:scope"],
      expectedCapabilities: ["shell", "opencode"],
      disallowExtraCapabilities: true,
      autoPools: ["gpu-pool"],
      expiresAt: now + 86400,
    },
    now,
  );
  expect(minted.clientId).toMatch(/^mcpx_[0-9a-f]{32}$/);
  expect(minted.clientSecret).toMatch(/^[A-Za-z0-9_-]{43}$/);
  expect(minted.hostConfig).toEqual({
    allowAsHost: true,
    expectedCapabilities: ["shell", "opencode"],
    disallowExtraCapabilities: true,
    autoPools: ["gpu-pool"],
  });

  // Stored policy MUST compile cleanly against MCPX_ADMIN_CATALOG and sanitize control chars
  const storedRow = triggerDb
    .query("SELECT policy_json FROM pm_mcpx_client WHERE client_id = ?")
    .get(minted.clientId) as { policy_json: string };
  const parsedPolicy = JSON.parse(storedRow.policy_json);
  expect(parsedPolicy.name).toBe("GPU Box01");
  const compiled = compileMcpxPolicy(parsedPolicy, MCPX_ADMIN_CATALOG);
  expect(compiled).not.toBeNull();
  expect(compiled!.scopes.has("mcpx")).toBe(true);
  expect(compiled!.scopes.has("hosts:read")).toBe(true);
  expect(compiled!.scopes.has("unknown:scope")).toBe(false);

  // Exactly 1 'created' audit row despite SQLite trigger + idempotent INSERT
  const triggerAudits = triggerDb
    .query("SELECT kind, revision FROM pm_mcpx_client_audit WHERE client_id = ?")
    .all(minted.clientId);
  expect(triggerAudits).toEqual([{ kind: "created", revision: 1 }]);

  // End-to-end McpxManagedAuthority exchange -> discover -> authorize MUST succeed!
  const registry = new McpxClientRegistry(
    triggerAdapter,
    {
      accountId: OWNER.accountId,
      bindingId: OWNER.bindingId,
      issuer: OWNER.issuer!,
      providerSub: OWNER.providerSub,
    },
    MCPX_ADMIN_CATALOG,
    () => now,
  );
  const authority = new McpxManagedAuthority(triggerAdapter, registry, MCPX_ADMIN_CATALOG, () => now);
  const exchanged = await authority.exchange(minted.clientId, minted.clientSecret, MCPX_RESOURCE);
  expect(exchanged.ok).toBe(true);
  if (!exchanged.ok) throw new Error("expected exchange to succeed");

  const discovered = await authority.discover(exchanged.accessToken, MCPX_RESOURCE);
  expect(discovered.ok).toBe(true);
  if (!discovered.ok) throw new Error("expected discover to succeed");
  expect(discovered.aliases).toContain("host.list");
  expect(discovered.aliases).toContain("mcpx.bridge");

  const authorized = await authority.authorize(exchanged.accessToken, MCPX_RESOURCE, "host.list", {});
  expect(authorized.ok).toBe(true);
  if (!authorized.ok) throw new Error("expected authorize to succeed");
  expect(authorized.tool).toBe("host.list");

  // Empty/unrecognized scopes fall back to ["mcpx"] + mcpx.bridge
  const fallbackMinted = await mintManagedClientFromShortlink(
    triggerAdapter,
    {
      ownerAccount: OWNER.accountId,
      ownerBinding: OWNER.bindingId,
      kind: "client",
      label: "\x07\n",
      scopes: ["nonexistent:scope"],
      expectedCapabilities: [],
      disallowExtraCapabilities: false,
      autoPools: [],
      expiresAt: now + 86400,
    },
    now,
  );
  const fbExchanged = await authority.exchange(fallbackMinted.clientId, fallbackMinted.clientSecret, MCPX_RESOURCE);
  expect(fbExchanged.ok).toBe(true);
  if (!fbExchanged.ok) throw new Error("expected fallback exchange to succeed");
  expect(fbExchanged.scopes).toEqual(["mcpx"]);
  const fbAuthz = await authority.authorize(fbExchanged.accessToken, MCPX_RESOURCE, "mcpx.bridge", { ns: "default" });
  expect(fbAuthz.ok).toBe(true);

  // 2. Triggerless schema: still produces exactly 1 'created' audit row
  const triggerlessDb = new Database(":memory:");
  triggerlessDb.exec(`
    CREATE TABLE pm_mcpx_client (
      client_id TEXT PRIMARY KEY NOT NULL,
      owner_account TEXT NOT NULL,
      owner_binding TEXT NOT NULL,
      policy_json TEXT NOT NULL,
      secret_digest TEXT NOT NULL,
      revision INTEGER NOT NULL,
      created_at INTEGER NOT NULL,
      changed_at INTEGER NOT NULL,
      expires_at INTEGER NOT NULL,
      revoked_at INTEGER
    );
    CREATE TABLE pm_mcpx_client_audit (
      seq INTEGER PRIMARY KEY,
      client_id TEXT NOT NULL,
      revision INTEGER NOT NULL,
      kind TEXT NOT NULL,
      at INTEGER NOT NULL,
      alias TEXT,
      outcome TEXT
    );
  `);
  const triggerlessMinted = await mintManagedClientFromShortlink(
    makeAdapter(triggerlessDb),
    {
      ownerAccount: OWNER.accountId,
      ownerBinding: OWNER.bindingId,
      kind: "client",
      label: "Triggerless Client",
      scopes: ["mcpx"],
      expectedCapabilities: [],
      disallowExtraCapabilities: false,
      autoPools: [],
      expiresAt: now + 86400,
    },
    now,
  );
  expect(
    triggerlessDb
      .query("SELECT kind, revision FROM pm_mcpx_client_audit WHERE client_id = ?")
      .all(triggerlessMinted.clientId),
  ).toEqual([{ kind: "created", revision: 1 }]);

  // Missing audit table fails closed and rolls back the client row!
  triggerlessDb.exec("DROP TABLE pm_mcpx_client_audit");
  await expect(
    mintManagedClientFromShortlink(
      makeAdapter(triggerlessDb),
      {
        ownerAccount: OWNER.accountId,
        ownerBinding: OWNER.bindingId,
        kind: "client",
        label: "Unaudited Client",
        scopes: ["mcpx"],
        expectedCapabilities: [],
        disallowExtraCapabilities: false,
        autoPools: [],
        expiresAt: now + 86400,
      },
      now,
    ),
  ).rejects.toThrow();
  expect(triggerlessDb.query("SELECT client_id FROM pm_mcpx_client").all()).toHaveLength(1);
});

test("oracle: P1-1 & P0-1 handleEnrollLinksAdmin returns ISO qrMatrix on create/list and accepts bodyless DELETE", async () => {
  const { Database } = await import("bun:sqlite");
  const { handleEnrollLinksAdmin, ENROLL_LINKS_API_PATH } = await import("../src/enroll-links.ts");
  type D1 = import("../src/browser-oauth-storage.ts").BrowserOAuthD1Database;
  const origin = "https://pm.security.cab";

  const db = new Database(":memory:");
  const adapter = {
    prepare(sql: string) {
      return {
        bind(...values: (string | number | null)[]) {
          return {
            async all<T>() {
              return { success: true, results: db.query(sql).all(...values) as T[] };
            },
          };
        },
      };
    },
  } as unknown as D1;

  const createRes = await handleEnrollLinksAdmin(
    new Request(`${origin}${ENROLL_LINKS_API_PATH}`, {
      method: "POST",
      headers: { origin, "x-pm-mcpx-admin": "1", "content-type": "application/json", "sec-fetch-site": "same-origin" },
      body: JSON.stringify({ slug: "qr-box-1", kind: "host", label: "QR Box" }),
    }),
    OWNER,
    CAN_MANAGE,
    adapter,
    origin,
  );
  expect(createRes.status).toBe(201);
  const createdBody = (await createRes.json()) as {
    link: { slug: string; qrMatrix: { size: number; modules: boolean[][] } };
  };
  expect(createdBody.link.slug).toBe("qr-box-1");
  expect(createdBody.link.qrMatrix.size).toBeGreaterThanOrEqual(21);
  expect(createdBody.link.qrMatrix.modules.length).toBe(createdBody.link.qrMatrix.size);

  const listRes = await handleEnrollLinksAdmin(
    new Request(`${origin}${ENROLL_LINKS_API_PATH}`),
    OWNER,
    CAN_MANAGE,
    adapter,
    origin,
  );
  expect(listRes.status).toBe(200);
  const listed = (await listRes.json()) as { links: Array<{ qrMatrix: { size: number; modules: boolean[][] } }> };
  expect(listed.links).toHaveLength(1);
  expect(listed.links[0]!.qrMatrix).toEqual(createdBody.link.qrMatrix);

  // Bodyless DELETE succeeds with valid Origin + x-pm-mcpx-admin: 1 + same-origin sec-fetch-site
  const delOk = await handleEnrollLinksAdmin(
    new Request(`${origin}${ENROLL_LINKS_API_PATH}/qr-box-1`, {
      method: "DELETE",
      headers: { origin, "x-pm-mcpx-admin": "1", "sec-fetch-site": "same-origin" },
    }),
    OWNER,
    CAN_MANAGE,
    adapter,
    origin,
  );
  expect(delOk.status).toBe(200);
  expect(await delOk.json()).toEqual({ ok: true, revoked: "qr-box-1" });

  // DELETE with non-JSON content-type is still rejected (403)
  const delBadCt = await handleEnrollLinksAdmin(
    new Request(`${origin}${ENROLL_LINKS_API_PATH}/qr-box-1`, {
      method: "DELETE",
      headers: { origin, "x-pm-mcpx-admin": "1", "content-type": "text/plain" },
    }),
    OWNER,
    CAN_MANAGE,
    adapter,
    origin,
  );
  expect(delBadCt.status).toBe(403);
});

test("oracle: M5A-2 ALL 4 PM UI pages enforce strict nonce CSP, compilable inline scripts, zero inline style=/on*=, zero DOM injection sinks, zero storage, and pagehide cleanup", async () => {
  const { renderMcpxClientPage } = await import("../src/mcpx-client-ui.ts");
  const origin = "https://pm.security.cab";

  const pages: Array<{ name: string; res: Response; camera: boolean }> = [
    {
      name: "mcpx-client-ui",
      res: renderMcpxClientPage(new Request(`${origin}/settings/mcpx-clients`), OWNER, CAN_MANAGE, origin),
      camera: true,
    },
    {
      name: "hosts-ui",
      res: renderHostsPage(new Request(`${origin}/settings/hosts`), OWNER, CAN_MANAGE, origin),
      camera: true,
    },
    {
      name: "pools-ui",
      res: renderPoolsPage(new Request(`${origin}/settings/pools`), OWNER, CAN_MANAGE, origin),
      camera: false,
    },
    {
      name: "enroll-ui",
      res: renderEnrollPage(new Request(`${origin}/settings/enroll?user_code=ABCD-EFGH`), OWNER, CAN_MANAGE, origin),
      camera: true,
    },
  ];

  for (const { name, res, camera } of pages) {
    expect(res.status, name).toBe(200);
    expect(res.headers.get("cache-control"), name).toBe("no-store");
    const csp = res.headers.get("content-security-policy") ?? "";
    expect(csp, name).toContain("default-src 'none'");
    expect(csp, name).not.toContain("unsafe-inline");
    expect(csp, name).not.toContain("unsafe-eval");
    if (camera) {
      expect(csp, `${name} camera media-src`).toContain("media-src 'self' mediastream:");
    }

    const html = await res.text();
    const styleTags = [...html.matchAll(/<style(?:\s+nonce="([^"]+)")?>/gi)];
    const scriptTags = [...html.matchAll(/<script(?:\s+nonce="([^"]+)")?>([\s\S]*?)<\/script>/gi)];
    expect(styleTags.length, `${name} style tag`).toBeGreaterThanOrEqual(1);
    expect(scriptTags.length, `${name} script tag`).toBe(1);

    const scriptNonce = scriptTags[0]![1];
    expect(scriptNonce, `${name} script nonce`).toBeTruthy();
    expect(csp, `${name} CSP script nonce`).toContain(`script-src 'nonce-${scriptNonce}'`);
    expect(csp, `${name} CSP style nonce`).toContain(`style-src 'nonce-${scriptNonce}'`);
    for (const st of styleTags) {
      expect(st[1], `${name} style nonce matches`).toBe(scriptNonce);
    }

    // Inline script MUST compile cleanly via new Function(js)
    const js = scriptTags[0]![2]!;
    expect(() => new Function(js), `${name} JS syntax`).not.toThrow();

    // Pure HTML markup MUST have ZERO inline style= and ZERO inline on*= attributes
    const markupOnly = html.replace(/<script[\s\S]*?<\/script>/gi, "").replace(/<style[\s\S]*?<\/style>/gi, "");
    expect(markupOnly, `${name} zero inline style=`).not.toMatch(/\bstyle\s*=/i);
    expect(markupOnly, `${name} zero inline on*=`).not.toMatch(/\bon[a-z]+\s*=/i);

    // Zero innerHTML / outerHTML / insertAdjacentHTML / document.write / browser storage / JS style injection
    expect(js, `${name} forbidden DOM sinks`).not.toMatch(
      /\b(innerHTML|outerHTML|insertAdjacentHTML|document\.write)\b/,
    );
    expect(js, `${name} forbidden storage`).not.toMatch(/\b(localStorage|sessionStorage|indexedDB)\b/);
    expect(js, `${name} zero JS style injection`).not.toMatch(/\.style\b|setAttribute\s*\(\s*["']style["']/);
    expect(js, `${name} pagehide listener`).toContain('window.addEventListener("pagehide"');

    // [hidden] must beat display:block / display:grid rules on every UI page
    expect(html, `${name} [hidden] CSS rule`).toContain("[hidden]{display:none!important}");

    // Navigation includes all PM settings pages
    for (const href of [
      "/console/#more",
      "/settings/hosts",
      "/settings/pools",
      "/settings/enroll",
      "/settings/mcpx-clients",
      "/agent-credentials",
    ]) {
      if (name === "mcpx-client-ui" && href === "/settings/mcpx-clients") continue;
      expect(html, `${name} nav link ${href}`).toContain(`href="${href}"`);
    }
  }

  const workerSrc = readFileSync(fileURLToPath(new URL("../src/worker.ts", import.meta.url).href), "utf8");
  expect(workerSrc).not.toContain("cloudflare:workers");
});

test("oracle: P1-7 hosts-ui renders full telemetry schema, 8 canonical purposes, per-capability self-tests, capability/host config, 4 transports, remote configure, session close, and same-origin QR scan guard", async () => {
  const origin = "https://pm.security.cab";
  const html = await renderHostsPage(new Request(`${origin}/settings/hosts`), OWNER, CAN_MANAGE, origin).text();
  const js = /<script nonce="[^"]+">([\s\S]*?)<\/script>/.exec(html)![1]!;

  // Telemetry panel & all HostTelemetrySnapshot sections
  expect(js).toContain('"/telemetry"');
  for (const field of [
    "telemetry_backend",
    "uptime_sec",
    "captured_at",
    "t.disk.volumes",
    "t.ram.swap_used_bytes",
    "t.ram.available_bytes",
    "t.cpu.big_cores",
    "t.cpu.small_cores",
    "t.cpu.big_util_pct",
    "t.cpu.small_util_pct",
    "t.cpu.freq_mhz",
    "t.cpu.big_max_mhz",
    "t.cpu.small_max_mhz",
    "t.cpu.load_1m",
    "t.network.estimated_download_mbps",
    "t.network.estimated_upload_mbps",
    "t.network.last_bandwidth_probe_at",
    "t.network.nics",
    "n.cidrs",
    "n.rx_bps",
    "n.tx_bps",
    "t.ports",
    "t.services",
    "s.disk_read_bps",
    "s.disk_write_bps",
    "t.top_cpu",
    "t.top_memory",
    "t.top_disk",
    "t.watched_processes",
    "w.actual_pname",
  ]) {
    expect(js, `telemetry field ${field}`).toContain(field);
  }

  // All 8 canonical HOST_PURPOSES unioned with h.purposes keys
  for (const purpose of [
    "desktop_commander",
    "opencode",
    "openchamber",
    "mcpx_bridge",
    "builds",
    "queue_worker",
    "shell",
    "relay",
  ]) {
    expect(js, `purpose ${purpose}`).toContain(`"${purpose}"`);
  }
  expect(js).toContain("Object.keys(h.purposes || {})");
  expect(js).toContain("{purposes: patch}");

  // Per-capability Self-Test, flags, JSON config editor, and host-level config
  expect(js).toContain('"/selftest"');
  expect(js).toContain("{capability: capName}");
  expect(js).toContain("last_selftest_ok");
  expect(js).toContain("last_selftest_latency_ms");
  expect(js).toContain("last_selftest_detail");
  expect(js).toContain("disallow_extra_capabilities");
  expect(js).toContain("expected_capabilities");

  // All 4 transports + secret-name fields
  for (const field of [
    "cloudflare_tunnel",
    "tailscale_relay",
    "ssh_relay",
    "desktop_commander",
    "tunnel_id",
    "access_client_id_secret",
    "access_client_secret_secret",
    "bearer_secret",
    "relay_host_id",
    "target_address",
    "auth_secret",
    "ssh_user",
    "ssh_host",
    "ssh_port",
    "ssh_key_secret",
    "pinned_host_key",
    "{transports: nextList}",
  ]) {
    expect(js, `transport field ${field}`).toContain(field);
  }

  // Remote configure/repair + session close with JSON CSRF body "{}"
  expect(js).toContain('"/configure"');
  expect(js).toContain("config_patch");
  expect(js).toContain("transport_kind");
  expect(js).toContain('"/close"');
  expect(js).toContain('body:"{}"');
  expect(js).toContain("watch_pid");
  expect(js).toContain("watch_pname");
  expect(js).toContain("watch_status");

  // Execute same-origin QR scan guard directly
  const qrMatch = /function resolveSafeQrNavigation\(raw\)\{[\s\S]*?\n  \}/.exec(js);
  expect(qrMatch).not.toBeNull();
  const resolveSafeQrNavigation = new Function("location", qrMatch![0] + "\nreturn resolveSafeQrNavigation;")({
    origin,
  }) as (raw: string) => string | null;

  expect(resolveSafeQrNavigation("https://pm.security.cab/settings/enroll?user_code=ABCD-EFGH")).toBe(
    "/settings/enroll?user_code=ABCD-EFGH",
  );
  expect(resolveSafeQrNavigation("https://pm.security.cab/e/amd-6")).toBe("/e/amd-6");
  expect(resolveSafeQrNavigation("https://pm.security.cab/e/ab")).toBe("/e/ab");
  for (const blocked of [
    "https://evil.example/e/amd-6",
    "//evil.example/e/amd-6",
    "javascript:alert(1)",
    "https://pm.security.cab/other",
    "https://pm.security.cab/e/a",
    "https://pm.security.cab/e/" + "a".repeat(49),
    "\u0000/settings/enroll",
    "https://pm.security.cab/e/slug\n01",
    "\t/settings/enroll",
    "\r\nABCD-EFGH",
  ]) {
    expect(resolveSafeQrNavigation(blocked), `hosts-ui QR expected blocked: ${JSON.stringify(blocked)}`).toBeNull();
  }
});

test("oracle: P1-7 pools-ui fetches /api/hosts alongside /api/pools and exposes create/edit/member add/drain/remove controls", async () => {
  const origin = "https://pm.security.cab";
  const html = await renderPoolsPage(new Request(`${origin}/settings/pools`), OWNER, CAN_MANAGE, origin).text();
  const js = /<script nonce="[^"]+">([\s\S]*?)<\/script>/.exec(html)![1]!;

  for (const id of [
    'id="pool-name"',
    'id="pool-desc"',
    'id="pool-req"',
    'id="pool-want"',
    'id="pool-excl"',
    'id="pool-max-age"',
    'id="pool-enabled"',
    'id="pool-auto"',
    'id="preview-output"',
  ]) {
    expect(html, `pools-ui control ${id}`).toContain(id);
  }
  expect(js).toContain('api("/api/pools")');
  expect(js).toContain('api("/api/hosts")');
  expect(js).toContain('method:"PATCH"');
  expect(js).toContain("excluded_capabilities");
  expect(js).toContain("max_session_age_sec");
  expect(js).toContain('"/members"');
  expect(js).toContain('"/members/"');
  expect(js).toContain("drained: !m.drained");
  expect(js).toContain('"/select-preview"');
  expect(js).toContain("Add Host");
  expect(js).toContain("Undrain");
  // CSS specificity: .compact-input & .weight-input must beat input:not([type=checkbox])
  expect(html).toContain(
    "input:not([type=checkbox]).compact-input,select.compact-input{width:auto;min-width:6.5rem;max-width:14rem}",
  );
  expect(html).toContain("input:not([type=checkbox]).weight-input{width:5.5rem}");
});

test("oracle: P1-7 & P1-1 enroll-ui exposes 5 device approval overrides, full shortlink fields, real createElementNS QR SVG rendering, and same-origin QR scan validation", async () => {
  const { encodeQrMatrix } = await import("../src/qr-svg.ts");
  const origin = "https://pm.security.cab";
  const html = await renderEnrollPage(
    new Request(`${origin}/settings/enroll?user_code=ABCD-EFGH`),
    OWNER,
    CAN_MANAGE,
    origin,
  ).text();
  const js = /<script nonce="[^"]+">([\s\S]*?)<\/script>/.exec(html)![1]!;

  // Device approval override inputs + shortlink inputs (scopes, ttlSeconds, disallowExtraCapabilities, systemReqs)
  for (const id of [
    'id="approve-scope"',
    'id="approve-ttl"',
    'max="86400"',
    'id="approve-caps"',
    'id="approve-disallow-extra"',
    'id="approve-pools"',
    'id="link-scopes"',
    'id="link-ttl"',
    'max="604800"',
    'id="link-disallow-extra"',
    'id="link-req-arches"',
    'id="link-req-bins"',
    'id="link-req-ram"',
    'id="link-req-disk"',
    'id="created-link"',
  ]) {
    expect(html, `enroll-ui control ${id}`).toContain(id);
  }
  expect(js).toContain('createElementNS(SVG_NS, "svg")');
  expect(js).toContain('createElementNS(SVG_NS, "rect")');
  expect(js).toContain('createElementNS(SVG_NS, "path")');
  expect(js).toContain("l.qrMatrix");
  expect(js).toContain("allowed_arches");
  expect(js).toContain("required_bins");
  expect(js).toContain("min_ram_mb");
  expect(js).toContain("min_disk_gb");
  expect(js).toContain("disallowExtraCapabilities");
  expect(js).toContain("ttlSeconds");

  // Execute renderQrSvgNode against a real ISO 18004 QR matrix using a fake SVG DOM recorder!
  const qrFnMatch = /function renderQrSvgNode\(qrMatrix, labelText\)\{[\s\S]*?\n  \}/.exec(js);
  expect(qrFnMatch).not.toBeNull();
  type FakeNode = {
    ns: string;
    tag: string;
    attrs: Record<string, string>;
    children: FakeNode[];
    setAttribute(k: string, v: string): void;
    appendChild(child: FakeNode): void;
  };
  const fakeDocument = {
    createElementNS(ns: string, tag: string): FakeNode {
      const node: FakeNode = {
        ns,
        tag,
        attrs: {},
        children: [],
        setAttribute(k: string, v: string) {
          this.attrs[k] = v;
        },
        appendChild(child: FakeNode) {
          this.children.push(child);
        },
      };
      return node;
    },
  };
  const renderQrSvgNode = new Function("SVG_NS", "document", qrFnMatch![0] + "\nreturn renderQrSvgNode;")(
    "http://www.w3.org/2000/svg",
    fakeDocument,
  ) as (qrMatrix: { size: number; modules: boolean[][] }, labelText?: string) => FakeNode | null;

  const matrix = encodeQrMatrix("https://pm.security.cab/e/lab-box");
  const svgNode = renderQrSvgNode(matrix, "lab-box");
  expect(svgNode).not.toBeNull();
  expect(svgNode!.ns).toBe("http://www.w3.org/2000/svg");
  expect(svgNode!.tag).toBe("svg");
  expect(svgNode!.attrs.viewBox).toBe(`0 0 ${matrix.size + 8} ${matrix.size + 8}`);
  expect(svgNode!.attrs["shape-rendering"]).toBe("crispEdges");
  expect(svgNode!.attrs.role).toBe("img");
  expect(svgNode!.attrs["aria-label"]).toContain("lab-box");
  expect(svgNode!.children).toHaveLength(2);
  expect(svgNode!.children[0]!.tag).toBe("rect");
  expect(svgNode!.children[0]!.attrs.fill).toBe("#fff");
  expect(svgNode!.children[1]!.tag).toBe("path");
  const darkCount = matrix.modules.flat().filter(Boolean).length;
  const pathCmds = svgNode!.children[1]!.attrs.d!.match(/M\d+ \d+h1v1h-1z/g) ?? [];
  expect(pathCmds.length).toBe(darkCount);

  // Execute resolveScannedQrAction against safe and malicious QR payloads!
  const scanFnMatch = /function resolveScannedQrAction\(raw\)\{[\s\S]*?\n  \}/.exec(js);
  expect(scanFnMatch).not.toBeNull();
  const resolveScannedQrAction = new Function("location", scanFnMatch![0] + "\nreturn resolveScannedQrAction;")({
    origin,
  }) as (raw: string) => { kind: string; code?: string; url?: string; error?: string };

  expect(html).toContain("input:not([type=checkbox]).compact-input{width:auto;min-width:12rem}");
  expect(resolveScannedQrAction("ABCD-EFGH")).toEqual({ kind: "code", code: "ABCD-EFGH" });
  expect(resolveScannedQrAction("https://pm.security.cab/settings/enroll?user_code=wxyz-1234")).toEqual({
    kind: "code",
    code: "WXYZ-1234",
  });
  expect(resolveScannedQrAction("https://pm.security.cab/e/lab-box")).toEqual({
    kind: "navigate",
    url: "/e/lab-box",
  });
  expect(resolveScannedQrAction("/e/lab-box")).toEqual({
    kind: "navigate",
    url: "/e/lab-box",
  });
  expect(resolveScannedQrAction("https://pm.security.cab/e/ab")).toEqual({
    kind: "navigate",
    url: "/e/ab",
  });
  for (const untrusted of [
    "https://evil.example/settings/enroll?user_code=ABCD-EFGH",
    "https://evil.example/e/lab-box",
    "//evil.example/e/lab-box",
    "javascript:alert(1)",
    "data:text/html,<script>alert(1)</script>",
    "https://pm.security.cab/api/hosts",
    "https://pm.security.cab/e/",
    "https://pm.security.cab/e/a",
    "https://pm.security.cab/e/" + "a".repeat(49),
    "https://pm.security.cab/e//evil",
    "https://pm.security.cab/e/%2e%2e/admin",
    "https://pm.security.cab/e/a/b",
    "\u0000/settings/enroll",
    "https://pm.security.cab/e/slug\n01",
    "\t/settings/enroll",
    "\r\nABCD-EFGH",
    "https://pm.security.cab/settings/enroll?user_code=ABCD%0AEFGH",
    "",
  ]) {
    expect(resolveScannedQrAction(untrusted).kind, `expected reject: ${JSON.stringify(untrusted)}`).toBe("reject");
  }
});

test("oracle: DeviceRecord.token_ttl_s pre-populates #approve-ttl in enroll-ui lookupCode and decide omits disallow_extra_capabilities for plain client records", async () => {
  // Oracle: pkgs/mcpx/worker/src/device-auth.ts DeviceRecord uses `token_ttl_s` (not `ttl_seconds`).
  const origin = "https://pm.security.cab";
  const html = await renderEnrollPage(new Request(`${origin}/settings/enroll`), OWNER, CAN_MANAGE, origin).text();
  const js = /<script nonce="[^"]+">([\s\S]*?)<\/script>/.exec(html)![1]!;

  const blockMatch = /function clearDeviceForm\(\)\{[\s\S]*?\n  function stopCamera\(\)\{/.exec(js);
  expect(blockMatch).not.toBeNull();
  const snippet = blockMatch![0].replace(/\n  function stopCamera\(\)\{$/, "");

  const statusEl = { textContent: "" };
  const codeInput = { value: "ABCD-EFGH" };
  const deviceCard = { hidden: true };
  const deviceInfo = { textContent: "" };
  const approveScopeEl = { value: "" };
  const approveTtlEl = { value: "" };
  const approveCapsEl = { value: "" };
  const approveDisallowEl = { checked: false };
  const approvePoolsEl = { value: "" };
  const postedBodies: Array<Record<string, unknown>> = [];
  let nextLookupRecord: Record<string, unknown> = {
    user_code: "ABCD-EFGH",
    scope: "mcpx hosts:read",
    token_ttl_s: 7200,
  };

  const apiStub = async (path: string, opts?: { method?: string; body?: string }) => {
    if (opts?.method === "POST") {
      postedBodies.push(JSON.parse(opts.body ?? "{}") as Record<string, unknown>);
      return { status: "approved" };
    }
    expect(path).toContain("/api/mcpx/enroll/device?user_code=");
    return { ok: true, record: nextLookupRecord };
  };

  const harness = new Function(
    "statusEl",
    "codeInput",
    "deviceCard",
    "deviceInfo",
    "approveScopeEl",
    "approveTtlEl",
    "approveCapsEl",
    "approveDisallowEl",
    "approvePoolsEl",
    "api",
    "csv",
    `let lastDeviceRecord = null;\n${snippet}\nreturn { lookupCode, decide };`,
  )(
    statusEl,
    codeInput,
    deviceCard,
    deviceInfo,
    approveScopeEl,
    approveTtlEl,
    approveCapsEl,
    approveDisallowEl,
    approvePoolsEl,
    apiStub,
    (raw: string) =>
      String(raw || "")
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
  ) as { lookupCode: (code: string) => Promise<void>; decide: (decision: string) => Promise<void> };

  // 1. Real DeviceRecord with token_ttl_s: 7200 pre-populates #approve-ttl = "7200"
  await harness.lookupCode("ABCD-EFGH");
  expect(deviceCard.hidden).toBe(false);
  expect(approveScopeEl.value).toBe("mcpx hosts:read");
  expect(approveTtlEl.value).toBe("7200");
  expect(approveDisallowEl.checked).toBe(false);

  // 2. Approving a plain client record (disallow_extra_capabilities undefined, checkbox unchecked)
  // sends ttl_seconds: 7200 and omits disallow_extra_capabilities
  await harness.decide("approve");
  expect(postedBodies).toHaveLength(1);
  expect(postedBodies[0]).toEqual({
    user_code: "ABCD-EFGH",
    decision: "approve",
    scope: "mcpx hosts:read",
    ttl_seconds: 7200,
  });
  expect("disallow_extra_capabilities" in postedBodies[0]!).toBe(false);

  // 3. Fallback to legacy rec.ttl_seconds and explicit host boolean disallow_extra_capabilities
  nextLookupRecord = {
    user_code: "WXYZ-1234",
    scope: "mcpx hosts:write",
    ttl_seconds: 1800,
    expected_capabilities: ["shell"],
    disallow_extra_capabilities: true,
    auto_pools: ["builders"],
  };
  codeInput.value = "WXYZ-1234";
  await harness.lookupCode("WXYZ-1234");
  expect(approveTtlEl.value).toBe("1800");
  expect(approveDisallowEl.checked).toBe(true);
  approveDisallowEl.checked = false;
  await harness.decide("approve");
  expect(postedBodies[1]).toEqual({
    user_code: "WXYZ-1234",
    decision: "approve",
    scope: "mcpx hosts:write",
    ttl_seconds: 1800,
    expected_capabilities: ["shell"],
    disallow_extra_capabilities: false,
    auto_pools: ["builders"],
  });
});

test("oracle: hosts-ui loadHosts(preserveStatus) preserves mutation status banners and clears on manual/initial refresh", async () => {
  // Oracle: Reviewer #3 finding — mutation callers pass preserveStatus=true so Self-Test All & PATCH feedback survive reload.
  const origin = "https://pm.security.cab";
  const html = await renderHostsPage(new Request(`${origin}/settings/hosts`), OWNER, CAN_MANAGE, origin).text();
  const js = /<script nonce="[^"]+">([\s\S]*?)<\/script>/.exec(html)![1]!;

  // All mutation handlers pass loadHosts(true); manual Refresh & initial load pass loadHosts(false)
  const trueCalls = js.match(/loadHosts\(true\)/g) ?? [];
  const falseCalls = js.match(/loadHosts\(false\)/g) ?? [];
  const bareCalls = js.match(/loadHosts\(\)/g) ?? [];
  expect(trueCalls.length).toBeGreaterThanOrEqual(7);
  expect(falseCalls.length).toBe(2);
  expect(bareCalls.length).toBe(0);

  const loadFnMatch =
    /async function loadHosts\(preserveStatus\)\{[\s\S]*?\n  \}\n\n  async function loadSessions/.exec(js);
  expect(loadFnMatch).not.toBeNull();
  const loadFnSrc = loadFnMatch![0].replace(/\n\n  async function loadSessions$/, "");

  const statusHistory: string[] = [];
  const statusEl = {
    _text: "",
    get textContent() {
      return this._text;
    },
    set textContent(v: string) {
      this._text = v;
      statusHistory.push(v);
    },
  };
  const badgeEl = { textContent: "" };
  const listEl = {
    children: [] as unknown[],
    replaceChildren() {
      this.children = [];
    },
    appendChild(n: unknown) {
      this.children.push(n);
    },
  };
  const ephemeralOutputs = new Set();
  const elStub = (tag: string, props?: Record<string, unknown>, children?: unknown[]) => ({
    tag,
    props,
    children: children ?? [],
    appendChild(c: unknown) {
      this.children.push(c);
    },
  });
  let hostsPayload: { telemetry_backend: string; hosts: unknown[] } = { telemetry_backend: "turso", hosts: [] };

  const loadHosts = new Function(
    "statusEl",
    "badgeEl",
    "listEl",
    "ephemeralOutputs",
    "el",
    "api",
    "HOST_PURPOSES",
    "renderTelemetryContent",
    "buildCapabilitiesSection",
    "buildHostConfigDrawer",
    "buildTransportsEditor",
    "buildConfigureDrawer",
    `${loadFnSrc}\nreturn loadHosts;`,
  )(
    statusEl,
    badgeEl,
    listEl,
    ephemeralOutputs,
    elStub,
    async () => hostsPayload,
    ["shell"],
    () => {},
    () => ({ tag: "div" }),
    () => ({ tag: "div" }),
    () => ({ tag: "div" }),
    () => ({ tag: "div" }),
  ) as (preserveStatus?: boolean) => Promise<void>;

  // Mutation reload (empty hosts): preserves statusEl without overwriting or clearing
  statusEl.textContent = "Self-test done: 2/2 passed.";
  statusHistory.length = 0;
  await loadHosts(true);
  expect(statusEl.textContent).toBe("Self-test done: 2/2 passed.");
  expect(statusHistory).toEqual([]);

  // Mutation reload (non-empty hosts): preserves statusEl without overwriting or clearing
  hostsPayload = {
    telemetry_backend: "turso",
    hosts: [{ host_id: "h1", hostname: "box1", status: "online", enabled: true, purposes: { shell: true } }],
  };
  statusEl.textContent = "Purpose shell set to disabled on h1.";
  statusHistory.length = 0;
  await loadHosts(true);
  expect(statusEl.textContent).toBe("Purpose shell set to disabled on h1.");
  expect(statusHistory).toEqual([]);

  // Manual/initial refresh: writes "Refreshing hosts…" then clears to ""
  statusHistory.length = 0;
  await loadHosts(false);
  expect(statusHistory).toEqual(["Refreshing hosts…", ""]);
  expect(statusEl.textContent).toBe("");
});
