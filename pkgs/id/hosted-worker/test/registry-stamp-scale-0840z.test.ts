import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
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
import type { RegistryBinding } from "../src/tenancy-registry.ts";
import { FailClosed } from "../src/routing.ts";

function sampleBinding(overrides: Partial<RegistryBinding> = {}): RegistryBinding {
  return {
    bindingId: "bind-0840z",
    bindingStatus: "active",
    accountState: "active",
    irohId: "iroh-abc",
    tenantJurisdiction: "us",
    tenantDatabaseId: "db-1",
    tenantBackend: "do_sqlite",
    tenantState: "active",
    tenantWorkerActivation: null,
    ...overrides,
  };
}

describe("registry-stamp: stamp format, hashing, verify age, and TTL parsing", () => {
  it("validates canonical 32-char lowercase hex stamps and computes stable hashes", async () => {
    const a = await registryStamp(sampleBinding());
    const b = await registryStamp(sampleBinding());
    const c = await registryStamp(sampleBinding({ tenantState: "suspended" }));
    assert.equal(isValidRegistryStamp(a), true);
    assert.equal(a, b);
    assert.notEqual(a, c);
    assert.equal(isValidRegistryStamp(a.toUpperCase()), false);
    assert.equal(isValidRegistryStamp("short"), false);
  });

  it("uses shorter write verify max-age only when both write and cached route are true", () => {
    assert.equal(REGISTRY_VERIFY_MAX_AGE_MS, 10_000);
    assert.equal(REGISTRY_WRITE_VERIFY_MAX_AGE_MS, 1_000);
    assert.equal(REGISTRY_REPLAY_BODY_MAX, 1024 * 1024);
    assert.equal(effectiveVerifyMaxAgeMs(true, true), REGISTRY_WRITE_VERIFY_MAX_AGE_MS);
    assert.equal(effectiveVerifyMaxAgeMs(true, false), REGISTRY_VERIFY_MAX_AGE_MS);
    assert.equal(effectiveVerifyMaxAgeMs(false, true), REGISTRY_VERIFY_MAX_AGE_MS);
    assert.equal(effectiveVerifyMaxAgeMs(false, false), REGISTRY_VERIFY_MAX_AGE_MS);
  });

  it("parses REGISTRY_CACHE_TTL_MS within [0, 3_600_000] and fails closed otherwise", () => {
    assert.equal(registryCacheTtl(undefined), 0);
    assert.equal(registryCacheTtl("   "), 0);
    assert.equal(registryCacheTtl("0"), 0);
    assert.equal(registryCacheTtl("3600000"), 3_600_000);
    assert.throws(
      () => registryCacheTtl("3600001"),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "invalid_registry_cache_ttl",
    );
    assert.throws(
      () => registryCacheTtl("-5"),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "invalid_registry_cache_ttl",
    );
  });
});

describe("registry-stamp: RegistryStampCheck coalescing and drop fencing", () => {
  it("coalesces concurrent misses into a single central read and serves cached hits until expiry", async () => {
    let now = 1_000;
    let reads = 0;
    const stamp = "0123456789abcdef0123456789abcdef";
    const checker = new RegistryStampCheck(5_000, () => now);

    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const readStamp = async (): Promise<string | null> => {
      reads++;
      await gate;
      return stamp;
    };

    const p1 = checker.checkStamp(stamp, readStamp);
    const p2 = checker.checkStamp(stamp, readStamp);
    release();
    await Promise.all([p1, p2]);
    assert.equal(reads, 1);

    now += 4_999;
    await checker.checkStamp(stamp, async () => {
      reads++;
      return stamp;
    });
    assert.equal(reads, 1);

    now += 1;
    await checker.checkStamp(stamp, async () => {
      reads++;
      return stamp;
    });
    assert.equal(reads, 2);
  });

  it("rejects malformed stamps with 400, mismatches with 409, and fences in-flight reads on drop()", async () => {
    let now = 1_000;
    const stamp = "abcdef0123456789abcdef0123456789";
    const checker = new RegistryStampCheck(5_000, () => now);

    await assert.rejects(
      () => checker.checkStamp("not-hex", async () => stamp),
      (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_registry_stamp",
    );
    await assert.rejects(
      () => checker.checkStamp(stamp, async () => "ffffffffffffffffffffffffffffffff"),
      (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "registry_stale",
    );

    checker.drop();
    assert.equal(checker.stats().drops, 1);
  });
});

describe("registry-stamp: RegistryRowCache LRU eviction, TTL expiration, and pruning", () => {
  it("promotes hot entries on get, evicts LRU at capacity, and prunes expired rows", () => {
    let now = 10_000;
    const cache = new RegistryRowCache(2, () => now);
    const b1 = sampleBinding({ bindingId: "b1" });
    const b2 = sampleBinding({ bindingId: "b2" });
    const b3 = sampleBinding({ bindingId: "b3" });

    cache.set("b1", b1, "11111111111111111111111111111111");
    cache.set("b2", b2, "22222222222222222222222222222222");
    assert.ok(cache.get("b1", 5_000) !== null);

    // Inserting b3 should evict b2 (least recently used), keeping b1.
    cache.set("b3", b3, "33333333333333333333333333333333");
    assert.equal(cache.size, 2);
    assert.equal(cache.get("b2", 5_000), null);
    assert.ok(cache.get("b1", 5_000) !== null);
    assert.equal(cache.stats().evictions, 1);

    now += 6_000;
    const pruned = cache.pruneExpired(5_000);
    assert.equal(pruned, 2);
    assert.equal(cache.size, 0);
    assert.equal(cache.stats().expirations, 2);
    assert.ok(cache.hitRate() > 0 && cache.hitRate() <= 1);
  });
});
