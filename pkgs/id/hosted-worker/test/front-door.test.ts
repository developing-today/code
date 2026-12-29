// #11337: the front door (worker.ts default export) must bound body
// memory before the DO's ceiling check can run. These tests go
// through the default export, not UserDO alone, with a namespace fake
// that routes to the real UserDO over in-memory SQLite and R2.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readFileSync } from "node:fs";
import worker from "../src/worker.ts";
import { verifyWorldCallerContext, WORLD_CALLER_CONTEXT_HEADER } from "../src/world-caller-context.ts";
import { HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";
import { authTranscript, bodyHashHex } from "../src/bridge-auth.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { encodeBatch } from "../src/bridge-session.ts";
import { bytesToHex, importIdKey } from "../src/ed25519.ts";
import { signEvent } from "../src/event.ts";
import { HDR_MIGRATION } from "../src/migration-fence.ts";
import { PersistentHostedAccountDirectory, type HostedDirectoryDatabase } from "../src/persistent-account-directory.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";
import { installEmptyB02Snapshot } from "./b02-fixture.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

// The authenticated caller for binding A (#15479): front() presents
// this token, and makeEnv configures it in the caller directory, so
// the pre-existing body-bound and registry tests exercise the
// authenticated path.
const CALLER_TOKEN = "front-door-test-caller";
const CALLERS = JSON.stringify([{ token: CALLER_TOKEN, bindingId: A, jurisdiction: "us" }]);

function fakeSql() {
  const db = new DatabaseSync(":memory:");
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

function fakeBucket() {
  const objects = new Map<string, Uint8Array>();
  return {
    async head(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength, body: new Blob([v]).stream() } : null;
    },
    async put(key: string, value: Uint8Array) {
      objects.set(key, value);
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

function registryDb(
  resolve: (bindingId: string) => Record<string, unknown> | null = (bindingId) => ({
    binding_id: bindingId,
    binding_status: "active",
    account_state: "active",
    tenant_jurisdiction: "us",
  }),
): TenancyDatabase {
  return {
    prepare(_query: string) {
      return {
        bind(bindingId: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              return resolve(bindingId) as T | null;
            },
          };
        },
      };
    },
  };
}

function sqliteTenancyDb(db: DatabaseSync): TenancyDatabase {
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
      };
    },
  };
}

function migrationProjection(record: Record<string, unknown>): HostedDirectoryDatabase {
  return {
    prepare(query: string) {
      return {
        bind(...values: Array<string | number | null>) {
          const bindingId = values[0];
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              if (query.includes("legacy_hosted_accounts")) return null;
              return { ...record, binding_id: bindingId } as T;
            },
            async all<T extends Record<string, unknown>>(): Promise<T[]> {
              return [];
            },
          };
        },
      };
    },
  };
}

function directoryFixture() {
  const db = new DatabaseSync(":memory:");
  for (const name of ["0001_hosted_accounts.sql", "0002_legacy_hosted_accounts.sql", "0003_migration_leases.sql"]) {
    db.exec(readFileSync(new URL(`../migrations/${name}`, import.meta.url), "utf8"));
  }
  const adapter: HostedDirectoryDatabase = {
    prepare(query) {
      let values: Array<string | number | null> = [];
      return {
        bind(...bound) {
          values = bound;
          return this;
        },
        async first<T extends Record<string, unknown>>() {
          return (db.prepare(query).get(...values) as T | undefined) ?? null;
        },
        async all<T extends Record<string, unknown>>() {
          return db.prepare(query).all(...values) as T[];
        },
      };
    },
  };
  const snapshot = () =>
    ["hosted_accounts", "legacy_hosted_accounts"].map((table) =>
      db.prepare(`SELECT * FROM ${table} ORDER BY subject_key`).all(),
    );
  return { db, adapter, directory: new PersistentHostedAccountDirectory(adapter), snapshot };
}

function makeEnv(vars: Record<string, string> = {}, tenancyDb = registryDb()) {
  const calls = { stub: 0, jurisdiction: [] as string[], idFromName: [] as string[], get: 0 };
  const userDO = new UserDO(
    {
      id: { name: A },
      storage: { sql: fakeSql() },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    } as never,
    { BLOBS_US: fakeBucket(), ...vars } as never,
  );
  const ns = {
    jurisdiction(j: string) {
      calls.jurisdiction.push(j);
      return ns;
    },
    idFromName(name: string) {
      calls.idFromName.push(name);
      return { name };
    },
    get() {
      calls.get++;
      return {
        fetch: (r: Request) => {
          calls.stub++;
          return userDO.fetch(r);
        },
      };
    },
  };
  return { env: { USERS: ns, TENANCY_DB: tenancyDb, FRONT_DOOR_CALLERS: CALLERS, ...vars }, calls };
}

function front(path: string, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set("x-binding-id", A);
  headers.set("x-jurisdiction", "us");
  headers.set("authorization", `Bearer ${CALLER_TOKEN}`);
  return new Request("https://hosted.example" + path, { ...init, headers, duplex: "half" } as RequestInit);
}

/** A body stream that records how many bytes were pulled from it. */
function countingBody(chunks: Uint8Array[]) {
  const seen = { bytes: 0 };
  let i = 0;
  const body = new ReadableStream<Uint8Array>(
    {
      pull(c) {
        if (i >= chunks.length) return c.close();
        const chunk = chunks[i++];
        seen.bytes += chunk.byteLength;
        c.enqueue(chunk);
      },
    },
    { highWaterMark: 0 },
  );
  return { body, seen };
}

test("a declared oversized body is refused at the front door without being read", async () => {
  const { env, calls } = makeEnv({ USER_CEILING_BYTES: "10" });
  const { body, seen } = countingBody([new Uint8Array(64)]);
  const r = await worker.fetch(front("/v1/blobs", { method: "PUT", body, headers: { "content-length": "64" } }), env);
  assert.equal(r.status, 413);
  assert.equal(((await r.json()) as { error: string }).error, "body_too_large");
  assert.equal(seen.bytes, 0, "the body was never read");
  assert.equal(calls.stub, 0, "the DO was never reached");
});

test("a chunked oversized body stops being read at the limit plus one chunk", async () => {
  const { env } = makeEnv({ USER_CEILING_BYTES: "10" });
  const chunk = new Uint8Array(4);
  const { body, seen } = countingBody(Array.from({ length: 1000 }, () => chunk));
  const r = await worker.fetch(front("/v1/blobs", { method: "PUT", body }), env);
  assert.equal(r.status, 413);
  assert.ok(seen.bytes <= 10 + 2 * chunk.byteLength, `read ${seen.bytes} bytes of 4000`);

  const kv = countingBody(Array.from({ length: 1000 }, () => chunk));
  const r2 = await worker.fetch(front("/v1/kv/big", { method: "PUT", body: kv.body }), env);
  assert.equal(r2.status, 413);
  assert.ok(kv.seen.bytes <= 10 + 2 * chunk.byteLength, `read ${kv.seen.bytes} bytes of 4000`);
});

test("normal kv and blob PUTs still succeed end to end through the front door", async () => {
  const { env } = makeEnv({ USER_CEILING_BYTES: "100" });
  const kv = await worker.fetch(front("/v1/kv/note", { method: "PUT", body: "hello" }), env);
  assert.equal(kv.status, 200);
  const read = await worker.fetch(front("/v1/kv/note"), env);
  assert.equal(((await read.json()) as { value: string }).value, "hello");
  const blob = await worker.fetch(
    front("/v1/blobs", { method: "PUT", body: new TextEncoder().encode("blobbytes!") }),
    env,
  );
  assert.equal(blob.status, 200);
  const usage = (await (await worker.fetch(front("/v1/usage"), env)).json()) as { storage_bytes: number };
  assert.equal(usage.storage_bytes, 15);
});

