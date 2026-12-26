import { test } from "node:test";
import assert from "node:assert/strict";
import worker from "../src/worker.ts";
import {
  parseTenantWorkerLimits,
  TENANT_WORKER_CPU_MS_MAX,
  TENANT_WORKER_SUBREQUESTS_MAX,
} from "../src/tenant-worker-limits.ts";
import type { TenancyDatabase } from "../src/tenancy-registry.ts";

// #30975: per-request limits on tenant Worker dispatch.

const DB = "11111111-2222-3333-4444-555555555555";

test("unset limits parse to none, and valid ones as given", () => {
  assert.equal(parseTenantWorkerLimits(undefined), null);
  assert.equal(parseTenantWorkerLimits(""), null);
  assert.equal(parseTenantWorkerLimits("{}"), null);
  assert.deepEqual(parseTenantWorkerLimits('{"cpuMs":50,"subRequests":20}'), { cpuMs: 50, subRequests: 20 });
  assert.deepEqual(parseTenantWorkerLimits('{"cpuMs":50}'), { cpuMs: 50 });
});

test("malformed limits fail closed", () => {
  for (const raw of [
    "not json",
    "[]",
    "null",
    '{"cpuMs":0}',
    '{"cpuMs":1.5}',
    '{"cpuMs":"50"}',
    `{"cpuMs":${TENANT_WORKER_CPU_MS_MAX + 1}}`,
    `{"subRequests":${TENANT_WORKER_SUBREQUESTS_MAX + 1}}`,
    '{"cpu_ms":50}',
  ]) {
    assert.throws(() => parseTenantWorkerLimits(raw), { code: "tenant_worker_limits_invalid", status: 503 }, raw);
  }
});

function registry(bindingId: string): TenancyDatabase {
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

function door(bindingId: string, limits: string | undefined, answer: () => Promise<Response>) {
  const gets: unknown[][] = [];
  const env = {
    TENANCY_DB: registry(bindingId),
    TENANT_WORKERS: {
      get(...args: unknown[]) {
        gets.push(args);
        return { fetch: answer };
      },
    },
    ...(limits === undefined ? {} : { TENANT_WORKER_LIMITS: limits }),
    FRONT_DOOR_CALLERS: JSON.stringify([{ token: `limits-${bindingId.slice(0, 4)}`, bindingId, jurisdiction: "us" }]),
  };
  const send = () =>
    worker.fetch(
      new Request("https://hosted.example/v1/state", {
        headers: { authorization: `Bearer limits-${bindingId.slice(0, 4)}` },
      }),
      env as never,
    );
  return { send, gets };
}

test("configured limits ride every tenant dispatch, and unset limits keep the plain call", async () => {
  const limited = door("d1".repeat(16), '{"cpuMs":50,"subRequests":20}', async () => new Response("ok"));
  assert.equal((await limited.send()).status, 200);
  assert.deepEqual(limited.gets, [[`tenant-d1-${DB}`, {}, { limits: { cpuMs: 50, subRequests: 20 } }]]);

  const plain = door("d2".repeat(16), undefined, async () => new Response("ok"));
  assert.equal((await plain.send()).status, 200);
  assert.deepEqual(plain.gets, [[`tenant-d1-${DB}`]]);
});

test("malformed limits refuse before any dispatch", async () => {
  const bad = door("d3".repeat(16), '{"cpuMs":-1}', async () => new Response("ok"));
  const res = await bad.send();
  assert.equal(res.status, 503);
  assert.equal(((await res.json()) as { error: string }).error, "tenant_worker_limits_invalid");
  assert.equal(bad.gets.length, 0);
});

test("a tenant script that throws is answered by name with a retry hint", async () => {
  const failing = door("d4".repeat(16), '{"cpuMs":10}', async () => {
    throw new Error("Worker exceeded CPU time limit.");
  });
  const res = await failing.send();
  assert.equal(res.status, 503);
  assert.equal(res.headers.get("retry-after"), "5");
  const body = (await res.json()) as { error: string; message: string };
  assert.equal(body.error, "tenant_worker_failed");
  // The script's own error text stays in the logs.
  assert.ok(!body.message.includes("CPU"));
});
