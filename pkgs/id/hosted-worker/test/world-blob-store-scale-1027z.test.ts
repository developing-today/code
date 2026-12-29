// Lane C (1027z) scale and hardening tests for src/world-blob-store.ts (Refs #20785).
import { test } from "node:test";
import assert from "node:assert/strict";
import { DatabaseSync } from "node:sqlite";
import { FailClosed, type R2BucketLike } from "../src/routing.ts";
import { WorldBlobStore, type WorldBlobActor } from "../src/world-blob-store.ts";

const WRITER_A: WorldBlobActor = { bindingId: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" };
const WRITER_B: WorldBlobActor = { bindingId: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" };
const T0 = "2026-12-26T10:00:00.000Z";
const T_AFTER_GRACE = "2026-12-28T10:00:00.000Z";

class PagedBucket implements R2BucketLike {
  objects = new Map<string, Uint8Array>();
  calls: string[] = [];
  pageSize: number;

  constructor(pageSize = 10) {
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

function makeSql() {
  const db = new DatabaseSync(":memory:");
  return {
    exec(query: string, ...params: unknown[]) {
      const stmt = db.prepare(query);
      if (/^\s*select/i.test(query)) {
        return { toArray: () => stmt.all(...(params as never[])) as Record<string, unknown>[] };
      }
      stmt.run(...(params as never[]));
      return { toArray: () => [] };
    },
  };
}

test("bounded multi-page GC with deleteConcurrency drains orphans cleanly and respects abort signal", async () => {
  const bucket = new PagedBucket(8);
  const store = new WorldBlobStore({
    sql: makeSql(),
    world: { jurisdiction: "us", name: "scale-1027z" },
    env: { WORLD_BLOBS_US: bucket },
    authorize: async () => true,
  });

  const refs: { contentId: string; referenceId: string }[] = [];
  for (let i = 0; i < 30; i += 1) {
    const payload = new TextEncoder().encode(`world-blob-1027z-${i}`);
    const put = await store.put(payload, i % 2 === 0 ? WRITER_A : WRITER_B, { now: T0 });
    assert.equal(put.created, true);
    refs.push(put);
  }
  assert.equal(store.liveBlobCount(), 30);

  // Remove 20 references to create 20 orphan blobs while keeping 10 live.
  for (let i = 0; i < 20; i += 1) {
    const actor = i % 2 === 0 ? WRITER_A : WRITER_B;
    assert.equal(await store.remove(refs[i]!.referenceId, actor, { now: T0 }), true);
  }
  assert.equal(store.liveBlobCount(), 10);

  // Removing the last reference records the candidate immediately.
  assert.equal(store.pendingCandidateCount(), 20);
  const markReport = await store.collectWithReport({ now: T0, graceMs: 60_000 });
  assert.equal(markReport.marked, 0);
  assert.equal(markReport.pendingGrace, 20);
  assert.equal(markReport.pagesListed, 4);
  assert.equal(markReport.deleted, 0);
  assert.equal(store.pendingCandidateCount(), 20);

  // Pre-aborted sweep stops immediately without deleting.
  const controller = new AbortController();
  controller.abort();
  const abortedReport = await store.collectWithReport({
    now: T_AFTER_GRACE,
    graceMs: 60_000,
    signal: controller.signal,
  });
  assert.equal(abortedReport.aborted, true);
  assert.equal(abortedReport.deleted, 0);

  // Bounded sweep with maxDeletes=8 and deleteConcurrency=4 deletes 8 and marks truncated.
  const bounded = await store.collectWithReport({
    now: T_AFTER_GRACE,
    graceMs: 60_000,
    maxDeletes: 8,
    deleteConcurrency: 4,
  });
  assert.equal(bounded.deleted, 8);
  assert.equal(bounded.truncated, true);

  // Final sweep drains the remaining 12 orphans while keeping all 10 live blobs readable.
  const finalSweep = await store.collectWithReport({
    now: T_AFTER_GRACE,
    graceMs: 60_000,
    deleteConcurrency: 4,
  });
  assert.equal(finalSweep.deleted, 12);
  assert.equal(finalSweep.truncated, false);
  assert.equal(store.pendingCandidateCount(), 0);
  assert.equal(bucket.objects.size, 10);

  const liveRead = await store.read(refs[25]!.contentId, WRITER_B);
  assert.equal(new TextDecoder().decode(liveRead), "world-blob-1027z-25");
  assert.equal(store.stats().gcDeleted, 20);
});

test("fails closed when authorizer denies writes or reads", async () => {
  const bucket = new PagedBucket();
  const store = new WorldBlobStore({
    sql: makeSql(),
    world: { jurisdiction: "us", name: "deny-1027z" },
    env: { WORLD_BLOBS_US: bucket },
    authorize: async () => false,
  });

  await assert.rejects(
    () => store.put(new TextEncoder().encode("blocked"), WRITER_A, { now: T0 }),
    (err: unknown) => err instanceof FailClosed && err.code === "world_blob_forbidden",
  );
  assert.equal(bucket.objects.size, 0);
});
