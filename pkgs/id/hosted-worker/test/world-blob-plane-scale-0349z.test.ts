// Multi-jurisdiction isolation, world-name validation, HMAC capability tamper
// detection, and batch scale tests for world-blob-plane (Refs #5199).

import assert from "node:assert/strict";
import { test } from "node:test";
import { FailClosed } from "../src/routing.ts";
import {
  WORLD_BLOBS_BINDING_FOR_JURISDICTION,
  mintWorldBlobReadCapability,
  verifyWorldBlobReadCapability,
  worldBlobObjectKey,
  worldBlobsBindingFor,
  type WorldBlobBucket,
  type WorldBlobOwner,
  type WorldBlobsEnv,
} from "../src/world-blob-plane.ts";

const KEY_A = new Uint8Array(32).fill(0x3a);
const KEY_B = new Uint8Array(32).fill(0x7c);
const CONTENT_1 = "1".repeat(64);
const CONTENT_2 = "2".repeat(64);
const NOW = "2026-12-26T03:49:00.000Z";
const EXPIRES = "2026-12-26T04:49:00.000Z";

function fakeBucket(): WorldBlobBucket {
  return {
    async get() {
      return null;
    },
    async put() {
      return undefined;
    },
    async delete() {
      return undefined;
    },
    async list() {
      return { objects: [], truncated: false };
    },
  };
}

function assertFailClosed(fn: () => unknown, status: number, code: string): void {
  assert.throws(fn, (err: unknown) => {
    assert.ok(err instanceof FailClosed);
    assert.equal(err.status, status);
    assert.equal(err.code, code);
    return true;
  });
}

async function assertFailClosedAsync(
  fn: () => Promise<unknown>,
  status: number,
  code: string,
): Promise<void> {
  await assert.rejects(fn, (err: unknown) => {
    assert.ok(err instanceof FailClosed);
    assert.equal(err.status, status);
    assert.equal(err.code, code);
    return true;
  });
}

test("worldBlobsBindingFor routes all three jurisdictions and fails closed on missing or invalid buckets", () => {
  assert.deepEqual(WORLD_BLOBS_BINDING_FOR_JURISDICTION, {
    us: "WORLD_BLOBS_US",
    eu: "WORLD_BLOBS_EU",
    fedramp: "WORLD_BLOBS_FEDRAMP",
  });

  const us = fakeBucket();
  const eu = fakeBucket();
  const fedramp = fakeBucket();
  const env: WorldBlobsEnv = {
    WORLD_BLOBS_US: us,
    WORLD_BLOBS_EU: eu,
    WORLD_BLOBS_FEDRAMP: fedramp,
  };

  assert.equal(worldBlobsBindingFor(env, { jurisdiction: "us", name: "w1" }), us);
  assert.equal(worldBlobsBindingFor(env, { jurisdiction: "eu", name: "w1" }), eu);
  assert.equal(worldBlobsBindingFor(env, { jurisdiction: "fedramp", name: "w1" }), fedramp);

  // Missing binding fails closed with 503 world_blobs_unavailable.
  assertFailClosed(
    () => worldBlobsBindingFor({ WORLD_BLOBS_US: us }, { jurisdiction: "fedramp", name: "w1" }),
    503,
    "world_blobs_unavailable",
  );

  // Bucket missing .list method fails closed with 503.
  const broken = { get: us.get, put: us.put, delete: us.delete } as unknown as WorldBlobBucket;
  assertFailClosed(
    () => worldBlobsBindingFor({ WORLD_BLOBS_EU: broken }, { jurisdiction: "eu", name: "w1" }),
    503,
    "world_blobs_unavailable",
  );
});

test("worldBlobObjectKey validates 1..64 char world names and rejects traversal or malformed owners", () => {
  const maxName = "a".repeat(64);
  assert.equal(
    worldBlobObjectKey({ jurisdiction: "fedramp", name: maxName }, CONTENT_1),
    `worlds/fedramp/${maxName}/${CONTENT_1}`,
  );
  assert.equal(
    worldBlobObjectKey({ jurisdiction: "us", name: "a" }, CONTENT_1),
    `worlds/us/a/${CONTENT_1}`,
  );

  assertFailClosed(
    () => worldBlobObjectKey(null as unknown as WorldBlobOwner, CONTENT_1),
    400,
    "invalid_world_owner",
  );

  for (const badName of ["", "a".repeat(65), "UpperCase", "../escape", "a/b", "world|pipe", "a.b"]) {
    assertFailClosed(
      () => worldBlobObjectKey({ jurisdiction: "us", name: badName }, CONTENT_1),
      400,
      "invalid_world_name",
    );
  }
});

