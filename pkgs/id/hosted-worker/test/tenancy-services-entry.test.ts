// #15481 remainder: the E4 credential service and the H2
// identity-link API served through the Worker entry point.
//
// Oracle: the issue's Done-when (tenancy modules exposed through
// the entry point by calling the existing modules; each route
// tested through the Worker fetch handler), the hosted-tenancy
// design record §4 step 6 (credential issuance: tenancy Worker,
// authenticated session, active tenant) and the SSO design
// §4.3 ceremony (links only on the session's own account; the
// last-door guard), as implemented by credentials.ts and
// identity-link.ts — these tests serve those modules, they do
// not re-implement them.
//
// Harness style follows test/tenancy-entry.test.ts: through the
// worker default export, a real TenantOpsDO over node:sqlite
// with the real tenancy migrations, plus a fake token issuer —
// the signer seam is the only place a token value exists.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import worker from "../src/worker.ts";
import { TenantOpsDO, mintDoorProof } from "../src/tenant-ops.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";
import type { TenantTokenIssuer } from "../src/credentials.ts";

const here = dirname(fileURLToPath(import.meta.url));
const migrationsDir = join(here, "..", "tenancy", "migrations");

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ACCOUNT = "acct-a";
const AT = "2026-11-29T00:00:00.000Z";
const PROOF_KEY = "test-identity-link-proof-key-0123456789";

function freshTenancyDb(): DatabaseSync {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  const files = readdirSync(migrationsDir)
    .filter((f) => f.endsWith(".sql"))
    .sort();
  for (const f of files) db.exec(readFileSync(join(migrationsDir, f), "utf8"));
  return db;
}

function fakeSql(db: DatabaseSync) {
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function registryDb(): TenancyDatabase {
  return {
    prepare(_query: string) {
      return {
        bind(bindingId: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              return { binding_id: bindingId, binding_status: "active", account_state: "active" } as T;
            },
          };
        },
      };
    },
  };
}

function fakeIssuer() {
  const issued: { audience: string; scope: string; jti: string }[] = [];
  const revoked: string[] = [];
  const issuer: TenantTokenIssuer = {
    async issue(input) {
      issued.push(input);
      return `tok-${input.jti}`;
    },
    async revoke(jti) {
      revoked.push(jti);
    },
  };
  return { issuer, issued, revoked };
}

/** A TENANT_OPS namespace fake backed by one real TenantOpsDO
 * per binding name over a migrated in-memory store the test can
 * seed and inspect. */
function tenantOpsNs(tenancyDb: TenancyDatabase, doEnv: Record<string, unknown>) {
  const stores = new Map<string, DatabaseSync>();
  const dbFor = (name: string): DatabaseSync => {
    let db = stores.get(name);
    if (!db) {
      db = freshTenancyDb();
      stores.set(name, db);
    }
    return db;
  };
  const opsFor = (name: string): TenantOpsDO =>
    new TenantOpsDO(
      {
        id: { name },
        storage: { sql: fakeSql(dbFor(name)) },
        blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
      } as never,
      { TENANCY_DB: tenancyDb, ...doEnv } as never,
    );
  const ns = {
    jurisdiction(_j: string) {
      return ns;
    },
    idFromName(name: string) {
      return { name };
    },
    get(id: { name: string }) {
      const ops = opsFor(id.name);
      return { fetch: (r: Request) => ops.fetch(r) };
    },
  };
  return { ns, dbFor };
}

/** Seed the tenancy rows an active tenant's services read: an
 * active account, its active binding, and its active tenant_db
 * row with a database id (the E4 audience). */
function seedActiveTenant(db: DatabaseSync) {
  db.prepare(
    "INSERT INTO account (account_id, sub, created_at, state, tier) VALUES (?, 'sub-a', ?, 'active', 'standard')",
  ).run(ACCOUNT, AT);
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at) VALUES (?, ?, 'iroh-a', 'active', ?)",
  ).run(A, ACCOUNT, AT);
  db.prepare(
    "INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', 'db-a', 'https://db-a.turso.io', 'us', 'turso', 'active', 1, ?)",
  ).run(A, AT);
}

