import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { performance } from "node:perf_hooks";
import test from "node:test";
import { blake3 as nobleBlake3 } from "@noble/hashes/blake3.js";

import { blake3, blake3Hex, Blake3Hasher, createBlake3 } from "../graph/blake3.mjs";

const sharedVectors = JSON.parse(
  readFileSync(new URL("../../id/tests/fixtures/hosted-second-version-g1.json", import.meta.url), "utf8"),
).blake3;

const toHex = (bytes) => Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");

function pattern(n) {
  const out = new Uint8Array(n);
  for (let i = 0; i < n; i++) out[i] = i % 251;
  return out;
}

test("fast blake3 matches all 11 official shared vectors (one-shot and streaming)", () => {
  assert.equal(sharedVectors.length, 11);
  for (const { input_len, digest_hex } of sharedVectors) {
    const input = pattern(input_len);
    assert.equal(toHex(blake3(input)), digest_hex, `one-shot bytes len=${input_len}`);
    assert.equal(blake3Hex(input), digest_hex, `one-shot hex len=${input_len}`);

    const h = createBlake3();
    h.update(input);
    assert.equal(h.length, input_len);
    assert.equal(h.digestHex(), digest_hex, `streaming hex len=${input_len}`);
    assert.equal(toHex(h.finalize()), digest_hex, `streaming finalize len=${input_len}`);
  }
});

test("fast blake3 matches @noble/hashes across edge lengths and unaligned views", () => {
  const lengths = [
    0, 1, 2, 3, 4, 63, 64, 65, 127, 128, 129,
    1023, 1024, 1025, 2047, 2048, 2049, 3072, 4096, 8192, 65536, 262144,
  ];
  for (const len of lengths) {
    const raw = new Uint8Array(len + 3);
    for (let i = 0; i < raw.length; i++) raw[i] = (i * 37 + (i >> 5)) & 0xff;

    for (let misalign = 0; misalign <= 3; misalign++) {
      const slice = raw.subarray(misalign, misalign + len);
      const expected = toHex(nobleBlake3(slice));
      assert.equal(blake3Hex(slice), expected, `len=${len} misalign=${misalign}`);
      assert.equal(toHex(blake3(slice)), expected, `bytes len=${len} misalign=${misalign}`);
    }
  }
});

test("Blake3Hasher matches @noble/hashes across streaming chunk sizes and supports non-destructive digests", () => {
  const totalLen = 35_000;
  const input = new Uint8Array(totalLen);
  for (let i = 0; i < totalLen; i++) input[i] = (i * 19 + 7) & 0xff;
  const expectedFull = toHex(nobleBlake3(input));

  for (const chunkSize of [1, 7, 63, 64, 65, 1023, 1024, 1025, 4093, 65536]) {
    const h = new Blake3Hasher();
    h.update(new Uint8Array(0));
    for (let off = 0; off < input.length; off += chunkSize) {
      const end = Math.min(input.length, off + chunkSize);
      h.update(input.subarray(off, end));
      if (off === 0 || end === 1024 || end === 2048 || end === 4093) {
        assert.equal(h.digestHex(), toHex(nobleBlake3(input.subarray(0, end))), `intermediate chunkSize=${chunkSize} end=${end}`);
      }
    }
    assert.equal(h.length, totalLen);
    assert.equal(h.digestHex(), expectedFull, `chunkSize=${chunkSize}`);
    assert.equal(toHex(h.digest()), expectedFull, `digest() chunkSize=${chunkSize}`);
    // Calling digest() must remain non-destructive.
    assert.equal(h.digestHex(), expectedFull, `repeat digest() chunkSize=${chunkSize}`);
  }
});

test("fast blake3 rejects non-Uint8Array inputs", () => {
  assert.throws(() => blake3("hello"), /Expected binary content/);
  assert.throws(() => blake3Hex(new ArrayBuffer(4)), /Expected binary content/);
  assert.throws(() => createBlake3().update("hello"), /Expected binary content/);
});

test("fast blake3 16 MiB throughput exceeds 80 MiB/s", () => {
  const buf = new Uint8Array(16 * 1024 * 1024);
  for (let i = 0; i < buf.length; i += 4096) buf[i] = i & 0xff;
  // Warm up JIT.
  blake3Hex(buf.subarray(0, 262144));
  const t0 = performance.now();
  const h = createBlake3();
  for (let off = 0; off < buf.length; off += 262144) h.update(buf.subarray(off, off + 262144));
  const got = h.digestHex();
  const ms = performance.now() - t0;
  const miBps = 16 / (ms / 1000);
  assert.equal(got.length, 64);
  assert.ok(miBps > 80, `expected > 80 MiB/s, got ${miBps.toFixed(1)} MiB/s (${ms.toFixed(1)} ms)`);
});
