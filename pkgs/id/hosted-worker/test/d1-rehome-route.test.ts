// #15538: a tenant's UserDO runs its own D1 rehome on the migration
// principal's request (POST /v1/migration/rehome-d1).
//
// Oracle: the route copies the event log (by replay) and the blob
// references into the bound tenant D1 database and verifies both;
// the source tables are untouched; a second run confirms the earlier
// copy instead of refusing; a conflicting record refuses with 409;
// no binding refuses with 503; only the migration principal reaches it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { UserDO, HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED } from "../src/user-do.ts";
import { HDR_MIGRATION } from "../src/migration-fence.ts";
import { BridgeStore } from "../src/bridge-store.ts";
import { D1BridgeStore, type D1Binding, type D1BoundStatement } from "../src/d1-bridge-store.ts";
import { D1BlobRefStore, reconcileServingIndex, type BlobRef } from "../src/d1-blob-refs.ts";
import { importIdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

function fakeD1Binding(): D1Binding {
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

/** One object's storage, and a UserDO over it with or without a
 * tenant D1 binding. Two DOs over the same storage model the object
 * before and after its tenant database was bound. */
function storage() {
  const sql = fakeSql();
  const bucket = fakeBucket();
  const open = (tenantDb?: D1Binding) => {
    const state = {
      id: { name: A },
      storage: { sql },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    };
    const env: Record<string, unknown> = { BLOBS_US: bucket };
    if (tenantDb) env.TENANT_DB = tenantDb;
    return new UserDO(state as never, env as never);
  };
  return { sql, open };
}

function routed(path: string, init: RequestInit = {}, migration = true): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, A);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  if (migration) headers.set(HDR_MIGRATION, "1");
  return new Request("https://do" + path, { ...init, headers });
}

const rehome = (userDo: UserDO, migration = true) =>
  userDo.fetch(routed("/v1/migration/rehome-d1", { method: "POST" }, migration));

async function put(userDo: UserDO, text: string): Promise<string> {
  const res = await userDo.fetch(routed("/v1/blobs", { method: "PUT", body: new TextEncoder().encode(text) }, false));
  assert.equal(res.status, 200);
  return ((await res.json()) as { hash: string }).hash;
}

async function chain(fill: number, count: number): Promise<SignedEvent[]> {
  const key = await importIdKey(new Uint8Array(32).fill(fill));
  const events: SignedEvent[] = [];
  for (let seq = 0; seq < count; seq++) {
    events.push(
      await signEvent(key, {
        seq,
        backlink: seq === 0 ? null : events[seq - 1].idBytes,
        kind: "message",
        body: new TextEncoder().encode(`body ${seq}`),
      }),
    );
  }
  return events;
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

/** An object with two blobs and two authors' chains, written before
 * any tenant database was bound. */
async function seeded() {
  const s = storage();
  const before = s.open();
  await put(before, "first blob");
  await put(before, "second blob");
  const store = new BridgeStore(s.sql as never);
  store.ingestBatch(await chain(81, 3), 1_000);
  store.ingestBatch(await chain(82, 2), 1_000);
  return s;
}

test("the rehome route copies the event log and blob references and verifies both", async () => {
  const s = await seeded();
  const db = fakeD1Binding();
  const shape = new BridgeStore(s.sql as never).canonical();
  const index = servingIndex(s.sql);

  const res = await rehome(s.open(db));
  assert.equal(res.status, 200);
  assert.deepEqual(await res.json(), {
    events: { snapshot: 5, delta: 0, authors: 2, already_rehomed: false },
    blobs: { recorded: 2, present: 0 },
  });

  const d1 = new D1BridgeStore(db);
  assert.deepEqual(await d1.canonical(), shape, "the D1 event log has the source's shape");
  const record = await new D1BlobRefStore(db).list();
  assert.deepEqual(reconcileServingIndex(record, index), { add: [], drop: [], fix: [] });
  assert.deepEqual(new BridgeStore(s.sql as never).canonical(), shape, "the source event log is untouched");
  assert.deepEqual(servingIndex(s.sql), index, "the serving index is untouched");
});

test("a second run confirms the earlier copy instead of refusing", async () => {
  const s = await seeded();
  const db = fakeD1Binding();
  assert.equal((await rehome(s.open(db))).status, 200);
  const again = await rehome(s.open(db));
  assert.equal(again.status, 200);
  assert.deepEqual(await again.json(), {
    events: { snapshot: 0, delta: 0, authors: 2, already_rehomed: true },
    blobs: { recorded: 0, present: 2 },
  });
});

test("a D1 event log that differs from the source refuses with 409", async () => {
  const s = await seeded();
  const db = fakeD1Binding();
  assert.equal((await rehome(s.open(db))).status, 200);
  // The source takes an event the D1 copy never saw.
  new BridgeStore(s.sql as never).ingestBatch(await chain(83, 1), 2_000);
  const res = await rehome(s.open(db));
  assert.equal(res.status, 409);
  assert.equal(((await res.json()) as { error: string }).error, "rehome_mismatch");
});

test("a conflicting blob reference in the D1 record refuses with 409", async () => {
  const s = await seeded();
  const db = fakeD1Binding();
  const [first] = servingIndex(s.sql);
  const record = new D1BlobRefStore(db);
  await record.ensureSchema();
  await record.record({ ...first, size: first.size + 1 });
  const res = await rehome(s.open(db));
  assert.equal(res.status, 409);
  assert.equal(((await res.json()) as { error: string }).error, "rehome_blob_ref_conflict");
  assert.equal((await record.list()).length, 1, "nothing else was recorded");
});

test("with no tenant database bound the route refuses with 503", async () => {
  const s = await seeded();
  const res = await rehome(s.open());
  assert.equal(res.status, 503);
  assert.equal(((await res.json()) as { error: string }).error, "tenant_db_unbound");
});

test("only the migration principal reaches the rehome route", async () => {
  const s = await seeded();
  const db = fakeD1Binding();
  const res = await rehome(s.open(db), false);
  assert.equal(res.status, 403);
  assert.equal(((await res.json()) as { error: string }).error, "migration_principal_required");
  assert.deepEqual(await new D1BlobRefStore(db).list().catch(() => []), [], "nothing was rehomed");
});
