// Lane C (0043z) scale and hardening tests for src/references.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { ReferenceStore, checkAccess, parseContentId, type Partition } from "../src/references.ts";
import { FailClosed } from "../src/routing.ts";

const WRITER_A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const WRITER_B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const T0 = "2026-12-25T00:00:00.000Z";
const T1 = "2026-12-25T00:05:00.000Z";

function makeStore(dbId: string, partition: Partition, isPublicDb = false): ReferenceStore {
  const db = new DatabaseSync(":memory:");
  let n = 0;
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
      newId: () => (++n).toString(16).padStart(32, "0"),
    },
  );
  store.ensureSchema();
  return store;
}

function contentId(index: number): string {
  return index.toString(16).padStart(64, "0");
}

test("handles 250 reference creates, idempotent replays, tombstones, and paginated outbox sweeps", () => {
  const partition: Partition = { jurisdiction: "us", tier: "tenant-private" };
  const store = makeStore("db-us-scale", partition);

  const createdIds: string[] = [];
  for (let i = 1; i <= 250; i += 1) {
    const cid = contentId(i);
    assert.equal(parseContentId(cid), cid);
    // Content ids are canonical lowercase hex: an uppercase spelling is
    // refused, not folded (references.ts parseContentId).
    if (cid !== cid.toUpperCase()) {
      assert.throws(
        () => parseContentId(cid.toUpperCase()),
        (err: unknown) => err instanceof FailClosed && err.code === "invalid_content_id",
      );
    }
    const first = store.createReference({ contentId: cid, refClass: "standard", createdBy: WRITER_A, now: T0 });
    assert.equal(first.created, true);
    createdIds.push(first.row.reference_id);

    // Idempotent duplicate emits no second outbox event
    const replay = store.createReference({ contentId: cid, refClass: "standard", createdBy: WRITER_A, now: T0 });
    assert.equal(replay.created, false);
    assert.equal(replay.row.reference_id, first.row.reference_id);
  }

  assert.equal(store.liveReferences().length, 250);

  // Tombstone the first 100 references; second removal is a no-op returning false
  for (let i = 0; i < 100; i += 1) {
    assert.equal(store.removeReference(createdIds[i], { actor: WRITER_A, now: T1 }), true);
    assert.equal(store.removeReference(createdIds[i], { actor: WRITER_A, now: T1 }), false);
  }
  assert.equal(store.liveReferences().length, 150);

  // Drain all 350 outbox events (250 created + 100 removed) in pages of 37
  let cursor = 0;
  let seenCreated = 0;
  let seenRemoved = 0;
  while (true) {
    const page = store.outboxAfter(cursor, 37);
    if (page.length === 0) break;
    for (const ev of page) {
      assert.ok(ev.seq > cursor);
      cursor = ev.seq;
      if (ev.event_type === "reference.created") seenCreated += 1;
      else if (ev.event_type === "reference.removed") seenRemoved += 1;
    }
  }
  assert.equal(seenCreated, 250);
  assert.equal(seenRemoved, 100);
});

test("enforces partition isolation, restricted-class rules, staging refusal, and public publication access", () => {
  const usPrivate: Partition = { jurisdiction: "us", tier: "tenant-private" };
  const euPrivate: Partition = { jurisdiction: "eu", tier: "tenant-private" };
  const usRestricted: Partition = { jurisdiction: "us", tier: "tenant-restricted" };
  const usPublic: Partition = { jurisdiction: "us", tier: "public" };
  const usStaging: Partition = { jurisdiction: "us", tier: "staging" };

  const cid = contentId(999);
  const stagingStore = makeStore("db-staging", usStaging);
  assert.throws(
    () => stagingStore.createReference({ contentId: cid, refClass: "standard", createdBy: WRITER_A, now: T0 }),
    (err: unknown) => err instanceof FailClosed && err.code === "staging_not_referenceable",
  );

  const privateStore = makeStore("db-us-priv", usPrivate);
  privateStore.createReference({ contentId: cid, refClass: "standard", createdBy: WRITER_A, now: T0 });

  // Cross-jurisdiction read fails closed
  const crossRegion = checkAccess({ contentId: cid, partition: euPrivate, authorizedDbs: [privateStore] });
  assert.equal(crossRegion.allowed, false);

  // Owner mismatch fails closed; matching owner succeeds
  const wrongOwner = checkAccess({
    contentId: cid,
    partition: usPrivate,
    authorizedDbs: [privateStore],
    owner: WRITER_B,
  });
  assert.equal(wrongOwner.allowed, false);
  const rightOwner = checkAccess({
    contentId: cid,
    partition: usPrivate,
    authorizedDbs: [privateStore],
    owner: WRITER_A,
  });
  assert.equal(rightOwner.allowed, true);
  assert.equal(rightOwner.via, "reference");

  // Restricted tier requires restricted class minted by authorized writer
  const restrictedStore = makeStore("db-us-rest", usRestricted);
  restrictedStore.createReference({ contentId: cid, refClass: "standard", createdBy: WRITER_A, now: T0 });
  assert.equal(
    checkAccess({ contentId: cid, partition: usRestricted, authorizedDbs: [restrictedStore] }).allowed,
    false,
  );
  restrictedStore.createReference({
    contentId: cid,
    refClass: "restricted",
    createdBy: WRITER_A,
    canMintRestricted: true,
    now: T0,
  });
  assert.equal(
    checkAccess({ contentId: cid, partition: usRestricted, authorizedDbs: [restrictedStore] }).allowed,
    true,
  );

  // Public tier grants via publication reference in publicDb
  const publicStore = makeStore("db-us-pub", usPublic, true);
  publicStore.createReference({ contentId: cid, refClass: "publication", createdBy: WRITER_A, now: T0 });
  const pubAccess = checkAccess({
    contentId: cid,
    partition: usPublic,
    authorizedDbs: [],
    publicDb: publicStore,
  });
  assert.equal(pubAccess.allowed, true);
  assert.equal(pubAccess.via, "publication");
});
