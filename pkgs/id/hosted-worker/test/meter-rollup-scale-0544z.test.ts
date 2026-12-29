// Scale, cursor wrap-around, concurrency, and failure-accounting tests for
// meter-rollup (Refs #23109, Refs #31790, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_METER_BINDINGS_PER_PAGE,
  DEFAULT_METER_BINDINGS_PER_TICK,
  DEFAULT_METER_CONCURRENCY,
  HDR_METER_ROLLUP,
  METER_DRIVER_NAME,
  METER_ROLLUP_PATH,
  meterTick,
  type MeterDriverEnv,
  type UserStubFor,
} from "../src/meter-rollup.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

interface MockBindingRow {
  binding_id: string;
  account_id: string;
  status: string;
  previous: string | null;
}

function createMockMeterDb(bindingIds: readonly string[]): {
  db: TenancyDatabase;
  meta: Map<string, string>;
  accountRollups: Map<string, string>;
} {
  const meta = new Map<string, string>();
  const accountRollups = new Map<string, string>();
  const rows: MockBindingRow[] = bindingIds.map((id) => ({
    binding_id: id,
    account_id: `acct-${id}`,
    status: "active",
    previous: null,
  }));

  const db = {
    prepare(query: string) {
      let values: Array<string | number | null> = [];
      const stmt = {
        bind(...args: Array<string | number | null>) {
          values = args;
          return stmt;
        },
        async first<T extends Record<string, unknown>>(): Promise<T | null> {
          if (query.includes("FROM meta WHERE name = ?")) {
            const v = meta.get(String(values[0]));
            return v === undefined ? null : ({ value: v } as unknown as T);
          }
          if (query.includes("FROM binding")) {
            const bid = String(values[0]);
            const found = rows.find((r) => r.binding_id === bid);
            if (!found) return null;
            return {
              binding_id: found.binding_id,
              binding_status: "active",
              account_state: "active",
              tenant_jurisdiction: "us",
              tenant_database_id: null,
              tenant_backend: "turso",
              tenant_state: "active",
              tenant_worker_activation: null,
            } as unknown as T;
          }
          return null;
        },
        async all<T extends Record<string, unknown>>(): Promise<{ results?: T[] }> {
          if (query.includes("FROM binding b LEFT JOIN account a")) {
            const after = String(values[0]);
            const stopBound = String(values[1]);
            const limit = Number(values[3]);
            const filtered = rows
              .filter((r) => r.binding_id > after && (stopBound === "" || r.binding_id <= stopBound))
              .slice(0, limit)
              .map((r) => ({
                binding_id: r.binding_id,
                account_id: r.account_id,
                previous: accountRollups.get(r.account_id) ?? null,
              }));
            return { results: filtered as unknown as T[] };
          }
          return { results: [] };
        },
        async run(): Promise<unknown> {
          if (query.includes("INSERT INTO meta")) {
            meta.set(String(values[0]), String(values[1]));
          } else if (query.includes("UPDATE account SET meter_rollup = ? WHERE account_id = ?")) {
            accountRollups.set(String(values[1]), String(values[0]));
          }
          return { success: true };
        },
      };
      return stmt;
    },
  } as unknown as TenancyDatabase;

  return { db, meta, accountRollups };
}

test("meter-rollup constants and option guards fail closed on invalid positive integers", async () => {
  assert.equal(HDR_METER_ROLLUP, "x-meter-rollup");
  assert.equal(METER_ROLLUP_PATH, "/v1/meter/rollup");
  assert.equal(METER_DRIVER_NAME, "meter_rollup_driver");
  assert.equal(DEFAULT_METER_BINDINGS_PER_PAGE, 50);
  assert.equal(DEFAULT_METER_BINDINGS_PER_TICK, 200);
  assert.equal(DEFAULT_METER_CONCURRENCY, 8);

  const noopStub: UserStubFor = () => ({ fetch: async () => new Response("{}") });
  assert.equal(await meterTick({}, noopStub), null);

  const { db } = createMockMeterDb([]);
  const env: MeterDriverEnv = { TENANCY_DB: db };
  await assert.rejects(() => meterTick(env, noopStub, { bindings: 0 }), RangeError);
  await assert.rejects(() => meterTick(env, noopStub, { maxBindings: -1 }), RangeError);
  await assert.rejects(() => meterTick(env, noopStub, { concurrency: 1.5 }), RangeError);
});

