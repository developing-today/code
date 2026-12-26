import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  REGISTRY_VERIFY_MAX_AGE_MS,
  REGISTRY_WRITE_VERIFY_MAX_AGE_MS,
  RegistryRowCache,
  RegistryStampCheck,
  effectiveVerifyMaxAgeMs,
  isValidRegistryStamp,
  registryCacheTtl,
  registryStamp,
} from "../src/registry-stamp.ts";
import type { RegistryBinding } from "../src/tenancy-registry.ts";
import { FailClosed } from "../src/routing.ts";

function sampleBinding(overrides: Partial<RegistryBinding> = {}): RegistryBinding {
  return {
    bindingId: "bind-001",
    bindingStatus: "active",
    accountState: "active",
    irohId: "a".repeat(64),
    tenantState: "ready",
    tenantJurisdiction: "default",
    tenantDatabaseId: "db-1",
    tenantBackend: "d1",
    tenantWorkerActivation: null,
    ...overrides,
  } as RegistryBinding;
}

describe("registry-stamp scale & hardening (2207z)", () => {
  it("validates stamp syntax, write/cache max-age, TTL bounds, and routing-fact sensitivity", async () => {
    assert.equal(isValidRegistryStamp("0123456789abcdef0123456789abcdef"), true);
    assert.equal(isValidRegistryStamp("0123456789ABCDEF0123456789abcdef"), false);
    assert.equal(isValidRegistryStamp("short"), false);

    assert.equal(effectiveVerifyMaxAgeMs(true, true), REGISTRY_WRITE_VERIFY_MAX_AGE_MS);
    assert.equal(effectiveVerifyMaxAgeMs(true, false), REGISTRY_VERIFY_MAX_AGE_MS);
    assert.equal(effectiveVerifyMaxAgeMs(false, true), REGISTRY_VERIFY_MAX_AGE_MS);

    assert.equal(registryCacheTtl(undefined), 0);
    assert.equal(registryCacheTtl("   "), 0);
    assert.equal(registryCacheTtl("0"), 0);
    assert.equal(registryCacheTtl("60000"), 60_000);
    assert.equal(registryCacheTtl("3600000"), 3_600_000);
    assert.throws(
      () => registryCacheTtl("3600001"),
      (e: unknown) => e instanceof FailClosed && e.status === 503 && e.code === "invalid_registry_cache_ttl",
    );
    assert.throws(
      () => registryCacheTtl("-5"),
      (e: unknown) => e instanceof FailClosed && e.status === 503 && e.code === "invalid_registry_cache_ttl",
    );

    const s1 = await registryStamp(sampleBinding());
    const s2 = await registryStamp(sampleBinding());
    const s3 = await registryStamp(sampleBinding({ accountState: "suspended" } as Partial<RegistryBinding>));
    assert.equal(isValidRegistryStamp(s1), true);
    assert.equal(s1, s2);
    assert.notEqual(s1, s3);
  });

  it("coalesces concurrent RegistryStampCheck misses and fences drop() epochs", async () => {
    let now = 1_000;
    const checker = new RegistryStampCheck(10_000, () => now);
    const stampA = "a".repeat(32);
    const stampB = "b".repeat(32);

    await assert.rejects(
      () => checker.checkStamp("not-hex", async () => stampA),
      (e: unknown) => e instanceof FailClosed && e.status === 400 && e.code === "invalid_registry_stamp",
    );

    let reads = 0;
    let releaseRead!: (v: string | null) => void;
    const slowRead = () => {
      reads += 1;
      return new Promise<string | null>((resolve) => {
        releaseRead = resolve;
      });
    };

    const p1 = checker.checkStamp(stampA, slowRead);
    const p2 = checker.checkStamp(stampA, slowRead);
    assert.equal(reads, 1);
    releaseRead(stampA);
    await Promise.all([p1, p2]);

    // Warm hit within maxAgeMs performs zero central reads
    now = 5_000;
    await checker.checkStamp(stampA, async () => {
      reads += 1;
      return stampA;
    });
    assert.equal(reads, 1);

    // Mismatched fresh stamp refuses with 409 registry_stale
    checker.drop();
    assert.equal(checker.stats().drops, 1);
    await assert.rejects(
      () => checker.checkStamp(stampA, async () => stampB),
      (e: unknown) => e instanceof FailClosed && e.status === 409 && e.code === "registry_stale",
    );
  });

  it("maintains LRU promotion, TTL expiration, and pruning across 2,000-entry RegistryRowCache churn", () => {
    let now = 10_000;
    const cache = new RegistryRowCache(500, () => now);
    const binding = sampleBinding();
    const stamp = "c".repeat(32);

    assert.equal(cache.hitRate(), 0);
    for (let i = 0; i < 2000; i += 1) {
      cache.set(`b-${i}`, binding, stamp);
    }
    assert.equal(cache.size, 500);
    assert.equal(cache.stats().evictions, 1500);

    // Promote oldest surviving entry b-1500 so it survives one more eviction
    assert.ok(cache.get("b-1500", 5_000) !== null);
    cache.set("b-extra", binding, stamp);
    assert.ok(cache.get("b-1500", 5_000) !== null);
    assert.equal(cache.get("b-1501", 5_000), null);

    // Advance clock past TTL and prune proactively
    now = 20_000;
    const pruned = cache.pruneExpired(5_000);
    assert.equal(pruned, 500);
    assert.equal(cache.size, 0);
    assert.equal(cache.stats().expirations, 500);
  });
});
