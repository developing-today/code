import assert from "node:assert/strict";
import { test } from "node:test";
import type { MigrationPorts } from "../src/migration-coordinator.ts";
import {
  getMigrationOperatorStats,
  handleMigrationOperatorRequest,
  migrationOperatorEnabled,
  resetMigrationOperatorStats,
} from "../src/migration-operator.ts";

const BINDING = "0123456789abcdef0123456789abcdef";
const TOKEN = "operator-secret-2243z";

function makePorts(record: Record<string, unknown> | null = null): MigrationPorts {
  return {
    directory: {
      async findByBindingId() {
        return record;
      },
    },
    control: async () => Response.json({}),
    async copyBlob() {},
    now: () => Date.now(),
  } as unknown as MigrationPorts;
}

test("migrationOperatorEnabled enforces bearer-token grammar and disabled env returns 503", async () => {
  resetMigrationOperatorStats();
  assert.equal(migrationOperatorEnabled({}), false);
  assert.equal(migrationOperatorEnabled({ MIGRATION_OPERATOR_TOKEN: "" }), false);
  assert.equal(migrationOperatorEnabled({ MIGRATION_OPERATOR_TOKEN: "has space" }), false);
  assert.equal(migrationOperatorEnabled({ MIGRATION_OPERATOR_TOKEN: "x".repeat(4097) }), false);
  assert.equal(migrationOperatorEnabled({ MIGRATION_OPERATOR_TOKEN: "x".repeat(4096) }), true);

  const req = new Request("https://hosted.example/v1/internal/migrations/start", {
    method: "POST",
    headers: { authorization: `Bearer ${TOKEN}` },
    body: JSON.stringify({ binding_id: BINDING, migration_id: "mig-1", target_jurisdiction: "eu" }),
  });
  const res = await handleMigrationOperatorRequest(req, {}, makePorts());
  assert.equal(res.status, 503);
  const body = (await res.json()) as { error: string };
  assert.equal(body.error, "migration_operator_disabled");
  assert.equal(getMigrationOperatorStats().requestsTotal, 1);
});

test("handleMigrationOperatorRequest fails closed on non-prefix, wrong method, unknown action, and missing auth", async () => {
  resetMigrationOperatorStats();
  const env = { MIGRATION_OPERATOR_TOKEN: TOKEN };
  const ports = makePorts();

  const nonPrefix = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/other", { method: "POST" }),
    env,
    ports,
  );
  assert.equal(nonPrefix.status, 404);
  assert.equal(getMigrationOperatorStats().requestsTotal, 0);

  const noAuth = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/start", { method: "POST" }),
    env,
    ports,
  );
  assert.equal(noAuth.status, 401);

  const wrongMethod = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/start", {
      method: "GET",
      headers: { authorization: `Bearer ${TOKEN}` },
    }),
    env,
    ports,
  );
  assert.equal(wrongMethod.status, 405);

  const unknownAction = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/status", {
      method: "POST",
      headers: { authorization: `Bearer ${TOKEN}` },
    }),
    env,
    ports,
  );
  assert.equal(unknownAction.status, 404);

  const stats = getMigrationOperatorStats();
  assert.equal(stats.requestsTotal, 3);
  assert.equal(stats.authFailures, 1);
});

test("handleMigrationOperatorRequest validates content-length, JSON object shape, exact keys, and IDs", async () => {
  resetMigrationOperatorStats();
  const env = { MIGRATION_OPERATOR_TOKEN: TOKEN };
  const ports = makePorts();

  const badLength = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/abort", {
      method: "POST",
      headers: { authorization: `Bearer ${TOKEN}`, "content-length": "9999" },
      body: JSON.stringify({ binding_id: BINDING, migration_id: "mig-1" }),
    }),
    env,
    ports,
  );
  assert.equal(badLength.status, 413);

  const arrayBody = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/abort", {
      method: "POST",
      headers: { authorization: `Bearer ${TOKEN}` },
      body: JSON.stringify([1, 2, 3]),
    }),
    env,
    ports,
  );
  assert.equal(arrayBody.status, 400);

  const extraKey = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/abort", {
      method: "POST",
      headers: { authorization: `Bearer ${TOKEN}` },
      body: JSON.stringify({ binding_id: BINDING, migration_id: "mig-1", extra: true }),
    }),
    env,
    ports,
  );
  assert.equal(extraKey.status, 400);

  const badBinding = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/abort", {
      method: "POST",
      headers: { authorization: `Bearer ${TOKEN}` },
      body: JSON.stringify({ binding_id: "not-hex", migration_id: "mig-1" }),
    }),
    env,
    ports,
  );
  assert.equal(badBinding.status, 400);

  const badMigrationId = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/abort", {
      method: "POST",
      headers: { authorization: `Bearer ${TOKEN}` },
      body: JSON.stringify({ binding_id: BINDING, migration_id: "bad/id with spaces" }),
    }),
    env,
    ports,
  );
  assert.equal(badMigrationId.status, 400);
  assert.equal(getMigrationOperatorStats().bodyTooLargeRejections, 1);
});

test("handleMigrationOperatorRequest returns 409 on conflicting active migration or invalid resume state", async () => {
  resetMigrationOperatorStats();
  const env = { MIGRATION_OPERATOR_TOKEN: TOKEN };

  const inProgressPorts = makePorts({
    subjectKey: "sub-1",
    phase: "copying",
    migrationId: "mig-existing",
    jurisdiction: "us",
    jurisdictionPending: "eu",
    routingEpoch: 3,
  });
  const conflictStart = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/start", {
      method: "POST",
      headers: { authorization: `Bearer ${TOKEN}` },
      body: JSON.stringify({ binding_id: BINDING, migration_id: "mig-new", target_jurisdiction: "eu" }),
    }),
    env,
    inProgressPorts,
  );
  assert.equal(conflictStart.status, 409);
  assert.equal(((await conflictStart.json()) as { error: string }).error, "migration_in_progress");

  const stablePorts = makePorts({
    subjectKey: "sub-1",
    phase: "stable",
    migrationId: null,
    jurisdiction: "us",
    jurisdictionPending: null,
    routingEpoch: 4,
  });
  const conflictResume = await handleMigrationOperatorRequest(
    new Request("https://hosted.example/v1/internal/migrations/resume", {
      method: "POST",
      headers: { authorization: `Bearer ${TOKEN}` },
      body: JSON.stringify({ binding_id: BINDING, migration_id: "mig-new", target_jurisdiction: "eu" }),
    }),
    env,
    stablePorts,
  );
  assert.equal(conflictResume.status, 409);
  assert.equal(((await conflictResume.json()) as { error: string }).error, "migration_not_in_progress");
});
