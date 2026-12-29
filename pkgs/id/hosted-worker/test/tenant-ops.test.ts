// E2 of #9083 (issue #12797): the TenantOpsDO provisioning state
// machine.
//
// Oracle: the hosted-tenancy design record
// (doc/2026-11-17T16-55-00Z_design_hosted-tenancy-architecture)
// section 4 (the lifecycle: transitions, who may do each step,
// intent-first creation, two-phase deletion) and section 11
// item 2 ("tests prove concurrent sign-ups create one database").
//
// Harness style follows test/bridge-do.test.ts: the DO class is
// constructed directly over a fake state whose SQL storage is a
// real node:sqlite database — here with the actual tenancy
// migrations applied (the same files test/tenancy-schema.test.ts
// pins), so the machine is exercised against the real E1 schema,
// never a copy of it. The Turso provider is a fake implementing
// the idempotency contract the design requires of it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import {
  HDR_ACTOR_ID,
  HDR_ACTOR_ROLE,
  HDR_TRIGGER,
  MAX_CREATE_ATTEMPTS,
  ProviderError,
  TenantOpsDO,
  provisioningRequestId,
  type TenantDatabaseHandle,
  type TenantDatabaseProvider,
} from "../src/tenant-ops.ts";
import { TenancyRegistry } from "../src/tenancy-registry.ts";
import { MIGRATED_TABLES } from "../src/migration-snapshot.ts";
import { transferTenantWorkerState } from "../src/tenant-worker-transfer.ts";
import { FailClosed } from "../src/routing.ts";
import { HDR_BINDING, HDR_CSE, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";
import hostedWorker from "../src/worker.ts";
import { tenantWorkerScriptName } from "../src/tenant-worker-binding.ts";

const here = dirname(fileURLToPath(import.meta.url));
const migrationsDir = join(here, "..", "tenancy", "migrations");

const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OTHER_BINDING = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ACCOUNT = "acct-1";
const T0 = "2026-11-24T00:00:00.000Z";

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

class FakeProvider implements TenantDatabaseProvider {
  byRequest = new Map<string, TenantDatabaseHandle>();
  createCalls = 0;
  dropCalls: string[] = [];
  createDelayMs = 0;
  /** The backend each createDatabase intent named. */
  backends: string[] = [];
  /** Hand out D1-shaped handles: an id and no endpoint. */
  d1 = false;
  /** Test script for createDatabase; return null to fall through
   * to the default idempotent create. */
  onCreate: ((intent: { requestId: string }) => Promise<TenantDatabaseHandle | null>) | null = null;
  private seq = 0;

  async createDatabase(intent: { requestId: string; backend?: string }): Promise<TenantDatabaseHandle> {
    this.createCalls++;
    if (intent.backend !== undefined) this.backends.push(intent.backend);
    if (this.createDelayMs > 0) await new Promise((r) => setTimeout(r, this.createDelayMs));
    if (this.onCreate !== null) {
      const scripted = await this.onCreate(intent);
      if (scripted !== null) return scripted;
    }
    return this.register(intent.requestId);
  }

  register(requestId: string): TenantDatabaseHandle {
    const existing = this.byRequest.get(requestId);
    if (existing) return existing;
    this.seq++;
    const handle: TenantDatabaseHandle = this.d1
      ? { dbId: `d1-${this.seq}` }
      : { dbId: `db-${this.seq}`, dbUrl: `https://db-${this.seq}.turso.io` };
    this.byRequest.set(requestId, handle);
    return handle;
  }

  async findDatabase(requestId: string): Promise<TenantDatabaseHandle | null> {
    return this.byRequest.get(requestId) ?? null;
  }

  async dropDatabase(dbId: string): Promise<void> {
    this.dropCalls.push(dbId);
    for (const [requestId, handle] of this.byRequest) {
      if (handle.dbId === dbId) this.byRequest.delete(requestId);
    }
  }
}

function makeOps(
  db: DatabaseSync,
  env: Record<string, unknown> = {},
  binding: string = BINDING,
  jurisdiction?: string,
) {
  const state = {
    id: jurisdiction === undefined ? { name: binding } : { name: binding, jurisdiction },
    storage: { sql: fakeSql(db) },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
  };
  return new TenantOpsDO(state as never, { TENANCY_DB: fakeTenancyDb(db), ...env } as never);
}

function seedBinding(db: DatabaseSync, status = "active", binding: string = BINDING) {
  db.prepare(
    "INSERT OR IGNORE INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, ?, 'active', 'standard')",
  ).run(ACCOUNT, "provider-subject-1", T0);
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, ?, 'iroh-public-key', ?, ?, NULL)",
  ).run(binding, ACCOUNT, status, T0);
}

interface Actor {
  role: string;
  id: string;
  trigger?: string;
}
const OWNER: Actor = { role: "owner", id: BINDING };
const PLATFORM: Actor = { role: "platform", id: "tenant-ops" };
const OPERATOR: Actor = { role: "operator", id: "operator-1" };
const ABUSE: Actor = { role: "trigger", id: "abuse", trigger: "abuse" };
const CEILING: Actor = { role: "trigger", id: "ceiling", trigger: "ceiling" };

async function call(
  ops: TenantOpsDO,
  method: string,
  path: string,
  actor: Actor | null,
  body?: Record<string, unknown>,
): Promise<{ status: number; body: Record<string, unknown> }> {
  const headers = new Headers();
  if (actor !== null) {
    headers.set(HDR_ACTOR_ROLE, actor.role);
    headers.set(HDR_ACTOR_ID, actor.id);
    if (actor.trigger !== undefined) headers.set(HDR_TRIGGER, actor.trigger);
  }
  const res = await ops.fetch(
    new Request("https://do" + path, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    }),
  );
  return { status: res.status, body: (await res.json()) as Record<string, unknown> };
}

const post = (ops: TenantOpsDO, path: string, actor: Actor | null, body?: Record<string, unknown>) =>
  call(ops, "POST", path, actor, body ?? {});

function tenantRow(db: DatabaseSync, binding: string = BINDING) {
  return db.prepare("SELECT * FROM tenant_db WHERE tenant_id = ?").get(binding) as Record<string, unknown> | undefined;
}

/** Drive a tenant to `active` the §4 way; returns the provider. */
async function provisionedToActive(db: DatabaseSync, ops: TenantOpsDO) {
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  await post(ops, "/v1/tenant/provision", PLATFORM);
  await post(ops, "/v1/tenant/bootstrap-observed", PLATFORM, { schemaVersion: 3 });
  const res = await post(ops, "/v1/tenant/activate", PLATFORM);
  assert.equal(res.body.state, "active");
}

// Oracle: #20353's platform path must freeze the old UserDO, verify the
// imported digest and activation, then publish central dispatch readiness.
test("tenant Worker upload transfers state and publishes readiness only after activation", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const databaseId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const provider = new FakeProvider();
  provider.onCreate = async () => ({ dbId: databaseId });
  const uploads: Array<Record<string, unknown>> = [];
  const calls: string[] = [];
  const migrationId = `tenant-worker-${databaseId}`;
  const tables = Object.fromEntries(MIGRATED_TABLES.map((name) => [name, []]));
  let sourceFence: Record<string, unknown> | null = null;
  let epochFloor = 0;
  let staged: Record<string, unknown> | null = null;
  let activated: Record<string, unknown> | null = null;
  const reply = (body: unknown) =>
    new Response(JSON.stringify(body), { headers: { "content-type": "application/json" } });
  const sourceFetch = async (req: Request) => {
    const path = new URL(req.url).pathname;
    calls.push(`source:${path}`);
    if (path === "/v1/state") {
      return reply({ binding_id: BINDING, jurisdiction: "eu", client_side_encryption: false, schema_version: 5 });
    }
    const body = req.method === "POST" ? ((await req.json()) as Record<string, unknown>) : {};
    if (path === "/v1/migration/fence") return reply({ fence: sourceFence, epoch_floor: epochFloor });
    if (path === "/v1/migration/freeze") {
      sourceFence = { migration_id: body.migration_id, routing_epoch: body.routing_epoch, state: "frozen" };
      return reply({ acknowledged: true });
    }
    if (path === "/v1/migration/snapshot") {
      return reply({
        v: 1,
        migration_id: body.migration_id,
        routing_epoch: body.routing_epoch,
        binding_id: BINDING,
        client_side_encryption: false,
        schema_version: 5,
        watermark: 0,
        tables,
        digest: "c".repeat(64),
      });
    }
    if (path === "/v1/migration/unfreeze") {
      sourceFence = null;
      epochFloor = Number(body.routing_epoch);
      return reply({ fence: null });
    }
    if (path === "/v1/migration/seal") {
      sourceFence = { migration_id: body.migration_id, routing_epoch: body.routing_epoch, state: "sealed" };
      epochFloor = Number(body.routing_epoch);
      return reply({ fence: sourceFence });
    }
    return new Response("not found", { status: 404 });
  };
  const targetFetch = async (req: Request) => {
    const path = new URL(req.url).pathname;
    calls.push(`target:${path}`);
    if (path === "/v1/migration/target") return reply({ staged, activated });
    const body = (await req.json()) as Record<string, unknown>;
    if (path === "/v1/migration/import") {
      staged = {
        migration_id: body.migration_id,
        routing_epoch: body.routing_epoch,
        digest: body.digest,
        watermark: body.watermark,
      };
      return reply({ staged, idempotent: false });
    }
    if (path === "/v1/migration/activate") {
      activated = {
        migration_id: body.migration_id,
        routing_epoch: body.routing_epoch,
        digest: staged?.digest,
        tenant_database_id: body.tenant_database_id,
      };
      return reply({ activated, idempotent: false });
    }
    return new Response("not found", { status: 404 });
  };
  const users = {
    jurisdiction: () => ({ idFromName: (name: string) => name, get: () => ({ fetch: sourceFetch }) }),
  };
  const workers = { get: () => ({ fetch: targetFetch }) };
  const ops = makeOps(db, {
    TENANT_DB_PROVIDER: provider,
    USERS: users,
    TENANT_WORKERS: workers,
    TENANT_WORKER_UPLOADER: {
      async moduleDigest() {
        return "a".repeat(64);
      },
      async upload(intent: Record<string, unknown>) {
        uploads.push(intent);
        return { ...intent, scriptName: `tenant-d1-${databaseId}`, moduleDigest: "a".repeat(64) };
      },
    },
  });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "eu" });
  await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal((await post(ops, "/v1/tenant/worker/upload", OWNER)).status, 403);
  assert.equal(uploads.length, 0);
  const response = await post(ops, "/v1/tenant/worker/upload", PLATFORM, {
    tenantId: OTHER_BINDING,
    databaseId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
    jurisdiction: "us",
  });
  assert.equal(response.status, 200);
  assert.deepEqual(uploads, [{ tenantId: BINDING, databaseId, jurisdiction: "eu" }]);
  assert.equal(response.body.activated, true);
  assert.ok(calls.indexOf("target:/v1/migration/activate") < calls.indexOf("source:/v1/migration/seal"));
  const activation = (await new TenancyRegistry(fakeTenancyDb(db)).binding(BINDING))?.tenantWorkerActivation;
  assert.equal(activation?.databaseId, databaseId);
  assert.equal(activation?.stateDigest, "c".repeat(64));
  assert.equal(tenantRow(db)?.state, "db_ready");
  assert.equal(
    db.prepare("SELECT value FROM ops_meta WHERE name = 'tenant_worker_uploaded'").get() !== undefined,
    true,
  );
  assert.equal(
    (await post(ops, "/v1/tenant/worker/upload", PLATFORM)).status,
    200,
    "retry uses the same deterministic upload",
  );
  assert.deepEqual(uploads[1], uploads[0]);
});