test("activated D1 tenants dispatch only to the Worker bound to their registry database id", async () => {
  const dbA = "11111111-2222-3333-4444-555555555555";
  const dbB = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
  const bindingB = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const tokenB = "front-door-test-caller-b";
  const calls: Array<{
    script: string;
    binding: string | null;
    database: string | null;
    authorization: string | null;
  }> = [];
  const workers = {
    get(script: string) {
      return {
        async fetch(req: Request) {
          calls.push({
            script,
            binding: req.headers.get(HDR_BINDING),
            database: req.headers.get("x-tenant-database-id"),
            authorization: req.headers.get("authorization"),
          });
          return new Response(script);
        },
      };
    },
  };
  const { env, calls: staticCalls } = makeEnv(
    {},
    registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "active",
      account_state: "active",
      tenant_state: "active",
      tenant_backend: "d1",
      tenant_database_id: bindingId === A ? dbA : dbB,
      tenant_worker_activation: JSON.stringify({
        databaseId: bindingId === A ? dbA : dbB,
        scriptName: `tenant-d1-${bindingId === A ? dbA : dbB}`,
        moduleDigest: "a".repeat(64),
        stateDigest: "b".repeat(64),
        migrationId: "tenant-worker-migration",
        activatedAt: "2026-12-06T00:00:00.000Z",
      }),
    })),
  );
  Object.assign(env, {
    FRONT_DOOR_CALLERS: JSON.stringify([
      { token: CALLER_TOKEN, bindingId: A, jurisdiction: "us" },
      { token: tokenB, bindingId: bindingB, jurisdiction: "us" },
    ]),
    TENANT_WORKERS: workers,
  });

  const requestFor = (path: string, bindingId: string, token: string) =>
    new Request("https://hosted.example" + path, {
      headers: {
        "x-binding-id": bindingId,
        "x-jurisdiction": "us",
        authorization: `Bearer ${token}`,
        "x-tenant-database-id": "attacker-controlled",
      },
    });
  const responseA = await worker.fetch(requestFor("/v1/state", A, CALLER_TOKEN), env as never);
  const responseB = await worker.fetch(requestFor("/v1/state", bindingB, tokenB), env as never);
  assert.equal(await responseA.text(), `tenant-d1-${dbA}`);
  assert.equal(await responseB.text(), `tenant-d1-${dbB}`);
  assert.deepEqual(calls, [
    { script: `tenant-d1-${dbA}`, binding: A, database: dbA, authorization: null },
    { script: `tenant-d1-${dbB}`, binding: bindingB, database: dbB, authorization: null },
  ]);
  assert.equal(staticCalls.stub, 0, "D1 tenants never fall back to the shared UserDO namespace");
});

test("D1 dispatch isolates tenant event logs and refuses suspension before dispatch (#15538)", async () => {
  // Oracle: a signed bridge push routed through the platform front door,
  // tenant Worker entry, and UserDO appears only in the registry-selected
  // D1 database. A suspended tenant never reaches either worker. The
  // d1-bridge-session suite compares the shared protocol with native storage.
  const dbA = "11111111-2222-3333-4444-555555555555";
  const dbB = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
  const dbSuspended = "cccccccc-dddd-eeee-ffff-000000000000";
  const bindingB = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const bindingSuspended = "cccccccccccccccccccccccccccccccc";
  const tokenB = "front-door-test-caller-b";
  const tokenSuspended = "front-door-test-caller-suspended";

  const d1Binding = (): D1Binding => {
    const db = new DatabaseSync(":memory:");
    const prepare = (query: string): D1BoundStatement => {
      let values: unknown[] = [];
      const statement: D1BoundStatement = {
        bind(...bound: Array<string | number | null | Uint8Array | ArrayBuffer>) {
          values = bound;
          return statement;
        },
        async run() {
          db.prepare(query).run(...(values as never[]));
        },
        async all<T extends Record<string, unknown>>() {
          return { results: db.prepare(query).all(...(values as never[])) as T[] };
        },
        async first<T extends Record<string, unknown>>() {
          return (db.prepare(query).get(...(values as never[])) as T | undefined) ?? null;
        },
      };
      return statement;
    };
    return {
      prepare,
      async batch<T>(statements: D1BoundStatement[]) {
        db.exec("BEGIN");
        try {
          for (const statement of statements) await statement.run();
          db.exec("COMMIT");
        } catch (error) {
          db.exec("ROLLBACK");
          throw error;
        }
        return [] as T[];
      },
    };
  };
  const tenants = new Map<string, { bindingId: string; d1: D1Binding; userDo: UserDO }>();
  for (const [bindingId, databaseId] of [
    [A, dbA],
    [bindingB, dbB],
  ] as const) {
    const d1 = d1Binding();
    const sql = fakeSql();
    const userDo = new UserDO(
      {
        id: { name: bindingId },
        storage: { sql },
        blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
      } as never,
      { BLOBS_US: fakeBucket(), TENANT_DB: d1 } as never,
    );
    installEmptyB02Snapshot(sql, bindingId);
    const migrationRequest = (path: string) =>
      new Request(`https://tenant.example${path}`, {
        method: "POST",
        headers: {
          [HDR_BINDING]: bindingId,
          [HDR_JURISDICTION]: "us",
          [HDR_ROUTED]: "restricted",
          [HDR_MIGRATION]: "1",
        },
      });
    assert.equal((await userDo.fetch(migrationRequest("/v1/migration/rehome-d1"))).status, 200);
    assert.equal((await userDo.fetch(migrationRequest("/v1/migration/event-log/serve-d1"))).status, 200);
    tenants.set(databaseId, { bindingId, d1, userDo });
  }
  const dispatches: Array<{
    script: string;
    binding: string | null;
    database: string | null;
    authorization: string | null;
  }> = [];
  let workerLookups = 0;
  const workers = {
    get(script: string) {
      workerLookups++;
      const databaseId = script.slice("tenant-d1-".length);
      const tenant = tenants.get(databaseId);
      assert.ok(tenant, `the dispatched script must have its own tenant Worker: ${script}`);
      const users = {
        jurisdiction() {
          return users;
        },
        idFromName(name: string) {
          return { name };
        },
        get(id: { name: string }) {
          assert.equal(id.name, tenant.bindingId);
          return { fetch: (req: Request) => tenant.userDo.fetch(req) };
        },
      };
      return {
        async fetch(req: Request) {
          dispatches.push({
            script,
            binding: req.headers.get(HDR_BINDING),
            database: req.headers.get("x-tenant-database-id"),
            authorization: req.headers.get("authorization"),
          });
          return worker.fetch(req, {
            TENANT_DB_ID: databaseId,
            TENANT_DB: tenant.d1,
            USERS: users,
          } as never);
        },
      };
    },
  };
  const activation = (databaseId: string) =>
    JSON.stringify({
      databaseId,
      scriptName: `tenant-d1-${databaseId}`,
      moduleDigest: "a".repeat(64),
      stateDigest: "b".repeat(64),
      migrationId: "tenant-worker-migration",
      activatedAt: "2026-12-06T00:00:00.000Z",
    });
  const recordFor = (bindingId: string) => ({
    binding_id: bindingId,
    binding_status: "active",
    account_state: "active",
    tenant_state: bindingId === bindingSuspended ? "suspended" : "active",
    tenant_backend: "d1",
    tenant_database_id: bindingId === A ? dbA : bindingId === bindingB ? dbB : dbSuspended,
    tenant_worker_activation: activation(bindingId === A ? dbA : bindingId === bindingB ? dbB : dbSuspended),
  });
  const { env, calls: staticCalls } = makeEnv(
    {},
    registryDb((bindingId) => recordFor(bindingId)),
  );
  const keyA = await importIdKey(new Uint8Array(32).fill(91));
  const keyB = await importIdKey(new Uint8Array(32).fill(92));
  Object.assign(env, {
    FRONT_DOOR_CALLERS: JSON.stringify([
      { token: CALLER_TOKEN, bindingId: A, jurisdiction: "us", irohId: keyA.publicHex },
      { token: tokenB, bindingId: bindingB, jurisdiction: "us", irohId: keyB.publicHex },
      { token: tokenSuspended, bindingId: bindingSuspended, jurisdiction: "us" },
    ]),
    TENANT_WORKERS: workers,
  });
  const requestFor = (
    bindingId: string,
    token: string,
    path: string,
    method = "GET",
    body?: Uint8Array,
    proof?: { nonce: string; signature: Uint8Array },
  ) =>
    new Request(`https://hosted.example${path}`, {
      method,
      headers: {
        "x-binding-id": bindingId,
        "x-jurisdiction": "us",
        authorization: `Bearer ${token}`,
        "x-tenant-database-id": dbB,
        ...(proof ? { "x-id-nonce": proof.nonce, "x-id-proof": bytesToHex(proof.signature) } : {}),
      },
      body: body as BodyInit | undefined,
    });
  const bridge = async (
    bindingId: string,
    token: string,
    key: typeof keyA,
    context: "push" | "heads",
    body: Uint8Array,
  ) => {
    const challenge = await worker.fetch(requestFor(bindingId, token, "/v1/bridge/challenge"), env as never);
    assert.equal(challenge.status, 200);
    const { nonce } = (await challenge.json()) as { nonce: string };
    const signature = await key.sign(authTranscript(bindingId, nonce, context, bodyHashHex(body)));
    const path = context === "heads" ? "/v1/bridge/heads" : "/v1/bridge/push";
    return worker.fetch(
      requestFor(bindingId, token, path, context === "heads" ? "GET" : "POST", context === "heads" ? undefined : body, {
        nonce,
        signature,
      }),
      env as never,
    );
  };
  const eventA = await signEvent(keyA, {
    seq: 0,
    backlink: null,
    kind: "message",
    body: new TextEncoder().encode("tenant A"),
  });
  const eventB = await signEvent(keyB, {
    seq: 0,
    backlink: null,
    kind: "message",
    body: new TextEncoder().encode("tenant B"),
  });
  const bodyA = encodeBatch([eventA.bytes]);
  const bodyB = encodeBatch([eventB.bytes]);
  assert.equal((await bridge(A, CALLER_TOKEN, keyA, "push", bodyA)).status, 200);
  assert.equal((await bridge(bindingB, tokenB, keyB, "push", bodyB)).status, 200);
  assert.equal(workerLookups, 4, "challenge and push requests reached each authenticated tenant Worker");
  assert.ok(
    dispatches.every((call) => call.authorization === null),
    "credentials stop at the front door",
  );
  assert.ok(
    dispatches
      .filter((call) => call.binding === A)
      .every((call) => call.script === `tenant-d1-${dbA}` && call.database === dbA),
    "the authenticated registry selects tenant A's database despite the caller-supplied database header",
  );
  assert.ok(
    dispatches
      .filter((call) => call.binding === bindingB)
      .every((call) => call.script === `tenant-d1-${dbB}` && call.database === dbB),
    "the authenticated registry selects tenant B's database despite the caller-supplied database header",
  );
  const headsA = await bridge(A, CALLER_TOKEN, keyA, "heads", new Uint8Array(0));
  const headsB = await bridge(bindingB, tokenB, keyB, "heads", new Uint8Array(0));
  assert.equal(workerLookups, 8, "challenge, push, and heads reads traversed each tenant Worker");
  assert.deepEqual(((await headsA.json()) as { heads: unknown[] }).heads, [
    { author: keyA.publicHex, next_seq: 1, head: eventA.id },
  ]);
  assert.deepEqual(((await headsB.json()) as { heads: unknown[] }).heads, [
    { author: keyB.publicHex, next_seq: 1, head: eventB.id },
  ]);
  assert.deepEqual(await new D1BridgeStore(tenants.get(dbA)!.d1).heads(), [
    { author: keyA.publicHex, next_seq: 1, head: eventA.id },
  ]);
  assert.deepEqual(await new D1BridgeStore(tenants.get(dbB)!.d1).heads(), [
    { author: keyB.publicHex, next_seq: 1, head: eventB.id },
  ]);

  const lookupsBeforeSuspension = workerLookups;
  const refused = await worker.fetch(
    requestFor(bindingSuspended, tokenSuspended, "/v1/bridge/push", "POST", new Uint8Array()),
    env as never,
  );
  assert.equal(refused.status, 403);
  assert.equal(((await refused.json()) as { error: string }).error, "tenant_suspended");
  assert.equal(
    workerLookups,
    lookupsBeforeSuspension,
    "a suspended D1 tenant is refused before the Workers for Platforms dispatch",
  );
  assert.equal(staticCalls.stub, 0, "activated D1 tenants never fall back to the shared UserDO namespace");
});

