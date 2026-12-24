// Regression suite for the red-team security audit of pkgs/id/hosted-worker/src/.
// Oracle: each test directly executes the concrete attack vector identified in the
// audit (cross-tenant publication IDOR, front-door body.at cooling-off bypass,
// owner backend/participantKind injection, deletion Phase 1 upstream token
// revocation, suspended->export_only self-transition, TENANCY_DB iroh_id rebind,
// verifyReadCapability type confusion, and R2 readStream non-ranged maxBytes).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { ReferenceStore, checkAccess, type Partition } from "../src/references.ts";
import { PublicationService } from "../src/publication.ts";
import { mintReadCapability, sha256Hex, verifyReadCapability, type ObjectReadCapability } from "../src/object-plane.ts";
const contentIdFor = (digest: string): string => digest;
import { R2ObjectPlaneAdapter, type R2ListableBucket } from "../src/object-plane-r2.ts";
import { TenantOpsDO, HDR_ACTOR_ROLE, HDR_ACTOR_ID } from "../src/tenant-ops.ts";
import { TenancyRegistry } from "../src/tenancy-registry.ts";
import type { SqlExecutor } from "../src/tenant-ops.ts";

const MIGRATIONS_DIR = join(dirname(fileURLToPath(import.meta.url)), "..", "tenancy", "migrations");
const US_PUBLIC: Partition = { jurisdiction: "us", tier: "public" };
const T0 = "2026-12-01T00:00:00.000Z";
const KEY = new TextEncoder().encode("security-audit-test-key");
const ALICE = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BOB = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

function sqlAdapter(db: DatabaseSync): SqlExecutor {
  return {
    exec(query: string, ...bindings: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*(SELECT|PRAGMA|WITH)/i.test(query) || /\bRETURNING\b/i.test(query)) {
        const rows = stmt.all(...(bindings as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(bindings as never[]));
      return { toArray: () => [] };
    },
  };
}

function makeTenancyDb(): DatabaseSync {
  const db = new DatabaseSync(":memory:");
  for (const f of readdirSync(MIGRATIONS_DIR)
    .filter((n) => n.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(MIGRATIONS_DIR, f), "utf8"));
  }
  return db;
}

function seedActiveBinding(db: DatabaseSync, bindingId: string, irohHex: string) {
  const acct = "acct-" + bindingId.slice(0, 8);
  db.prepare(
    "INSERT OR IGNORE INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, ?, 'active', 'standard')",
  ).run(acct, "sub-" + bindingId.slice(0, 8), T0);
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, ?, ?, 'active', ?, NULL)",
  ).run(bindingId, acct, irohHex, T0);
}

function makeOps(db: DatabaseSync, envExtra: Record<string, unknown> = {}) {
  const exec = sqlAdapter(db);
  const tenancyDb = {
    prepare: (q: string) => ({
      bind: (...args: unknown[]) => ({
        first: async () => (db.prepare(q).get(...(args as never[])) as Record<string, unknown> | undefined) ?? null,
        all: async () => ({ results: db.prepare(q).all(...(args as never[])) }),
        run: async () => {
          db.prepare(q).run(...(args as never[]));
          return { success: true };
        },
      }),
    }),
  };
  const state = {
    id: { toString: () => ALICE, name: ALICE, jurisdiction: "us" },
    storage: { sql: exec },
    blockConcurrencyWhile: (fn: () => unknown) => fn(),
  };
  return new TenantOpsDO(state as never, { TENANCY_DB: tenancyDb, ...envExtra } as never);
}

async function callOps(
  ops: TenantOpsDO,
  path: string,
  role: string,
  body: unknown,
  extraHeaders: Record<string, string> = {},
) {
  return ops.fetch(
    new Request(`https://tenant.internal${path}`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        [HDR_ACTOR_ROLE]: role,
        [HDR_ACTOR_ID]: ALICE,
        ...extraHeaders,
      },
      body: JSON.stringify(body),
    }),
  );
}