// Oracle: #20353's retained-state/isolation acceptance: each activated
// tenant keeps its own KV, blob references and request meter; the other
// tenant's blob remains inaccessible despite sharing the same R2 bucket.
test("two tenant Workers retain real UserDO state across upload and never cross-serve it", async (t) => {
  const databaseIds = ["aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"];
  const tenantIds = [BINDING, OTHER_BINDING];
  const tokens = ["caller-a", "caller-b"];
  const db = freshTenancyDb();
  t.after(() => db.close());
  seedBinding(db, "active", tenantIds[0]);
  db.prepare(
    "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES ('acct-2', 'provider-subject-2', NULL, ?, 'active', 'standard')",
  ).run(T0);
  db.prepare(
    "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, 'acct-2', 'iroh-public-key-2', 'active', ?, NULL)",
  ).run(tenantIds[1], T0);
  const bucketObjects = new Map<string, Uint8Array>();
  const bucket = {
    async head(key: string) {
      const bytes = bucketObjects.get(key);
      return bytes ? { size: bytes.byteLength } : null;
    },
    async get(key: string) {
      const bytes = bucketObjects.get(key);
      return bytes ? { size: bytes.byteLength, body: new Blob([bytes]).stream() } : null;
    },
    async put(key: string, value: Uint8Array) {
      bucketObjects.set(key, value);
    },
    async delete(key: string) {
      bucketObjects.delete(key);
    },
  };
  const makeUser = (binding: string, databaseId?: string) => {
    const userDb = new DatabaseSync(":memory:");
    t.after(() => userDb.close());
    const user = new UserDO(
      {
        id: { name: binding, jurisdiction: "us" },
        storage: { sql: fakeSql(userDb) },
        blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
      } as never,
      {
        BLOBS_US: bucket,
        USER_REQUEST_CEILING: "100",
        ...(databaseId === undefined ? {} : { TENANT_DB_ID: databaseId }),
      } as never,
    );
    return user;
  };
  const sources = new Map(tenantIds.map((tenantId) => [tenantId, makeUser(tenantId)]));
  const targets = new Map<string, UserDO>();
  const users = {
    jurisdiction(_jurisdiction: string) {
      return {
        idFromName(name: string) {
          return name;
        },
        get(name: string) {
          return { fetch: (req: Request) => sources.get(name)!.fetch(req) };
        },
      };
    },
  };
  const workers = {
    get(scriptName: string) {
      const databaseId = scriptName.slice("tenant-d1-".length);
      let target = targets.get(scriptName);
      if (!target) {
        const tenantId = tenantIds[databaseIds.indexOf(databaseId)];
        target = makeUser(tenantId, databaseId);
        targets.set(scriptName, target);
      }
      const namespace = {
        jurisdiction(jurisdiction: string) {
          assert.equal(jurisdiction, "us");
          return namespace;
        },
        idFromName(bindingId: string) {
          return bindingId;
        },
        get(bindingId: string) {
          assert.equal(bindingId, tenantIds[databaseIds.indexOf(databaseId)]);
          return { fetch: (req: Request) => target!.fetch(req) };
        },
      };
      return {
        fetch: (req: Request) =>
          hostedWorker.fetch(req, {
            TENANT_DB_ID: databaseId,
            TENANT_DB: {}, // Data-plane D1 operations are outside this retained UserDO read regression.
            USERS: namespace,
          } as never),
      };
    },
  };
  const provider = new FakeProvider();
  provider.d1 = true;
  provider.onCreate = async () => ({ dbId: databaseIds[provider.createCalls - 1] });
  const opsEnv = {
    TENANT_DB_PROVIDER: provider,
    USERS: users,
    TENANT_WORKERS: workers,
    TENANT_WORKER_UPLOADER: {
      async moduleDigest() {
        return "a".repeat(64);
      },
      async upload(intent: { tenantId: string; databaseId: string; jurisdiction: string }) {
        return {
          ...intent,
          scriptName: tenantWorkerScriptName(intent.databaseId),
          moduleDigest: "a".repeat(64),
        };
      },
    },
  };
  const requestUser = (user: UserDO, binding: string, path: string, method = "GET", body?: string) =>
    user.fetch(
      new Request(`https://user.example${path}`, {
        method,
        headers: { [HDR_BINDING]: binding, [HDR_JURISDICTION]: "us", [HDR_ROUTED]: "restricted" },
        ...(body === undefined ? {} : { body }),
      }),
    );
  const blobBytes = [new TextEncoder().encode("tenant-a-blob"), new TextEncoder().encode("tenant-b-blob")];
  const blobHashes: string[] = [];
  for (let index = 0; index < tenantIds.length; index++) {
    const tenantId = tenantIds[index];
    const source = sources.get(tenantId)!;
    assert.equal((await requestUser(source, tenantId, "/v1/kv/shared-key", "PUT", `value-${index}`)).status, 200);
    const uploadedBlob = await requestUser(
      source,
      tenantId,
      "/v1/blobs",
      "PUT",
      new TextDecoder().decode(blobBytes[index]),
    );
    assert.equal(uploadedBlob.status, 200);
    blobHashes.push(String(((await uploadedBlob.json()) as { hash: string }).hash));
  }

  for (let index = 0; index < tenantIds.length; index++) {
    const tenantId = tenantIds[index];
    const ops = makeOps(db, opsEnv, tenantId);
    await post(ops, "/v1/tenant/request", { role: "owner", id: tenantId }, { jurisdiction: "us", at: T0 });
    await post(ops, "/v1/tenant/provision", PLATFORM);
    const uploaded = await post(ops, "/v1/tenant/worker/upload", PLATFORM, { at: T0 });
    assert.equal(uploaded.status, 200, `tenant ${index} must complete the real source-to-UserDO transfer`);
  }

  const frontDoor = {
    TENANCY_DB: fakeTenancyDb(db),
    FRONT_DOOR_CALLERS: JSON.stringify(
      tenantIds.map((bindingId, index) => ({ token: tokens[index], bindingId, jurisdiction: "us" })),
    ),
    TENANT_WORKERS: workers,
  };
  const routed = (index: number, path: string) =>
    hostedWorker.fetch(
      new Request(`https://front.example${path}`, {
        headers: {
          [HDR_BINDING]: tenantIds[index],
          [HDR_JURISDICTION]: "us",
          authorization: `Bearer ${tokens[index]}`,
        },
      }),
      frontDoor as never,
    );

  for (let index = 0; index < tenantIds.length; index++) {
    const value = await routed(index, "/v1/kv/shared-key");
    assert.equal(value.status, 200);
    assert.equal(((await value.json()) as { value: string }).value, `value-${index}`);
    const blob = await routed(index, `/v1/blobs/${blobHashes[index]}`);
    assert.equal(await blob.text(), new TextDecoder().decode(blobBytes[index]));
    const usage = await routed(index, "/v1/usage");
    const report = (await usage.json()) as { storage_bytes: number; window_requests: number };
    assert.equal(report.storage_bytes, `value-${index}`.length + blobBytes[index].byteLength);
    assert.equal(
      report.window_requests,
      5,
      "two source writes and the transfer state read survive alongside two routed reads",
    );
  }
  assert.equal(
    (await routed(0, `/v1/blobs/${blobHashes[1]}`)).status,
    404,
    "tenant A cannot read tenant B's blob reference",
  );
  assert.equal(
    (await routed(1, `/v1/blobs/${blobHashes[0]}`)).status,
    404,
    "tenant B cannot read tenant A's blob reference",
  );
});

