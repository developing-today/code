// Bounded concurrency, budget, and retry invariants for holderTick (#5199, #29536).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_HOLDER_CONCURRENCY,
  DEFAULT_HOLDER_LIMITS,
  holderTick,
  type HolderDriverEnv,
  type HolderDriverState,
  type UserStubFor,
} from "../src/blob-holder-backfill.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

function fakeMetaDb(initialState: HolderDriverState | null, bindings: string[] = []): {
  db: TenancyDatabase;
  meta: Map<string, string>;
} {
  const meta = new Map<string, string>();
  if (initialState !== null) {
    meta.set("blob_holder_backfill", JSON.stringify(initialState));
  }
  const db = {
    prepare(query: string) {
      let args: Array<string | number | null> = [];
      const stmt = {
        bind(...values: Array<string | number | null>) {
          args = values;
          return stmt;
        },
        async first<T extends Record<string, unknown>>(): Promise<T | null> {
          if (query.includes("FROM meta WHERE name = ?")) {
            const val = meta.get(String(args[0]));
            return val === undefined ? null : ({ value: val } as unknown as T);
          }
          return null;
        },
        async all<T extends Record<string, unknown>>(): Promise<{ results?: T[] }> {
          if (query.includes("FROM binding WHERE binding_id > ?")) {
            const after = String(args[0] ?? "");
            const limit = Number(args[1] ?? 25);
            const results = bindings
              .filter((b) => b > after)
              .sort()
              .slice(0, limit)
              .map((binding_id) => ({ binding_id }) as unknown as T);
            return { results };
          }
          return { results: [] };
        },
        async run(): Promise<unknown> {
          if (query.includes("INSERT INTO meta")) {
            meta.set(String(args[0]), String(args[1]));
          }
          return { success: true };
        },
      };
      return stmt;
    },
  } as unknown as TenancyDatabase;
  return { db, meta };
}

function fakeHolderNamespace(opts: { delayMs?: number; mode?: string } = {}) {
  let active = 0;
  let peak = 0;
  const calls: Array<{ name: string; path: string }> = [];

  const namespace = {
    idFromName(name: string) {
      return name;
    },
    get(id: unknown) {
      const name = String(id);
      return {
        async fetch(req: Request): Promise<Response> {
          active++;
          if (active > peak) peak = active;
          const url = new URL(req.url);
          calls.push({ name, path: url.pathname });
          try {
            if (opts.delayMs && opts.delayMs > 0) {
              await new Promise((resolve) => setTimeout(resolve, opts.delayMs));
            }
            if (url.pathname.endsWith("/sweep")) {
              return new Response(
                JSON.stringify({ mode: opts.mode ?? "dry", marked: 1, due: 0, deleted: [] }),
                { status: 200, headers: { "content-type": "application/json" } },
              );
            }
            return new Response(JSON.stringify({ ok: true }), {
              status: 200,
              headers: { "content-type": "application/json" },
            });
          } finally {
            active--;
          }
        },
      };
    },
  };

  return {
    namespace: namespace as unknown as NonNullable<HolderDriverEnv["BLOB_HOLDERS"]>,
    getPeak: () => peak,
    calls,
  };
}

const noopUserStub: UserStubFor = () => ({
  async fetch() {
    return new Response(JSON.stringify({ ok: true, done: true }), { status: 200 });
  },
});

test("DEFAULT_HOLDER_LIMITS and DEFAULT_HOLDER_CONCURRENCY match documented budgets and missing env fails open to null", async () => {
  assert.deepEqual(DEFAULT_HOLDER_LIMITS, { bindings: 25, syncCalls: 50, shardCalls: 64 });
  assert.equal(DEFAULT_HOLDER_CONCURRENCY, 8);

  const { db } = fakeMetaDb(null);
  const { namespace } = fakeHolderNamespace();
  assert.equal(await holderTick({ TENANCY_DB: db }, noopUserStub), null);
  assert.equal(await holderTick({ BLOB_HOLDERS: namespace }, noopUserStub), null);
});

test("holderTick rejects invalid concurrency values with RangeError", async () => {
  const { db } = fakeMetaDb(null);
  const { namespace } = fakeHolderNamespace();
  const env: HolderDriverEnv = { TENANCY_DB: db, BLOB_HOLDERS: namespace };

  for (const bad of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY]) {
    await assert.rejects(
      () => holderTick(env, noopUserStub, { concurrency: bad }),
      RangeError,
    );
  }
});

test("holderTick enforces bounded wave concurrency and shard call budget during record and sweep", async () => {
  const initialState: HolderDriverState = {
    v: 1,
    phase: "record",
    after: "",
    failures: 0,
    passes: 0,
    epoch: "pass-1-2026-12-26T07:14:00.000Z",
    recordIndex: 0,
    sweepIndex: 0,
  };
  const { db, meta } = fakeMetaDb(initialState);
  const { namespace, getPeak, calls } = fakeHolderNamespace({ delayMs: 2 });
  const env: HolderDriverEnv = {
    TENANCY_DB: db,
    BLOB_HOLDERS: namespace,
    BLOBS_US: {} as unknown as HolderDriverEnv["BLOBS_US"],
  };

  const res = await holderTick(env, noopUserStub, {
    now: "2026-12-26T07:14:00.000Z",
    concurrency: 3,
    limits: { bindings: 10, syncCalls: 10, shardCalls: 10 },
  });

  assert.ok(res !== null);
  assert.equal(res.state.phase, "record");
  assert.equal(res.state.recordIndex, 10);
  assert.equal(calls.length, 10);
  assert.ok(getPeak() <= 3, `expected peak concurrency <= 3, got ${getPeak()}`);
  assert.ok(meta.has("blob_holder_backfill"));
  assert.ok(meta.has("blob_holder_report"));
});

test("holderTick rotates sweep shards and promotes only when BLOB_HOLDER_GC is live and phase is done", async () => {
  const doneState: HolderDriverState = {
    v: 1,
    phase: "done",
    after: "",
    failures: 0,
    passes: 1,
    epoch: "pass-1-2026-12-26T07:14:00.000Z",
    recordIndex: 256,
    sweepIndex: 0,
  };
  const { db } = fakeMetaDb(doneState);
  const { namespace, getPeak, calls } = fakeHolderNamespace({ delayMs: 1, mode: "live" });
  const env: HolderDriverEnv = {
    TENANCY_DB: db,
    BLOB_HOLDERS: namespace,
    BLOBS_US: {} as unknown as HolderDriverEnv["BLOBS_US"],
    BLOB_HOLDER_GC: "live",
  };

  const res = await holderTick(env, noopUserStub, {
    now: "2026-12-26T07:14:00.000Z",
    concurrency: 2,
    limits: { bindings: 10, syncCalls: 10, shardCalls: 6 },
  });

  assert.ok(res !== null);
  assert.equal(res.report.shards, 3);
  assert.equal(res.report.live, 3);
  assert.equal(res.report.marked, 3);
  assert.equal(res.report.errors, 0);
  assert.equal(res.state.sweepIndex, 3);
  assert.equal(calls.length, 6);
  assert.ok(getPeak() <= 2, `expected peak concurrency <= 2, got ${getPeak()}`);
});
