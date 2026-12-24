import assert from "node:assert/strict";
import test from "node:test";
import { WorldBlobStore } from "../src/world-blob-store.ts";

function makeMockStore(opts: { liveCount?: number; candidateCount?: number } = {}) {
  const sql = {
    exec(query: string) {
      if (query.includes("COUNT(DISTINCT content_id)")) return { toArray: () => [{ n: opts.liveCount ?? 0 }] };
      if (query.includes("COUNT(*) AS n FROM world_blob_gc_candidate"))
        return { toArray: () => [{ n: opts.candidateCount ?? 0 }] };
      return { toArray: () => [] };
    },
  };
  const bucket = {
    async head() {
      return null;
    },
    async get() {
      return null;
    },
    async put() {},
    async delete() {},
    async list() {
      return { objects: [], truncated: false };
    },
  };
  return new WorldBlobStore({
    sql,
    world: { jurisdiction: "us", name: "alpha" },
    env: { WORLD_BLOBS_US: bucket } as never,
    authorize: () => true,
  });
}

test("liveBlobCount and pendingCandidateCount query SQL counters without R2 list", () => {
  const store = makeMockStore({ liveCount: 12, candidateCount: 4 });
  assert.equal(store.liveBlobCount(), 12);
  assert.equal(store.pendingCandidateCount(), 4);
});

test("collectWithReport rejects non-positive deleteConcurrency", async () => {
  const store = makeMockStore();
  await assert.rejects(
    () => store.collectWithReport({ deleteConcurrency: 0 }),
    /deleteConcurrency must be a positive safe integer/,
  );
  await assert.rejects(
    () => store.collectWithReport({ deleteConcurrency: -3 }),
    /deleteConcurrency must be a positive safe integer/,
  );
});