test("tenant Worker upload refuses absent uploader and mismatched receipts without activation", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  provider.onCreate = async () => ({ dbId: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa" });
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us" });
  await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal((await post(ops, "/v1/tenant/worker/upload", PLATFORM)).status, 503);
  const wrong = makeOps(db, {
    TENANT_WORKER_UPLOADER: {
      async moduleDigest() {
        return "b".repeat(64);
      },
      async upload() {
        return {
          tenantId: OTHER_BINDING,
          databaseId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
          scriptName: "tenant-d1-bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
          moduleDigest: "b".repeat(64),
        };
      },
    },
  });
  assert.equal((await post(wrong, "/v1/tenant/worker/upload", PLATFORM)).status, 503);
  assert.equal(db.prepare("SELECT value FROM ops_meta WHERE name = 'tenant_worker_uploaded'").get(), undefined);
  assert.equal(tenantRow(db)?.state, "db_ready");
});

test("an active tenant Worker refuses a changed module before overwriting its deterministic script", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const databaseId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const provider = new FakeProvider();
  provider.onCreate = async () => ({ dbId: databaseId });
  let digestReads = 0;
  let uploadCalls = 0;
  const ops = makeOps(db, {
    TENANT_DB_PROVIDER: provider,
    TENANT_WORKER_UPLOADER: {
      async moduleDigest() {
        digestReads++;
        return "b".repeat(64);
      },
      async upload() {
        uploadCalls++;
        return {
          tenantId: BINDING,
          databaseId,
          jurisdiction: "us",
          scriptName: tenantWorkerScriptName(databaseId),
          moduleDigest: "b".repeat(64),
        };
      },
    },
  });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us" });
  await post(ops, "/v1/tenant/provision", PLATFORM);
  const registry = new TenancyRegistry(fakeTenancyDb(db));
  const previous = {
    databaseId,
    scriptName: tenantWorkerScriptName(databaseId),
    moduleDigest: "a".repeat(64),
    stateDigest: "c".repeat(64),
    migrationId: `tenant-worker-${databaseId}`,
    activatedAt: T0,
  };
  await registry.publishTenantWorkerActivation(BINDING, previous);

  const response = await post(ops, "/v1/tenant/worker/upload", PLATFORM);
  assert.equal(response.status, 409);
  assert.equal(response.body.error, "tenant_worker_module_update_requires_versioned_script");
  assert.equal(digestReads, 1, "the candidate digest is checked before upload");
  assert.equal(uploadCalls, 0, "a changed module never overwrites a script still selected by old proof");
  assert.deepEqual((await registry.binding(BINDING))?.tenantWorkerActivation, previous);
  assert.equal(db.prepare("SELECT value FROM ops_meta WHERE name = 'tenant_worker_uploaded'").get(), undefined);
});

test("tenant transfer keeps the old source authoritative when target proof is incomplete or mismatched", async () => {
  const databaseId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const migrationId = `tenant-worker-${databaseId}`;
  const snapshot = {
    v: 1,
    migration_id: migrationId,
    routing_epoch: 1,
    binding_id: BINDING,
    client_side_encryption: false,
    schema_version: 5,
    watermark: 0,
    tables: Object.fromEntries(MIGRATED_TABLES.map((name) => [name, []])),
    digest: "c".repeat(64),
  };

  for (const failure of ["incomplete-import", "wrong-database"] as const) {
    let sourceFrozen = false;
    let staged: Record<string, unknown> | null = null;
    let published = 0;
    let activated = false;
    const ports = {
      async sourceState() {
        return { binding_id: BINDING, jurisdiction: "us", client_side_encryption: false };
      },
      async sourceFence() {
        return { fence: null, epoch_floor: 0 };
      },
      async sourceControl(path: string) {
        if (path.endsWith("/freeze")) sourceFrozen = true;
        if (path.endsWith("/unfreeze")) sourceFrozen = false;
        if (path.endsWith("/snapshot")) return snapshot;
        return {};
      },
      async targetControl(path: string, body?: Record<string, unknown>) {
        if (path.endsWith("/target")) return { staged, activated: null };
        if (path.endsWith("/import")) {
          staged = {
            migration_id: body?.migration_id,
            routing_epoch: body?.routing_epoch,
            digest: failure === "incomplete-import" ? "d".repeat(64) : body?.digest,
          };
          return { staged, idempotent: false };
        }
        if (path.endsWith("/activate")) {
          activated = true;
          return {
            activated: {
              migration_id: body?.migration_id,
              routing_epoch: body?.routing_epoch,
              digest: snapshot.digest,
              tenant_database_id: failure === "wrong-database" ? "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb" : databaseId,
            },
          };
        }
        return {};
      },
      async publish() {
        published++;
      },
    };
    await assert.rejects(
      transferTenantWorkerState(
        { tenantId: BINDING, databaseId, jurisdiction: "us", moduleDigest: "a".repeat(64), activatedAt: T0 },
        ports,
      ),
      /target did not retain|target activation proof does not match/,
    );
    assert.equal(published, 0, `${failure} never publishes central routing readiness`);
    assert.equal(
      sourceFrozen,
      failure === "wrong-database",
      `${failure} never makes an unverified route authoritative`,
    );
    assert.equal(activated, failure === "wrong-database");
  }
});

/** Oracle: single-writer recovery invariant (#20353): an activation request
 * with no trustworthy response may have committed; no error or retry may
 * unfreeze that source. A matching durable proof resumes without reimport. */
function transferRecoveryHarness() {
  const databaseId = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const migrationId = `tenant-worker-${databaseId}`;
  const input = {
    tenantId: BINDING,
    databaseId,
    jurisdiction: "us" as const,
    moduleDigest: "a".repeat(64),
    activatedAt: T0,
  };
  const state = {
    fence: null as Record<string, unknown> | null,
    staged: null as Record<string, unknown> | null,
    activated: null as Record<string, unknown> | null,
    digest: "c".repeat(64),
    loseActivationResponse: false,
    refuseActivation: false,
    statusUnavailable: false,
    omitActivationStatus: false,
    losePublishResponse: false,
    failOnce: null as string | null,
    targetStatusCalls: 0,
    published: 0,
    imports: 0,
    activations: 0,
    unfreezes: 0,
  };
  const loseOnce = (stage: string) => {
    if (state.failOnce === stage) {
      state.failOnce = null;
      throw new Error(`${stage} response lost`);
    }
  };
  const ports = {
    async sourceState() {
      assert.equal(state.fence, null, "recovery uses migration control, not an unnecessary serving-state read");
      return { binding_id: BINDING, jurisdiction: "us", client_side_encryption: false };
    },
    async sourceFence() {
      return { fence: state.fence, epoch_floor: state.fence?.routing_epoch ?? 0 };
    },
    async sourceControl(path: string, body: Record<string, unknown>) {
      if (path.endsWith("/freeze")) {
        state.fence = { ...body, state: "frozen" };
        loseOnce("freeze");
      }
      if (path.endsWith("/unfreeze")) {
        state.unfreezes++;
        state.fence = null;
      }
      if (path.endsWith("/seal")) {
        state.fence = { ...body, state: "sealed" };
        loseOnce("seal");
      }
      if (path.endsWith("/snapshot")) {
        loseOnce("snapshot");
        return {
          v: 1,
          ...body,
          binding_id: BINDING,
          client_side_encryption: false,
          schema_version: 5,
          watermark: 0,
          tables: Object.fromEntries(MIGRATED_TABLES.map((name) => [name, []])),
          digest: state.digest,
        };
      }
      return {};
    },
    async targetControl(path: string, body?: Record<string, unknown>) {
      if (path.endsWith("/target")) {
        state.targetStatusCalls++;
        if (state.statusUnavailable) throw new Error("target status unavailable");
        loseOnce(`target-status-${state.targetStatusCalls}`);
        if (state.omitActivationStatus) return { staged: state.staged };
        return { staged: state.staged, activated: state.activated };
      }
      if (path.endsWith("/import")) {
        state.imports++;
        state.staged = { ...body };
        loseOnce("import");
        return { idempotent: false };
      }
      if (path.endsWith("/activate")) {
        state.activations++;
        if (!state.refuseActivation) state.activated = { ...body, digest: state.digest };
        loseOnce("activate");
        if (state.loseActivationResponse) throw new Error("activation response lost");
        return { activated: state.activated };
      }
      return {};
    },
    async publish() {
      state.published++;
      loseOnce("publish");
      if (state.losePublishResponse) throw new Error("publish response lost");
    },
  };
  return { input, state, ports, migrationId };
}

