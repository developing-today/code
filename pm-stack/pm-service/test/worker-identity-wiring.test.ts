import { describe, expect, test } from "bun:test";
import { handlePmServiceFetch, type PmServiceEnv } from "../src/worker.ts";
import { boardDoName } from "../src/board-do.ts";
import type { BrowserOAuthDeps, PendingLogin, PendingLoginStore } from "../src/oauth-pkce.ts";
import type { BrowserSession, BrowserSessionStore } from "../src/session.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";
import type { D1DatabaseLike, D1PreparedStatementLike } from "../src/tenant-store/d1.ts";

/**
 * Oracle: #12832's acceptance criteria, sub-slice 7a. When the
 * deployment supplies BROWSER_OAUTH, every data route resolves
 * the H/#9077 browser session to component E's binding + live
 * roles and fails closed: unauthenticated and unbound requests
 * receive no PM data on any route, and a principal with no live
 * roles receives none either — including on read routes. The
 * oracle for "no data" is the counting D1 fake (prepare() stays
 * 0) and the counting BoardDO stub (fetch() stays 0): a denial
 * that still consulted the store would be a fail-open in a
 * costume. A valid session is served, and the response carries
 * the session's sliding-expiry Set-Cookie refresh, including
 * authenticated BoardDO early errors. The H3 sliding 12h idle-cookie
 * invariant is the header oracle for every accepted request.
 */
class Pending implements PendingLoginStore {
  value: PendingLogin | null = null;
  async put(value: PendingLogin) {
    this.value = value;
  }
  async get(state: string) {
    return this.value?.state === state ? this.value : null;
  }
  async delete(state: string) {
    if (this.value?.state === state) this.value = null;
  }
}

class Sessions implements BrowserSessionStore {
  values = new Map<string, BrowserSession>();
  async get(id: string) {
    return this.values.get(id) ?? null;
  }
  async put(value: BrowserSession) {
    this.values.set(value.id, value);
  }
  async touch(id: string, lastSeenAt: number) {
    const value = this.values.get(id);
    if (value) this.values.set(id, { ...value, lastSeenAt });
  }
  async delete(id: string) {
    this.values.delete(id);
  }
}

class CountingD1 implements D1DatabaseLike {
  prepares = 0;
  prepare(_sql: string): D1PreparedStatementLike {
    this.prepares += 1;
    const statement: D1PreparedStatementLike = {
      bind: () => statement,
      all: async <T>() => ({ success: true, results: [] as T[] }),
    };
    return statement;
  }
}

class TenantMappingD1 implements D1DatabaseLike {
  prepares = 0;
  prepare(sql: string): D1PreparedStatementLike {
    this.prepares += 1;
    const statement: D1PreparedStatementLike = {
      bind: () => statement,
      all: async <T>() => ({
        success: true,
        results: sql.includes("FROM tenant_db") ? ([{ jurisdiction: "us" }] as T[]) : ([] as T[]),
      }),
    };
    return statement;
  }
}

class CountingBoardDo {
  fetches = 0;
  ids: string[] = [];
  namespace = {
    idFromName: (name: string) => {
      this.ids.push(name);
      return name;
    },
    get: (_id: string) => ({
      fetch: async (_req: Request) => {
        this.fetches += 1;
        return new Response("board-live", { status: 200 });
      },
    }),
  };
}

const NOW = 1_800_000_000_000;
const BASE = "https://pm.example.test";
const PRINCIPAL: ResolvedPrincipal = {
  accountId: "account-1",
  bindingId: "binding-1",
  roles: ["owner"],
  providerSub: "user-1",
  tokenId: "token-1",
};

function deps(sessions: Sessions, live: ResolvedPrincipal | null): BrowserOAuthDeps {
  return {
    provider: {
      authorizationEndpoint: "https://id.example.test/authorize",
      clientId: "pm-service",
      redirectUri: "https://pm.example.test/oauth/callback",
      exchangeCode: async () => {
        throw new Error("unexpected token exchange");
      },
    },
    pending: new Pending(),
    sessions,
    resolveLivePrincipal: async () => live,
    frontDoor: {
      issuer: "https://id.example.test",
      audience: "pm-service",
      jwks: { keys: [] },
      resolveAccountId: async () => "account-1",
      loadRoles: async () => ["owner"],
    },
    now: () => NOW,
  };
}

async function seededEnv(live: ResolvedPrincipal | null) {
  const sessions = new Sessions();
  await sessions.put({ id: "sess-1", principal: PRINCIPAL, createdAt: NOW, lastSeenAt: NOW });
  const d1 = new CountingD1();
  const tenancy = new TenantMappingD1();
  const boardDo = new CountingBoardDo();
  const env: PmServiceEnv = {
    BROWSER_OAUTH: deps(sessions, live),
    TENANCY_DB: tenancy,
    PM_TENANT_US_D1: d1,
    BOARD_DO: boardDo.namespace as unknown as DurableObjectNamespace,
  };
  return { env, d1, tenancy, boardDo };
}

const authed = (path: string) => new Request(`${BASE}${path}`, { headers: { cookie: "__Host-pm_session=sess-1" } });