test("a D1 tenant stays on the existing UserDO until central activation proof exists", async () => {
  const { env, calls } = makeEnv(
    {},
    registryDb(() => ({
      binding_id: A,
      binding_status: "active",
      account_state: "active",
      tenant_state: "active",
      tenant_backend: "d1",
      tenant_database_id: "11111111-2222-3333-4444-555555555555",
      tenant_worker_activation: null,
    })),
  );
  const response = await worker.fetch(front("/v1/state"), env);
  assert.equal(response.status, 200);
  assert.equal(calls.stub, 1, "the previous shared UserDO remains authoritative until activation is recorded");
});

test("a D1 activation proof for another database fails closed before either namespace", async () => {
  const { env, calls } = makeEnv(
    {},
    registryDb(() => ({
      binding_id: A,
      binding_status: "active",
      account_state: "active",
      tenant_state: "active",
      tenant_backend: "d1",
      tenant_database_id: "11111111-2222-3333-4444-555555555555",
      tenant_worker_activation: JSON.stringify({
        databaseId: "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        scriptName: "tenant-d1-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        moduleDigest: "a".repeat(64),
        stateDigest: "b".repeat(64),
        migrationId: "tenant-worker-migration",
        activatedAt: "2026-12-06T00:00:00.000Z",
      }),
    })),
  );
  const response = await worker.fetch(front("/v1/state"), env as never);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "invalid_tenancy_registry_record");
  assert.equal(calls.stub, 0);
});

test("a D1 tenant fails closed when its per-tenant Worker namespace is missing", async () => {
  const { env, calls } = makeEnv(
    {},
    registryDb(() => ({
      binding_id: A,
      binding_status: "active",
      account_state: "active",
      tenant_state: "active",
      tenant_backend: "d1",
      tenant_database_id: "11111111-2222-3333-4444-555555555555",
      tenant_worker_activation: JSON.stringify({
        databaseId: "11111111-2222-3333-4444-555555555555",
        scriptName: "tenant-d1-11111111-2222-3333-4444-555555555555",
        moduleDigest: "a".repeat(64),
        stateDigest: "b".repeat(64),
        migrationId: "tenant-worker-migration",
        activatedAt: "2026-12-06T00:00:00.000Z",
      }),
    })),
  );
  const response = await worker.fetch(front("/v1/state"), env as never);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "tenant_worker_unavailable");
  assert.equal(calls.stub, 0);
});

test("an active D1 registry row without its database id fails closed", async () => {
  const { env, calls } = makeEnv(
    {},
    registryDb(() => ({
      binding_id: A,
      binding_status: "active",
      account_state: "active",
      tenant_state: "active",
      tenant_backend: "d1",
      tenant_database_id: null,
    })),
  );
  const response = await worker.fetch(front("/v1/state"), env as never);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "tenant_d1_database_missing");
  assert.equal(calls.stub, 0);
});

test("a tenant Worker rejects a missing or mismatched registry database id before DO access", async () => {
  const expected = "11111111-2222-3333-4444-555555555555";
  const { env, calls } = makeEnv();
  Object.assign(env, { TENANT_DB_ID: expected, TENANT_DB: {} });
  const request = (databaseId: string | null) => {
    const headers = new Headers({ [HDR_BINDING]: A, [HDR_JURISDICTION]: "us", [HDR_ROUTED]: "restricted" });
    if (databaseId !== null) headers.set("x-tenant-database-id", databaseId);
    return new Request("https://tenant.example/v1/state", { headers });
  };
  for (const databaseId of [null, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"]) {
    const response = await worker.fetch(request(databaseId), env as never);
    assert.equal(response.status, 503);
    assert.equal(((await response.json()) as { error: string }).error, "tenant_worker_mismatch");
  }
  assert.equal(calls.stub, 0);
});

test("with no ceiling, normal writes pass and the hard body bound still applies to declared length", async () => {
  const { env, calls } = makeEnv();
  assert.equal((await worker.fetch(front("/v1/kv/k", { method: "PUT", body: "x" }), env)).status, 200);
  const r = await worker.fetch(
    front("/v1/kv/k", { method: "PUT", body: "x", headers: { "content-length": String(200 * 1024 * 1024) } }),
    env,
  );
  assert.equal(r.status, 413);
  assert.equal(calls.stub, 1, "only the normal write reached the DO");
});

test("the front door consults the central registry and refuses a missing binding", async () => {
  let lookups = 0;
  const { env, calls } = makeEnv(
    {},
    registryDb(() => {
      lookups++;
      return null;
    }),
  );
  const response = await worker.fetch(front("/v1/state"), env);

  assert.equal(response.status, 403);
  assert.equal(((await response.json()) as { error: string }).error, "registry_binding_missing");
  assert.equal(lookups, 1);
  assert.equal(calls.stub, 0, "the namespace is never reached for an unregistered binding");
});

test("the front door resolves account and binding state from the central tenancy schema", async () => {
  const db = new DatabaseSync(":memory:");
  for (const name of [
    "0001_tenancy_baseline.sql",
    "0002_identity_link.sql",
    "0003_d1_database_id.sql",
    "0004_event_log_residency.sql",
    "0005_tenant_worker_activation.sql",
  ]) {
    db.exec(readFileSync(new URL(`../tenancy/migrations/${name}`, import.meta.url), "utf8"));
  }
  db.prepare(
    "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES ('acct-1', 'subject-1', NULL, '2026-11-26T00:00:00Z', 'active', 'standard')",
  ).run();
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, 'acct-1', 'iroh-public-key', 'active', '2026-11-26T00:00:00Z', NULL)",
  ).run(A);
  const { env, calls } = makeEnv({}, sqliteTenancyDb(db));

  try {
    const response = await worker.fetch(front("/v1/state"), env);
    assert.equal(response.status, 200);
    assert.equal(calls.stub, 1);
  } finally {
    db.close();
  }
});

test("central tenant jurisdiction controls routing and rejects stale caller jurisdiction", async () => {
  const { env, calls } = makeEnv(
    {},
    registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "active",
      account_state: "active",
      tenant_jurisdiction: "eu",
    })),
  );
  Object.assign(env, {
    FRONT_DOOR_CALLERS: JSON.stringify([{ token: CALLER_TOKEN, bindingId: A, jurisdiction: "eu" }]),
  });
  const request = new Request("https://hosted.example/v1/state", {
    headers: { "x-binding-id": A, "x-jurisdiction": "eu", authorization: `Bearer ${CALLER_TOKEN}` },
  });
  const response = await worker.fetch(request, env as never);
  assert.equal(response.status, 200);
  assert.deepEqual(calls.jurisdiction, ["eu"]);

  const stale = makeEnv(
    {},
    registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "active",
      account_state: "active",
      tenant_jurisdiction: "eu",
    })),
  );
  const refused = await worker.fetch(front("/v1/state"), stale.env);
  assert.equal(refused.status, 403);
  assert.equal(((await refused.json()) as { error: string }).error, "registry_jurisdiction_mismatch");
  assert.equal(stale.calls.stub, 0);
});

