import { describe, expect, it } from "vitest";
import { Packr } from "msgpackr";
import {
  decodeTaggedViewPatch,
  decodeTaggedViewPatchAsync,
  decodeViewPatch,
  decodeViewPatchAsync,
  MAX_SCREEN_FRAME_BYTES,
  MAX_SCREEN_HEIGHT,
  MAX_SCREEN_RUNS,
  MAX_SCREEN_WIDTH,
  SCREEN_CODEC_VERSION,
  SCREEN_CODEC_VERSION_COMPRESSED,
} from "./screen-codec";

/**
 * Golden-vector parity with the Rust codec (id-core screen_codec,
 * #12242/#12655): GOLDEN_VIEW_PATCH_B64 is byte-for-byte the vector
 * pinned by the Rust test
 * `view_patch_matches_versioned_messagepack_golden_vector` — the
 * two suites must agree on exactly what one frame is. The oracle is
 * the MessagePack layout the Rust encoder produces. Base64 keeps
 * the literals stable under the formatter.
 */
const GOLDEN_VIEW_PATCH_B64 =
  "gqd2ZXJzaW9uAaVmcmFtZYWoc2VxdWVuY2UHrXZpZXdfcmV2aXNpb24DsmJhc2Vfdmlld19yZXZpc2lvbgKscmVzdW1lX3Rva2VuwKVwYXRjaISndmVyc2lvbgGld2lkdGgCpmhlaWdodAGkcnVuc5A=";
const GOLDEN_VIEW_PATCH = Uint8Array.from(atob(GOLDEN_VIEW_PATCH_B64), (c) => c.charCodeAt(0));

/**
 * The same envelope with a populated patch: the golden vector's
 * patch with its empty `runs` replaced by the populated runs of the
 * #12241 patch golden (cells "A" with the warning token and "水"
 * double-width). The byte splice is exact — both patches share
 * version, width, and height — and the decode assertion below pins
 * the result.
 */
const POPULATED_VIEW_PATCH_B64 =
  "gqd2ZXJzaW9uAaVmcmFtZYWoc2VxdWVuY2UHrXZpZXdfcmV2aXNpb24DsmJhc2Vfdmlld19yZXZpc2lvbgKscmVzdW1lX3Rva2VuwKVwYXRjaISndmVyc2lvbgGld2lkdGgCpmhlaWdodAGkcnVuc5GCpXN0YXJ0AKVjZWxsc5KGpnN5bWJvbKFBomZnAaJiZwKkYm9sZMOnY29sdW1ucwGldG9rZW6nd2FybmluZ4Wmc3ltYm9so+awtKJmZwCiYmcApGJvbGTCp2NvbHVtbnMC";
const POPULATED_VIEW_PATCH = Uint8Array.from(atob(POPULATED_VIEW_PATCH_B64), (c) => c.charCodeAt(0));

describe("decodeViewPatch", () => {
  it("decodes the Rust golden view-patch frame", () => {
    expect(decodeViewPatch(GOLDEN_VIEW_PATCH)).toEqual({
      sequence: 7,
      view_revision: 3,
      base_view_revision: 2,
      resume_token: null,
      patch: { version: 1, width: 2, height: 1, runs: [] },
    });
  });

  it("decodes a populated patch: runs, cells, style tokens, wide glyphs", () => {
    expect(decodeViewPatch(POPULATED_VIEW_PATCH)).toEqual({
      sequence: 7,
      view_revision: 3,
      base_view_revision: 2,
      resume_token: null,
      patch: {
        version: 1,
        width: 2,
        height: 1,
        runs: [
          {
            start: 0,
            cells: [
              { symbol: "A", fg: 1, bg: 2, bold: true, columns: 1, token: "warning" },
              { symbol: "水", fg: 0, bg: 0, bold: false, columns: 2, token: null },
            ],
          },
        ],
      },
    });
  });

  it("rejects unknown cell fields per the strict Rust wire schema", () => {
    const bytes = new Packr({ useRecords: false }).pack({
      version: 1,
      frame: {
        sequence: 1,
        view_revision: 1,
        base_view_revision: null,
        resume_token: null,
        patch: {
          version: 1,
          width: 1,
          height: 1,
          runs: [{ start: 0, cells: [{ symbol: "A", fg: 0, bg: 0, bold: false, columns: 1, future: true }] }],
        },
      },
    });
    expect(decodeViewPatch(bytes)).toBeNull();
  });

  it("rejects an unsupported codec version", () => {
    const bytes = new Uint8Array(GOLDEN_VIEW_PATCH);
    bytes[9] = 2; // the version value, as in the Rust rejection test
    expect(decodeViewPatch(bytes)).toBeNull();
  });

  it("rejects trailing bytes after the one frame value", () => {
    const bytes = new Uint8Array(GOLDEN_VIEW_PATCH.length + 1);
    bytes.set(GOLDEN_VIEW_PATCH);
    bytes[GOLDEN_VIEW_PATCH.length] = 0xc0;
    expect(decodeViewPatch(bytes)).toBeNull();
  });

  it("rejects truncated and non-MessagePack input", () => {
    expect(decodeViewPatch(GOLDEN_VIEW_PATCH.slice(0, 40))).toBeNull();
    expect(decodeViewPatch(new Uint8Array([0xc1]))).toBeNull();
    expect(decodeViewPatch(new Uint8Array(0))).toBeNull();
  });

  it("rejects the patch-only envelope (no frame fields)", () => {
    // The #12241 {version, patch} value is a different frame kind;
    // offered as a view patch it must fail safely, not decode.
    const patchOnly = Uint8Array.from(
      atob(
        "gqd2ZXJzaW9uAaVwYXRjaISndmVyc2lvbgGld2lkdGgCpmhlaWdodAGkcnVuc5GCpXN0YXJ0AKVjZWxsc5KGpnN5bWJvbKFBomZnAaJiZwKkYm9sZMOnY29sdW1ucwGldG9rZW6nd2FybmluZ4Wmc3ltYm9so+awtKJmZwCiYmcApGJvbGTCp2NvbHVtbnMC",
      ),
      (c) => c.charCodeAt(0),
    );
    expect(decodeViewPatch(patchOnly)).toBeNull();
  });
});

