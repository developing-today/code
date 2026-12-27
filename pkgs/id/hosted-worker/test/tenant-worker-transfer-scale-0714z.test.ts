// Observability, rollback-boundary, and retry-recovery invariants for tenant-worker-transfer (#5199).
import assert from "node:assert/strict";
import { test } from "node:test";
import { FailClosed } from "../src/routing.ts";
import {
  transferTenantWorkerState,
  type TenantWorkerTransferInput,
  type TenantWorkerTransferPorts,
  type TransferPhaseEvent,
} from "../src/tenant-worker-transfer.ts";

const DB_ID = "11111111-2222-4333-8444-555555555555";
const MIGRATION_ID = `tenant-worker-${DB_ID}`;
const MODULE_DIGEST = "b".repeat(64);
const STATE_DIGEST = "c".repeat(64);
const ACTIVATED_AT = "2026-12-26T07:14:00.000Z";

function baseInput(overrides: Partial<TenantWorkerTransferInput> = {}): TenantWorkerTransferInput {
  return {
    tenantId: "tenant-scale-0714z",
    databaseId: DB_ID,
    jurisdiction: "us",
    moduleDigest: MODULE_DIGEST,
    activatedAt: ACTIVATED_AT,
    ...overrides,
  };
}

function makePorts(opts: {
  fence?: Record<string, unknown> | null;
  epochFloor?: number;
  preActivated?: Record<string, unknown> | null;
  failAt?: "import" | "verify_stage" | "activate";
} = {}) {
  const calls: string[] = [];
  let targetCheckCount = 0;
  const epochFloor = opts.epochFloor ?? 4;
  const freezeEpoch =
    opts.fence && typeof opts.fence.routing_epoch === "number" ? opts.fence.routing_epoch : epochFloor + 1;
  const activationEpoch = freezeEpoch + 1;

  const ports: TenantWorkerTransferPorts = {
    async sourceState() {
      calls.push("sourceState");
      return { binding_id: "tenant-scale-0714z", jurisdiction: "us", client_side_encryption: false };
    },
    async sourceFence() {
      calls.push("sourceFence");
      return { fence: opts.fence ?? null, epoch_floor: epochFloor };
    },
    async sourceControl(path) {
      calls.push(`sourceControl:${path}`);
      if (path === "/v1/migration/snapshot") {
        return {
          migration_id: MIGRATION_ID,
          routing_epoch: freezeEpoch,
          binding_id: "tenant-scale-0714z",
          client_side_encryption: false,
          digest: STATE_DIGEST,
        };
      }
      return { ok: true };
    },
    async targetControl(path) {
      calls.push(`targetControl:${path}`);
      if (path === "/v1/migration/target") {
        targetCheckCount++;
        if (targetCheckCount === 1) {
          return { activated: opts.preActivated ?? null, staged: null };
        }
        if (opts.failAt === "verify_stage") {
          return { activated: null, staged: { migration_id: MIGRATION_ID, digest: "d".repeat(64) } };
        }
        return { activated: null, staged: { migration_id: MIGRATION_ID, digest: STATE_DIGEST } };
      }
      if (path === "/v1/migration/import") {
        if (opts.failAt === "import") {
          throw new Error("transient import transport error");
        }
        return { ok: true, idempotent: false };
      }
      if (path === "/v1/migration/activate") {
        if (opts.failAt === "activate") {
          throw new Error("uncertain activation timeout");
        }
        return {
          ok: true,
          activated: {
            migration_id: MIGRATION_ID,
            digest: STATE_DIGEST,
            tenant_database_id: DB_ID,
            routing_epoch: activationEpoch,
          },
        };
      }
      return { ok: true };
    },
    async publish() {
      calls.push("publish");
    },
  };

  return { ports, calls };
}

test("transferTenantWorkerState emits deterministic phase telemetry and isolates throwing onPhase listeners", async () => {
  const { ports } = makePorts();
  const events: TransferPhaseEvent[] = [];
  let tick = 1_000;

  const proof = await transferTenantWorkerState(baseInput(), ports, {
    now: () => {
      tick += 5;
      return tick;
    },
    onPhase(event) {
      events.push(event);
      throw new Error("telemetry sink down");
    },
  });

  assert.equal(proof.migrationId, MIGRATION_ID);
  assert.equal(proof.stateDigest, STATE_DIGEST);
  assert.equal(proof.moduleDigest, MODULE_DIGEST);
  assert.deepEqual(
    events.map((e) => e.phase),
    ["preflight", "freeze", "snapshot", "target_check", "import", "verify_stage", "activate", "publish", "seal"],
  );
  for (const ev of events) {
    assert.equal(ev.migrationId, MIGRATION_ID);
    assert.equal(ev.outcome, "ok");
    assert.equal(ev.durationMs, 5);
  }
});

test("fresh transfer unfreezes source when failure happens before activate, but keeps fence on uncertain activate", async () => {
  const beforeActivate = makePorts({ failAt: "import" });
  const beforeEvents: TransferPhaseEvent[] = [];
  await assert.rejects(
    () =>
      transferTenantWorkerState(baseInput(), beforeActivate.ports, {
        onPhase: (e) => beforeEvents.push(e),
      }),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_transfer_failed",
  );
  assert.ok(beforeActivate.calls.includes("sourceControl:/v1/migration/unfreeze"));
  assert.ok(beforeEvents.some((e) => e.phase === "import" && e.outcome === "error"));
  assert.ok(beforeEvents.some((e) => e.phase === "unfreeze" && e.outcome === "ok"));

  const duringActivate = makePorts({ failAt: "activate" });
  await assert.rejects(
    () => transferTenantWorkerState(baseInput(), duringActivate.ports),
    (err: unknown) => err instanceof FailClosed && err.code === "tenant_worker_transfer_failed",
  );
  assert.equal(duringActivate.calls.includes("sourceControl:/v1/migration/unfreeze"), false);
});

test("resumed transfer with already-activated target skips freeze/import/activate and completes publish + seal", async () => {
  const { ports, calls } = makePorts({
    fence: { migration_id: MIGRATION_ID, state: "frozen", routing_epoch: 5 },
    epochFloor: 5,
    preActivated: {
      migration_id: MIGRATION_ID,
      digest: STATE_DIGEST,
      tenant_database_id: DB_ID,
      routing_epoch: 6,
    },
  });

  const proof = await transferTenantWorkerState(baseInput(), ports);
  assert.equal(proof.migrationId, MIGRATION_ID);
  assert.equal(calls.includes("sourceControl:/v1/migration/freeze"), false);
  assert.equal(calls.includes("targetControl:/v1/migration/import"), false);
  assert.equal(calls.includes("targetControl:/v1/migration/activate"), false);
  assert.ok(calls.includes("publish"));
  assert.ok(calls.includes("sourceControl:/v1/migration/seal"));
});

test("transferTenantWorkerState fails closed on malformed tenantId, moduleDigest, or activatedAt", async () => {
  const { ports } = makePorts();

  await assert.rejects(
    () => transferTenantWorkerState(baseInput({ tenantId: " padded " }), ports),
    FailClosed,
  );
  await assert.rejects(
    () => transferTenantWorkerState(baseInput({ moduleDigest: "not-hex" }), ports),
    FailClosed,
  );
  await assert.rejects(
    () => transferTenantWorkerState(baseInput({ activatedAt: "" }), ports),
    FailClosed,
  );
});
