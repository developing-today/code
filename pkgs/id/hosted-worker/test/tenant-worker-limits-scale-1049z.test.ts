import { test } from "node:test";
import assert from "node:assert/strict";
import {
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
  TENANT_WORKER_SUBREQUESTS_MAX,
  parseTenantWorkerLimits,
} from "../src/tenant-worker-limits.ts";
import { FailClosed } from "../src/routing.ts";

test("parseTenantWorkerLimits returns null for unset, empty, or empty-object inputs", () => {
  assert.equal(TENANT_WORKER_CPU_MS_MAX, 300_000);
  assert.equal(TENANT_WORKER_SUBREQUESTS_MAX, 10_000);
  assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);

  assert.equal(parseTenantWorkerLimits(undefined), null);
  assert.equal(parseTenantWorkerLimits(null), null);
  assert.equal(parseTenantWorkerLimits(""), null);
  assert.equal(parseTenantWorkerLimits("   "), null);
  assert.equal(parseTenantWorkerLimits("{}"), null);
});

test("parseTenantWorkerLimits accepts exact inclusive lower and upper bounds", () => {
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
    parseTenantWorkerLimits(JSON.stringify({ cpuMs: 50, subRequests: 25 })),
    { cpuMs: 50, subRequests: 25 },
  );
});

test("parseTenantWorkerLimits fails closed on malformed JSON, non-objects, unknown keys, and out-of-range values", () => {
  const invalidInputs = [
    "{not-json",
    "null",
    "[]",
    "42",
    '"50"',
    JSON.stringify({ cpuMs: 0 }),
    JSON.stringify({ cpuMs: -5 }),
    JSON.stringify({ cpuMs: 1.5 }),
    JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX + 1 }),
    JSON.stringify({ cpuMs: "50" }),
    JSON.stringify({ subRequests: 0 }),
    JSON.stringify({ subRequests: TENANT_WORKER_SUBREQUESTS_MAX + 1 }),
    JSON.stringify({ subRequests: 2.25 }),
    JSON.stringify({ cpuMs: 50, memoryMb: 128 }),
    JSON.stringify({ unknownKey: true }),
  ];

  for (const raw of invalidInputs) {
    assert.throws(
      () => parseTenantWorkerLimits(raw),
      (err: unknown) =>
        err instanceof FailClosed &&
        err.status === 503 &&
        err.code === "tenant_worker_limits_invalid",
      `Expected fail-closed 503 for input: ${raw}`,
    );
  }
});

test("parseTenantWorkerLimits sustains deterministic parsing across 2,000 configs", () => {
  for (let i = 1; i <= 2_000; i++) {
    const cpuMs = (i % TENANT_WORKER_CPU_MS_MAX) + 1;
    const subRequests = (i % TENANT_WORKER_SUBREQUESTS_MAX) + 1;
    const parsed = parseTenantWorkerLimits(JSON.stringify({ cpuMs, subRequests }));
    assert.deepEqual(parsed, { cpuMs, subRequests });
  }
});
