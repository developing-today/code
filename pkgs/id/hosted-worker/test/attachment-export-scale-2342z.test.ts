import assert from "node:assert/strict";
import { test } from "node:test";
import type { AttachmentSource } from "../src/attachment-availability.ts";
import {
  MAX_EXPORT_BYTES,
  exportAttachmentPage,
  exportAttachmentPageWithMetrics,
} from "../src/attachment-export.ts";
import { sha256Hex, type ObjectReadCapability, type Partition } from "../src/object-plane.ts";
import { FailClosed } from "../src/routing.ts";

const US_PRIVATE: Partition = { jurisdiction: "us", tier: "tenant-private" };

function tursoSource(ids: readonly string[]): AttachmentSource {
  return {
    backend: "turso",
    partition: US_PRIVATE,
    db: {
      execute: async ({ args }) => {
        const after = String(args[0]);
        const limit = Number(args[3]);
        const rows = ids
          .filter((id) => id > after)
          .slice(0, limit)
          .map((content_id) => ({ content_id }));
        return { rows };
      },
    },
  };
}

function validGrant(contentId: string, overrides: Partial<ObjectReadCapability> = {}): ObjectReadCapability {
  return {
    contentId,
    jurisdiction: "us",
    sensitivityTier: "tenant-private",
    operation: "read",
    ...overrides,
  } as ObjectReadCapability;
}

test("exportAttachmentPageWithMetrics rejects invalid maxBytes fail-closed without calling authorize", async () => {
  const bytes = new TextEncoder().encode("payload");
  const id = await sha256Hex(bytes);
  let authCalls = 0;
  const plane = {
    partition: US_PRIVATE,
    readBounded: async () => {
      throw new Error("must not read");
    },
  };
  for (const maxBytes of [0, -1, 1.5, Number.NaN, MAX_EXPORT_BYTES + 1]) {
    const res = await exportAttachmentPageWithMetrics(
      tursoSource([id]),
      plane,
      async () => {
        authCalls++;
        return validGrant(id);
      },
      { maxBytes },
    );
    assert.equal(res.ok, false);
    if (!res.ok) assert.equal(res.refusal.kind, "verification");
  }
  assert.equal(authCalls, 0);
});

test("exportAttachmentPage rejects null, mismatched-jurisdiction, and ranged grants as denied", async () => {
  const bytes = new TextEncoder().encode("hello-export");
  const id = await sha256Hex(bytes);
  const plane = {
    partition: US_PRIVATE,
    readBounded: async () => ({ bytes, head: { contentId: id, sizeBytes: bytes.length, servedFromReplica: 0 } }),
  };

  const cases: (ObjectReadCapability | null)[] = [
    null,
    validGrant(id, { jurisdiction: "eu" }),
    validGrant(id, { rangeStart: 0, rangeEnd: 4 }),
  ];
  for (const grant of cases) {
    const res = await exportAttachmentPage(tursoSource([id]), plane, async () => grant);
    assert.equal(res.ok, false);
    if (!res.ok) assert.deepEqual(res.refusal, { kind: "attachment", reason: "denied" });
  }
});

test("exportAttachmentPage maps FailClosed codes and digest mismatch accurately", async () => {
  const bytes = new TextEncoder().encode("verified-bytes");
  const id = await sha256Hex(bytes);

  const tooLarge = await exportAttachmentPage(
    tursoSource([id]),
    {
      partition: US_PRIVATE,
      readBounded: async () => {
        throw new FailClosed(413, "object_too_large", "too big");
      },
    },
    async () => validGrant(id),
  );
  assert.equal(tooLarge.ok, false);
  if (!tooLarge.ok) assert.deepEqual(tooLarge.refusal, { kind: "attachment", reason: "byte_limit" });

  const notFound = await exportAttachmentPage(
    tursoSource([id]),
    {
      partition: US_PRIVATE,
      readBounded: async () => {
        throw new FailClosed(404, "object_not_found", "missing");
      },
    },
    async () => validGrant(id),
  );
  assert.equal(notFound.ok, false);
  if (!notFound.ok) assert.deepEqual(notFound.refusal, { kind: "attachment", reason: "no_verified_copy" });

  const forbidden = await exportAttachmentPage(
    tursoSource([id]),
    {
      partition: US_PRIVATE,
      readBounded: async () => {
        throw new FailClosed(403, "forbidden", "denied");
      },
    },
    async () => validGrant(id),
  );
  assert.equal(forbidden.ok, false);
  if (!forbidden.ok) assert.deepEqual(forbidden.refusal, { kind: "attachment", reason: "denied" });

  const corrupted = new TextEncoder().encode("tampered-bytes");
  const badDigest = await exportAttachmentPage(
    tursoSource([id]),
    {
      partition: US_PRIVATE,
      readBounded: async () => ({
        bytes: corrupted,
        head: { contentId: id, sizeBytes: corrupted.length, servedFromReplica: 0 },
      }),
    },
    async () => validGrant(id),
  );
  assert.equal(badDigest.ok, false);
  if (!badDigest.ok) assert.deepEqual(badDigest.refusal, { kind: "attachment", reason: "no_verified_copy" });
});

test("exportAttachmentPageWithMetrics verifies SHA-256 and records per-phase timing and replica counts", async () => {
  const b1 = new TextEncoder().encode("alpha-payload");
  const b2 = new TextEncoder().encode("beta-payload-longer");
  const id1 = await sha256Hex(b1);
  const id2 = await sha256Hex(b2);
  const sorted = [id1, id2].sort();
  const byId = new Map<string, { bytes: Uint8Array; replica: number }>([
    [id1, { bytes: b1, replica: 0 }],
    [id2, { bytes: b2, replica: 1 }],
  ]);

  let clock = 100;
  const step = () => {
    clock += 5;
    return clock;
  };
  const res = await exportAttachmentPageWithMetrics(
    tursoSource(sorted),
    {
      partition: US_PRIVATE,
      readBounded: async (contentId) => {
        const entry = byId.get(contentId)!;
        return {
          bytes: entry.bytes,
          head: { contentId, sizeBytes: entry.bytes.length, servedFromReplica: entry.replica },
        };
      },
    },
    async (contentId) => validGrant(contentId),
    { limit: 2, maxBytes: 1024, now: step },
  );
  assert.equal(res.ok, true);
  if (!res.ok) return;

  assert.equal(res.value.export.objects.length, 2);
  assert.equal(res.value.export.sizeBytes, b1.length + b2.length);
  assert.equal(res.value.metrics.objectCount, 2);
  assert.equal(res.value.metrics.totalBytes, b1.length + b2.length);
  assert.equal(res.value.metrics.replicaReads, 1);
  assert.ok(res.value.metrics.totalMs >= res.value.metrics.listMs);
});
