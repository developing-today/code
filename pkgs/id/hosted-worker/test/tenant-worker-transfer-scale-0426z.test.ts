import assert from "node:assert/strict";
import { test } from "node:test";
import {
  transferTenantWorkerState,
  type TenantWorkerTransferInput,
  type TenantWorkerTransferPorts,
  type TransferPhaseEvent,
} from "../src/tenant-worker-transfer.ts";
import { FailClosed } from "../src/routing.ts";

const VALID_DB_ID = "11111111-2222-3333-4444-555555555555";
const MIGRATION_ID = `tenant-worker-${VALID_DB_ID}`;
const MODULE_DIGEST = "a".repeat(64);
const STATE_DIGEST = "b".repeat(64);

function validInput(overrides: Partial<TenantWorkerTransferInput> = {}): TenantWorkerTransferInput {
  return {
    tenantId: "tenant-0426z",
    databaseId: VALID_DB_ID,
    jurisdiction: "us",
    moduleDigest: MODULE_DIGEST,
    activatedAt: "2026-12-25T04:26:00Z",
    ...overrides,
  };
}

function makePorts(overrides: Partial<TenantWorkerTransferPorts> = {}): {
  ports: TenantWorkerTransferPorts;
  sourceCalls: string[];
  targetCalls: string[];
  published: unknown[];
} {
  const sourceCalls: string[] = [];
  const targetCalls: string[] = [];
  const published: unknown[] = [];
  let targetCheckCount = 0;

  const ports: TenantWorkerTransferPorts = {
    async sourceState() {
      return { binding_id: "tenant-0426z", jurisdiction: "us", client_side_encryption: false };
    },
    async sourceFence() {
      return { fence: null, epoch_floor: 4 };
    },
    async sourceControl(path, body) {
      sourceCalls.push(path);
      if (path === "/v1/migration/snapshot") {
        return {
          migration_id: body.migration_id,
          routing_epoch: body.routing_epoch,
          binding_id: "tenant-0426z",
          client_side_encryption: false,
          digest: STATE_DIGEST,
        };
      }
      return { ok: true };
    },
    async targetControl(path, body) {
      targetCalls.push(path);
      if (path === "/v1/migration/target") {
        targetCheckCount += 1;
        if (targetCheckCount === 1) {
          return { activated: null, staged: null };
        }
        return { activated: null, staged: { migration_id: MIGRATION_ID, digest: STATE_DIGEST } };
      }
      if (path === "/v1/migration/import") {
        return { ok: true, idempotent: false };
      }
      if (path === "/v1/migration/activate") {
        return {
          activated: {
            migration_id: body?.migration_id,
            routing_epoch: body?.routing_epoch,
            tenant_database_id: body?.tenant_database_id,
            digest: STATE_DIGEST,
          },
        };
      }
      return { ok: true };
    },
    async publish(activation) {
      published.push(activation);
    },
    ...overrides,
  };

  return { ports, sourceCalls, targetCalls, published };
}

test("transferTenantWorkerState rejects malformed inputs before touching ports", async () => {
  let called = false;
  const { ports } = makePorts({
    async sourceFence() {
      called = true;
      return { fence: null, epoch_floor: 0 };
    },
  });

  const badInputs: TenantWorkerTransferInput[] = [
    validInput({ tenantId: "" }),
    validInput({ tenantId: " padded " }),
    validInput({ jurisdiction: "mars" as TenantWorkerTransferInput["jurisdiction"] }),
    validInput({ databaseId: "not-a-uuid" }),
    validInput({ moduleDigest: "short" }),
    validInput({ activatedAt: "not-a-date" }),
  ];

  for (const input of badInputs) {
    await assert.rejects(
      () => transferTenantWorkerState(input, ports),
      (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_worker_activation",
    );
  }
  assert.equal(called, false);
});

test("transferTenantWorkerState emits ordered phase telemetry and isolates listener throws", async () => {
  const { ports, sourceCalls, targetCalls, published } = makePorts();
  const events: TransferPhaseEvent[] = [];
  let tick = 1000;

  const proof = await transferTenantWorkerState(validInput(), ports, {
    now: () => {
      tick += 5;
      return tick;
    },
    onPhase(event) {
      events.push(event);
      throw new Error("observer failure must be swallowed");
    },
  });

  assert.equal(proof.databaseId, VALID_DB_ID);
  assert.equal(proof.stateDigest, STATE_DIGEST);
  assert.equal(proof.migrationId, MIGRATION_ID);
  assert.equal(published.length, 1);
  assert.deepEqual(sourceCalls, ["/v1/migration/freeze", "/v1/migration/snapshot", "/v1/migration/seal"]);
  assert.deepEqual(targetCalls, [
    "/v1/migration/target",
    "/v1/migration/import",
    "/v1/migration/target",
    "/v1/migration/activate",
  ]);
  assert.deepEqual(
    events.map((e) => e.phase),
    ["preflight", "freeze", "snapshot", "target_check", "import", "verify_stage", "activate", "publish", "seal"],
  );
  assert.ok(events.every((e) => e.outcome === "ok" && e.durationMs >= 0 && e.migrationId === MIGRATION_ID));
});

test("transferTenantWorkerState unfreezes on pre-activation error but retains fence after activation", async () => {
  // Failure during import (before activation) unfreezes fresh source fence
  const preAct = makePorts({
    async targetControl(path) {
      if (path === "/v1/migration/target") return { activated: null, staged: null };
      if (path === "/v1/migration/import") return { error: "disk_full" };
      return { ok: true };
    },
  });
  await assert.rejects(
    () => transferTenantWorkerState(validInput(), preAct.ports),
    (err: unknown) => err instanceof FailClosed && err.status === 503,
  );
  assert.ok(preAct.sourceCalls.includes("/v1/migration/unfreeze"));

  // Failure during publish (after activation) MUST NOT unfreeze source
  const postAct = makePorts({
    async publish() {
      throw new Error("registry write timeout");
    },
  });
  await assert.rejects(
    () => transferTenantWorkerState(validInput(), postAct.ports),
    (err: unknown) => err instanceof FailClosed && err.status === 503,
  );
  assert.equal(postAct.sourceCalls.includes("/v1/migration/unfreeze"), false);
});

test("transferTenantWorkerState resumes already-activated target without re-importing", async () => {
  const resumed = makePorts({
    async sourceFence() {
      return {
        fence: { migration_id: MIGRATION_ID, state: "frozen", routing_epoch: 5 },
        epoch_floor: 5,
      };
    },
    async targetControl(path) {
      if (path === "/v1/migration/target") {
        return {
          activated: JSON.stringify({
            migration_id: MIGRATION_ID,
            routing_epoch: 6,
            tenant_database_id: VALID_DB_ID,
            digest: STATE_DIGEST,
          }),
        };
      }
      throw new Error(`unexpected target call: ${path}`);
    },
  });

  const proof = await transferTenantWorkerState(validInput(), resumed.ports);
  assert.equal(proof.stateDigest, STATE_DIGEST);
  assert.deepEqual(resumed.sourceCalls, ["/v1/migration/snapshot", "/v1/migration/seal"]);
  assert.deepEqual(resumed.published.length, 1);
});
