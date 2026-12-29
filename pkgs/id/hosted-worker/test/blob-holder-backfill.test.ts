// #29536 slice 4: the cron backfill and sweep driver. Real UserDO and
// BlobHolderDO objects over in-memory SQLite, the real tenancy
// migrations in a node:sqlite stand-in for TENANCY_DB, and fake
// restricted namespaces and buckets.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { BlobHolderDO } from "../src/blob-holder-do.ts";
import { holderTick as rawTick, type HolderDriverEnv } from "../src/blob-holder-backfill.ts";
import { userStub } from "../src/routing.ts";
import { HDR_BINDING, HDR_CSE, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";
import worker from "../src/worker.ts";

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C = "cccccccccccccccccccccccccccccccc";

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

function doState(name: string) {
  return {
    id: { name },
    storage: { sql: fakeSql() },
    blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
  };
}

function namespace<T>(make: (name: string) => T) {
  const objects = new Map<string, T>();
  const ns = {
    jurisdiction() {
      return ns;
    },
    idFromName(name: string) {
      return name;
    },
    get(id: unknown) {
      const name = String(id);
      if (!objects.has(name)) objects.set(name, make(name));
      const obj = objects.get(name) as { fetch(r: Request): Promise<Response> };
      return { fetch: (r: Request) => obj.fetch(r) };
    },
  };
  return { ns, objects };
}

function tenancy(bindings: { id: string; jurisdiction: string | null }[]) {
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
  bindings.forEach(({ id, jurisdiction }, i) => {
    db.prepare(
      "INSERT INTO account (account_id, sub, email_contact, created_at, state, tier) VALUES (?, ?, NULL, '2026-12-01T00:00:00Z', 'active', 'standard')",
    ).run(`acct-${i}`, `subject-${i}`);
    db.prepare(
      "INSERT INTO binding (binding_id, account_id, iroh_id, status, bound_at, superseded_by) VALUES (?, ?, 'iroh', 'active', '2026-12-01T00:00:00Z', NULL)",
    ).run(id, `acct-${i}`);
    if (jurisdiction !== null) {
      db.prepare(
        "INSERT INTO tenant_db (tenant_id, participant_kind, jurisdiction, backend, state, schema_version, created_at) VALUES (?, 'user_hosted', ?, 'turso', 'active', 1, '2026-12-01T00:00:00Z')",
      ).run(id, jurisdiction);
    }
  });
  const handle = {
    prepare(query: string) {
      let params: unknown[] = [];
      const stmt = {
        bind(...values: Array<string | number | null>) {
          params = values;
          return stmt;
        },
        async first<T extends Record<string, unknown>>(): Promise<T | null> {
          return (db.prepare(query).get(...(params as never[])) as T | undefined) ?? null;
        },
        async all<T extends Record<string, unknown>>(): Promise<{ results: T[] }> {
          return { results: db.prepare(query).all(...(params as never[])) as T[] };
        },
        async run() {
          db.prepare(query).run(...(params as never[]));
          return {};
        },
      };
      return stmt;
    },
  };
  return { db, handle };
}

let usersNs: Parameters<typeof userStub>[0] | null = null;
function holderTick(env: HolderDriverEnv, opts: Parameters<typeof rawTick>[2] = {}) {
  return rawTick(env, (b, j) => userStub(usersNs as Parameters<typeof userStub>[0], b, j), opts);
}

function routed(path: string, binding: string, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, binding);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  headers.set(HDR_CSE, "0");
  return new Request("https://do" + path, { ...init, headers });
}

/** A hosted worker env with users who uploaded before the ledger. */
async function world(bindings: { id: string; jurisdiction: string | null }[]) {
  const bucket = fakeBucket();
  const holders = namespace(
    (name) => new BlobHolderDO(doState(name) as never, { BLOBS_US: bucket } as never, { policy: { graceMs: 0 } }),
  );
  const userStates = new Map<string, ReturnType<typeof doState>>();
  const users = namespace((name) => {
    const state = userStates.get(name) ?? doState(name);
    userStates.set(name, state);
    return new UserDO(state as never, { BLOBS_US: bucket, BLOB_HOLDERS: holders.ns } as never);
  });
  const hashes = new Map<string, string>();
  for (const { id } of bindings) {
    const state = doState(id);
    userStates.set(id, state);
    const before = new UserDO(state as never, { BLOBS_US: bucket } as never);
    const res = await before.fetch(
      routed("/v1/blobs", id, { method: "PUT", body: new TextEncoder().encode(`shared bytes`) }),
    );
    hashes.set(id, ((await res.json()) as { hash: string }).hash);
  }
  const { handle } = tenancy(bindings);
  usersNs = users.ns;
  const env: HolderDriverEnv = {
    BLOBS_US: bucket,
    BLOB_HOLDERS: holders.ns,
    TENANCY_DB: handle as never,
  };
  return { env, bucket, holders, users, hashes, handle };
}

