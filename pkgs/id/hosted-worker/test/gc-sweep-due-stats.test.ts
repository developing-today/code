import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { GcSweeper, type GcObjectPlane } from "../src/gc-sweep.ts";
import type { Partition, ReferenceStore } from "../src/references.ts";
import type { ReferenceIndex } from "../src/reference-index.ts";

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

const PARTITION: Partition = { jurisdiction: "us", tier: "public" };
const CID_A = `content/raw-blake3-256.${"a".repeat(64)}`;
const CID_B = `content/raw-blake3-256.${"b".repeat(64)}`;
const CID_C = `content/raw-blake3-256.${"c".repeat(64)}`;

test("GcSweeper dueCandidates, sweepDue, and sweepStats use indexed due queries and respect limit", async () => {
  const sql = fakeSql();
  const unreferenced = [CID_A, CID_B];
  const deletedEvents: string[] = [];

  const index = {
    partition: PARTITION,
    unreferencedContent: () => unreferenced,
    lookup: () => ({ referencingDbs: [], locations: [{ state: "fresh" }] }),
    noteDeleted: (audit: { contentId: string }) => {
      deletedEvents.push(audit.contentId);
    },
  } as unknown as ReferenceIndex;

  const adapter: GcObjectPlane = {
    partition: PARTITION,
    async deleteReplica() {
      return { deleted: true };
    },
  };

  const sweeper = new GcSweeper(sql, {
    partition: PARTITION,
    index,
    adapter,
    locator: "r2/us-public",
    policy: { graceMs: 1000 },
  });
  sweeper.ensureSchema();

  // Epoch 1 marks A and B (due at T+1s).
  sweeper.mark({ now: "2026-12-24T00:00:00.000Z" });
  // Epoch 2 marks C later (due at T+11s).
  unreferenced.push(CID_C);
  sweeper.mark({ now: "2026-12-24T00:00:10.000Z" });

  const dueAt5s = sweeper.dueCandidates({ now: "2026-12-24T00:00:05.000Z" });
  assert.deepEqual(
    dueAt5s.map((c) => c.contentId),
    [CID_A, CID_B],
  );
  assert.equal(sweeper.dueCandidates({ now: "2026-12-24T00:00:05.000Z", limit: 1 }).length, 1);

  const store = {
    dbId: "db-1",
    partition: PARTITION,
    referencesFor: () => [],
  } as unknown as ReferenceStore;

  const res = await sweeper.sweepDue([store], { now: "2026-12-24T00:00:05.000Z", limit: 1 });
  assert.deepEqual(res.deleted, [CID_A]);
  assert.deepEqual(res.rescued, []);
  assert.deepEqual(res.waiting, []);
  assert.deepEqual(deletedEvents, [CID_A]);

  const stats = sweeper.sweepStats({ now: "2026-12-24T00:00:05.000Z" });
  assert.equal(stats.counts.deleted, 1);
  assert.equal(stats.counts.candidate, 2);
  assert.equal(stats.dueCount, 1);
  assert.equal(stats.totalAuditRows, 1);
  assert.equal(stats.totalErasureNotes, 0);
  assert.equal(stats.latestEpoch, "us/public/2");
});
