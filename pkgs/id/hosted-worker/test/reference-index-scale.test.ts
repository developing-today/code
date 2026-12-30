// Scale, batch prefetch, pagination, lookupBatch, and stats tests for ReferenceIndex (#12805, #9078, #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { ReferenceStore, type Partition } from "../src/references.ts";
import { ReferenceIndex } from "../src/reference-index.ts";
import { FailClosed } from "../src/routing.ts";

const WRITER = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const T0 = "2026-12-23T00:00:00.000Z";
const T1 = "2026-12-23T00:05:00.000Z";
const US_PRIVATE: Partition = { jurisdiction: "us", tier: "tenant-private" };

function contentId(n: number): string {
  return n.toString(16).padStart(64, "0");
}

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  let selects = 0;
  return {
    db,
    resetSelects() {
      selects = 0;
    },
    getSelects() {
      return selects;
    },
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        selects++;
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function makeStore(dbId: string) {
  let n = 0;
  const sql = fakeSql();
  const store = new ReferenceStore(sql, {
    dbId,
    partition: US_PRIVATE,
    newId: () => `${dbId.slice(0, 4)}${(++n).toString(16).padStart(28, "0")}`,
  });
  store.ensureSchema();
  return store;
}

test("consume prefetches source_seq per batch to avoid per-event SELECT queries", () => {
  const store = makeStore("tenant-a");
  const ixSql = fakeSql();
  const index = new ReferenceIndex(ixSql, { partition: US_PRIVATE });
  index.ensureSchema();

  for (let i = 1; i <= 12; i++) {
    store.createReference({ contentId: contentId(i), refClass: "standard", createdBy: WRITER, now: T0 });
  }
  ixSql.resetSelects();
  const first = index.consume(store, { batch: 50, now: T1 });
  assert.equal(first.applied, 12);
  // 1 cursor SELECT + 1 batch prefetch SELECT (instead of 1 + 12)
  assert.equal(ixSql.getSelects(), 2);

  // Rewind cursor and replay: all 12 events should be skipped using only 2 SELECTs.
  ixSql.exec("UPDATE reference_index_cursor SET last_seq = 0 WHERE db_id = ?", "tenant-a");
  ixSql.resetSelects();
  const replay = index.consume(store, { batch: 50, now: T1 });
  assert.equal(replay.applied, 0);
  assert.equal(replay.replayed, 12);
  assert.equal(ixSql.getSelects(), 2);
});

test("unreferencedContentPage, lookupBatch, and stats support bounded GC sweeps and observability", () => {
  const store = makeStore("tenant-a");
  const ixSql = fakeSql();
  const index = new ReferenceIndex(ixSql, { partition: US_PRIVATE });
  index.ensureSchema();

  const ids = [1, 2, 3, 4, 5].map(contentId);
  const refs = ids.map(
    (id) => store.createReference({ contentId: id, refClass: "standard", createdBy: WRITER, now: T0 }).row,
  );
  index.consume(store, { now: T0 });
  for (const id of ids) index.notePublished(id, `r2/us/${id}`, { now: T0 });
  // Remove 4 of 5 references so 4 become unreferenced candidates
  for (let i = 0; i < 4; i++) store.removeReference(refs[i].reference_id, { actor: WRITER, now: T1 });
  index.consume(store, { now: T1 });

  const collected: string[] = [];
  let cursor: string | undefined;
  let pages = 0;
  for (;;) {
    const page = index.unreferencedContentPage({ afterContentId: cursor, limit: 2 });
    pages++;
    collected.push(...page.contentIds);
    if (!page.hasMore) {
      assert.equal(page.nextAfterContentId, null);
      break;
    }
    cursor = page.nextAfterContentId ?? undefined;
  }
  assert.equal(pages, 2);
  assert.deepEqual(collected, ids.slice(0, 4));
  assert.throws(
    () => index.unreferencedContentPage({ limit: 0 }),
    (e: unknown) => e instanceof FailClosed && e.code === "invalid_batch",
  );

  const batch = index.lookupBatch([ids[0], ids[4], ids[4]]);
  assert.equal(batch.size, 2);
  assert.deepEqual(batch.get(ids[0])?.referencingDbs, []);
  assert.deepEqual(batch.get(ids[4])?.referencingDbs, ["tenant-a"]);
  assert.equal(batch.get(ids[4])?.locations.length, 1);

  assert.deepEqual(index.stats(), {
    totalEntries: 5,
    liveEntries: 1,
    freshLocations: 5,
    deletedLocations: 0,
    trackedDbs: 1,
    latestDriftRatio: null,
  });
});
