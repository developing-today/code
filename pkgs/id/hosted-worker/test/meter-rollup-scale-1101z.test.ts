// Scale, concurrency, and sanitization tests for meter-rollup (#5199).
import { test } from "node:test";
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
  type UserStubFor,
} from "../src/meter-rollup.ts";
import { HDR_BINDING, HDR_JURISDICTION, HDR_ROUTED } from "../src/user-do.ts";
import type { RegistryBinding, TenancyDatabase, TenancyRegistry } from "../src/tenancy-registry.ts";

function bindingIdFor(index: number): string {
  return index.toString(16).padStart(32, "0");
}

test("meter-rollup exports stable operational defaults", () => {
  assert.equal(HDR_METER_ROLLUP, "x-meter-rollup");
  assert.equal(METER_ROLLUP_PATH, "/v1/meter/rollup");
  assert.equal(METER_DRIVER_NAME, "meter_rollup_driver");
  assert.equal(DEFAULT_METER_BINDINGS_PER_PAGE, 50);
  assert.equal(DEFAULT_METER_BINDINGS_PER_TICK, 200);
  assert.equal(DEFAULT_METER_CONCURRENCY, 8);
});

test("meterTick returns null without TENANCY_DB and rejects non-positive tuning options", async () => {
  const noopStub: UserStubFor = () => ({
    fetch: async () => new Response("{}", { status: 200 }),
  });

  const missing = await meterTick({}, noopStub);
  assert.equal(missing, null);

  const dummyDb: TenancyDatabase = {
    prepare() {
      return {
        bind() {
          return this;
        },
        async first() {
          return null;
        },
        async run() {
          return {};
        },
      };
    },
  };

  for (const opts of [
    { bindings: 0 },
    { bindings: -5 },
    { bindings: 1.5 },
    { maxBindings: 0 },
    { maxBindings: Number.NaN },
    { concurrency: 0 },
    { concurrency: -2 },
  ]) {
    await assert.rejects(() => meterTick({ TENANCY_DB: dummyDb }, noopStub, opts), RangeError);
  }
});

test("readBindingRollup propagates internal headers, sanitizes bad metrics, and rejects non-2xx", async () => {
  const id = bindingIdFor(1);
  const seenHeaders: Array<{ url: string; headers: Headers }> = [];
  const fakeRegistry = {
    async binding(requestedId: string): Promise<RegistryBinding | null> {
      if (requestedId !== id) return null;
      return {
        bindingId: id,
        bindingStatus: "active",
        accountState: "active",
        tenantJurisdiction: "eu",
        tenantDatabaseId: null,
        tenantWorkerActivation: null,
      };
    },
  } as unknown as TenancyRegistry;

  const userStubFor: UserStubFor = () => ({
    async fetch(req: Request) {
      seenHeaders.push({ url: req.url, headers: req.headers });
      return new Response(
        JSON.stringify({
          requests: 42,
          storage_bytes: -10,
          kv_count: Number.NaN,
          kv_bytes: "bad",
          blob_count: 7,
          blob_bytes: 1024,
          bridge_bytes: -1,
          log_head: 99,
          budget_step: 12345,
        }),
        { status: 200, headers: { "content-type": "application/json" } },
      );
    },
  });

  const rollup = await readBindingRollup({}, userStubFor, id, "2026-12-26", fakeRegistry);
  assert.equal(rollup.v, 1);
  assert.equal(rollup.day, "2026-12-26");
  assert.equal(rollup.binding_id, id);
  assert.equal(rollup.requests, 42);
  assert.equal(rollup.storage_bytes, 0);
  assert.equal(rollup.kv_count, 0);
  assert.equal(rollup.kv_bytes, 0);
  assert.equal(rollup.blob_count, 7);
  assert.equal(rollup.blob_bytes, 1024);
  assert.equal(rollup.bridge_bytes, 0);
  assert.equal(rollup.log_head, 99);
  assert.equal(rollup.budget_step, "normal");

  assert.equal(seenHeaders.length, 1);
  assert.equal(seenHeaders[0].headers.get(HDR_METER_ROLLUP), "1");
  assert.equal(seenHeaders[0].headers.get(HDR_BINDING), id);
  assert.equal(seenHeaders[0].headers.get(HDR_JURISDICTION), "eu");
  assert.equal(seenHeaders[0].headers.get(HDR_ROUTED), "restricted");

  const failingStub: UserStubFor = () => ({
    async fetch() {
      return new Response("upstream failure", { status: 503 });
    },
  });
  await assert.rejects(
    () => readBindingRollup({}, failingStub, id, "2026-12-26", fakeRegistry),
    /meter rollup answered 503/,
  );

  await assert.rejects(
    () => readBindingRollup({}, userStubFor, bindingIdFor(999), "2026-12-26", fakeRegistry),
    /no central tenant jurisdiction/,
  );
});
