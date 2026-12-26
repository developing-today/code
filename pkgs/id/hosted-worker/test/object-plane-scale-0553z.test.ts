import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { FailClosed } from "../src/routing.ts";
import {
  capabilityBindingString,
  mintReadCapability,
  sha256Hex,
  verifyReadCapability,
  type Partition,
} from "../src/object-plane.ts";

const HMAC_KEY = new Uint8Array(32).fill(0x3c);
const PARTITION_US: Partition = { jurisdiction: "us", tier: "tenant-private" };
const PARTITION_EU: Partition = { jurisdiction: "eu", tier: "tenant-private" };
const PARTITION_PUB: Partition = { jurisdiction: "us", tier: "public" };
const CONTENT_1 = "1".repeat(64);
const CONTENT_2 = "2".repeat(64);

describe("object-plane capability caching, range bounds & fail-closed verification (0553z)", () => {
  it("computes standard SHA-256 hex digest and deterministic capability binding strings", async () => {
    const emptyHash = await sha256Hex(new Uint8Array(0));
    assert.equal(emptyHash, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");

    const whole = capabilityBindingString({
      contentId: CONTENT_1,
      jurisdiction: "us",
      sensitivityTier: "tenant-private",
      operation: "read",
      expiresAt: "2026-12-25T06:30:00.000Z",
    });
    const ranged = capabilityBindingString({
      contentId: CONTENT_1,
      jurisdiction: "us",
      sensitivityTier: "tenant-private",
      operation: "read",
      expiresAt: "2026-12-25T06:30:00.000Z",
      rangeStart: 128,
      rangeEnd: 512,
    });
    assert.ok(whole.startsWith("objcap/v1|read|us|tenant-private|"));
    assert.ok(whole.endsWith("||"));
    assert.ok(ranged.endsWith("|128|512"));
  });

  it("handles 100 concurrent whole-object and ranged capability mint+verify round-trips", async () => {
    const now = "2026-12-25T05:53:00.000Z";
    const expiresAt = "2026-12-25T06:53:00.000Z";

    await Promise.all(
      Array.from({ length: 100 }, async (_, i) => {
        const contentId = `${i.toString(16).padStart(8, "0")}${"e".repeat(56)}`;
        const range = i % 2 === 0 ? {} : { rangeStart: i * 16, rangeEnd: i * 16 + 64 };
        const cap = await mintReadCapability(HMAC_KEY, {
          contentId,
          partition: PARTITION_US,
          expiresAt,
          ...range,
        });
        assert.match(cap.mac, /^[0-9a-f]{64}$/);
        await verifyReadCapability(HMAC_KEY, contentId, PARTITION_US, cap, now);
      }),
    );
  });

  it("fails closed on invalid ranges, cross-partition grants, expiry, empty keys, and bad MACs", async () => {
    const now = "2026-12-25T05:53:00.000Z";
    const expiresAt = "2026-12-25T06:10:00.000Z";

    // Empty key fails closed.
    await assert.rejects(
      () => mintReadCapability(new Uint8Array(0), { contentId: CONTENT_1, partition: PARTITION_US, expiresAt }),
      (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_capability_key",
    );

    // Invalid range shapes fail closed at mint time.
    for (const badRange of [
      { rangeStart: 10 },
      { rangeEnd: 10 },
      { rangeStart: -1, rangeEnd: 10 },
      { rangeStart: 10, rangeEnd: 10 },
      { rangeStart: 20, rangeEnd: 10 },
      { rangeStart: 1.5, rangeEnd: 10 },
    ]) {
      await assert.rejects(
        () => mintReadCapability(HMAC_KEY, { contentId: CONTENT_1, partition: PARTITION_US, expiresAt, ...badRange }),
        (err: unknown) => err instanceof FailClosed && err.status === 400 && err.code === "invalid_capability_range",
      );
    }

    const cap = await mintReadCapability(HMAC_KEY, {
      contentId: CONTENT_1,
      partition: PARTITION_US,
      expiresAt,
      rangeStart: 0,
      rangeEnd: 1024,
    });

    // Cross-partition (jurisdiction or sensitivity tier) and cross-object rejected.
    await assert.rejects(
      () => verifyReadCapability(HMAC_KEY, CONTENT_1, PARTITION_EU, cap, now),
      (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "capability_wrong_partition",
    );
    await assert.rejects(
      () => verifyReadCapability(HMAC_KEY, CONTENT_1, PARTITION_PUB, cap, now),
      (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "capability_wrong_partition",
    );
    await assert.rejects(
      () => verifyReadCapability(HMAC_KEY, CONTENT_2, PARTITION_US, cap, now),
      (err: unknown) => err instanceof FailClosed && err.status === 403 && err.code === "capability_wrong_object",
    );

    // Exact expiry boundary rejected.
    await assert.rejects(
      () => verifyReadCapability(HMAC_KEY, CONTENT_1, PARTITION_US, cap, expiresAt),
      (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "capability_expired",
    );

    // Malformed or tampered MAC rejected.
    await assert.rejects(
      () => verifyReadCapability(HMAC_KEY, CONTENT_1, PARTITION_US, { ...cap, mac: "not-hex" }, now),
      (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "capability_bad_mac",
    );
    const badMac = (cap.mac[0] === "a" ? "b" : "a") + cap.mac.slice(1);
    await assert.rejects(
      () => verifyReadCapability(HMAC_KEY, CONTENT_1, PARTITION_US, { ...cap, mac: badMac }, now),
      (err: unknown) => err instanceof FailClosed && err.status === 401 && err.code === "capability_bad_mac",
    );
  });
});
