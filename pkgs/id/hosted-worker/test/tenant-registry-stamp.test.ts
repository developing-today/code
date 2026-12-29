import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import worker from "../src/worker.ts";
import { UserDO } from "../src/user-do.ts";
import { TenantOpsDO } from "../src/tenant-ops.ts";
import {
  HDR_REGISTRY_CACHED,
  HDR_REGISTRY_STAMP,
  HDR_REGISTRY_VERIFIED,
  REGISTRY_STAMP_PATH,
  registryStamp,
} from "../src/registry-stamp.ts";
import type { RegistryBinding, TenancyDatabase } from "../src/tenancy-registry.ts";
import { HDR_ROUTED, HDR_JURISDICTION, HDR_BINDING } from "../src/user-do.ts";
import { TenancyRegistry } from "../src/tenancy-registry.ts";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const MIGRATIONS_DIR = join(dirname(fileURLToPath(import.meta.url)), "..", "tenancy", "migrations");

// #30203 slice 5: a tenant Worker script's UserDO has no TENANCY_DB,
// so it reads its registry stamp from the hosted worker's TenantOpsDO.
// The front door caches a tenant script's row only once the script has
// answered that it verified the stamp.

const DB = "11111111-2222-3333-4444-555555555555";

function fakeSql(db = new DatabaseSync(":memory:")) {
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*(SELECT|PRAGMA|WITH)/i.test(query) || /\bRETURNING\b/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function rowFor(bindingId: string): RegistryBinding {
  return {
    bindingId,
    bindingStatus: "active",
    accountState: "active",
    tenantState: "active",
    tenantJurisdiction: "us",
    tenantDatabaseId: DB,
    tenantBackend: "d1",
    tenantWorkerActivation: null,
  };
}

/** The tenant script's UserDO, with a TenantOpsDO stand-in that
 * answers the central stamp from `current`. */
function tenantObject(bindingId: string, current: { stamp: string | null; up: boolean }) {
  let opsCalls = 0;
  const asked: (string | null)[] = [];
  const ops = {
    jurisdiction() {
      return ops;
    },
    idFromName(name: string) {
      return { name };
    },
    get() {
      return {
        async fetch(req: Request) {
          opsCalls++;
          asked.push(req.headers.get("x-tenant-database-id"));
          assert.equal(new URL(req.url).pathname, REGISTRY_STAMP_PATH);
          if (!current.up) return new Response("down", { status: 503 });
          return Response.json({ stamp: current.stamp });
        },
      };
    },
  };
  const sql = fakeSql();
  // The script serves only once its state transfer was activated.
  sql.exec("CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)");
  sql.exec(
    "INSERT INTO meta (key, value) VALUES ('migration_activated', ?)",
    JSON.stringify({ tenant_database_id: DB, digest: "d".repeat(64), migration_id: "m-1", routing_epoch: 1 }),
  );
  const userDO = new UserDO(
    {
      id: { name: bindingId },
      storage: { sql },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    } as never,
    { TENANT_OPS: ops, TENANT_DB_ID: DB } as never,
  );
  return { userDO, opsCalls: () => opsCalls, asked };
}

function routed(bindingId: string, stamp: string): Request {
  return new Request("https://tenant.internal/v1/state", {
    headers: {
      [HDR_ROUTED]: "restricted",
      [HDR_JURISDICTION]: "us",
      [HDR_BINDING]: bindingId,
      [HDR_REGISTRY_STAMP]: stamp,
    },
  });
}

test("a tenant script's object verifies its stamp through TenantOpsDO and says so", async () => {
  const bindingId = "c1".repeat(16);
  const stamp = await registryStamp(rowFor(bindingId));
  const current = { stamp: stamp as string | null, up: true };
  const { userDO, opsCalls, asked } = tenantObject(bindingId, current);
  const first = await userDO.fetch(routed(bindingId, stamp));
  assert.equal(first.status, 200);
  assert.equal(first.headers.get(HDR_REGISTRY_VERIFIED), "1");
  const second = await userDO.fetch(routed(bindingId, stamp));
  assert.equal(second.headers.get(HDR_REGISTRY_VERIFIED), "1");
  // Verified once, then matched from memory.
  assert.equal(opsCalls(), 1);
  assert.deepEqual(asked, [DB]);
});

test("a tenant script's object refuses a stamp the central row no longer has", async () => {
  const bindingId = "c2".repeat(16);
  const old = await registryStamp(rowFor(bindingId));
  const current = {
    stamp: (await registryStamp({ ...rowFor(bindingId), tenantState: "suspended" })) as string | null,
    up: true,
  };
  const { userDO } = tenantObject(bindingId, current);
  const res = await userDO.fetch(routed(bindingId, old));
  assert.equal(res.status, 409);
  assert.equal(((await res.json()) as { error: string }).error, "registry_stale");
  // A row that names another database answers no stamp: also stale.
  const other = tenantObject("c3".repeat(16), { stamp: null, up: true });
  const refused = await other.userDO.fetch(routed("c3".repeat(16), old));
  assert.equal(refused.status, 409);
});

test("a tenant script that cannot reach TenantOpsDO serves unverified, as before", async () => {
  const bindingId = "c4".repeat(16);
  const stamp = await registryStamp(rowFor(bindingId));
  const { userDO } = tenantObject(bindingId, { stamp, up: false });
  const res = await userDO.fetch(routed(bindingId, stamp));
  assert.equal(res.status, 200);
  assert.equal(res.headers.get(HDR_REGISTRY_VERIFIED), null);
});

function tenancyDb(row: () => Record<string, unknown>): { db: TenancyDatabase; reads: () => number } {
  let reads = 0;
  const db: TenancyDatabase = {
    prepare(_query: string) {
      return {
        bind(_bindingId: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              reads++;
              return { ...row() } as T;
            },
          };
        },
      };
    },
  };
  return { db, reads: () => reads };
}

