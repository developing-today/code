// #23109: the daily content-free metering rollup into the central
// account row. Real UserDOs over in-memory SQLite, the real tenancy
// migrations in a node:sqlite stand-in for TENANCY_DB.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { DEFAULT_METER_CONCURRENCY, HDR_METER_ROLLUP, METER_ROLLUP_PATH, meterTick } from "../src/meter-rollup.ts";
import { userStub } from "../src/routing.ts";
import { HDR_BINDING, HDR_CSE, HDR_JURISDICTION, HDR_ROUTED, UserDO } from "../src/user-do.ts";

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

function namespace(make: (name: string) => { fetch(r: Request): Promise<Response> }) {
  const objects = new Map<string, { fetch(r: Request): Promise<Response> }>();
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
      const obj = objects.get(name)!;
      return { fetch: (r: Request) => obj.fetch(r) };
    },
  };
  return ns;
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

function routed(path: string, binding: string, init: RequestInit = {}): Request {
  const headers = new Headers(init.headers);
  headers.set(HDR_BINDING, binding);
  headers.set(HDR_JURISDICTION, "us");
  headers.set(HDR_ROUTED, "restricted");
  headers.set(HDR_CSE, "0");
  return new Request(`https://do${path}`, { ...init, headers });
}

async function world(bindings: { id: string; jurisdiction: string | null }[]) {
  const bucket = fakeBucket();
  const users = namespace(
    (name) =>
      new UserDO(
        {
          id: { name },
          storage: { sql: fakeSql() },
          blockConcurrencyWhile: async <T>(fn: () => Promise<T>): Promise<T> => fn(),
        } as never,
        { BLOBS_US: bucket } as never,
      ),
  );
  const { db, handle } = tenancy(bindings);
  const stubFor = (b: string, j: Parameters<typeof userStub>[2]) =>
    userStub(users as Parameters<typeof userStub>[0], b, j);
  return { users, db, env: { TENANCY_DB: handle as never }, stubFor };
}

const rollupOf = (db: DatabaseSync, account: string) => {
  const row = db.prepare("SELECT meter_rollup FROM account WHERE account_id = ?").get(account) as {
    meter_rollup: string | null;
  };
  return row.meter_rollup === null ? null : (JSON.parse(row.meter_rollup) as Record<string, unknown>);
};

test("a pass writes each active binding's content-free rollup to its account, once a day", async () => {
  const w = await world([
    { id: A, jurisdiction: "us" },
    { id: B, jurisdiction: "us" },
  ]);
  const userA = w.users.get(A);
  await userA.fetch(routed("/v1/kv/greeting", A, { method: "PUT", body: "hello" }));
  await userA.fetch(routed("/v1/blobs", A, { method: "PUT", body: new TextEncoder().encode("blob bytes") }));
  const now = new Date("2026-12-23T23:00:00Z");

  let state = await meterTick(w.env, w.stubFor, { now, bindings: 1, maxBindings: 1 });
  assert.deepEqual([state?.after, state?.done, state?.written], [A, false, 1]);
  state = await meterTick(w.env, w.stubFor, { now, bindings: 1, maxBindings: 1 });
  assert.deepEqual([state?.after, state?.done, state?.written], [B, false, 2]);
  state = await meterTick(w.env, w.stubFor, { now, bindings: 1, maxBindings: 1 });
  assert.equal(state?.done, true);

  const a = rollupOf(w.db, "acct-0");
  assert.equal(a?.day, "2026-12-23");
  assert.equal(a?.binding_id, A);
  assert.equal(a?.kv_count, 1);
  assert.equal(a?.blob_count, 1);
  assert.equal(a?.blob_bytes, 10);
  assert.equal(a?.requests, 2, "the rollup's own calls do not count as tenant requests");
  const text = JSON.stringify(a);
  assert.ok(!text.includes("greeting") && !text.includes("hello"), "no key names or values");
  assert.equal(rollupOf(w.db, "acct-1")?.storage_bytes, 0);

  // Done for the day: another tick does nothing.
  const before = JSON.stringify(rollupOf(w.db, "acct-0"));
  await userA.fetch(routed("/v1/kv/other", A, { method: "PUT", body: "x" }));
  state = await meterTick(w.env, w.stubFor, { now, bindings: 1, maxBindings: 1 });
  assert.equal(JSON.stringify(rollupOf(w.db, "acct-0")), before);
  // The next day starts a new pass.
  state = await meterTick(w.env, w.stubFor, { now: new Date("2026-12-24T00:10:00Z"), bindings: 5 });
  assert.equal(rollupOf(w.db, "acct-0")?.kv_count, 2);
  assert.equal(state?.day, "2026-12-24");
});

test("a binding that cannot report is counted as a failure and keeps its old rollup", async () => {
  const w = await world([
    { id: A, jurisdiction: null },
    { id: C, jurisdiction: "us" },
  ]);
  const state = await meterTick(w.env, w.stubFor, { now: new Date("2026-12-23T23:00:00Z"), bindings: 5 });
  assert.deepEqual([state?.written, state?.failures, state?.done], [1, 1, true]);
  assert.equal(rollupOf(w.db, "acct-0"), null);
  assert.equal(rollupOf(w.db, "acct-1")?.binding_id, C);
});

