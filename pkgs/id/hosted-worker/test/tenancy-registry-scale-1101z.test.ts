// Scale, LRU/TTL caching, fail-closed, and rebind canonical-bytes tests for tenancy-registry (#5199).
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  CachedTenancyRegistry,
  DEFAULT_TENANCY_CACHE_MAX_ENTRIES,
  DEFAULT_TENANCY_CACHE_TTL_MS,
  REBIND_RECORD_DOMAIN,
  rebindRecordCanonicalBytes,
  rebindRecordCountersignBytes,
  type RegistryBinding,
  type SignedRebindRecord,
} from "../src/tenancy-registry.ts";
import { FailClosed } from "../src/routing.ts";

function bindingId(n: number): string {
  return n.toString(16).padStart(32, "0");
}

function makeBinding(id: string): RegistryBinding {
  return {
    bindingId: id,
    bindingStatus: "active",
    accountState: "active",
    tenantJurisdiction: "eu",
  };
}

test("CachedTenancyRegistry validates options and preserves fail-closed semantics", async () => {
  assert.equal(DEFAULT_TENANCY_CACHE_TTL_MS, 30_000);
  assert.equal(DEFAULT_TENANCY_CACHE_MAX_ENTRIES, 1024);

  let innerCalls = 0;
  const inner = {
    async binding(id: string | null): Promise<RegistryBinding | null> {
      innerCalls += 1;
      if (id === bindingId(1)) return null;
      if (id === bindingId(2)) throw new Error("d1 transient error");
      return makeBinding(id as string);
    },
  };

  for (const opts of [{ ttlMs: 0 }, { ttlMs: -10 }, { ttlMs: 1.5 }, { maxEntries: 0 }, { maxEntries: -1 }]) {
    assert.throws(() => new CachedTenancyRegistry(inner, opts), RangeError);
  }

  const cache = new CachedTenancyRegistry(inner, { ttlMs: 5_000, maxEntries: 4 });

  // Null bypasses inner and does not record a miss.
  assert.equal(await cache.binding(null), null);
  assert.equal(innerCalls, 0);

  // Invalid binding ID fails closed before touching inner.
  await assert.rejects(() => cache.binding("not-a-valid-binding-id"), FailClosed);
  assert.equal(innerCalls, 0);

  // Null lookup is never cached.
  assert.equal(await cache.binding(bindingId(1)), null);
  assert.equal(await cache.binding(bindingId(1)), null);
  assert.equal(innerCalls, 2);
  assert.equal(cache.size(), 0);

  // Inner errors are never cached.
  await assert.rejects(() => cache.binding(bindingId(2)), /d1 transient error/);
  await assert.rejects(() => cache.binding(bindingId(2)), /d1 transient error/);
  assert.equal(innerCalls, 4);
  assert.equal(cache.size(), 0);
});

test("CachedTenancyRegistry enforces LRU recency, TTL expiry, pruneExpired, invalidate, and stats reset", async () => {
  let clock = 1_000;
  let innerCalls = 0;
  const inner = {
    async binding(id: string | null): Promise<RegistryBinding | null> {
      innerCalls += 1;
      return makeBinding(id as string);
    },
  };

  const cache = new CachedTenancyRegistry(inner, { ttlMs: 1_000, maxEntries: 3, now: () => clock });
  const idA = bindingId(10);
  const idB = bindingId(11);
  const idC = bindingId(12);
  const idD = bindingId(13);

  await cache.binding(idA);
  await cache.binding(idB);
  await cache.binding(idC);
  assert.equal(cache.size(), 3);
  assert.equal(innerCalls, 3);

  // Hit A to refresh its LRU recency so B becomes oldest.
  await cache.binding(idA);
  assert.equal(innerCalls, 3);
  assert.equal(cache.getStats().hits, 1);

  // Inserting D evicts B, keeping A, C, D.
  await cache.binding(idD);
  assert.equal(cache.size(), 3);
  assert.equal(cache.getStats().evictions, 1);

  await cache.binding(idA);
  await cache.binding(idC);
  assert.equal(innerCalls, 4);

  // Explicit invalidate removes only the targeted entry.
  assert.equal(cache.invalidate(idC), true);
  assert.equal(cache.invalidate(idC), false);
  assert.equal(cache.size(), 2);

  // Advance clock past TTL and prune expired entries.
  clock += 1_000;
  assert.equal(cache.pruneExpired(), 2);
  assert.equal(cache.size(), 0);

  cache.resetStats();
  assert.deepEqual(cache.getStats(), { hits: 0, misses: 0, evictions: 0, size: 0 });
  cache.clear();
  assert.equal(cache.size(), 0);
});

test("rebindRecordCanonicalBytes and rebindRecordCountersignBytes are deterministic and domain-separated", () => {
  assert.equal(REBIND_RECORD_DOMAIN, "id-rebind-record/v1");

  const record: SignedRebindRecord = {
    rebindId: "rb-20261226-01",
    bindingId: bindingId(42),
    oldIrohId: "11".repeat(32),
    newIrohId: "22".repeat(32),
    effectiveAt: "2026-12-26T11:00:00Z",
    via: "old-key-signature",
    serviceSignature: "aa".repeat(64),
    newKeyCountersignature: "bb".repeat(64),
  };

  const canonical1 = rebindRecordCanonicalBytes(record);
  const canonical2 = rebindRecordCanonicalBytes({
    ...record,
    serviceSignature: "cc".repeat(64),
    newKeyCountersignature: "dd".repeat(64),
  });
  const countersign = rebindRecordCountersignBytes(record);

  // Signatures are excluded from canonical bytes.
  assert.deepEqual(canonical1, canonical2);
  assert.ok(canonical1.byteLength > REBIND_RECORD_DOMAIN.length);
  assert.notDeepEqual(canonical1, countersign);
});
