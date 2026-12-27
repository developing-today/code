// Scale, budget boundary, grant validation, observability metrics, and error
// mapping tests for attachment-export (Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import type { AttachmentSource } from "../src/attachment-availability.ts";
import {
  MAX_EXPORT_BYTES,
  exportAttachmentPage,
  exportAttachmentPageWithMetrics,
} from "../src/attachment-export.ts";
import {
  sha256Hex,
  type ObjectReadCapability,
  type Partition,
  type ReadResult,
} from "../src/object-plane.ts";
import { FailClosed } from "../src/routing.ts";

const PARTITION: Partition = { jurisdiction: "us", tier: "tenant-private" };

function mockSource(ids: readonly string[]): AttachmentSource {
  return {
    backend: "turso",
    partition: PARTITION,
    db: {
      execute: async () => ({ rows: ids.map((content_id) => ({ content_id })) }),
    },
  };
}

function makeGrant(
  contentId: string,
  overrides: Partial<ObjectReadCapability> = {},
): ObjectReadCapability {
  return {
    contentId,
    jurisdiction: PARTITION.jurisdiction,
    sensitivityTier: PARTITION.tier,
    operation: "read",
    expiresAt: "2027-01-01T00:00:00Z",
    mac: "0".repeat(64),
    ...overrides,
  };
}

test("exportAttachmentPageWithMetrics rejects malformed maxBytes boundaries before listing", async () => {
  let listCalls = 0;
  const source: AttachmentSource = {
    backend: "turso",
    partition: PARTITION,
    db: {
      execute: async () => {
        listCalls++;
        return { rows: [] };
      },
    },
  };
  const plane = {
    partition: PARTITION,
    async readBounded(): Promise<ReadResult> {
      throw new Error("should not read on invalid maxBytes");
    },
  };

  for (const bad of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, MAX_EXPORT_BYTES + 1]) {
    const res = await exportAttachmentPageWithMetrics(
      source,
      plane,
      async () => null,
      { maxBytes: bad },
    );
    assert.equal(res.ok, false);
    assert.equal(res.refusal.kind, "verification");
    assert.equal(res.refusal.reason, "malformed");
  }
  assert.equal(listCalls, 0);

  const okMax = await exportAttachmentPageWithMetrics(
    source,
    plane,
    async () => null,
    { maxBytes: MAX_EXPORT_BYTES },
  );
  assert.equal(okMax.ok, true);
  assert.equal(okMax.value.export.objects.length, 0);
  assert.equal(okMax.value.export.sizeBytes, 0);
  assert.equal(listCalls, 1);
});

test("exportAttachmentPageWithMetrics fails closed on mismatched or range-scoped grants", async () => {
  const payload = new Uint8Array([10, 20, 30, 40]);
  const id = await sha256Hex(payload);
  let reads = 0;
  const plane = {
    partition: PARTITION,
    async readBounded(): Promise<ReadResult> {
      reads++;
      return { bytes: payload, head: { contentId: id, sizeBytes: payload.length, servedFromReplica: 0 } };
    },
  };

  const badGrants: (ObjectReadCapability | null)[] = [
    null,
    makeGrant("f".repeat(64)),
    makeGrant(id, { jurisdiction: "eu" }),
    makeGrant(id, { sensitivityTier: "public" }),
    makeGrant(id, { operation: "write" as unknown as "read" }),
    makeGrant(id, { rangeStart: 0 }),
    makeGrant(id, { rangeEnd: 4 }),
  ];

  for (const grant of badGrants) {
    const res = await exportAttachmentPageWithMetrics(
      mockSource([id]),
      plane,
      async () => grant,
    );
    assert.equal(res.ok, false);
    assert.deepEqual(res.refusal, { kind: "attachment", reason: "denied" });
  }
  assert.equal(reads, 0);
});

