import assert from "node:assert/strict";
import { test } from "node:test";
import type { AttachmentSource } from "../src/attachment-availability.ts";
import { exportAttachmentPage, exportAttachmentPageWithMetrics } from "../src/attachment-export.ts";
import { sha256Hex, type ObjectReadCapability } from "../src/object-plane.ts";
import type { Partition } from "../src/references.ts";
import { FailClosed } from "../src/routing.ts";

const partition: Partition = { jurisdiction: "us", tier: "tenant-private" };

function mockSource(ids: readonly string[]): AttachmentSource {
  return {
    backend: "turso",
    partition,
    db: {
      execute: async () => ({ rows: ids.map((content_id) => ({ content_id })) }),
    },
  };
}

function makeGrant(contentId: string, overrides: Partial<ObjectReadCapability> = {}): ObjectReadCapability {
  return {
    contentId,
    jurisdiction: partition.jurisdiction,
    sensitivityTier: partition.tier,
    operation: "read",
    expiresAt: "2027-01-01T00:00:00Z",
    mac: "0".repeat(64),
    ...overrides,
  };
}

test("exportAttachmentPage enforces remaining byte budget across objects including zero-byte allowance", async () => {
  const payloadA = new Uint8Array([1, 2, 3, 4]);
  const payloadB = new Uint8Array([5, 6, 7, 8]);
  const idA = await sha256Hex(payloadA);
  const idB = await sha256Hex(payloadB);
  const sorted = [idA, idB].sort();
  const byId = new Map([
    [idA, payloadA],
    [idB, payloadB],
  ]);

  const authorized: string[] = [];
  const readCalls: string[] = [];
  const plane = {
    partition,
    readBounded: async (contentId: string, _cap: ObjectReadCapability, maxBytes: number) => {
      readCalls.push(contentId);
      const bytes = byId.get(contentId)!;
      if (bytes.length > maxBytes) {
        throw new FailClosed(413, "object_too_large", "object exceeds remaining byte budget");
      }
      return { bytes, head: { contentId, sizeBytes: bytes.length, servedFromReplica: 0 } };
    },
  };

  const result = await exportAttachmentPage(
    mockSource(sorted),
    plane,
    async (contentId) => {
      authorized.push(contentId);
      return makeGrant(contentId);
    },
    { limit: 2, maxBytes: 4 },
  );

  assert.equal(result.ok, false);
  assert.deepEqual(result.refusal, { kind: "attachment", reason: "byte_limit" });
  assert.deepEqual(authorized, sorted);
  assert.deepEqual(readCalls, sorted);
});

test("exportAttachmentPage rejects mismatched capability target before touching storage", async () => {
  const payload = new Uint8Array([9, 10, 11]);
  const contentId = await sha256Hex(payload);
  let readInvoked = false;
  const plane = {
    partition,
    readBounded: async () => {
      readInvoked = true;
      return { bytes: payload, head: { contentId, sizeBytes: payload.length, servedFromReplica: 0 } };
    },
  };

  const wrongCases: Partial<ObjectReadCapability>[] = [
    { contentId: "f".repeat(64) },
    { jurisdiction: "eu" },
    { sensitivityTier: "public" },
    { rangeStart: 0 },
  ];

  for (const overrides of wrongCases) {
    const result = await exportAttachmentPage(
      mockSource([contentId]),
      plane,
      async () => makeGrant(contentId, overrides),
      { limit: 1, maxBytes: 64 },
    );
    assert.equal(result.ok, false);
    assert.deepEqual(result.refusal, { kind: "attachment", reason: "denied" });
    assert.equal(readInvoked, false);
  }
});

test("exportAttachmentPageWithMetrics records per-phase timings and replica read count", async () => {
  const payload = new Uint8Array([42, 43]);
  const contentId = await sha256Hex(payload);
  const ticks = [10, 15, 15, 22, 22, 35, 35, 41, 45];
  let idx = 0;
  const plane = {
    partition,
    readBounded: async () => ({
      bytes: payload,
      head: { contentId, sizeBytes: payload.length, servedFromReplica: 1 },
    }),
  };

  const result = await exportAttachmentPageWithMetrics(
    mockSource([contentId]),
    plane,
    async () => makeGrant(contentId),
    { limit: 1, maxBytes: 64, now: () => ticks[idx++] ?? 45 },
  );

  assert.equal(result.ok, true);
  assert.equal(result.value.export.objects.length, 1);
  assert.equal(result.value.metrics.listMs, 5);
  assert.equal(result.value.metrics.authorizeMs, 7);
  assert.equal(result.value.metrics.readMs, 13);
  assert.equal(result.value.metrics.verifyMs, 6);
  assert.equal(result.value.metrics.totalMs, 35);
  assert.equal(result.value.metrics.objectCount, 1);
  assert.equal(result.value.metrics.totalBytes, 2);
  assert.equal(result.value.metrics.replicaReads, 1);
});