function makeEnv(withIssuer = true) {
  const tenancyDb = registryDb();
  const { issuer, issued, revoked } = fakeIssuer();
  const { ns, dbFor } = tenantOpsNs(tenancyDb, {
    IDENTITY_LINK_PROOF_KEY: PROOF_KEY,
    ...(withIssuer ? { TENANT_TOKEN_ISSUER: issuer } : {}),
  });
  const users = {
    jurisdiction(_j: string) {
      return users;
    },
    idFromName(_name: string) {
      throw new Error("USERS must not be reached by a tenancy route");
    },
    get(_id: unknown): { fetch(_r: Request): Promise<Response> } {
      throw new Error("USERS must not be reached by a tenancy route");
    },
  };
  const env = { USERS: users, TENANCY_DB: tenancyDb, TENANT_OPS: ns, FRONT_DOOR_CALLERS: CALLERS };
  return { env, dbFor, issued, revoked };
}

const CALLER_TOKEN = "tenancy-services-test-caller";
const CALLERS = JSON.stringify([{ token: CALLER_TOKEN, bindingId: A, jurisdiction: "us" }]);

function front(path: string, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set("authorization", `Bearer ${CALLER_TOKEN}`);
  return new Request("https://hosted.example" + path, { ...init, headers, duplex: "half" } as RequestInit);
}

function post(path: string, body: unknown): Request {
  return front(path, { method: "POST", body: JSON.stringify(body) });
}

test("POST /v1/tenant/credentials mints a scoped credential for the caller's own active tenant", async () => {
  const { env, dbFor, issued } = makeEnv();
  seedActiveTenant(dbFor(A));
  const r = await worker.fetch(post("/v1/tenant/credentials", { scope: "read" }), env as never);
  assert.equal(r.status, 200);
  const body = (await r.json()) as { credential_id: string; token: string; audience: string; scope: string };
  assert.equal(body.audience, "db-a");
  assert.equal(body.scope, "read");
  assert.equal(body.token, `tok-${issued[0]!.jti}`, "the token comes from the issuer seam, once");
  assert.equal(issued.length, 1);
  assert.equal(issued[0]!.audience, "db-a");
  const rows = dbFor(A)
    .prepare("SELECT tenant_id, audience, scope, revoked_at FROM credential WHERE credential_id = ?")
    .all(body.credential_id) as Record<string, unknown>[];
  assert.equal(rows.length, 1, "the credential metadata is recorded");
  assert.equal(rows[0]!.tenant_id, A);
  assert.equal(rows[0]!.revoked_at, null);
});

test("credential issuance refuses an unknown scope and mints nothing", async () => {
  const { env, dbFor, issued } = makeEnv();
  seedActiveTenant(dbFor(A));
  const r = await worker.fetch(post("/v1/tenant/credentials", { scope: "admin" }), env as never);
  assert.equal(r.status, 400);
  assert.equal(((await r.json()) as { error: string }).error, "invalid_scope");
  assert.equal(issued.length, 0);
});

test("credential issuance fails closed when no token issuer is bound", async () => {
  const { env, dbFor } = makeEnv(false);
  seedActiveTenant(dbFor(A));
  const r = await worker.fetch(post("/v1/tenant/credentials", { scope: "read" }), env as never);
  assert.equal(r.status, 503);
  assert.equal(((await r.json()) as { error: string }).error, "token_issuer_unavailable");
});

