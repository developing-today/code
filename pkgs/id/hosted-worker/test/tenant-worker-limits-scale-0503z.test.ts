// Scale, boundary, and fail-closed parser tests for tenant-worker-limits
// (Refs #30975, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import { FailClosed } from "../src/routing.ts";
import {
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
  TENANT_WORKER_SUBREQUESTS_MAX,
  parseTenantWorkerLimits,
} from "../src/tenant-worker-limits.ts";

function assertLimitsFailClosed(raw: string, label: string): void {
  assert.throws(
    () => parseTenantWorkerLimits(raw),
    (err: unknown) => {
      assert.ok(err instanceof FailClosed, `${label}: expected FailClosed`);
      assert.equal(err.status, 503, `${label}: expected 503`);
      assert.equal(err.code, "tenant_worker_limits_invalid", `${label}: expected code`);
      return true;
    },
    label,
  );
}

test("tenant-worker-limits constants and unset/empty inputs return null", () => {
  assert.equal(TENANT_WORKER_CPU_MS_MAX, 300_000);
  assert.equal(TENANT_WORKER_SUBREQUESTS_MAX, 10_000);
  assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);

  assert.equal(parseTenantWorkerLimits(undefined), null);
  assert.equal(parseTenantWorkerLimits(null), null);
  assert.equal(parseTenantWorkerLimits(""), null);
  assert.equal(parseTenantWorkerLimits("   \t\r\n  "), null);
  assert.equal(parseTenantWorkerLimits("{}"), null);
  assert.equal(parseTenantWorkerLimits("  {  }  "), null);
});

test("parseTenantWorkerLimits accepts exact lower and upper bounds for cpuMs and subRequests", () => {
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

test("parseTenantWorkerLimits fails closed with 503 on malformed JSON, wrong shapes, unknown keys, and out-of-range values", () => {
  const invalidPayloads: ReadonlyArray<[string, string]> = [
    ["{not json", "malformed JSON"],
    ["null", "JSON null"],
    ["true", "JSON boolean"],
    ["42", "JSON number"],
    ['"cpuMs"', "JSON string"],
    ["[]", "JSON array"],
    [JSON.stringify({ cpuMs: 10, extra: 1 }), "unknown key"],
    [JSON.stringify({ cpu_ms: 10 }), "snake_case unknown key"],
    [JSON.stringify({ cpuMs: 0 }), "cpuMs zero"],
    [JSON.stringify({ cpuMs: -5 }), "cpuMs negative"],
    [JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX + 1 }), "cpuMs above max"],
    [JSON.stringify({ cpuMs: 12.5 }), "cpuMs float"],
    [JSON.stringify({ cpuMs: "50" }), "cpuMs string"],
    [JSON.stringify({ cpuMs: null }), "cpuMs null"],
    [JSON.stringify({ subRequests: 0 }), "subRequests zero"],
    [JSON.stringify({ subRequests: -1 }), "subRequests negative"],
    [JSON.stringify({ subRequests: TENANT_WORKER_SUBREQUESTS_MAX + 1 }), "subRequests above max"],
    [JSON.stringify({ subRequests: 3.14 }), "subRequests float"],
    [JSON.stringify({ subRequests: "10" }), "subRequests string"],
    [JSON.stringify({ subRequests: false }), "subRequests boolean"],
    ['{"cpuMs": 9007199254740993}', "cpuMs non-safe integer"],
  ];

  for (const [raw, label] of invalidPayloads) {
    assertLimitsFailClosed(raw, label);
  }
});

test("parseTenantWorkerLimits stays deterministic across a 5000-iteration mixed valid/invalid sweep", () => {
  let validCount = 0;
  let rejectedCount = 0;

  for (let i = 0; i < 5000; i += 1) {
    if (i % 5 === 0) {
      const cpu = (i % TENANT_WORKER_CPU_MS_MAX) + 1;
      const sub = (i % TENANT_WORKER_SUBREQUESTS_MAX) + 1;
      const parsed = parseTenantWorkerLimits(JSON.stringify({ cpuMs: cpu, subRequests: sub }));
      assert.deepEqual(parsed, { cpuMs: cpu, subRequests: sub });
      validCount += 1;
    } else if (i % 5 === 1) {
      assert.equal(parseTenantWorkerLimits("{}"), null);
      validCount += 1;
    } else {
      assertLimitsFailClosed(
        JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX + i + 1 }),
        `sweep-${i}`,
      );
      rejectedCount += 1;
    }
  }

  assert.equal(validCount, 2000);
  assert.equal(rejectedCount, 3000);
});
