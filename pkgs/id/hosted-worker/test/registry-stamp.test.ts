import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import worker from "../src/worker.ts";
import { UserDO } from "../src/user-do.ts";
import { HDR_REGISTRY_STAMP, RegistryStampCheck, registryStamp } from "../src/registry-stamp.ts";
import type { RegistryBinding, TenancyDatabase } from "../src/tenancy-registry.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CALLER_TOKEN = "registry-stamp-test-caller";
const CALLERS = JSON.stringify([{ token: CALLER_TOKEN, bindingId: A, jurisdiction: "us" }]);

const ROW: RegistryBinding = {
  bindingId: A,
  bindingStatus: "active",
  accountState: "active",
  tenantState: "active",
  tenantJurisdiction: "us",
  tenantDatabaseId: null,
  tenantBackend: null,
  tenantWorkerActivation: null,
};

test("a stamp changes with every fact the front door routes on", async () => {
  const base = await registryStamp(ROW);
  assert.match(base, /^[0-9a-f]{32}$/);
  assert.equal(await registryStamp({ ...ROW }), base);
  const changes: Partial<RegistryBinding>[] = [
    { bindingStatus: "rebind_pending" },
    { accountState: "suspended" },
    { irohId: "ab".repeat(32) },
    { tenantState: "suspended" },
    { tenantJurisdiction: "eu" },
    { tenantDatabaseId: "db-1", tenantBackend: "d1" },
    { tenantWorkerActivation: { databaseId: "db-1", scriptName: "s", moduleDigest: "d" } as never },
  ];
  const seen = new Set([base]);
  for (const change of changes) {
    const stamp = await registryStamp({ ...ROW, ...change });
    assert.ok(!seen.has(stamp), `stamp unchanged by ${JSON.stringify(change)}`);
    seen.add(stamp);
  }
});

test("a verified stamp is served without a read until it is dropped", async () => {
  const check = new RegistryStampCheck();
  const stamp = await registryStamp(ROW);
  let reads = 0;
  const read = async () => {
    reads++;
    return ROW;
  };
  await check.check(stamp, read);
  await check.check(stamp, read);
  assert.equal(reads, 1);
  check.drop();
  await check.check(stamp, read);
  assert.equal(reads, 2);
});

test("a stamp that differs from the central row is refused", async () => {
  const check = new RegistryStampCheck();
  const old = await registryStamp(ROW);
  const now: RegistryBinding = { ...ROW, accountState: "suspended" };
  await check.check(old, async () => ROW);
  check.drop();
  await assert.rejects(
    check.check(old, async () => now),
    { code: "registry_stale", status: 409 },
  );
  // The fresh stamp is remembered, so a request routed on it needs no read.
  await check.check(await registryStamp(now), async () => {
    throw new Error("no read expected");
  });
  await assert.rejects(
    check.check(old, async () => null),
    { code: "registry_stale" },
  );
  await assert.rejects(
    check.check("nope", async () => ROW),
    { code: "invalid_registry_stamp", status: 400 },
  );
});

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

/** A registry whose answer can change between the front door's read
 * and the object's own read. */
function switchableRegistry(rows: { current: Record<string, unknown> }) {
  let reads = 0;
  const db: TenancyDatabase = {
    prepare(_query: string) {
      return {
        bind(_bindingId: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              reads++;
              return { ...rows.current } as T;
            },
          };
        },
      };
    },
  };
  return { db, reads: () => reads };
}

function world(tenancyDb: TenancyDatabase, objectSeesRegistry = true) {
  const forwarded: (string | null)[] = [];
  const userDO = new UserDO(
    {
      id: { name: A },
      storage: { sql: fakeSql() },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    } as never,
    { ...(objectSeesRegistry ? { TENANCY_DB: tenancyDb } : {}) } as never,
  );
  const ns = {
    jurisdiction() {
      return ns;
    },
    idFromName(name: string) {
      return { name };
    },
    get() {
      return {
        fetch: (r: Request) => {
          forwarded.push(r.headers.get(HDR_REGISTRY_STAMP));
          return userDO.fetch(r);
        },
      };
    },
  };
  return { env: { USERS: ns, TENANCY_DB: tenancyDb, FRONT_DOOR_CALLERS: CALLERS }, forwarded };
}

function front(path: string, stamp?: string): Request {
  const headers = new Headers({ authorization: `Bearer ${CALLER_TOKEN}` });
  if (stamp !== undefined) headers.set(HDR_REGISTRY_STAMP, stamp);
  return new Request("https://hosted.example" + path, { headers });
}

const ACTIVE = {
  binding_id: A,
  binding_status: "active",
  account_state: "active",
  tenant_state: "active",
  tenant_jurisdiction: "us",
};

test("the front door forwards its row's stamp and the object verifies it once", async () => {
  const rows = { current: { ...ACTIVE } };
  const registry = switchableRegistry(rows);
  const { env, forwarded } = world(registry.db);
  const first = await worker.fetch(front("/v1/state"), env as never);
  assert.equal(first.status, 200);
  const second = await worker.fetch(front("/v1/state"), env as never);
  assert.equal(second.status, 200);
  // Two front-door reads and one object read: the object verified the
  // stamp on its first request and matched it on the second.
  assert.equal(registry.reads(), 3);
  assert.equal(forwarded.length, 2);
  assert.match(forwarded[0] ?? "", /^[0-9a-f]{32}$/);
  assert.equal(forwarded[0], forwarded[1]);
});

test("a client cannot supply its own stamp", async () => {
  const rows = { current: { ...ACTIVE } };
  const { env, forwarded } = world(switchableRegistry(rows).db);
  const response = await worker.fetch(front("/v1/state", "0".repeat(32)), env as never);
  assert.equal(response.status, 200);
  assert.notEqual(forwarded[0], "0".repeat(32));
});

test("a request routed on a row that changed before the object read it is refused", async () => {
  const rows = { current: { ...ACTIVE } };
  let frontReads = 0;
  const db: TenancyDatabase = {
    prepare(_query: string) {
      return {
        bind(_bindingId: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              frontReads++;
              const row = { ...rows.current } as T;
              // The row changes right after the front door's read.
              rows.current = { ...ACTIVE, tenant_state: "suspended" };
              return row;
            },
          };
        },
      };
    },
  };
  const { env } = world(db);
  const response = await worker.fetch(front("/v1/state"), env as never);
  assert.equal(response.status, 409);
  assert.equal(((await response.json()) as { error: string }).error, "registry_stale");
  assert.equal(frontReads, 2);
});

test("an object without the registry binding serves as before", async () => {
  const rows = { current: { ...ACTIVE } };
  const registry = switchableRegistry(rows);
  const { env } = world(registry.db, false);
  const response = await worker.fetch(front("/v1/state"), env as never);
  assert.equal(response.status, 200);
  assert.equal(registry.reads(), 1);
});