test("credential revocation revokes the caller's own credential through the entry point", async () => {
  const { env, dbFor, revoked } = makeEnv();
  seedActiveTenant(dbFor(A));
  const mint = await worker.fetch(post("/v1/tenant/credentials", { scope: "readwrite" }), env as never);
  const { credential_id } = (await mint.json()) as { credential_id: string };
  const r = await worker.fetch(post("/v1/tenant/credentials/revoke", { credentialId: credential_id }), env as never);
  assert.equal(r.status, 200);
  assert.deepEqual(await r.json(), { credential_id, revoked: true });
  assert.equal(revoked.length, 1, "the issuer's deny-list hook was called with the jti");
  const rows = dbFor(A)
    .prepare("SELECT revoked_at FROM credential WHERE credential_id = ?")
    .all(credential_id) as Record<string, unknown>[];
  assert.notEqual(rows[0]!.revoked_at, null, "the metadata row is marked revoked");

  const missing = await worker.fetch(
    post("/v1/tenant/credentials/revoke", { credentialId: "no-such-credential" }),
    env as never,
  );
  assert.equal(missing.status, 404);
  assert.equal(((await missing.json()) as { error: string }).error, "credential_not_found");
});

test("identity links are served through the entry point under the H2 ceremony", async () => {
  const { env, dbFor } = makeEnv();
  seedActiveTenant(dbFor(A));

  const proof1 = await mintDoorProof(PROOF_KEY, { bindingId: A, door: "github", providerSub: "gh-1" });
  const link = await worker.fetch(post("/v1/tenant/identity-links", { proof: proof1 }), env as never);
  assert.equal(link.status, 200);
  const linkBody = (await link.json()) as { link: { accountId: string; door: string; unlinkedAt: null } };
  assert.equal(linkBody.link.accountId, ACCOUNT, "the link lands on the session's own account");
  assert.equal(linkBody.link.door, "github");
  assert.equal(linkBody.link.unlinkedAt, null);

  const list = await worker.fetch(front("/v1/tenant/identity-links"), env as never);
  assert.equal(list.status, 200);
  assert.equal(((await list.json()) as { links: unknown[] }).links.length, 1);

  const proofDupe = await mintDoorProof(PROOF_KEY, { bindingId: A, door: "github", providerSub: "gh-1" });
  const dupe = await worker.fetch(post("/v1/tenant/identity-links", { proof: proofDupe }), env as never);
  assert.equal(dupe.status, 409);
  assert.equal(((await dupe.json()) as { error: string }).error, "already_linked");

  // The last-door guard: the account's single active door cannot
  // be dropped without a replacement.
  const guarded = await worker.fetch(post("/v1/tenant/identity-links/unlink", { door: "github" }), env as never);
  assert.equal(guarded.status, 409);
  assert.equal(((await guarded.json()) as { error: string }).error, "last_door_guard");

  const proof2 = await mintDoorProof(PROOF_KEY, { bindingId: A, door: "google", providerSub: "g-1" });
  const second = await worker.fetch(post("/v1/tenant/identity-links", { proof: proof2 }), env as never);
  assert.equal(second.status, 200);
  const unlinked = await worker.fetch(post("/v1/tenant/identity-links/unlink", { door: "github" }), env as never);
  assert.equal(unlinked.status, 200);
  const after = await worker.fetch(front("/v1/tenant/identity-links"), env as never);
  const links = ((await after.json()) as { links: { door: string; unlinkedAt: string | null }[] }).links;
  assert.equal(links.length, 2, "history rows are retained");
  assert.notEqual(links.find((l) => l.door === "github")!.unlinkedAt, null);
  assert.equal(links.find((l) => l.door === "google")!.unlinkedAt, null);
});

test("identity link refuses an unknown door at the entry point", async () => {
  const { env, dbFor } = makeEnv();
  seedActiveTenant(dbFor(A));
  const proof = await mintDoorProof(PROOF_KEY, { bindingId: A, door: "myspace", providerSub: "x" });
  const r = await worker.fetch(post("/v1/tenant/identity-links", { proof }), env as never);
  assert.equal(r.status, 400);
  assert.equal(((await r.json()) as { error: string }).error, "bad_door");
});
