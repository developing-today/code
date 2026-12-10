import { describe, expect, test } from "bun:test";
import { Database } from "bun:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { createBrowserOAuthComposition } from "../src/browser-oauth-composition.ts";
import {
  D1BrowserSessionStore,
  type BrowserOAuthD1Database,
  type BrowserOAuthD1Statement,
} from "../src/browser-oauth-storage.ts";
import { handlePmServiceFetch, type PmServiceEnv } from "../src/worker.ts";
import type { D1DatabaseLike, D1PreparedStatementLike } from "../src/tenant-store/d1.ts";
import type { BrowserSession } from "../src/session.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";

function d1Oracle(db: Database): BrowserOAuthD1Database {
  return {
    prepare(sql: string) {
      let values: (string | number | null)[] = [];
      const statement = {
        bind(...boundValues: (string | number | null)[]) {
          values = boundValues;
          return statement;
        },
        async all<T>() {
          try {
            return { success: true, results: db.query(sql).all(...values) as T[] };
          } catch {
            return { success: false, results: [] };
          }
        },
        async run() {
          try {
            db.query(sql).run(...values);
            return { success: true };
          } catch {
            return { success: false };
          }
        },
      };
      return statement as unknown as BrowserOAuthD1Statement;
    },
  };
}

function readOnlyD1(counter: { prepares: number }): D1DatabaseLike {
  return {
    prepare(_sql: string) {
      counter.prepares += 1;
      const statement: D1PreparedStatementLike = {
        bind: () => statement,
        all: async <T>() => ({ success: true, results: [] as T[] }),
      };
      return statement;
    },
  };
}

function seedCentralTenancy(db: Database, jurisdiction = "eu") {
  db.exec("PRAGMA foreign_keys = ON");
  const migrations = join(import.meta.dir, "../../../pkgs/id/hosted-worker/tenancy/migrations");
  for (const file of readdirSync(migrations)
    .filter((name) => name.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(migrations, file), "utf8"));
  }
  db.prepare("INSERT INTO account (account_id, sub, created_at, state, tier) VALUES (?, ?, ?, 'active', 'free')").run(
    "account-1",
    "account-subject-1",
    "2026-01-01T00:00:00Z",
  );
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, ?, 'active', ?)",
  ).run("binding-1", "account-1", "a".repeat(64), "2026-01-01T00:00:00Z");
  db.prepare(
    "INSERT INTO identity_link (link_id, account_id, door, provider_sub, linked_at, linked_by) VALUES (?, ?, 'devtoday', ?, ?, ?)",
  ).run("link-1", "account-1", "provider-sub-1", "2026-01-01T00:00:00Z", "binding-1");
  db.prepare(
    "INSERT INTO role_grant (binding_id, role, scope, granted_at, granted_by) VALUES (?, 'owner', ?, ?, ?)",
  ).run("binding-1", "binding-1", "2026-01-01T00:00:00Z", "binding-1");
  db.prepare(
    `INSERT INTO tenant_db (
      tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction,
      backend, state, schema_version, created_at, database_id
    ) VALUES (?, 'user_hosted', NULL, NULL, ?, 'd1', 'active', 3, ?, ?)`,
  ).run("binding-1", jurisdiction, "2026-01-01T00:00:00Z", `d1-${jurisdiction}`);
}

function seedAuthSchema(db: Database): void {
  db.exec(readFileSync(join(import.meta.dir, "../migrations/0001_browser_oauth.sql"), "utf8"));
}

const PRINCIPAL: ResolvedPrincipal = {
  accountId: "account-1",
  bindingId: "binding-1",
  roles: ["owner"],
  providerSub: "provider-sub-1",
  tokenId: "provider-token-1",
};

const NOW = 1_800_000_000_000;
const OAUTH_ENV = {
  PM_OAUTH_ISSUER: "https://identity.example.test",
  PM_OAUTH_AUTHORIZATION_ENDPOINT: "https://identity.example.test/authorize",
  PM_OAUTH_TOKEN_ENDPOINT: "https://identity.example.test/token",
  PM_OAUTH_JWKS_URL: "https://identity.example.test/.well-known/jwks.json",
  PM_OAUTH_CLIENT_ID: "pm-service",
  PM_OAUTH_CLIENT_SECRET: "test-secret-is-only-in-memory",
  PM_OAUTH_REDIRECT_URI: "https://pm.example.test/oauth/callback",
};

