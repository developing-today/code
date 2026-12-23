// Scale, isolate-scoped directory caching, and telemetry tests for front-door-auth.ts.
import { test } from "node:test";
import assert from "node:assert/strict";
import { FailClosed } from "../src/routing.ts";
import {
  authenticateFrontDoor,
  cachedFrontDoorCallersFromEnv,
  clearFrontDoorCallerCache,
  frontDoorCallerCacheStats,
  StaticFrontDoorCallerDirectory,
} from "../src/front-door-auth.ts";

const BINDING_A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BINDING_B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const BINDING_C = "cccccccccccccccccccccccccccccccc";

test("StaticFrontDoorCallerDirectory tracks lookup hits, misses, and binding membership", () => {
  const dir = new StaticFrontDoorCallerDirectory([
    { token: "tok-a", caller: { bindingId: BINDING_A, jurisdiction: "us" } },
    { token: "tok-b", caller: { bindingId: BINDING_B, jurisdiction: "eu" } },
  ]);

  assert.equal(dir.size, 2);
  assert.equal(dir.hasBinding(BINDING_A), true);
  assert.equal(dir.hasBinding(BINDING_C), false);

  assert.equal(dir.resolve("tok-a")?.bindingId, BINDING_A);
  assert.equal(dir.resolve("unknown-token"), undefined);
  assert.equal(dir.resolve("tok-b")?.bindingId, BINDING_B);

  assert.deepEqual(dir.stats(), {
    entries: 2,
    lookups: 3,
    hits: 2,
    misses: 1,
  });
});

test("cachedFrontDoorCallersFromEnv reuses parsed directories, enforces LRU eviction, and never caches errors", () => {
  clearFrontDoorCallerCache();
  const payload1 = JSON.stringify([{ token: "t1", bindingId: BINDING_A, jurisdiction: "us" }]);
  const payload2 = JSON.stringify([{ token: "t2", bindingId: BINDING_B, jurisdiction: "eu" }]);
  const payload3 = JSON.stringify([{ token: "t3", bindingId: BINDING_C, jurisdiction: "us" }]);

  const d1 = cachedFrontDoorCallersFromEnv(payload1, { maxEntries: 2 });
  const d1Again = cachedFrontDoorCallersFromEnv(payload1, { maxEntries: 2 });
  assert.equal(d1, d1Again, "identical payload reuses cached directory instance");

  const d2 = cachedFrontDoorCallersFromEnv(payload2, { maxEntries: 2 });
  assert.notEqual(d1, d2);

  // Promote payload1 to MRU, then insert payload3 to evict payload2.
  assert.equal(cachedFrontDoorCallersFromEnv(payload1, { maxEntries: 2 }), d1);
  const d3 = cachedFrontDoorCallersFromEnv(payload3, { maxEntries: 2 });
  assert.notEqual(d3, d1);

  const stats = frontDoorCallerCacheStats();
  assert.equal(stats.entries, 2);
  assert.equal(stats.maxEntries, 2);
  assert.equal(stats.hits, 2);
  assert.equal(stats.misses, 3);
  assert.equal(stats.evictions, 1);

  // Malformed or unconfigured inputs still fail closed and do not pollute the cache.
  assert.throws(
    () => cachedFrontDoorCallersFromEnv("{not-json", { maxEntries: 2 }),
    (err: unknown) => err instanceof FailClosed && err.code === "front_door_auth_misconfigured",
  );
  assert.throws(
    () => cachedFrontDoorCallersFromEnv("", { maxEntries: 2 }),
    (err: unknown) => err instanceof FailClosed && err.code === "front_door_auth_unconfigured",
  );
  assert.throws(
    () => cachedFrontDoorCallersFromEnv(payload1, { maxEntries: 0 }),
    (err: unknown) => err instanceof FailClosed && err.code === "front_door_auth_misconfigured",
  );
  assert.equal(frontDoorCallerCacheStats().entries, 2);

  // Cached directory works seamlessly with authenticateFrontDoor.
  const req = new Request("https://example.test/ping", {
    headers: { authorization: "Bearer t1" },
  });
  const caller = authenticateFrontDoor(req, d1);
  assert.equal(caller.bindingId, BINDING_A);
  clearFrontDoorCallerCache();
});
