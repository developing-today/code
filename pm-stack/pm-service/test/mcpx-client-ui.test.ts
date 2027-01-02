import { expect, test } from "bun:test";
import { MCPX_ADMIN_CATALOG } from "../src/mcpx-client-configuration.ts";
import { compileMcpxPolicy } from "../src/mcpx-client-policy.ts";
import { MCPX_CLIENT_PAGE, renderMcpxClientPage } from "../src/mcpx-client-ui.ts";
import { handlePmServiceFetch, type PmServiceEnv } from "../src/worker.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";

const origin = "https://pm.security.cab";
const principal: ResolvedPrincipal = {
  accountId: "owner-account",
  bindingId: "owner-binding",
  roles: ["owner"],
  providerSub: "google-owner",
  issuer: "https://accounts.google.com",
  tokenId: "test-session",
};
const request = (cookie?: string, host = origin) =>
  new Request(host + MCPX_CLIENT_PAGE, {
    headers: cookie ? { cookie: "__Host-pm_session=" + cookie } : {},
  });
function environment(overrides: Partial<ResolvedPrincipal> = {}): PmServiceEnv {
  const now = 1800000000000;
  const p = { ...principal, ...overrides };
  return {
    PM_OAUTH_ISSUER: "https://accounts.google.com",
    PM_MCPX_MANAGEMENT: "enabled",
    PM_MCPX_OWNER_ACCOUNT: principal.accountId,
    PM_MCPX_OWNER_BINDING: principal.bindingId,
    PM_MCPX_OWNER_SUB: principal.providerSub,
    PM_AUTH_DB: {
      prepare() {
        throw new Error("Rendering must not query the registry");
      },
    },
    BROWSER_OAUTH: {
      now: () => now,
      resolveLivePrincipal: async () => p,
      sessions: {
        async get(id: string) {
          return id === "valid" ? { id, principal: p, createdAt: now, lastSeenAt: now } : null;
        },
        async touch() {},
      },
    } as PmServiceEnv["BROWSER_OAUTH"],
  };
}

test("the owner page is no-store, nonce bound, and has a parseable secret-handling script", async () => {
  const response = renderMcpxClientPage(request(), principal, { canManage: () => true }, origin);
  expect(response.status).toBe(200);
  expect(response.headers.get("cache-control")).toBe("no-store");
  const html = await response.text();
  const script = /<script nonce="([a-f0-9]+)">([\s\S]*?)<\/script>/.exec(html)!;
  expect(response.headers.get("content-security-policy")).toContain("'nonce-" + script[1] + "'");
  expect(response.headers.get("content-security-policy")).toContain("frame-ancestors 'none'");
  expect(() => new Function(script[2])).not.toThrow();
  expect(script[2]).not.toMatch(/localStorage|sessionStorage|indexedDB|innerHTML/);
  expect(script[2]).toContain('window.addEventListener("pagehide", hideSecret)');
  expect(script[2]).toContain('"/api/mcpx/bootstrap/mint"');
  expect(script[2]).toContain("showBootstrapSecret");
  expect(html).toContain('href="/console/#more"');
  expect(html).toContain('href="/agent-credentials"');
  expect(html).toContain("min-height:2.5rem");
  expect(html).toContain('id="bootstrap-form"');
  expect(html).toContain('id="boot-seat"');
  expect(html).toContain('id="boot-scope"');
  expect(html).toContain('id="boot-repos"');
  expect(html).toContain('id="boot-ttl"');
  expect(html).toContain('max="900" value="300"');
  expect(html).toContain('id="agent-days" type="number" min="1" max="365"');
  expect(html).toContain('id="agent-days-warn" class="warn-banner" role="alert"');
  expect(script[2]).toContain("days > 30");
  expect(html).toContain("Client activity");

  // Verify showBootstrapSecret formats unix epoch seconds rather than rendering a raw number.
  const secretNode = { textContent: "" };
  const oneTimeNode = { hidden: true, scrollIntoView() {} };
  const copyNode = {
    focused: false,
    focus() {
      this.focused = true;
    },
  };
  const nodes: Record<string, unknown> = { secret: secretNode, "one-time": oneTimeNode, copy: copyNode };
  const fnMatch = /function showBootstrapSecret\(record\) \{[\s\S]*?\n\}/.exec(script[2]);
  expect(fnMatch).not.toBeNull();
  const showBootstrapSecret = new Function("el", "date", fnMatch![0] + "\nreturn showBootstrapSecret;")(
    (id: string) => nodes[id],
    (seconds: number) => new Date(seconds * 1000).toLocaleString(),
  ) as (record: { bootstrap_token: string; agent_id: string; expires_at: number }) => void;
  const expiresEpoch = 1_800_000_300;
  showBootstrapSecret({
    bootstrap_token: "mcpx_boot_test",
    agent_id: "agent-123",
    expires_at: expiresEpoch,
  });
  expect(secretNode.textContent).toContain("Expires at: " + new Date(expiresEpoch * 1000).toLocaleString());
  expect(secretNode.textContent).not.toContain(String(expiresEpoch));
  expect(oneTimeNode.hidden).toBe(false);
  expect(copyNode.focused).toBe(true);
});