test("mint/verifyWorldBlobReadCapability enforces key length, pipe injection, exact expiry, and tamper rejection", async () => {
  const owner: WorldBlobOwner = { jurisdiction: "eu", name: "atlas-eu-1" };

  // Short signing key (< 32 bytes) fails closed with 500.
  await assertFailClosedAsync(
    () => mintWorldBlobReadCapability(new Uint8Array(31), owner, CONTENT_1, EXPIRES),
    500,
    "world_blob_capability_unavailable",
  );

  // Pipe-injected or unparseable expiry fails closed with 400.
  for (const badExpiry of ["", "not-a-date", `${EXPIRES}|extra`]) {
    await assertFailClosedAsync(
      () => mintWorldBlobReadCapability(KEY_A, owner, CONTENT_1, badExpiry),
      400,
      "invalid_capability_expiry",
    );
  }

  const cap = await mintWorldBlobReadCapability(KEY_A, owner, CONTENT_1, EXPIRES);
  await verifyWorldBlobReadCapability(KEY_A, owner, CONTENT_1, cap, NOW);

  // Exact expiry boundary (now === expiresAt) must fail closed with 401 capability_expired.
  await assertFailClosedAsync(
    () => verifyWorldBlobReadCapability(KEY_A, owner, CONTENT_1, cap, EXPIRES),
    401,
    "capability_expired",
  );

  // Cross-world, cross-jurisdiction, cross-object, and wrong operation fail with 403.
  await assertFailClosedAsync(
    () => verifyWorldBlobReadCapability(KEY_A, { jurisdiction: "us", name: "atlas-eu-1" }, CONTENT_1, cap, NOW),
    403,
    "capability_wrong_world",
  );
  await assertFailClosedAsync(
    () => verifyWorldBlobReadCapability(KEY_A, { jurisdiction: "eu", name: "other-world" }, CONTENT_1, cap, NOW),
    403,
    "capability_wrong_world",
  );
  await assertFailClosedAsync(
    () => verifyWorldBlobReadCapability(KEY_A, owner, CONTENT_2, cap, NOW),
    403,
    "capability_wrong_object",
  );
  await assertFailClosedAsync(
    () =>
      verifyWorldBlobReadCapability(
        KEY_A,
        owner,
        CONTENT_1,
        { ...cap, operation: "write" as unknown as "read" },
        NOW,
      ),
    403,
    "capability_wrong_operation",
  );

  // Single-nibble MAC flip, truncated MAC, and wrong verification key all fail with 401 capability_bad_mac.
  const flippedHex = (cap.mac[0] === "0" ? "1" : "0") + cap.mac.slice(1);
  await assertFailClosedAsync(
    () => verifyWorldBlobReadCapability(KEY_A, owner, CONTENT_1, { ...cap, mac: flippedHex }, NOW),
    401,
    "capability_bad_mac",
  );
  await assertFailClosedAsync(
    () => verifyWorldBlobReadCapability(KEY_A, owner, CONTENT_1, { ...cap, mac: cap.mac.slice(0, 62) }, NOW),
    401,
    "capability_bad_mac",
  );
  await assertFailClosedAsync(
    () => verifyWorldBlobReadCapability(KEY_B, owner, CONTENT_1, cap, NOW),
    401,
    "capability_bad_mac",
  );
});

test("world-blob-plane scales across 100 multi-jurisdiction capabilities with zero cross-world bleed", async () => {
  const jurisdictions = ["us", "eu", "fedramp"] as const;
  const minted = await Promise.all(
    Array.from({ length: 100 }, async (_, i) => {
      const owner: WorldBlobOwner = {
        jurisdiction: jurisdictions[i % 3]!,
        name: `world_${i}`,
      };
      const contentId = i.toString(16).padStart(64, "0");
      const cap = await mintWorldBlobReadCapability(KEY_A, owner, contentId, EXPIRES);
      return { owner, contentId, cap };
    }),
  );

  for (let i = 0; i < minted.length; i++) {
    const item = minted[i]!;
    await verifyWorldBlobReadCapability(KEY_A, item.owner, item.contentId, item.cap, NOW);
    const neighbor = minted[(i + 1) % minted.length]!;
    await assert.rejects(
      () => verifyWorldBlobReadCapability(KEY_A, neighbor.owner, neighbor.contentId, item.cap, NOW),
      FailClosed,
    );
  }
});
