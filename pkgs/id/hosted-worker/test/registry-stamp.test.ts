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

test("a verified stamp is read again once it is older than the maximum age", async () => {
  let clock = 1_000;
  const check = new RegistryStampCheck(10_000, () => clock);
  const stamp = await registryStamp(ROW);
  let row: RegistryBinding = ROW;
  let reads = 0;
  const read = async () => {
    reads++;
    return row;
  };
  await check.check(stamp, read);
  clock += 9_999;
  await check.check(stamp, read);
  assert.equal(reads, 1);
  // The row changes and nobody drops the stamp: the object notices
  // within the maximum age.
  row = { ...ROW, bindingStatus: "superseded" };
  clock += 1;
  await assert.rejects(check.check(stamp, read), { code: "registry_stale" });
  assert.equal(reads, 2);
});

test("with the cache on, a bodyless request routes on the cached row", async () => {
  const rows = { current: { ...ACTIVE } };
  const registry = switchableRegistry(rows);
  const { env, forwarded } = world(registry.db);
  const cached = { ...env, REGISTRY_CACHE_TTL_MS: "60000" };
  for (let i = 0; i < 3; i++) {
    const response = await worker.fetch(front("/v1/state"), cached as never);
    assert.equal(response.status, 200);
  }
  // One front-door read fills the cache, the object verifies once,
  // and the next two requests read nothing central.
  assert.equal(registry.reads(), 2);
  assert.equal(new Set(forwarded).size, 1);
});

test("a stale cached row is refused by the object and retried once on a fresh read", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  const rows = { current: { ...ACTIVE, binding_id: A } };
  const registry = switchableRegistry(rows);
  const { env } = world(registry.db);
  const cached = { ...env, REGISTRY_CACHE_TTL_MS: "60000" };
  // Warm the cache, possibly from an earlier test: the row may already be cached.
  assert.equal((await worker.fetch(front("/v1/state"), cached as never)).status, 200);
  // The row changes centrally: the cached copy no longer matches.
  rows.current = { ...ACTIVE, account_state: "suspended" };
  // Within the object's verify age a cached row is still served: that
  // is the bounded window. Past it, the object reads the row again.
  t.mock.timers.tick(10_001);
  const before = registry.reads();
  const response = await worker.fetch(front("/v1/state"), cached as never);
  // The object read the new row and refused, the front door dropped
  // its copy, reread and refused the suspended account itself.
  assert.equal(response.status, 403);
  assert.equal(((await response.json()) as { error: string }).error, "registry_account_inactive");
  assert.equal(registry.reads() - before, 2);
  // The refusal is not cached: once the account is active again it is served.
  rows.current = { ...ACTIVE };
  assert.equal((await worker.fetch(front("/v1/state"), cached as never)).status, 200);
});

async function kvValue(env: unknown, key: string): Promise<unknown> {
  const response = await worker.fetch(front(`/v1/kv/${key}`), env as never);
  return ((await response.json()) as { value?: unknown }).value;
}

function put(path: string, body: string, declared: string | null = String(new TextEncoder().encode(body).length)) {
  const headers = new Headers({ authorization: `Bearer ${CALLER_TOKEN}` });
  if (declared !== null) headers.set("content-length", declared);
  return new Request("https://hosted.example" + path, { method: "PUT", headers, body });
}

test("with the cache on, a small write routes on the cached row and verifies within a second", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  const rows = { current: { ...ACTIVE } };
  const registry = switchableRegistry(rows);
  const { env } = world(registry.db);
  const cached = { ...env, REGISTRY_CACHE_TTL_MS: "60000" };
  assert.equal((await worker.fetch(front("/v1/state"), cached as never)).status, 200);
  const before = registry.reads();
  for (let i = 0; i < 3; i++) {
    assert.equal((await worker.fetch(put("/v1/kv/k", `v${i}`), cached as never)).status, 200);
  }
  // The front door read nothing, and the object's verified stamp was
  // young enough for every write.
  assert.equal(registry.reads() - before, 0);
  // Past the write verify age the object reads its row once more.
  t.mock.timers.tick(1_001);
  assert.equal((await worker.fetch(put("/v1/kv/k", "v3"), cached as never)).status, 200);
  assert.equal(registry.reads() - before, 1);
  assert.equal(await kvValue(cached, "k"), "v3");
});

test("a write on a stale cached row is retried once with the same body", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  const rows = { current: { ...ACTIVE } };
  const registry = switchableRegistry(rows);
  const { env } = world(registry.db);
  const cached = { ...env, REGISTRY_CACHE_TTL_MS: "60000" };
  assert.equal((await worker.fetch(front("/v1/state"), cached as never)).status, 200);
  // A fact changes that still routes to the same object.
  rows.current = { ...ACTIVE, iroh_id: "ab".repeat(32) };
  t.mock.timers.tick(1_001);
  const before = registry.reads();
  const response = await worker.fetch(put("/v1/kv/r", "kept"), cached as never);
  assert.equal(response.status, 200);
  // The object read the new row and refused, then the front door read
  // it fresh and sent the held body again.
  assert.equal(registry.reads() - before, 2);
  assert.equal(await kvValue(cached, "r"), "kept");
});