test("actual PM worker respects session state, explicit enable flag, and the pinned Google owner", async () => {
  const env = environment();
  const unauth = await handlePmServiceFetch(request(), env);
  expect(unauth.status).toBe(302);
  expect(unauth.headers.get("location")).toBe("/login?next=%2Fsettings%2Fmcpx-clients");
  const invalid = await handlePmServiceFetch(request("invalid"), env);
  expect(invalid.status).toBe(302);
  expect(invalid.headers.get("location")).toBe("/login?next=%2Fsettings%2Fmcpx-clients");
  expect((await handlePmServiceFetch(request("valid"), { ...env, PM_MCPX_MANAGEMENT: undefined })).status).toBe(404);
  expect((await handlePmServiceFetch(request("valid"), environment({ providerSub: "other" }))).status).toBe(404);
  expect((await handlePmServiceFetch(request("valid"), environment({ roles: ["orchestrator"] }))).status).toBe(404);
  expect((await handlePmServiceFetch(request("valid", "https://pm.example.workers.dev"), env)).status).toBe(404);
  const good = await handlePmServiceFetch(request("valid"), env);
  expect(good.status).toBe(200);
  expect(good.headers.get("set-cookie")).toContain("HttpOnly");
  const body = await good.text();
  expect(body).toContain("Every kind of MCPX client in one place");
  // Oracle: user request for selectable scopes, custom scopes, tool builder, and client review/update.
  for (const id of [
    'id="policy-scope-list"',
    'id="policy-custom-scope"',
    'id="policy-add-scope"',
    'id="tool-builder"',
    'id="policy-review"',
    'id="advanced-policy"',
    'id="client-review"',
    'id="edit-banner"',
    'id="boot-scope-list"',
    'id="boot-custom-scope"',
    'id="boot-add-scope"',
    'id="boot-presets"',
  ]) {
    expect(body).toContain(id);
  }
  expect(body).toContain("Inspect");
  for (const preset of ["admin_full", "cloudflare", "turso", "atlas", "git_replica", "id_launchpad"]) {
    expect(body).toContain(`value="${preset}"`);
  }
  expect(body).toContain("id_graph_id");
});

test("oracle: MCPX_ADMIN_CATALOG is the single source of truth for rendered UI CATALOG_TOOLS and presets", async () => {
  const response = renderMcpxClientPage(request(), principal, { canManage: () => true }, origin);
  expect(response.status).toBe(200);
  const html = await response.text();
  const script = /<script nonce="([a-f0-9]+)">([\s\S]*?)<\/script>/.exec(html);
  expect(script).not.toBeNull();
  const js = script![2];
  expect(() => new Function(js)).not.toThrow();

  const catMatch = /const CATALOG_TOOLS = (\[.*\]);/.exec(js);
  expect(catMatch).not.toBeNull();
  const uiTools = JSON.parse(catMatch![1]) as Array<{
    tool: string;
    scope: string;
    defaultAlias: string;
    kind: string;
    params: string[];
    hasRepo: boolean;
  }>;

  const expectedNames = [...MCPX_ADMIN_CATALOG.keys()].sort();
  const uiNames = uiTools.map((t) => t.tool).sort();
  expect(uiTools.length).toBe(MCPX_ADMIN_CATALOG.size);
  expect(uiNames).toEqual(expectedNames);

  for (const requiredTool of [
    "fleet.secrets.sync",
    "fleet.oidc.grants.list",
    "fleet.oidc.grants.upsert",
    "fleet.oidc.grants.delete",
    "turso.sql.query",
  ]) {
    expect(uiNames).toContain(requiredTool);
  }

  const phantomTools = [
    "fleet.bridge.call",
    "fleet.kv.get",
    "turso.query",
    "id.graph.write",
    "launchpad.record.put",
    "fleet.github.labels.list",
    "git.replica.pulls.checks",
  ];
  for (const phantom of phantomTools) {
    expect(uiNames).not.toContain(phantom);
    expect(js).not.toContain(`"${phantom}"`);
  }

  // Verify every preset compiles cleanly against compileMcpxPolicy (no phantom tools, no unused scopes).
  const presetsMatch = /const presetForScopes = [\s\S]*?\nconst presets = (\{[\s\S]*?\n\});/.exec(js);
  expect(presetsMatch).not.toBeNull();
  const presetsFn = presetsMatch![0] + "\nreturn presets;";
  const presets = new Function("CATALOG_TOOLS", presetsFn)(uiTools) as Record<
    string,
    {
      scopes: string[];
      tools: Record<string, { enabled: boolean; alias: string; repo?: string; limit?: number; states?: string[] }>;
    }
  >;

  for (const [presetName, preset] of Object.entries(presets)) {
    const aliases = Object.entries(preset.tools).map(([tool, cfg]) => {
      const entry = MCPX_ADMIN_CATALOG.get(tool);
      expect(entry, `preset ${presetName} references unknown tool ${tool}`).toBeDefined();
      const params: Record<string, unknown> = {};
      for (const p of entry!.params) {
        if (p === "repo" && cfg.repo) params[p] = { kind: "fixed", value: cfg.repo };
        else if (p === "limit" && cfg.limit !== undefined) params[p] = { kind: "default", value: cfg.limit };
        else if (p === "state" && cfg.states) params[p] = { kind: "one_of", values: cfg.states };
        else params[p] = { kind: "forward" };
      }
      return { name: cfg.alias, tool, params };
    });
    const compiled = compileMcpxPolicy(
      { name: `Preset ${presetName}`, scopes: preset.scopes, aliases },
      MCPX_ADMIN_CATALOG,
    );
    expect(compiled, `preset ${presetName} failed compileMcpxPolicy`).not.toBeNull();
  }
});