test("the front door refuses inactive central accounts and bindings before namespace access", async () => {
  for (const scenario of [
    { binding_status: "active", account_state: "suspended", error: "registry_account_inactive" },
    { binding_status: "superseded", account_state: "active", error: "registry_binding_inactive" },
  ]) {
    const { env, calls } = makeEnv(
      {},
      registryDb((bindingId) => ({ binding_id: bindingId, ...scenario })),
    );
    const response = await worker.fetch(front("/v1/state"), env);
    assert.equal(response.status, 403);
    assert.equal(((await response.json()) as { error: string }).error, scenario.error);
    assert.equal(calls.stub, 0);
  }
});

test("the front door fails closed when the central registry binding is absent", async () => {
  const { env, calls } = makeEnv();
  const response = await worker.fetch(front("/v1/state"), { ...env, TENANCY_DB: undefined });
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "tenancy_registry_unavailable");
  assert.equal(calls.stub, 0);
});

test("the front door fails closed when the central registry query fails", async () => {
  const { env, calls } = makeEnv(
    {},
    registryDb(() => {
      throw new Error("database offline");
    }),
  );
  const response = await worker.fetch(front("/v1/state"), env);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "tenancy_registry_unavailable");
  assert.equal(calls.stub, 0);
});

test("a central binding remains routable without a hosted-account projection", async () => {
  const { db, adapter, snapshot } = directoryFixture();
  try {
    const before = snapshot();
    const { env, calls } = makeEnv();
    const response = await worker.fetch(front("/v1/state"), { ...env, HOSTED_DIRECTORY: adapter } as never);
    assert.equal(response.status, 200);
    assert.deepEqual(calls, { stub: 1, jurisdiction: ["us"], idFromName: [A], get: 1 });
    assert.deepEqual(snapshot(), before, "the projection is read-only");
  } finally {
    db.close();
  }
});

test("migration routing reads only projection metadata and uses the binding key for legacy inventory", async () => {
  const { db, adapter, directory } = directoryFixture();
  try {
    await directory.signup({ subjectKey: "projection-subject", bindingId: A, jurisdiction: "us" });
    await directory.inventoryLegacy({ subjectKey: "central-subject", bindingId: A });
    const { env, calls } = makeEnv();
    const response = await worker.fetch(front("/v1/state"), { ...env, HOSTED_DIRECTORY: adapter } as never);
    assert.equal(response.status, 503);
    assert.equal(((await response.json()) as { error: string }).error, "invalid_directory_record");
    assert.equal(calls.stub, 0, "overlapping projection and binding-keyed legacy inventory fail closed");
  } finally {
    db.close();
  }
});

test("a stale projection subject cannot change central routing", async () => {
  const { db, adapter, directory } = directoryFixture();
  try {
    await directory.signup({ subjectKey: "projection-subject", bindingId: A, jurisdiction: "us" });
    db.exec("PRAGMA ignore_check_constraints = ON");
    db.prepare("UPDATE hosted_accounts SET subject_key = '   '").run();
    const { env, calls } = makeEnv();
    const response = await worker.fetch(front("/v1/state"), { ...env, HOSTED_DIRECTORY: adapter } as never);
    assert.equal(response.status, 200);
    assert.equal(calls.jurisdiction[0], "us");
    assert.equal(calls.stub, 1);
  } finally {
    db.close();
  }
});

for (const scenario of [
  { name: "legacy-only binding", status: 403, error: "legacy_subject_requires_migration" },
  { name: "legacy subject conflict", status: 503, error: "invalid_directory_record" },
  { name: "legacy binding conflict", status: 503, error: "invalid_directory_record" },
  { name: "jurisdiction mismatch", status: 403, error: "directory_jurisdiction_mismatch" },
  ...[
    ["migration fields", "migration_id", "migration-1"],
    ["migration phase", "phase", "moving"],
    ["routing epoch", "routing_epoch", -1],
    ["corrupt jurisdiction", "jurisdiction", "unknown"],
  ].map(([name, column, value]) => ({ name, column, value, status: 503, error: "invalid_directory_record" })),
  { name: "database failure", status: 503, error: "directory_unavailable" },
]) {
  test(`migration projection refuses ${scenario.name} before namespace access`, async () => {
    const { db, adapter, directory, snapshot } = directoryFixture();
    try {
      if (scenario.name === "legacy-only binding") {
        await directory.inventoryLegacy({ subjectKey: "legacy", bindingId: A });
      } else if (scenario.name !== "database failure") {
        await directory.signup({
          subjectKey: "subject",
          bindingId: A,
          jurisdiction: scenario.name === "jurisdiction mismatch" ? "eu" : "us",
        });
        if ("column" in scenario) {
          db.exec("PRAGMA ignore_check_constraints = ON");
          db.prepare(`UPDATE hosted_accounts SET ${scenario.column} = ?`).run(scenario.value as string | number);
        }
        if (scenario.name === "legacy subject conflict" || scenario.name === "legacy binding conflict") {
          db.prepare(
            "INSERT INTO legacy_hosted_accounts (subject_key, binding_id, classification) VALUES (?, ?, ?)",
          ).run(scenario.name === "legacy subject conflict" ? "subject" : "other-subject", A, "legacy-unrestricted");
        }
      }
      const before = scenario.name === "database failure" ? null : snapshot();
      if (scenario.name === "database failure") db.exec("DROP TABLE hosted_accounts");
      const { env, calls } = makeEnv();
      const response = await worker.fetch(front("/v1/state"), { ...env, HOSTED_DIRECTORY: adapter } as never);
      assert.equal(response.status, scenario.status);
      assert.equal(((await response.json()) as { error: string }).error, scenario.error);
      assert.equal(calls.stub, 0);
      if (before !== null) assert.deepEqual(snapshot(), before, "the projection is read-only");
    } finally {
      db.close();
    }
  });
}

test("the migration projection cannot authorize a binding missing from the central registry", async () => {
  const { env, calls } = makeEnv(
    {},
    registryDb(() => null),
  );
  const response = await worker.fetch(front("/v1/state"), {
    ...env,
    HOSTED_DIRECTORY: migrationProjection({
      subject_key: "subject-1",
      binding_id: A,
      jurisdiction: "us",
      jurisdiction_pending: null,
      migration_id: null,
      phase: "stable",
      routing_epoch: 0,
    }),
  } as never);
  assert.equal(response.status, 403);
  assert.equal(((await response.json()) as { error: string }).error, "registry_binding_missing");
  assert.equal(calls.stub, 0);
});

test("the migration projection can pause a centrally registered binding during switch", async () => {
  const { env, calls } = makeEnv();
  const response = await worker.fetch(front("/v1/state"), {
    ...env,
    HOSTED_DIRECTORY: migrationProjection({
      subject_key: "subject-1",
      binding_id: A,
      jurisdiction: "us",
      jurisdiction_pending: "eu",
      migration_id: "migration-1",
      phase: "switched",
      routing_epoch: 2,
    }),
  } as never);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "migration_switching");
  assert.equal(calls.stub, 0);
});

test("the central registry stays authoritative while the migration projection controls switch routing", async () => {
  const { db, adapter, directory } = directoryFixture();
  try {
    let record = await directory.signup({ subjectKey: "subject-1", bindingId: A, jurisdiction: "us" });
    record = await directory.transition(record, {
      type: "begin",
      migrationId: "migration-1",
      targetJurisdiction: "eu",
    });
    record = await directory.transition(record, { type: "freeze-acknowledged", migrationId: "migration-1" });
    record = await directory.transition(record, { type: "snapshot-verified", migrationId: "migration-1" });

    let app = makeEnv(
      {},
      registryDb(() => ({ binding_id: A, binding_status: "active", account_state: "active" })),
    );
    const source = await worker.fetch(front("/v1/state"), { ...app.env, HOSTED_DIRECTORY: adapter } as never);
    assert.equal(source.status, 200, "a verified migration continues to route to the source");

    record = await directory.transition(record, { type: "switch", migrationId: "migration-1" });
    app = makeEnv(
      {},
      registryDb(() => ({ binding_id: A, binding_status: "active", account_state: "active" })),
    );
    const switching = await worker.fetch(front("/v1/state"), { ...app.env, HOSTED_DIRECTORY: adapter } as never);
    assert.equal(switching.status, 503);
    assert.equal(switching.headers.get("retry-after"), "30");
    assert.equal(((await switching.json()) as { error: string }).error, "migration_switching");
    assert.equal(app.calls.stub, 0, "the projection can pause routing but cannot authorize the binding");
  } finally {
    db.close();
  }
});

