// Scale caching, telemetry, and fail-closed boundary tests for hosted routing (Refs #5199).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  BLOBS_BINDING_FOR_JURISDICTION,
  blobsBindingFor,
  configuredBlobsJurisdictions,
  FailClosed,
  isFailClosed,
  isSupportedJurisdiction,
  isValidBindingId,
  isValidBlobHolderShard,
  missingBlobsJurisdictions,
  parseBindingId,
  parseJurisdiction,
  RestrictedNamespaceCache,
  SUPPORTED_JURISDICTIONS,
  tenantWorkerStub,
  type Jurisdiction,
  type ObjectNamespaceLike,
  type R2BucketLike,
  type TenantWorkerNamespaceLike,
} from "../src/routing.ts";

const VALID_BINDING = "0123456789abcdef0123456789abcdef";
const VALID_DB_UUID = "11111111-2222-4333-8444-555555555555";

function makeFakeBucket(): R2BucketLike {
  return {
    async head() {
      return null;
    },
    async get() {
      return null;
    },
    async put() {
      return undefined;
    },
    async delete() {
      return undefined;
    },
  };
}

function makeNamespaceSpy(failJurisdictions: ReadonlySet<string> = new Set()) {
  const jurisdictionCalls: string[] = [];
  const namedLookups: string[] = [];

  const ns: ObjectNamespaceLike = {
    jurisdiction(j: string): ObjectNamespaceLike {
      jurisdictionCalls.push(j);
      if (failJurisdictions.has(j)) {
        throw new Error(`jurisdiction ${j} disabled`);
      }
      return {
        jurisdiction: ns.jurisdiction,
        idFromName(name: string) {
          namedLookups.push(`${j}:${name}`);
          return `${j}:${name}`;
        },
        get(id: unknown) {
          return {
            async fetch(_req: Request) {
              return new Response(String(id), { status: 200 });
            },
          };
        },
      };
    },
    idFromName() {
      throw new Error("unrestricted namespace must never be called");
    },
    get() {
      throw new Error("unrestricted namespace must never be called");
    },
  };

  return { ns, jurisdictionCalls, namedLookups };
}

test("routing predicates, parsers, and R2 binding selectors fail closed on invalid and prototype keys", () => {
  assert.deepEqual([...SUPPORTED_JURISDICTIONS], ["us", "eu", "fedramp"]);
  assert.equal(BLOBS_BINDING_FOR_JURISDICTION.us, "BLOBS_US");
  assert.equal(BLOBS_BINDING_FOR_JURISDICTION.eu, "BLOBS_EU");
  assert.equal(BLOBS_BINDING_FOR_JURISDICTION.fedramp, "BLOBS_FEDRAMP");

  assert.equal(isValidBindingId(VALID_BINDING), true);
  assert.equal(isValidBindingId(VALID_BINDING.toUpperCase()), false);
  assert.equal(isValidBindingId("0123"), false);
  assert.equal(isValidBindingId(null), false);
  assert.equal(parseBindingId(VALID_BINDING), VALID_BINDING);

  assert.throws(
    () => parseBindingId(""),
    (err: unknown) => isFailClosed(err) && err.status === 401 && err.code === "missing_binding",
  );
  assert.throws(
    () => parseBindingId("not-hex"),
    (err: unknown) => isFailClosed(err) && err.status === 401 && err.code === "invalid_binding",
  );

  for (const badJ of ["", "ap", "US", "__proto__", "constructor", "toString"]) {
    assert.equal(isSupportedJurisdiction(badJ), false);
    assert.throws(
      () => parseJurisdiction(badJ),
      (err: unknown) => isFailClosed(err) && err.status === 403,
    );
  }

  assert.equal(isValidBlobHolderShard("0a"), true);
  assert.equal(isValidBlobHolderShard("ff"), true);
  assert.equal(isValidBlobHolderShard("FF"), false);
  assert.equal(isValidBlobHolderShard("abc"), false);

  const usBucket = makeFakeBucket();
  const env = { BLOBS_US: usBucket };
  assert.equal(blobsBindingFor(env, "us"), usBucket);
  assert.deepEqual(configuredBlobsJurisdictions(env), ["us"]);
  assert.deepEqual(missingBlobsJurisdictions(env), ["eu", "fedramp"]);
  assert.throws(
    () => blobsBindingFor(env, "eu"),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "blobs_unavailable",
  );
  assert.throws(
    () => blobsBindingFor(env, "toString" as Jurisdiction),
    (err: unknown) => isFailClosed(err) && err.status === 403 && err.code === "unsupported_jurisdiction",
  );
});

