import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_METER_BINDINGS_PER_PAGE,
  DEFAULT_METER_BINDINGS_PER_TICK,
  DEFAULT_METER_CONCURRENCY,
  HDR_METER_ROLLUP,
  METER_DRIVER_NAME,
  METER_ROLLUP_PATH,
  meterTick,
  readBindingRollup,
  type MeterDriverEnv,
} from "../src/meter-rollup.ts";
import type { TenancyDatabase, TenancyRegistry } from "../src/tenancy-registry.ts";
import { HDR_TENANT_DATABASE_ID } from "../src/tenant-worker-binding.ts";
import { HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED } from "../src/user-do.ts";
import { WFP_READINESS_NAME } from "../src/wfp-readiness.ts";

describe("meter-rollup scale & hardening (2207z)", () => {
  it("returns null without TENANCY_DB and validates positive integer tick options", async () => {
    const noopStub = () => ({ fetch: async () => new Response("{}") });
    assert.equal(await meterTick({}, noopStub), null);

    const dummyDb = {
      prepare: () => ({
        bind: () => ({
          first: async () => null,
          all: async () => ({ results: [] }),
          run: async () => ({}),
        }),
      }),
    } as unknown as TenancyDatabase;

    assert.equal(DEFAULT_METER_BINDINGS_PER_PAGE, 50);
    assert.equal(DEFAULT_METER_BINDINGS_PER_TICK, 200);
    assert.equal(DEFAULT_METER_CONCURRENCY, 8);

    await assert.rejects(() => meterTick({ TENANCY_DB: dummyDb }, noopStub, { bindings: 0 }), RangeError);
    await assert.rejects(() => meterTick({ TENANCY_DB: dummyDb }, noopStub, { maxBindings: -5 }), RangeError);
    await assert.rejects(() => meterTick({ TENANCY_DB: dummyDb }, noopStub, { concurrency: 1.5 }), RangeError);
  });

  it("sanitizes negative/NaN rollup counters and routes active tenant workers with internal headers", async () => {
    const bindingId = "a".repeat(32);
    const databaseId = "A1B2C3D4-E5F6-47AB-88CD-123456789ABC";
    let seenReq: Request | null = null;
    const tenantEnv: MeterDriverEnv = {
      TENANT_WORKERS: {
        get: (name: string) => ({
          fetch: async (req: Request) => {
            assert.equal(name, `tenant-d1-${databaseId.toLowerCase()}`);
            seenReq = req;
            return new Response(
              JSON.stringify({
                requests: 42,
                storage_bytes: -10,
                kv_count: Number.NaN,
                kv_bytes: 512,
                blob_count: "bad",
                blob_bytes: 1024,
                bridge_bytes: 0,
                log_head: 9,
                budget_step: 123,
              }),
              { status: 200, headers: { "content-type": "application/json" } },
            );
          },
        }),
      },
    };
    const fakeRegistry = {
      binding: async () => ({
        tenantJurisdiction: "us",
        tenantDatabaseId: databaseId,
        tenantWorkerActivation: { databaseId: databaseId.toLowerCase() },
      }),
    } as unknown as TenancyRegistry;

    const rollup = await readBindingRollup(
      tenantEnv,
      () => {
        throw new Error("should route through TENANT_WORKERS");
      },
      bindingId,
      "2026-12-25",
      fakeRegistry,
    );

    assert.ok(seenReq !== null);
    assert.equal(new URL((seenReq as Request).url).pathname, METER_ROLLUP_PATH);
    assert.equal((seenReq as Request).headers.get(HDR_METER_ROLLUP), "1");
    assert.equal((seenReq as Request).headers.get(HDR_BINDING), bindingId);
    assert.equal((seenReq as Request).headers.get(HDR_JURISDICTION), "us");
    assert.equal((seenReq as Request).headers.get(HDR_ROUTED), "restricted");
    assert.equal((seenReq as Request).headers.get(HDR_TENANT_DATABASE_ID), databaseId);

    assert.equal(rollup.v, 1);
    assert.equal(rollup.day, "2026-12-25");
    assert.equal(rollup.binding_id, bindingId);
    assert.equal(rollup.requests, 42);
    assert.equal(rollup.storage_bytes, 0);
    assert.equal(rollup.kv_count, 0);
    assert.equal(rollup.kv_bytes, 512);
    assert.equal(rollup.blob_count, 0);
    assert.equal(rollup.blob_bytes, 1024);
    assert.equal(rollup.log_head, 9);
    assert.equal(rollup.budget_step, "normal");
  });

  it("refuses missing jurisdiction and completes empty-table tick with WFP readiness metadata", async () => {
    const missingReg = { binding: async () => null } as unknown as TenancyRegistry;
    await assert.rejects(
      () =>
        readBindingRollup({}, () => ({ fetch: async () => new Response("{}") }), "missing", "2026-12-25", missingReg),
      /no central tenant jurisdiction/,
    );

    const meta = new Map<string, string>();
    const db = {
      prepare: (sql: string) => ({
        bind: (...args: unknown[]) => ({
          first: async () => {
            if (sql.includes("FROM meta")) {
              const val = meta.get(String(args[0]));
              return val === undefined ? null : { value: val };
            }
            return null;
          },
          all: async () => ({ results: [] }),
          run: async () => {
            if (sql.includes("INSERT INTO meta")) {
              meta.set(String(args[0]), String(args[1]));
            }
            return {};
          },
        }),
      }),
    } as unknown as TenancyDatabase;

    const state = await meterTick({ TENANCY_DB: db }, () => ({ fetch: async () => new Response("{}") }), {
      now: new Date("2026-12-25T22:00:00Z"),
    });
    assert.ok(state !== null);
    assert.equal(state.day, "2026-12-25");
    assert.equal(state.done, true);
    assert.equal(state.written, 0);
    assert.equal(state.failures, 0);
    assert.ok(meta.has(METER_DRIVER_NAME));
    assert.ok(meta.has(WFP_READINESS_NAME));
  });
});