test("oracle: PRIVATE_SCOPES matches MCPX_CANONICAL_SCOPES and worker.ts has zero cloudflare:workers imports", async () => {
  const { MCPX_CANONICAL_SCOPES } = await import("../../../pkgs/hosted-primitives/src/authz.ts");
  const response = renderMcpxClientPage(request(), principal, { canManage: () => true }, origin);
  expect(response.status).toBe(200);
  const html = await response.text();
  const script = /<script nonce="([a-f0-9]+)">([\s\S]*?)<\/script>/.exec(html);
  expect(script).not.toBeNull();
  const js = script![2];

  const scopesMatch = /const PRIVATE_SCOPES = (\[.*\]);/.exec(js);
  expect(scopesMatch).not.toBeNull();
  const uiScopes = JSON.parse(scopesMatch![1]) as Array<{ id: string; desc: string }>;
  expect(uiScopes.map((s) => s.id)).toEqual([...MCPX_CANONICAL_SCOPES]);
  for (const s of uiScopes) {
    expect(s.desc.length, `empty description for ${s.id}`).toBeGreaterThan(0);
  }

  // Oracle: PM security invariant — zero cloudflare:workers imports in worker.ts.
  const workerSource = await Bun.file(new URL("../src/worker.ts", import.meta.url)).text();
  expect(workerSource).not.toContain("cloudflare:workers");
});

