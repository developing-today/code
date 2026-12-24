import { test } from "node:test";
import assert from "node:assert/strict";
import {
  FailClosed,
  RestrictedNamespaceCache,
  isFailClosed,
  isValidBlobHolderShard,
  type ObjectNamespaceLike,
} from "../src/routing.ts";

function makeNamespace(): { ns: ObjectNamespaceLike; jurisdictionCalls: string[] } {
  const jurisdictionCalls: string[] = [];
  const ns: ObjectNamespaceLike = {
    jurisdiction(j: string) {
      jurisdictionCalls.push(j);
      return {
        jurisdiction: ns.jurisdiction,
        idFromName(name: string) {
          return `${j}:${name}`;
        },
        get(id: unknown) {
          return {
            async fetch() {
              return new Response(String(id));
            },
          };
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
  return { ns, jurisdictionCalls };
}

test("isValidBlobHolderShard and isFailClosed guard invalid values cleanly", () => {
  assert.equal(isValidBlobHolderShard("0a"), true);
  assert.equal(isValidBlobHolderShard("ff"), true);
  assert.equal(isValidBlobHolderShard("FF"), false);
  assert.equal(isValidBlobHolderShard("0"), false);
  assert.equal(isValidBlobHolderShard(null), false);

  assert.equal(isFailClosed(new FailClosed(403, "missing_jurisdiction", "denied")), true);
  assert.equal(isFailClosed(new Error("plain")), false);
  assert.equal(isFailClosed(null), false);
});

test("RestrictedNamespaceCache warmJurisdictions, hitRate, resetStats, and invalidateNamespace", () => {
  const { ns, jurisdictionCalls } = makeNamespace();
  const cache = new RestrictedNamespaceCache();

  assert.equal(cache.hitRate(), 0);
  const warmed = cache.warmJurisdictions(ns, ["us", "eu"]);
  assert.deepEqual(warmed, ["us", "eu"]);
  assert.deepEqual(jurisdictionCalls, ["us", "eu"]);

  cache.userStub(ns, "a".repeat(32), "us");
  cache.userStub(ns, "b".repeat(32), "eu");
  assert.equal(cache.getStats().namespaceCacheHits, 2);
  assert.equal(cache.getStats().namespaceCacheMisses, 2);
  assert.equal(cache.hitRate(), 0.5);

  cache.resetStats();
  assert.deepEqual(cache.getStats(), {
    namespaceCacheHits: 0,
    namespaceCacheMisses: 0,
    failClosedCount: 0,
  });

  // Warm handles remain cached after resetStats()
  cache.userStub(ns, "a".repeat(32), "us");
  assert.equal(cache.getStats().namespaceCacheHits, 1);
  assert.equal(cache.hitRate(), 1);

  assert.equal(cache.invalidateNamespace(ns), true);
  assert.equal(cache.invalidateNamespace(ns), false);
  cache.userStub(ns, "a".repeat(32), "us");
  assert.equal(cache.getStats().namespaceCacheMisses, 1);
});
