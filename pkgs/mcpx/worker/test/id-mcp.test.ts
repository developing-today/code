import { describe, expect, it, vi } from "vitest";
import { ID_NAV_SCOPE, ID_NAV_TOOL, callIdNav, type IdNavEnv } from "../src/id-mcp";

const owner = {
  ownerVerified: true,
  scopes: [ID_NAV_SCOPE],
  capabilities: [ID_NAV_TOOL],
};

const env: IdNavEnv = {
  ID_NAV_BASE: "https://id-nav.internal",
  ID_NAV_SERVICE_TOKEN: "svc_id_nav_secret_001",
};

describe("private read-only id.nav adapter", () => {
  it("requires verified owner, exact id:nav:read scope, and exact id.nav capability", async () => {
    const fetchNav = vi.fn();
    for (const caller of [
      undefined,
      { ...owner, ownerVerified: false },
      { ...owner, scopes: ["fleet:read"] },
      { ...owner, capabilities: ["id.*"] },
      { ...owner, capabilities: [] },
    ]) {
      expect(await callIdNav(caller, { op: "neighbors", id: "obj-1" }, env, fetchNav)).toEqual({
        ok: false,
        error: "forbidden_capability",
      });
    }
    expect(fetchNav).not.toHaveBeenCalled();
  });

  it("rejects invalid arguments and enforces target only on path", async () => {
    const fetchNav = vi.fn();
    for (const args of [
      null,
      [],
      {},
      { op: "delete", id: "obj-1" },
      { op: "neighbors", id: "" },
      { op: "neighbors", id: "x".repeat(129) },
      { op: "neighbors", id: "obj-1", extra: true },
      { op: "neighbors", id: "obj-1", target: "obj-2" },
      { op: "path", id: "obj-1" },
      { op: "path", id: "obj-1", target: "" },
      { op: "neighbors", id: "obj-1", limit: 0 },
      { op: "neighbors", id: "obj-1", limit: 51 },
      { op: "neighbors", id: "obj-1", max_depth: 7 },
    ]) {
      expect(await callIdNav(owner, args, env, fetchNav)).toEqual({
        ok: false,
        error: "invalid_args",
      });
    }
    expect(fetchNav).not.toHaveBeenCalled();
  });

  it("fails closed with id_nav_unconfigured when ID_NAV_BASE or ID_NAV_SERVICE_TOKEN is unset", async () => {
    const fetchNav = vi.fn();
    for (const badEnv of [
      {},
      { ID_NAV_BASE: "https://id-nav.internal" },
      { ID_NAV_SERVICE_TOKEN: "tok" },
      { ID_NAV_BASE: "file:///home/owner/.id", ID_NAV_SERVICE_TOKEN: "tok" },
    ]) {
      expect(await callIdNav(owner, { op: "neighbors", id: "obj-1" }, badEnv, fetchNav)).toEqual({
        ok: false,
        error: "id_nav_unconfigured",
      });
    }
    expect(fetchNav).not.toHaveBeenCalled();
  });

  it("POSTs to /v1/nav with redirect: manual, bearer token, and bounded JSON response", async () => {
    const fetchNav = vi.fn(
      async (_url: string, _init: RequestInit) =>
        new Response(JSON.stringify({ nodes: ["obj-2"] }), {
          headers: { "content-type": "application/json; charset=utf-8" },
        }),
    );
    const result = await callIdNav(
      owner,
      { op: "path", id: "obj-1", target: "obj-2", limit: 10, max_depth: 3 },
      env,
      fetchNav,
    );
    expect(result).toEqual({ ok: true, data: { nodes: ["obj-2"] } });
    expect(fetchNav).toHaveBeenCalledOnce();
    const [url, init] = fetchNav.mock.calls[0]!;
    expect(url).toBe("https://id-nav.internal/v1/nav");
    expect(init.method).toBe("POST");
    expect(init.redirect).toBe("manual");
    const headers = new Headers(init.headers);
    expect(headers.get("authorization")).toBe("Bearer svc_id_nav_secret_001");
    expect(headers.get("accept")).toBe("application/json");
    expect(JSON.parse(String(init.body))).toEqual({
      op: "path",
      id: "obj-1",
      target: "obj-2",
      limit: 10,
      max_depth: 3,
    });
  });

  it("fails closed on 3xx redirects, non-JSON, and oversized responses", async () => {
    const headers = { "content-type": "application/json" };
    for (const response of [
      new Response(null, { status: 302, headers: { location: "https://other.invalid/nav" } }),
      new Response("[]", { headers: { "content-type": "text/html" } }),
      new Response("{}", { headers: { ...headers, "content-length": "99999999" } }),
      new Response(new Uint8Array(257 * 1024), { headers }),
    ]) {
      expect(await callIdNav(owner, { op: "backlinks", id: "obj-1" }, env, async () => response)).toEqual({
        ok: false,
        error: "id_nav_unavailable",
      });
    }
  });
});
