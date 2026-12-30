// Fleet only. The oracle is the original uncompressed payload. Node's
// Brotli encoder supplies independent wire vectors for the Rust decoder.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { brotliCompressSync, constants } from "node:zlib";
import { createBrotliDecoder } from "../brotli-decoder.mjs";

const file = process.env.ID_BROTLI_WASM ??
  new URL("./target/wasm32-unknown-unknown/release/id_brotli_decoder.wasm", import.meta.url);
const wasm = await readFile(file);
const sha = input => createHash("sha256").update(input).digest("hex");
const pin = sha(wasm);
const compress = bytes => brotliCompressSync(bytes, { params: { [constants.BROTLI_PARAM_QUALITY]: 5 } });

test("oracle: wrong pin and non-decoder modules cannot produce a callback", async () => {
  await assert.rejects(createBrotliDecoder(wasm, "0".repeat(64)), { code: "decoder_pin" });
  await assert.rejects(createBrotliDecoder(wasm, "latest"), { code: "decoder_pin" });
  const empty = Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0);
  await assert.rejects(createBrotliDecoder(empty, sha(empty)), { code: "decoder" });
  assert.deepEqual(WebAssembly.Module.imports(await WebAssembly.compile(wasm)), []);
});

test("oracle: standalone frames reproduce exact bytes without sharing buffers or decoder state", async t => {
  const copy = new Uint8Array(wasm);
  const opening = createBrotliDecoder(copy, pin);
  copy.fill(0);
  const decode = await opening;
  for (const size of [0, 1, 4095, 65536, (1 << 20) + 1, 24 << 20]) {
    const original = new Uint8Array(size);
    for (let i = 0; i < size; i++) original[i] = (i * 13 ^ (i >>> 11)) & 255;
    const wire = compress(original);
    const output = await decode(wire, size);
    assert.equal(output.buffer.byteLength, size);
    assert.deepEqual(output, original);
    output.fill(0);
    if (size <= 65536) assert.deepEqual(await decode(wire, size), original);
  }
  t.diagnostic(JSON.stringify({ decoderBytes: wasm.length, sha256: pin }));
});

test("oracle: one complete stream must match the declared length and both byte ceilings", async () => {
  const decode = await createBrotliDecoder(wasm, pin);
  const source = new Uint8Array(1 << 20).fill(42);
  const wire = compress(source);
  for (const size of [-1, 0.5, NaN, Infinity, (24 << 20) + 1])
    await assert.rejects(decode(wire, size), { code: "size" });
  for (const input of [new Uint8Array(), new Uint8Array((40 << 20) + 1)])
    await assert.rejects(decode(input, source.length), { code: "size" });
  for (const size of [0, 1, source.length - 1, source.length + 1])
    await assert.rejects(decode(wire, size));
  await assert.rejects(decode(wire.subarray(0, -1), source.length));
  await assert.rejects(decode(Buffer.concat([wire, wire]), source.length));
  assert.deepEqual(await decode(wire, source.length), source);
});