test("oracle: H-4 & B-1 deriveBootstrapCapabilities maps hosts/pools/agents/pm and preserves launchpad/id grant pairs across all BOOT_PRESETS and PRIVATE_SCOPES", async () => {
  const response = renderMcpxClientPage(request(), principal, { canManage: () => true }, origin);
  expect(response.status).toBe(200);
  const html = await response.text();
  const script = /<script nonce="([a-f0-9]+)">([\s\S]*?)<\/script>/.exec(html);
  expect(script).not.toBeNull();
  const js = script![2];

  const fnMatch = /function deriveBootstrapCapabilities\(scopeList\) \{[\s\S]*?\n\}/.exec(js);
  expect(fnMatch).not.toBeNull();
  const deriveBootstrapCapabilities = new Function(fnMatch![0] + "\nreturn deriveBootstrapCapabilities;")() as (
    scopeList: string[],
  ) => string[];

  const scopesMatch = /const PRIVATE_SCOPES = (\[.*\]);/.exec(js);
  expect(scopesMatch).not.toBeNull();
  const privateScopes = JSON.parse(scopesMatch![1]) as Array<{ id: string; desc: string }>;

  const bootPresetsMatch = /const BOOT_PRESETS = (\{[\s\S]*?\n\});/.exec(js);
  expect(bootPresetsMatch).not.toBeNull();
  const bootPresets = new Function("PRIVATE_SCOPES", `return ${bootPresetsMatch![1]};`)(privateScopes) as Record<
    string,
    string[]
  >;

  expect(deriveBootstrapCapabilities(["hosts:read"])).toEqual(["host.*"]);
  expect(deriveBootstrapCapabilities(["hosts:write", "hosts:exec", "hosts:admin"])).toEqual(["host.*"]);
  expect(deriveBootstrapCapabilities(["pools:read"])).toEqual(["pool.*"]);
  expect(deriveBootstrapCapabilities(["pools:write"])).toEqual(["pool.*"]);
  expect(deriveBootstrapCapabilities(["agents:read"])).toEqual(["agent.*"]);
  expect(deriveBootstrapCapabilities(["agents:run"])).toEqual(["agent.*"]);
  expect(deriveBootstrapCapabilities(["pm:read"])).toEqual(["pm.*"]);
  expect(
    deriveBootstrapCapabilities(["fleet:read", "mcpx", "hosts:read", "pools:write", "agents:run", "pm:read"]),
  ).toEqual(["fleet.*", "mcpx:bridge:*", "host.*", "pool.*", "agent.*", "pm.*"]);
  expect(deriveBootstrapCapabilities([])).toEqual([]);

  // Oracle: pkgs/mcpx/worker/src/oauth.ts hasMismatchedLaunchpadGrant & hasMismatchedIdGrant
  // Single-scope checks:
  expect(deriveBootstrapCapabilities(["launchpad:catalog:read"])).toEqual(["launchpad.catalog.search"]);
  expect(deriveBootstrapCapabilities(["launchpad:read"])).toEqual(["launchpad.*"]);
  expect(deriveBootstrapCapabilities(["launchpad:catalog:read", "launchpad:read"])).toEqual([
    "launchpad.*",
    "launchpad.catalog.search",
  ]);
  expect(deriveBootstrapCapabilities(["id:nav:read"])).toEqual(["id.nav"]);
  expect(deriveBootstrapCapabilities(["id:read"])).toEqual(["id.*"]);
  expect(deriveBootstrapCapabilities(["id:nav:read", "id:read"])).toEqual(["id.*", "id.nav"]);

  // All 5 BOOT_PRESETS must satisfy both launchpad and id grant-pair invariants:
  expect(Object.keys(bootPresets).sort()).toEqual(["all", "bridge", "pr", "read", "standard"]);
  for (const [presetName, scopes] of Object.entries(bootPresets)) {
    const caps = deriveBootstrapCapabilities(scopes);
    expect(
      scopes.includes("launchpad:catalog:read") === caps.includes("launchpad.catalog.search"),
      `BOOT_PRESETS.${presetName} launchpad grant pair mismatch: scopes=${scopes.join(",")} caps=${caps.join(",")}`,
    ).toBe(true);
    expect(
      scopes.includes("id:nav:read") === caps.includes("id.nav"),
      `BOOT_PRESETS.${presetName} id grant pair mismatch: scopes=${scopes.join(",")} caps=${caps.join(",")}`,
    ).toBe(true);
  }

  // Every individual scope in PRIVATE_SCOPES must satisfy both grant-pair invariants:
  for (const { id } of privateScopes) {
    const scopes = [id];
    const caps = deriveBootstrapCapabilities(scopes);
    expect(
      scopes.includes("launchpad:catalog:read") === caps.includes("launchpad.catalog.search"),
      `single scope ${id} launchpad grant pair mismatch`,
    ).toBe(true);
    expect(
      scopes.includes("id:nav:read") === caps.includes("id.nav"),
      `single scope ${id} id grant pair mismatch`,
    ).toBe(true);
  }
});

