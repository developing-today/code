import { test } from "node:test";
import assert from "node:assert/strict";
import {
  HDR_REGISTRY_CACHED,
  HDR_REGISTRY_DROP,
  HDR_REGISTRY_STAMP,
  REGISTRY_DROP_PATH,
  REGISTRY_REPLAY_BODY_MAX,
  REGISTRY_VERIFY_MAX_AGE_MS,
  REGISTRY_WRITE_VERIFY_MAX_AGE_MS,
  RegistryRowCache,
  RegistryStampCheck,
  registryCacheTtl,
  registryStamp,
} from "../src/registry-stamp.ts";
import { FailClosed } from "../src/routing.ts";
import type { RegistryBinding } from "../src/tenancy-registry.ts";

function makeBinding(overrides: Partial<RegistryBinding> = {}): RegistryBinding {
  return {
    bindingId: "bind-1946z",
    bindingStatus: "active",
    accountState: "active",
    irohId: "iroh-1",
    tenantState: "active",
    tenantJurisdiction: "us",
    tenantDatabaseId: "db-1",
    tenantBackend: "d1",
    tenantWorkerActivation: "enabled",
    ...overrides,
  } as RegistryBinding;
}

test("registryStamp is deterministic and sensitive to every routed binding fact", async () => {
  assert.equal(HDR_REGISTRY_STAMP, "x-hosted-registry-stamp");
  assert.equal(HDR_REGISTRY_DROP, "x-hosted-registry-drop");
  assert.equal(HDR_REGISTRY_CACHED, "x-hosted-registry-cached");
  assert.equal(REGISTRY_DROP_PATH, "/v1/registry/drop");
  assert.equal(REGISTRY_VERIFY_MAX_AGE_MS, 10_000);
  assert.equal(REGISTRY_WRITE_VERIFY_MAX_AGE_MS, 1_000);
  assert.equal(REGISTRY_REPLAY_BODY_MAX, 1024 * 1024);

  const base = makeBinding();
  const s1 = await registryStamp(base);
  const s2 = await registryStamp(makeBinding());
  assert.equal(s1, s2);
  assert.match(s1, /^[0-9a-f]{32}$/);

  const changedJurisdiction = await registryStamp(makeBinding({ tenantJurisdiction: "eu" }));
  const changedBackend = await registryStamp(makeBinding({ tenantBackend: "do" as never }));
  assert.notEqual(s1, changedJurisdiction);
  assert.notEqual(s1, changedBackend);
});

test("RegistryStampCheck coalesces concurrent misses, honors write maxAgeMs, and fences drop()", async () => {
  let nowMs = 1_000;
  let reads = 0;
  const binding = makeBinding();
  const stamp = await registryStamp(binding);
  const checker = new RegistryStampCheck(10_000, () => nowMs);

  // Malformed stamp fails closed with 400 before touching central read.
  await assert.rejects(
    () => checker.check("not-hex", async () => binding),
    (err: unknown) => err instanceof FailClosed && err.status === 400,
  );
  assert.equal(reads, 0);

  // Concurrent misses coalesce into one central read.
  let releaseRead!: () => void;
  const barrier = new Promise<void>((resolve) => {
    releaseRead = resolve;
  });
  const readFn = async () => {
    reads++;
    await barrier;
    return binding;
  };
  const p1 = checker.check(stamp, readFn);
  const p2 = checker.check(stamp, readFn);
  releaseRead();
  await Promise.all([p1, p2]);
  assert.equal(reads, 1);

  // Subsequent check within write maxAgeMs avoids another central read; past write maxAgeMs rereads.
  nowMs += 500;
  await checker.check(
    stamp,
    async () => {
      reads++;
      return binding;
    },
    REGISTRY_WRITE_VERIFY_MAX_AGE_MS,
  );
  assert.equal(reads, 1);

  nowMs += 600;
  await checker.check(
    stamp,
    async () => {
      reads++;
      return binding;
    },
    REGISTRY_WRITE_VERIFY_MAX_AGE_MS,
  );
  assert.equal(reads, 2);

  // drop() invalidates cached verification and stale stamp rejects with 409.
  checker.drop();
  const staleStamp = await registryStamp(makeBinding({ tenantState: "suspended" as never }));
  await assert.rejects(
    () =>
      checker.check(staleStamp, async () => {
        reads++;
        return binding;
      }),
    (err: unknown) => err instanceof FailClosed && err.status === 409,
  );
  assert.equal(reads, 3);
});

test("RegistryRowCache tracks LRU eviction, TTL expiration, and registryCacheTtl bounds", () => {
  let nowMs = 5_000;
  const cache = new RegistryRowCache(2, () => nowMs);
  const b1 = makeBinding({ bindingId: "b1" });
  const b2 = makeBinding({ bindingId: "b2" });
  const b3 = makeBinding({ bindingId: "b3" });

  cache.set("b1", b1, "0".repeat(32));
  cache.set("b2", b2, "1".repeat(32));
  // Promote b1 so b2 is evicted when b3 arrives.
  assert.notEqual(cache.get("b1", 1_000), null);
  cache.set("b3", b3, "2".repeat(32));
  assert.equal(cache.size, 2);
  assert.equal(cache.get("b2", 1_000), null);
  assert.notEqual(cache.get("b1", 1_000), null);

  // Advance past TTL to verify expiration counter.
  nowMs += 1_000;
  assert.equal(cache.get("b1", 1_000), null);
  const stats = cache.stats();
  assert.equal(stats.hits, 2);
  assert.equal(stats.evictions, 1);
  assert.equal(stats.expirations, 1);
  assert.equal(stats.maxEntries, 2);

  assert.equal(registryCacheTtl(undefined), 0);
  assert.equal(registryCacheTtl("   "), 0);
  assert.equal(registryCacheTtl("3600000"), 3_600_000);
  assert.throws(() => registryCacheTtl("3600001"), FailClosed);
  assert.throws(() => registryCacheTtl("-10"), FailClosed);
});