test("a suspended tenant's writes are refused within the write verify age", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: Date.now() });
  const rows = { current: { ...ACTIVE } };
  const registry = switchableRegistry(rows);
  const { env } = world(registry.db);
  const cached = { ...env, REGISTRY_CACHE_TTL_MS: "60000" };
  assert.equal((await worker.fetch(put("/v1/kv/s", "before"), cached as never)).status, 200);
  assert.equal((await worker.fetch(put("/v1/kv/s", "warm"), cached as never)).status, 200);
  rows.current = { ...ACTIVE, tenant_state: "suspended" };
  t.mock.timers.tick(1_001);
  const response = await worker.fetch(put("/v1/kv/s", "after"), cached as never);
  assert.equal(response.status, 403);
  assert.equal(((await response.json()) as { error: string }).error, "tenant_suspended");
  // Reads stay open while suspended, and the refused write left no trace.
  assert.equal(await kvValue(cached, "s"), "warm");
});

test("writes with no declared length or over the replay limit, and tenancy routes, read the registry fresh", async () => {
  const rows = { current: { ...ACTIVE } };
  const registry = switchableRegistry(rows);
  const { env } = world(registry.db);
  const cached = { ...env, REGISTRY_CACHE_TTL_MS: "60000" };
  await worker.fetch(front("/v1/state"), cached as never);
  let before = registry.reads();
  await worker.fetch(put("/v1/kv/k", "v", null), cached as never);
  assert.ok(registry.reads() - before >= 1, "a write of unknown length reads the registry");
  before = registry.reads();
  await worker.fetch(put("/v1/kv/k", "v", String(1024 * 1024 + 1)), cached as never);
  assert.ok(registry.reads() - before >= 1, "a write over the replay limit reads the registry");
  const mid = registry.reads();
  await worker.fetch(front("/v1/tenant"), cached as never);
  assert.equal(registry.reads() - mid, 1, "a tenancy route reads the registry");
});

test("the cache TTL must be a bounded whole number of milliseconds", async () => {
  const { registryCacheTtl } = await import("../src/registry-stamp.ts");
  assert.equal(registryCacheTtl(undefined), 0);
  assert.equal(registryCacheTtl(""), 0);
  assert.equal(registryCacheTtl("0"), 0);
  assert.equal(registryCacheTtl("5000"), 5000);
  assert.throws(() => registryCacheTtl("-1"), { code: "invalid_registry_cache_ttl" });
  assert.throws(() => registryCacheTtl("3600001"), { code: "invalid_registry_cache_ttl" });
});

test("the row cache expires entries and evicts the oldest when full", async () => {
  const { RegistryRowCache } = await import("../src/registry-stamp.ts");
  let clock = 0;
  const cache = new RegistryRowCache(2, () => clock);
  cache.set("a", ROW, "s1");
  cache.set("b", ROW, "s2");
  cache.set("c", ROW, "s3");
  assert.equal(cache.size, 2);
  assert.equal(cache.get("a", 1000), null);
  assert.equal(cache.get("b", 1000)?.stamp, "s2");
  clock = 1000;
  assert.equal(cache.get("b", 1000), null);
});

test("a drop makes the object read its row again on the next stamped request", async () => {
  const rows = { current: { ...ACTIVE } };
  const registry = switchableRegistry(rows);
  const { env, drop } = worldWithDrop(registry.db);
  assert.equal((await worker.fetch(front("/v1/state"), env as never)).status, 200);
  assert.equal((await worker.fetch(front("/v1/state"), env as never)).status, 200);
  const before = registry.reads();
  assert.equal((await drop()).status, 204);
  assert.equal((await worker.fetch(front("/v1/state"), env as never)).status, 200);
  // One front-door read and one object read after the drop.
  assert.equal(registry.reads() - before, 2);
});

test("a client cannot reach the drop route through the front door", async () => {
  const rows = { current: { ...ACTIVE } };
  const { env } = world(switchableRegistry(rows).db);
  const request = new Request("https://hosted.example/v1/registry/drop", {
    method: "POST",
    headers: { authorization: `Bearer ${CALLER_TOKEN}`, "x-hosted-registry-drop": "1" },
  });
  const response = await worker.fetch(request, env as never);
  assert.notEqual(response.status, 204);
});

function worldWithDrop(tenancyDb: TenancyDatabase) {
  const userDO = new UserDO(
    {
      id: { name: A },
      storage: { sql: fakeSql() },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    } as never,
    { TENANCY_DB: tenancyDb } as never,
  );
  const ns = {
    jurisdiction() {
      return ns;
    },
    idFromName(name: string) {
      return { name };
    },
    get() {
      return { fetch: (r: Request) => userDO.fetch(r) };
    },
  };
  return {
    env: { USERS: ns, TENANCY_DB: tenancyDb, FRONT_DOOR_CALLERS: CALLERS },
    drop: () =>
      userDO.fetch(
        new Request("https://user.internal/v1/registry/drop", {
          method: "POST",
          headers: { "x-hosted-registry-drop": "1" },
        }),
      ),
  };
}
