import { describe, expect, it, vi } from "vitest";
import {
  ATLAS_SCOPES,
  ATLAS_TOOL_DEFINITIONS,
  ATLAS_TOOL_REQUIRED_SCOPES,
  handleAtlasToolCall,
  isAtlasConfigured,
  type AtlasEnv,
} from "../src/atlas-mcp";

const env: AtlasEnv = {
  ATLAS_SEARCH_BASE: "https://atlas-search.security.cab",
  ATLAS_SEARCH_TOKEN: "atlas_secret_token_value_123456",
};

const readCtx = {
  clientId: "agent-read-1",
  ownerVerified: true,
  grantedScopes: new Set([ATLAS_SCOPES.READ]),
};

const adminCtx = {
  clientId: "agent-admin-1",
  ownerVerified: true,
  grantedScopes: new Set([ATLAS_SCOPES.READ, ATLAS_SCOPES.ADMIN]),
};

describe("atlas-mcp adapter", () => {
  it("exports definitions matching required scopes", () => {
    expect(ATLAS_TOOL_DEFINITIONS.length).toBe(Object.keys(ATLAS_TOOL_REQUIRED_SCOPES).length);
    for (const def of ATLAS_TOOL_DEFINITIONS) {
      expect(ATLAS_TOOL_REQUIRED_SCOPES[def.name]).toBeDefined();
    }
  });

  it("fails closed with 503 atlas_unconfigured when base or token is missing", async () => {
    const fetchFn = vi.fn();
    expect(isAtlasConfigured({})).toBe(false);
    expect(isAtlasConfigured({ ATLAS_SEARCH_BASE: env.ATLAS_SEARCH_BASE })).toBe(false);
    expect(isAtlasConfigured({ ATLAS_SEARCH_TOKEN: env.ATLAS_SEARCH_TOKEN })).toBe(false);
    expect(isAtlasConfigured({ ATLAS_SEARCH_BASE: "ftp://bad", ATLAS_SEARCH_TOKEN: "tok" })).toBe(false);

    const res = await handleAtlasToolCall("atlas.search", { query: "test" }, {}, readCtx, fetchFn);
    expect(res).toMatchObject({ ok: false, status: 503, error: "atlas_unconfigured" });
    expect(fetchFn).not.toHaveBeenCalled();
  });

  it("enforces ownerVerified and atlas:read vs atlas:admin scopes", async () => {
    const fetchFn = vi.fn();
    const unverified = await handleAtlasToolCall(
      "atlas.search",
      { query: "hi" },
      env,
      { ...readCtx, ownerVerified: false },
      fetchFn,
    );
    expect(unverified).toMatchObject({ ok: false, status: 403, error: "forbidden_capability" });

    for (const adminTool of [
      "atlas.cache.inspect",
      "atlas.cache.purge",
      "atlas.retained.audit",
      "atlas.retained.compare",
      "atlas.retained.report",
      "atlas.retained.promote",
    ]) {
      const denied = await handleAtlasToolCall(adminTool, {}, env, readCtx, fetchFn);
      expect(denied).toMatchObject({ ok: false, status: 403, error: "forbidden_capability" });
    }
    expect(fetchFn).not.toHaveBeenCalled();
  });

  it("proxies atlas.search to POST /mcp with JSON-RPC tools/call and redirect: manual", async () => {
    const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
      expect(url).toBe("https://atlas-search.security.cab/mcp");
      expect(init.method).toBe("POST");
      expect(init.redirect).toBe("manual");
      const headers = new Headers(init.headers);
      expect(headers.get("authorization")).toBe(`Bearer ${env.ATLAS_SEARCH_TOKEN}`);
      expect(headers.get("x-mcpx-client-id")).toBe("agent-read-1");
      const body = JSON.parse(String(init.body));
      expect(body).toEqual({
        jsonrpc: "2.0",
        id: 1,
        method: "tools/call",
        params: {
          name: "search",
          arguments: { query: "fleet queue", k: 5, no_cache: true, realtime: false },
        },
      });
      return new Response(
        JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          result: {
            structuredContent: {
              cache: "miss",
              key: "k1",
              query: "fleet queue",
              result: { hits: [{ id: "h1" }] },
              meta: { ceiling: "shareable" },
            },
          },
        }),
        { headers: { "content-type": "application/json" } },
      );
    });

    const res = await handleAtlasToolCall(
      "atlas.search",
      { query: "fleet queue", k: 5, no_cache: true, realtime: false },
      env,
      readCtx,
      fetchFn,
    );
    expect(res.ok).toBe(true);
    if (res.ok) {
      expect(res.data).toMatchObject({ cache: "miss", key: "k1" });
    }
  });

  it("calls all atlas:admin REST endpoints correctly", async () => {
    const calls: Array<{ url: string; method: string; body?: unknown }> = [];
    const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
      calls.push({
        url,
        method: init.method ?? "GET",
        body: init.body ? JSON.parse(String(init.body)) : undefined,
      });
      return new Response(JSON.stringify({ ok: true }), { headers: { "content-type": "application/json" } });
    });

    await handleAtlasToolCall("atlas.cache.inspect", { query: "abc", k: 10 }, env, adminCtx, fetchFn);
    await handleAtlasToolCall("atlas.cache.purge", { query: "abc", k: 10 }, env, adminCtx, fetchFn);
    await handleAtlasToolCall("atlas.retained.audit", { object: "doc-1", version: "v2" }, env, adminCtx, fetchFn);
    await handleAtlasToolCall(
      "atlas.retained.compare",
      { object: "doc-1", from: "v1", to: "v2" },
      env,
      adminCtx,
      fetchFn,
    );
    await handleAtlasToolCall("atlas.retained.report", {}, env, adminCtx, fetchFn);
    await handleAtlasToolCall("atlas.retained.promote", { class: "search-history" }, env, adminCtx, fetchFn);

    expect(calls).toEqual([
      { url: "https://atlas-search.security.cab/v1/cache/inspect?query=abc&k=10", method: "GET" },
      { url: "https://atlas-search.security.cab/v1/cache/purge", method: "POST", body: { query: "abc", k: 10 } },
      {
        url: "https://atlas-search.security.cab/v1/admin/retained/audit",
        method: "POST",
        body: { object: "doc-1", version: "v2" },
      },
      {
        url: "https://atlas-search.security.cab/v1/admin/retained/compare?object=doc-1&from=v1&to=v2",
        method: "GET",
      },
      { url: "https://atlas-search.security.cab/v1/admin/retained/report", method: "POST", body: {} },
      {
        url: "https://atlas-search.security.cab/v1/admin/retained/promote",
        method: "POST",
        body: { class: "search-history" },
      },
    ]);
  });

  it("rejects redirects and scrubs bearer tokens from error messages", async () => {
    const redirectFetch = async () =>
      new Response(null, { status: 302, headers: { location: "https://evil.invalid" } });
    const r1 = await handleAtlasToolCall("atlas.search", { query: "x" }, env, readCtx, redirectFetch);
    expect(r1).toMatchObject({ ok: false, status: 502, error: "atlas_unavailable" });

    const leakingFetch = async () => {
      throw new Error(`network fail with token ${env.ATLAS_SEARCH_TOKEN}`);
    };
    const r2 = await handleAtlasToolCall("atlas.search", { query: "x" }, env, readCtx, leakingFetch);
    expect(r2.ok).toBe(false);
    if (!r2.ok) {
      expect(r2.message).not.toContain(env.ATLAS_SEARCH_TOKEN!);
      expect(r2.message).toContain("[REDACTED]");
    }
  });
});