const DATA_PATHS = ["/", "/api/projects.json", "/api/boards/board-1/subscribe", "/agent-credentials"];

describe("pm-service identity wiring (#12832 slice 7a)", () => {
  test("unauthenticated requests receive no PM data on any data route", async () => {
    const { env, d1, tenancy, boardDo } = await seededEnv(PRINCIPAL);
    for (const path of DATA_PATHS) {
      const response = await handlePmServiceFetch(new Request(`${BASE}${path}`), env);
      if (path === "/agent-credentials") {
        expect(response.status).toBe(302);
        expect(response.headers.get("location")).toBe("/login?next=%2Fagent-credentials");
        expect(response.headers.get("cache-control")).toBe("no-store");
      } else {
        expect(response.status).toBe(401);
        expect(await response.json()).toEqual({ error: "unauthenticated" });
      }
    }
    expect(d1.prepares).toBe(0);
    expect(tenancy.prepares).toBe(0);
    expect(boardDo.fetches).toBe(0);
  });

  test("a principal with no live roles is denied before any store is reached", async () => {
    const { env, d1, tenancy, boardDo } = await seededEnv({ ...PRINCIPAL, roles: [] });
    for (const path of DATA_PATHS) {
      const response = await handlePmServiceFetch(authed(path), env);
      expect(response.status).toBe(403);
      expect(await response.json()).toEqual({ error: "forbidden" });
    }
    expect(d1.prepares).toBe(0);
    expect(tenancy.prepares).toBe(0);
    expect(boardDo.fetches).toBe(0);
  });

  test("a principal with no binding is denied before any store is reached", async () => {
    const { env, d1, tenancy, boardDo } = await seededEnv({ ...PRINCIPAL, bindingId: "" });
    const response = await handlePmServiceFetch(authed("/api/projects.json"), env);
    expect(response.status).toBe(401);
    expect(await response.json()).toEqual({ error: "unauthenticated" });
    expect(d1.prepares).toBe(0);
    expect(tenancy.prepares).toBe(0);
    expect(boardDo.fetches).toBe(0);
  });

  test("a bound session with a live role is served data with the cookie refresh applied", async () => {
    const { env, d1 } = await seededEnv(PRINCIPAL);
    const response = await handlePmServiceFetch(authed("/api/projects.json"), env);
    expect(response.status).toBe(200);
    expect(d1.prepares).toBeGreaterThan(0);
    expect(response.headers.get("set-cookie")).toContain("__Host-pm_session=sess-1");
  });

  test("the session UI page is gated and carries the cookie refresh when served", async () => {
    const { env } = await seededEnv(PRINCIPAL);
    const response = await handlePmServiceFetch(authed("/agent-credentials"), env);
    expect(response.status).toBe(200);
    expect(response.headers.get("content-type")).toContain("text/html");
    expect(response.headers.get("set-cookie")).toContain("__Host-pm_session=sess-1");
  });

  test("the BoardDO subscribe route is gated and served for a bound session", async () => {
    const { env, boardDo } = await seededEnv(PRINCIPAL);
    const response = await handlePmServiceFetch(authed("/api/boards/board-1/subscribe"), env);
    expect(response.status).toBe(200);
    expect(await response.text()).toBe("board-live");
    expect(boardDo.fetches).toBe(1);
    expect(boardDo.ids).toEqual([
      boardDoName({ bindingId: PRINCIPAL.bindingId, jurisdiction: "us", boardId: "board-1" }),
    ]);
    expect(response.headers.get("set-cookie")).toContain("__Host-pm_session=sess-1");
  });

  test("the BoardDO unconfigured early error still refreshes the idle cookie", async () => {
    const sessions = new Sessions();
    await sessions.put({ id: "sess-1", principal: PRINCIPAL, createdAt: NOW, lastSeenAt: NOW });
    const tenancy = new TenantMappingD1();
    const env: PmServiceEnv = {
      BROWSER_OAUTH: deps(sessions, PRINCIPAL),
      TENANCY_DB: tenancy,
      PM_TENANT_US_D1: new CountingD1(),
    };
    const response = await handlePmServiceFetch(authed("/api/boards/board-1/subscribe"), env);
    expect(response.status).toBe(503);
    expect(await response.json()).toEqual({ error: "BoardDO is not configured" });
    expect(response.headers.get("set-cookie")).toContain("__Host-pm_session=sess-1");
    expect(response.headers.get("set-cookie")).toMatch(/Max-Age=43200/i);
  });

  test("the BoardDO malformed-id early error still refreshes the idle cookie", async () => {
    const { env } = await seededEnv(PRINCIPAL);
    const response = await handlePmServiceFetch(authed("/api/boards/%E0%A4%A/subscribe"), env);
    expect(response.status).toBe(400);
    expect(await response.json()).toEqual({ error: "malformed board id" });
    expect(response.headers.get("set-cookie")).toContain("__Host-pm_session=sess-1");
    expect(response.headers.get("set-cookie")).toMatch(/Max-Age=43200/i);
  });
});
