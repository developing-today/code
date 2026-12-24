import { test } from "node:test";
import assert from "node:assert/strict";
import { RegistryRowCache, RegistryStampCheck, registryStamp } from "../src/registry-stamp.ts";
import type { RegistryBinding } from "../src/tenancy-registry.ts";

function makeBinding(bindingId: string): RegistryBinding {
  return {
    bindingId,
    bindingStatus: "active",
    accountState: "active",
    irohId: null,
    tenantState: "active",
    tenantJurisdiction: "us",
    tenantDatabaseId: "db-1",
    tenantBackend: "d1",
    tenantWorkerActivation: null,
  } as RegistryBinding;
}

test("RegistryStampCheck coalesces concurrent central reads and fences drop()", async () => {
  let now = 1_000;
  const checker = new RegistryStampCheck(10_000, () => now);
  const binding = makeBinding("b-1");
  const stamp = await registryStamp(binding);

  let reads = 0;
  let releaseRead!: () => void;
  const gate = new Promise<void>((resolve) => {
    releaseRead = resolve;
  });
  const read = async () => {
    reads++;
    await gate;
    return binding;
  };

  const p1 = checker.check(stamp, read);
  const p2 = checker.check(stamp, read);
  const p3 = checker.check(stamp, read);
  releaseRead();
  await Promise.all([p1, p2, p3]);
  assert.equal(reads, 1);

  // A drop() during an in-flight read prevents stale write-back.
  now += 20_000;
  let releaseStale!: () => void;
  const staleGate = new Promise<void>((resolve) => {
    releaseStale = resolve;
  });
  const inFlight = checker.check(stamp, async () => {
    reads++;
    await staleGate;
    return binding;
  });
  checker.drop();
  releaseStale();
  await inFlight;

  // Next check must still read fresh because drop() invalidated the earlier epoch.
  await checker.check(stamp, async () => {
    reads++;
    return binding;
  });
  assert.equal(reads, 3);
});

test("RegistryRowCache promotes hits in LRU order and reports telemetry stats", () => {
  let now = 1_000;
  const cache = new RegistryRowCache(2, () => now);
  const a = makeBinding("a");
  const b = makeBinding("b");
  const c = makeBinding("c");

  cache.set("a", a, "0".repeat(32));
  cache.set("b", b, "1".repeat(32));
  // Touch "a" so "b" becomes least recently used.
  assert.ok(cache.get("a", 5_000));
  cache.set("c", c, "2".repeat(32));

  assert.ok(cache.get("a", 5_000));
  assert.equal(cache.get("b", 5_000), null);
  now += 6_000;
  assert.equal(cache.get("c", 5_000), null);

  const stats = cache.stats();
  assert.equal(stats.hits, 2);
  assert.equal(stats.evictions, 1);
  assert.equal(stats.expirations, 1);
  assert.equal(stats.misses, 2);
});
