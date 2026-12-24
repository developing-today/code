// The UserDO's trigger-kept storage meter: /v1/usage reads it, and it
// must always equal a full recount of the rows it meters.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { BridgeStore } from "../src/bridge-store.ts";
import { importIdKey } from "../src/ed25519.ts";
import { signEvent, type SignedEvent } from "../src/event.ts";
import { HDR_BINDING, HDR_CSE, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    db,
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
    async put(key: string, value: ArrayBuffer | Uint8Array) {
      objects.set(key, value instanceof Uint8Array ? value : new Uint8Array(value));
    },
    async get() {
      return null;
    },
    async delete(key: string) {
      objects.delete(key);
    },
  };
}

function routed(path: string, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, A);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  headers.set(HDR_CSE, "0");
  return new Request(`https://do${path}`, { ...init, headers });
}

function open(sql: ReturnType<typeof fakeSql>, bucket = fakeBucket()) {
  return new UserDO(
    {
      id: { name: A },
      storage: { sql },
      blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
    } as never,
    { BLOBS_US: bucket } as never,
  );
}

function recount(sql: ReturnType<typeof fakeSql>) {
  const one = (q: string) => sql.exec(q).toArray()[0] as Record<string, number>;
  const kv = one("SELECT COUNT(*) AS n, COALESCE(SUM(LENGTH(CAST(value AS BLOB))), 0) AS bytes FROM kv");
  const blobs = one("SELECT COUNT(*) AS n, COALESCE(SUM(size), 0) AS bytes FROM blobs");
  const bridge = new BridgeStore(sql as never).storedBytes();
  return {
    kv_count: Number(kv.n),
    kv_bytes: Number(kv.bytes),
    blob_count: Number(blobs.n),
    blob_bytes: Number(blobs.bytes),
    bridge_bytes: bridge,
    storage_bytes: Number(kv.bytes) + Number(blobs.bytes) + bridge,
  };
}

async function usageOf(userDo: UserDO) {
  const body = (await (await userDo.fetch(routed("/v1/usage"))).json()) as Record<string, number>;
  const { kv_count, kv_bytes, blob_count, blob_bytes, bridge_bytes, storage_bytes } = body;
  return { kv_count, kv_bytes, blob_count, blob_bytes, bridge_bytes, storage_bytes };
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
        body: new TextEncoder().encode(`meter ${seq} ${"x".repeat(seq * 7)}`),
      }),
    );
  }
  return events;
}

test("every write keeps the usage meter equal to a full recount", async () => {
  const sql = fakeSql();
  const userDo = open(sql);
  const check = async (step: string) => assert.deepEqual(await usageOf(userDo), recount(sql), step);
  await check("empty");
  await userDo.fetch(routed("/v1/kv/a", { method: "PUT", body: "héllo" }));
  await userDo.fetch(routed("/v1/kv/b", { method: "PUT", body: "two" }));
  await check("two puts, one multi-byte");
  await userDo.fetch(routed("/v1/kv/a", { method: "PUT", body: "a much longer value than before" }));
  await check("overwrite");
  await userDo.fetch(routed("/v1/kv/b", { method: "DELETE" }));
  await check("delete");
  const put = await userDo.fetch(
    routed("/v1/blobs", { method: "PUT", body: new TextEncoder().encode("some blob bytes") }),
  );
  const { hash } = (await put.json()) as { hash: string };
  await userDo.fetch(routed("/v1/blobs", { method: "PUT", body: new TextEncoder().encode("other") }));
  await check("blobs");
  await userDo.fetch(routed(`/v1/blobs/${hash}`, { method: "DELETE" }));
  await check("blob delete");
  const events = await chain(120, 4);
  const bridge = new BridgeStore(sql as never);
  bridge.ingestBatch([events[3], events[2]], 1_000);
  await check("waiting events");
  bridge.ingestBatch([events[0], events[1]], 1_001);
  await check("released events");
  bridge.drainEventLog();
  await check("drained log");
  assert.ok((await usageOf(userDo)).storage_bytes > 0);
});

test("an object written before the meter existed is seeded on its next start", async () => {
  const sql = fakeSql();
  const first = open(sql);
  await first.fetch(routed("/v1/kv/k", { method: "PUT", body: "value" }));
  new BridgeStore(sql as never).ingestBatch(await chain(121, 2), 1_000);
  sql.db.exec("DROP TABLE usage_meter");
  for (const r of sql.db
    .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'usage_%'")
    .all()) {
    sql.db.exec(`DROP TRIGGER ${String((r as { name: string }).name)}`);
  }
  const second = open(sql);
  assert.deepEqual(await usageOf(second), recount(sql));
  await second.fetch(routed("/v1/kv/k2", { method: "PUT", body: "more" }));
  assert.deepEqual(await usageOf(second), recount(sql));
});

test("a new KV key is checked against the key limit by the meter's count (#29945)", async () => {
  const sql = fakeSql();
  const userDo = open(sql);
  assert.equal((await userDo.fetch(routed("/v1/kv/k0", { method: "PUT", body: "v" }))).status, 200);
  // Fill up to the limit in one statement; the meter's triggers count it.
  sql.db.exec(`WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 65535)
               INSERT INTO kv (key, value) SELECT 'f' || i, 'v' FROM n`);
  const statements: string[] = [];
  const watched = {
    ...sql,
    exec(query: string, ...params: unknown[]) {
      statements.push(query);
      return sql.exec(query, ...params);
    },
  };
  const again = open(watched as typeof sql);
  const full = await again.fetch(routed("/v1/kv/one-more", { method: "PUT", body: "v" }));
  assert.equal(full.status, 409);
  assert.equal(((await full.json()) as { error: string }).error, "kv_key_limit");
  assert.ok(!statements.some((q) => /COUNT\(\*\) AS n FROM kv/.test(q)), "no count of every key");
  // An existing key still takes a new value.
  assert.equal((await again.fetch(routed("/v1/kv/k0", { method: "PUT", body: "w" }))).status, 200);
});