test("a client cannot reach migration control: the front door strips the principal header (#3404)", async () => {
  const { env } = makeEnv();
  const r = await worker.fetch(
    front("/v1/migration/freeze", {
      method: "POST",
      headers: { "x-hosted-migration-principal": "1", "content-type": "application/json" },
      body: JSON.stringify({ migration_id: "m-1", routing_epoch: 1 }),
    }),
    env,
  );
  assert.equal(r.status, 403);
  assert.equal(((await r.json()) as { error: string }).error, "migration_principal_required");
  const write = await worker.fetch(front("/v1/kv/note", { method: "PUT", body: "still open" }), env);
  assert.equal(write.status, 200, "nothing was frozen");
});

test("the front door refuses a suspended or export-only tenant's writes before dispatch, and keeps reads open (#15538)", async () => {
  for (const tenant_state of ["suspended", "export_only"]) {
    const error = tenant_state === "suspended" ? "tenant_suspended" : "tenant_export_only";
    const tenancy = registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "active",
      account_state: "active",
      tenant_state,
    }));
    for (const [method, path] of [
      ["POST", "/v1/bridge/push"],
      ["PUT", "/v1/blobs"],
      ["GET", "/v1/bridge/ws"],
      ["POST", "/v1/publications/publish"],
    ]) {
      const { env, calls } = makeEnv({}, tenancy);
      const response = await worker.fetch(front(path, method === "GET" ? { method } : { method, body: "{}" }), env);
      assert.equal(response.status, 403, `${tenant_state} ${method} ${path}`);
      assert.equal(((await response.json()) as { error: string }).error, error);
      assert.equal(calls.stub, 0, "no data-plane object is reached");
    }
    for (const [method, path] of [
      ["GET", "/v1/state"],
      ["GET", "/v1/export"],
      ["POST", "/v1/bridge/pull"],
    ]) {
      const { env, calls } = makeEnv({}, tenancy);
      await worker.fetch(front(path, method === "GET" ? { method } : { method, body: "{}" }), env);
      assert.equal(calls.stub, 1, `${tenant_state} ${method} ${path} still reaches the tenant's object`);
    }
  }
});

test("the front door refuses every data-plane request for a tenant being deleted, but not its lifecycle routes (#15538)", async () => {
  for (const tenant_state of ["deleting", "deleted"]) {
    const tenancy = registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "active",
      account_state: "active",
      tenant_state,
    }));
    const { env, calls } = makeEnv({}, tenancy);
    const response = await worker.fetch(front("/v1/state"), env);
    assert.equal(response.status, 403);
    assert.equal(((await response.json()) as { error: string }).error, "tenant_deleted");
    assert.equal(calls.stub, 0);

    const lifecycle = await worker.fetch(front("/v1/tenant/state"), env);
    assert.notEqual(((await lifecycle.json()) as { error?: string }).error, "tenant_deleted");
  }
});

test("the front door reads the tenant's lifecycle from the central tenancy schema (#15538)", async () => {
  const db = new DatabaseSync(":memory:");
  for (const name of [
    "0001_tenancy_baseline.sql",
    "0002_identity_link.sql",
    "0003_d1_database_id.sql",
    "0004_event_log_residency.sql",
    "0005_tenant_worker_activation.sql",
  ]) {
    db.exec(readFileSync(new URL(`../tenancy/migrations/${name}`, import.meta.url), "utf8"));
  }
  db.prepare(
    "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES ('acct-1', 'subject-1', NULL, '2026-11-26T00:00:00Z', 'active', 'standard')",
  ).run();
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, 'acct-1', 'iroh-public-key', 'active', '2026-11-26T00:00:00Z', NULL)",
  ).run(A);
  const { env, calls } = makeEnv({}, sqliteTenancyDb(db));

  try {
    // No tenant row yet: the binding routes as before.
    let response = await worker.fetch(front("/v1/state"), env);
    assert.equal(response.status, 200);
    assert.equal(calls.stub, 1);

    db.prepare(
      "INSERT INTO tenant_db (tenant_id, participant_kind, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', 'us', 'turso', 'suspended', 3, '2026-11-26T00:00:00Z')",
    ).run(A);
    response = await worker.fetch(front("/v1/bridge/push", { method: "POST", body: "{}" }), env);
    assert.equal(response.status, 403);
    assert.equal(((await response.json()) as { error: string }).error, "tenant_suspended");
    response = await worker.fetch(front("/v1/state"), env);
    assert.equal(response.status, 200, "a suspended tenant's state stays readable");
    assert.equal(calls.stub, 2);

    db.prepare("UPDATE tenant_db SET state = 'active' WHERE tenant_id = ?").run(A);
    response = await worker.fetch(front("/v1/state"), env);
    assert.equal(response.status, 200);
    assert.equal(calls.stub, 3);
  } finally {
    db.close();
  }
});

test("the front door fails closed on a malformed tenant state (#15538)", async () => {
  const { env, calls } = makeEnv(
    {},
    registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "active",
      account_state: "active",
      tenant_state: 7,
    })),
  );
  const response = await worker.fetch(front("/v1/state"), env);
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { error: string }).error, "invalid_tenancy_registry_record");
  assert.equal(calls.stub, 0);
});

const WORLD_CALLER_CONTEXT_SECRET = "0123456789abcdef0123456789abcdef";
const WORLD_CALLER_CONTEXT_ISSUER = "https://hosted.example";
const WORLD_CALLER_CONTEXT_AUDIENCE = "world-service";
const SPOOFED_BINDING_ID = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

async function assertWorldCallerContext(request: Request): Promise<void> {
  const token = request.headers.get(WORLD_CALLER_CONTEXT_HEADER);
  assert.ok(token, "the service receives a server-minted caller context");
  const [headerPart, claimsPart, signaturePart, ...rest] = token.split(".");
  assert.equal(rest.length, 0);
  assert.ok(headerPart && claimsPart && signaturePart);
  assert.deepEqual(JSON.parse(Buffer.from(headerPart, "base64url").toString()), {
    alg: "HS256",
    typ: "id-world-caller+jwt",
  });
  const claims = JSON.parse(Buffer.from(claimsPart, "base64url").toString()) as Record<string, unknown>;
  assert.equal(claims.iss, WORLD_CALLER_CONTEXT_ISSUER);
  assert.equal(claims.aud, WORLD_CALLER_CONTEXT_AUDIENCE);
  assert.equal(claims.sub, A);
  assert.equal(claims.jurisdiction, "us", "the registry/caller record wins over query values");
  assert.equal(typeof claims.iat, "number");
  assert.equal(claims.exp, (claims.iat as number) + 30);
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(WORLD_CALLER_CONTEXT_SECRET),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["verify"],
  );
  const signature = Buffer.from(signaturePart, "base64url");
  const signingInput = new TextEncoder().encode(`${headerPart}.${claimsPart}`);
  assert.equal(await crypto.subtle.verify("HMAC", key, signature, signingInput), true);
}

test("world WebSocket and HTTPS fallback forward only a server-signed active caller context", async () => {
  const forwarded: Request[] = [];
  const service = {
    async fetch(request: Request): Promise<Response> {
      forwarded.push(request.clone());
      return new Response("world service");
    },
  };
  const { env, calls } = makeEnv();
  const worldEnv = Object.assign(env, {
    WORLD_SESSION_SERVICE: service,
    WORLD_CALLER_CONTEXT_SECRET: WORLD_CALLER_CONTEXT_SECRET,
    WORLD_CALLER_CONTEXT_ISSUER: WORLD_CALLER_CONTEXT_ISSUER,
    WORLD_CALLER_CONTEXT_AUDIENCE: WORLD_CALLER_CONTEXT_AUDIENCE,
  });

  const websocket = await worker.fetch(
    front(`/ws/world?session=ws-1&jurisdiction=eu&bindingId=${SPOOFED_BINDING_ID}&callerContext=forged`, {
      headers: { upgrade: "websocket", [WORLD_CALLER_CONTEXT_HEADER]: "forged-token" },
    }),
    worldEnv,
  );
  assert.equal(websocket.status, 200);
  assert.equal(await websocket.text(), "world service");

  const batch = await worker.fetch(
    front(`/id/session/http-1?session=batch&jurisdiction=fedramp&binding_id=${SPOOFED_BINDING_ID}`, {
      method: "POST",
      headers: { [WORLD_CALLER_CONTEXT_HEADER]: "forged-token" },
      body: "batch-frame",
    }),
    worldEnv,
  );
  assert.equal(batch.status, 200);
  assert.equal(await batch.text(), "world service");

  const stream = await worker.fetch(
    front(`/id/session/http-1/stream?session=stream&jurisdiction=eu`, { method: "GET" }),
    worldEnv,
  );
  assert.equal(stream.status, 200);
  assert.equal(await stream.text(), "world service");
  assert.equal(calls.stub, 0, "world session requests never fall through to the tenant UserDO");
  assert.equal(forwarded.length, 3);

  for (const request of forwarded) {
    assert.equal(request.headers.get("authorization"), null, "the bearer is consumed at the front door");
    assert.equal(request.headers.get("x-binding-id"), null);
    assert.equal(request.headers.get("x-jurisdiction"), null);
    const query = new URL(request.url).searchParams;
    assert.equal(query.has("jurisdiction"), false);
    assert.equal(query.has("bindingId"), false);
    assert.equal(query.has("binding_id"), false);
    assert.equal(query.has("callerContext"), false);
    await assertWorldCallerContext(request);
  }
  assert.equal(forwarded[0].headers.get("upgrade"), "websocket");
  assert.equal(new URL(forwarded[0].url).searchParams.get("session"), "ws-1");
  assert.equal(await forwarded[1].text(), "batch-frame");
  assert.equal(new URL(forwarded[1].url).searchParams.get("session"), "batch");
  assert.equal(new URL(forwarded[2].url).searchParams.get("session"), "stream");
});

