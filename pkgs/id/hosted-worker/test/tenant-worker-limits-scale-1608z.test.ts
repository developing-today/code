import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { FailClosed } from "../src/routing.ts";
import {
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
  TENANT_WORKER_SUBREQUESTS_MAX,
  parseTenantWorkerLimits,
} from "../src/tenant-worker-limits.ts";

describe("tenant-worker-limits scale & fail-closed parsing (1608z)", () => {
  it("returns null for unset, empty, whitespace-only, or empty-object settings", () => {
    assert.equal(TENANT_WORKER_CPU_MS_MAX, 300_000);
    assert.equal(TENANT_WORKER_SUBREQUESTS_MAX, 10_000);
    assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);

    assert.equal(parseTenantWorkerLimits(undefined), null);
    assert.equal(parseTenantWorkerLimits(null), null);
    assert.equal(parseTenantWorkerLimits(""), null);
    assert.equal(parseTenantWorkerLimits("   \t\n  "), null);
    assert.equal(parseTenantWorkerLimits("{}"), null);
  });

  it("accepts exact inclusive boundary values for cpuMs and subRequests", () => {
    assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ cpuMs: 1 })), { cpuMs: 1 });
    assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX })), {
      cpuMs: TENANT_WORKER_CPU_MS_MAX,
    });
    assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ subRequests: 1 })), { subRequests: 1 });
    assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ subRequests: TENANT_WORKER_SUBREQUESTS_MAX })), {
      subRequests: TENANT_WORKER_SUBREQUESTS_MAX,
    });
    assert.deepEqual(
      parseTenantWorkerLimits(
        JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX }),
      ),
      { cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX },
    );
  });

  it("fails closed with 503 tenant_worker_limits_invalid on malformed JSON, arrays, unknown keys, or out-of-range values", () => {
    const invalidInputs = [
      "{not-json",
      "null",
      "[]",
      "42",
      '"cpuMs"',
      JSON.stringify({ unknown: 1 }),
      JSON.stringify({ cpuMs: 0 }),
      JSON.stringify({ cpuMs: -1 }),
      JSON.stringify({ cpuMs: 1.5 }),
      JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX + 1 }),
      JSON.stringify({ cpuMs: "50" }),
      JSON.stringify({ subRequests: 0 }),
      JSON.stringify({ subRequests: -5 }),
      JSON.stringify({ subRequests: 2.25 }),
      JSON.stringify({ subRequests: TENANT_WORKER_SUBREQUESTS_MAX + 1 }),
    ];

    for (const raw of invalidInputs) {
      assert.throws(
        () => parseTenantWorkerLimits(raw),
        (err: unknown) =>
          err instanceof FailClosed && err.status === 503 && err.code === "tenant_worker_limits_invalid",
      );
    }
  });
});