function centralRow(bindingId: string, database = DB) {
  return {
    binding_id: bindingId,
    binding_status: "active",
    account_state: "active",
    tenant_state: "active",
    tenant_jurisdiction: "us",
    tenant_backend: "d1",
    tenant_database_id: database,
    tenant_worker_activation: null,
  };
}

function opsObject(bindingId: string, db: TenancyDatabase) {
  const local = new DatabaseSync(":memory:");
  for (const f of readdirSync(MIGRATIONS_DIR)
    .filter((n) => n.endsWith(".sql"))
    .sort()) {
    local.exec(readFileSync(join(MIGRATIONS_DIR, f), "utf8"));
  }
  const sql = fakeSql(local);
  return new TenantOpsDO(
    {
      id: { toString: () => bindingId, name: bindingId, jurisdiction: "us" },
      storage: { sql },
      blockConcurrencyWhile: (fn: () => unknown) => fn(),
    } as never,
    { TENANCY_DB: db } as never,
  );
}

test("TenantOpsDO answers the stamp only for the database the row names, and never to a client", async () => {
  const bindingId = "c5".repeat(16);
  const central = tenancyDb(() => centralRow(bindingId));
  const ops = opsObject(bindingId, central.db);
  const ask = (database: string, viaFrontDoor = false) =>
    ops.fetch(
      new Request(`https://tenant-ops${REGISTRY_STAMP_PATH}`, {
        headers: {
          "x-tenant-database-id": database,
          ...(viaFrontDoor ? { "x-hosted-front-door": "1" } : {}),
        },
      }),
    );
  const probe = await ask(DB);
  assert.equal(probe.status, 200);
  const { stamp } = (await probe.json()) as { stamp: string | null };
  const row = await new TenancyRegistry(central.db).binding(bindingId);
  assert.ok(row);
  const expected = await registryStamp(row);
  assert.equal(stamp, expected);
  const other = (await (await ask("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")).json()) as { stamp: string | null };
  assert.equal(other.stamp, null);
  assert.equal((await ask(DB, true)).status, 404);
});