// Oracle: routed source identity accepts an omitted (unknown) CSE header,
// never a false claim. Every target control must carry the true CSE flag
// from source state/snapshot, including frozen and sealed recovery paths.
test("tenant Worker CSE transfer uses real ops ports for fresh, frozen and sealed attempts", async () => {
  const { input, state, ports } = transferRecoveryHarness();
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  provider.onCreate = async () => ({ dbId: input.databaseId });
  const fenceHeaders: Array<string | null> = [];
  const targetHeaders: Array<string | null> = [];
  const reply = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });
  const sourceFetch = async (req: Request) => {
    assert.equal(req.headers.get(HDR_BINDING), BINDING);
    assert.equal(req.headers.get(HDR_JURISDICTION), "us");
    const cse = req.headers.get(HDR_CSE);
    if (cse !== null && cse !== "1") return reply({ error: "identity_mismatch" }, 409);
    const path = new URL(req.url).pathname;
    if (path === "/v1/state") return reply({ binding_id: BINDING, jurisdiction: "us", client_side_encryption: true });
    if (path.endsWith("/fence")) {
      fenceHeaders.push(cse);
      return reply(await ports.sourceFence());
    }
    const result = await ports.sourceControl(path, (await req.json()) as Record<string, unknown>);
    return reply(path.endsWith("/snapshot") ? { ...result, client_side_encryption: true } : result);
  };
  const targetFetch = async (req: Request) => {
    assert.equal(req.headers.get(HDR_BINDING), BINDING);
    assert.equal(req.headers.get(HDR_JURISDICTION), "us");
    targetHeaders.push(req.headers.get(HDR_CSE));
    assert.equal(req.headers.get(HDR_CSE), "1", "target uses source's bound CSE identity, never a default");
    return reply(
      await ports.targetControl(
        new URL(req.url).pathname,
        req.method === "POST" ? ((await req.json()) as Record<string, unknown>) : undefined,
      ),
    );
  };
  const ops = makeOps(db, {
    TENANT_DB_PROVIDER: provider,
    USERS: { jurisdiction: () => ({ idFromName: (name: string) => name, get: () => ({ fetch: sourceFetch }) }) },
    TENANT_WORKERS: { get: () => ({ fetch: targetFetch }) },
    TENANT_WORKER_UPLOADER: {
      async moduleDigest() {
        return input.moduleDigest;
      },
      async upload(intent: Record<string, unknown>) {
        return { ...intent, scriptName: `tenant-d1-${input.databaseId}`, moduleDigest: input.moduleDigest };
      },
    },
  });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us" });
  await post(ops, "/v1/tenant/provision", PLATFORM);
  state.loseActivationResponse = true;
  assert.equal((await post(ops, "/v1/tenant/worker/upload", PLATFORM)).status, 503);
  assert.equal(state.fence?.state, "frozen");
  state.loseActivationResponse = false;
  assert.equal((await post(ops, "/v1/tenant/worker/upload", PLATFORM)).status, 200);
  assert.equal(state.fence?.state, "sealed");
  assert.equal((await post(ops, "/v1/tenant/worker/upload", PLATFORM)).status, 200);
  assert.deepEqual(fenceHeaders, [null, null, null], "each invocation begins with unknown CSE, not false");
  assert.ok(targetHeaders.length > 0);
  assert.equal(state.activations, 1);
  assert.equal(state.unfreezes, 0);
});

test("tenant transfer preserves the fence after a lost activation response and resumes from proof", async () => {
  const { input, state, ports } = transferRecoveryHarness();
  state.loseActivationResponse = true;
  await assert.rejects(transferTenantWorkerState(input, ports), /did not complete/);
  assert.equal(state.fence?.state, "frozen");
  assert.equal(state.unfreezes, 0);
  assert.equal(state.published, 0);
  state.loseActivationResponse = false;
  const proof = await transferTenantWorkerState(input, ports);
  assert.equal(proof.stateDigest, state.digest);
  assert.equal(state.fence?.state, "sealed");
  await transferTenantWorkerState(input, ports);
  assert.equal(state.imports, 1, "uncertain and successful retries never overwrite the active target");
  assert.equal(state.activations, 1);
  assert.equal(state.unfreezes, 0);
});

test("tenant transfer retries a lost publication response without reactivating", async () => {
  const { input, state, ports } = transferRecoveryHarness();
  state.losePublishResponse = true;
  await assert.rejects(transferTenantWorkerState(input, ports), /did not complete/);
  assert.equal(state.fence?.state, "frozen");
  state.losePublishResponse = false;
  await transferTenantWorkerState(input, ports);
  assert.equal(state.fence?.state, "sealed");
  assert.equal(state.activations, 1);
  assert.equal(state.unfreezes, 0);
});

test("generated transfer failure sequences resume with at most one writable copy (oracle: target proof and source fence)", async () => {
  // Some operations commit before their response is lost. Generate both
  // single-boundary cases and sequences with consecutive failures; the
  // oracle is durable target proof plus the source fence. Once activation
  // may have committed, retries must keep the source fenced and avoid import.
  const boundaries = [
    "freeze",
    "snapshot",
    "target-status-1",
    "import",
    "target-status-2",
    "activate",
    "publish",
    "seal",
  ];
  const sequences = [
    ...boundaries.map((boundary) => [boundary]),
    ["snapshot", "import"],
    ["activate", "publish"],
    ["publish", "seal"],
  ];
  for (const sequence of sequences) {
    const { input, state, ports } = transferRecoveryHarness();
    for (const boundary of sequence) {
      state.failOnce = boundary;
      await assert.rejects(
        transferTenantWorkerState(input, ports),
        Error,
        `${sequence.join(" -> ")}: ${boundary} response is lost`,
      );
      if (state.activated !== null) {
        assert.ok(
          state.fence !== null,
          `${sequence.join(" -> ")}: source stays fenced after activation may have committed`,
        );
        assert.equal(state.unfreezes, 0, `${sequence.join(" -> ")}: uncertain transfer never unfreezes the source`);
      }
    }
    state.failOnce = null;
    const proof = await transferTenantWorkerState(input, ports);
    const label = sequence.join(" -> ");
    assert.equal(proof.stateDigest, state.digest, `${label}: retry proves the source snapshot`);
    assert.equal(state.fence?.state, "sealed", `${label}: successful retry seals the source`);
    assert.deepEqual(
      state.activated,
      {
        migration_id: `tenant-worker-${input.databaseId}`,
        routing_epoch: state.fence?.routing_epoch,
        digest: state.digest,
        tenant_database_id: input.databaseId,
      },
      `${label}: durable target proof matches the tenant, digest and sealed epoch`,
    );
    assert.equal(state.activations, 1, `${label}: a retry never activates a second copy`);
    if (sequence.some((boundary) => ["activate", "publish", "seal"].includes(boundary))) {
      assert.equal(state.imports, 1, `${label}: recovery reuses the active target without reimporting`);
    }
    assert.equal(
      state.unfreezes,
      sequence.length === 1 && ["import", "target-status-2"].includes(sequence[0]) ? 1 : 0,
      `${label}: no recovery sequence creates two writers`,
    );
  }
});

test("tenant transfer keeps uncertain retries fenced on absent, unavailable or mismatched target proof", async () => {
  for (const failure of ["absent", "unavailable", "digest", "malformed"] as const) {
    const { input, state, ports } = transferRecoveryHarness();
    state.loseActivationResponse = true;
    state.refuseActivation = failure === "absent";
    await assert.rejects(transferTenantWorkerState(input, ports));
    if (failure === "unavailable") state.statusUnavailable = true;
    if (failure === "digest") state.digest = "d".repeat(64);
    if (failure === "malformed") state.activated = { invalid: true };
    await assert.rejects(transferTenantWorkerState(input, ports));
    assert.equal(state.fence?.state, "frozen", `${failure}: source remains fenced`);
    assert.equal(state.unfreezes, 0, `${failure}: no second writable copy`);
    assert.equal(state.published, 0, `${failure}: no unverified readiness`);
  }
});

test("tenant transfer never rolls back when initial target status cannot rule out activation", async () => {
  for (const failure of ["mismatch", "unavailable", "omitted", "epoch"] as const) {
    const { input, state, ports, migrationId } = transferRecoveryHarness();
    state.statusUnavailable = failure === "unavailable";
    state.omitActivationStatus = failure === "omitted";
    state.activated = {
      migration_id: migrationId,
      routing_epoch: failure === "epoch" ? 2.5 : 2,
      digest: failure === "mismatch" ? "d".repeat(64) : state.digest,
      tenant_database_id: input.databaseId,
    };
    await assert.rejects(transferTenantWorkerState(input, ports));
    assert.equal(state.fence?.state, "frozen", `${failure}: source remains fenced`);
    assert.equal(state.unfreezes, 0);
    assert.equal(state.published, 0);
  }
});

test("the §4 lifecycle, end to end, with two-phase deletion", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider, TENANT_DELETION_COOLING_OFF_MS: "60000" });

  let res = await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "eu", at: T0 });
  assert.equal(res.status, 200);
  assert.equal(res.body.state, "requested");
  assert.equal(res.body.jurisdiction, "eu");
  assert.equal(res.body.backend, "d1", "d1 is the default backend (#15538)");
  assert.equal(res.body.database_id, null);

  res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.body.state, "db_ready");
  assert.equal(res.body.database_id, "db-1");
  assert.equal(res.body.turso_db_id, null);
  assert.equal(provider.createCalls, 1);

  res = await post(ops, "/v1/tenant/bootstrap-observed", PLATFORM, { schemaVersion: 3 });
  assert.equal(res.body.schema_version, 3);
  res = await post(ops, "/v1/tenant/activate", PLATFORM);
  assert.equal(res.body.state, "active");

  res = await post(ops, "/v1/tenant/suspend", OPERATOR);
  assert.equal(res.body.state, "suspended");
  // Suspension must not look like loss: the state still answers.
  res = await call(ops, "GET", "/v1/tenant/state", OWNER);
  assert.equal(res.status, 200);
  assert.equal(res.body.state, "suspended");

  res = await post(ops, "/v1/tenant/resume", OPERATOR);
  assert.equal(res.body.state, "active");
  res = await post(ops, "/v1/tenant/export-only", OWNER);
  assert.equal(res.body.state, "export_only");

  // A live credential (metadata only, as E1/E4 keep it) to prove
  // deletion's phase 1 revokes before anything is dropped.
  db.prepare(
    "INSERT INTO credential (credential_id, tenant_id, audience, scope, issued_at, expires_at, revoked_at, issuer, jti) VALUES ('cred-1', ?, 'db-1', 'readwrite', ?, ?, NULL, 'tenant-ops', 'jti-1')",
  ).run(BINDING, T0, "2027-01-01T00:00:00.000Z");

  res = await post(ops, "/v1/tenant/delete", OWNER, { at: "2026-11-25T00:00:00.000Z" });
  assert.equal(res.body.state, "deleting");
  const cred = db.prepare("SELECT revoked_at FROM credential WHERE credential_id = 'cred-1'").get() as {
    revoked_at: string;
  };
  assert.equal(cred.revoked_at, "2026-11-25T00:00:00.000Z", "revocation is phase 1, at initiation");
  assert.deepEqual(provider.dropCalls, [], "nothing is dropped inside the cooling-off window");

  res = await post(ops, "/v1/tenant/delete", PLATFORM, { at: "2026-11-25T00:02:00.000Z" });
  assert.equal(res.body.state, "deleted");
  assert.equal(res.body.deleted_at, "2026-11-25T00:02:00.000Z");
  assert.deepEqual(provider.dropCalls, ["db-1"]);
  // The tombstone: the row is retained, marked deleted.
  const row = tenantRow(db);
  assert.equal(row?.state, "deleted");
  assert.equal(row?.deleted_at, "2026-11-25T00:02:00.000Z");

  const events = (db.prepare("SELECT event FROM ops_journal ORDER BY seq").all() as { event: string }[]).map(
    (r) => r.event,
  );
  assert.deepEqual(events, [
    "requested",
    "db_creating",
    "db_ready",
    "schema_bootstrap_observed",
    "active",
    "suspended",
    "active",
    "export_only",
    "deleting",
    "deleted",
  ]);
});

