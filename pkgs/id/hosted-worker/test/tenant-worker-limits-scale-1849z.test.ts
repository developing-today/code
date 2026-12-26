import assert from "node:assert/strict";
import test from "node:test";
import { FailClosed } from "../src/routing.ts";
import {
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
  TENANT_WORKER_SUBREQUESTS_MAX,
  parseTenantWorkerLimits,
} from "../src/tenant-worker-limits.ts";

function assertFailClosedInvalid(raw: string): void {
  assert.throws(
    () => parseTenantWorkerLimits(raw),
    (err: unknown) =>
      err instanceof FailClosed && err.status === 503 && err.code === "tenant_worker_limits_invalid",
  );
}

test("parseTenantWorkerLimits returns null for unset, blank, or empty-object configs", () => {
  assert.equal(TENANT_WORKER_CPU_MS_MAX, 300_000);
  assert.equal(TENANT_WORKER_SUBREQUESTS_MAX, 10_000);
  assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);

  assert.equal(parseTenantWorkerLimits(undefined), null);
  assert.equal(parseTenantWorkerLimits(null), null);
  assert.equal(parseTenantWorkerLimits(""), null);
  assert.equal(parseTenantWorkerLimits("   \t\n  "), null);
  assert.equal(parseTenantWorkerLimits("{}"), null);
});

test("parseTenantWorkerLimits accepts exact minimum, maximum, and partial bounds", () => {
  assert.deepEqual(parseTenantWorkerLimits('{"cpuMs":1}'), { cpuMs: 1 });
  assert.deepEqual(parseTenantWorkerLimits('{"subRequests":1}'), { subRequests: 1 });
  assert.deepEqual(
    parseTenantWorkerLimits(
      JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX }),
    ),
    { cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX },
  );
});

test("parseTenantWorkerLimits fails closed on malformed JSON, unknown keys, and out-of-range values", () => {
  const invalidPayloads = [
    "{bad-json",
    "null",
    "[]",
    "123",
    '"cpuMs"',
    '{"cpuMs":10,"extra":1}',
    '{"cpuMs":0}',
    '{"cpuMs":-5}',
    '{"cpuMs":10.5}',
    `{"cpuMs":${TENANT_WORKER_CPU_MS_MAX + 1}}`,
    '{"subRequests":0}',
    '{"subRequests":-1}',
    '{"subRequests":2.5}',
    `{"subRequests":${TENANT_WORKER_SUBREQUESTS_MAX + 1}}`,
    '{"cpuMs":"50"}',
    '{"subRequests":null}',
  ];

  for (const raw of invalidPayloads) {
    assertFailClosedInvalid(raw);
  }
});

test("parseTenantWorkerLimits handles repeated parsing across 5,000 tenant configs consistently", () => {
  for (let i = 1; i <= 5_000; i++) {
    const cpuMs = (i % TENANT_WORKER_CPU_MS_MAX) + 1;
    const subRequests = (i % TENANT_WORKER_SUBREQUESTS_MAX) + 1;
    const parsed = parseTenantWorkerLimits(JSON.stringify({ cpuMs, subRequests }));
    assert.deepEqual(parsed, { cpuMs, subRequests });
  }
});