function tenantFrontDoor(bindingId: string, verifies: boolean) {
  const central = tenancyDb(() => ({
    ...centralRow(bindingId),
    tenant_worker_activation: JSON.stringify({
      databaseId: DB,
      scriptName: `tenant-d1-${DB}`,
      moduleDigest: "a".repeat(64),
      stateDigest: "b".repeat(64),
      migrationId: "tenant-worker-migration",
      activatedAt: "2026-12-24T00:00:00.000Z",
    }),
  }));
  const seen: { stamp: string | null; cached: string | null }[] = [];
  const workers = {
    get(_script: string) {
      return {
        async fetch(req: Request) {
          seen.push({ stamp: req.headers.get(HDR_REGISTRY_STAMP), cached: req.headers.get(HDR_REGISTRY_CACHED) });
          return new Response("ok", { headers: verifies ? { [HDR_REGISTRY_VERIFIED]: "1" } : {} });
        },
      };
    },
  };
  const token = `tenant-stamp-${bindingId.slice(0, 4)}`;
  const env = {
    TENANCY_DB: central.db,
    TENANT_WORKERS: workers,
    REGISTRY_CACHE_TTL_MS: "60000",
    FRONT_DOOR_CALLERS: JSON.stringify([{ token, bindingId, jurisdiction: "us" }]),
    USERS: {
      jurisdiction() {
        throw new Error("a D1 tenant never reaches the shared namespace");
      },
    },
  };
  const send = () =>
    worker.fetch(
      new Request("https://hosted.example/v1/state", { headers: { authorization: `Bearer ${token}` } }),
      env as never,
    );
  return { send, reads: central.reads, seen };
}

test("the front door caches a tenant script's row only once the script verifies stamps", async () => {
  const old = tenantFrontDoor("c6".repeat(16), false);
  for (let i = 0; i < 3; i++) assert.equal((await old.send()).status, 200);
  // A script that says nothing is routed on a fresh read every time,
  // and still gets the stamp.
  assert.equal(old.reads(), 3);
  assert.ok(old.seen.every((s) => /^[0-9a-f]{32}$/.test(s.stamp ?? "") && s.cached === null));

  const fresh = tenantFrontDoor("c7".repeat(16), true);
  for (let i = 0; i < 3; i++) assert.equal((await fresh.send()).status, 200);
  assert.equal(fresh.reads(), 1);
  assert.deepEqual(
    fresh.seen.map((s) => s.cached),
    [null, "1", "1"],
  );
  assert.equal(new Set(fresh.seen.map((s) => s.stamp)).size, 1);
});

test("a stale cached route to a tenant script is refused there and retried on a fresh read", async () => {
  const bindingId = "c8".repeat(16);
  let iroh = "ab".repeat(32);
  const central = tenancyDb(() => ({
    ...centralRow(bindingId),
    iroh_id: iroh,
    tenant_worker_activation: JSON.stringify({
      databaseId: DB,
      scriptName: `tenant-d1-${DB}`,
      moduleDigest: "a".repeat(64),
      stateDigest: "b".repeat(64),
      migrationId: "tenant-worker-migration",
      activatedAt: "2026-12-24T00:00:00.000Z",
    }),
  }));
  // The script's TenantOpsDO answers from the same central row.
  const live = { stamp: null as string | null, up: true };
  const refresh = async () => {
    const row = await new TenancyRegistry(central.db).binding(bindingId);
    live.stamp = row === null ? null : await registryStamp(row);
  };
  let script = tenantObject(bindingId, live);
  const statuses: number[] = [];
  const workers = {
    get(_name: string) {
      return {
        async fetch(req: Request) {
          await refresh();
          const res = await script.userDO.fetch(req);
          statuses.push(res.status);
          return res;
        },
      };
    },
  };
  const token = "tenant-stamp-stale";
  const env = {
    TENANCY_DB: central.db,
    TENANT_WORKERS: workers,
    REGISTRY_CACHE_TTL_MS: "60000",
    FRONT_DOOR_CALLERS: JSON.stringify([{ token, bindingId, jurisdiction: "us" }]),
  };
  const send = () =>
    worker.fetch(
      new Request("https://hosted.example/v1/state", { headers: { authorization: `Bearer ${token}` } }),
      env as never,
    );
  assert.equal((await send()).status, 200);
  assert.equal((await send()).status, 200);
  // The row changes and the script's object is evicted: its next
  // request reads the central row through TenantOpsDO.
  iroh = "cd".repeat(32);
  script = tenantObject(bindingId, live);
  const after = await send();
  assert.equal(after.status, 200);
  // The cached route was refused once, then routed on a fresh read.
  assert.deepEqual(statuses.slice(-2), [409, 200]);
});