test("exportAttachmentPageWithMetrics detects digest/head tampering and tracks deterministic phase metrics", async () => {
  const payloads = [
    new Uint8Array([1, 2, 3]),
    new Uint8Array([4, 5, 6, 7]),
    new Uint8Array([8, 9, 10, 11, 12]),
  ];
  const entries = await Promise.all(
    payloads.map(async (bytes, i) => ({
      id: await sha256Hex(bytes),
      bytes,
      replica: i === 0 ? 0 : i,
    })),
  );
  entries.sort((a, b) => a.id.localeCompare(b.id));
  const byId = new Map(entries.map((e) => [e.id, e]));

  let tick = 1000;
  const now = () => {
    tick += 5;
    return tick;
  };

  const res = await exportAttachmentPageWithMetrics(
    mockSource(entries.map((e) => e.id)),
    {
      partition: PARTITION,
      async readBounded(contentId): Promise<ReadResult> {
        const entry = byId.get(contentId)!;
        return {
          bytes: entry.bytes,
          head: { contentId, sizeBytes: entry.bytes.length, servedFromReplica: entry.replica },
        };
      },
    },
    async (contentId) => makeGrant(contentId),
    { now },
  );

  assert.equal(res.ok, true);
  assert.equal(res.value.export.objects.length, 3);
  assert.equal(res.value.export.sizeBytes, 12);
  assert.deepEqual(res.value.export.partition, PARTITION);
  assert.equal(res.value.metrics.objectCount, 3);
  assert.equal(res.value.metrics.totalBytes, 12);
  assert.equal(res.value.metrics.replicaReads, 2);
  assert.ok(res.value.metrics.listMs >= 0);
  assert.ok(res.value.metrics.authorizeMs >= 0);
  assert.ok(res.value.metrics.readMs >= 0);
  assert.ok(res.value.metrics.verifyMs >= 0);
  assert.ok(res.value.metrics.totalMs >= res.value.metrics.listMs);

  const first = entries[0]!;
  const tamperedCases: ReadResult[] = [
    {
      bytes: new Uint8Array([99, 99, 99]),
      head: { contentId: first.id, sizeBytes: 3, servedFromReplica: 0 },
    },
    {
      bytes: first.bytes,
      head: { contentId: "0".repeat(64), sizeBytes: first.bytes.length, servedFromReplica: 0 },
    },
    {
      bytes: first.bytes,
      head: { contentId: first.id, sizeBytes: first.bytes.length + 1, servedFromReplica: 0 },
    },
    {
      bytes: first.bytes,
      head: { contentId: first.id, sizeBytes: first.bytes.length, servedFromReplica: -1 },
    },
  ];

  for (const tampered of tamperedCases) {
    const failed = await exportAttachmentPage(
      mockSource([first.id]),
      {
        partition: PARTITION,
        async readBounded(): Promise<ReadResult> {
          return tampered;
        },
      },
      async (contentId) => makeGrant(contentId),
    );
    assert.equal(failed.ok, false);
    assert.deepEqual(failed.refusal, { kind: "attachment", reason: "no_verified_copy" });
  }
});

test("exportAttachmentPage maps FailClosed and unexpected reader failures consistently", async () => {
  const payload = new Uint8Array([42]);
  const id = await sha256Hex(payload);

  const cases: { err: unknown; expectedKind: string; expectedReason: string }[] = [
    { err: new FailClosed(413, "object_too_large", "too big"), expectedKind: "attachment", expectedReason: "byte_limit" },
    { err: new FailClosed(404, "object_not_found", "missing"), expectedKind: "attachment", expectedReason: "no_verified_copy" },
    { err: new FailClosed(401, "expired", "expired"), expectedKind: "attachment", expectedReason: "denied" },
    { err: new FailClosed(403, "forbidden", "forbidden"), expectedKind: "attachment", expectedReason: "denied" },
    { err: new Error("socket reset"), expectedKind: "unavailable", expectedReason: "store_unreachable" },
  ];

  for (const c of cases) {
    const res = await exportAttachmentPage(
      mockSource([id]),
      {
        partition: PARTITION,
        async readBounded(): Promise<ReadResult> {
          throw c.err;
        },
      },
      async (contentId) => makeGrant(contentId),
    );
    assert.equal(res.ok, false);
    assert.equal(res.refusal.kind, c.expectedKind);
    assert.equal(res.refusal.reason, c.expectedReason);
  }
});