test("tenantWorkerStub forwards cloned custom limits and fails closed when namespace or DB id is invalid", () => {
  const captured: Array<{ scriptName: string; options: unknown }> = [];
  const ns: TenantWorkerNamespaceLike = {
    get(scriptName, _args, options) {
      captured.push({ scriptName, options });
      return {
        async fetch() {
          return new Response("ok");
        },
      };
    },
  };

  const limits = { cpuMs: 25, subRequests: 10 };
  const stub = tenantWorkerStub(ns, VALID_DB_UUID, limits);
  assert.equal(typeof stub.fetch, "function");
  assert.equal(captured.length, 1);
  assert.deepEqual(captured[0]!.options, { limits: { cpuMs: 25, subRequests: 10 } });

  // Mutating caller object after dispatch must not alter captured options.
  limits.cpuMs = 999;
  assert.deepEqual(captured[0]!.options, { limits: { cpuMs: 25, subRequests: 10 } });

  assert.throws(
    () => tenantWorkerStub(undefined, VALID_DB_UUID),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "tenant_worker_unavailable",
  );
  assert.throws(
    () => tenantWorkerStub(ns, "not-a-uuid"),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "invalid_tenant_database_id",
  );
});

test("RestrictedNamespaceCache sustains high hit rate across 1200 dispatches and never caches failures", () => {
  const cache = new RestrictedNamespaceCache();
  assert.equal(cache.hitRate(), 0);

  const { ns, jurisdictionCalls } = makeNamespaceSpy(new Set(["fedramp"]));
  const warmed = cache.warmJurisdictions(ns, ["us", "eu"]);
  assert.deepEqual(warmed, ["us", "eu"]);
  assert.deepEqual(cache.cachedJurisdictions(ns), ["us", "eu"]);
  assert.equal(cache.hasCachedJurisdiction(ns, "us"), true);
  assert.equal(cache.hasCachedJurisdiction(ns, "fedramp"), false);

  for (let i = 0; i < 300; i++) {
    const j: Jurisdiction = i % 2 === 0 ? "us" : "eu";
    const shard = i.toString(16).padStart(2, "0").slice(-2);
    cache.userStub(ns, VALID_BINDING, j);
    cache.publicPlaneStub(ns, j);
    cache.blobHolderStub(ns, j, shard);
    cache.tenantOpsStub(ns, VALID_BINDING, j);
  }

  // Only the 2 initial warm calls should have touched ns.jurisdiction().
  assert.equal(jurisdictionCalls.length, 2);
  const stats = cache.getStats();
  assert.equal(stats.namespaceCacheMisses, 2);
  assert.equal(stats.namespaceCacheHits, 1200);
  assert.equal(stats.failClosedCount, 0);
  assert.ok(cache.hitRate() > 0.998);

  // Failing jurisdiction must fail closed and never enter cache.
  assert.throws(
    () => cache.userStub(ns, VALID_BINDING, "fedramp"),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "jurisdiction_unavailable",
  );
  assert.equal(cache.hasCachedJurisdiction(ns, "fedramp"), false);
  assert.equal(cache.getStats().failClosedCount, 1);

  // Selective eviction keeps other regions warm.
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
});
