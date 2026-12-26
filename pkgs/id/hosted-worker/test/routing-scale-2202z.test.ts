// Scale, warm-up, invalidation, and fail-closed isolation tests for routing (#5199, #20785).
import assert from "node:assert/strict";
import test from "node:test";
import {
  blobsBindingFor,
  FailClosed,
  isFailClosed,
  isValidBlobHolderShard,
  RestrictedNamespaceCache,
  SUPPORTED_JURISDICTIONS,
  type BlobsEnv,
  type ObjectNamespaceLike,
  type R2BucketLike,
} from "../src/routing.ts";

const BINDING = "0123456789abcdef0123456789abcdef";

function makeTrackingNamespace() {
  let jurisdictionCalls = 0;
  const seenNames: string[] = [];
  const ns: ObjectNamespaceLike = {
    jurisdiction(j: string) {
      jurisdictionCalls += 1;
      return {
        jurisdiction: () => {
          throw new Error("unexpected nested jurisdiction()");
        },
        idFromName(name: string) {
          seenNames.push(`${j}/${name}`);
          return `${j}/${name}`;
        },
        get(id: unknown) {
          return { fetch: async () => new Response(String(id)) };
        },
      };
    },
    idFromName: () => {
      throw new Error("unrestricted idFromName forbidden");
    },
    get: () => {
      throw new Error("unrestricted get forbidden");
    },
  };
  return { ns, getCalls: () => jurisdictionCalls, seenNames };
}

test("RestrictedNamespaceCache warmJurisdictions, hitRate, resetStats, and invalidateNamespace", () => {
  const { ns, getCalls } = makeTrackingNamespace();
  const cache = new RestrictedNamespaceCache();
  assert.equal(cache.hitRate(), 0);

  const warmed = cache.warmJurisdictions(ns);
  assert.deepEqual(warmed, [...SUPPORTED_JURISDICTIONS]);
  assert.equal(getCalls(), SUPPORTED_JURISDICTIONS.length);
  assert.equal(cache.hitRate(), 0);

  // 256 shard lookups across all supported jurisdictions must all hit warm handles.
  for (let i = 0; i < 256; i++) {
    const shard = i.toString(16).padStart(2, "0");
    assert.equal(isValidBlobHolderShard(shard), true);
    cache.blobHolderStub(ns, "us", shard);
  }
  assert.equal(getCalls(), SUPPORTED_JURISDICTIONS.length);
  assert.equal(cache.getStats().namespaceCacheHits, 256);
  assert.ok(cache.hitRate() > 0.98);

  cache.resetStats();
  assert.deepEqual(cache.getStats(), {
    namespaceCacheHits: 0,
    namespaceCacheMisses: 0,
    failClosedCount: 0,
  });

  // Warm handles stay populated after resetStats until explicitly invalidated.
  cache.tenantOpsStub(ns, BINDING, "eu");
  assert.equal(cache.getStats().namespaceCacheHits, 1);
  assert.equal(cache.invalidateNamespace(ns), true);
  assert.equal(cache.invalidateNamespace(ns), false);

  cache.tenantOpsStub(ns, BINDING, "eu");
  assert.equal(getCalls(), SUPPORTED_JURISDICTIONS.length + 1);
  assert.equal(cache.getStats().namespaceCacheMisses, 1);
});

test("RestrictedNamespaceCache rejects invalid shards and blobsBindingFor enforces jurisdiction isolation", () => {
  const { ns } = makeTrackingNamespace();
  const cache = new RestrictedNamespaceCache();
  for (const bad of ["", "0", "000", "GG", "0G", "../"]) {
    assert.equal(isValidBlobHolderShard(bad), false);
    assert.throws(
      () => cache.blobHolderStub(ns, "us", bad),
      (err: unknown) => isFailClosed(err) && err.status === 400 && err.code === "holder_invalid_shard",
    );
  }
  assert.equal(cache.getStats().failClosedCount, 6);

  const usBucket: R2BucketLike = {
    head: async () => null,
    get: async () => null,
    put: async () => undefined,
    delete: async () => undefined,
  };
  const env: BlobsEnv = { BLOBS_US: usBucket };
  assert.equal(blobsBindingFor(env, "us"), usBucket);
  assert.throws(
    () => blobsBindingFor(env, "eu"),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "blobs_unavailable",
  );
  assert.throws(
    () => blobsBindingFor(env, "fedramp"),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "blobs_unavailable",
  );
});