test("checkAccess and PublicationService.publish block cross-tenant IDOR on shared publicDb", async () => {
  const db = new DatabaseSync(":memory:");
  const sql = sqlAdapter(db);
  const store = new ReferenceStore(sql, { dbId: "public-us", partition: US_PUBLIC, isPublicDb: true });
  store.ensureSchema();
  const payload = new TextEncoder().encode("alice private staged object");
  const digest = await sha256Hex(payload);
  const contentId = contentIdFor(digest);
  store.createReference({
    contentId,
    refClass: "standard",
    createdBy: ALICE,
    now: T0,
  });

  // Owner check blocks Bob from using Alice's reference
  assert.equal(checkAccess({ contentId, partition: US_PUBLIC, authorizedDbs: [store], owner: BOB }).allowed, false);
  assert.equal(checkAccess({ contentId, partition: US_PUBLIC, authorizedDbs: [store], owner: ALICE }).allowed, true);

  const adapter = {
    partition: US_PUBLIC,
    head: async () => ({
      contentId,
      partition: US_PUBLIC,
      digestHex: digest,
      sizeBytes: payload.length,
      verifiedAt: T0,
    }),
    mintReadCapability: async () => {
      throw new Error("unused");
    },
    read: async () => {
      throw new Error("unused");
    },
  };
  const svc = new PublicationService(sql as never, {
    publicDb: store,
    adapter: adapter as never,
    capabilityKey: KEY,
    cdnBaseUrl: "https://cdn.example.test",
  });
  await assert.rejects(
    () => svc.publish({ contentId, authorizedDbs: [store], publisher: BOB, now: T0 }),
    (err: { status?: number; code?: string }) => err.status === 403 && err.code === "publication_requires_reference",
  );
  const pub = await svc.publish({ contentId, authorizedDbs: [store], publisher: ALICE, now: T0 });
  assert.equal(pub.created, true);
});

test("TenantOpsDO rejects front-door owner backend/participantKind injection, suspended->export_only, and body.at cooling-off bypass", async () => {
  const db = makeTenancyDb();
  seedActiveBinding(db, ALICE, "1".repeat(64));
  const revokedJtis: string[] = [];
  const issuer = {
    mint: async () => ({ token: "tok", jti: "jti-123" }),
    revoke: async (jti: string) => {
      revokedJtis.push(jti);
    },
  };
  const ops = makeOps(db, { TENANT_TOKEN_ISSUER: issuer });

  // Front-door owner cannot inject turso backend or public participantKind
  assert.equal(
    (
      await callOps(
        ops,
        "/v1/tenant/request",
        "owner",
        { jurisdiction: "us", backend: "turso" },
        { "x-hosted-front-door": "1" },
      )
    ).status,
    403,
  );
  assert.equal(
    (
      await callOps(
        ops,
        "/v1/tenant/request",
        "owner",
        { jurisdiction: "us", participantKind: "public" },
        { "x-hosted-front-door": "1" },
      )
    ).status,
    403,
  );

  // Oversized body (> 16 KiB) rejected with 413
  assert.equal(
    (await callOps(ops, "/v1/tenant/request", "owner", { pad: "x".repeat(20_000) }, { "x-hosted-front-door": "1" }))
      .status,
    413,
  );

  // Legitimate request + activate + suspend -> owner cannot self-transition suspended->export_only
  assert.equal(
    (await callOps(ops, "/v1/tenant/request", "owner", { jurisdiction: "us" }, { "x-hosted-front-door": "1" })).status,
    200,
  );
  db.prepare("UPDATE tenant_db SET state = 'suspended' WHERE tenant_id = ?").run(ALICE);
  assert.equal((await callOps(ops, "/v1/tenant/export-only", "owner", {}, { "x-hosted-front-door": "1" })).status, 403);

  // Move to export_only, seed live credential with jti-123, initiate deletion -> Phase 1 calls issuer.revoke('jti-123')
  db.prepare("UPDATE tenant_db SET state = 'export_only' WHERE tenant_id = ?").run(ALICE);
  db.prepare(
    "INSERT INTO credential (credential_id, tenant_id, audience, scope, issued_at, expires_at, revoked_at, issuer, jti) VALUES (?, ?, 'aud', 'read', ?, '2099-01-01T00:00:00.000Z', NULL, 'tenancy-worker', ?)",
  ).run("cred-123", ALICE, T0, "jti-123");
  assert.equal((await callOps(ops, "/v1/tenant/delete", "owner", {}, { "x-hosted-front-door": "1" })).status, 200);
  assert.deepEqual(revokedJtis, ["jti-123"]);

  // Front-door body.at far in the future cannot bypass 24h cooling-off window
  const bypass = await callOps(
    ops,
    "/v1/tenant/delete",
    "owner",
    { at: "2099-01-01T00:00:00.000Z" },
    { "x-hosted-front-door": "1" },
  );
  assert.equal(bypass.status, 409);
  assert.equal(((await bypass.json()) as { error?: string }).error, "cooling_off");
});