test("world session routes fail closed when service or caller-context config is absent", async () => {
  const noService = makeEnv();
  const unavailable = await worker.fetch(front("/ws/world", { headers: { upgrade: "websocket" } }), noService.env);
  assert.equal(unavailable.status, 503);
  assert.equal(noService.calls.stub, 0);

  let forwarded = 0;
  const noContext = makeEnv();
  const env = Object.assign(noContext.env, {
    WORLD_SESSION_SERVICE: {
      async fetch(_request: Request): Promise<Response> {
        forwarded += 1;
        return new Response("should not run");
      },
    },
  });
  const response = await worker.fetch(front("/id/session/http-2", { method: "POST", body: "batch" }), env);
  assert.equal(response.status, 503);
  assert.equal(forwarded, 0);
  assert.equal(noContext.calls.stub, 0);
});

test("a suspended tenant cannot use the world WebSocket write channel", async () => {
  let forwarded = 0;
  const { env, calls } = makeEnv(
    {},
    registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "active",
      account_state: "active",
      tenant_state: "suspended",
      tenant_jurisdiction: "us",
    })),
  );
  const worldEnv = Object.assign(env, {
    WORLD_SESSION_SERVICE: {
      async fetch(_request: Request): Promise<Response> {
        forwarded += 1;
        return new Response("should not run");
      },
    },
    WORLD_CALLER_CONTEXT_SECRET: WORLD_CALLER_CONTEXT_SECRET,
    WORLD_CALLER_CONTEXT_ISSUER: WORLD_CALLER_CONTEXT_ISSUER,
    WORLD_CALLER_CONTEXT_AUDIENCE: WORLD_CALLER_CONTEXT_AUDIENCE,
  });
  const response = await worker.fetch(front("/ws/world", { headers: { upgrade: "websocket" } }), worldEnv);
  assert.equal(response.status, 403);
  assert.equal(forwarded, 0);
  assert.equal(calls.stub, 0);
});

test("world session service is not reached for an inactive binding", async () => {
  let forwarded = 0;
  const { env, calls } = makeEnv(
    {},
    registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "inactive",
      account_state: "active",
      tenant_jurisdiction: "us",
    })),
  );
  const worldEnv = Object.assign(env, {
    WORLD_SESSION_SERVICE: {
      async fetch(_request: Request): Promise<Response> {
        forwarded += 1;
        return new Response("should not run");
      },
    },
    WORLD_CALLER_CONTEXT_SECRET: WORLD_CALLER_CONTEXT_SECRET,
    WORLD_CALLER_CONTEXT_ISSUER: WORLD_CALLER_CONTEXT_ISSUER,
    WORLD_CALLER_CONTEXT_AUDIENCE: WORLD_CALLER_CONTEXT_AUDIENCE,
  });
  const response = await worker.fetch(front("/ws/world", { headers: { upgrade: "websocket" } }), worldEnv);
  assert.equal(response.status, 403);
  assert.equal(forwarded, 0);
  assert.equal(calls.stub, 0);
});

function lifecycleWorldEnv(tenantState: string) {
  const forwarded: string[] = [];
  const { env, calls } = makeEnv(
    {},
    registryDb((bindingId) => ({
      binding_id: bindingId,
      binding_status: "active",
      account_state: "active",
      tenant_state: tenantState,
      tenant_jurisdiction: "us",
    })),
  );
  const worldEnv = Object.assign(env, {
    WORLD_SESSION_SERVICE: {
      async fetch(request: Request): Promise<Response> {
        forwarded.push(`${request.method} ${new URL(request.url).pathname}`);
        return new Response("world service");
      },
    },
    WORLD_CALLER_CONTEXT_SECRET: WORLD_CALLER_CONTEXT_SECRET,
    WORLD_CALLER_CONTEXT_ISSUER: WORLD_CALLER_CONTEXT_ISSUER,
    WORLD_CALLER_CONTEXT_AUDIENCE: WORLD_CALLER_CONTEXT_AUDIENCE,
  });
  return { worldEnv, calls, forwarded };
}

test("HTTPS world session fallback keeps lifecycle reads open but gates mutations", async () => {
  for (const tenantState of ["suspended", "export_only"]) {
    const { worldEnv, calls, forwarded } = lifecycleWorldEnv(tenantState);
    for (const method of ["POST", "DELETE"] as const) {
      const response = await worker.fetch(
        front(`/id/session/${tenantState}`, { method, body: method === "POST" ? "batch" : undefined }),
        worldEnv,
      );
      assert.equal(response.status, 403, `${tenantState} blocks ${method}`);
    }
    const stream = await worker.fetch(front(`/id/session/${tenantState}/stream`), worldEnv);
    assert.equal(stream.status, 200, `${tenantState} preserves read-only SSE`);
    assert.deepEqual(forwarded, [`GET /id/session/${tenantState}/stream`]);
    assert.equal(calls.stub, 0);
  }

  const deleting = lifecycleWorldEnv("deleted");
  const refused = await worker.fetch(front("/id/session/deleted/stream"), deleting.worldEnv);
  assert.equal(refused.status, 403, "deleting tenants refuse even fallback reads");
  assert.deepEqual(deleting.forwarded, []);
  assert.equal(deleting.calls.stub, 0);
});

function fakeWorldBucket() {
  return {
    ...fakeBucket(),
    async list() {
      return { objects: [], truncated: false };
    },
  };
}

test("GET /v1/capabilities reports unconfigured vs configured state without auth or secret leakage (oracle: #28660)", async () => {
  const secretToken = "super-secret-migration-token-value";
  const signedUrlSecret = "super-secret-r2-signed-url-key";
  const callerSecret = "super-secret-front-door-bearer-token";
  const pubCapKey = "super-secret-publication-capability-key";
  const cdnUrl = "https://cdn-private-internal.example.invalid/assets";
  const env = {
    USERS: {
      jurisdiction() {
        return this;
      },
      idFromName(name: string) {
        return { name };
      },
      get() {
        return { fetch: async () => new Response("ok") };
      },
    },
    TENANT_OPS: {
      jurisdiction() {
        return this;
      },
      idFromName(name: string) {
        return { name };
      },
      get() {
        return { fetch: async () => new Response("ok") };
      },
    },
    PUBLIC_PLANE: {
      jurisdiction() {
        return this;
      },
      idFromName(name: string) {
        return { name };
      },
      get() {
        return { fetch: async () => new Response("ok") };
      },
    },
    TENANCY_DB: registryDb(),
    BLOBS_US: fakeBucket(),
    WORLD_BLOBS_US: fakeWorldBucket(),
    BLOBS_EU: fakeBucket(),
    WORLD_BLOBS_EU: fakeWorldBucket(),
    MIGRATION_OPERATOR_TOKEN: secretToken,
    R2_SIGNED_URL_SECRET: signedUrlSecret,
    PUBLICATION_CAPABILITY_KEY: pubCapKey,
    ASSET_CDN_BASE_URL: cdnUrl,
    // Omit FRONT_DOOR_CALLERS, TENANT_WORKERS, *_FEDRAMP, and QUEUES to mirror live unprovisioned tiers.
  };

  const res = await worker.fetch(new Request("https://hosted.example/v1/capabilities"), env as never);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "application/json");
  assert.equal(res.headers.get("cache-control"), "no-store");
  const raw = await res.text();
  for (const leaked of [
    secretToken,
    signedUrlSecret,
    callerSecret,
    pubCapKey,
    cdnUrl,
    "234b866b99ce2b142d7963d8d139cbfa",
  ]) {
    assert.ok(!raw.includes(leaked), `response must not leak ${leaked}`);
  }
  const body = JSON.parse(raw) as Record<string, any>;
  assert.equal(body.schema, "id-hosted-worker/capabilities/v1");
  assert.equal(body.overall, "fail_closed");
  assert.equal(body.fail_closed, true);
  assert.deepEqual(body.available_jurisdictions, ["us", "eu"]);
  assert.deepEqual(body.unavailable_jurisdictions, ["fedramp"]);
  assert.equal(body.jurisdictions.fedramp.user_blobs.status, "unconfigured");
  assert.equal(body.jurisdictions.fedramp.user_blobs.known_entitlement_code, 10003);
  assert.equal(body.jurisdictions.fedramp.world_blobs.known_entitlement_code, 10003);
  assert.equal(body.bindings.tenant_workers.status, "unconfigured");
  assert.equal(body.bindings.tenant_workers.known_entitlement_code, 10121);
  assert.equal(body.bindings.tenancy_db.status, "available");
  assert.equal(body.bindings.queues.status, "unconfigured");
  assert.equal(body.auth.front_door_callers.status, "unconfigured");
  assert.equal(body.auth.front_door_callers.reason, "front_door_auth_unconfigured");
  assert.equal(body.auth.migration_operator.status, "available");
  assert.equal(body.secrets_and_urls.asset_cdn_base_url.status, "available");
  assert.equal(body.secrets_and_urls.r2_signed_url_secret.status, "available");
  assert.equal(body.secrets_and_urls.publication_capability_key.status, "available");

  // HEAD returns identical status/headers with empty body; POST is rejected 405.
  const head = await worker.fetch(
    new Request("https://hosted.example/v1/capabilities", { method: "HEAD" }),
    env as never,
  );
  assert.equal(head.status, 200);
  assert.equal(head.headers.get("cache-control"), "no-store");
  assert.equal(await head.text(), "");
  const post = await worker.fetch(
    new Request("https://hosted.example/v1/capabilities", { method: "POST" }),
    env as never,
  );
  assert.equal(post.status, 405);
  assert.equal(post.headers.get("allow"), "GET, HEAD");
  assert.equal(post.headers.get("cache-control"), "no-store");
});