test("meterTick carries unfinished cursor across UTC days, wraps around, and writes readiness record", async () => {
  const ids = Array.from({ length: 12 }, (_, i) => String(i + 1).padStart(32, "0"));
  const { db, meta, accountRollups } = createMockMeterDb(ids);
  const env: MeterDriverEnv = { TENANCY_DB: db };

  const stub: UserStubFor = (bindingId) => ({
    async fetch(req: Request): Promise<Response> {
      assert.equal(req.headers.get(HDR_METER_ROLLUP), "1");
      assert.ok(req.url.endsWith(METER_ROLLUP_PATH));
      const num = Number(bindingId.slice(-3));
      return new Response(
        JSON.stringify({
          requests: num * 10,
          storage_bytes: 1024,
          kv_count: 2,
          kv_bytes: 128,
          blob_count: 1,
          blob_bytes: 512,
          bridge_bytes: 64,
          log_head: num,
          budget_step: "normal",
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    },
  });

  // The first budget covers five binding IDs in lexical order.
  const day1 = await meterTick(env, stub, {
    now: new Date("2026-12-25T12:00:00Z"),
    bindings: 3,
    maxBindings: 5,
    concurrency: 4,
  });
  assert.ok(day1 !== null);
  assert.equal(day1.day, "2026-12-25");
  assert.equal(day1.written, 5);
  assert.equal(day1.failures, 0);
  assert.equal(day1.done, false);
  assert.equal(day1.after, ids[4]);

  // Continue after the fifth binding, then wrap and process the first five again.
  const day2 = await meterTick(env, stub, {
    now: new Date("2026-12-26T00:15:00Z"),
    bindings: 4,
    maxBindings: 20,
    concurrency: 4,
  });
  assert.ok(day2 !== null);
  assert.equal(day2.day, "2026-12-26");
  assert.equal(day2.start, ids[4]);
  assert.equal(day2.wrapped, true);
  assert.equal(day2.done, true);
  assert.equal(day2.written, 12);
  assert.equal(day2.failures, 0);
  assert.equal(accountRollups.size, 12);
  assert.ok(meta.has(METER_DRIVER_NAME));
  assert.ok(meta.has("wfp_readiness"));
});

test("meterTick isolates per-binding HTTP failures without aborting the remaining page", async () => {
  const ids = Array.from({ length: 10 }, (_, i) => String(i + 1).padStart(32, "0"));
  const { db, accountRollups } = createMockMeterDb(ids);
  const env: MeterDriverEnv = { TENANCY_DB: db };

  const stub: UserStubFor = (bindingId) => ({
    async fetch(): Promise<Response> {
      if (bindingId === ids[2] || bindingId === ids[6]) {
        return new Response("boom", { status: 500 });
      }
      return new Response(
        JSON.stringify({
          requests: 42,
          storage_bytes: 512,
          kv_count: 1,
          kv_bytes: 64,
          blob_count: 0,
          blob_bytes: 0,
          bridge_bytes: 0,
          log_head: 1,
          budget_step: "normal",
        }),
        { status: 200 },
      );
    },
  });

  const state = await meterTick(env, stub, {
    now: new Date("2026-12-26T05:44:00Z"),
    bindings: 5,
    maxBindings: 20,
    concurrency: 5,
  });
  assert.ok(state !== null);
  assert.equal(state.done, true);
  assert.equal(state.written, 8);
  assert.equal(state.failures, 2);
  assert.equal(accountRollups.size, 8);
  assert.equal(accountRollups.has(`acct-${ids[2]}`), false);
  assert.equal(accountRollups.has(`acct-${ids[6]}`), false);
});
