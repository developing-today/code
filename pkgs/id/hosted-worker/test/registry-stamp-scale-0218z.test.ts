import test from "node:test";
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
import { isFailClosed } from "../src/routing.ts";
import type { RegistryBinding } from "../src/tenancy-registry.ts";

function makeBinding(overrides: Partial<RegistryBinding> = {}): RegistryBinding {
  return {
    bindingId: "0123456789abcdef0123456789abcdef",
    bindingStatus: "active",
    accountState: "active",
    irohId: "iroh-key-1",
    tenantState: "active",
    tenantJurisdiction: "us",
    tenantDatabaseId: "db-1",
    tenantBackend: "d1",
    tenantWorkerActivation: null,
    ...overrides,
  };
}

test("registryStamp is deterministic and sensitive to any routed fact", async () => {
  const b1 = makeBinding();
  const s1 = await registryStamp(b1);
  const s2 = await registryStamp(makeBinding());
  const s3 = await registryStamp(makeBinding({ tenantState: "export_only" }));

  assert.equal(isValidRegistryStamp(s1), true);
  assert.equal(s1, s2);
  assert.notEqual(s1, s3);
  assert.equal(isValidRegistryStamp("NOT_HEX"), false);
  assert.equal(effectiveVerifyMaxAgeMs(false, true), REGISTRY_VERIFY_MAX_AGE_MS);
  assert.equal(effectiveVerifyMaxAgeMs(true, false), REGISTRY_VERIFY_MAX_AGE_MS);
  assert.equal(effectiveVerifyMaxAgeMs(true, true), REGISTRY_WRITE_VERIFY_MAX_AGE_MS);
});

test("RegistryStampCheck coalesces concurrent misses, honors drop fencing, and rejects stale stamps", async () => {
  let clock = 1_000;
  const checker = new RegistryStampCheck(10_000, () => clock);
  const stampA = await registryStamp(makeBinding());
  const stampB = await registryStamp(makeBinding({ accountState: "suspended" }));

  let reads = 0;
  let releaseRead!: () => void;
  const barrier = new Promise<void>((resolve) => {
    releaseRead = resolve;
  });

  const p1 = checker.checkStamp(stampA, async () => {
    reads++;
    await barrier;
    return stampA;
  });
  const p2 = checker.checkStamp(stampA, async () => {
    reads++;
    return stampA;
  });
  releaseRead();
  await Promise.all([p1, p2]);
  assert.equal(reads, 1);

  // Within maxAgeMs, verified stamp does not re-read central row.
  clock += 5_000;
  await checker.checkStamp(stampA, async () => {
    reads++;
    return stampB;
  });
  assert.equal(reads, 1);

  // drop() invalidates verified stamp so stale stampA is refused with 409 registry_stale.
  checker.drop();
  await assert.rejects(
    () =>
      checker.checkStamp(stampA, async () => {
        reads++;
        return stampB;
      }),
    (err: unknown) => isFailClosed(err) && err.status === 409 && err.code === "registry_stale",
  );
  assert.equal(reads, 2);

  await assert.rejects(
    () => checker.checkStamp("bad-stamp", async () => stampA),
    (err: unknown) => isFailClosed(err) && err.status === 400 && err.code === "invalid_registry_stamp",
  );
});

test("RegistryRowCache enforces bounded LRU eviction, TTL expiration, pruneExpired, and TTL parsing", () => {
  let clock = 10_000;
  const cache = new RegistryRowCache(3, () => clock);
  const b = makeBinding();

  cache.set("k1", b, "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
  cache.set("k2", b, "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
  cache.set("k3", b, "cccccccccccccccccccccccccccccccc");
  // Touch k1 so k2 becomes LRU.
  assert.notEqual(cache.get("k1", 5_000), null);
  cache.set("k4", b, "dddddddddddddddddddddddddddddddd");

  assert.equal(cache.size, 3);
  assert.equal(cache.get("k2", 5_000), null);
  assert.notEqual(cache.get("k1", 5_000), null);
  assert.equal(cache.stats().evictions, 1);

  clock += 6_000;
  assert.equal(cache.pruneExpired(5_000), 3);
  assert.equal(cache.size, 0);
  assert.ok(cache.stats().expirations >= 3);
  assert.ok(cache.hitRate() > 0 && cache.hitRate() <= 1);

  assert.equal(registryCacheTtl(undefined), 0);
  assert.equal(registryCacheTtl("  "), 0);
  assert.equal(registryCacheTtl("3600000"), 3_600_000);
  assert.throws(
    () => registryCacheTtl("3600001"),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "invalid_registry_cache_ttl",
  );
  assert.throws(
    () => registryCacheTtl("-5"),
    (err: unknown) => isFailClosed(err) && err.status === 503 && err.code === "invalid_registry_cache_ttl",
  );
});
