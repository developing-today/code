import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  MAX_EXPORT_BYTES,
  exportAttachmentPage,
  exportAttachmentPageWithMetrics,
} from "../src/attachment-export.ts";
import { sha256Hex, type ObjectReadCapability, type Partition } from "../src/object-plane.ts";
import { FailClosed } from "../src/routing.ts";

const PARTITION: Partition = { jurisdiction: "US", tier: "tenant-private" };

function makeSource(ids: string[]) {
  return {
    partition: PARTITION,
    backend: "turso" as const,
    db: {
      async execute(_stmt: { sql: string; args: (string | number)[] }) {
        return { rows: [...ids].sort().map((content_id) => ({ content_id })) };
      },
    },
  };
}

function makeGrant(contentId: string, overrides: Partial<ObjectReadCapability> = {}): ObjectReadCapability {
  return {
    contentId,
    jurisdiction: PARTITION.jurisdiction,
    sensitivityTier: PARTITION.tier,
    operation: "read",
    ...overrides,
  } as ObjectReadCapability;
}

describe("attachment-export scale, metrics, and refusal invariants (1453z)", () => {
  it("rejects invalid maxBytes bounds before querying the source", async () => {
    const source = makeSource([]);
    const plane = {
      partition: PARTITION,
      async readBounded() {
        throw new Error("should not be called");
      },
    };
    for (const bad of [0, -1, 1.5, MAX_EXPORT_BYTES + 1]) {
      const res = await exportAttachmentPageWithMetrics(source, plane, async () => null, { maxBytes: bad });
      assert.equal(res.ok, false);
      assert.equal(res.refusal.kind, "verification");
    }
  });

  it("accounts for phase timings, totalBytes, and replicaReads across mixed replicas", async () => {
    const payloads = [
      new TextEncoder().encode("alpha-payload-001"),
      new TextEncoder().encode("beta-payload-002"),
      new TextEncoder().encode("gamma-payload-003"),
    ];
    const ids = await Promise.all(payloads.map((p) => sha256Hex(p)));
    const byId = new Map(ids.map((id, i) => [id, { bytes: payloads[i], replica: i }]));
    let tick = 1000;
    const now = () => {
      tick += 5;
      return tick;
    };

    const plane = {
      partition: PARTITION,
      async readBounded(contentId: string, _cap: ObjectReadCapability, _maxBytes: number) {
        const entry = byId.get(contentId)!;
        return {
          bytes: entry.bytes,
          head: { contentId, sizeBytes: entry.bytes.length, servedFromReplica: entry.replica },
        };
      },
    };

    const res = await exportAttachmentPageWithMetrics(
      makeSource(ids),
      plane,
      async (id) => makeGrant(id),
      { limit: 10, now },
    );
    assert.equal(res.ok, true);
    if (res.ok) {
      assert.equal(res.value.metrics.objectCount, 3);
      assert.equal(
        res.value.metrics.totalBytes,
        payloads.reduce((sum, p) => sum + p.length, 0),
      );
      // replica indices 1 and 2 count as replicaReads; 0 is primary.
      assert.equal(res.value.metrics.replicaReads, 2);
      assert.ok(res.value.metrics.totalMs >= res.value.metrics.listMs);
      assert.deepEqual(res.value.export.objects.map((o) => o.contentId), [...ids].sort());
    }

    const plain = await exportAttachmentPage(makeSource(ids), plane, async (id) => makeGrant(id), { limit: 10 });
    assert.equal(plain.ok, true);
    if (plain.ok) {
      assert.equal(plain.value.objects.length, 3);
    }
  });

  it("returns denied on missing or mismatched capability grants", async () => {
    const bytes = new TextEncoder().encode("secret-object");
    const id = await sha256Hex(bytes);
    const plane = {
      partition: PARTITION,
      async readBounded() {
        return { bytes, head: { contentId: id, sizeBytes: bytes.length, servedFromReplica: 0 } };
      },
    };

    const deniedNull = await exportAttachmentPage(makeSource([id]), plane, async () => null);
    assert.deepEqual(deniedNull, { ok: false, refusal: { kind: "attachment", reason: "denied" } });

    const deniedRange = await exportAttachmentPage(
      makeSource([id]),
      plane,
      async (cid) => makeGrant(cid, { rangeStart: 0 }),
    );
    assert.deepEqual(deniedRange, { ok: false, refusal: { kind: "attachment", reason: "denied" } });
  });

  it("returns no_verified_copy on digest tamper and maps FailClosed codes cleanly", async () => {
    const bytes = new TextEncoder().encode("expected-content");
    const id = await sha256Hex(bytes);
    const tampered = new TextEncoder().encode("tampered-content");

    const tamperRes = await exportAttachmentPage(
      makeSource([id]),
      {
        partition: PARTITION,
        async readBounded() {
          return { bytes: tampered, head: { contentId: id, sizeBytes: tampered.length, servedFromReplica: 0 } };
        },
      },
      async (cid) => makeGrant(cid),
    );
    assert.deepEqual(tamperRes, { ok: false, refusal: { kind: "attachment", reason: "no_verified_copy" } });

    const tooLargeRes = await exportAttachmentPage(
      makeSource([id]),
      {
        partition: PARTITION,
        async readBounded() {
          throw new FailClosed(413, "object_too_large", "exceeds budget");
        },
      },
      async (cid) => makeGrant(cid),
    );
    assert.deepEqual(tooLargeRes, { ok: false, refusal: { kind: "attachment", reason: "byte_limit" } });

    const forbiddenRes = await exportAttachmentPage(
      makeSource([id]),
      {
        partition: PARTITION,
        async readBounded() {
          throw new FailClosed(403, "forbidden", "revoked");
        },
      },
      async (cid) => makeGrant(cid),
    );
    assert.deepEqual(forbiddenRes, { ok: false, refusal: { kind: "attachment", reason: "denied" } });
  });
});
