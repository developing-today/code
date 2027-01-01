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
