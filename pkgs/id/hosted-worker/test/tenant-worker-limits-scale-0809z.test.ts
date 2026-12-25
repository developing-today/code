import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
  TENANT_WORKER_SUBREQUESTS_MAX,
  parseTenantWorkerLimits,
} from "../src/tenant-worker-limits.ts";
import { FailClosed } from "../src/routing.ts";

describe("tenant-worker-limits fail-closed parsing and bounds enforcement", () => {
  it("exports expected ceiling constants and retry-after guidance", () => {
    assert.equal(TENANT_WORKER_CPU_MS_MAX, 300_000);
    assert.equal(TENANT_WORKER_SUBREQUESTS_MAX, 10_000);
    assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);
  });

  it("returns null for unset, blank, or empty-object limit configs", () => {
    assert.equal(parseTenantWorkerLimits(undefined), null);
    assert.equal(parseTenantWorkerLimits(null), null);
    assert.equal(parseTenantWorkerLimits(""), null);
    assert.equal(parseTenantWorkerLimits("   \t\n  "), null);
    assert.equal(parseTenantWorkerLimits("{}"), null);
  });

  it("accepts valid single-field and combined bounds at min=1 and exact maxima", () => {
    assert.deepEqual(parseTenantWorkerLimits('{"cpuMs":1}'), { cpuMs: 1 });
    assert.deepEqual(parseTenantWorkerLimits('{"subRequests":1}'), { subRequests: 1 });
    assert.deepEqual(
      parseTenantWorkerLimits(
        JSON.stringify({
          cpuMs: TENANT_WORKER_CPU_MS_MAX,
          subRequests: TENANT_WORKER_SUBREQUESTS_MAX,
        }),
      ),
      {
        cpuMs: TENANT_WORKER_CPU_MS_MAX,
        subRequests: TENANT_WORKER_SUBREQUESTS_MAX,
      },
    );
  });

  it("fails closed with 503 tenant_worker_limits_invalid on malformed JSON, unknown keys, or out-of-range values", () => {
    const invalidInputs = [
      "{not-json",
      "null",
      "[]",
      "42",
      '"cpuMs"',
      '{"cpuMs":10,"extra":1}',
      '{"cpuMs":0}',
      '{"cpuMs":-5}',
      '{"cpuMs":12.5}',
      `{"cpuMs":${TENANT_WORKER_CPU_MS_MAX + 1}}`,
      '{"subRequests":0}',
      '{"subRequests":-1}',
      '{"subRequests":3.14}',
      `{"subRequests":${TENANT_WORKER_SUBREQUESTS_MAX + 1}}`,
      '{"cpuMs":"50"}',
    ];

    for (const raw of invalidInputs) {
      assert.throws(
        () => parseTenantWorkerLimits(raw),
        (err: unknown) =>
          err instanceof FailClosed &&
          err.status === 503 &&
          err.reason === "tenant_worker_limits_invalid",
      );
    }
  });
});