describe("decodeViewPatchAsync", () => {
  const packr = new Packr({ useRecords: false });

  /** Raw-DEFLATE (RFC 1951) via the platform compressor. */
  async function deflate(bytes: Uint8Array): Promise<Uint8Array> {
    const stream = new Blob([bytes as BlobPart]).stream().pipeThrough(new CompressionStream("deflate-raw"));
    const out = new Uint8Array(await new Response(stream).arrayBuffer());
    return out;
  }

  /** One version-2 envelope around a payload, as the Rust encoder emits it. */
  function compressedEnvelope(compression: number, payload: Uint8Array): Uint8Array {
    return packr.pack({ version: 2, compression, payload });
  }

  const GOLDEN_FRAME = {
    sequence: 7,
    view_revision: 3,
    base_view_revision: 2,
    resume_token: null,
    patch: { version: 1, width: 2, height: 1, runs: [] },
  };

  it("decodes a deflated version-2 frame to the golden frame", async () => {
    const envelope = compressedEnvelope(1, await deflate(GOLDEN_VIEW_PATCH));
    expect(await decodeViewPatchAsync(envelope)).toEqual(GOLDEN_FRAME);
  });

  it("decodes a Rust-flate2 raw-DEFLATE fixture (RFC 1951, not zlib)", async () => {
    // Payload produced by the Rust encoder (flate2 DeflateEncoder =
    // raw RFC 1951, no zlib wrapper). A decoder using
    // DecompressionStream("deflate") rejects these bytes; only
    // "deflate-raw" accepts them, matching the shell-contract pin.
    const RUST_RAW_DEFLATE_B64 =
      "a1pellpUnJmfx7g0rSgxN7V1RXFqYWlqXnIq+9qyzNTy+KLUskyQPPOmpMTi1HgUMaY1RanFpbmp8SX52al5B5YWJJYkZ7QgTCzPTCnJYFqWkZqZnlHCuKSoNK94AgA=";
    const payload = Uint8Array.from(atob(RUST_RAW_DEFLATE_B64), (c) => c.charCodeAt(0));
    expect(await decodeViewPatchAsync(compressedEnvelope(1, payload))).toEqual(GOLDEN_FRAME);
  });

  it("decodes a version-2 frame with compression 0 (payload as-is)", async () => {
    const envelope = compressedEnvelope(0, GOLDEN_VIEW_PATCH);
    expect(await decodeViewPatchAsync(envelope)).toEqual(GOLDEN_FRAME);
  });

  it("decodes plain version-1 frames through the async entry", async () => {
    expect(await decodeViewPatchAsync(GOLDEN_VIEW_PATCH)).toEqual(GOLDEN_FRAME);
  });

  it("rejects an unknown compression id", async () => {
    const envelope = compressedEnvelope(9, await deflate(GOLDEN_VIEW_PATCH));
    expect(await decodeViewPatchAsync(envelope)).toBeNull();
  });

  it("rejects a truncated DEFLATE stream", async () => {
    const deflated = await deflate(GOLDEN_VIEW_PATCH);
    const envelope = compressedEnvelope(1, deflated.slice(0, Math.floor(deflated.length / 2)));
    expect(await decodeViewPatchAsync(envelope)).toBeNull();
  });

  it("rejects a payload that inflates past the frame limit", async () => {
    const big = new Uint8Array(1024 * 1024 + 1);
    const envelope = compressedEnvelope(1, await deflate(big));
    expect(await decodeViewPatchAsync(envelope)).toBeNull();
  });

  it("sync decode returns null for a version-2 envelope", async () => {
    const envelope = compressedEnvelope(1, await deflate(GOLDEN_VIEW_PATCH));
    expect(decodeViewPatch(envelope)).toBeNull();
  });
});

