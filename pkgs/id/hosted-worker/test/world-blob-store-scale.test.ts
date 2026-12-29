// Scale, deduplication, bounded GC, and observability tests for WorldBlobStore.
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { FailClosed, type R2BucketLike } from "../src/routing.ts";
import { WorldBlobStore, type WorldBlobActor } from "../src/world-blob-store.ts";

const WRITER_A: WorldBlobActor = { bindingId: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" };
const WRITER_B: WorldBlobActor = { bindingId: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" };
const T0 = "2026-01-01T00:00:00.000Z";
const T_AFTER_GRACE = "2026-01-03T00:00:00.000Z";

class PagedBucket implements R2BucketLike {
  objects = new Map<string, Uint8Array>();
  calls: string[] = [];
  pageSize: number;

  constructor(pageSize = 100) {
    this.pageSize = pageSize;
  }

  async head(key: string) {
    this.calls.push(`head:${key}`);
    const value = this.objects.get(key);
    return value ? { size: value.length } : null;
  }

  async get(key: string) {
    this.calls.push(`get:${key}`);
    const value = this.objects.get(key);
    return value ? { size: value.length, body: new Blob([value]).stream() } : null;
  }

  async put(key: string, value: ArrayBuffer | Uint8Array) {
    this.calls.push(`put:${key}`);
    this.objects.set(key, new Uint8Array(value instanceof ArrayBuffer ? value : value.slice()));
  }

  async delete(key: string) {
    this.calls.push(`delete:${key}`);
    this.objects.delete(key);
  }

  async list({ prefix, cursor }: { prefix: string; cursor?: string }) {
    this.calls.push(`list:${prefix}:${cursor ?? "0"}`);
    const all = [...this.objects.keys()].filter((key) => key.startsWith(prefix)).sort();
    const start = cursor ? Number(cursor) : 0;
    const slice = all.slice(start, start + this.pageSize);
    const next = start + slice.length;
    const truncated = next < all.length;
    return {
      objects: slice.map((key) => ({ key })),
      truncated,
      ...(truncated ? { cursor: String(next) } : {}),
    };
  }
}

function fakeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    db,
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        const rows = stmt.all(...(params as never[])) as Record<string, unknown>[];
        return { toArray: () => rows };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] as Record<string, unknown>[] };
    },
  };
}

function makeStore(bucket: PagedBucket) {
  const sql = fakeSql();
  const store = new WorldBlobStore({
    sql,
    world: { jurisdiction: "us", name: "scale-world" },
    env: { WORLD_BLOBS_US: bucket },
    authorize: async () => true,
  });
  return { db: sql.db, store };
}

test("cross-writer put in the same world skips redundant R2 PUT when replica exists and self-heals when missing", async () => {
  const bucket = new PagedBucket();
  const { db, store } = makeStore(bucket);
  const bytes = new TextEncoder().encode("shared-world-asset");

  const first = await store.put(bytes, WRITER_A, { now: T0 });
  assert.equal(first.created, true);
  assert.equal(bucket.calls.filter((c) => c.startsWith("put:")).length, 1);

  // Second writer in the same world gets a new reference without re-uploading bytes to R2.
  const second = await store.put(bytes, WRITER_B, { now: T0 });
  assert.equal(second.created, true);
  assert.equal(second.contentId, first.contentId);
  assert.notEqual(second.referenceId, first.referenceId);
  assert.equal(bucket.calls.filter((c) => c.startsWith("put:")).length, 1);
  assert.equal(store.stats().crossWriterDedupHits, 1);

  // If the R2 object disappeared, a subsequent writer self-heals by uploading once.
  bucket.objects.delete(`worlds/us/scale-world/${first.contentId}`);
  const thirdActor: WorldBlobActor = { bindingId: "cccccccccccccccccccccccccccccccc" };
  const third = await store.put(bytes, thirdActor, { now: T0 });
  assert.equal(third.created, true);
  assert.equal(bucket.calls.filter((c) => c.startsWith("put:")).length, 2);
  assert.equal(store.stats().selfHeals, 1);
  assert.deepEqual(await store.read(first.contentId, WRITER_A), bytes);
  assert.equal(store.stats().reads, 1);
  db.close();
});

test("collectWithReport enforces maxDeletes and maxPages bounds and rejects invalid budgets", async () => {
  const bucket = new PagedBucket(2);
  const { db, store } = makeStore(bucket);

  for (let i = 0; i < 4; i++) {
    const res = await store.put(new TextEncoder().encode(`orphan-${i}`), WRITER_A, { now: T0 });
    await store.remove(res.referenceId, WRITER_A, { now: T0 });
  }
  assert.equal(store.stats().removals, 4);

  // Reject invalid budget parameters fail-closed.
  await assert.rejects(
    () => store.collectWithReport({ now: T_AFTER_GRACE, maxDeletes: -1 }),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_gc_budget",
  );
  await assert.rejects(
    () => store.collectWithReport({ now: T_AFTER_GRACE, maxPages: 0 }),
    (err: unknown) => err instanceof FailClosed && err.code === "invalid_gc_budget",
  );

  // Bounded delete sweep deletes at most 2 expired blobs and marks truncated.
  const firstPass = await store.collectWithReport({ now: T_AFTER_GRACE, maxDeletes: 2 });
  assert.equal(firstPass.deleted, 2);
  assert.equal(firstPass.truncated, true);
  assert.equal(firstPass.aborted, false);
  assert.equal(firstPass.pagesListed, 2);

  // Second pass deletes the remaining 2 cleanly with truncated === false.
  const secondPass = await store.collectWithReport({ now: T_AFTER_GRACE, maxDeletes: 5 });
  assert.equal(secondPass.deleted, 2);
  assert.equal(secondPass.truncated, false);
  assert.equal(store.stats().gcRuns, 2);
  assert.equal(store.stats().gcDeleted, 4);
  assert.equal(store.stats().gcTruncated, 1);
  db.close();
});

test("collectWithReport stops cleanly when AbortSignal is already aborted", async () => {
  const bucket = new PagedBucket();
  const { db, store } = makeStore(bucket);
  const res = await store.put(new TextEncoder().encode("keep-for-next-sweep"), WRITER_A, { now: T0 });
  await store.remove(res.referenceId, WRITER_A, { now: T0 });

  const controller = new AbortController();
  controller.abort();
  const report = await store.collectWithReport({ now: T_AFTER_GRACE, signal: controller.signal });
  assert.equal(report.aborted, true);
  assert.equal(report.truncated, true);
  assert.equal(report.deleted, 0);
  assert.equal(report.pagesListed, 0);
  assert.equal(store.stats().gcAborted, 1);
  assert.equal(bucket.objects.size, 1);
  db.close();
});