test("GET /v1/capabilities does not expose caller directory entries or alter 503 fail-closed routes (oracle: #28660)", async () => {
  const { env } = makeEnv();
  const res = await worker.fetch(new Request("https://hosted.example/v1/capabilities"), env as never);
  assert.equal(res.status, 200);
  const raw = await res.text();
  assert.ok(!raw.includes(CALLER_TOKEN), "must not leak caller bearer token");
  assert.ok(!raw.includes(A), "must not leak caller bindingId");
  assert.ok(!raw.includes("size"), "must not leak caller directory count");

  const emptyEnv = {
    USERS: env.USERS,
    TENANT_OPS: env.USERS,
    TENANCY_DB: registryDb(),
    BLOBS_US: fakeBucket(),
    WORLD_BLOBS_US: fakeWorldBucket(),
  };
  const smoke = await worker.fetch(new Request("https://hosted.example/v1/objects/smoke"), emptyEnv as never);
  assert.equal(smoke.status, 503);
  assert.deepEqual(await smoke.json(), {
    error: "front_door_auth_unconfigured",
    message: "no front-door caller directory is configured; failing closed",
  });

  const mig = await worker.fetch(
    new Request("https://hosted.example/v1/internal/migrations/status"),
    emptyEnv as never,
  );
  assert.equal(mig.status, 503);
  assert.deepEqual(await mig.json(), {
    error: "migration_operator_disabled",
    message: "migration operator route is disabled",
  });

  // Per-tenant WFP scripts must not serve front-door diagnostics.
  const tenantScript = await worker.fetch(new Request("https://hosted.example/v1/capabilities"), {
    ...emptyEnv,
    TENANT_DB_ID: "00000000-0000-4000-8000-000000000001",
  } as never);
  assert.equal(tenantScript.status, 503);
  assert.equal(((await tenantScript.json()) as { error: string }).error, "tenant_worker_mismatch");
});

test("the registry and migration directory reads start together", async () => {
  const started: string[] = [];
  let registryAnswered = false;
  const tenancyDb: TenancyDatabase = {
    prepare(_query: string) {
      return {
        bind(bindingId: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              started.push("registry");
              // Answer only once the next turn has run: a front door
              // that waited for this read before asking the directory
              // would show the directory starting after it.
              await new Promise((r) => setTimeout(r, 5));
              registryAnswered = true;
              return {
                binding_id: bindingId,
                binding_status: "active",
                account_state: "active",
                tenant_jurisdiction: "us",
              } as unknown as T;
            },
          };
        },
      };
    },
  };
  const projection = migrationProjection({
    subject_key: "subject-1",
    binding_id: A,
    jurisdiction: "us",
    jurisdiction_pending: null,
    migration_id: null,
    phase: "stable",
    routing_epoch: 0,
  });
  const directory: HostedDirectoryDatabase = {
    prepare(query: string) {
      const inner = projection.prepare(query);
      return {
        bind(...values: Array<string | number | null>) {
          const bound = inner.bind(...values);
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              started.push(registryAnswered ? "directory-after" : "directory");
              return await bound.first<T>();
            },
            all: bound.all,
          };
        },
      };
    },
  } as HostedDirectoryDatabase;
  const { env, calls } = makeEnv({}, tenancyDb);
  const response = await worker.fetch(front("/v1/state"), { ...env, HOSTED_DIRECTORY: directory } as never);
  assert.equal(response.status, 200);
  assert.equal(calls.stub, 1);
  assert.deepEqual(started.sort(), ["directory", "directory", "registry"]);
});

test("a refused registry read does not leave the directory read unhandled", async () => {
  const rejections: unknown[] = [];
  const onRejection = (e: unknown) => rejections.push(e);
  process.on("unhandledRejection", onRejection);
  try {
    const { env, calls } = makeEnv(
      {},
      registryDb(() => null),
    );
    const failing: HostedDirectoryDatabase = {
      prepare() {
        return {
          bind() {
            return {
              async first(): Promise<never> {
                throw new Error("directory offline");
              },
              async all(): Promise<never> {
                throw new Error("directory offline");
              },
            };
          },
        };
      },
    } as unknown as HostedDirectoryDatabase;
    const response = await worker.fetch(front("/v1/state"), { ...env, HOSTED_DIRECTORY: failing } as never);
    assert.equal(response.status, 403);
    assert.equal(((await response.json()) as { error: string }).error, "registry_binding_missing");
    assert.equal(calls.stub, 0);
    await new Promise((r) => setTimeout(r, 5));
    assert.deepEqual(rejections, []);
  } finally {
    process.off("unhandledRejection", onRejection);
  }
});

test("the front door parses its caller directory once per isolate, not per request", async () => {
  const { clearFrontDoorCallerCache, frontDoorCallerCacheStats } = await import("../src/front-door-auth.ts");
  clearFrontDoorCallerCache();
  const { env } = makeEnv();
  for (let i = 0; i < 3; i++) assert.equal((await worker.fetch(front("/v1/state"), env)).status, 200);
  const stats = frontDoorCallerCacheStats();
  assert.equal(stats.misses, 1);
  assert.equal(stats.hits, 2);
});

const graphContext = {
  GRAPH_CALLER_CONTEXT_SECRET: "fixture-graph-secret-do-not-use-in-production",
  GRAPH_CALLER_CONTEXT_ISSUER: "https://hosted.example",
  GRAPH_CALLER_CONTEXT_AUDIENCE: "graph-session-service",
};
const pairId = "d".repeat(64);
const graphHeaders = { upgrade: "websocket", "x-id-graph-pair": pairId };

function graphEnv(vars: Record<string, string> = {}) {
  const tenant: { tenant_state: string | null; tenant_jurisdiction: string | null } = {
    tenant_state: "active",
    tenant_jurisdiction: "us",
  };
  const db = registryDb((bindingId) => ({
    binding_id: bindingId,
    binding_status: "active",
    account_state: "active",
    ...tenant,
  }));
  return { ...makeEnv(vars, db), tenant };
}

test("graph capabilities agree with both upgrade gates without disclosing settings or probing services", async () => {
  const { env, calls } = graphEnv();
  let forwarded = 0;
  const service = {
    async fetch() {
      forwarded++;
      return new Response("private service refusal", { status: 409 });
    },
  };
  const world = {
    WORLD_SESSION_SERVICE: service,
    WORLD_CALLER_CONTEXT_SECRET,
    WORLD_CALLER_CONTEXT_ISSUER,
    WORLD_CALLER_CONTEXT_AUDIENCE,
  };
  const configured = { ...graphContext, GRAPH_SESSION_SERVICE: service };
  const scenarios = [
    [{}, "unconfigured", "unconfigured"],
    [graphContext, "unconfigured", "available"],
    [{ GRAPH_SESSION_SERVICE: service }, "available", "unconfigured"],
    [{ ...configured, GRAPH_SESSION_SERVICE: { fetch: 42 } }, "misconfigured", "available"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_SECRET: undefined }, "available", "misconfigured"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_SECRET: " ".repeat(32) }, "available", "misconfigured"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_SECRET: WORLD_CALLER_CONTEXT_SECRET }, "available", "misconfigured"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_AUDIENCE: WORLD_CALLER_CONTEXT_AUDIENCE }, "available", "misconfigured"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_ISSUER: WORLD_CALLER_CONTEXT_ISSUER }, "available", "available"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_SECRET: "é".repeat(15) + "a" }, "available", "misconfigured"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_ISSUER: 42 }, "available", "misconfigured"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_AUDIENCE: "   " }, "available", "misconfigured"],
    [{ ...configured, GRAPH_CALLER_CONTEXT_SECRET: "é".repeat(16) }, "available", "available"],
    [configured, "available", "available"],
  ] as const;
  for (const [settings, binding, context] of scenarios) {
    const target = { ...env, ...world, ...settings } as never;
    const before = forwarded;
    const response = await worker.fetch(new Request("https://hosted.example/v1/capabilities"), target);
    assert.equal(response.status, 200);
    assert.equal(response.headers.get("cache-control"), "no-store");
    const raw = await response.text();
    for (const marker of [...Object.values(graphContext), "é", CALLER_TOKEN, A, WORLD_CALLER_CONTEXT_SECRET]) {
      assert.ok(!raw.includes(marker));
    }
    const report = JSON.parse(raw);
    assert.equal(report.auth.front_door_callers.status, "available");
    assert.equal(report.auth.world_caller_context.status, "available");
    assert.equal(report.bindings.world_session_service.status, "available");
    assert.equal(report.bindings.graph_session_service.status, binding);
    assert.equal(report.bindings.graph_session_service.fail_closed, binding !== "available");
    assert.equal(report.auth.graph_caller_context.status, context);
    assert.equal(report.auth.graph_caller_context.fail_closed, context !== "available");
    assert.equal(forwarded, before);
    const ready = binding === "available" && context === "available";
    for (const channel of ["data", "control"]) {
      const upgrade = await worker.fetch(front("/ws/graph/" + channel, { headers: graphHeaders }), target);
      assert.equal(upgrade.status, ready ? 409 : 503);
      assert.equal((await upgrade.json()).error, ready ? "graph_session_stale" : "graph_session_unavailable");
    }
    assert.equal(forwarded, before + (ready ? 2 : 0));
  }
  assert.equal(calls.stub, 0);
});

