import { describe, expect, it, vi } from "vitest";
import worker, { type Env } from "../src/index";
import { MANAGED_RESOURCE, type PmManagedAuthorityBinding } from "../src/managed-mcp";

const issuer = "https://mcpx.security.cab";
const id = "mcpx_" + "a".repeat(32);
const secret = "b".repeat(43);
const token = "pmat_" + "c".repeat(43);
const scope = "launchpad:catalog:read";
function setup() {
  const kv = { get: vi.fn(), put: vi.fn() };
  const authority = {
    exchange: vi.fn<PmManagedAuthorityBinding["exchange"]>(async () => ({
      ok: true,
      accessToken: token,
      tokenType: "Bearer",
      expiresIn: 250,
      scopes: [scope],
    })),
    discover: vi.fn<PmManagedAuthorityBinding["discover"]>(async () => ({
      ok: true,
      aliases: ["app_list"],
      tools: [
        { alias: "app_list", tool: "launchpad.catalog.search", params: ["query"] },
        { alias: "not_this_pilot", tool: "fleet.repo.branches.list", params: ["repo"] },
      ],
    })),
    authorize: vi.fn<PmManagedAuthorityBinding["authorize"]>(async () => ({
      ok: true,
      alias: "app_list",
      tool: "launchpad.catalog.search",
      args: { query: "maze", limit: 1 },
    })),
  };
  const env = { PM_MANAGED_AUTHORITY: authority, OAUTH_KV: kv } as unknown as Env;
  const post = (data: URLSearchParams, auth?: string) =>
    worker.fetch(
      new Request(issuer + "/token", {
        method: "POST",
        body: data,
        headers: auth ? { authorization: auth } : {},
      }),
      env,
    );
  const mcp = (method: string, params = {}, auth = token, path = "/mcp", e = env) =>
    worker.fetch(
      new Request(issuer + path, {
        method: "POST",
        headers: { authorization: "Bearer " + auth, "content-type": "application/json" },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
      }),
      e,
    );
  return { authority, env, mcp, post, kv };
}
describe("private PM-managed gateway (all admin-approved namespaces)", () => {
  it("exchanges Basic or post credentials only against the exact resource, never KV (oracle: RFC 6749/8707)", async () => {
    const { authority, kv, post, env } = setup();
    const form = () => new URLSearchParams({ grant_type: "client_credentials", resource: MANAGED_RESOURCE });
    const response = await post(form(), "Basic " + btoa(id + ":" + secret));
    expect(response.status).toBe(200);
    expect(response.headers.get("cache-control")).toBe("no-store");
    expect(await response.json()).toEqual({ access_token: token, token_type: "Bearer", expires_in: 250, scope });
    expect(authority.exchange).toHaveBeenLastCalledWith(id, secret, MANAGED_RESOURCE, undefined);
    const scopedForm = form();
    scopedForm.set("scope", "fleet:read fleet:pr:write");
    authority.exchange.mockResolvedValueOnce({
      ok: true,
      accessToken: token,
      tokenType: "Bearer",
      expiresIn: 250,
      scopes: ["fleet:read", "fleet:pr:write"],
    });
    const scopedRes = await post(scopedForm, "Basic " + btoa(id + ":" + secret));
    expect(scopedRes.status).toBe(200);
    expect(await scopedRes.json()).toEqual({
      access_token: token,
      token_type: "Bearer",
      expires_in: 250,
      scope: "fleet:read fleet:pr:write",
    });
    expect(authority.exchange).toHaveBeenLastCalledWith(id, secret, MANAGED_RESOURCE, ["fleet:read", "fleet:pr:write"]);
    const badScopeForm = form();
    badScopeForm.set("scope", "admin:root");
    expect((await post(badScopeForm, "Basic " + btoa(id + ":" + secret))).status).toBe(400);
    const fields = form();
    fields.set("client_id", id);
    fields.set("client_secret", secret);
    expect((await post(fields)).status).toBe(200);
    expect((await post(fields, "Basic " + btoa(id + ":" + secret))).status).toBe(400);
    fields.set("resource", "https://other.invalid/mcp");
    expect((await post(fields)).status).toBe(400);
    expect(authority.exchange).toHaveBeenCalledTimes(3);
    expect(kv.get).not.toHaveBeenCalled();
    const path = issuer + "/.well-known/oauth-authorization-server";
    expect(
      ((await (await worker.fetch(new Request(path), env)).json()) as { grant_types_supported: string[] })
        .grant_types_supported,
    ).toContain("client_credentials");
    expect(
      (
        (await (await worker.fetch(new Request(path), { ...env, PM_MANAGED_AUTHORITY: undefined })).json()) as {
          grant_types_supported: string[];
        }
      ).grant_types_supported,
    ).not.toContain("client_credentials");
  });
  it("lists all authorized aliases across namespaces and skips unknown tools fail-closed (oracle: PM policy)", async () => {
    const { mcp, authority } = setup();
    authority.discover.mockResolvedValueOnce({
      ok: true,
      aliases: ["app_list", "code_branches", "nav_read"],
      tools: [
        { alias: "app_list", tool: "launchpad.catalog.search", params: ["query"] },
        { alias: "code_branches", tool: "fleet.repo.branches.list", params: ["limit"] },
        { alias: "nav_read", tool: "id.nav", params: ["op", "id"] },
        { alias: "unknown_tool", tool: "shell.exec", params: ["cmd"] },
      ],
    });
    const response = await mcp("tools/list");
    expect(response.status).toBe(200);
    const json = (await response.json()) as {
      result: { tools: { name: string; inputSchema: { properties: Record<string, unknown> } }[] };
    };
    expect(json.result.tools.map((x) => x.name)).toEqual(["app_list", "code_branches", "nav_read"]);
    expect(Object.keys(json.result.tools[0].inputSchema.properties)).toEqual(["query"]);
    expect(Object.keys(json.result.tools[1].inputSchema.properties)).toEqual(["limit"]);
    expect(Object.keys(json.result.tools[2].inputSchema.properties)).toEqual(["op", "id"]);
    expect(authority.discover).toHaveBeenCalledWith(token, MANAGED_RESOURCE);
  });
  it("calls only the canonical provider after live authorization and validates parameters again", async () => {
    const { mcp, authority } = setup();
    const fetcher = vi.spyOn(globalThis, "fetch").mockResolvedValue(
      new Response(
        JSON.stringify([
          { id: "simple-maze", title: "Simple Maze", description: "A maze", service: false },
          { id: "private", title: "Other", service: false, private: true },
        ]),
        { headers: { "content-type": "application/json" } },
      ),
    );
    try {
      const result = await mcp("tools/call", { name: "app_list", arguments: { query: "maze" } });
      expect(result.status).toBe(200);
      expect(await result.text()).toContain("simple-maze");
      expect(fetcher).toHaveBeenCalledTimes(1);
      expect(authority.authorize).toHaveBeenCalledWith(token, MANAGED_RESOURCE, "app_list", { query: "maze" });
      authority.authorize.mockResolvedValueOnce({
        ok: true,
        alias: "app_list",
        tool: "launchpad.catalog.search",
        args: { limit: 900, url: "https://other.invalid" },
      });
      expect(await (await mcp("tools/call", { name: "app_list" })).text()).toContain("invalid_args");
      expect(fetcher).toHaveBeenCalledTimes(1);
      authority.authorize.mockResolvedValueOnce({ ok: false, reason: "not_allowed" });
      expect((await mcp("tools/call", { name: "launchpad.catalog.search" })).status).toBe(403);
      expect(fetcher).toHaveBeenCalledTimes(1);
    } finally {
      fetcher.mockRestore();
    }
  });
  it("fails closed on revoked/absent authority, malformed reserved tokens and upstream selectors", async () => {
    const { authority, mcp, env, kv } = setup();
    authority.discover.mockResolvedValueOnce({ ok: false, reason: "invalid_token" });
    expect((await mcp("tools/list")).status).toBe(401);
    expect((await mcp("tools/list", {}, token, "/mcp", { ...env, PM_MANAGED_AUTHORITY: undefined })).status).toBe(401);
    expect((await mcp("tools/list", {}, "pmat_broken")).status).toBe(401);
    expect((await mcp("tools/list", {}, token, "/mcp?ns=*")).status).toBe(400);
    authority.discover.mockRejectedValueOnce(new Error("unavailable"));
    expect((await mcp("tools/list")).status).toBe(503);
    expect(kv.get).not.toHaveBeenCalled();
  });
  it("dispatches id.nav and fleet.* calls with bounded synthetic grants and refuses unknown tools (oracle: multi-namespace dispatch)", async () => {
    const { handleManagedMcp } = await import("../src/managed-mcp");
    const { authority, env } = setup();
    const idNav = vi.fn(async () => ({ ok: true as const, data: { neighbors: ["n1"] } }));
    const fleetCall = vi.fn(async (_msg, _req, _env, tok) => ({
      status: 200,
      extraHeaders: { "cache-control": "no-store" },
      message: {
        jsonrpc: "2.0" as const,
        id: 1,
        result: { scope: tok.scope, capabilities: tok.capabilities, repos: tok.repos },
      },
    }));
    const call = (name: string, args: Record<string, unknown> = {}) =>
      handleManagedMcp(
        new Request(issuer + "/mcp", {
          method: "POST",
          headers: { authorization: "Bearer " + token, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }),
        }),
        token,
        authority,
        env,
        { idNav, fleetCall },
      );

    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "nav_read",
      tool: "id.nav",
      args: { op: "neighbors", id: "abc" },
    });
    const navRes = await call("nav_read", { op: "neighbors", id: "abc" });
    expect(navRes.status).toBe(200);
    expect(idNav).toHaveBeenCalledWith(
      { ownerVerified: true, capabilities: ["id.nav"], scopes: ["id:nav:read"] },
      { op: "neighbors", id: "abc" },
      env,
    );

    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "pr_create",
      tool: "fleet.pr.create",
      args: { repo: "developing-today/code", title: "t", body: "b", head: "h", base: "main" },
      repos: ["developing-today/code"],
    });
    const prRes = await call("pr_create", { title: "t", body: "b", head: "h", base: "main" });
    expect(prRes.status).toBe(200);
    expect((await prRes.json()) as { result: unknown }).toMatchObject({
      result: {
        scope: "fleet:pr:write",
        capabilities: ["fleet.pr.create"],
        repos: ["developing-today/code"],
      },
    });

    // When grant.repos is omitted, args.repo MUST NOT be copied into synthetic TokenRecord.repos.
    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "issue_create",
      tool: "fleet.issue.create",
      args: { repo: "developing-today/code", title: "bug", labels: ["bug"] },
    });
    const issueRes = await call("issue_create", { title: "bug", labels: ["bug"] });
    expect(issueRes.status).toBe(200);
    expect((await issueRes.json()) as { result: unknown }).toMatchObject({
      result: {
        scope: "fleet:issue:write",
        capabilities: ["fleet.issue.create"],
        repos: [],
      },
    });

    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "bad",
      tool: "shell.exec",
      args: { cmd: "id" },
    });
    const badRes = await call("bad", { cmd: "id" });
    expect(badRes.status).toBe(403);
    expect(fleetCall).toHaveBeenCalledTimes(2);
  });

  it("enforces authoritative grant.repos via real authorizeFleetToolCall (oracle: fail-closed repo allowlist)", async () => {
    const { handleManagedMcp } = await import("../src/managed-mcp");
    const { authorizeFleetToolCall } = await import("../src/fleet-mcp");
    const { authority, env } = setup();

    const realAuthzFleetCall = async (
      msg: { id?: unknown; params?: { name?: string; arguments?: Record<string, unknown> } },
      _req: Request,
      _env: unknown,
      tok: Parameters<typeof authorizeFleetToolCall>[0],
    ) => {
      const toolName = msg.params?.name ?? "";
      const toolArgs = msg.params?.arguments ?? {};
      const authz = authorizeFleetToolCall(tok, toolName, toolArgs);
      if (!authz.ok) {
        return {
          status: authz.status,
          extraHeaders: { "cache-control": "no-store" },
          message: {
            jsonrpc: "2.0" as const,
            id: msg.id ?? 1,
            error: { code: -32004, message: authz.message, data: { error: authz.error } },
          },
        };
      }
      return {
        status: 200,
        extraHeaders: { "cache-control": "no-store" },
        message: {
          jsonrpc: "2.0" as const,
          id: msg.id ?? 1,
          result: { allowed: true, repo: authz.repo, repos: tok.repos, scope: tok.scope },
        },
      };
    };

    const call = (name: string, args: Record<string, unknown>) =>
      handleManagedMcp(
        new Request(issuer + "/mcp", {
          method: "POST",
          headers: { authorization: "Bearer " + token, "content-type": "application/json" },
          body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }),
        }),
        token,
        authority,
        env,
        { fleetCall: realAuthzFleetCall },
      );

    // Authorized when grant.repos includes requested repo.
    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "pr_create",
      tool: "fleet.pr.create",
      args: { repo: "developing-today/code", title: "t", body: "b", head: "h", base: "main" },
      repos: ["developing-today/code"],
    });
    const allowRes = await call("pr_create", { repo: "developing-today/code", title: "t" });
    expect(allowRes.status).toBe(200);
    expect((await allowRes.json()) as { result: unknown }).toMatchObject({
      result: {
        allowed: true,
        repo: "developing-today/code",
        repos: ["developing-today/code"],
        scope: "fleet:pr:write",
      },
    });

    // Denied fail-closed when grant.repos is [].
    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "pr_create",
      tool: "fleet.pr.create",
      args: { repo: "developing-today/code", title: "t", body: "b", head: "h", base: "main" },
      repos: [],
    });
    const emptyReposRes = await call("pr_create", { repo: "developing-today/code", title: "t" });
    expect(emptyReposRes.status).toBe(403);
    expect((await emptyReposRes.json()) as { error: unknown }).toMatchObject({
      error: { data: { error: "forbidden_capability" } },
    });

    // Denied fail-closed when grant.repos omits the requested repo.
    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "pr_create",
      tool: "fleet.pr.create",
      args: { repo: "developing-today/code", title: "t", body: "b", head: "h", base: "main" },
      repos: ["developing-today/other"],
    });
    const wrongRepoRes = await call("pr_create", { repo: "developing-today/code", title: "t" });
    expect(wrongRepoRes.status).toBe(403);
    expect((await wrongRepoRes.json()) as { error: unknown }).toMatchObject({
      error: { data: { error: "forbidden_capability" } },
    });
  });

  it("enforces lifted M2 caps, expands namespace wildcards, dispatches git.replica.*, and passes bridge args", async () => {
    const { MAX_MANAGED_SCOPES, MAX_MANAGED_TOOLS, MAX_TOOL_BODY, handleManagedMcp } = await import(
      "../src/managed-mcp"
    );
    const { resolveBridgeSelector } = await import("../src/index");
    const { isForbiddenFleetTool } = await import("../src/fleet-mcp");
    expect(MAX_TOOL_BODY).toBe(262144);
    expect(MAX_MANAGED_SCOPES).toBe(64);
    expect(MAX_MANAGED_TOOLS).toBe(256);

    // Bridge selector honors caller-configured ns restriction when provided.
    expect(resolveBridgeSelector(undefined).mode).toBe("full");
    expect(resolveBridgeSelector({ ns: "codedb,fff" })).toEqual({
      raw: "codedb,fff",
      profile: "codedb,fff",
      mode: "selected",
      namespaces: ["codedb", "fff"],
    });
    expect(resolveBridgeSelector({ ns: ["git", "docs"] })).toEqual({
      raw: "git,docs",
      profile: "git,docs",
      mode: "selected",
      namespaces: ["git", "docs"],
    });

    // Metadata-only fleet.secrets.{list,exists,sync_status} and write-only fleet.secrets.sync allowed; raw secret/exec blocked.
    expect(isForbiddenFleetTool("fleet.secrets.list")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.exists")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.sync_status")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.sync")).toBe(false);
    expect(isForbiddenFleetTool("fleet.secrets.export")).toBe(true);
    expect(isForbiddenFleetTool("fleet.secrets.get")).toBe(true);
    expect(isForbiddenFleetTool("fleet.shell.exec")).toBe(true);

    const { authority, env } = setup();
    const gitReplicaCall = vi.fn(async () => ({ ok: true as const, data: { stale: false } }));
    const proxyBridge = vi.fn(async () => new Response(JSON.stringify({ ok: true }), { status: 200 }));

    authority.discover.mockResolvedValueOnce({
      ok: true,
      aliases: ["replica_all"],
      tools: [{ alias: "replica_all", tool: "git.replica.*", params: [] }],
    });
    const listRes = await handleManagedMcp(
      new Request(issuer + "/mcp", {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list", params: {} }),
      }),
      token,
      authority,
      env,
      { gitReplicaCall },
    );
    expect(listRes.status).toBe(200);
    const listJson = (await listRes.json()) as { result: { tools: { name: string }[] } };
    expect(listJson.result.tools.map((t) => t.name)).toContain("git.replica.status");
    expect(listJson.result.tools.map((t) => t.name)).toContain("git.replica.repos.list");

    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "replica_status",
      tool: "git.replica.status",
      args: { repo: "developing-today/code" },
    });
    const repRes = await handleManagedMcp(
      new Request(issuer + "/mcp", {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 2,
          method: "tools/call",
          params: { name: "replica_status", arguments: { repo: "developing-today/code" } },
        }),
      }),
      token,
      authority,
      env,
      { gitReplicaCall },
    );
    expect(repRes.status).toBe(200);
    expect(gitReplicaCall).toHaveBeenCalledTimes(1);

    // Bridge fallback passes bridgeGrant.args (including ns restriction) to proxyBridge.
    authority.authorize.mockResolvedValueOnce({ ok: false, reason: "not_allowed" });
    authority.discover.mockResolvedValueOnce({
      ok: true,
      aliases: ["bridge_ro"],
      tools: [{ alias: "bridge_ro", tool: "mcpx.bridge", params: ["ns"] }],
    });
    authority.authorize.mockResolvedValueOnce({
      ok: true,
      alias: "bridge_ro",
      tool: "mcpx.bridge",
      args: { ns: "codedb" },
    });
    const bridgeRes = await handleManagedMcp(
      new Request(issuer + "/mcp", {
        method: "POST",
        headers: { authorization: "Bearer " + token, "content-type": "application/json" },
        body: JSON.stringify({
          jsonrpc: "2.0",
          id: 3,
          method: "tools/call",
          params: { name: "mcpx_namespaces", arguments: {} },
        }),
      }),
      token,
      authority,
      env,
      { proxyBridge },
    );
    expect(bridgeRes.status).toBe(200);
    expect(proxyBridge).toHaveBeenCalledWith(expect.any(Request), env, expect.any(String), { ns: "codedb" });
  });
});
