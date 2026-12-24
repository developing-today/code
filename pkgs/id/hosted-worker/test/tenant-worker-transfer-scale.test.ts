// Input-guard and phase-observability tests for tenant-worker-transfer.ts
// (Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import { FailClosed, type Jurisdiction } from "../src/routing.ts";
import {
  transferTenantWorkerState,
  type TenantWorkerTransferPorts,
  type TransferPhaseEvent,
} from "../src/tenant-worker-transfer.ts";

const DB_ID = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const DIGEST = "b".repeat(64);
const NOW = "2026-12-24T02:48:00.000Z";

function happyPorts(onCall: (name: string) => void): TenantWorkerTransferPorts {
  let staged: Record<string, unknown> | null = null;
  let activated: Record<string, unknown> | null = null;
  return {
    async sourceState() {
      onCall("sourceState");
      return { binding_id: "tenant-1", jurisdiction: "us", client_side_encryption: false };
    },
    async sourceFence() {
      onCall("sourceFence");
      return { fence: null, epoch_floor: 1 };
    },
    async sourceControl(path) {
      onCall(`sourceControl:${path}`);
      if (path === "/v1/migration/snapshot") {
        return {
          migration_id: `tenant-worker-${DB_ID}`,
          routing_epoch: 2,
          binding_id: "tenant-1",
          client_side_encryption: false,
          digest: DIGEST,
        };
      }
      return { ok: true };
    },
    async targetControl(path, body) {
      onCall(`targetControl:${path}`);
      if (path === "/v1/migration/target") {
        return { activated, staged };
      }
      if (path === "/v1/migration/import") {
        staged = { migration_id: `tenant-worker-${DB_ID}`, digest: DIGEST };
        return { ok: true, idempotent: false };
      }
      if (path === "/v1/migration/activate") {
        activated = {
          migration_id: body?.migration_id,
          digest: DIGEST,
          tenant_database_id: body?.tenant_database_id,
          routing_epoch: body?.routing_epoch,
        };
        return { ok: true, activated };
      }
      return { ok: true };
    },
    async publish() {
      onCall("publish");
    },
  };
}

test("rejects padded tenantId and unsupported jurisdiction before touching any remote port", async () => {
  const calls: string[] = [];
  const ports = happyPorts((c) => calls.push(c));

  await assert.rejects(
    () =>
      transferTenantWorkerState(
        {
          tenantId: " tenant-1 ",
          databaseId: DB_ID,
          jurisdiction: "us",
          moduleDigest: DIGEST,
          activatedAt: NOW,
        },
        ports,
      ),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_worker_activation",
  );

  await assert.rejects(
    () =>
      transferTenantWorkerState(
        {
          tenantId: "tenant-1",
          databaseId: DB_ID,
          jurisdiction: "ap-south" as Jurisdiction,
          moduleDigest: DIGEST,
          activatedAt: NOW,
        },
        ports,
      ),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_worker_activation",
  );

  assert.equal(calls.length, 0);
});

test("emits ordered phase latency events and isolates listener errors", async () => {
  const calls: string[] = [];
  const events: TransferPhaseEvent[] = [];
  let clock = 1_000;
  const proof = await transferTenantWorkerState(
    {
      tenantId: "tenant-1",
      databaseId: DB_ID,
      jurisdiction: "us",
      moduleDigest: DIGEST,
      activatedAt: NOW,
    },
    happyPorts((c) => {
      calls.push(c);
      clock += 10;
    }),
    {
      now: () => clock,
      onPhase: (ev) => {
        events.push(ev);
        if (ev.phase === "import") throw new Error("telemetry sink down");
      },
    },
  );

  assert.equal(proof.stateDigest, DIGEST);
  assert.deepEqual(
    events.map((e) => e.phase),
    ["preflight", "freeze", "snapshot", "target_check", "import", "verify_stage", "activate", "publish", "seal"],
  );
  assert.ok(events.every((e) => e.outcome === "ok" && e.durationMs >= 0));
});
