import assert from "node:assert/strict";
import { test } from "node:test";
import { mintReadCapability, sha256Hex } from "../src/object-plane.ts";
import {
  createIncrementalSha256,
  R2ObjectPlaneAdapter,
  R2_OUTBOARD_CHUNK_BYTES,
  R2_OUTBOARD_HEADER_BYTES,
  Sha256,
  type R2GetOptionsLike,
  type R2ListableBucket,
} from "../src/object-plane-r2.ts";
import { EU_PRIVATE, US_PRIVATE } from "../src/object-plane-conformance.ts";
import { FailClosed } from "../src/routing.ts";

const KEY = Uint8Array.from({ length: 32 }, (_, i) => (i * 19 + 7) & 0xff);
const NOW = "2026-12-25T05:00:00.000Z";
const FUTURE = "2030-01-01T00:00:00.000Z";

function streamOf(bytes: Uint8Array, chunkSize = bytes.length || 1): ReadableStream<Uint8Array> {
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (let off = 0; off < bytes.length; off += chunkSize) {
        controller.enqueue(bytes.subarray(off, Math.min(off + chunkSize, bytes.length)));
      }
      controller.close();
    },
  });
}

function makeRangeBucket() {
  const objects = new Map<string, Uint8Array>();
  let getCalls = 0;
  const bucket: R2ListableBucket = {
    async head(key: string) {
      const v = objects.get(key);
      return v ? { size: v.byteLength } : null;
    },
    async get(key: string, options?: R2GetOptionsLike) {
      getCalls++;
      const v = objects.get(key);
      if (!v) return null;
      if (options?.range && "offset" in options.range) {
        const offset = options.range.offset ?? 0;
        const length = options.range.length ?? Math.max(0, v.byteLength - offset);
        const slice = v.subarray(offset, Math.min(v.byteLength, offset + length));
        return {
          body: streamOf(slice),
          size: v.byteLength,
          range: { offset, length: slice.byteLength },
        };
      }
      return { body: streamOf(v), size: v.byteLength };
    },
    async put(key: string, value: ArrayBuffer | Uint8Array) {
      objects.set(key, value instanceof Uint8Array ? value.slice() : new Uint8Array(value));
    },
    async delete(key: string) {
      objects.delete(key);
    },
    async list({ prefix }) {
      return {
        objects: [...objects.keys()]
          .filter((k) => k.startsWith(prefix))
          .sort()
          .map((key) => ({ key })),
        truncated: false,
      };
    },
  };
  return { bucket, objects, getCalls: () => getCalls };
}

test("pure-TS Sha256 and createIncrementalSha256 match WebCrypto across block boundaries and fragmented chunks", async () => {
  const sizes = [0, 1, 55, 56, 63, 64, 65, 127, 128, 129, 4096, 65537];
  for (const size of sizes) {
    const payload = Uint8Array.from({ length: size }, (_, i) => (i * 31 + 17) & 0xff);
    const expected = await sha256Hex(payload);

    // Fragmented updates through pure-TS Sha256
    const pure = new Sha256();
    for (let off = 0; off < payload.length; off += 7) {
      pure.update(payload.subarray(off, Math.min(off + 7, payload.length)));
    }
    assert.equal(pure.digestHex(), expected, `pure-TS mismatch at size ${size}`);
    assert.throws(() => pure.update(new Uint8Array([1])), /already finalized/);
    assert.throws(() => pure.digest(), /already finalized/);

    // Auto and explicit pure-ts incremental adapters
    for (const backend of ["auto", "pure-ts"] as const) {
      const inc = createIncrementalSha256({ backend });
      for (let off = 0; off < payload.length; off += 13) {
        await inc.update(payload.subarray(off, Math.min(off + 13, payload.length)));
      }
      assert.equal(await inc.digestHex(), expected, `${backend} mismatch at size ${size}`);
      await assert.rejects(async () => inc.digestHex(), /already finalized/);
    }
  }

  // Abort is idempotent and prevents subsequent updates.
  const aborted = createIncrementalSha256({ backend: "pure-ts" });
  await aborted.update(new Uint8Array([1, 2, 3]));
  await aborted.abort("cancelled");
  await aborted.abort("cancelled-again");
  assert.throws(() => aborted.update(new Uint8Array([4])), /already finalized/);
});

test("R2ObjectPlaneAdapter rejects empty capabilityKey and cross-partition capabilities before backend reads", async () => {
  const { bucket, getCalls } = makeRangeBucket();
  assert.throws(
    () => new R2ObjectPlaneAdapter({ bucket, partition: US_PRIVATE, capabilityKey: new Uint8Array(0) }),
    (err: unknown) => err instanceof FailClosed,
  );

  const adapter = new R2ObjectPlaneAdapter({ bucket, partition: US_PRIVATE, capabilityKey: KEY });
  const contentId = await sha256Hex(new Uint8Array([1, 2, 3]));
  const euCap = await mintReadCapability(KEY, {
    partition: EU_PRIVATE,
    contentId,
    expiresAt: FUTURE,
  });
  await assert.rejects(
    adapter.read(contentId, euCap, { now: NOW }),
    (err: unknown) => err instanceof FailClosed && err.status === 403,
  );
  assert.equal(getCalls(), 0);
});

test("R2ObjectPlaneAdapter publishes authenticated Merkle outboard for >16 KiB objects and verifies range reads", async () => {
  const { bucket, objects } = makeRangeBucket();
  const adapter = new R2ObjectPlaneAdapter({ bucket, partition: US_PRIVATE, capabilityKey: KEY });

  // 3.5 chunks (57,344 bytes) crosses 4 Merkle leaves.
  const size = R2_OUTBOARD_CHUNK_BYTES * 3 + 8192;
  const payload = Uint8Array.from({ length: size }, (_, i) => (i * 17 + 3) & 0xff);
  const contentId = await sha256Hex(payload);

  const receipt = await adapter.putStaged(payload, { now: NOW });
  await adapter.publish(receipt.stagingId, contentId, { now: NOW });

  const outboardKey = `objects/${US_PRIVATE.jurisdiction}/${US_PRIVATE.tier}/${contentId}.outboard`;
  const outboard = objects.get(outboardKey);
  assert.ok(outboard && outboard.byteLength > R2_OUTBOARD_HEADER_BYTES);

  // Read across the chunk 1 -> chunk 2 boundary (rangeEnd is exclusive).
  const rangeOffset = R2_OUTBOARD_CHUNK_BYTES - 128;
  const rangeLength = 512;
  const cap = await mintReadCapability(KEY, {
    partition: US_PRIVATE,
    contentId,
    expiresAt: FUTURE,
    rangeStart: rangeOffset,
    rangeEnd: rangeOffset + rangeLength,
  });
  const sliced = await adapter.read(contentId, cap, { now: NOW });
  assert.deepEqual(sliced.bytes, payload.subarray(rangeOffset, rangeOffset + rangeLength));

  // Tamper with outboard magic bytes and confirm range read fails closed.
  const corrupted = outboard.slice();
  corrupted[0] ^= 0xff;
  objects.set(outboardKey, corrupted);
  await assert.rejects(adapter.read(contentId, cap, { now: NOW }), (err: unknown) => err instanceof FailClosed);
});