test("oracle: M5A-2 mcpx-client-ui enforces hostConfig controls, linked hosts/warnings, camera CSP, zero inline style=/on*=, and same-origin QR scan guard", async () => {
  const response = renderMcpxClientPage(request(), principal, { canManage: () => true }, origin);
  expect(response.status).toBe(200);
  const csp = response.headers.get("content-security-policy") ?? "";
  expect(csp).toContain("media-src 'self' mediastream:");
  expect(csp).not.toContain("unsafe-inline");
  expect(csp).not.toContain("unsafe-eval");

  const html = await response.text();
  const script = /<script nonce="([a-f0-9]+)">([\s\S]*?)<\/script>/.exec(html);
  expect(script).not.toBeNull();
  const js = script![2];
  expect(() => new Function(js)).not.toThrow();

  // Strip script and style tags to verify pure HTML markup has zero inline style= or on*= attributes.
  const markupOnly = html.replace(/<script[\s\S]*?<\/script>/gi, "").replace(/<style[\s\S]*?<\/style>/gi, "");
  expect(markupOnly).not.toMatch(/\bstyle\s*=/i);
  expect(markupOnly).not.toMatch(/\bon[a-z]+\s*=/i);

  // Zero forbidden DOM sinks or browser storage APIs.
  expect(js).not.toMatch(
    /innerHTML|outerHTML|insertAdjacentHTML|document\.write|localStorage|sessionStorage|indexedDB/,
  );

  // Navigation includes all PM settings pages.
  for (const href of [
    "/console/#more",
    "/settings/hosts",
    "/settings/pools",
    "/settings/enroll",
    "/agent-credentials",
  ]) {
    expect(html).toContain(`href="${href}"`);
  }

  // P1-4 hostConfig controls, PUT /host-config editor, linked hosts fetch, and QR scanner modal.
  for (const marker of [
    'id="host-allow"',
    'id="host-cap-list"',
    'id="host-expected-caps"',
    'id="host-disallow-extra"',
    'id="host-auto-pools"',
    'id="scan-qr-btn"',
    'id="qr-modal"',
    'id="qr-video"',
    'id="stop-qr-btn"',
  ]) {
    expect(html).toContain(marker);
  }
  expect(js).toContain('"/host-config", "PUT"');
  expect(js).toContain('fetch("/api/hosts"');
  expect(js).toContain("h.client_id");
  expect(js).toContain("h.warnings");
  expect(js).toContain("BarcodeDetector");
  expect(js).toContain("getUserMedia");
  expect(js).toContain("stopQrCamera()");

  // Execute same-origin QR scan guard directly against safe and malicious inputs.
  const qrMatch = /function resolveSafeQrNavigation\(raw\) \{[\s\S]*?\n\}/.exec(js);
  expect(qrMatch).not.toBeNull();
  const resolveSafeQrNavigation = new Function("location", qrMatch![0] + "\nreturn resolveSafeQrNavigation;")({
    origin,
  }) as (raw: string) => string | null;

  expect(resolveSafeQrNavigation("https://pm.security.cab/settings/enroll?user_code=ABCD-EFGH")).toBe(
    "/settings/enroll?user_code=ABCD-EFGH",
  );
  expect(resolveSafeQrNavigation("https://pm.security.cab/e/amd-6")).toBe("/e/amd-6");
  expect(resolveSafeQrNavigation("/e/lab-host")).toBe("/e/lab-host");
  expect(resolveSafeQrNavigation("https://pm.security.cab/e/ab")).toBe("/e/ab");
  expect(resolveSafeQrNavigation("https://pm.security.cab/e/" + "a".repeat(48))).toBe("/e/" + "a".repeat(48));

  for (const untrusted of [
    "https://evil.example/settings/enroll?user_code=ABCD-EFGH",
    "https://evil.example/e/amd-6",
    "//evil.example/e/amd-6",
    "javascript:alert(1)",
    "data:text/html,<script>alert(1)</script>",
    "https://pm.security.cab/admin",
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
    "https://pm.security.cab/e/slug\u007f01",
    "",
  ]) {
    expect(resolveSafeQrNavigation(untrusted), `expected blocked: ${JSON.stringify(untrusted)}`).toBeNull();
  }
});

test("create failures are loud and bootstrap caps pair exact grant tools (#36257)", async () => {
  const response = renderMcpxClientPage(request(), principal, { canManage: () => true }, origin);
  const html = await response.text();
  const script = /<script nonce="([a-f0-9]+)">([\s\S]*?)<\/script>/.exec(html)![2];
  // No required fields hidden inside the closed Advanced details.
  expect(html).not.toContain('id="scopes" required');
  expect(html).not.toContain('id="aliases" rows="12" maxlength="131072" required');
  // Busy is announced, errors carry the API detail, status/secret scroll into view.
  expect(script).toContain("Still working on the last thing");
  expect(script).toContain("error_description");
  expect(script).toContain("nothing was created");
  expect(script).toContain('el("one-time").scrollIntoView');
  expect(script).toContain("status.scrollIntoView");
  // Exact grant-pair capabilities are added unconditionally (no else-if),
  // and host/pool/agent/pm scopes map to capabilities too.
  expect(script).toContain('if (scopeList.includes("launchpad:catalog:read")) caps.push("launchpad.catalog.search");');
  expect(script).toContain('if (scopeList.includes("id:nav:read")) caps.push("id.nav");');
  expect(script).not.toContain('else if (scopeList.includes("launchpad:catalog:read"))');
  expect(script).not.toContain('else if (scopeList.includes("id:nav:read"))');
  for (const cap of ['"host.*"', '"pool.*"', '"agent.*"', '"pm.*"']) expect(script).toContain(cap);
});