test("the rollup route answers only the worker's own calls", async () => {
  const w = await world([{ id: A, jurisdiction: "us" }]);
  const user = w.users.get(A);
  assert.equal((await user.fetch(routed(METER_ROLLUP_PATH, A))).status, 404);
  const ok = await user.fetch(routed(METER_ROLLUP_PATH, A, { headers: { [HDR_METER_ROLLUP]: "1" } }));
  assert.equal(ok.status, 200);
  const body = (await ok.json()) as Record<string, unknown>;
  assert.equal(body.log_head, 0);
  assert.equal(body.budget_step, "normal");
});

test("one tick covers several pages up to its budget", async () => {
  const w = await world([
    { id: A, jurisdiction: "us" },
    { id: B, jurisdiction: "us" },
    { id: C, jurisdiction: "us" },
  ]);
  const now = new Date("2026-12-23T23:00:00Z");
  let state = await meterTick(w.env, w.stubFor, { now, bindings: 1, maxBindings: 2 });
  assert.deepEqual([state?.written, state?.done], [2, false]);
  state = await meterTick(w.env, w.stubFor, { now, bindings: 1, maxBindings: 2 });
  assert.deepEqual([state?.written, state?.done], [3, true]);
});

test("meterTick fans out within bounded concurrency while advancing cursor in binding_id order", async () => {
  const D = "dddddddddddddddddddddddddddddddd";
  const E = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
  const w = await world([
    { id: A, jurisdiction: "us" },
    { id: B, jurisdiction: null },
    { id: C, jurisdiction: "us" },
    { id: D, jurisdiction: "us" },
    { id: E, jurisdiction: "us" },
  ]);
  let inFlight = 0;
  let maxInFlight = 0;
  const wrappedStubFor: typeof w.stubFor = (bindingId, jurisdiction) => {
    const inner = w.stubFor(bindingId, jurisdiction);
    return {
      async fetch(req: Request) {
        inFlight++;
        if (inFlight > maxInFlight) maxInFlight = inFlight;
        await new Promise((resolve) => setTimeout(resolve, 10));
        try {
          return await inner.fetch(req);
        } finally {
          inFlight--;
        }
      },
    };
  };

  const state = await meterTick(w.env, wrappedStubFor, {
    now: new Date("2026-12-23T23:00:00Z"),
    bindings: 10,
    maxBindings: 10,
    concurrency: 3,
  });
  assert.ok(maxInFlight >= 2 && maxInFlight <= 3, `expected bounded overlap in [2, 3], got ${maxInFlight}`);
  assert.deepEqual([state?.written, state?.failures, state?.done, state?.after], [4, 1, true, E]);
  assert.equal(rollupOf(w.db, "acct-1"), null);
  assert.equal(rollupOf(w.db, "acct-4")?.binding_id, E);
});

test("meterTick validates bindings, maxBindings, and concurrency options", async () => {
  assert.ok(Number.isSafeInteger(DEFAULT_METER_CONCURRENCY) && DEFAULT_METER_CONCURRENCY >= 1);
  const w = await world([{ id: A, jurisdiction: "us" }]);
  const now = new Date("2026-12-23T23:00:00Z");
  await assert.rejects(() => meterTick(w.env, w.stubFor, { now, bindings: 0 }), RangeError);
  await assert.rejects(() => meterTick(w.env, w.stubFor, { now, maxBindings: -1 }), RangeError);
  await assert.rejects(() => meterTick(w.env, w.stubFor, { now, concurrency: 0 }), RangeError);
  await assert.rejects(() => meterTick(w.env, w.stubFor, { now, concurrency: 1.5 }), RangeError);
  await assert.rejects(() => meterTick(w.env, w.stubFor, { now, concurrency: Number.NaN }), RangeError);
});

test("the hourly trigger runs the rollup and not the publication sweep", async () => {
  const { default: worker } = await import("../src/worker.ts");
  const w = await world([{ id: A, jurisdiction: "us" }]);
  let sweeps = 0;
  const publicPlane = {
    jurisdiction() {
      return publicPlane;
    },
    idFromName(name: string) {
      return name;
    },
    get() {
      return {
        fetch: async () => {
          sweeps++;
          return new Response("{}");
        },
      };
    },
  };
  await worker.scheduled({ cron: "41 * * * *" }, { ...w.env, USERS: w.users, PUBLIC_PLANE: publicPlane } as never);
  assert.equal(sweeps, 0);
  assert.equal(rollupOf(w.db, "acct-0")?.binding_id, A);
  await worker.scheduled({ cron: "23 */6 * * *" }, { ...w.env, USERS: w.users, PUBLIC_PLANE: publicPlane } as never);
  assert.ok(sweeps > 0);
});
