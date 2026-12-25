// #15538 dual-write slice: when a tenant D1 binding is present, the
// UserDO writes blob references to the per-tenant D1 record before the
// local `blobs` serving index, and removes them there first on delete.
//
// Oracle: after uploads and deletes through a bound UserDO, the D1
// record and the serving index agree exactly (reconcile plans nothing);
// a second tenant's database sees none of it; a D1 failure refuses the
// request with a retryable 503 and leaves the serving index unchanged;
// with no binding the paths behave as before.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { UserDO, HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED } from "../src/user-do.ts";
import type { D1Binding, D1BoundStatement } from "../src/d1-bridge-store.ts";
import { type BlobRef, D1BlobRefStore, reconcileServingIndex } from "../src/d1-blob-refs.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/** An in-memory D1 stand-in; `failing.on = true` makes every call throw,
 * as an unreachable database would. */
function fakeD1Binding(): D1Binding & { failing: { on: boolean } } {
  const db = new DatabaseSync(":memory:");
  const failing = { on: false };
  const guard = () => {
    if (failing.on) throw new Error("D1_ERROR: network connection lost");
  };
  const prepare = (query: string): D1BoundStatement => {
    let values: unknown[] = [];
    const statement: D1BoundStatement = {
      bind(...bound: Array<string | number | null | Uint8Array | ArrayBuffer>) {
        values = bound;
        return statement;
      },
      async run() {
        guard();
        db.prepare(query).run(...(values as never[]));
      },
      async all<T extends Record<string, unknown>>() {
        guard();
        return { results: db.prepare(query).all(...(values as never[])) as T[] };
      },
      async first<T extends Record<string, unknown>>() {
        guard();
        return (db.prepare(query).get(...(values as never[])) as T | undefined) ?? null;
      },
    };
    return statement;
  };
  return {
    failing,
    prepare,
    async batch<T>(statements: D1BoundStatement[]) {
      for (const statement of statements) await statement.run();
      return [] as T[];
    },
  };
}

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
    objects,
    async head(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(key: string) {
      const v = objects.get(key);
      if (!v) return null;
      return {
        size: v.byteLength,
        body: new ReadableStream({
          start(c) {
            c.enqueue(v);
            c.close();
          },
        }),
      };
    },
    async put(key: string, value: ArrayBuffer | Uint8Array) {
      objects.set(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

function makeDO(tenantDb?: D1Binding) {
  const sql = fakeSql();
  const state = {
    id: { name: A },
    storage: { sql },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
  };
  const env: Record<string, unknown> = { BLOBS_US: fakeBucket() };
  if (tenantDb) env.TENANT_DB = tenantDb;
  return { userDo: new UserDO(state as never, env as never), sql };
}

function routed(path: string, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, A);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  return new Request("https://do" + path, { ...init, headers });
}

async function put(userDo: UserDO, text: string): Promise<Response> {
  return userDo.fetch(routed("/v1/blobs", { method: "PUT", body: new TextEncoder().encode(text) }));
}

function servingIndex(sql: ReturnType<typeof fakeSql>): BlobRef[] {
  return sql
    .exec("SELECT hash, size, owner, created_at FROM blobs ORDER BY hash")
    .toArray()
    .map((r) => ({
      hash: String(r.hash),
      size: Number(r.size),
      owner: String(r.owner),
      created_at: String(r.created_at),
    }));
}

test("uploads and deletes keep the tenant D1 record and the serving index identical", async () => {
  const tenantDb = fakeD1Binding();
  const otherTenantDb = fakeD1Binding();
  const { userDo, sql } = makeDO(tenantDb);

  const first = (await (await put(userDo, "first blob")).json()) as { hash: string };
  const second = (await (await put(userDo, "second blob")).json()) as { hash: string };
  const again = await put(userDo, "first blob");
  assert.equal(again.status, 200, "a repeat upload of the same content still succeeds");

  const record = new D1BlobRefStore(tenantDb);
  const recorded = await record.list();
  assert.deepEqual(
    recorded.map((r) => r.hash),
    [first.hash, second.hash].sort(),
  );
  assert.ok(recorded.every((r) => r.owner === A));
  assert.deepEqual(recorded, servingIndex(sql), "the record and the serving index hold the same rows");
  assert.deepEqual(reconcileServingIndex(recorded, servingIndex(sql)), { add: [], drop: [], fix: [] });

  const del = await userDo.fetch(routed("/v1/blobs/" + first.hash, { method: "DELETE" }));
  assert.equal(del.status, 200);
  assert.deepEqual(
    (await record.list()).map((r) => r.hash),
    [second.hash],
  );
  assert.deepEqual(await record.list(), servingIndex(sql));

  const other = new D1BlobRefStore(otherTenantDb);
  await other.ensureSchema();
  assert.deepEqual(await other.list(), [], "another tenant's database never sees these references");
});

test("an unreachable tenant database refuses the upload and adds no serving row", async () => {
  const tenantDb = fakeD1Binding();
  const { userDo, sql } = makeDO(tenantDb);
  assert.equal((await put(userDo, "warm the schema")).status, 200);

  tenantDb.failing.on = true;
  const refused = await put(userDo, "cannot record this");
  assert.equal(refused.status, 503);
  assert.equal(refused.headers.get("retry-after"), "5");
  assert.equal(((await refused.json()) as { error: string }).error, "tenant_db_unavailable");
  assert.equal(servingIndex(sql).length, 1, "only the earlier upload is served");

  tenantDb.failing.on = false;
  assert.equal((await new D1BlobRefStore(tenantDb).list()).length, 1);
  assert.equal((await put(userDo, "cannot record this")).status, 200, "the retry succeeds once D1 is back");
  assert.deepEqual(await new D1BlobRefStore(tenantDb).list(), servingIndex(sql));
});

test("an unreachable tenant database refuses the delete and keeps the blob readable", async () => {
  const tenantDb = fakeD1Binding();
  const { userDo, sql } = makeDO(tenantDb);
  const { hash } = (await (await put(userDo, "keep me")).json()) as { hash: string };

  tenantDb.failing.on = true;
  const refused = await userDo.fetch(routed("/v1/blobs/" + hash, { method: "DELETE" }));
  assert.equal(refused.status, 503);
  assert.equal(((await refused.json()) as { error: string }).error, "tenant_db_unavailable");
  assert.equal((await userDo.fetch(routed("/v1/blobs/" + hash))).status, 200, "the reference still serves");

  tenantDb.failing.on = false;
  assert.deepEqual(await new D1BlobRefStore(tenantDb).list(), servingIndex(sql));
});

test("a failed schema bootstrap is refused, then retried on the next request", async () => {
  const tenantDb = fakeD1Binding();
  const { userDo, sql } = makeDO(tenantDb);

  tenantDb.failing.on = true;
  assert.equal((await put(userDo, "too early")).status, 503);
  assert.equal(servingIndex(sql).length, 0);

  tenantDb.failing.on = false;
  assert.equal((await put(userDo, "too early")).status, 200);
  assert.deepEqual(await new D1BlobRefStore(tenantDb).list(), servingIndex(sql));
});

test("with no tenant database bound, uploads and deletes use the serving index alone", async () => {
  const { userDo, sql } = makeDO();
  const { hash } = (await (await put(userDo, "local only")).json()) as { hash: string };
  assert.equal(servingIndex(sql).length, 1);
  assert.equal((await userDo.fetch(routed("/v1/blobs/" + hash, { method: "DELETE" }))).status, 200);
  assert.equal(servingIndex(sql).length, 0);
});
