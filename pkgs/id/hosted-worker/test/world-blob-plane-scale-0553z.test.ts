import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { FailClosed } from "../src/routing.ts";
import {
  WORLD_BLOBS_BINDING_FOR_JURISDICTION,
  mintWorldBlobReadCapability,
  verifyWorldBlobReadCapability,
  worldBlobObjectKey,
  worldBlobsBindingFor,
  type WorldBlobBucket,
  type WorldBlobOwner,
} from "../src/world-blob-plane.ts";

const SIGNING_KEY = new Uint8Array(32).fill(0x5a);
const CONTENT_A = "a".repeat(64);
const CONTENT_B = "b".repeat(64);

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

describe("world-blob-plane scale, jurisdiction isolation & capability verification (0553z)", () => {
  it("scopes object keys and R2 bindings strictly by stored world jurisdiction", () => {
    assert.deepEqual(WORLD_BLOBS_BINDING_FOR_JURISDICTION, {
      us: "WORLD_BLOBS_US",
      eu: "WORLD_BLOBS_EU",
      fedramp: "WORLD_BLOBS_FEDRAMP",
    });

    const usBucket = fakeBucket();
    const euBucket = fakeBucket();
    const env = { WORLD_BLOBS_US: usBucket, WORLD_BLOBS_EU: euBucket };

    assert.equal(
      worldBlobObjectKey({ jurisdiction: "us", name: "atlas_main-1" }, CONTENT_A),
      `worlds/us/atlas_main-1/${CONTENT_A}`,
    );
    assert.equal(worldBlobsBindingFor(env, { jurisdiction: "us", name: "atlas" }), usBucket);
    assert.equal(worldBlobsBindingFor(env, { jurisdiction: "eu", name: "atlas" }), euBucket);

    assert.throws(
      () => worldBlobsBindingFor(env, { jurisdiction: "fedramp", name: "atlas" }),
      (err: unknown) => err instanceof FailClosed && err.status === 503 && err.code === "world_blobs_unavailable",
    );
    assert.throws(
      () => worldBlobObjectKey({ jurisdiction: "us", name: "../escape" }, CONTENT_A),
      (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_world_name",
    );
  });

  it("mints and verifies 60 concurrent capabilities across all jurisdictions", async () => {
    const jurisdictions = ["us", "eu", "fedramp"] as const;
    const now = "2026-12-25T05:53:00.000Z";
    const expiresAt = "2026-12-25T06:53:00.000Z";

    await Promise.all(
      Array.from({ length: 60 }, async (_, i) => {
        const world: WorldBlobOwner = {
          jurisdiction: jurisdictions[i % jurisdictions.length],
          name: `world_${i}`,
        };
        const contentId = `${i.toString(16).padStart(8, "0")}${"c".repeat(56)}`;
        const cap = await mintWorldBlobReadCapability(SIGNING_KEY, world, contentId, expiresAt);
        assert.equal(cap.mac.length, 64);
        await verifyWorldBlobReadCapability(SIGNING_KEY, world, contentId, cap, now);
      }),
    );
  });

  it("fails closed on expiry, retargeting, tampered MAC, short keys, and pipe injection", async () => {
    const world: WorldBlobOwner = { jurisdiction: "us", name: "alpha" };
    const expiresAt = "2026-12-25T06:00:00.000Z";
    const cap = await mintWorldBlobReadCapability(SIGNING_KEY, world, CONTENT_A, expiresAt);

    // Exact expiry boundary is rejected (now >= expiresAt).
    await assert.rejects(
      () => verifyWorldBlobReadCapability(SIGNING_KEY, world, CONTENT_A, cap, expiresAt),
      (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "capability_expired",
    );

    // Cross-world / cross-jurisdiction / cross-object retargeting rejected.
    await assert.rejects(
      () =>
        verifyWorldBlobReadCapability(
          SIGNING_KEY,
          { jurisdiction: "eu", name: "alpha" },
          CONTENT_A,
          cap,
          "2026-12-25T05:55:00.000Z",
        ),
      (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "capability_wrong_world",
    );
    await assert.rejects(
      () => verifyWorldBlobReadCapability(SIGNING_KEY, world, CONTENT_B, cap, "2026-12-25T05:55:00.000Z"),
      (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "capability_wrong_object",
    );

    // Tampered MAC rejected.
    const flipped = (cap.mac[0] === "0" ? "1" : "0") + cap.mac.slice(1);
    await assert.rejects(
      () =>
        verifyWorldBlobReadCapability(
          SIGNING_KEY,
          world,
          CONTENT_A,
          { ...cap, mac: flipped },
          "2026-12-25T05:55:00.000Z",
        ),
      (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "capability_bad_mac",
    );

    // Short key (< 32 bytes) and pipe-injected expiry rejected.
    await assert.rejects(
      () => mintWorldBlobReadCapability(new Uint8Array(16), world, CONTENT_A, expiresAt),
      (err: unknown) =>
        err instanceof FailClosed && err.status === 500 && err.code === "world_blob_capability_unavailable",
    );
    await assert.rejects(
      () => mintWorldBlobReadCapability(SIGNING_KEY, world, CONTENT_A, `${expiresAt}|extra`),
      (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_capability_expiry",
    );
  });
});
