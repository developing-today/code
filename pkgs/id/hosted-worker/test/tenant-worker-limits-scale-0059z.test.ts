import assert from "node:assert/strict";
import test from "node:test";
import { FailClosed } from "../src/routing.ts";
import {
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
  TENANT_WORKER_SUBREQUESTS_MAX,
  parseTenantWorkerLimits,
} from "../src/tenant-worker-limits.ts";

test("parseTenantWorkerLimits returns null for unset, blank, or empty object and accepts exact bounds", () => {
  assert.equal(parseTenantWorkerLimits(undefined), null);
  assert.equal(parseTenantWorkerLimits(null), null);
  assert.equal(parseTenantWorkerLimits("   "), null);
  assert.equal(parseTenantWorkerLimits("{}"), null);

  assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ cpuMs: 1 })), { cpuMs: 1 });
  assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ subRequests: 1 })), { subRequests: 1 });
  assert.deepEqual(
    parseTenantWorkerLimits(
      JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX }),
    ),
    { cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX },
  );
  assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);
});

test("parseTenantWorkerLimits fails closed with 503 on malformed, unknown-key, or out-of-range inputs", () => {
  const invalidPayloads = [
    "{not-json",
    "null",
    "[]",
    "42",
    '"limits"',
    JSON.stringify({ cpuMs: 100, extra: 1 }),
    JSON.stringify({ cpuMs: 0 }),
    JSON.stringify({ cpuMs: -1 }),
    JSON.stringify({ cpuMs: 12.5 }),
    JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX + 1 }),
    JSON.stringify({ subRequests: 0 }),
    JSON.stringify({ subRequests: TENANT_WORKER_SUBREQUESTS_MAX + 1 }),
    JSON.stringify({ subRequests: "10" }),
  ];

  for (const raw of invalidPayloads) {
    assert.throws(
      () => parseTenantWorkerLimits(raw),
      (err: unknown) =>
        err instanceof FailClosed && err.status === 503 && err.code === "tenant_worker_limits_invalid",
    );
  }
});
