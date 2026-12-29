// Driver defaults, RangeError bounds, and no-DB guard tests for meter-rollup (#5199, #23109).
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

const noopStub: UserStubFor = () => ({
  async fetch() {
    return new Response(JSON.stringify({ ok: true }), { status: 200 });
  },
});

function emptyDb(): TenancyDatabase {
  const meta = new Map<string, string>();
  return {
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
}

test("meter-rollup exports expected constants and returns null when TENANCY_DB is absent", async () => {
  assert.equal(HDR_METER_ROLLUP, "x-meter-rollup");
  assert.equal(METER_ROLLUP_PATH, "/v1/meter/rollup");
  assert.equal(METER_DRIVER_NAME, "meter_rollup_driver");
  assert.equal(DEFAULT_METER_BINDINGS_PER_PAGE, 50);
  assert.equal(DEFAULT_METER_BINDINGS_PER_TICK, 200);
  assert.equal(DEFAULT_METER_CONCURRENCY, 8);

  const res = await meterTick({}, noopStub);
  assert.equal(res, null);
});

test("meterTick rejects non-positive or non-integer bindings, maxBindings, and concurrency with RangeError", async () => {
  const env: MeterDriverEnv = { TENANCY_DB: emptyDb() };
  const badValues = [0, -1, 2.5, Number.NaN, Number.POSITIVE_INFINITY];

  for (const bad of badValues) {
    await assert.rejects(() => meterTick(env, noopStub, { bindings: bad }), RangeError);
    await assert.rejects(() => meterTick(env, noopStub, { maxBindings: bad }), RangeError);
    await assert.rejects(() => meterTick(env, noopStub, { concurrency: bad }), RangeError);
  }
});

test("meterTick completes an empty daily pass cleanly and marks done for the UTC day", async () => {
  const env: MeterDriverEnv = { TENANCY_DB: emptyDb() };
  const dayDate = new Date("2026-12-26T07:44:00.000Z");

  const state = await meterTick(env, noopStub, {
    now: dayDate,
    bindings: 10,
    maxBindings: 25,
    concurrency: 4,
  });

  assert.ok(state !== null);
  assert.equal(state.day, "2026-12-26");
  assert.equal(state.done, true);
  assert.equal(state.written, 0);
  assert.equal(state.failures, 0);
});
