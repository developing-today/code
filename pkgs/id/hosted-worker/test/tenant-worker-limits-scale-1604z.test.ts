import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { FailClosed } from "../src/routing.ts";
import {
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
  TENANT_WORKER_SUBREQUESTS_MAX,
  parseTenantWorkerLimits,
} from "../src/tenant-worker-limits.ts";

function assertFailClosed(raw: string, pattern: RegExp): void {
  assert.throws(
    () => parseTenantWorkerLimits(raw),
    (err: unknown) => {
      assert.ok(err instanceof FailClosed, "expected FailClosed error");
      assert.equal(err.status, 503);
      assert.equal(err.code, "tenant_worker_limits_invalid");
      assert.match(err.message, pattern);
      return true;
    },
  );
}

describe("tenant-worker-limits scale and fail-closed invariants (1604z)", () => {
  it("exposes expected upper bounds and retry-after constant", () => {
    assert.equal(TENANT_WORKER_CPU_MS_MAX, 300_000);
    assert.equal(TENANT_WORKER_SUBREQUESTS_MAX, 10_000);
    assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);
  });

  it("returns null for unset, whitespace, or empty-object settings", () => {
    assert.equal(parseTenantWorkerLimits(undefined), null);
    assert.equal(parseTenantWorkerLimits(null), null);
    assert.equal(parseTenantWorkerLimits(""), null);
    assert.equal(parseTenantWorkerLimits("   \t\n  "), null);
    assert.equal(parseTenantWorkerLimits("{}"), null);
  });

  it("parses 5,000 valid boundary and mixed limit payloads deterministically", () => {
    for (let i = 0; i < 5_000; i++) {
      const cpuMs = (i % TENANT_WORKER_CPU_MS_MAX) + 1;
      const subRequests = (i % TENANT_WORKER_SUBREQUESTS_MAX) + 1;
      const mode = i % 3;
      if (mode === 0) {
        assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ cpuMs, subRequests })), { cpuMs, subRequests });
      } else if (mode === 1) {
        assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ cpuMs })), { cpuMs });
      } else {
        assert.deepEqual(parseTenantWorkerLimits(JSON.stringify({ subRequests })), { subRequests });
      }
    }
    assert.deepEqual(
      parseTenantWorkerLimits(
        JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX }),
      ),
      { cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX },
    );
  });

  it("fails closed with 503 on malformed JSON, non-objects, unknown keys, and out-of-range numbers", () => {
    assertFailClosed("{bad json", /not JSON/);
    assertFailClosed("null", /must be an object/);
    assertFailClosed("[]", /must be an object/);
    assertFailClosed("42", /must be an object/);
    assertFailClosed('"cpuMs"', /must be an object/);
    assertFailClosed('{"cpuMs":10,"extra":1}', /unknown key "extra"/);
    assertFailClosed('{"memoryMb":128,"cpuMs":10}', /unknown key "memoryMb"/);

    for (const badCpu of [0, -1, 1.5, TENANT_WORKER_CPU_MS_MAX + 1, "10", null, true]) {
      assertFailClosed(JSON.stringify({ cpuMs: badCpu }), /cpuMs/);
    }
    for (const badSub of [0, -5, 2.25, TENANT_WORKER_SUBREQUESTS_MAX + 1, "5", null, false]) {
      assertFailClosed(JSON.stringify({ subRequests: badSub }), /subRequests/);
    }
  });
});
