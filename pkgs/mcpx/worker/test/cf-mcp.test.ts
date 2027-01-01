import { describe, expect, it, vi } from "vitest";
import {
  CF_SCOPES,
  CF_TOOL_DEFINITIONS,
  CF_TOOL_REQUIRED_SCOPES,
  handleCfToolCall,
  isCfConfigured,
  isReadOnlySql,
  type CfEnv,
} from "../src/cf-mcp";

const env: CfEnv = {
  CF_API_TOKEN: "cf_secret_api_token_abcdef",
  CF_ACCOUNT_ID: "acct1234567890",
};

const readCtx = {
  clientId: "agent-cf-read",
  ownerVerified: true,
  grantedScopes: new Set([CF_SCOPES.READ]),
};

const writeCtx = {
  clientId: "agent-cf-write",
  ownerVerified: true,
  grantedScopes: new Set([CF_SCOPES.READ, CF_SCOPES.WRITE]),
};

describe("cf-mcp adapter", () => {
  it("exports definitions matching required scopes", () => {
    expect(CF_TOOL_DEFINITIONS.length).toBe(Object.keys(CF_TOOL_REQUIRED_SCOPES).length);
    for (const def of CF_TOOL_DEFINITIONS) {
      expect(CF_TOOL_REQUIRED_SCOPES[def.name]).toBeDefined();
    }
  });

  it("fails closed with 503 cf_unconfigured when token or account id is missing", async () => {
    const fetchFn = vi.fn();
    expect(isCfConfigured({})).toBe(false);
    expect(isCfConfigured({ CF_API_TOKEN: "tok" })).toBe(false);
    expect(isCfConfigured({ CF_ACCOUNT_ID: "acct" })).toBe(false);
    expect(isCfConfigured({ CF_API_TOKEN: "tok", CF_ACCOUNT_ID: "bad/id" })).toBe(false);

    const res = await handleCfToolCall("cf.account.get", {}, {}, readCtx, fetchFn);
    expect(res).toMatchObject({ ok: false, status: 503, error: "cf_unconfigured" });
    expect(fetchFn).not.toHaveBeenCalled();
  });

  it("guards read-only vs mutating SQL statements accurately", () => {
    expect(isReadOnlySql("SELECT * FROM items WHERE id = 1")).toBe(true);
    expect(isReadOnlySql("  -- comment\nSELECT 1;")).toBe(true);
    expect(isReadOnlySql("PRAGMA table_info(items)")).toBe(true);
    expect(isReadOnlySql("EXPLAIN SELECT 1")).toBe(true);
    expect(isReadOnlySql("WITH cte AS (SELECT 1) SELECT * FROM cte")).toBe(true);
    expect(isReadOnlySql("SELECT 'DROP TABLE x'")).toBe(true);

    expect(isReadOnlySql("INSERT INTO items VALUES (1)")).toBe(false);
    expect(isReadOnlySql("UPDATE items SET a = 1")).toBe(false);
    expect(isReadOnlySql("DELETE FROM items")).toBe(false);
    expect(isReadOnlySql("DROP TABLE items")).toBe(false);
    expect(isReadOnlySql("SELECT 1; DELETE FROM items")).toBe(false);
    expect(isReadOnlySql("WITH d AS (DELETE FROM items RETURNING *) SELECT * FROM d")).toBe(false);
  });

  it("allows read-only cf.d1.query under cf:read and blocks mutations without cf:write", async () => {
    const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
      expect(url).toBe("https://api.cloudflare.com/client/v4/accounts/acct1234567890/d1/database/db-1/query");
      expect(init.method).toBe("POST");
      expect(init.redirect).toBe("manual");
      return new Response(JSON.stringify({ success: true, result: [{ results: [{ id: 1 }] }] }), {
        headers: { "content-type": "application/json" },
      });
    });

    const okRead = await handleCfToolCall(
      "cf.d1.query",
      { database_id: "db-1", sql: "SELECT id FROM items" },
      env,
      readCtx,
      fetchFn,
    );
    expect(okRead.ok).toBe(true);
    expect(fetchFn).toHaveBeenCalledOnce();

    const deniedWrite = await handleCfToolCall(
      "cf.d1.query",
      { database_id: "db-1", sql: "DELETE FROM items" },
      env,
      readCtx,
      fetchFn,
    );
    expect(deniedWrite).toMatchObject({ ok: false, status: 403, error: "forbidden_capability" });
    expect(fetchFn).toHaveBeenCalledOnce();

    const okWrite = await handleCfToolCall(
      "cf.d1.query",
      { database_id: "db-1", sql: "DELETE FROM items WHERE id = ?", params: [1] },
      env,
      writeCtx,
      fetchFn,
    );
    expect(okWrite.ok).toBe(true);
    expect(fetchFn).toHaveBeenCalledTimes(2);
  });

  it("dispatches cf:read and cf:write endpoints with Bearer auth and redirect: manual", async () => {
    const calls: Array<{ url: string; method: string; auth: string | null; redirect?: string }> = [];
    const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
      calls.push({
        url,
        method: init.method ?? "GET",
        auth: new Headers(init.headers).get("authorization"),
        redirect: init.redirect,
      });
      return new Response(JSON.stringify({ success: true, result: {} }), {
        headers: { "content-type": "application/json" },
      });
    });

    await handleCfToolCall("cf.account.get", {}, env, readCtx, fetchFn);
    await handleCfToolCall("cf.zones.list", { name: "security.cab" }, env, readCtx, fetchFn);
    await handleCfToolCall("cf.dns.list", { zone_id: "z1", type: "A" }, env, readCtx, fetchFn);
    await handleCfToolCall("cf.workers.list", {}, env, readCtx, fetchFn);
    await handleCfToolCall("cf.workers.versions.list", { script_name: "mcpx" }, env, readCtx, fetchFn);
    await handleCfToolCall("cf.workers.deployments.list", { script_name: "mcpx" }, env, readCtx, fetchFn);
    await handleCfToolCall("cf.kv.namespaces.list", {}, env, readCtx, fetchFn);
    await handleCfToolCall("cf.kv.keys.list", { namespace_id: "ns1", prefix: "id_key:" }, env, readCtx, fetchFn);
    await handleCfToolCall("cf.d1.databases.list", {}, env, readCtx, fetchFn);
    await handleCfToolCall("cf.r2.buckets.list", {}, env, readCtx, fetchFn);
    await handleCfToolCall("cf.queues.list", {}, env, readCtx, fetchFn);
    await handleCfToolCall("cf.routes.list", { zone_id: "z1" }, env, readCtx, fetchFn);
    await handleCfToolCall(
      "cf.dns.upsert",
      { zone_id: "z1", type: "TXT", name: "a.security.cab", content: "v=1" },
      env,
      writeCtx,
      fetchFn,
    );
    await handleCfToolCall("cf.kv.put", { namespace_id: "ns1", key: "k1", value: "v1" }, env, writeCtx, fetchFn);
    await handleCfToolCall("cf.kv.delete", { namespace_id: "ns1", key: "k1" }, env, writeCtx, fetchFn);
    await handleCfToolCall("cf.r2.bucket.create", { name: "my-new-bucket" }, env, writeCtx, fetchFn);

    expect(calls).toHaveLength(16);
    for (const c of calls) {
      expect(c.auth).toBe(`Bearer ${env.CF_API_TOKEN}`);
      expect(c.redirect).toBe("manual");
    }
    expect(calls[12]).toMatchObject({
      url: "https://api.cloudflare.com/client/v4/zones/z1/dns_records",
      method: "POST",
    });
    expect(calls[14]).toMatchObject({
      url: "https://api.cloudflare.com/client/v4/accounts/acct1234567890/storage/kv/namespaces/ns1/values/k1",
      method: "DELETE",
    });
  });

  it("scrubs CF_API_TOKEN on upstream failure", async () => {
    const fetchFn = async () => {
      throw new Error(`boom ${env.CF_API_TOKEN}`);
    };
    const res = await handleCfToolCall("cf.workers.list", {}, env, readCtx, fetchFn);
    expect(res.ok).toBe(false);
    if (!res.ok) {
      expect(res.message).not.toContain(env.CF_API_TOKEN!);
      expect(res.message).toContain("[REDACTED]");
    }
  });
});