test("tenant requests require an active account in the tenancy registry", async () => {
  // Oracle: the authoritative account.state and binding.status rows in
  // the real tenancy migration jointly decide whether provisioning may start.
  const db = freshTenancyDb();
  seedBinding(db);
  db.prepare("UPDATE account SET state = 'suspended' WHERE account_id = ?").run(ACCOUNT);
  const ops = makeOps(db);

  const res = await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });

  assert.equal(res.status, 200);
  assert.equal(res.body.state, "failed");
  const events = db.prepare("SELECT detail FROM ops_journal WHERE event = 'failed'").all() as { detail: string }[];
  assert.equal(JSON.parse(events[0].detail).reason, "account_not_active");
});

test("tenant operations read binding authority from the shared tenancy database", async () => {
  const tenantStorage = freshTenancyDb();
  const centralTenancy = freshTenancyDb();
  seedBinding(centralTenancy);
  const ops = makeOps(tenantStorage, { TENANCY_DB: fakeTenancyDb(centralTenancy) });

  const res = await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });

  assert.equal(res.status, 200);
  assert.equal(res.body.state, "requested");
  assert.equal(tenantRow(tenantStorage)?.state, "requested");
  assert.equal(
    (
      centralTenancy.prepare("SELECT binding_id FROM binding WHERE binding_id = ?").get(BINDING) as {
        binding_id: string;
      }
    ).binding_id,
    BINDING,
  );
});

test("concurrent sign-ups create exactly one database (§11 item 2)", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  provider.createDelayMs = 25; // widen the race window: without serialisation, both drivers reach the provider
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });

  // Two sign-ups race: duplicate requests, then duplicate
  // provisioning drives, all in flight at once.
  const [r1, r2] = await Promise.all([
    post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 }),
    post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 }),
  ]);
  assert.equal(r1.body.state, "requested");
  assert.equal(r2.body.state, "requested");
  const [p1, p2] = await Promise.all([
    post(ops, "/v1/tenant/provision", PLATFORM),
    post(ops, "/v1/tenant/provision", PLATFORM),
  ]);
  assert.equal(p1.body.state, "db_ready");
  assert.equal(p2.body.state, "db_ready");
  assert.equal(p1.body.database_id, p2.body.database_id);
  assert.equal(provider.createCalls, 1, "one binding, one database, however the sign-ups race");
  const count = db.prepare("SELECT COUNT(*) AS n FROM tenant_db").get() as { n: number };
  assert.equal(count.n, 1);

  // A restarted object (a second instance over the same tenancy
  // DB) re-driving provisioning still creates nothing.
  const ops2 = makeOps(db, { TENANT_DB_PROVIDER: provider });
  const p3 = await post(ops2, "/v1/tenant/provision", PLATFORM);
  assert.equal(p3.body.state, "db_ready");
  assert.equal(provider.createCalls, 1);
});

test("intent-first: a crash after creation adopts the existing database", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  // The intent already made a database; the row still says
  // db_creating (the crash took the response with it).
  const handle = provider.register(provisioningRequestId(BINDING));
  db.prepare(
    "INSERT INTO tenant_db (tenant_id, participant_kind, turso_db_id, turso_db_url, jurisdiction, backend, state, schema_version, created_at, deleted_at) VALUES (?, 'user_hosted', NULL, NULL, 'us', 'turso', 'db_creating', 0, ?, NULL)",
  ).run(BINDING, T0);
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });
  const res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.body.state, "db_ready");
  assert.equal(res.body.turso_db_id, handle.dbId);
  assert.equal(provider.createCalls, 0, "adoption, not a second creation");
});

test("a create whose response is lost is adopted, not duplicated", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  provider.onCreate = async (intent) => {
    provider.register(intent.requestId); // the database exists…
    throw new Error("connection reset"); // …but the response never arrived
  };
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  const res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.body.state, "db_ready");
  assert.equal(provider.createCalls, 1);
});

test("retryable failures retry with the same request id, then succeed", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  const requestIds: string[] = [];
  let failuresLeft = 2;
  provider.onCreate = async (intent) => {
    requestIds.push(intent.requestId);
    if (failuresLeft > 0) {
      failuresLeft--;
      throw new ProviderError("provider busy", true);
    }
    return null;
  };
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  const res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.body.state, "db_ready");
  assert.equal(provider.createCalls, 3);
  assert.ok(requestIds.every((id) => id === provisioningRequestId(BINDING)));
});

test("retryable failures that outlast the attempts leave db_creating, never failed", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  provider.onCreate = async () => {
    throw new ProviderError("provider busy", true);
  };
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  const res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.status, 202);
  assert.equal(res.body.state, "db_creating");
  assert.equal(provider.createCalls, MAX_CREATE_ATTEMPTS);
  // The provider heals; the same tenant completes under the same
  // request id, no fresh sign-up needed.
  provider.onCreate = null;
  const res2 = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res2.body.state, "db_ready");
});

test("a permanent provider refusal fails the tenant and leaves no database", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  provider.onCreate = async () => {
    throw new ProviderError("jurisdiction not offered", false);
  };
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  const res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.body.state, "failed");
  assert.equal(await provider.findDatabase(provisioningRequestId(BINDING)), null);
  assert.equal(tenantRow(db)?.database_id, null);
});

test("validation: no database before a binding exists (§4)", async () => {
  const db = freshTenancyDb();
  const provider = new FakeProvider();
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });
  // No binding row at all: the request is recorded and fails
  // validation on the row — the diagram's requested ──► failed edge.
  let res = await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  assert.equal(res.body.state, "failed");
  res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.status, 409);
  assert.equal(provider.createCalls, 0);

  // A superseded binding is not an active binding either.
  const db2 = freshTenancyDb();
  seedBinding(db2, "superseded");
  const ops2 = makeOps(db2, { TENANT_DB_PROVIDER: provider });
  res = await post(ops2, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  assert.equal(res.body.state, "failed");
  assert.equal(provider.createCalls, 0);

  // A jurisdiction outside the closed vocabulary refuses before
  // any row exists.
  const db3 = freshTenancyDb();
  seedBinding(db3);
  const ops3 = makeOps(db3, { TENANT_DB_PROVIDER: provider });
  res = await post(ops3, "/v1/tenant/request", OWNER, { jurisdiction: "apac", at: T0 });
  assert.equal(res.status, 403);
  assert.equal(tenantRow(db3), undefined);
});

test("activation waits for observed schema bootstrap (§4 steps 5+7)", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const ops = makeOps(db, { TENANT_DB_PROVIDER: new FakeProvider() });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  await post(ops, "/v1/tenant/provision", PLATFORM);
  const early = await post(ops, "/v1/tenant/activate", PLATFORM);
  assert.equal(early.status, 409);
  assert.equal(early.body.error, "bootstrap_not_observed");
  assert.equal(tenantRow(db)?.state, "db_ready");
  await post(ops, "/v1/tenant/bootstrap-observed", PLATFORM, {});
  const res = await post(ops, "/v1/tenant/activate", PLATFORM);
  assert.equal(res.body.state, "active");
});

