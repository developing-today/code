import { test } from "node:test";
import assert from "node:assert/strict";
import { FailClosed } from "../src/routing.ts";
import { transferTenantWorkerState, type TenantWorkerTransferPorts } from "../src/tenant-worker-transfer.ts";

const DB_ID = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const DIGEST = "a".repeat(64);
const NOW = "2026-12-20T06:00:00.000Z";

function failPorts(onCall: (name: string) => void): TenantWorkerTransferPorts {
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
    async targetControl(path) {
      onCall(`targetControl:${path}`);
      return { ok: true };
    },
    async publish() {
      onCall("publish");
    },
  };
}

test("transferTenantWorkerState fails closed with 400 before any RPC on invalid tenantId or databaseId", async () => {
  const calls: string[] = [];
  const ports = failPorts((name) => calls.push(name));
  for (const bad of [
    { tenantId: "   ", databaseId: DB_ID, jurisdiction: "us" as const, moduleDigest: DIGEST, activatedAt: NOW },
    {
      tenantId: "tenant-1",
      databaseId: "not-a-uuid",
      jurisdiction: "us" as const,
      moduleDigest: DIGEST,
      activatedAt: NOW,
    },
  ]) {
    await assert.rejects(
      transferTenantWorkerState(bad, ports),
      (e: unknown) => e instanceof FailClosed && e.status === 400 && e.code === "invalid_worker_activation",
    );
  }
  assert.equal(calls.length, 0);
});

test("transferTenantWorkerState validates non-object control responses and checks import ack before readback", async () => {
  const calls: string[] = [];
  const base = failPorts((name) => calls.push(name));
  const ports: TenantWorkerTransferPorts = {
    ...base,
    async targetControl(path) {
      calls.push(`targetControl:${path}`);
      if (path === "/v1/migration/target") return { activated: null, staged: null };
      if (path === "/v1/migration/import") return { idempotent: "yes" as unknown as boolean };
      return { ok: true };
    },
  };
  await assert.rejects(
    transferTenantWorkerState(
      { tenantId: "tenant-1", databaseId: DB_ID, jurisdiction: "us", moduleDigest: DIGEST, activatedAt: NOW },
      ports,
    ),
    (e: unknown) =>
      e instanceof FailClosed &&
      e.status === 503 &&
      e.code === "tenant_worker_transfer_failed" &&
      e.message.includes("target import acknowledgement is malformed"),
  );
  const targetReads = calls.filter((c) => c === "targetControl:/v1/migration/target");
  assert.equal(targetReads.length, 1, "should not issue post-import verification readback on malformed import ack");
});

test("transferTenantWorkerState reports malformed RPC label when targetControl returns null", async () => {
  const base = failPorts(() => {});
  const ports: TenantWorkerTransferPorts = {
    ...base,
    async targetControl() {
      return null as unknown as Record<string, unknown>;
    },
  };
  await assert.rejects(
    transferTenantWorkerState(
      { tenantId: "tenant-1", databaseId: DB_ID, jurisdiction: "us", moduleDigest: DIGEST, activatedAt: NOW },
      ports,
    ),
    (e: unknown) =>
      e instanceof FailClosed &&
      e.status === 503 &&
      e.code === "tenant_worker_transfer_failed" &&
      e.message.includes("target status returned malformed state"),
  );
});
