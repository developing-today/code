import { describe, expect, it, vi } from "vitest";
import {
  TURSO_SCOPES,
  TURSO_TOOL_DEFINITIONS,
  TURSO_TOOL_REQUIRED_SCOPES,
  handleTursoToolCall,
  isTursoPlatformConfigured,
  type TursoEnv,
} from "../src/turso-mcp";

const env: TursoEnv = {
  TURSO_PLATFORM_API_TOKEN: "turso_plat_secret_token_999",
  TURSO_ORG: "dezren39",
  TURSO_FLEET_QUEUE_TOKEN: "fq_secret_token_888",
  TURSO_ATLAS_RO_TOKEN: "atlas_ro_secret_777",
  TURSO_SQL_TOKEN: "generic_sql_secret_666",
  FLEET_HOSTED_BASE: "https://fleet-hosted.developing-today.workers.dev",
  FLEET_SECRETS_DOOR_TOKEN: "door_secret_token_555",
};

const readCtx = {
  clientId: "agent-turso-read",
  ownerVerified: true,
  grantedScopes: new Set([TURSO_SCOPES.READ]),
};

const writeCtx = {
  clientId: "agent-turso-write",
  ownerVerified: true,
  grantedScopes: new Set([TURSO_SCOPES.READ, TURSO_SCOPES.WRITE]),
};

