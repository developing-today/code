// Scale, boundary, and concurrent dispatch hardening tests for tenant Worker limits
// (Refs #30975, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import worker from "../src/worker.ts";
import {
  parseTenantWorkerLimits,
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_SUBREQUESTS_MAX,
  TENANT_WORKER_RETRY_AFTER_SECONDS,
} from "../src/tenant-worker-limits.ts";
import { FailClosed } from "../src/routing.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

const DB = "11111111-2222-4333-8444-555555555555";

test("parseTenantWorkerLimits accepts exact inclusive boundaries and whitespace-wrapped JSON", () => {
  assert.equal(parseTenantWorkerLimits(null), null);
  assert.equal(parseTenantWorkerLimits("   \n\t  "), null);
  assert.equal(parseTenantWorkerLimits("  {}  "), null);

  assert.deepEqual(
    parseTenantWorkerLimits(
      JSON.stringify({ cpuMs: 1, subRequests: 1 }),
    ),
    { cpuMs: 1, subRequests: 1 },
  );
  assert.deepEqual(
    parseTenantWorkerLimits(
      JSON.stringify({ cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX }),
    ),
    { cpuMs: TENANT_WORKER_CPU_MS_MAX, subRequests: TENANT_WORKER_SUBREQUESTS_MAX },
  );
  assert.deepEqual(parseTenantWorkerLimits('{"subRequests":1}'), { subRequests: 1 });
  assert.equal(TENANT_WORKER_RETRY_AFTER_SECONDS, 5);
});

test("parseTenantWorkerLimits fails closed on prototype keys, non-integers, and out-of-range numbers", () => {
  const invalidPayloads = [
    '{"cpuMs":null}',
    '{"subRequests":null}',
    '{"cpuMs":true}',
    '{"subRequests":"10"}',
    '{"cpuMs":-1}',
    '{"subRequests":0}',
    '{"subRequests":2.5}',
    '{"cpuMs":1e30}',
    '{"__proto__":{"cpuMs":10}}',
    '{"constructor":{"cpuMs":10}}',
    '{"cpuMs":10,"extra":1}',
    '"string"',
    "42",
    "true",
  ];

  for (const raw of invalidPayloads) {
    assert.throws(
      () => parseTenantWorkerLimits(raw),
      (err: unknown) =>
        err instanceof FailClosed &&
        err.status === 503 &&
        err.code === "tenant_worker_limits_invalid",
      `expected fail-closed 503 for payload: ${raw}`,
    );
  }
});

test("parseTenantWorkerLimits remains deterministic across 1000 varied parses", () => {
  for (let i = 1; i <= 1000; i++) {
    const cpuMs = ((i * 297) % TENANT_WORKER_CPU_MS_MAX) + 1;
    const subRequests = ((i * 13) % TENANT_WORKER_SUBREQUESTS_MAX) + 1;
    const parsed = parseTenantWorkerLimits(`{"cpuMs":${cpuMs},"subRequests":${subRequests}}`);
    assert.deepEqual(parsed, { cpuMs, subRequests });
  }
});

function registryFor(bindingId: string): TenancyDatabase {
  return {
    prepare(_query: string) {
      return {
        bind(_id: string) {
          return {
            async first<T extends Record<string, unknown>>(): Promise<T | null> {
              return {
                binding_id: bindingId,
                binding_status: "active",
                account_state: "active",
                tenant_state: "active",
                tenant_jurisdiction: "us",
                tenant_backend: "d1",
                tenant_database_id: DB,
                tenant_worker_activation: JSON.stringify({
                  databaseId: DB,
                  scriptName: `tenant-d1-${DB}`,
                  moduleDigest: "a".repeat(64),
                  stateDigest: "b".repeat(64),
                  migrationId: "tenant-worker-migration",
                  activatedAt: "2026-12-24T00:00:00.000Z",
                }),
              } as unknown as T;
            },
          };
        },
      };
    },
  };
}

test("concurrent front-door dispatches propagate custom limits and isolate failing tenant scripts", async () => {
  const bindingId = "e1".repeat(16);
  const dispatches: unknown[][] = [];
  let count = 0;

  const env = {
    TENANCY_DB: registryFor(bindingId),
    TENANT_WORKERS: {
      get(...args: unknown[]) {
        dispatches.push(args);
        const callIndex = ++count;
        return {
          async fetch() {
            if (callIndex % 3 === 0) {
              throw new Error(`internal-secret-cpu-exceeded-${callIndex}`);
            }
            return new Response(`ok-${callIndex}`, { status: 200 });
          },
        };
      },
    },
    TENANT_WORKER_LIMITS: '{"cpuMs":25,"subRequests":12}',
    FRONT_DOOR_CALLERS: JSON.stringify([{ token: "tok-concurrent", bindingId, jurisdiction: "us" }]),
  };

  const responses = await Promise.all(
    Array.from({ length: 12 }, (_, idx) =>
      worker.fetch(
        new Request(`https://hosted.example/v1/state?i=${idx}`, {
          headers: { authorization: "Bearer tok-concurrent" },
        }),
        env as never,
      ),
    ),
  );

  assert.equal(dispatches.length, 12);
  for (const args of dispatches) {
    assert.deepEqual(args, [`tenant-d1-${DB}`, {}, { limits: { cpuMs: 25, subRequests: 12 } }]);
  }

  let okCount = 0;
  let failCount = 0;
  for (const res of responses) {
    if (res.status === 200) {
      okCount++;
    } else {
      failCount++;
      assert.equal(res.status, 503);
      assert.equal(res.headers.get("retry-after"), String(TENANT_WORKER_RETRY_AFTER_SECONDS));
      const body = (await res.json()) as { error: string; message: string };
      assert.equal(body.error, "tenant_worker_failed");
      assert.equal(body.message.includes("internal-secret"), false);
    }
  }
  assert.equal(okCount, 8);
  assert.equal(failCount, 4);
});