test("TenancyRegistry.binding exposes authoritative b.iroh_id after rebind", async () => {
  const db = makeTenancyDb();
  const newKey = "f".repeat(64);
  seedActiveBinding(db, ALICE, newKey);
  const tenancyDb = {
    prepare: (q: string) => ({
      bind: (...args: unknown[]) => ({
        first: async () => (db.prepare(q).get(...(args as never[])) as Record<string, unknown> | undefined) ?? null,
      }),
    }),
  };
  const reg = new TenancyRegistry(tenancyDb as never);
  const found = await reg.binding(ALICE);
  assert.equal(found?.irohId, newKey);
});

test("verifyReadCapability rejects MAC-preserving range type confusion and malformed mac with FailClosed", async () => {
  const digest = await sha256Hex(new TextEncoder().encode("cap-body"));
  const contentId = contentIdFor(digest);
  const cap = await mintReadCapability(KEY, {
    contentId,
    partition: US_PUBLIC,
    expiresAt: "2099-01-01T00:00:00.000Z",
  });

  await assert.rejects(
    () => verifyReadCapability(KEY, contentId, US_PUBLIC, { ...cap, rangeStart: "" as never }, T0),
    (err: { status?: number; code?: string }) => err.status === 400 && err.code === "invalid_capability_range",
  );
  await assert.rejects(
    () => verifyReadCapability(KEY, contentId, US_PUBLIC, { ...cap, rangeStart: null as never }, T0),
    (err: { status?: number; code?: string }) => err.status === 400 && err.code === "invalid_capability_range",
  );
  await assert.rejects(
    () =>
      verifyReadCapability(
        KEY,
        contentId,
        US_PUBLIC,
        { ...cap, mac: undefined } as unknown as ObjectReadCapability,
        T0,
      ),
    (err: { status?: number; code?: string }) => err.status === 401 && err.code === "capability_bad_mac",
  );
});

test("R2ObjectPlaneAdapter.readStream enforces maxBytes on non-ranged fallback during ranged reads", async () => {
  const payload = new Uint8Array(2048).fill(7);
  const digest = await sha256Hex(payload);
  const contentId = contentIdFor(digest);
  const bucket: R2ListableBucket = {
    head: async (key: string) => (key.endsWith(".outboard") ? null : { size: payload.length }),
    put: async () => ({ size: payload.length }),
    delete: async () => {},
    list: async () => ({ objects: [], truncated: false }),
    // Simulate backing store ignoring range option (returns full object with range: undefined)
    get: async (key: string) =>
      key.endsWith(".outboard")
        ? null
        : {
            size: payload.length,
            body: new ReadableStream({
              start(ctrl) {
                ctrl.enqueue(payload);
                ctrl.close();
              },
            }),
          },
  };
  const adapter = new R2ObjectPlaneAdapter({
    bucket,
    partition: US_PUBLIC,
    capabilityKey: KEY,
    objectSizeLimit: 4096,
  });
  const cap = await mintReadCapability(KEY, {
    contentId,
    partition: US_PUBLIC,
    expiresAt: "2099-01-01T00:00:00.000Z",
    rangeStart: 0,
    rangeEnd: 16,
  });
  await assert.rejects(
    () => adapter.readStream(contentId, cap, { maxBytes: 128, now: T0 }),
    (err: { status?: number; code?: string }) => err.status === 413 && err.code === "object_too_large",
  );
});

