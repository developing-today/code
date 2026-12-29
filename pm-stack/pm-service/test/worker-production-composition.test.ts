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
  issuer: "https://identity.example.test",
};

const NOW = 1_800_000_000_000;
const OAUTH_ENV = {
  PM_BROWSER_BINDING_ID: "binding-1",
  PM_BROWSER_DATABASE_ID: "d1-eu",
  PM_BROWSER_JURISDICTION: "eu",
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

test("issuer, tenancy, grant and replay oracle for signed browser callbacks", async () => {
  // Oracle: the deployed OAuth client, active exact D1 binding, live grant
  // and a single consumed PKCE login are each necessary to get a session.
  const pair = await crypto.subtle.generateKey(
    { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
    true,
    ["sign", "verify"],
  );
  const key = await crypto.subtle.exportKey("jwk", pair.publicKey);
  const encode = (data: unknown) => Buffer.from(JSON.stringify(data)).toString("base64url");
  for (const google of [true, false]) {
    const issuer = google ? "https://accounts.google.com" : "https://idp.example.test";
    const client = google ? "pm-client.apps.googleusercontent.com" : "pm-service";
    const central = new Database(":memory:");
    const auth = new Database(":memory:");
    try {
      seedCentralTenancy(central);
      seedAuthSchema(auth);
      const tenant = { prepares: 0 };
      const env = {
        ...OAUTH_ENV,
        PM_OAUTH_ISSUER: issuer,
        PM_OAUTH_CLIENT_ID: client,
        PM_OAUTH_JWKS_URL: issuer + "/keys",
        TENANCY_DB: d1Oracle(central),
        PM_AUTH_DB: d1Oracle(auth),
        PM_TENANT_EU_D1: readOnlyD1(tenant),
      };
      let nonce = "";
      let claims: Record<string, unknown> = {};
      let exchanges = 0;
      const options = {
        now: () => NOW,
        fetchImpl: async (input: RequestInfo, init?: RequestInit) => {
          if (String(input) === env.PM_OAUTH_JWKS_URL) return Response.json({ keys: [{ ...key, kid: "oidc" }] });
          expect(String(input)).toBe(env.PM_OAUTH_TOKEN_ENDPOINT);
          expect(new URLSearchParams(String(init?.body)).get("client_id")).toBe(client);
          exchanges++;
          const data =
            encode({ alg: "RS256", kid: "oidc", typ: "JWT" }) +
            "." +
            encode({
              iss: issuer,
              aud: client,
              nonce,
              sub: "provider-sub-1",
              iat: NOW / 1000,
              exp: NOW / 1000 + 120,
              ...(google ? {} : { binding_id: "binding-1", roles: ["owner"], jti: "signed", token_use: "id" }),
              ...claims,
            });
          const signature = await crypto.subtle.sign(
            "RSASSA-PKCS1-v1_5",
            pair.privateKey,
            new TextEncoder().encode(data),
          );
          return Response.json({ id_token: data + "." + Buffer.from(signature).toString("base64url") });
        },
      };
      const request = (path: string, cookie = "") =>
        handlePmServiceFetch(
          new Request("https://pm.example.test" + path, { headers: { cookie, "x-tenant": "ignored" } }),
          env,
          options,
        );
      const begin = async () => {
        const start = await request("/login");
        const authz = new URL(start.headers.get("location")!);
        nonce = authz.searchParams.get("nonce")!;
        const state = authz.searchParams.get("state")!;
        return () => request("/oauth/callback?code=single-use&state=" + state, "__Host-pm_oauth_state=" + state);
      };
      if (google) {
        // A matching sub through another issuer cannot open the account.
        expect((await (await begin())()).headers.get("location")).toContain("authentication_failed");
        central.exec("UPDATE identity_link SET door='google'");
      }
      for (const invalid of [
        { iss: "https://elsewhere.example" },
        { aud: "other" },
        { aud: [client, "other"] },
        { azp: "other" },
        { nonce: "other" },
        { exp: NOW / 1000 },
        { iat: NOW / 1000 + 100 },
        { token_use: "access" },
        { sub: "other" },
        { binding_id: "other" },
        { roles: ["admin"] },
        ...(google
          ? [{ binding_id: "binding-1" }, { roles: ["owner"] }]
          : [{ binding_id: undefined }, { roles: undefined }, { jti: undefined }]),
      ]) {
        claims = invalid;
        const denied = await (await begin())();
        expect(denied.headers.get("location")).toContain("error=");
        expect(dbCount(auth, "pm_browser_session")).toBe(0);
      }
      claims = {};
      // Same jurisdiction and valid role but wrong D1 or binding.
      central.exec("UPDATE tenant_db SET database_id='other-eu'");
      expect((await (await begin())()).headers.get("location")).toContain("authentication_failed");
      central.exec("UPDATE tenant_db SET database_id='d1-eu'");
      env.PM_BROWSER_BINDING_ID = "other-binding";
      expect((await (await begin())()).headers.get("location")).toContain("authentication_failed");
      env.PM_BROWSER_BINDING_ID = "binding-1";
      expect(tenant.prepares).toBe(0);
      central.exec("UPDATE role_grant SET role='read-only'");
      const callback = await begin();
      const before = exchanges;
      const both = await Promise.all([callback(), callback()]);
      expect(exchanges - before).toBe(1);
      expect(dbCount(auth, "pm_browser_session")).toBe(1);
      const accepted = both.find((r) => r.headers.get("location") === "/")!;
      const cookie = accepted.headers.get("set-cookie")!.split(";")[0]!;
      const row = auth.query("SELECT principal_json FROM pm_browser_session").get() as { principal_json: string };
      expect(JSON.parse(row.principal_json)).toMatchObject({
        accountId: "account-1",
        bindingId: "binding-1",
        roles: ["read-only"],
        issuer,
      });
      expect((await request("/api/projects.json", cookie)).status).toBe(200);
      const accesses = tenant.prepares;
      expect(accesses).toBeGreaterThan(0);
      central.exec("UPDATE role_grant SET revoked_at='now'");
      expect((await request("/api/projects.json", cookie)).status).toBe(401);
      expect(tenant.prepares).toBe(accesses);
      expect(dbCount(auth, "pm_browser_session")).toBe(0);
      expect((await (await begin())()).headers.get("location")).toContain("authentication_failed");
      const error = await request("/login?error=untrusted");
      expect(error.status).toBe(403);
      expect(error.headers.has("location")).toBe(false);
      expect(await error.text()).not.toContain("untrusted");
    } finally {
      central.close();
      auth.close();
    }
  }
});

test("deployment oracle matches the selected D1 binding to the browser database pin", () => {
  const { vars, d1_databases } = Bun.TOML.parse(readFileSync(join(import.meta.dir, "../wrangler.toml"), "utf8"));
  expect(["us", "eu", "fedramp"]).toContain(vars.PM_BROWSER_JURISDICTION);
  expect(vars.PM_BROWSER_BINDING_ID).toMatch(/\S/);
  const name = "PM_TENANT_" + vars.PM_BROWSER_JURISDICTION.toUpperCase() + "_D1";
  const selected = d1_databases.filter((entry) => entry.binding === name);
  expect(selected).toHaveLength(1);
  expect(selected[0].database_id).toBe(vars.PM_BROWSER_DATABASE_ID);
});

test("D1 outage oracle refuses login and callback without issuing a session or redirecting", async () => {
  const broken = {
    prepare() {
      throw new Error("unavailable");
    },
  };
  const env = { ...OAUTH_ENV, PM_AUTH_DB: broken, TENANCY_DB: broken };
  const fetchImpl = async () => Response.json({ keys: [{ kty: "RSA", kid: "test" }] });
  for (const path of ["/login", "/oauth/callback?code=test&state=test"]) {
    const req = new Request("https://pm.example.test" + path, { headers: { cookie: "__Host-pm_oauth_state=test" } });
    const result = await handlePmServiceFetch(req, env, { fetchImpl });
    expect(result.status).toBe(503);
    expect(result.headers.has("set-cookie")).toBe(false);
    expect(result.headers.has("location")).toBe(false);
  }
});
