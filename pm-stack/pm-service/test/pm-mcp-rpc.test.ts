import { readFileSync } from "node:fs";
import { describe, expect, test } from "bun:test";
import { PM_READ_API_ROUTES, buildPmReadApiUrl, executePmReadApiRpc } from "../src/pm-mcp-rpc.ts";
import { createAsyncReadApiHandler } from "../src/read-api/async-api.ts";
import { d1AsyncDb } from "../src/tenant-store/d1.ts";
import type { D1Like, D1ResultLike } from "../src/d1-like.ts";

function fakeD1(rowsByPattern: Record<string, Record<string, unknown>[]>): D1Like {
  const mkStmt = (sql: string) => ({
    bind() {
      return this;
    },
    async first<T = Record<string, unknown>>(): Promise<T | null> {
      for (const [pat, rows] of Object.entries(rowsByPattern)) {
        if (sql.includes(pat)) return (rows[0] as T) ?? null;
      }
      return null;
    },
    async all<T = Record<string, unknown>>(): Promise<D1ResultLike<T>> {
      for (const [pat, rows] of Object.entries(rowsByPattern)) {
        if (sql.includes(pat)) return { success: true, results: rows as T[] };
      }
      return { success: true, results: [] };
    },
    async run(): Promise<D1ResultLike<Record<string, unknown>>> {
      return { success: true, results: [], meta: { changes: 0 } };
    },
  });
  return {
    prepare: mkStmt,
    async batch() {
      return [];
    },
  };
}

describe("pm-mcp-rpc (HTTP Read API <-> MCP byte-for-byte parity)", () => {
  test("oracle: zero cloudflare:workers imports in pm-mcp-rpc.ts", () => {
    const src = readFileSync(new URL("../src/pm-mcp-rpc.ts", import.meta.url), "utf8");
    expect(/^\s*(?:import|export)\b.*["']cloudflare:workers["']/m.test(src)).toBe(false);
  });

  test("oracle: exposes all 13 PM Read API routes and validates required args", () => {
    const names = Object.keys(PM_READ_API_ROUTES);
    expect(names.length).toBe(13);
    expect(buildPmReadApiUrl("pm.item.get", {})).toMatchObject({ ok: false, error: "invalid_args" });
    expect(buildPmReadApiUrl("pm.unknown", {})).toMatchObject({ ok: false, error: "unknown_tool" });
    const built = buildPmReadApiUrl("pm.search", { q: "mcpx", limit: 10, ignored: "x" });
    expect(built.ok).toBe(true);
    if (built.ok) {
      expect(built.url.pathname).toBe("/api/search.json");
      expect(built.url.searchParams.get("q")).toBe("mcpx");
      expect(built.url.searchParams.get("limit")).toBe("10");
      expect(built.url.searchParams.has("ignored")).toBe(false);
    }
  });

  test("oracle: fails closed on missing tenant or missing TENANCY_DB", async () => {
    const r1 = await executePmReadApiRpc({}, { tool: "pm.projects.list" });
    expect(r1).toMatchObject({ ok: false, status: 403, error: "tenant_unresolved" });

    const r2 = await executePmReadApiRpc({}, { tool: "pm.projects.list", tenantBindingId: "alpha" });
    expect(r2).toMatchObject({ ok: false, status: 503, error: "unavailable" });
  });

  test("oracle: returns byte-for-byte identical JSON to createAsyncReadApiHandler HTTP response", async () => {
    const bindingId = "alpha-binding";
    const dbId = "db-alpha-us";
    const tenancyDb = fakeD1({
      // createD1TenantJurisdictionResolver queries tenancy binding row
      FROM: [{ binding_id: bindingId, database_id: dbId, jurisdiction: "us", status: "active" }],
    });
    const tenantD1 = fakeD1({});
    const fixedNow = () => "2026-12-31T00:00:00.000Z";
    const httpHandler = createAsyncReadApiHandler({ db: d1AsyncDb(tenantD1), now: fixedNow });

    for (const [tool, spec] of Object.entries(PM_READ_API_ROUTES)) {
      const args: Record<string, unknown> = {};
      for (const reqParam of spec.requiredParams) args[reqParam] = "code#1";
      const built = buildPmReadApiUrl(tool, args);
      expect(built.ok).toBe(true);
      if (!built.ok) continue;

      const httpResp = await httpHandler(new Request(built.url.toString(), { method: "GET" }));
      const httpBody = await httpResp.text();
      const rpcRes = await executePmReadApiRpc(
        {
          TENANCY_DB: tenancyDb,
          PM_TENANT_US_D1: tenantD1,
          PM_BROWSER_BINDING_ID: bindingId,
          PM_BROWSER_DATABASE_ID: dbId,
          PM_BROWSER_JURISDICTION: "us",
        },
        { tool, args, tenantBindingId: bindingId, now: fixedNow },
      );

      expect(rpcRes.status).toBe(httpResp.status);
      if (httpResp.ok) {
        expect(rpcRes.ok).toBe(true);
        if (rpcRes.ok) {
          expect(JSON.stringify(rpcRes.data)).toBe(httpBody);
        }
      } else {
        expect(rpcRes.ok).toBe(false);
      }
    }
  });
});