test("only the actors §4 names can perform each step", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider, TENANT_DELETION_COOLING_OFF_MS: "0" });

  // Each step at its §4 doorstep: the forbidden actors try first
  // (the tenant must not move), then the named actor performs it.
  const steps: {
    path: string;
    doorstep: string | null;
    forbidden: Actor[];
    legit: Actor;
    body?: Record<string, unknown>;
    lands: string;
  }[] = [
    {
      path: "/v1/tenant/request",
      doorstep: null,
      forbidden: [OPERATOR, PLATFORM, ABUSE],
      legit: OWNER,
      body: { jurisdiction: "us", at: T0 },
      lands: "requested",
    },
    {
      path: "/v1/tenant/provision",
      doorstep: "requested",
      forbidden: [OWNER, OPERATOR, ABUSE],
      legit: PLATFORM,
      lands: "db_ready",
    },
    {
      path: "/v1/tenant/bootstrap-observed",
      doorstep: "db_ready",
      forbidden: [OWNER, OPERATOR],
      legit: PLATFORM,
      body: {},
      lands: "db_ready",
    },
    {
      path: "/v1/tenant/activate",
      doorstep: "db_ready",
      forbidden: [OWNER, OPERATOR, CEILING],
      legit: PLATFORM,
      lands: "active",
    },
    {
      path: "/v1/tenant/suspend",
      doorstep: "active",
      forbidden: [OWNER, PLATFORM],
      legit: OPERATOR,
      lands: "suspended",
    },
    {
      path: "/v1/tenant/resume",
      doorstep: "suspended",
      forbidden: [OWNER, PLATFORM, ABUSE],
      legit: OPERATOR,
      lands: "active",
    },
    {
      path: "/v1/tenant/export-only",
      doorstep: "active",
      forbidden: [PLATFORM, ABUSE],
      legit: OWNER,
      lands: "export_only",
    },
    {
      path: "/v1/tenant/delete",
      doorstep: "export_only",
      forbidden: [OPERATOR, PLATFORM, CEILING],
      legit: OWNER,
      body: { at: T0 },
      lands: "deleting",
    },
  ];
  for (const step of steps) {
    assert.equal(tenantRow(db)?.state ?? null, step.doorstep, `doorstep for ${step.path}`);
    for (const actor of step.forbidden) {
      const res = await post(ops, step.path, actor, { at: T0, jurisdiction: "us" });
      assert.equal(res.status, 403, `${step.path} by ${actor.role}/${actor.id} must refuse`);
      assert.equal(res.body.error, "actor_not_permitted");
      assert.equal(
        tenantRow(db)?.state ?? null,
        step.doorstep,
        `${step.path} by ${actor.role} must not move the tenant`,
      );
    }
    const ok = await post(ops, step.path, step.legit, step.body ?? {});
    assert.equal(ok.status, 200, `${step.path} by its §4 actor`);
    assert.equal(ok.body.state, step.lands);
  }
  // Deletion completion by the holder, window already elapsed (0):
  let res = await post(ops, "/v1/tenant/delete", OWNER, { at: T0 });
  assert.equal(res.body.state, "deleted");

  // An owner of a DIFFERENT binding is not this tenant's owner.
  const db2 = freshTenancyDb();
  seedBinding(db2);
  const ops2 = makeOps(db2, { TENANT_DB_PROVIDER: new FakeProvider() });
  res = await post(ops2, "/v1/tenant/request", { role: "owner", id: OTHER_BINDING }, { jurisdiction: "us" });
  assert.equal(res.status, 403);
  assert.equal(tenantRow(db2), undefined);

  // No actor at all fails closed.
  res = await post(ops2, "/v1/tenant/request", null, { jurisdiction: "us" });
  assert.equal(res.status, 401);
});

test("the named trigger actors work where §4 names them — and only there", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const ops = makeOps(db, { TENANT_DB_PROVIDER: new FakeProvider() });
  await provisionedToActive(db, ops);
  let res = await post(ops, "/v1/tenant/suspend", ABUSE);
  assert.equal(res.body.state, "suspended", "abuse may suspend");
  await post(ops, "/v1/tenant/resume", OPERATOR);
  res = await post(ops, "/v1/tenant/export-only", CEILING);
  assert.equal(res.body.state, "export_only", "the ceiling trigger may force export-only");
});

test("deletion refuses before export-only and inside the cooling-off window", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider, TENANT_DELETION_COOLING_OFF_MS: "60000" });
  await provisionedToActive(db, ops);
  // From active, deletion is not a §4 transition at all.
  let res = await post(ops, "/v1/tenant/delete", OWNER, { at: T0 });
  assert.equal(res.status, 409);
  assert.equal(res.body.error, "invalid_transition");
  await post(ops, "/v1/tenant/export-only", OWNER);
  res = await post(ops, "/v1/tenant/delete", OWNER, { at: "2026-11-25T00:00:00.000Z" });
  assert.equal(res.body.state, "deleting");
  res = await post(ops, "/v1/tenant/delete", OWNER, { at: "2026-11-25T00:00:30.000Z" });
  assert.equal(res.status, 409);
  assert.equal(res.body.error, "cooling_off");
  assert.deepEqual(provider.dropCalls, [], "the drop waits for the window");
  assert.equal(tenantRow(db)?.state, "deleting");
});

test("deletion refuses when the recorded request time is missing or unreadable (#15028)", async () => {
  for (const corrupt of ["not-a-date", null]) {
    const db = freshTenancyDb();
    seedBinding(db);
    const provider = new FakeProvider();
    const ops = makeOps(db, { TENANT_DB_PROVIDER: provider, TENANT_DELETION_COOLING_OFF_MS: "60000" });
    await provisionedToActive(db, ops);
    await post(ops, "/v1/tenant/export-only", OWNER);
    let res = await post(ops, "/v1/tenant/delete", OWNER, { at: "2026-11-25T00:00:00.000Z" });
    assert.equal(res.body.state, "deleting");
    if (corrupt === null) {
      db.exec("DELETE FROM ops_meta WHERE name = 'deletion_requested_at'");
    } else {
      db.prepare("UPDATE ops_meta SET value = ? WHERE name = 'deletion_requested_at'").run(corrupt);
    }
    // Well past the window by the clock, but the start cannot be proven.
    res = await post(ops, "/v1/tenant/delete", PLATFORM, { at: "2026-11-26T00:00:00.000Z" });
    assert.equal(res.status, 409, `refuses with ${String(corrupt)} as the request time`);
    assert.equal(res.body.error, "cooling_off_unproven");
    assert.deepEqual(provider.dropCalls, [], "nothing is dropped without a provable window");
    assert.equal(tenantRow(db)?.state, "deleting");
  }
});

test("deletion completes once a valid request time is past the window", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider, TENANT_DELETION_COOLING_OFF_MS: "60000" });
  await provisionedToActive(db, ops);
  await post(ops, "/v1/tenant/export-only", OWNER);
  await post(ops, "/v1/tenant/delete", OWNER, { at: "2026-11-25T00:00:00.000Z" });
  let res = await post(ops, "/v1/tenant/delete", PLATFORM, { at: "2026-11-25T00:00:59.999Z" });
  assert.equal(res.body.error, "cooling_off", "one millisecond short still refuses");
  res = await post(ops, "/v1/tenant/delete", PLATFORM, { at: "2026-11-25T00:01:00.000Z" });
  assert.equal(res.body.state, "deleted");
  assert.equal(provider.dropCalls.length, 1);
});

test("transitions from the wrong state refuse, and repeats are idempotent", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const ops = makeOps(db, { TENANT_DB_PROVIDER: new FakeProvider() });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  for (const path of ["/v1/tenant/suspend", "/v1/tenant/resume", "/v1/tenant/export-only", "/v1/tenant/activate"]) {
    const actor = path === "/v1/tenant/activate" ? PLATFORM : OPERATOR;
    const res = await post(ops, path, actor, {});
    assert.equal(res.status, 409, `${path} from requested`);
    assert.equal(res.body.error, "invalid_transition");
  }
  await provisionedToActive(db, ops);
  // Repeats of completed steps answer with the row, not an error.
  let res = await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us" });
  assert.equal(res.body.state, "active");
  res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.body.state, "active");
  res = await post(ops, "/v1/tenant/suspend", OPERATOR);
  assert.equal(res.body.state, "suspended");
  res = await post(ops, "/v1/tenant/suspend", OPERATOR);
  assert.equal(res.body.state, "suspended", "suspend is idempotent");
});

test("no provider configured: provisioning fails closed, nothing is created", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const ops = makeOps(db, {});
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  const res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.status, 503);
  assert.equal(res.body.error, "provider_unavailable");
  assert.equal(tenantRow(db)?.state, "requested", "the row does not advance on a guess");
});

test("tenant request records the routed jurisdiction, never a different one from the body (#5523)", async () => {
  // The object's runtime jurisdiction is the one the front door
  // routed to; a body naming another is refused before any row.
  const db = freshTenancyDb();
  seedBinding(db);
  const ops = makeOps(db, { TENANT_DB_PROVIDER: new FakeProvider() }, BINDING, "us");
  let res = await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "eu", at: T0 });
  assert.equal(res.status, 403);
  assert.equal(res.body.error, "jurisdiction_mismatch");
  assert.equal(tenantRow(db), undefined);

  // No body jurisdiction: the routed one is recorded.
  res = await post(ops, "/v1/tenant/request", OWNER, { at: T0 });
  assert.equal(res.status, 200);
  assert.equal(res.body.jurisdiction, "us");

  // A matching body is accepted as-is.
  const db2 = freshTenancyDb();
  seedBinding(db2);
  const ops2 = makeOps(db2, { TENANT_DB_PROVIDER: new FakeProvider() }, BINDING, "eu");
  res = await post(ops2, "/v1/tenant/request", OWNER, { jurisdiction: "eu", at: T0 });
  assert.equal(res.status, 200);
  assert.equal(res.body.jurisdiction, "eu");

  // A runtime jurisdiction outside the vocabulary fails closed
  // even when the body names a supported one.
  const db3 = freshTenancyDb();
  seedBinding(db3);
  const ops3 = makeOps(db3, { TENANT_DB_PROVIDER: new FakeProvider() }, BINDING, "apac");
  res = await post(ops3, "/v1/tenant/request", OWNER, { jurisdiction: "us", at: T0 });
  assert.equal(res.status, 403);
  assert.equal(tenantRow(db3), undefined);
});

