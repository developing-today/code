// Lane C (1027z) scale and hardening tests for src/references.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import {
  REFERENCE_CLASSES,
  SENSITIVITY_TIERS,
  ReferenceStore,
  checkAccess,
  parseContentId,
  type Partition,
} from "../src/references.ts";
import { FailClosed } from "../src/routing.ts";

const WRITER_A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const WRITER_B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const T0 = "2026-12-26T10:00:00.000Z";
const T1 = "2026-12-26T10:15:00.000Z";

function makeStore(dbId: string, partition: Partition, isPublicDb = false): ReferenceStore {
  const db = new DatabaseSync(":memory:");
  let seq = 0;
  const store = new ReferenceStore(
    {
      exec(query: string, ...params: unknown[]) {
        const stmt = db.prepare(query);
        if (/^\s*select/i.test(query)) {
          return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
        }
        stmt.run(...(params as never[]));
        return { toArray: () => [] };
      },
    },
    {
      dbId,
      partition,
      isPublicDb,
      newId: () => (++seq).toString(16).padStart(32, "0"),
    },
  );
  store.ensureSchema();
  return store;
}

function cid(index: number): string {
  return index.toString(16).padStart(64, "0");
}

test("enforces partition isolation and restricted-class requirements across 120 tenant references", () => {
  assert.ok(SENSITIVITY_TIERS.includes("tenant-restricted"));
  assert.ok(REFERENCE_CLASSES.includes("restricted"));

  const restrictedUs: Partition = { jurisdiction: "us", tier: "tenant-restricted" };
  const restrictedEu: Partition = { jurisdiction: "eu", tier: "tenant-restricted" };
  const storeUs = makeStore("tenant-us-restricted", restrictedUs);

  for (let i = 1; i <= 120; i += 1) {
    const contentId = parseContentId(cid(i));
    const refClass = i % 2 === 0 ? "restricted" : "standard";
    const createdBy = i % 3 === 0 ? WRITER_B : WRITER_A;
    if (refClass === "restricted") {
      assert.throws(
        () => storeUs.createReference({ contentId, refClass, createdBy, now: T0 }),
        (err: unknown) =>
          err instanceof FailClosed && err.status === 403 && err.code === "restricted_class_not_authorized",
      );
      assert.equal(checkAccess({ contentId, partition: restrictedUs, authorizedDbs: [storeUs] }).allowed, false);
    }
    const { row, created } = storeUs.createReference({
      contentId,
      refClass,
      createdBy,
      canMintRestricted: refClass === "restricted",
      now: T0,
    });
    assert.equal(created, true);

    const decisionUs = checkAccess({
      contentId,
      partition: restrictedUs,
      authorizedDbs: [storeUs],
    });
    assert.equal(decisionUs.allowed, refClass === "restricted");
    if (refClass === "restricted") {
      assert.equal(decisionUs.via, "reference");
      assert.equal(decisionUs.referenceId, row.reference_id);
    }

    // Cross-jurisdiction check must always deny even with a live restricted row.
    const decisionEu = checkAccess({
      contentId,
      partition: restrictedEu,
      authorizedDbs: [storeUs],
    });
    assert.equal(decisionEu.allowed, false);
  }

  assert.equal(storeUs.liveReferences().length, 120);
  assert.equal(storeUs.outboxAfter(0, 500).length, 120);
});

test("public publication fallback grants read only when live in public DB and revokes on tombstone", () => {
  const pubPartition: Partition = { jurisdiction: "us", tier: "public" };
  const privPartition: Partition = { jurisdiction: "us", tier: "tenant-private" };
  const publicDb = makeStore("public-us", pubPartition, true);
  const tenantDb = makeStore("tenant-us", privPartition, false);

  const ids: string[] = [];
  for (let i = 1; i <= 60; i += 1) {
    const contentId = cid(1000 + i);
    const res = publicDb.createReference({
      contentId,
      refClass: "publication",
      createdBy: WRITER_A,
      now: T0,
    });
    assert.equal(res.created, true);
    ids.push(res.row.reference_id);

    const granted = checkAccess({
      contentId,
      partition: pubPartition,
      authorizedDbs: [tenantDb],
      publicDb,
    });
    assert.equal(granted.allowed, true);
    assert.equal(granted.via, "publication");
  }

  // Tombstone half of the publications and verify immediate denial + outbox events.
  for (let i = 0; i < 30; i += 1) {
    assert.equal(publicDb.removeReference(ids[i]!, { actor: WRITER_A, now: T1 }), true);
    assert.equal(publicDb.removeReference(ids[i]!, { actor: WRITER_A, now: T1 }), false);
    const denied = checkAccess({
      contentId: cid(1001 + i),
      partition: pubPartition,
      authorizedDbs: [tenantDb],
      publicDb,
    });
    assert.equal(denied.allowed, false);
  }

  assert.equal(publicDb.liveReferences().length, 30);
  assert.equal(publicDb.outboxAfter(0, 500).length, 90);
  assert.throws(
    () => parseContentId("not-hex"),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_content_id",
  );
});
