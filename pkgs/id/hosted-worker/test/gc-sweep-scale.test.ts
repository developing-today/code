import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { ReferenceStore, type Partition } from "../src/references.ts";
import { ReferenceIndex } from "../src/reference-index.ts";
import { DEFAULT_GRACE_MS, GcSweeper, type GcObjectPlane } from "../src/gc-sweep.ts";
import type { DeleteFence } from "../src/object-plane.ts";
import { FailClosed } from "../src/routing.ts";

const WRITER = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const C1 = "11".repeat(32);
const C2 = "22".repeat(32);
const C3 = "33".repeat(32);
const T0 = "2026-11-25T00:00:00.000Z";
const at = (ms: number) => new Date(Date.parse(T0) + ms).toISOString();
const US_PRIVATE: Partition = { jurisdiction: "us", tier: "tenant-private" };

function makeDbSql() {
  const db = new DatabaseSync(":memory:");
  return {
    db,
    sql: {
      exec(query: string, ...params: unknown[]) {
        const stmt = db.prepare(query);
        if (/^\s*select/i.test(query)) {
          const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
          return { toArray: () => rows };
        }
        stmt.run(...(params as never[]));
        return { toArray: () => [] };
      },
    },
  };
}

function makeAdapter(): GcObjectPlane & { deleted: string[] } {
  const deleted: string[] = [];
  return {
    partition: US_PRIVATE,
    deleted,
    async deleteReplica(contentId: string, _fence: DeleteFence) {
      deleted.push(contentId);
      return { deleted: true };
    },
  };
}

test("GcSweeper creates grace-deadline index and reports candidateCounts / dueCandidateCount", async () => {
  const gcDb = makeDbSql();
  const idxDb = makeDbSql();
  const refDb1 = makeDbSql();
  const refDb2 = makeDbSql();

  const store1 = new ReferenceStore(refDb1.sql, { dbId: "db-b", partition: US_PRIVATE });
  const store2 = new ReferenceStore(refDb2.sql, { dbId: "db-a", partition: US_PRIVATE });
  const index = new ReferenceIndex(idxDb.sql, { partition: US_PRIVATE });
  const adapter = makeAdapter();
  const graceMs = DEFAULT_GRACE_MS[US_PRIVATE.tier];
  const sweeper = new GcSweeper(gcDb.sql, {
    partition: US_PRIVATE,
    locator: "r2/us-private",
    index,
    adapter,
    policy: { graceMs, soleReferencerErasure: false },
  });
  store1.ensureSchema();
  store2.ensureSchema();
  index.ensureSchema();
  sweeper.ensureSchema();

  // Verify grace-deadline index exists.
  const idxRows = gcDb.db
    .prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'idx_gc_candidate_state_grace'")
    .all() as { name: string }[];
  assert.equal(idxRows.length, 1);

  // Stage three unreferenced replicas in the derived index and mark them.
  for (const cid of [C1, C2, C3]) {
    index.notePublished(cid, "r2/us-private", { now: T0 });
    const { row } = store1.createReference({ contentId: cid, refClass: "standard", createdBy: WRITER, now: T0 });
    store1.removeReference(row.reference_id, { actor: WRITER, now: at(1000) });
  }
  index.consume(store1, { now: at(1000) });
  const mark = sweeper.mark({ now: at(2000) });
  assert.equal(mark.marked.length, 3);

  assert.deepEqual(sweeper.candidateCounts(), {
    candidate: 3,
    live: 0,
    fenced: 0,
    deleted: 0,
  });
  assert.equal(sweeper.dueCandidateCount({ now: at(2000 + graceMs - 1) }), 0);
  assert.equal(sweeper.dueCandidateCount({ now: at(2000 + graceMs) }), 3);
  assert.throws(() => sweeper.dueCandidateCount({ now: "not-a-date" }), FailClosed);

  // Rescue C3 before sweep; sweep deletes C1 and C2 with sorted dbs_reverified.
  store2.createReference({ contentId: C3, refClass: "standard", createdBy: WRITER, now: at(3000) });
  const sweep = await sweeper.sweep([store1, store2], { now: at(2000 + graceMs) });
  assert.deepEqual(sweep.rescued, [C3]);
  assert.equal(sweep.deleted.length, 2);
  assert.deepEqual(sweeper.candidateCounts(), {
    candidate: 0,
    live: 1,
    fenced: 0,
    deleted: 2,
  });
  assert.equal(sweeper.dueCandidateCount({ now: at(2000 + graceMs) }), 0);

  const audits = sweeper.auditLog();
  assert.equal(audits.length, 2);
  for (const a of audits) {
    assert.deepEqual(a.dbsReverified, ["db-a", "db-b"]);
  }
});

test("GcSweeper.mark uses a single batched gc_candidate SELECT regardless of unreferenced count", () => {
  const gcDb = makeDbSql();
  const idxDb = makeDbSql();
  const refDb = makeDbSql();

  let candidateSelects = 0;
  const countingSql = {
    exec(query: string, ...params: unknown[]) {
      if (/^\s*select\b/i.test(query) && /\bgc_candidate\b/i.test(query)) {
        candidateSelects++;
      }
      return gcDb.sql.exec(query, ...params);
    },
  };

  const store = new ReferenceStore(refDb.sql, { dbId: "db-a", partition: US_PRIVATE });
  const index = new ReferenceIndex(idxDb.sql, { partition: US_PRIVATE });
  const adapter = makeAdapter();
  const sweeper = new GcSweeper(countingSql, {
    partition: US_PRIVATE,
    locator: "r2/us-private",
    index,
    adapter,
  });
  store.ensureSchema();
  index.ensureSchema();
  sweeper.ensureSchema();

  for (let i = 0; i < 25; i++) {
    const cid = i.toString(16).padStart(2, "0").repeat(32);
    index.notePublished(cid, "r2/us-private", { now: T0 });
    const { row } = store.createReference({ contentId: cid, refClass: "standard", createdBy: WRITER, now: T0 });
    store.removeReference(row.reference_id, { actor: WRITER, now: at(1000) });
  }
  index.consume(store, { now: at(1000) });

  candidateSelects = 0;
  const first = sweeper.mark({ now: at(2000) });
  assert.equal(first.marked.length, 25);
  assert.equal(candidateSelects, 1, "first mark pass should issue exactly one gc_candidate SELECT");

  candidateSelects = 0;
  const second = sweeper.mark({ now: at(3000) });
  assert.equal(second.marked.length, 0);
  assert.equal(candidateSelects, 1, "repeat mark pass should issue exactly one gc_candidate SELECT");
});