// #15538: provisioning's external effect for a d1 tenant is D1
// database creation. The row records backend = d1 and the database id
// in `database_id` (migration 0003), with no endpoint and no Turso
// columns; credentials refuse because the binding is the credential;
// deletion still revokes first and then drops exactly that database.
test("a d1 tenant records its D1 database id and is dropped by it (#15538)", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  provider.d1 = true;
  const issued: string[] = [];
  const ops = makeOps(db, {
    TENANT_DB_PROVIDER: provider,
    TENANT_DELETION_COOLING_OFF_MS: "60000",
    TENANT_TOKEN_ISSUER: {
      async issue(input: { audience: string }) {
        issued.push(input.audience);
        return "opaque";
      },
    },
  });

  let res = await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", backend: "d1", at: T0 });
  assert.equal(res.status, 200);
  assert.equal(res.body.backend, "d1");
  assert.equal(res.body.database_id, null);

  res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.body.state, "db_ready");
  assert.equal(res.body.database_id, "d1-1");
  assert.equal(res.body.turso_db_id, null);
  assert.equal(res.body.turso_db_url, null);
  assert.deepEqual(provider.backends, ["d1"], "the provider is told to create a D1 database");
  const row = tenantRow(db);
  assert.equal(row?.database_id, "d1-1");
  assert.equal(row?.turso_db_id, null);

  await post(ops, "/v1/tenant/bootstrap-observed", PLATFORM, { schemaVersion: 3 });
  res = await post(ops, "/v1/tenant/activate", PLATFORM);
  assert.equal(res.body.state, "active");

  res = await post(ops, "/v1/tenant/credentials", OWNER, { scope: "readwrite" });
  assert.equal(res.status, 409);
  assert.equal(res.body.error, "binding_is_credential");
  assert.deepEqual(issued, [], "no token is ever minted for a D1 tenant");

  res = await post(ops, "/v1/tenant/export-only", OWNER);
  assert.equal(res.body.state, "export_only");
  res = await post(ops, "/v1/tenant/delete", OWNER, { at: "2026-11-25T00:00:00.000Z" });
  assert.equal(res.body.state, "deleting");
  assert.deepEqual(provider.dropCalls, []);
  res = await post(ops, "/v1/tenant/delete", PLATFORM, { at: "2026-11-25T00:02:00.000Z" });
  assert.equal(res.body.state, "deleted");
  assert.deepEqual(provider.dropCalls, ["d1-1"]);
});

test("a d1 tenant adopts the D1 database its intent already made (#15538)", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  provider.d1 = true;
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", backend: "d1", at: T0 });
  const handle = provider.register(provisioningRequestId(BINDING));
  const res = await post(ops, "/v1/tenant/provision", PLATFORM);
  assert.equal(res.body.state, "db_ready");
  assert.equal(res.body.database_id, handle.dbId);
  assert.equal(provider.createCalls, 0, "adoption creates nothing");
});

test("a backend outside the vocabulary is refused before any row exists", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const ops = makeOps(db, { TENANT_DB_PROVIDER: new FakeProvider() });
  const res = await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", backend: "postgres", at: T0 });
  assert.equal(res.status, 400);
  assert.equal(res.body.error, "invalid_body");
  assert.equal(tenantRow(db), undefined);
});

// #15538: with the D1 provisioning bindings set and no injected
// provider, TenantOpsDO builds the Cloudflare D1 provider itself. A
// create whose response is lost (the database exists, the answer is a
// 502) ends in adoption through the exact-name lookup, never a second
// database.
test("the D1 bindings build the Cloudflare provider; a lost create is adopted (#15538)", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const account = "0123456789abcdef0123456789abcdef";
  const created: { uuid: string; name: string }[] = [];
  const calls: string[] = [];
  const realFetch = globalThis.fetch;
  globalThis.fetch = (async (input: string, init?: RequestInit) => {
    const method = init?.method ?? "GET";
    calls.push(method);
    if (method === "POST") {
      const { name } = JSON.parse(String(init?.body)) as { name: string };
      created.push({ uuid: "11111111-2222-3333-4444-555555555555", name });
      return new Response("bad gateway", { status: 502 });
    }
    const q = new URL(String(input)).searchParams.get("name") ?? "";
    return new Response(JSON.stringify({ success: true, result: created.filter((d) => d.name.includes(q)) }), {
      status: 200,
    });
  }) as typeof fetch;
  try {
    const ops = makeOps(db, {
      D1_PROVISIONING_ACCOUNT_ID: account,
      D1_PROVISIONING_API_TOKEN: "test-token",
    });
    await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", backend: "d1", at: T0 });
    const res = await post(ops, "/v1/tenant/provision", PLATFORM);
    assert.equal(res.body.state, "db_ready");
    assert.equal(res.body.database_id, "11111111-2222-3333-4444-555555555555");
    assert.equal(created.length, 1, "one database, adopted after the lost answer");
    assert.deepEqual(calls, ["GET", "POST", "GET"]);
  } finally {
    globalThis.fetch = realFetch;
  }
});

function centralState(db: DatabaseSync, binding: string = BINDING): string | undefined {
  return (db.prepare("SELECT state FROM tenant_db WHERE tenant_id = ?").get(binding) as { state: string } | undefined)
    ?.state;
}

test("each lifecycle transition publishes its state to the central registry the front door reads (#15538)", async () => {
  const tenantStorage = freshTenancyDb();
  const central = freshTenancyDb();
  seedBinding(central);
  const ops = makeOps(tenantStorage, {
    TENANCY_DB: fakeTenancyDb(central),
    TENANT_DB_PROVIDER: new FakeProvider(),
    TENANT_DELETION_COOLING_OFF_MS: "0",
  });

  await provisionedToActive(tenantStorage, ops);
  assert.equal(centralState(central), "active", "activation publishes");
  assert.equal((await post(ops, "/v1/tenant/suspend", OPERATOR)).body.state, "suspended");
  assert.equal(centralState(central), "suspended");
  await post(ops, "/v1/tenant/resume", OPERATOR);
  assert.equal(centralState(central), "active");
  await post(ops, "/v1/tenant/export-only", OWNER);
  assert.equal(centralState(central), "export_only");
  await post(ops, "/v1/tenant/delete", OWNER, { at: T0 });
  assert.equal(centralState(central), "deleting");
  const done = await post(ops, "/v1/tenant/delete", OWNER, { at: "2026-12-01T00:00:00.000Z" });
  assert.equal(done.body.state, "deleted");
  assert.equal(centralState(central), "deleted");
  const row = central.prepare("SELECT deleted_at, turso_db_id FROM tenant_db WHERE tenant_id = ?").get(BINDING) as {
    deleted_at: string;
    turso_db_id: string | null;
  };
  assert.equal(row.deleted_at, "2026-12-01T00:00:00.000Z");
  assert.equal(row.turso_db_id, null, "provider handles stay in the tenant's own record");
});

test("a restricting transition the registry cannot record changes nothing; a lifting one heals on retry (#15538)", async () => {
  const tenantStorage = freshTenancyDb();
  const central = freshTenancyDb();
  seedBinding(central);
  let refuseWrites = false;
  const base = fakeTenancyDb(central);
  const flaky = {
    prepare(query: string) {
      const stmt = base.prepare(query);
      return {
        bind(...values: Array<string | number | null>) {
          stmt.bind(...values);
          return this;
        },
        first: stmt.first.bind(stmt),
        async run(): Promise<unknown> {
          if (refuseWrites) throw new Error("registry offline");
          return stmt.run();
        },
      };
    },
  };
  const ops = makeOps(tenantStorage, { TENANCY_DB: flaky, TENANT_DB_PROVIDER: new FakeProvider() });
  await provisionedToActive(tenantStorage, ops);

  refuseWrites = true;
  let res = await post(ops, "/v1/tenant/suspend", OPERATOR);
  assert.equal(res.status, 503);
  assert.equal(res.body.error, "tenancy_registry_unavailable");
  assert.equal(tenantRow(tenantStorage)?.state, "active", "the suspension was not recorded");
  assert.equal(centralState(central), "active");

  refuseWrites = false;
  res = await post(ops, "/v1/tenant/suspend", OPERATOR);
  assert.equal(res.body.state, "suspended");
  assert.equal(centralState(central), "suspended");

  refuseWrites = true;
  res = await post(ops, "/v1/tenant/resume", OPERATOR);
  assert.equal(res.status, 503);
  assert.equal(tenantRow(tenantStorage)?.state, "active", "resume is recorded here first");
  assert.equal(centralState(central), "suspended", "the door still refuses: the safe side");

  refuseWrites = false;
  res = await post(ops, "/v1/tenant/resume", OPERATOR);
  assert.equal(res.status, 200);
  assert.equal(centralState(central), "active", "the idempotent retry publishes");
});

// #15538: "at any moment a tenant's log is DO-resident or D1-resident,
// and the registry row is where that fact is read from." The flip
// records a verified rehome's outcome on the central row first, then
// on the tenant's own row.
const REPORT = { snapshot: 12, delta: 2, authors: 4 };
const FLIP_AT = "2026-12-03T00:00:00.000Z";

function residency(db: DatabaseSync, binding: string = BINDING) {
  const row = db.prepare("SELECT event_log, event_log_rehomed_at FROM tenant_db WHERE tenant_id = ?").get(binding) as
    | { event_log: string; event_log_rehomed_at: string | null }
    | undefined;
  return row === undefined ? undefined : { ...row };
}

