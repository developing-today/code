import assert from "node:assert/strict";
import test from "node:test";
import { FailClosed } from "../src/routing.ts";
import { CachedTenancyRegistry, type RegistryBinding } from "../src/tenancy-registry.ts";

const ID_A = "0000000000000000000000000000000a";
const ID_B = "0000000000000000000000000000000b";
const ID_C = "0000000000000000000000000000000c";

function makeBinding(bindingId: string): RegistryBinding {
  return {
    bindingId,
    bindingStatus: "active",
    accountState: "active",
    tenantJurisdiction: "us",
    tenantState: "active",
  };
}

test("CachedTenancyRegistry caches hits, respects TTL, and never caches null or errors", async () => {
  let clock = 1_000;
  let calls = 0;
  const backing = new Map<string, RegistryBinding>([[ID_A, makeBinding(ID_A)]]);
  const cache = new CachedTenancyRegistry(
    {
      binding: async (id) => {
        calls += 1;
        return id ? (backing.get(id) ?? null) : null;
      },
    },
    { ttlMs: 500, maxEntries: 2, now: () => clock },
  );

  assert.equal(await cache.binding(null), null);
  assert.equal(calls, 0);

  await assert.rejects(() => cache.binding("not-a-hex-id"), FailClosed);
  assert.equal(calls, 0);

  // Missing row is never cached.
  assert.equal(await cache.binding(ID_B), null);
  assert.equal(await cache.binding(ID_B), null);
  assert.equal(calls, 2);

  // Active row hits cache until TTL expires.
  const first = await cache.binding(ID_A);
  const second = await cache.binding(ID_A);
  assert.equal(first?.bindingId, ID_A);
  assert.equal(second?.bindingId, ID_A);
  assert.equal(calls, 3);
  assert.equal(cache.getStats().hits, 1);

  clock += 500;
  await cache.binding(ID_A);
  assert.equal(calls, 4);
});

test("CachedTenancyRegistry enforces bounded LRU eviction and explicit invalidation", async () => {
  let clock = 10_000;
  const cache = new CachedTenancyRegistry(
    { binding: async (id) => (id ? makeBinding(id) : null) },
    { ttlMs: 1_000, maxEntries: 2, now: () => clock },
  );

  await cache.binding(ID_A);
  await cache.binding(ID_B);
  // Touch ID_A so ID_B becomes LRU.
  await cache.binding(ID_A);
  await cache.binding(ID_C);

  assert.equal(cache.size(), 2);
  assert.equal(cache.getStats().evictions, 1);
  assert.equal(cache.invalidate(ID_B), false);
  assert.equal(cache.invalidate(ID_A), true);
  assert.equal(cache.size(), 1);

  clock += 1_000;
  assert.equal(cache.pruneExpired(), 1);
  assert.equal(cache.size(), 0);
});
