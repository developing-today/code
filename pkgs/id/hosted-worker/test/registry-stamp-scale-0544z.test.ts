// Scale, coalescing, LRU/TTL cache, and staleness-fencing tests for
// registry-stamp (Refs #29625, Refs #30040, Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  HDR_REGISTRY_CACHED,
  HDR_REGISTRY_DROP,
  HDR_REGISTRY_STAMP,
  HDR_REGISTRY_VERIFIED,
  REGISTRY_DROP_PATH,
  REGISTRY_REPLAY_BODY_MAX,
  REGISTRY_STAMP_PATH,
  REGISTRY_VERIFY_MAX_AGE_MS,
  REGISTRY_WRITE_VERIFY_MAX_AGE_MS,
  RegistryRowCache,
  RegistryStampCheck,
  effectiveVerifyMaxAgeMs,
  isValidRegistryStamp,
  registryCacheTtl,
  registryStamp,
} from "../src/registry-stamp.ts";
import { FailClosed } from "../src/routing.ts";
import type { RegistryBinding } from "../src/tenancy-registry.ts";

function sampleBinding(overrides: Partial<RegistryBinding> = {}): RegistryBinding {
  return {
    bindingId: "bind-0544z-001",
    bindingStatus: "active",
    accountState: "active",
    irohId: "a".repeat(64),
    tenantState: "active",
    tenantJurisdiction: "us",
    tenantDatabaseId: "12345678-9abc-4def-8012-1234567890ab",
    tenantBackend: "d1",
    tenantWorkerActivation: null,
    ...overrides,
  };
}

test("registry-stamp constants, TTL parser, and fact-sensitive hashing match contract", async () => {
  assert.equal(HDR_REGISTRY_STAMP, "x-hosted-registry-stamp");
  assert.equal(HDR_REGISTRY_DROP, "x-hosted-registry-drop");
  assert.equal(HDR_REGISTRY_VERIFIED, "x-hosted-registry-verified");
  assert.equal(HDR_REGISTRY_CACHED, "x-hosted-registry-cached");
  assert.equal(REGISTRY_DROP_PATH, "/v1/registry/drop");
  assert.equal(REGISTRY_STAMP_PATH, "/v1/tenant/registry-stamp");
  assert.equal(REGISTRY_REPLAY_BODY_MAX, 1024 * 1024);

  assert.equal(effectiveVerifyMaxAgeMs(true, true), REGISTRY_WRITE_VERIFY_MAX_AGE_MS);
  assert.equal(effectiveVerifyMaxAgeMs(true, false), REGISTRY_VERIFY_MAX_AGE_MS);
  assert.equal(effectiveVerifyMaxAgeMs(false, true), REGISTRY_VERIFY_MAX_AGE_MS);

  assert.equal(registryCacheTtl(undefined), 0);
  assert.equal(registryCacheTtl("   "), 0);
  assert.equal(registryCacheTtl("0"), 0);
  assert.equal(registryCacheTtl("3600000"), 3_600_000);
  for (const bad of ["-1", "3600001", "10.5", "abc"]) {
    assert.throws(
      () => registryCacheTtl(bad),
      (err: unknown) => {
        assert.ok(err instanceof FailClosed);
        assert.equal(err.status, 503);
        assert.equal(err.code, "invalid_registry_cache_ttl");
        return true;
      },
    );
  }

  const base = sampleBinding();
  const s0 = await registryStamp(base);
  const sSame = await registryStamp(sampleBinding());
  assert.equal(s0, sSame);
  assert.equal(isValidRegistryStamp(s0), true);
  assert.equal(isValidRegistryStamp(s0.toUpperCase()), false);
  assert.equal(isValidRegistryStamp(s0.slice(0, 31)), false);

  // Changing any routed fact must change the stamp.
  const mutations: RegistryBinding[] = [
    sampleBinding({ bindingStatus: "revoked" }),
    sampleBinding({ accountState: "suspended" }),
    sampleBinding({ irohId: "b".repeat(64) }),
    sampleBinding({ tenantState: "export_only" }),
    sampleBinding({ tenantJurisdiction: "eu" }),
    sampleBinding({ tenantDatabaseId: null }),
    sampleBinding({ tenantBackend: "do" }),
  ];
  for (const mutated of mutations) {
    assert.notEqual(await registryStamp(mutated), s0);
  }
});

test("RegistryStampCheck coalesces concurrent misses, honors TTL/drop, and rejects stale stamps", async () => {
  let clock = 10_000;
  let reads = 0;
  const checker = new RegistryStampCheck(10_000, () => clock);
  const binding = sampleBinding();
  const stamp = await registryStamp(binding);

  await assert.rejects(
    () => checker.checkStamp("not-hex", async () => stamp),
    (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_registry_stamp",
  );

  // 25 concurrent cold checks coalesce onto a single central read.
  const readSlow = async (): Promise<string | null> => {
    reads += 1;
    await new Promise((resolve) => setTimeout(resolve, 10));
    return stamp;
  };
  await Promise.all(Array.from({ length: 25 }, () => checker.checkStamp(stamp, readSlow)));
  assert.equal(reads, 1);

  // Warm hit within maxAgeMs performs 0 central reads.
  clock += 5_000;
  await checker.checkStamp(stamp, readSlow);
  assert.equal(reads, 1);

  // Cached-write tighter maxAgeMs (1000ms) forces a fresh read.
  await checker.checkStamp(stamp, readSlow, REGISTRY_WRITE_VERIFY_MAX_AGE_MS);
  assert.equal(reads, 2);

  // drop() invalidates verified stamp and forces fresh read; mismatch throws 409 registry_stale.
  checker.drop();
  assert.equal(checker.stats().drops, 1);
  const otherStamp = await registryStamp(sampleBinding({ tenantState: "suspended" }));
  await assert.rejects(
    () => checker.checkStamp(stamp, async () => otherStamp),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "registry_stale",
  );
});

test("RegistryRowCache enforces LRU eviction, TTL expiration, proactive pruneExpired, and hitRate", async () => {
  let clock = 1_000;
  const cache = new RegistryRowCache(100, () => clock);
  const binding = sampleBinding();
  const stamp = await registryStamp(binding);

  assert.equal(cache.hitRate(), 0);
  for (let i = 0; i < 300; i += 1) {
    cache.set(`b-${i}`, binding, stamp);
    // Keep b-0 hot on every 50th insert while still in cache initially.
    if (i === 50) cache.get("b-0", 60_000);
  }
  assert.equal(cache.size, 100);
  assert.equal(cache.stats().evictions, 200);

  // Hot recent keys hit; ttlMs <= 0 always misses.
  assert.notEqual(cache.get("b-299", 60_000), null);
  assert.equal(cache.get("b-299", 0), null);

  // Advance clock past TTL and proactively prune all remaining entries.
  clock += 60_000;
  const pruned = cache.pruneExpired(60_000);
  assert.equal(pruned, 100);
  assert.equal(cache.size, 0);
  assert.equal(cache.stats().expirations, 100);
  assert.ok(cache.hitRate() > 0 && cache.hitRate() < 1);

  cache.set("b-fresh", binding, stamp);
  cache.clear();
  assert.equal(cache.size, 0);
});