test("a full pass syncs every binding, then records the backfill on every shard", async () => {
  const w = await world([
    { id: A, jurisdiction: "us" },
    { id: B, jurisdiction: "us" },
  ]);
  const limits = { bindings: 1, syncCalls: 10, shardCalls: 300 };
  let r = await holderTick(w.env, { limits });
  assert.equal(r?.state.phase, "sync");
  assert.equal(r?.state.after, A);
  r = await holderTick(w.env, { limits });
  assert.equal(r?.state.after, B);
  r = await holderTick(w.env, { limits });
  assert.equal(r?.state.phase, "done", "an empty page ends the pass, then all 256 us shards are recorded");
  assert.match(r?.state.epoch ?? "", /^pass-1-/);
  const hash = w.hashes.get(A) as string;
  const shard = w.holders.objects.get(`us:${hash.slice(0, 2)}`) as BlobHolderDO;
  const release = await shard.fetch(
    new Request("https://hosted.internal/v1/internal/blob-holders/release", {
      method: "POST",
      headers: { "x-blob-holder": "1", "content-type": "application/json" },
      body: JSON.stringify({ hash, binding: B }),
    }),
  );
  assert.deepEqual(await release.json(), { released: true }, "B's pre-ledger upload was admitted by the backfill");
});

test("a binding without a central jurisdiction fails the pass, which restarts and never records", async () => {
  const w = await world([
    { id: A, jurisdiction: "us" },
    { id: C, jurisdiction: null },
  ]);
  const limits = { bindings: 10, syncCalls: 10, shardCalls: 4 };
  const r = await holderTick(w.env, { limits });
  assert.equal(r?.state.phase, "sync");
  assert.equal(r?.state.passes, 1);
  assert.equal(r?.state.after, "", "the pass restarts from the first binding");
  assert.equal(r?.state.epoch, null);
});

test("dry sweeps never delete; the driver promotes only when BLOB_HOLDER_GC is live", async () => {
  const w = await world([{ id: A, jurisdiction: "us" }]);
  const hash = w.hashes.get(A) as string;
  const shardIndex = Number.parseInt(hash.slice(0, 2), 16);
  // Pass and record in one tick, sweeping every shard too.
  const limits = { bindings: 10, syncCalls: 10, shardCalls: 2000 };
  let r = await holderTick(w.env, { limits });
  assert.equal(r?.state.phase, "done");
  // A deletes; dry sweeps run; nothing is removed.
  const userA = w.users.ns.get(A);
  assert.equal((await userA.fetch(routed(`/v1/blobs/${hash}`, A, { method: "DELETE" }))).status, 200);
  for (let i = 0; i < 3; i++) r = await holderTick(w.env, { limits });
  assert.equal(r?.report.deleted, 0);
  assert.equal(r?.report.live, 0);
  assert.ok(w.bucket.objects.has(hash), "dry ledgers keep the bytes");
  assert.ok(r !== null && r.report.due >= 1, "the report counts what a live sweep would take");

  w.env.BLOB_HOLDER_GC = "live";
  r = await holderTick(w.env, { limits });
  assert.equal(r?.report.live, 256);
  assert.ok(!w.bucket.objects.has(hash), `the last release of ${hash} (shard ${shardIndex}) is reclaimed once live`);
});

test("without a holder namespace or registry the tick does nothing", async () => {
  assert.equal(await holderTick({}), null);
});

test("the scheduled handler runs a holder tick even without a public plane", async () => {
  const w = await world([{ id: A, jurisdiction: "us" }]);
  await worker.scheduled({ cron: "23 */6 * * *" }, { ...w.env, USERS: w.users.ns } as never);
  const row = await w.handle
    .prepare("SELECT value FROM meta WHERE name = ?")
    .bind("blob_holder_backfill")
    .first<{ value: string }>();
  assert.ok(row !== null, "the tick saved its state");
  assert.equal((JSON.parse(String(row.value)) as { phase: string }).phase, "record");
  const report = await w.handle
    .prepare("SELECT value FROM meta WHERE name = ?")
    .bind("blob_holder_report")
    .first<{ value: string }>();
  assert.ok(report !== null, "the tick saved a sweep report");
});
