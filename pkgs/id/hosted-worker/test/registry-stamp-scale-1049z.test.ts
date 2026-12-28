import { test } from "node:test";
import assert from "node:assert/strict";
import {
  HDR_REGISTRY_CACHED,
  HDR_REGISTRY_DROP,
  HDR_REGISTRY_STAMP,
  HDR_REGISTRY_VERIFIED,
  REGISTRY_REPLAY_BODY_MAX,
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
    bindingId: "bind-001",
    bindingStatus: "active",
    accountState: "active",
    irohId: "a".repeat(64),
    tenantState: "active",
    tenantJurisdiction: "us",
    tenantDatabaseId: "db-001",
    tenantBackend: "d1",
    tenantWorkerActivation: "v1",
    ...overrides,
  };
}

test("registryStamp is deterministic, 32-hex, and sensitive to every binding fact", async () => {
  const base = sampleBinding();
  const s1 = await registryStamp(base);
  const s2 = await registryStamp(sampleBinding());
  assert.equal(s1, s2);
  assert.equal(isValidRegistryStamp(s1), true);
  assert.equal(isValidRegistryStamp(s1.toUpperCase()), false);
  assert.equal(isValidRegistryStamp("short"), false);

  const mutatedFields: Partial<RegistryBinding>[] = [
    { bindingStatus: "suspended" },
    { accountState: "export_only" },
    { tenantState: "migrating" },
    { tenantJurisdiction: "eu" },
    { tenantDatabaseId: "db-002" },
    { tenantWorkerActivation: "v2" },
  ];
  for (const patch of mutatedFields) {
    const mutated = await registryStamp(sampleBinding(patch));
    assert.notEqual(mutated, s1);
    assert.equal(isValidRegistryStamp(mutated), true);
  }
});

test("effectiveVerifyMaxAgeMs and registryCacheTtl enforce documented bounds", () => {
  assert.equal(HDR_REGISTRY_STAMP, "x-hosted-registry-stamp");
  assert.equal(HDR_REGISTRY_DROP, "x-hosted-registry-drop");
  assert.equal(HDR_REGISTRY_VERIFIED, "x-hosted-registry-verified");
  assert.equal(HDR_REGISTRY_CACHED, "x-hosted-registry-cached");
  assert.equal(REGISTRY_REPLAY_BODY_MAX, 1024 * 1024);

  assert.equal(effectiveVerifyMaxAgeMs(true, true), REGISTRY_WRITE_VERIFY_MAX_AGE_MS);
  assert.equal(effectiveVerifyMaxAgeMs(true, false), REGISTRY_VERIFY_MAX_AGE_MS);
  assert.equal(effectiveVerifyMaxAgeMs(false, true), REGISTRY_VERIFY_MAX_AGE_MS);
  assert.equal(effectiveVerifyMaxAgeMs(false, false), REGISTRY_VERIFY_MAX_AGE_MS);

  assert.equal(registryCacheTtl(undefined), 0);
  assert.equal(registryCacheTtl(""), 0);
  assert.equal(registryCacheTtl("  0 "), 0);
  assert.equal(registryCacheTtl("5000"), 5000);
  assert.equal(registryCacheTtl("3600000"), 3_600_000);

  for (const bad of ["-1", "3600001", "10.5", "abc"]) {
    assert.throws(
      () => registryCacheTtl(bad),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "invalid_registry_cache_ttl",
    );
  }
});

test("RegistryStampCheck coalesces concurrent reads, respects maxAgeMs, and fences drop()", async () => {
  let clock = 1_000;
  const checker = new RegistryStampCheck(10_000, () => clock);
  const stampA = await registryStamp(sampleBinding({ tenantWorkerActivation: "v1" }));
  const stampB = await registryStamp(sampleBinding({ tenantWorkerActivation: "v2" }));

  // Malformed stamp fails closed with 400 before touching central read.
  let reads = 0;
  await assert.rejects(
    () =>
      checker.checkStamp("not-a-stamp", async () => {
        reads++;
        return stampA;
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_registry_stamp",
  );
  assert.equal(reads, 0);

  // Concurrent callers coalesce onto a single central read.
  let releaseRead!: (val: string | null) => void;
  const gatedRead = () => {
    reads++;
    return new Promise<string | null>((resolve) => {
      releaseRead = resolve;
    });
  };
  const p1 = checker.checkStamp(stampA, gatedRead);
  const p2 = checker.checkStamp(stampA, gatedRead);
  const p3 = checker.checkStamp(stampA, gatedRead);
  assert.equal(reads, 1);
  releaseRead(stampA);
  await Promise.all([p1, p2, p3]);

  // Cached hit within maxAgeMs performs zero central reads.
  clock += 5_000;
  await checker.checkStamp(stampA, async () => {
    reads++;
    return stampA;
  });
  assert.equal(reads, 1);

  // Write on cached route with tighter maxAgeMs (1_000ms) forces reread.
  await assert.rejects(
    () =>
      checker.checkStamp(
        stampA,
        async () => {
          reads++;
          return stampB;
        },
        1_000,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "registry_stale",
  );
  assert.equal(reads, 2);

  // drop() clears verified stamp and bumps drop counter.
  checker.drop();
  assert.equal(checker.stats().drops, 1);
  await checker.checkStamp(stampB, async () => {
    reads++;
    return stampB;
  });
  assert.equal(reads, 3);
});

test("RegistryRowCache enforces LRU eviction, TTL expiration, hitRate, and pruneExpired at scale", async () => {
  let clock = 10_000;
  const cache = new RegistryRowCache(3, () => clock);
  assert.equal(cache.hitRate(), 0);

  const b1 = sampleBinding({ bindingId: "b1" });
  const b2 = sampleBinding({ bindingId: "b2" });
  const b3 = sampleBinding({ bindingId: "b3" });
  const b4 = sampleBinding({ bindingId: "b4" });
  const s = await registryStamp(b1);

  cache.set("b1", b1, s);
  cache.set("b2", b2, s);
  cache.set("b3", b3, s);

  // Promote b1 so b2 becomes least-recently-used.
  assert.notEqual(cache.get("b1", 5_000), null);
  cache.set("b4", b4, s);
  assert.equal(cache.size, 3);
  assert.equal(cache.get("b2", 5_000), null);
  assert.equal(cache.stats().evictions, 1);

  // Advance clock past TTL and sweep proactively.
  clock += 6_000;
  assert.equal(cache.pruneExpired(5_000), 3);
  assert.equal(cache.size, 0);
  assert.equal(cache.stats().expirations, 3);
  assert.ok(cache.hitRate() > 0 && cache.hitRate() < 1);
});
