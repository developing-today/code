import { describe, expect, it, vi } from "vitest";
import {
  buildUpstreamHeaders,
  prefixToolName,
  proxyToolCall,
  proxyToolsList,
  unprefixToolName,
} from "../src/upstream-proxy";
import {
  ALL_CANONICAL_SCOPES,
  UPSTREAM_REGISTRY,
  findUpstreamByToolName,
  isValidCanonicalCapability,
  scrubSecrets,
} from "../src/upstream-registry";

describe("upstream-proxy", () => {
  it("strips caller auth, cookie, cf-access-*, x-fleet-*, and x-mcp-* headers and injects upstream auth", () => {
    const headers = buildUpstreamHeaders(
      {
        authorization: "Bearer caller-token",
        cookie: "session=abc",
        "cf-access-jwt-assertion": "jwt",
        "cf-access-client-id": "caller-id",
        "x-fleet-spoof": "evil",
        "x-mcp-tenant": "evil",
        "x-custom-ok": "keep",
      },
      { authorization: "Bearer upstream-secret-token" },
    );
    expect(headers.get("authorization")).toBe("Bearer upstream-secret-token");
    expect(headers.get("cookie")).toBeNull();
    expect(headers.get("cf-access-jwt-assertion")).toBeNull();
    expect(headers.get("cf-access-client-id")).toBeNull();
    expect(headers.get("x-fleet-spoof")).toBeNull();
    expect(headers.get("x-mcp-tenant")).toBeNull();
    expect(headers.get("x-custom-ok")).toBe("keep");
    expect(headers.get("content-type")).toBe("application/json");
  });

  it("prefixes tool names on tools/list and strips prefix on tools/call with redirect: manual", async () => {
    const calls: Array<{ url: string; init?: RequestInit }> = [];
    const mockFetch = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      calls.push({ url, init });
      const body = JSON.parse(String(init?.body ?? "{}")) as { method?: string; params?: { name?: string } };
      if (body.method === "tools/list") {
        return new Response(
          JSON.stringify({
            jsonrpc: "2.0",
            id: 1,
            result: {
              tools: [{ name: "search", description: "Atlas search", inputSchema: { type: "object" } }],
            },
          }),
          { status: 200, headers: { "content-type": "application/json" } },
        );
      }
      expect(body.params?.name).toBe("search");
      return new Response(
        JSON.stringify({
          jsonrpc: "2.0",
          id: 2,
          result: { content: [{ type: "text", text: "ok secret-val-1234" }] },
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    });

    const cfg = {
      baseUrl: "https://atlas-search.example.workers.dev",
      prefix: "atlas.",
      authHeaders: { authorization: "Bearer secret-val-1234" },
      fetchImpl: mockFetch,
    };

    const listRes = await proxyToolsList(cfg, 1);
    expect(listRes.ok).toBe(true);
    if (listRes.ok) {
      expect(listRes.tools[0].name).toBe("atlas.search");
    }

    const callRes = await proxyToolCall(cfg, "atlas.search", { query: "test" }, 2);
    expect(callRes.ok).toBe(true);
    if (callRes.ok) {
      expect(JSON.stringify(callRes.result)).not.toContain("secret-val-1234");
      expect(JSON.stringify(callRes.result)).toContain("[REDACTED]");
    }
    expect(calls[0].init?.redirect).toBe("manual");
    expect(calls[1].init?.redirect).toBe("manual");
  });

  it("supports SSE Streamable-HTTP responses and refuses redirects", async () => {
    const sseFetch = vi.fn(
      async () =>
        new Response('event: message\ndata: {"jsonrpc":"2.0","id":1,"result":{"tools":[{"name":"ping"}]}}\n\n', {
          status: 200,
          headers: { "content-type": "text/event-stream" },
        }),
    );
    const sseRes = await proxyToolsList({
      baseUrl: "https://upstream.example",
      prefix: "u.",
      fetchImpl: sseFetch,
    });
    expect(sseRes.ok).toBe(true);
    if (sseRes.ok) expect(sseRes.tools[0].name).toBe("u.ping");

    const redirectFetch = vi.fn(async () => new Response(null, { status: 302, headers: { location: "https://evil" } }));
    const redRes = await proxyToolsList({
      baseUrl: "https://upstream.example",
      prefix: "u.",
      fetchImpl: redirectFetch,
    });
    expect(redRes.ok).toBe(false);
    if (!redRes.ok) expect(redRes.error).toBe("upstream_redirect_refused");
  });

  it("enforces bounded response size limits", async () => {
    const bigFetch = vi.fn(async () => new Response("x".repeat(4096), { status: 200 }));
    const res = await proxyToolsList({
      baseUrl: "https://upstream.example",
      prefix: "u.",
      maxResponseBytes: 512,
      fetchImpl: bigFetch,
    });
    expect(res.ok).toBe(false);
    if (!res.ok) expect(res.error).toBe("upstream_response_too_large");
  });

  it("handles prefix/unprefix idempotently", () => {
    expect(prefixToolName("atlas.", "search")).toBe("atlas.search");
    expect(prefixToolName("atlas.", "atlas.search")).toBe("atlas.search");
    expect(unprefixToolName("atlas.", "atlas.search")).toBe("search");
  });
});

describe("upstream-registry", () => {
  it("registers all canonical scopes and namespaces", () => {
    expect(ALL_CANONICAL_SCOPES).toContain("git:replica:read");
    expect(ALL_CANONICAL_SCOPES).toContain("fleet:secrets:meta");
    expect(ALL_CANONICAL_SCOPES).toContain("cf:read");
    expect(ALL_CANONICAL_SCOPES).toContain("turso:read");
    expect(ALL_CANONICAL_SCOPES).toContain("atlas:read");
    expect(UPSTREAM_REGISTRY.some((u) => u.prefix === "git.replica.")).toBe(true);
    expect(findUpstreamByToolName("git.replica.status")?.namespace).toBe("git.replica");
  });

  it("scrubs all configured upstream env secrets", () => {
    const out = scrubSecrets("err cf=cf-tok-9999 turso=turso-tok-8888", {
      CF_API_TOKEN: "cf-tok-9999",
      TURSO_API_TOKEN: "turso-tok-8888",
    });
    expect(out).toBe("err cf=[REDACTED] turso=[REDACTED]");
  });

  it("validates canonical capabilities and rejects bare wildcards", () => {
    expect(isValidCanonicalCapability("git.replica.*")).toBe(true);
    expect(isValidCanonicalCapability("atlas.search")).toBe(true);
    expect(isValidCanonicalCapability("cf.*")).toBe(true);
    expect(isValidCanonicalCapability("turso.*")).toBe(true);
    expect(isValidCanonicalCapability("*")).toBe(false);
    expect(isValidCanonicalCapability("ns:*")).toBe(false);
    expect(isValidCanonicalCapability("fleet")).toBe(false);
  });
});