test("a verified rehome flips the event log to D1 on the central row and the tenant's own (#15538)", async () => {
  const tenantStorage = freshTenancyDb();
  const central = freshTenancyDb();
  seedBinding(central);
  const ops = makeOps(tenantStorage, { TENANCY_DB: fakeTenancyDb(central), TENANT_DB_PROVIDER: new FakeProvider() });
  await provisionedToActive(tenantStorage, ops);

  let res = await call(ops, "GET", "/v1/tenant/state", OWNER);
  assert.equal(res.body.event_log, "do", "a provisioned tenant's log starts in its DO");
  assert.equal(res.body.event_log_rehomed_at, null);
  assert.deepEqual(residency(central), { event_log: "do", event_log_rehomed_at: null });

  res = await post(ops, "/v1/tenant/event-log/flip", PLATFORM, { at: FLIP_AT, report: REPORT });
  assert.equal(res.status, 200);
  assert.equal(res.body.event_log, "d1");
  assert.equal(res.body.event_log_rehomed_at, FLIP_AT);
  assert.equal(res.body.state, "active", "the flip leaves the lifecycle state alone");
  assert.deepEqual(residency(tenantStorage), { event_log: "d1", event_log_rehomed_at: FLIP_AT });
  assert.deepEqual(residency(central), { event_log: "d1", event_log_rehomed_at: FLIP_AT });

  const journal = tenantStorage.prepare("SELECT event, detail FROM ops_journal WHERE event = 'event_log_d1'").all() as {
    event: string;
    detail: string;
  }[];
  assert.equal(journal.length, 1);
  assert.deepEqual(JSON.parse(journal[0].detail), { rehome: REPORT });

  // A repeat after the flip republishes the recorded fact: the first
  // flip's time stands, and no second journal entry is written.
  central
    .prepare("UPDATE tenant_db SET event_log = 'do', event_log_rehomed_at = NULL WHERE tenant_id = ?")
    .run(BINDING);
  res = await post(ops, "/v1/tenant/event-log/flip", PLATFORM, { at: "2026-12-09T00:00:00.000Z", report: REPORT });
  assert.equal(res.status, 200);
  assert.equal(res.body.event_log_rehomed_at, FLIP_AT);
  assert.deepEqual(residency(central), { event_log: "d1", event_log_rehomed_at: FLIP_AT });
  assert.equal(
    (tenantStorage.prepare("SELECT COUNT(*) AS n FROM ops_journal WHERE event = 'event_log_d1'").get() as { n: number })
      .n,
    1,
  );
});

test("the event-log flip is the platform's, needs a report, a d1 backend and a live tenant (#15538)", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const ops = makeOps(db, { TENANT_DB_PROVIDER: new FakeProvider() });
  await provisionedToActive(db, ops);

  for (const actor of [OWNER, OPERATOR, ABUSE]) {
    const res = await post(ops, "/v1/tenant/event-log/flip", actor, { report: REPORT });
    assert.equal(res.status, 403, `${actor.role} may not flip`);
  }
  for (const report of [undefined, {}, { ...REPORT, delta: -1 }, { ...REPORT, authors: 1.5 }, [1, 2, 3]]) {
    const res = await post(ops, "/v1/tenant/event-log/flip", PLATFORM, { report });
    assert.equal(res.status, 400);
    assert.equal(res.body.error, "rehome_report_missing");
  }
  assert.equal(residency(db)?.event_log, "do", "no refused flip changed the residency");

  // Suspended is a live state: a rehome may run behind a suspension.
  await post(ops, "/v1/tenant/suspend", OPERATOR);
  let res = await post(ops, "/v1/tenant/event-log/flip", PLATFORM, { at: FLIP_AT, report: REPORT });
  assert.equal(res.status, 200);
  assert.equal(res.body.state, "suspended");
  assert.equal(res.body.event_log, "d1");

  // Export-only is not: its log is on its way out, not moving.
  const other = freshTenancyDb();
  seedBinding(other);
  const exporting = makeOps(other, { TENANT_DB_PROVIDER: new FakeProvider() });
  await provisionedToActive(other, exporting);
  await post(exporting, "/v1/tenant/export-only", OWNER);
  res = await post(exporting, "/v1/tenant/event-log/flip", PLATFORM, { report: REPORT });
  assert.equal(res.status, 409);
  assert.equal(res.body.error, "invalid_transition");

  // A tenant on an older backend has no D1 database to move into.
  const turso = freshTenancyDb();
  seedBinding(turso);
  const tursoOps = makeOps(turso, { TENANT_DB_PROVIDER: new FakeProvider() });
  await post(tursoOps, "/v1/tenant/request", OWNER, { jurisdiction: "us", backend: "turso", at: T0 });
  res = await post(tursoOps, "/v1/tenant/event-log/flip", PLATFORM, { report: REPORT });
  assert.equal(res.status, 409);
  assert.equal(res.body.error, "not_a_d1_tenant");
  assert.equal(residency(turso)?.event_log, "do");
});

test("a flip the central registry cannot record changes nothing and heals on retry (#15538)", async () => {
  const tenantStorage = freshTenancyDb();
  const central = freshTenancyDb();
  seedBinding(central);
  let refuseWrites = false;
  const base = fakeTenancyDb(central);
  const flaky = {
    prepare(query: string) {
      const stmt = base.prepare(query);
      return {
        bind(...values: Array<string | number | null>) {
          stmt.bind(...values);
          return this;
        },
        first: stmt.first.bind(stmt),
        async run(): Promise<unknown> {
          if (refuseWrites) throw new Error("registry offline");
          return stmt.run();
        },
      };
    },
  };
  const ops = makeOps(tenantStorage, { TENANCY_DB: flaky, TENANT_DB_PROVIDER: new FakeProvider() });
  await provisionedToActive(tenantStorage, ops);

  refuseWrites = true;
  let res = await post(ops, "/v1/tenant/event-log/flip", PLATFORM, { at: FLIP_AT, report: REPORT });
  assert.equal(res.status, 503);
  assert.equal(res.body.error, "tenancy_registry_unavailable");
  assert.equal(residency(tenantStorage)?.event_log, "do", "the flip was not recorded locally");
  assert.equal(residency(central)?.event_log, "do");

  refuseWrites = false;
  res = await post(ops, "/v1/tenant/event-log/flip", PLATFORM, { at: FLIP_AT, report: REPORT });
  assert.equal(res.status, 200);
  assert.deepEqual(residency(central), { event_log: "d1", event_log_rehomed_at: FLIP_AT });
  assert.deepEqual(residency(tenantStorage), { event_log: "d1", event_log_rehomed_at: FLIP_AT });
});

test("the registry reads residency per tenant and refuses to invent a row it never published (#15538)", async () => {
  const central = freshTenancyDb();
  const registry = new TenancyRegistry(fakeTenancyDb(central) as never);
  assert.equal(await registry.eventLogResidency(BINDING), null, "no row, no residency");
  await assert.rejects(
    registry.publishEventLogResidency(BINDING, { eventLog: "d1", rehomedAt: FLIP_AT }),
    (e: unknown) => e instanceof FailClosed && e.code === "tenancy_registry_unavailable",
  );
  assert.equal(await registry.eventLogResidency(BINDING), null, "the failed publish created nothing");
  await assert.rejects(
    registry.publishEventLogResidency(BINDING, { eventLog: "turso" as never, rehomedAt: null }),
    (e: unknown) => e instanceof FailClosed && e.code === "invalid_event_log",
  );
});

test("whitespace-only TENANT_DELETION_COOLING_OFF_MS fails closed instead of coercing to zero", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const provider = new FakeProvider();
  const ops = makeOps(db, { TENANT_DB_PROVIDER: provider, TENANT_DELETION_COOLING_OFF_MS: "   " });
  await provisionedToActive(db, ops);
  await post(ops, "/v1/tenant/export-only", OWNER);
  let res = await post(ops, "/v1/tenant/delete", OWNER, { at: "2026-11-25T00:00:00.000Z" });
  assert.equal(res.body.state, "deleting");
  res = await post(ops, "/v1/tenant/delete", PLATFORM, { at: "2026-11-25T00:00:01.000Z" });
  assert.equal(res.status, 500);
  assert.equal(res.body.error, "cooling_off_misconfigured");
  assert.deepEqual(provider.dropCalls, []);
});

test("front-door credential revocation ignores caller-supplied body.at and creates consumed_door_proofs index", async () => {
  const db = freshTenancyDb();
  seedBinding(db);
  const ops = makeOps(db, {
    TENANT_DB_PROVIDER: new FakeProvider(),
    TENANT_TOKEN_ISSUER: {
      async issue() {
        return "tok-1";
      },
      async revoke() {},
    },
  });
  await post(ops, "/v1/tenant/request", OWNER, { jurisdiction: "us", backend: "turso", at: T0 });
  await post(ops, "/v1/tenant/provision", PLATFORM, { at: T0 });
  await post(ops, "/v1/tenant/bootstrap-observed", PLATFORM, { schemaVersion: 1, at: T0 });
  await post(ops, "/v1/tenant/activate", PLATFORM, { at: T0 });

  const issued = await post(ops, "/v1/tenant/credentials", OWNER, { scope: "readwrite" });
  assert.equal(issued.status, 200);
  const credId = String(issued.body.credential_id);

  // Verify the consumed_door_proofs_expires index was created during DO bootstrap.
  const idx = db
    .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'consumed_door_proofs_expires'")
    .get() as { name: string } | undefined;
  assert.equal(idx?.name, "consumed_door_proofs_expires");

  // Front-door request attempting to backdate revoked_at to 1970 must be ignored.
  const req = new Request("https://tenant-ops.internal/v1/tenant/credentials/revoke", {
    method: "POST",
    headers: {
      "content-type": "application/json",
      [HDR_ACTOR_ROLE]: OWNER.role,
      [HDR_ACTOR_ID]: OWNER.id,
      "x-hosted-front-door": "1",
    },
    body: JSON.stringify({ credentialId: credId, at: "1970-01-01T00:00:00.000Z" }),
  });
  const revokeRes = await ops.fetch(req);
  assert.equal(revokeRes.status, 200);
  const row = db.prepare("SELECT revoked_at FROM credential WHERE credential_id = ?").get(credId) as {
    revoked_at: string;
  };
  assert.notEqual(row.revoked_at, "1970-01-01T00:00:00.000Z");
});
