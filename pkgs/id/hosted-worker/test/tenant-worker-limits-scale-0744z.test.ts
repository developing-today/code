// Fail-closed deploy-config parsing and boundary tests for tenant-worker-limits (#5199, #30975).
import assert from "node:assert/strict";
import { test } from "node:test";
import { FailClosed } from "../src/routing.ts";
import {
  parseTenantWorkerLimits,
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
  TENANT_WORKER_SUBREQUESTS_MAX,
} from "../src/tenant-worker-limits.ts";

test("parseTenantWorkerLimits returns null on unset, empty, or empty-object config", () => {
  assert.equal(TENANT_WORKER_CPU_MS_MAX, 300_000);
  assert.equal(TENANT_WORKER_SUBREQUESTS_MAX, 10_000);
  assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);

  assert.equal(parseTenantWorkerLimits(undefined), null);
  assert.equal(parseTenantWorkerLimits(null), null);
  assert.equal(parseTenantWorkerLimits(""), null);
  assert.equal(parseTenantWorkerLimits("   \t\n "), null);
  assert.equal(parseTenantWorkerLimits("{}"), null);
});

test("parseTenantWorkerLimits accepts exact inclusive min/max boundaries for cpuMs and subRequests", () => {
  assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ cpuMs: 1 })), { cpuMs: 1 });
  assert.deepEqual(
    parseTenantWorkerLimits(JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX })),
    { cpuMs: TENANT_WORKER_CPU_MS_MAX },
  );
  assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ subRequests: 1 })), { subRequests: 1 });
  assert.deepEqual(
    parseTenantWorkerLimits(JSON.stringify({ subRequests: TENANT_WORKER_SUBREQUESTS_MAX })),
    { subRequests: TENANT_WORKER_SUBREQUESTS_MAX },
  );
  assert.deepEqual(
    parseTenantWorkerLimits(JSON.stringify({ cpuMs: 50, subRequests: 250 })),
    { cpuMs: 50, subRequests: 250 },
  );
});

test("parseTenantWorkerLimits fails closed on invalid JSON, non-objects, unknown keys, and out-of-range numbers", () => {
  const invalidPayloads = [
    "{not-json",
    "[]",
    "null",
    "42",
    "\"50\"",
    JSON.stringify({ unknownKey: 10 }),
    JSON.stringify({ cpuMs: 0 }),
    JSON.stringify({ cpuMs: -5 }),
    JSON.stringify({ cpuMs: 1.5 }),
    JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX + 1 }),
    JSON.stringify({ subRequests: 0 }),
    JSON.stringify({ subRequests: TENANT_WORKER_SUBREQUESTS_MAX + 1 }),
    JSON.stringify({ cpuMs: "50" }),
  ];

  for (const payload of invalidPayloads) {
    assert.throws(
      () => parseTenantWorkerLimits(payload),
      (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_limits_invalid",
    );
  }
});
