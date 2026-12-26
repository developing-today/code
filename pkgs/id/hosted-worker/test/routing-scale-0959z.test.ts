import assert from "node:assert/strict";
import test from "node:test";
import {
  BLOBS_BINDING_FOR_JURISDICTION,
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
  tenantWorkerStub,
} from "../src/routing.ts";
import type { ObjectNamespaceLike, R2BucketLike } from "../src/routing.ts";

const BINDING_ID = "0123456789abcdef0123456789abcdef";

function makeBucket(): R2BucketLike {
  return {
    head: async () => null,
    get: async () => null,
    put: async () => undefined,
    delete: async () => undefined,
  };
}

function makeNamespace(failOn?: Set<string>) {
  let jurisdictionCalls = 0;
  const ns: ObjectNamespaceLike = {
    jurisdiction(j: string): ObjectNamespaceLike {
      jurisdictionCalls += 1;
      if (failOn?.has(j)) {
        throw new Error(`unavailable ${j}`);
      }
      return {
        jurisdiction: () => {
          throw new Error("nested jurisdiction call not expected");
        },
        idFromName: (name: string) => `${j}:${name}`,
        get: (id: unknown) => ({
          fetch: async () => new Response(String(id), { status: 200 }),
        }),
      };
    },
    idFromName: () => {
      throw new Error("unrestricted idFromName must never be called");
    },
    get: () => {
      throw new Error("unrestricted get must never be called");
    },
  };
  return { ns, getJurisdictionCalls: () => jurisdictionCalls };
}

test("routing predicates and R2 blob diagnostics fail closed on invalid inputs", () => {
  assert.equal(isValidBindingId(BINDING_ID), true);
  assert.equal(isValidBindingId("UPPERCASE0123456789ABCDEF0123456"), false);
  assert.equal(isValidBindingId(null), false);

  assert.equal(isSupportedJurisdiction("us"), true);
  assert.equal(isSupportedJurisdiction("eu"), true);
  assert.equal(isSupportedJurisdiction("fedramp"), true);
  assert.equal(isSupportedJurisdiction("ap"), false);

  assert.equal(isValidBlobHolderShard("0f"), true);
  assert.equal(isValidBlobHolderShard("0F"), false);
  assert.equal(isValidBlobHolderShard("0"), false);

  assert.equal(parseBindingId(BINDING_ID), BINDING_ID);
  assert.equal(parseJurisdiction("eu"), "eu");
  assert.throws(() => parseBindingId(""), (err) => isFailClosed(err) && err.status === 401);
  assert.throws(() => parseJurisdiction("ap"), (err) => isFailClosed(err) && err.status === 403);

  const env = { BLOBS_US: makeBucket(), BLOBS_EU: makeBucket() };
  assert.equal(blobsBindingFor(env, "us"), env.BLOBS_US);
  assert.equal(BLOBS_BINDING_FOR_JURISDICTION.fedramp, "BLOBS_FEDRAMP");
  assert.deepEqual(configuredBlobsJurisdictions(env), ["us", "eu"]);
  assert.deepEqual(missingBlobsJurisdictions(env), ["fedramp"]);
  assert.throws(
    () => blobsBindingFor(env, "fedramp"),
    (err) => err instanceof FailClosed && err.code === "blobs_unavailable",
  );
});

test("RestrictedNamespaceCache warms, hits, evicts, and never caches failing jurisdictions", () => {
  const { ns, getJurisdictionCalls } = makeNamespace(new Set(["fedramp"]));
  const cache = new RestrictedNamespaceCache();

  assert.equal(cache.hitRate(), 0);
  assert.deepEqual(cache.warmJurisdictions(ns, ["us", "eu"]), ["us", "eu"]);
  assert.equal(getJurisdictionCalls(), 2);
  assert.deepEqual(cache.cachedJurisdictions(ns), ["us", "eu"]);
  assert.equal(cache.hasCachedJurisdiction(ns, "us"), true);

  for (let i = 0; i < 100; i++) {
    cache.userStub(ns, BINDING_ID, "us");
    cache.publicPlaneStub(ns, "eu");
    cache.blobHolderStub(ns, "us", "ab");
    cache.tenantOpsStub(ns, BINDING_ID, "eu");
  }
  assert.equal(getJurisdictionCalls(), 2);
  assert.ok(cache.hitRate() > 0.99);

  // Failing jurisdiction is never cached and increments failClosedCount.
  assert.throws(
    () => cache.userStub(ns, BINDING_ID, "fedramp"),
    (err) => isFailClosed(err) && err.code === "jurisdiction_unavailable",
  );
  assert.equal(cache.hasCachedJurisdiction(ns, "fedramp"), false);
  assert.equal(cache.getStats().failClosedCount, 1);

  // Invalid shard fails closed with 400.
  assert.throws(
    () => cache.blobHolderStub(ns, "us", "ZZ"),
    (err) => isFailClosed(err) && err.status === 400 && err.code === "holder_invalid_shard",
  );

  assert.equal(cache.evictJurisdiction(ns, "us"), true);
  assert.deepEqual(cache.cachedJurisdictions(ns), ["eu"]);
  assert.equal(cache.invalidateNamespace(ns), true);
  assert.deepEqual(cache.cachedJurisdictions(ns), []);

  cache.resetStats();
  assert.deepEqual(cache.getStats(), {
    namespaceCacheHits: 0,
    namespaceCacheMisses: 0,
    failClosedCount: 0,
  });
  assert.equal(SUPPORTED_JURISDICTIONS.length, 3);
});

test("tenantWorkerStub fails closed when namespace is missing or database id is invalid", () => {
  assert.throws(
    () => tenantWorkerStub(undefined, "00000000-0000-0000-0000-000000000000"),
    (err) => isFailClosed(err) && err.status === 503,
  );
  assert.throws(
    () =>
      tenantWorkerStub(
        { get: () => ({ fetch: async () => new Response("ok") }) },
        "not-a-valid-uuid",
      ),
    (err) => isFailClosed(err) && err.code === "invalid_tenant_database_id",
  );
});