describe("turso-mcp adapter", () => {
  it("exports definitions matching required scopes", () => {
    expect(TURSO_TOOL_DEFINITIONS.length).toBe(Object.keys(TURSO_TOOL_REQUIRED_SCOPES).length);
    for (const def of TURSO_TOOL_DEFINITIONS) {
      expect(TURSO_TOOL_REQUIRED_SCOPES[def.name]).toBeDefined();
    }
  });

  it("fails closed with 503 turso_unconfigured when required tokens are missing", async () => {
    const fetchFn = vi.fn();
    expect(isTursoPlatformConfigured({})).toBe(false);
    expect(await handleTursoToolCall("turso.databases.list", {}, {}, readCtx, fetchFn)).toMatchObject({
      ok: false,
      status: 503,
      error: "turso_unconfigured",
    });
    expect(
      await handleTursoToolCall("turso.sql.query", { database: "fleet-queue", sql: "SELECT 1" }, {}, readCtx, fetchFn),
    ).toMatchObject({
      ok: false,
      status: 503,
      error: "turso_unconfigured",
    });
    expect(fetchFn).not.toHaveBeenCalled();
  });

  it("auto-routes fleet-queue and fleet-platform through d1-gateway and others through Hrana", async () => {
    const urls: string[] = [];
    const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
      urls.push(url);
      expect(init.method).toBe("POST");
      expect(init.redirect).toBe("manual");
      return new Response(JSON.stringify({ results: [{ type: "ok" }] }), {
        headers: { "content-type": "application/json" },
      });
    });

    const r1 = await handleTursoToolCall(
      "turso.sql.query",
      { database: "fleet-queue", sql: "SELECT * FROM items WHERE id = ?", args: [42] },
      env,
      readCtx,
      fetchFn,
    );
    expect(r1.ok).toBe(true);
    if (r1.ok) expect((r1.data as { route: string }).route).toBe("d1-gateway");

    const r2 = await handleTursoToolCall(
      "turso.sql.query",
      { database: "fleet-platform", sql: "SELECT 1" },
      env,
      readCtx,
      fetchFn,
    );
    expect(r2.ok).toBe(true);
    if (r2.ok) expect((r2.data as { route: string }).route).toBe("d1-gateway");

    const r3 = await handleTursoToolCall(
      "turso.sql.query",
      { database: "atlas", sql: "SELECT 1" },
      env,
      readCtx,
      fetchFn,
    );
    expect(r3.ok).toBe(true);
    if (r3.ok) expect((r3.data as { route: string }).route).toBe("hrana");

    expect(urls).toEqual([
      "https://d1-gateway.developing-today.workers.dev/db/fleet-queue/v2/pipeline",
      "https://d1-gateway.developing-today.workers.dev/db/fleet-platform/v2/pipeline",
      "https://atlas-dezren39.aws-us-east-1.turso.io/v2/pipeline",
    ]);
  });

  it("blocks mutating SQL on turso.sql.query and allows it on turso.sql.exec with turso:write", async () => {
    const fetchFn = vi.fn(
      async () => new Response(JSON.stringify({ results: [] }), { headers: { "content-type": "application/json" } }),
    );
    const denied = await handleTursoToolCall(
      "turso.sql.query",
      { database: "my-db", sql: "DROP TABLE foo" },
      env,
      readCtx,
      fetchFn,
    );
    expect(denied).toMatchObject({ ok: false, status: 403, error: "forbidden_capability" });

    const deniedExec = await handleTursoToolCall(
      "turso.sql.exec",
      { database: "my-db", sql: "DELETE FROM foo" },
      env,
      readCtx,
      fetchFn,
    );
    expect(deniedExec).toMatchObject({ ok: false, status: 403, error: "forbidden_capability" });
    expect(fetchFn).not.toHaveBeenCalled();

    const allowedExec = await handleTursoToolCall(
      "turso.sql.exec",
      { database: "my-db", sql: "DELETE FROM foo WHERE id = ?", args: [1] },
      env,
      writeCtx,
      fetchFn,
    );
    expect(allowedExec.ok).toBe(true);
    expect(fetchFn).toHaveBeenCalledOnce();
  });

  it("turso.token.mint writes minted JWT directly to Secrets Door and NEVER returns raw JWT", async () => {
    const rawJwt = "eyJhbGciOiJFZERTQSJ9.eyJzdWIiOiJ0ZXN0In0.raw_secret_signature";
    const calls: Array<{ url: string; body?: unknown }> = [];
    const fetchFn = vi.fn(async (url: string, init: RequestInit) => {
      calls.push({ url, body: init.body ? JSON.parse(String(init.body)) : undefined });
      if (url.includes("/auth/tokens")) {
        return new Response(JSON.stringify({ jwt: rawJwt }), { headers: { "content-type": "application/json" } });
      }
      return new Response(JSON.stringify({ ok: true }), { headers: { "content-type": "application/json" } });
    });

    // Fail closed when target_secret_name is missing.
    const noRef = await handleTursoToolCall("turso.token.mint", { database: "my-db" }, env, writeCtx, fetchFn);
    expect(noRef).toMatchObject({ ok: false, status: 400, error: "invalid_args" });

    // Fail closed when Secrets Door is unconfigured.
    const noDoor = await handleTursoToolCall(
      "turso.token.mint",
      { database: "my-db", target_secret_name: "turso.my-db-ro" },
      { TURSO_PLATFORM_API_TOKEN: env.TURSO_PLATFORM_API_TOKEN },
      writeCtx,
      fetchFn,
    );
    expect(noDoor).toMatchObject({ ok: false, status: 503, error: "turso_unconfigured" });
    expect(fetchFn).not.toHaveBeenCalled();

    const okMint = await handleTursoToolCall(
      "turso.token.mint",
      { database: "my-db", authorization: "read-only", expiration: "7d", target_secret_name: "turso.my-db-ro" },
      env,
      writeCtx,
      fetchFn,
    );
    expect(okMint).toEqual({
      ok: true,
      data: {
        database: "my-db",
        authorization: "read-only",
        expiration: "7d",
        secret_name: "turso.my-db-ro",
        delivered: true,
      },
    });
    expect(JSON.stringify(okMint)).not.toContain(rawJwt);
    expect(calls[0]?.url).toBe(
      "https://api.turso.tech/v1/organizations/dezren39/databases/my-db/auth/tokens?authorization=read-only&expiration=7d",
    );
    expect(calls[1]).toEqual({
      url: "https://fleet-hosted.developing-today.workers.dev/v1/secrets/sync",
      body: { name: "turso.my-db-ro", value: rawJwt },
    });
  });
});
