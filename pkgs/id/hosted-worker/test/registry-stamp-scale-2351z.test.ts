// Scale, single-flight coalescing, drop fencing, and LRU cache tests for registry-stamp
// (Refs #29625, Refs #30040, Refs #30203, Refs #20785).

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
  registryCacheTtl,
  registryStamp,
} from "../src/registry-stamp.ts";
import { FailClosed } from "../src/routing.ts";
import type { RegistryBinding } from "../src/tenancy-registry.ts";

function sampleBinding(overrides: Partial<RegistryBinding> = {}): RegistryBinding {
  return {
    bindingId: "aa".repeat(16),
    bindingStatus: "active",
    accountState: "active",
    tenantState: "active",
    tenantJurisdiction: "us",
    tenantBackend: "d1",
    tenantDatabaseId: "11111111-2222-4333-8444-555555555555",
    ...overrides,
  };
}

test("registryStamp is deterministic 32-hex and sensitive to every RegistryBinding field", async () => {
  assert.equal(HDR_REGISTRY_STAMP, "x-hosted-registry-stamp");
  assert.equal(HDR_REGISTRY_DROP, "x-hosted-registry-drop");
  assert.equal(HDR_REGISTRY_VERIFIED, "x-hosted-registry-verified");
  assert.equal(HDR_REGISTRY_CACHED, "x-hosted-registry-cached");
  assert.equal(REGISTRY_VERIFY_MAX_AGE_MS, 10_000);
  assert.equal(REGISTRY_WRITE_VERIFY_MAX_AGE_MS, 1_000);
  assert.equal(REGISTRY_REPLAY_BODY_MAX, 1024 * 1024);

  const base = sampleBinding();
  const s0 = await registryStamp(base);
  assert.match(s0, /^[0-9a-f]{32}$/);
  assert.equal(await registryStamp(base), s0);

  const variants = [
    sampleBinding({ bindingId: "bb".repeat(16) }),
    sampleBinding({ bindingStatus: "revoked" }),
    sampleBinding({ accountState: "suspended" }),
    sampleBinding({ irohId: "99".repeat(32) }),
    sampleBinding({ tenantState: "export_only" }),
    sampleBinding({ tenantJurisdiction: "eu" }),
    sampleBinding({ tenantDatabaseId: "22222222-2222-4333-8444-555555555555" }),
    sampleBinding({ tenantBackend: "do" }),
  ];
  for (const variant of variants) {
    assert.notEqual(await registryStamp(variant), s0);
  }
});

test("RegistryStampCheck coalesces 50 concurrent cold misses into one read and fences drop()", async () => {
  let clock = 1_000_000;
  let reads = 0;
  const check = new RegistryStampCheck(10_000, () => clock);
  const stampA = await registryStamp(sampleBinding({ bindingId: "a1".repeat(16) }));
  const stampB = await registryStamp(sampleBinding({ bindingId: "b2".repeat(16) }));

  let releaseFirst!: (v: string | null) => void;
  const firstRead = new Promise<string | null>((resolve) => {
    releaseFirst = resolve;
  });

  const batch = Array.from({ length: 50 }, () =>
    check.checkStamp(stampA, async () => {
      reads++;
      return firstRead;
    }),
  );
  releaseFirst(stampA);
  await Promise.all(batch);
  assert.equal(reads, 1);

  // Within read maxAgeMs, cached stamp serves with zero central reads.
  clock += 5_000;
  await check.checkStamp(stampA, async () => {
    reads++;
    return stampA;
  });
  assert.equal(reads, 1);

  // Tighter write maxAgeMs forces a central reread even while read maxAgeMs is still warm.
  await check.checkStamp(
    stampA,
    async () => {
      reads++;
      return stampA;
    },
    1_000,
  );
  assert.equal(reads, 2);

  // drop() during an in-flight read fences stale completion from repopulating verified cache.
  let releaseInflight!: (v: string | null) => void;
  const inflightRead = new Promise<string | null>((resolve) => {
    releaseInflight = resolve;
  });
  check.drop();
  const pending = check.checkStamp(stampA, async () => {
    reads++;
    return inflightRead;
  });
  check.drop();
  releaseInflight(stampA);
  await pending;
  assert.equal(reads, 3);

  // Because drop() bumped epoch before completion, next check must reread fresh stampB.
  await assert.rejects(
    check.checkStamp(stampA, async () => {
      reads++;
      return stampB;
    }),
    (err: unknown) => err instanceof FailClosed && err.status === 409 && err.code === "registry_stale",
  );
  assert.equal(reads, 4);

  // Malformed stamp fails closed with 400 before touching read().
  await assert.rejects(
    check.checkStamp("not-32-hex", async () => {
      reads++;
      return stampB;
    }),
    (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_registry_stamp",
  );
  assert.equal(reads, 4);
});

test("RegistryRowCache tracks LRU eviction, TTL expiration, and registryCacheTtl bounds", async () => {
  let clock = 500_000;
  const cache = new RegistryRowCache(3, () => clock);
  const b1 = sampleBinding({ bindingId: "01".repeat(16) });
  const b2 = sampleBinding({ bindingId: "02".repeat(16) });
  const b3 = sampleBinding({ bindingId: "03".repeat(16) });
  const b4 = sampleBinding({ bindingId: "04".repeat(16) });

  cache.set(b1.bindingId, b1, "1".repeat(32));
  cache.set(b2.bindingId, b2, "2".repeat(32));
  cache.set(b3.bindingId, b3, "3".repeat(32));

  // Promote b1 so b2 becomes least-recently-used.
  assert.equal(cache.get(b1.bindingId, 5_000)?.stamp, "1".repeat(32));
  cache.set(b4.bindingId, b4, "4".repeat(32));
  assert.equal(cache.size, 3);
  assert.equal(cache.get(b2.bindingId, 5_000), null);
  assert.equal(cache.get(b1.bindingId, 5_000)?.stamp, "1".repeat(32));

  // Expire remaining entries via TTL.
  clock += 5_000;
  assert.equal(cache.get(b1.bindingId, 5_000), null);
  assert.equal(cache.get(b3.bindingId, 5_000), null);
  assert.equal(cache.get(b4.bindingId, 0), null);

  assert.deepEqual(cache.stats(), {
    hits: 2,
    misses: 4,
    evictions: 1,
    expirations: 2,
    size: 1,
    maxEntries: 3,
  });

  assert.equal(registryCacheTtl(undefined), 0);
  assert.equal(registryCacheTtl("   "), 0);
  assert.equal(registryCacheTtl("0"), 0);
  assert.equal(registryCacheTtl("3600000"), 3_600_000);
  for (const bad of ["-1", "1.5", "3600001", "abc"]) {
    assert.throws(
      () => registryCacheTtl(bad),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "invalid_registry_cache_ttl",
    );
  }
});