test("graph audience and key remain dedicated during partial world provisioning", async () => {
  // Oracle: both upgrades and the redacted report make the same decision
  // before forwarding, regardless of the other service's readiness.
  const { env } = graphEnv();
  let forwarded = 0;
  const service = {
    async fetch() {
      forwarded++;
      return new Response(null, { status: 409 });
    },
  };
  const partial = [
    { WORLD_CALLER_CONTEXT_SECRET: graphContext.GRAPH_CALLER_CONTEXT_SECRET },
    { WORLD_CALLER_CONTEXT_AUDIENCE: " " + graphContext.GRAPH_CALLER_CONTEXT_AUDIENCE + " " },
    // Different JS strings with the same UTF-8 encoding.
    { WORLD_CALLER_CONTEXT_SECRET: "a".repeat(32) + "\ud800", GRAPH_CALLER_CONTEXT_SECRET: "a".repeat(32) + "\ufffd" },
  ];
  for (const settings of partial) {
    const target = { ...env, ...graphContext, GRAPH_SESSION_SERVICE: service, ...settings };
    const report = await worker.fetch(new Request("https://hosted.example/v1/capabilities"), target);
    const raw = await report.text();
    const entry = JSON.parse(raw).auth.graph_caller_context;
    assert.equal(entry.status, "misconfigured");
    assert.equal(entry.reason, "graph_caller_context_misconfigured");
    assert.equal(entry.fail_closed, true);
    assert.ok(!raw.includes("a".repeat(32)));
    for (const channel of ["data", "control"]) {
      const result = await worker.fetch(front("/ws/graph/" + channel, { headers: graphHeaders }), target);
      assert.equal(result.status, 503);
      assert.equal((await result.json()).error, "graph_session_unavailable");
    }
    assert.equal(forwarded, 0);
  }
});

test("both graph upgrades carry a fresh scoped principal and only the admitted headers", async () => {
  const forwarded: Request[] = [];
  const base = graphEnv();
  const switched = { status: 101, webSocket: {} } as unknown as Response;
  const env = {
    ...base.env,
    ...graphContext,
    GRAPH_SESSION_SERVICE: {
      async fetch(request: Request) {
        forwarded.push(request);
        return switched;
      },
    },
  };
  for (const channel of ["data", "control"]) {
    const path = "/ws/graph/" + channel;
    const response = await worker.fetch(
      front(path, {
        headers: {
          ...graphHeaders,
          cookie: "local",
          "x-iroh-id": "untrusted",
          "x-id-binding": "injected",
          [WORLD_CALLER_CONTEXT_HEADER]: "spoofed",
        },
      }),
      env,
    );
    assert.equal(response, switched);
    const req = forwarded.at(-1)!;
    assert.equal(req.url, "https://graph-session.internal" + path);
    assert.equal(req.redirect, "manual");
    assert.equal(req.headers.get("x-id-graph-pair"), pairId);
    assert.deepEqual(
      [...req.headers.keys()].sort(),
      ["upgrade", "x-id-graph-pair", WORLD_CALLER_CONTEXT_HEADER].sort(),
    );
    const token = req.headers.get(WORLD_CALLER_CONTEXT_HEADER)!;
    const config = {
      secret: new TextEncoder().encode(graphContext.GRAPH_CALLER_CONTEXT_SECRET),
      issuer: graphContext.GRAPH_CALLER_CONTEXT_ISSUER,
      audience: graphContext.GRAPH_CALLER_CONTEXT_AUDIENCE,
    };
    const now = Math.floor(Date.now() / 1000);
    const verified = await verifyWorldCallerContext(token, config, now);
    assert.equal(verified?.bindingId, A);
    assert.equal(verified?.jurisdiction, "us");
    assert.equal(await verifyWorldCallerContext(token, { ...config, audience: "world-service" }, now), null);
  }
  assert.equal(forwarded.length, 2);
  assert.equal(base.calls.stub, 0);
});

test("graph joins reject overrides, missing grants and unavailable bindings before either upgrade", async () => {
  const { env, calls } = graphEnv();
  let count = 0;
  const bound = {
    ...env,
    ...graphContext,
    GRAPH_SESSION_SERVICE: {
      async fetch() {
        count++;
        return new Response("unexpected");
      },
    },
  };
  const path = "/ws/graph/data";
  const join = () => front(path, { headers: graphHeaders });
  const anon = join();
  anon.headers.delete("authorization");
  assert.equal((await worker.fetch(anon, bound)).status, 401);
  assert.equal((await worker.fetch(join(), env)).status, 503);
  assert.equal((await worker.fetch(join(), { ...bound, GRAPH_CALLER_CONTEXT_SECRET: undefined })).status, 503);
  for (const bad of [
    front("/ws/graph/other", { headers: graphHeaders }),
    front(path + "?caller=other", { headers: graphHeaders }),
    front(path, { method: "POST", headers: graphHeaders }),
    front(path, { headers: { upgrade: "websocket" } }),
    front(path, { headers: { ...graphHeaders, "x-id-graph-pair": "invalid" } }),
    front(path),
  ])
    assert.equal((await worker.fetch(bad, bound)).status, 404);
  assert.equal(count, 0);
  assert.equal(calls.stub, 0);
});

test("graph sockets recheck lifecycle on each half even with the registry cache enabled", async () => {
  let calls = 0;
  const base = graphEnv({ REGISTRY_CACHE_TTL_MS: "30000" });
  const env = {
    ...base.env,
    ...graphContext,
    GRAPH_SESSION_SERVICE: {
      async fetch() {
        calls++;
        return new Response("backend detail", { status: 409 });
      },
    },
  };
  const request = (part: string) => worker.fetch(front("/ws/graph/" + part, { headers: graphHeaders }), env);
  const refused = await request("control");
  assert.equal(refused.status, 409);
  assert.equal(((await refused.json()) as { error: string }).error, "graph_session_stale");
  for (const state of ["suspended", "export_only", "deleting", "deleted"]) {
    base.tenant.tenant_state = state;
    assert.equal((await request("data")).status, 403);
    assert.equal((await request("control")).status, 403);
  }
  for (const [state, jurisdiction] of [
    [null, null],
    [null, "us"],
    ["requested", "us"],
    ["db_creating", "us"],
    ["db_ready", "us"],
    ["failed", "us"],
    ["unknown", "us"],
    ["active", null],
    ["active", "eu"],
  ] as const) {
    base.tenant.tenant_state = state;
    base.tenant.tenant_jurisdiction = jurisdiction;
    for (const part of ["data", "control"]) {
      const denied = await request(part);
      assert.equal(denied.status, 403);
      const expected = jurisdiction === "eu" ? "registry_jurisdiction_mismatch" : "graph_tenant_unavailable";
      assert.equal(((await denied.json()) as { error: string }).error, expected);
    }
  }
  assert.equal(calls, 1);
  base.tenant.tenant_state = "active";
  base.tenant.tenant_jurisdiction = "us";
  assert.equal((await request("data")).status, 409);
  assert.equal(calls, 2);
  assert.equal(base.calls.stub, 0);
});

test("a graph service failure cannot disclose the caller context or redirect the editor", async () => {
  const base = graphEnv();
  for (const status of [200, 302, 403, 404, 409, 500]) {
    const env = {
      ...base.env,
      ...graphContext,
      GRAPH_SESSION_SERVICE: {
        async fetch() {
          return new Response("internal detail", { status, headers: { location: "https://other.example" } });
        },
      },
    };
    const result = await worker.fetch(front("/ws/graph/data", { headers: graphHeaders }), env);
    assert.equal(result.status, [403, 404, 409].includes(status) ? status : 503);
    assert.equal(result.headers.has("location"), false);
    assert.ok(!(await result.text()).includes("internal detail"));
  }
  assert.equal(base.calls.stub, 0);
});