describe("decodeTaggedViewPatchAsync (Screen v2 compressed parity)", () => {
  const packr = new Packr({ useRecords: false });

  async function deflate(bytes: Uint8Array): Promise<Uint8Array> {
    const stream = new Blob([bytes as BlobPart]).stream().pipeThrough(new CompressionStream("deflate-raw"));
    return new Uint8Array(await new Response(stream).arrayBuffer());
  }

  const TAGGED_FRAME = {
    sequence: 11,
    view_revision: 5,
    base_view_revision: 4,
    resume_token: "tok-v2",
    patch: {
      version: 2 as const,
      width: 1,
      height: 1,
      runs: [
        {
          start: 0,
          cells: [{ symbol: "X", fg: 7, bg: 0, bold: true, columns: 1, token: "heading", tags: [] }],
        },
      ],
    },
  };

  const PLAIN_TAGGED = packr.pack({ version: SCREEN_CODEC_VERSION, frame: TAGGED_FRAME });

  it("rejects invalid heights in both ordinary and tagged patches", () => {
    for (const height of ["1", null, -1, 1.5, MAX_SCREEN_HEIGHT + 1]) {
      const patch = { ...TAGGED_FRAME.patch, height, runs: [] };
      const frame = { ...TAGGED_FRAME, patch };
      expect(decodeTaggedViewPatch(packr.pack({ version: SCREEN_CODEC_VERSION, frame }))).toBeNull();
      const ordinary = { ...frame, patch: { ...patch, version: 1 } };
      expect(decodeViewPatch(packr.pack({ version: SCREEN_CODEC_VERSION, frame: ordinary }))).toBeNull();
    }
  });

  it("decodes plain version-1 and compressed version-2 tagged frames", async () => {
    expect(decodeTaggedViewPatch(PLAIN_TAGGED)).toEqual(TAGGED_FRAME);
    expect(await decodeTaggedViewPatchAsync(PLAIN_TAGGED)).toEqual(TAGGED_FRAME);

    const uncompressed = packr.pack({
      version: SCREEN_CODEC_VERSION_COMPRESSED,
      compression: 0,
      payload: PLAIN_TAGGED,
    });
    expect(await decodeTaggedViewPatchAsync(uncompressed)).toEqual(TAGGED_FRAME);

    const deflated = packr.pack({
      version: SCREEN_CODEC_VERSION_COMPRESSED,
      compression: 1,
      payload: await deflate(PLAIN_TAGGED),
    });
    expect(await decodeTaggedViewPatchAsync(deflated)).toEqual(TAGGED_FRAME);
  });

  it("rejects v1 patches, unknown compression ids, and oversized inflated payloads", async () => {
    const v1Deflated = packr.pack({
      version: SCREEN_CODEC_VERSION_COMPRESSED,
      compression: 1,
      payload: await deflate(GOLDEN_VIEW_PATCH),
    });
    expect(await decodeTaggedViewPatchAsync(v1Deflated)).toBeNull();

    const badCompression = packr.pack({
      version: SCREEN_CODEC_VERSION_COMPRESSED,
      compression: 9,
      payload: PLAIN_TAGGED,
    });
    expect(await decodeTaggedViewPatchAsync(badCompression)).toBeNull();

    const oversized = packr.pack({
      version: SCREEN_CODEC_VERSION_COMPRESSED,
      compression: 1,
      payload: await deflate(new Uint8Array(MAX_SCREEN_FRAME_BYTES + 1)),
    });
    expect(await decodeTaggedViewPatchAsync(oversized)).toBeNull();
  });
});

describe("dimension ceilings (#26185)", () => {
  const frame = (width: number, height: number, runs: unknown[] = []) =>
    new Packr({ useRecords: false }).pack({
      version: 1,
      frame: {
        sequence: 1,
        view_revision: 1,
        base_view_revision: null,
        resume_token: null,
        patch: { version: 1, width, height, runs },
      },
    });
  it("accepts the ceiling and rejects past it", () => {
    expect(decodeViewPatch(frame(MAX_SCREEN_WIDTH, 1))).not.toBeNull();
    expect(decodeViewPatch(frame(MAX_SCREEN_WIDTH + 1, 1))).toBeNull();
    expect(decodeViewPatch(frame(1, MAX_SCREEN_HEIGHT))).not.toBeNull();
    expect(decodeViewPatch(frame(1, MAX_SCREEN_HEIGHT + 1))).toBeNull();
    expect(decodeViewPatch(frame(65535, 65535))).toBeNull();
    // Area ceiling: each side legal, product is not.
    expect(decodeViewPatch(frame(MAX_SCREEN_WIDTH, MAX_SCREEN_HEIGHT))).toBeNull();
  });
  it("rejects run-count and out-of-area starts", () => {
    const run = { start: 0, cells: [] };
    expect(decodeViewPatch(frame(2, 1, Array(MAX_SCREEN_RUNS + 1).fill(run)))).toBeNull();
    expect(decodeViewPatch(frame(2, 1, [{ start: 2, cells: [] }]))).toBeNull();
    expect(decodeViewPatch(frame(2, 1, [{ start: 1, cells: [] }]))).not.toBeNull();
  });
});
