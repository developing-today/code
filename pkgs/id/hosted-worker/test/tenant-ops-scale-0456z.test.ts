import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  HDR_ACTOR_ID,
  HDR_ACTOR_ROLE,
  HDR_TRIGGER,
  mintDoorProof,
  ProviderError,
  provisioningRequestId,
  TenantOpsDO,
  type TenantDatabaseHandle,
  type TenantDatabaseProvider,
} from "../src/tenant-ops.ts";

const here = dirname(fileURLToPath(import.meta.url));
const migrationsDir = join(here, "..", "tenancy", "migrations");
const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_BINDING = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

function freshTenancyDb(): DatabaseSync {
  const db = new DatabaseSync(":memory:");
  db.exec("PRAGMA foreign_keys = ON");
  for (const f of readdirSync(migrationsDir)
    .filter((n) => n.endsWith(".sql"))
    .sort()) {
    db.exec(readFileSync(join(migrationsDir, f), "utf8"));
  }
  db.prepare(
    "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES ('acct-1', 'sub-1', NULL, '2026-12-01T00:00:00Z', 'active', 'standard')",
  ).run();
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, 'acct-1', 'iroh-1', 'active', '2026-12-01T00:00:00Z', NULL)",
  ).run(BINDING);
  return db;
}

// The central registry the DO reads and writes (TENANCY_DB), over the
// same in-memory database as the DO's own storage, as tenant-ops.test.ts
// does.
function fakeTenancyDb(db: DatabaseSync) {
  return {
    prepare(query: string) {
      let params: unknown[] = [];
      return {
        bind(...values: Array<string | number | null>) {
          params = values;
          return this;
        },
        async first<T extends Record<string, unknown>>(): Promise<T | null> {
          return (db.prepare(query).get(...(params as never[])) as T | undefined) ?? null;
        },
        async run(): Promise<unknown> {
          return db.prepare(query).run(...(params as never[]));
        },
      };
    },
  };
}

