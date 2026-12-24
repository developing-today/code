import assert from "node:assert/strict";
import test from "node:test";
import {
  FailClosed,
  isSupportedJurisdiction,
  isValidBindingId,
  RestrictedNamespaceCache,
  type ObjectNamespaceLike,
} from "../src/routing.ts";

const BINDING_A = "0123456789abcdef0123456789abcdef";
const BINDING_B = "fedcba9876543210fedcba9876543210";

test("isValidBindingId and isSupportedJurisdiction validate without throwing", () => {
  assert.equal(isValidBindingId(BINDING_A), true);
  assert.equal(isValidBindingId("not-a-binding"), false);
  assert.equal(isValidBindingId(null), false);
  assert.equal(isSupportedJurisdiction("us"), true);
  assert.equal(isSupportedJurisdiction("eu"), true);
  assert.equal(isSupportedJurisdiction("fedramp"), true);
  assert.equal(isSupportedJurisdiction("apac"), false);
  assert.equal(isSupportedJurisdiction(undefined), false);
});

test("RestrictedNamespaceCache caches restricted handles per (namespace, jurisdiction) and tracks stats", () => {
  let jurisdictionCalls = 0;
  const ns: ObjectNamespaceLike = {
    jurisdiction(j: string) {
      jurisdictionCalls += 1;
      return {
        jurisdiction: () => {
          throw new Error("nested jurisdiction call not expected");
        },
        idFromName: (name: string) => `${j}:${name}`,
        get: (id: unknown) => ({ fetch: async () => new Response(String(id)) }),
      };
    },
    idFromName: () => {
      throw new Error("unrestricted idFromName forbidden");
    },
    get: () => {
      throw new Error("unrestricted get forbidden");
    },
  };

  const cache = new RestrictedNamespaceCache();
  cache.userStub(ns, BINDING_A, "eu");
  cache.userStub(ns, BINDING_B, "eu");
  cache.publicPlaneStub(ns, "us");

  assert.equal(jurisdictionCalls, 2);
  assert.deepEqual(cache.getStats(), {
    namespaceCacheHits: 1,
    namespaceCacheMisses: 2,
    failClosedCount: 0,
  });
});

test("RestrictedNamespaceCache never caches failing jurisdiction lookups", () => {
  let attempts = 0;
  const brokenNs: ObjectNamespaceLike = {
    jurisdiction() {
      attempts += 1;
      throw new Error("unsupported in local workerd");
    },
    idFromName: () => "x",
    get: () => ({ fetch: async () => new Response("x") }),
  };
  const cache = new RestrictedNamespaceCache();
  assert.throws(
    () => cache.userStub(brokenNs, BINDING_A, "us"),
    (err: unknown) => err instanceof FailClosed && err.code === "jurisdiction_unavailable",
  );
  assert.throws(
    () => cache.userStub(brokenNs, BINDING_A, "us"),
    (err: unknown) => err instanceof FailClosed && err.code === "jurisdiction_unavailable",
  );
  assert.equal(attempts, 2);
  assert.equal(cache.getStats().failClosedCount, 2);
});

test("RestrictedNamespaceCache fails closed on invalid bindingId, jurisdiction, and blobHolder shard", async () => {
  let jurisdictionCalls = 0;
  const seenNames: string[] = [];
  const ns: ObjectNamespaceLike = {
    jurisdiction(j: string) {
      jurisdictionCalls += 1;
      return {
        jurisdiction: () => {
          throw new Error("nested jurisdiction call not expected");
        },
        idFromName: (name: string) => {
          seenNames.push(name);
          return `${j}/${name}`;
        },
        get: (id: unknown) => ({ fetch: async () => new Response(String(id)) }),
      };
    },
    idFromName: () => {
      throw new Error("unrestricted idFromName forbidden");
    },
    get: () => {
      throw new Error("unrestricted get forbidden");
    },
  };

  const cache = new RestrictedNamespaceCache();
  assert.throws(
    () => cache.userStub(ns, "not-a-binding-id", "us"),
    (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "invalid_binding",
  );
  assert.throws(
    () => cache.tenantOpsStub(ns, "", "us"),
    (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "missing_binding",
  );
  assert.throws(
    () => cache.publicPlaneStub(ns, "apac" as never),
    (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "unsupported_jurisdiction",
  );
  assert.throws(
    () => cache.blobHolderStub(ns, "eu", "ZZ"),
    (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "holder_invalid_shard",
  );
  assert.equal(jurisdictionCalls, 0);
  assert.equal(cache.getStats().failClosedCount, 4);

  const s1 = cache.blobHolderStub(ns, "eu", "0a");
  const s2 = cache.blobHolderStub(ns, "eu", "ff");
  assert.equal(await (await s1.fetch(new Request("https://holder/"))).text(), "eu/eu:0a");
  assert.equal(await (await s2.fetch(new Request("https://holder/"))).text(), "eu/eu:ff");
  assert.equal(jurisdictionCalls, 1);
  assert.deepEqual(seenNames, ["eu:0a", "eu:ff"]);
  assert.deepEqual(cache.getStats(), {
    namespaceCacheHits: 1,
    namespaceCacheMisses: 1,
    failClosedCount: 4,
  });
});
