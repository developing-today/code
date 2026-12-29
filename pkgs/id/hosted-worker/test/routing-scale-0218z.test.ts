import test from "node:test";
import assert from "node:assert/strict";

import {
  FailClosed,
  RestrictedNamespaceCache,
  SUPPORTED_JURISDICTIONS,
  blobsBindingFor,
  configuredBlobsJurisdictions,
  isFailClosed,
  isSupportedJurisdiction,
  isValidBindingId,
  isValidBlobHolderShard,
  missingBlobsJurisdictions,
  parseBindingId,
  parseJurisdiction,
  type Jurisdiction,
  type ObjectNamespaceLike,
  type R2BucketLike,
} from "../src/routing.ts";

function fakeBucket(): R2BucketLike {
  return {
    head: async () => null,
    get: async () => null,
    put: async () => undefined,
    delete: async () => undefined,
  };
}

function fakeNamespace(failFor: ReadonlySet<string> = new Set()): {
  ns: ObjectNamespaceLike;
  jurisdictionCalls: string[];
  namedIds: string[];
} {
  const jurisdictionCalls: string[] = [];
  const namedIds: string[] = [];
  const ns: ObjectNamespaceLike = {
    jurisdiction(j: string): ObjectNamespaceLike {
      jurisdictionCalls.push(j);
      if (failFor.has(j)) {
        throw new Error(`jurisdiction ${j} unavailable`);
      }
      return {
        jurisdiction: () => {
          throw new Error("nested jurisdiction call unexpected");
        },
        idFromName(name: string) {
          namedIds.push(`${j}/${name}`);
          return `${j}/${name}`;
        },
        get() {
          return { fetch: async () => new Response("ok") };
        },
      };
    },
    idFromName() {
      throw new Error("unrestricted idFromName must never be called");
    },
    get() {
      throw new Error("unrestricted get must never be called");
    },
  };
  return { ns, jurisdictionCalls, namedIds };
}

test("routing predicates and fail-closed parsers enforce canonical formats", () => {
  const validId = "0123456789abcdef0123456789abcdef";
  assert.equal(isValidBindingId(validId), true);
  assert.equal(isValidBindingId("0123456789ABCDEF0123456789ABCDEF"), false);
  assert.equal(isValidBindingId("short"), false);
  assert.equal(parseBindingId(validId), validId);

  assert.throws(
    () => parseBindingId(null),
    (err: unknown) => isFailClosed(err) && err.status === 401 && err.code === "missing_binding",
  );
  assert.throws(
    () => parseBindingId("google:12345"),
    (err: unknown) => isFailClosed(err) && err.status === 401 && err.code === "invalid_binding",
  );

  for (const j of SUPPORTED_JURISDICTIONS) {
    assert.equal(isSupportedJurisdiction(j), true);
    assert.equal(parseJurisdiction(j), j);
  }
  assert.equal(isSupportedJurisdiction("ap-south"), false);
  assert.throws(
    () => parseJurisdiction(""),
    (err: unknown) => isFailClosed(err) && err.status === 403 && err.code === "missing_jurisdiction",
  );
  assert.throws(
    () => parseJurisdiction("mars"),
    (err: unknown) => isFailClosed(err) && err.status === 403 && err.code === "unsupported_jurisdiction",
  );

  assert.equal(isValidBlobHolderShard("0f"), true);
  assert.equal(isValidBlobHolderShard("0F"), false);
  assert.equal(isValidBlobHolderShard("abc"), false);
});

test("blobsBindingFor and diagnostics report configured vs missing buckets fail-closed", () => {
  const us = fakeBucket();
  const eu = fakeBucket();
  const env = { BLOBS_US: us, BLOBS_EU: eu };

  assert.equal(blobsBindingFor(env, "us"), us);
  assert.equal(blobsBindingFor(env, "eu"), eu);
  assert.throws(
    () => blobsBindingFor(env, "fedramp"),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "blobs_unavailable",
  );
  assert.deepEqual(configuredBlobsJurisdictions(env), ["us", "eu"]);
  assert.deepEqual(missingBlobsJurisdictions(env), ["fedramp"]);
  assert.deepEqual(missingBlobsJurisdictions(undefined), [...SUPPORTED_JURISDICTIONS]);
});

test("RestrictedNamespaceCache warms, hits, evicts per-region, and never caches failures", () => {
  const cache = new RestrictedNamespaceCache();
  const { ns, jurisdictionCalls, namedIds } = fakeNamespace(new Set(["fedramp"]));
  const bindingId = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

  assert.deepEqual(cache.warmJurisdictions(ns, ["us", "eu"]), ["us", "eu"]);
  assert.equal(cache.hasCachedJurisdiction(ns, "us"), true);
  assert.deepEqual(cache.cachedJurisdictions(ns), ["us", "eu"]);
  assert.equal(jurisdictionCalls.length, 2);

  for (let i = 0; i < 50; i++) {
    cache.userStub(ns, bindingId, "us");
    cache.publicPlaneStub(ns, "eu");
    cache.blobHolderStub(ns, "us", "ff");
  }
  assert.equal(jurisdictionCalls.length, 2);
  assert.equal(namedIds.length, 150);

  const stats = cache.getStats();
  assert.equal(stats.namespaceCacheMisses, 2);
  assert.equal(stats.namespaceCacheHits, 150);
  assert.equal(stats.failClosedCount, 0);
  assert.ok(cache.hitRate() > 0.98);

  assert.throws(
    () => cache.userStub(ns, bindingId, "fedramp"),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "jurisdiction_unavailable",
  );
  assert.equal(cache.hasCachedJurisdiction(ns, "fedramp"), false);
  assert.throws(
    () => cache.blobHolderStub(ns, "us", "ZZ"),
    (err: unknown) => isFailClosed(err) && err.status === 400 && err.code === "holder_invalid_shard",
  );
  assert.equal(cache.getStats().failClosedCount, 2);

  assert.equal(cache.evictJurisdiction(ns, "eu"), true);
  assert.deepEqual(cache.cachedJurisdictions(ns), ["us"]);
  cache.resetStats();
  assert.equal(cache.hitRate(), 0);
  assert.equal(cache.hasCachedJurisdiction(ns, "us"), true);
  assert.equal(cache.invalidateNamespace(ns), true);
  assert.deepEqual(cache.cachedJurisdictions(ns), [] as Jurisdiction[]);
});
