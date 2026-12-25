// Scale, LRU cache eviction, telemetry, and fail-closed hardening tests for front-door-auth
// (Refs #15479, Refs #20785).

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  authenticateFrontDoor,
  cachedFrontDoorCallersFromEnv,
  clearFrontDoorCallerCache,
  DEFAULT_FRONT_DOOR_CALLER_CACHE_LIMIT,
  frontDoorCallerCacheStats,
  frontDoorCallersFromEnv,
  StaticFrontDoorCallerDirectory,
} from "../src/front-door-auth.ts";
import { FailClosed } from "../src/routing.ts";

function payloadFor(count: number, prefix: string): string {
  const jurisdictions = ["us", "eu", "fedramp"] as const;
  const records = Array.from({ length: count }, (_, i) => ({
    token: `${prefix}-tok-${i}`,
    bindingId: i.toString(16).padStart(32, "0"),
    jurisdiction: jurisdictions[i % jurisdictions.length],
    ...(i % 2 === 0 ? { irohId: i.toString(16).padStart(64, "a") } : {}),
    ...(i % 3 === 0 ? { clientSideEncryption: true } : {}),
  }));
  return JSON.stringify(records);
}

test("StaticFrontDoorCallerDirectory tracks exact lookup/hit/miss telemetry across 200 callers", () => {
  const raw = payloadFor(200, "dir");
  const directory = frontDoorCallersFromEnv(raw) as StaticFrontDoorCallerDirectory;
  assert.equal(directory.size, 200);
  assert.equal(directory.hasBinding((199).toString(16).padStart(32, "0")), true);
  assert.equal(directory.hasBinding("ff".repeat(16)), false);

  for (let i = 0; i < 200; i++) {
    const resolved = directory.resolve(`dir-tok-${i}`);
    assert.ok(resolved);
    assert.equal(resolved.bindingId, i.toString(16).padStart(32, "0"));
  }
  for (let i = 0; i < 25; i++) {
    assert.equal(directory.resolve(`unknown-tok-${i}`), undefined);
  }

  assert.deepEqual(directory.stats(), {
    entries: 200,
    lookups: 225,
    hits: 200,
    misses: 25,
  });
});

test("cachedFrontDoorCallersFromEnv enforces LRU eviction order and accurate cache telemetry", () => {
  clearFrontDoorCallerCache();
  assert.equal(DEFAULT_FRONT_DOOR_CALLER_CACHE_LIMIT, 16);
  assert.deepEqual(frontDoorCallerCacheStats(), {
    entries: 0,
    maxEntries: 16,
    hits: 0,
    misses: 0,
    evictions: 0,
  });

  const p1 = payloadFor(2, "p1");
  const p2 = payloadFor(2, "p2");
  const p3 = payloadFor(2, "p3");
  const p4 = payloadFor(2, "p4");

  const d1 = cachedFrontDoorCallersFromEnv(p1, { maxEntries: 3 });
  const d2 = cachedFrontDoorCallersFromEnv(p2, { maxEntries: 3 });
  const d3 = cachedFrontDoorCallersFromEnv(p3, { maxEntries: 3 });

  // Touch p1 so p2 becomes least-recently-used.
  assert.equal(cachedFrontDoorCallersFromEnv(p1, { maxEntries: 3 }), d1);

  // Inserting p4 must evict p2, keeping p1, p3, p4 warm.
  const d4 = cachedFrontDoorCallersFromEnv(p4, { maxEntries: 3 });
  assert.notEqual(d4, d2);
  assert.equal(cachedFrontDoorCallersFromEnv(p1, { maxEntries: 3 }), d1);
  assert.equal(cachedFrontDoorCallersFromEnv(p3, { maxEntries: 3 }), d3);
  assert.equal(cachedFrontDoorCallersFromEnv(p4, { maxEntries: 3 }), d4);

  const stats = frontDoorCallerCacheStats();
  assert.equal(stats.entries, 3);
  assert.equal(stats.maxEntries, 3);
  assert.equal(stats.hits, 4);
  assert.equal(stats.misses, 4);
  assert.equal(stats.evictions, 1);

  // Re-requesting evicted p2 causes a fresh miss + another eviction.
  const d2Reloaded = cachedFrontDoorCallersFromEnv(p2, { maxEntries: 3 });
  assert.notEqual(d2Reloaded, d2);
  assert.equal(frontDoorCallerCacheStats().evictions, 2);

  clearFrontDoorCallerCache();
});

test("frontDoorCallersFromEnv and cachedFrontDoorCallersFromEnv fail closed on bad configs without poisoning cache", () => {
  clearFrontDoorCallerCache();
  const valid = payloadFor(1, "ok");
  const warm = cachedFrontDoorCallersFromEnv(valid, { maxEntries: 4 });

  assert.throws(
    () => cachedFrontDoorCallersFromEnv(valid, { maxEntries: 0 }),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "front_door_auth_misconfigured",
  );
  assert.throws(
    () => cachedFrontDoorCallersFromEnv(undefined),
    (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "front_door_auth_unconfigured",
  );

  const malformed = [
    "[]",
    '[{"token":"","bindingId":"' + "a".repeat(32) + '","jurisdiction":"us"}]',
    JSON.stringify([
      { token: "dup", bindingId: "a".repeat(32), jurisdiction: "us" },
      { token: "dup", bindingId: "b".repeat(32), jurisdiction: "eu" },
    ]),
    JSON.stringify([{ token: "t1", bindingId: "a".repeat(32), jurisdiction: "us", irohId: "not-hex" }]),
    JSON.stringify([{ token: "t1", bindingId: "a".repeat(32), jurisdiction: "us", clientSideEncryption: "yes" }]),
  ];
  for (const bad of malformed) {
    assert.throws(
      () => cachedFrontDoorCallersFromEnv(bad, { maxEntries: 4 }),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "front_door_auth_misconfigured",
    );
  }

  // Previously cached valid directory remains intact.
  assert.equal(cachedFrontDoorCallersFromEnv(valid, { maxEntries: 4 }), warm);
  clearFrontDoorCallerCache();
});

test("authenticateFrontDoor enforces 401 for missing/bad bearer and 403 for mismatched routing headers", () => {
  const bindingId = "12".repeat(16);
  const directory = frontDoorCallersFromEnv(
    JSON.stringify([{ token: "live-token", bindingId, jurisdiction: "eu" }]),
  );

  assert.throws(
    () => authenticateFrontDoor(new Request("https://hosted.example/v1/state"), directory),
    (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "unauthenticated_caller",
  );
  assert.throws(
    () =>
      authenticateFrontDoor(
        new Request("https://hosted.example/v1/state", { headers: { authorization: "Bearer wrong-token" } }),
        directory,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "invalid_caller_credential",
  );
  assert.throws(
    () =>
      authenticateFrontDoor(
        new Request("https://hosted.example/v1/state", {
          headers: { authorization: "Bearer live-token", "x-binding-id": "34".repeat(16) },
        }),
        directory,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "caller_binding_mismatch",
  );
  assert.throws(
    () =>
      authenticateFrontDoor(
        new Request("https://hosted.example/v1/state", {
          headers: { authorization: "Bearer live-token", "x-jurisdiction": "us" },
        }),
        directory,
      ),
    (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "caller_jurisdiction_mismatch",
  );

  const ok = authenticateFrontDoor(
    new Request("https://hosted.example/v1/state", {
      headers: {
        authorization: "Bearer live-token",
        "x-binding-id": bindingId,
        "x-jurisdiction": "eu",
      },
    }),
    directory,
  );
  assert.deepEqual(ok, { bindingId, jurisdiction: "eu" });
});