function makeDo(db: DatabaseSync, name: string, env: Record<string, unknown> = {}, jurisdiction?: string) {
  const sql = {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
  return new TenantOpsDO(
    {
      id: { name, jurisdiction },
      storage: { sql },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    },
    { TENANCY_DB: fakeTenancyDb(db), ...env } as never,
  );
}

test("provisioningRequestId, ProviderError, and mintDoorProof cache rollover behave deterministically", async () => {
  assert.equal(provisioningRequestId(BINDING), `tenant-db:${BINDING}`);
  const retryable = new ProviderError("timeout", true);
  assert.equal(retryable.name, "ProviderError");
  assert.equal(retryable.retryable, true);
  const permanent = new ProviderError("quota", false);
  assert.equal(permanent.retryable, false);

  // Mint proofs across 12 distinct keys (> DOOR_PROOF_KEY_CACHE_MAX = 8) to exercise LRU eviction.
  for (let i = 0; i < 12; i++) {
    const key = `secret-key-${i}`;
    const proof = await mintDoorProof(key, {
      bindingId: BINDING,
      door: "github",
      providerSub: `gh-${i}`,
    });
    assert.equal(proof.door, "github");
    assert.equal(proof.providerSub, `gh-${i}`);
    assert.match(proof.nonce, /^[0-9a-f]{32}$/);
    assert.match(proof.mac, /^[0-9a-f]{64}$/);
  }
});

test("TenantOpsDO serializes 16 concurrent request+provision calls so provider creates exactly one DB", async () => {
  const db = freshTenancyDb();
  try {
    let createCalls = 0;
    const byReq = new Map<string, TenantDatabaseHandle>();
    const provider: TenantDatabaseProvider = {
      async createDatabase(intent) {
        createCalls++;
        await new Promise((r) => setTimeout(r, 5));
        const existing = byReq.get(intent.requestId);
        if (existing) return existing;
        const handle: TenantDatabaseHandle = { dbId: `d1-${createCalls}` };
        byReq.set(intent.requestId, handle);
        return handle;
      },
      async findDatabase(requestId) {
        return byReq.get(requestId) ?? null;
      },
      async dropDatabase() {},
    };
    const ops = makeDo(db, BINDING, { TENANT_DB_PROVIDER: provider }, "us");

    // 8 concurrent owner request calls -> all succeed idempotently.
    const reqHeaders = {
      [HDR_ACTOR_ROLE]: "owner",
      [HDR_ACTOR_ID]: BINDING,
      "content-type": "application/json",
    };
    const reqRes = await Promise.all(
      Array.from({ length: 8 }, () =>
        ops.fetch(
          new Request("https://ops.internal/v1/tenant/request", {
            method: "POST",
            headers: reqHeaders,
            body: JSON.stringify({ jurisdiction: "us", at: "2026-12-25T05:00:00Z" }),
          }),
        ),
      ),
    );
    for (const r of reqRes) assert.equal(r.status, 200);

    // 8 concurrent platform provision calls -> serialized gate prevents duplicate creation.
    const provHeaders = {
      [HDR_ACTOR_ROLE]: "platform",
      [HDR_ACTOR_ID]: "tenant-ops",
      "content-type": "application/json",
    };
    const provRes = await Promise.all(
      Array.from({ length: 8 }, () =>
        ops.fetch(
          new Request("https://ops.internal/v1/tenant/provision", {
            method: "POST",
            headers: provHeaders,
            body: JSON.stringify({ at: "2026-12-25T05:00:01Z" }),
          }),
        ),
      ),
    );
    assert.equal(createCalls, 1);
    const statuses = provRes.map((r) => r.status);
    assert.ok(statuses.every((s) => s === 200 || s === 409));
    assert.ok(statuses.includes(200));
  } finally {
    db.close();
  }
});

test("TenantOpsDO enforces actor, front-door, jurisdiction, body-cap, and door-proof replay guards", async () => {
  const db = freshTenancyDb();
  try {
    const proofKey = "door-proof-secret-0456z";
    const ops = makeDo(db, BINDING, { IDENTITY_LINK_PROOF_KEY: proofKey }, "us");

    // Missing actor -> 401
    const noActor = await ops.fetch(new Request("https://ops.internal/v1/tenant/state"));
    assert.equal(noActor.status, 401);

    // Unknown trigger name -> 401
    const badTrigger = await ops.fetch(
      new Request("https://ops.internal/v1/tenant/state", {
        headers: { [HDR_ACTOR_ROLE]: "trigger", [HDR_ACTOR_ID]: "t", [HDR_TRIGGER]: "unknown" },
      }),
    );
    assert.equal(badTrigger.status, 401);

    // Wrong owner binding -> 403
    const wrongOwner = await ops.fetch(
      new Request("https://ops.internal/v1/tenant/request", {
        method: "POST",
        headers: { [HDR_ACTOR_ROLE]: "owner", [HDR_ACTOR_ID]: OTHER_BINDING },
        body: JSON.stringify({ jurisdiction: "us" }),
      }),
    );
    assert.equal(wrongOwner.status, 403);

    // Front-door request cannot override participantKind or backend -> 403
    const badKind = await ops.fetch(
      new Request("https://ops.internal/v1/tenant/request", {
        method: "POST",
        headers: {
          [HDR_ACTOR_ROLE]: "owner",
          [HDR_ACTOR_ID]: BINDING,
          "x-hosted-front-door": "1",
        },
        body: JSON.stringify({ jurisdiction: "us", participantKind: "public" }),
      }),
    );
    assert.equal(badKind.status, 403);

    // Declared content-length > 16 KiB -> 413
    const oversize = await ops.fetch(
      new Request("https://ops.internal/v1/tenant/request", {
        method: "POST",
        headers: {
          [HDR_ACTOR_ROLE]: "owner",
          [HDR_ACTOR_ID]: BINDING,
          "content-length": String(16 * 1024 + 1),
        },
        body: "{}",
      }),
    );
    assert.equal(oversize.status, 413);

    // Signed door proof is single-use: second submission fails with 403 door_proof_replayed.
    const proof = await mintDoorProof(proofKey, {
      bindingId: BINDING,
      door: "github",
      providerSub: "gh-user-1",
    });
    const linkReq = () =>
      new Request("https://ops.internal/v1/tenant/identity-links", {
        method: "POST",
        headers: { [HDR_ACTOR_ROLE]: "owner", [HDR_ACTOR_ID]: BINDING },
        body: JSON.stringify({ proof }),
      });
    const firstLink = await ops.fetch(linkReq());
    assert.equal(firstLink.status, 200);
    const replayLink = await ops.fetch(linkReq());
    assert.equal(replayLink.status, 403);
    const replayBody = (await replayLink.json()) as { error: string };
    assert.equal(replayBody.error, "door_proof_replayed");
  } finally {
    db.close();
  }
});