describe("pm-service production OAuth composition and jurisdiction routing", () => {
  test("builds persistent OAuth stores and the live-principal resolver from configured bindings", async () => {
    const central = new Database(":memory:");
    const auth = new Database(":memory:");
    try {
      seedCentralTenancy(central);
      seedAuthSchema(auth);
      const fetchCalls: Request[] = [];
      const composition = await createBrowserOAuthComposition(
        { ...OAUTH_ENV, TENANCY_DB: d1Oracle(central), PM_AUTH_DB: d1Oracle(auth) },
        {
          now: () => NOW,
          fetchImpl: async (input, init) => {
            fetchCalls.push(new Request(input, init));
            return Response.json({ keys: [{ kty: "RSA", kid: "test", alg: "RS256", n: "AQ", e: "AQAB" }] });
          },
        },
      );
      expect(composition).not.toBeNull();
      expect(fetchCalls.map((call) => call.url)).toEqual([OAUTH_ENV.PM_OAUTH_JWKS_URL]);
      if (!composition) throw new Error("OAuth composition did not build");

      const session: BrowserSession = {
        id: "session-1",
        principal: PRINCIPAL,
        createdAt: NOW,
        lastSeenAt: NOW,
      };
      await composition.sessions.put(session);
      await expect(composition.resolveLivePrincipal(session)).resolves.toEqual(PRINCIPAL);
      await composition.audit?.({
        event: "login",
        sessionId: session.id,
        accountId: "account-1",
        bindingId: "binding-1",
        at: NOW,
      });
      expect(dbCount(auth, "pm_browser_session")).toBe(1);
      expect(dbCount(auth, "pm_browser_session_audit")).toBe(1);
    } finally {
      central.close();
      auth.close();
    }
  });

  test("configured login starts Code+PKCE and stores its verifier server-side", async () => {
    const central = new Database(":memory:");
    const auth = new Database(":memory:");
    try {
      seedCentralTenancy(central);
      seedAuthSchema(auth);
      const composition = await createBrowserOAuthComposition(
        { ...OAUTH_ENV, TENANCY_DB: d1Oracle(central), PM_AUTH_DB: d1Oracle(auth) },
        {
          now: () => NOW,
          fetchImpl: async () =>
            Response.json({ keys: [{ kty: "RSA", kid: "test", alg: "RS256", n: "AQ", e: "AQAB" }] }),
        },
      );
      expect(composition).not.toBeNull();
      if (!composition) throw new Error("OAuth composition did not build");
      const response = await handlePmServiceFetch(new Request("https://pm.example.test/login"), {
        ...OAUTH_ENV,
        TENANCY_DB: d1Oracle(central),
        PM_AUTH_DB: d1Oracle(auth),
        BROWSER_OAUTH: composition,
      });
      expect(response.status).toBe(302);
      expect(response.headers.get("location")).toContain("https://identity.example.test/authorize?");
      expect(response.headers.get("location")).toContain("code_challenge_method=S256");
      expect(response.headers.get("set-cookie")).toContain("__Host-pm_oauth_state=");
      expect(dbCount(auth, "pm_oauth_pending_login")).toBe(1);
      expect(auth.query("SELECT verifier FROM pm_oauth_pending_login").get()?.verifier).toBeString();
    } finally {
      central.close();
      auth.close();
    }
  });

  test("missing production OAuth bindings fail closed before any tenant store read", async () => {
    const counter = { prepares: 0 };
    const response = await handlePmServiceFetch(new Request("https://pm.example.test/api/projects.json"), {
      PM_TENANT_US_D1: readOnlyD1(counter),
    });
    expect(response.status).toBe(503);
    expect(counter.prepares).toBe(0);
  });

  test("a production session reads only the configured store for its central jurisdiction", async () => {
    const central = new Database(":memory:");
    const auth = new Database(":memory:");
    try {
      seedCentralTenancy(central, "eu");
      seedAuthSchema(auth);
      const authDatabase = d1Oracle(auth);
      await new D1BrowserSessionStore(authDatabase).put({
        id: "session-1",
        principal: PRINCIPAL,
        createdAt: NOW,
        lastSeenAt: NOW,
      });
      const us = { prepares: 0 };
      const eu = { prepares: 0 };
      const fedramp = { prepares: 0 };
      const env: PmServiceEnv = {
        ...OAUTH_ENV,
        TENANCY_DB: d1Oracle(central),
        PM_AUTH_DB: authDatabase,
        PM_TENANT_US_D1: readOnlyD1(us),
        PM_TENANT_EU_D1: readOnlyD1(eu),
        PM_TENANT_FEDRAMP_D1: readOnlyD1(fedramp),
      };
      const response = await handlePmServiceFetch(
        new Request("https://pm.example.test/api/projects.json", {
          headers: { cookie: "__Host-pm_session=session-1" },
        }),
        env,
        {
          now: () => NOW,
          fetchImpl: async () =>
            Response.json({ keys: [{ kty: "RSA", kid: "test", alg: "RS256", n: "AQ", e: "AQAB" }] }),
        },
      );
      expect(response.status).toBe(200);
      expect(eu.prepares).toBeGreaterThan(0);
      expect(us.prepares).toBe(0);
      expect(fedramp.prepares).toBe(0);
    } finally {
      central.close();
      auth.close();
    }
  });
});

function dbCount(db: Database, table: string): number {
  return (db.query(`SELECT COUNT(*) AS count FROM ${table}`).get() as { count: number }).count;
}