test("TenantOpsDO enforces signed, single-use, binding-scoped DoorProof on identity-links", async () => {
  const { mintDoorProof } = await import("../src/tenant-ops.ts");
  const secret = "wave19-proof-secret-key-0123456789";

  // Missing key fails closed with 503
  const dbNoKey = makeTenancyDb();
  seedActiveBinding(dbNoKey, ALICE, "2".repeat(64));
  const opsNoKey = makeOps(dbNoKey);
  assert.equal(
    (await callOps(opsNoKey, "/v1/tenant/identity-links", "owner", { proof: { door: "github", providerSub: "gh-1" } }))
      .status,
    503,
  );

  // With key configured
  const db = makeTenancyDb();
  seedActiveBinding(db, ALICE, "2".repeat(64));
  const ops = makeOps(db, { IDENTITY_LINK_PROOF_KEY: secret });

  // Raw unsigned proof rejected (403)
  assert.equal(
    (await callOps(ops, "/v1/tenant/identity-links", "owner", { proof: { door: "github", providerSub: "gh-1" } }))
      .status,
    403,
  );

  // Cross-binding proof rejected (403)
  const bobProof = await mintDoorProof(secret, { bindingId: BOB, door: "github", providerSub: "gh-1" });
  assert.equal((await callOps(ops, "/v1/tenant/identity-links", "owner", { proof: bobProof })).status, 403);

  // Expired proof rejected (403)
  const expiredProof = await mintDoorProof(secret, {
    bindingId: ALICE,
    door: "github",
    providerSub: "gh-1",
    expiresAt: "2020-01-01T00:00:00.000Z",
  });
  assert.equal((await callOps(ops, "/v1/tenant/identity-links", "owner", { proof: expiredProof })).status, 403);

  // Valid proof succeeds (200) and replay is rejected (403 door_proof_replayed)
  const validProof = await mintDoorProof(secret, { bindingId: ALICE, door: "github", providerSub: "gh-1" });
  assert.equal((await callOps(ops, "/v1/tenant/identity-links", "owner", { proof: validProof })).status, 200);
  const replay = await callOps(ops, "/v1/tenant/identity-links", "owner", { proof: validProof });
  assert.equal(replay.status, 403);
  assert.equal(((await replay.json()) as { error?: string }).error, "door_proof_replayed");
});

test("bridge-auth expires verified-peer receipts and prunes resume tokens; parseSessionSnapshot bounds heads", async () => {
  const { BRIDGE_SCHEMA, BridgeStore } = await import("../src/bridge-store.ts");
  const { issueResumeToken, checkResumeToken, restoreVerifiedBridgePeer, MAX_META_SESSIONS_PER_PREFIX } = await import(
    "../src/bridge-auth.ts"
  );
  const { MAX_ANNOUNCED_HEADS, parseSessionSnapshot } = await import("../src/bridge-session.ts");

  const db = new DatabaseSync(":memory:");
  const sql = sqlAdapter(db);
  for (const stmt of BRIDGE_SCHEMA) sql.exec(stmt);
  const store = new BridgeStore(sql as never);

  const now = 1_700_000_000_000;
  // Prunes & caps resume tokens at MAX_META_SESSIONS_PER_PREFIX
  let lastToken = "";
  for (let i = 0; i < MAX_META_SESSIONS_PER_PREFIX + 10; i++) {
    lastToken = issueResumeToken(store, ALICE, now + i);
  }
  const resumeCount = Number(
    sql.exec("SELECT COUNT(*) AS n FROM bridge_meta WHERE key LIKE 'bridge:resume:%'").toArray()[0]?.n ?? 0,
  );
  assert.equal(resumeCount, MAX_META_SESSIONS_PER_PREFIX);
  assert.equal(checkResumeToken(store, lastToken, ALICE, now + MAX_META_SESSIONS_PER_PREFIX + 10), true);
  assert.equal(checkResumeToken(store, lastToken, ALICE, now + 48 * 3600 * 1000), false);

  // Expired verified-peer receipt is deleted and refused
  store.metaSet(
    "bridge:verified-peer:deadbeef",
    JSON.stringify({
      bindingId: ALICE,
      peerId: "1".repeat(64),
      topic: "ws",
      nonce: "0".repeat(64),
      signatureHex: "0".repeat(128),
      expiresAt: now - 1,
    }),
  );
  assert.equal(await restoreVerifiedBridgePeer(store, "deadbeef", ALICE, "1".repeat(64), "ws", now), null);
  assert.equal(store.metaGet("bridge:verified-peer:deadbeef"), null);

  // parseSessionSnapshot rejects > MAX_ANNOUNCED_HEADS and invalid head shape
  const tooMany = Array.from({ length: MAX_ANNOUNCED_HEADS + 1 }, (_, i) => ({
    author: `a${i}`,
    next_seq: 0,
    head: null,
  }));
  assert.throws(() =>
    parseSessionSnapshot({
      v: 1,
      authed: true,
      announced: tooMany,
      learned: [],
      rangeFlight: [],
      spent: 0,
      closed: false,
      tokenIssued: false,
    }),
  );
  assert.throws(() =>
    parseSessionSnapshot({
      v: 1,
      authed: true,
      announced: [{ author: "", next_seq: -1, head: null }],
      learned: [],
      rangeFlight: [],
      spent: 0,
      closed: false,
      tokenIssued: false,
    }),
  );
});
