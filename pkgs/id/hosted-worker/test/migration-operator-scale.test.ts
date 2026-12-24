import assert from "node:assert/strict";
import { test } from "node:test";
import type { MigrationPorts } from "../src/migration-coordinator.ts";
import {
  getMigrationOperatorStats,
  handleMigrationOperatorRequest,
  resetMigrationOperatorStats,
} from "../src/migration-operator.ts";

const BINDING = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

function stubPorts(): MigrationPorts {
  return {
    directory: {
      async findByBindingId() {
        return null;
      },
    },
    control: async () => Response.json({}),
    async copyBlob() {},
    now: () => Date.now(),
  } as unknown as MigrationPorts;
}

test("migration operator caches configured token digest and tracks auth failures", async () => {
  resetMigrationOperatorStats();
  const env = { MIGRATION_OPERATOR_TOKEN: "operator-secret-alpha" };
  const ports = stubPorts();

  const makeReq = (token: string, action = "start") =>
    new Request(`https://hosted.example/v1/internal/migrations/${action}`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify({ binding_id: BINDING, migration_id: "mig-1", target_jurisdiction: "eu" }),
    });

  const first = await handleMigrationOperatorRequest(makeReq("operator-secret-alpha"), env, ports);
  assert.equal(first.status, 404);
  const second = await handleMigrationOperatorRequest(makeReq("operator-secret-alpha"), env, ports);
  assert.equal(second.status, 404);
  const badAuth = await handleMigrationOperatorRequest(makeReq("wrong-secret"), env, ports);
  assert.equal(badAuth.status, 401);

  const stats = getMigrationOperatorStats();
  assert.equal(stats.requestsTotal, 3);
  assert.equal(stats.tokenDigestCacheMisses, 1);
  assert.equal(stats.tokenDigestCacheHits, 2);
  assert.equal(stats.tokenDigestCacheSize, 1);
  assert.equal(stats.authFailures, 1);
  assert.equal(stats.actions.start, 2);
});

test("migration operator bounds token digest cache size and tracks oversized bodies", async () => {
  resetMigrationOperatorStats();
  const ports = stubPorts();

  for (let i = 0; i < 12; i++) {
    const token = `rotating-secret-${i}`;
    const req = new Request("https://hosted.example/v1/internal/migrations/abort", {
      method: "POST",
      headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
      body: JSON.stringify({ binding_id: BINDING, migration_id: "mig-rot" }),
    });
    const res = await handleMigrationOperatorRequest(req, { MIGRATION_OPERATOR_TOKEN: token }, ports);
    assert.equal(res.status, 404);
  }

  const bigReq = new Request("https://hosted.example/v1/internal/migrations/resume", {
    method: "POST",
    headers: { authorization: "Bearer rotating-secret-11", "content-type": "application/json" },
    body: JSON.stringify({ pad: "x".repeat(5000) }),
  });
  const bigRes = await handleMigrationOperatorRequest(
    bigReq,
    { MIGRATION_OPERATOR_TOKEN: "rotating-secret-11" },
    ports,
  );
  assert.equal(bigRes.status, 413);

  const stats = getMigrationOperatorStats();
  assert.equal(stats.tokenDigestCacheSize, 8);
  assert.equal(stats.bodyTooLargeRejections, 1);
  assert.equal(stats.actions.abort, 12);
  assert.equal(stats.actions.resume, 1);
});
