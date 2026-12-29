// Fleet builds the pinned library. Both normalization and collision tests
// exercise the exact same importless module a claim authority receives.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { namespaceNormalizer } from "../graph/namespace-unicode/index.mjs";

const file = process.env.ID_NAMESPACE_WASM ??
  new URL("../graph/namespace-unicode/target/wasm32-unknown-unknown/release/id_namespace_unicode.wasm", import.meta.url);
const wasm = await readFile(file);
const module = await WebAssembly.compile(wasm);
const normalize = namespaceNormalizer(module);

test("oracle: importless bounded Wasm ABI rejects malformed UTF-8 and invalid byte limits", async t => {
  assert.deepEqual(WebAssembly.Module.imports(module), []);
  t.diagnostic(JSON.stringify({ bytes: wasm.length, sha256: createHash("sha256").update(wasm).digest("hex") }));
  assert.throws(() => namespaceNormalizer(wasm));
  const empty = await WebAssembly.compile(Uint8Array.of(0, 97, 115, 109, 1, 0, 0, 0));
  assert.throws(() => namespaceNormalizer(empty));
  const { memory, id_namespace_v1_buffer: start, id_namespace_v1_normalize: run } = new WebAssembly.Instance(module).exports;
  assert.throws(() => memory.grow(65), RangeError);
  for (const length of [0, -1, 257]) assert.equal(run(length), 0);
  for (const invalid of [[0x80], [0xc0, 0xaf], [0xed, 0xa0, 0x80], [0xf4, 0x90, 0x80, 0x80]]) {
    new Uint8Array(memory.buffer, start(), invalid.length).set(invalid);
    assert.equal(run(invalid.length), 0);
  }
});

test("oracle: exact raw display and lowercase NFKC per-server keys, including non-BMP and compatibility forms", () => {
  for (const [raw, expected] of [
    ["Cafe\u0301", "café"], ["CAFÉ", "café"], ["KELVIN", "kelvin"], ["Ａｌｉｃｅ", "alice"],
    ["ＯﬃＣＥ", "office"], ["İ", "i\u0307"], ["\u{10400}", "\u{10428}"], ["ΔΟΣ", "δος"],
    ["東京_太郎", "東京_太郎"], ["ПрИвЕт", "привет"], ["भारत", "भारत"],
    ["Developing.Today", "developing.today"], ["U-" + "A".repeat(64), "u-" + "a".repeat(64)],
  ]) {
    const result = normalize(raw);
    assert.deepEqual(Object.keys(result), ["raw", "normalized", "skeleton"]);
    assert.ok(Object.isFrozen(result));
    assert.equal(result.raw, raw);
    assert.equal(result.normalized, expected);
    assert.ok(result.skeleton.length > 0);
    assert.deepEqual(normalize(expected), { ...result, raw: expected });
  }
});

test("oracle: §1 lookalikes share the established skeleton without changing the uniqueness key", () => {
  const established = normalize("paypal");
  for (const raw of [
    "paypa1", "раураl", "pаypal", "раураӏ", "ＰＡＹＰＡ１", "paypa\u200dl", "pay\u200bpal",
    "p\u200caypal", "\ufeffpaypal", "pay\u2060pal", "pay\u034fpal", "pay\ufe0fpal", "pay\u00adpal",
  ]) {
    const result = normalize(raw);
    assert.equal(result.raw, raw);
    assert.notEqual(result.normalized, established.normalized);
    assert.equal(result.skeleton, established.skeleton, raw);
  }
  assert.equal(normalize("modern").skeleton, normalize("rnodern").skeleton);
  assert.notEqual(normalize("payable").skeleton, established.skeleton);
});

test("oracle: forbidden input cannot be silently replaced or converted into qualified names, paths or controls", () => {
  for (const raw of [
    undefined, null, true, 123, [], { toString: () => "name" }, "", " ", "_", ".", "..", "-", "\u0301",
    "\u200b\u200c\ufeff", "a\ud800", "\udfffz", "a\0b", "a\u007fb", "a\u0085b", "a\r\nb",
    "a\u202eb", "a\u2066b", "a\u2028b", "a\u00a0b", " two", "two words", "two ",
    "a/b", "a\\b", "../x", "a@b", "a:b", "a#b", "a?b", "a%2Fb", "a／b", "a＠b",
    "a＼b", "a：b", "a∕b", "a⁄b", "x℀y", "a\u200d/\u200db",
  ]) assert.throws(() => normalize(raw));
  assert.equal(normalize("Still.Valid").normalized, "still.valid");
});

test("oracle: both names fit 256 UTF-8 bytes independently, and skeleton expansion has its own budget", () => {
  assert.equal(normalize("a".repeat(256)).normalized.length, 256);
  const composed = "é".repeat(128);
  assert.equal(normalize(composed).raw, composed);
  assert.ok(Buffer.byteLength(normalize(composed).skeleton) > 256);
  for (const invalid of ["a".repeat(257), "é".repeat(129), "İ".repeat(128), "a".repeat(1 << 20)])
    assert.throws(() => normalize(invalid));
});

test("oracle: repeated calls match the independent JS NFKC model on stable scripts, with idempotent collision keys", () => {
  const alphabet = ["A", "２", "9", "Ｂ", "ö", "Ω", "Å", "Z", "é", "e\u0301", "m", "ﬀ", "京", "я", "ي", "가"];
  let state = 32490;
  for (let i = 0; i < 1024; i++) {
    let raw = "";
    for (let j = 0; j <= i % 24; j++) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      raw += alphabet[state >>> 28];
    }
    const expected = raw.normalize("NFKC").toLowerCase().normalize("NFKC");
    const result = normalize(raw);
    assert.equal(result.normalized, expected);
    assert.equal(normalize(expected).skeleton, result.skeleton);
    assert.equal(normalize(raw.normalize("NFD")).normalized, expected);
  }
});
