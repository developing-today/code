// Run with Node after web/build.sh. Node's own crypto and zlib give MD5,
// SHA-1, SHA-256 and CRC32; BLAKE3 is an independent JavaScript
// implementation checked first against published test vectors.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import zlib from "node:zlib";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/hash-checksum-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
// An independent BLAKE3 reference (hash mode, 32-byte output), written from
// the BLAKE3 paper's pseudocode and checked against the published vectors.
const IV = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
const PERM = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
const rotr = (x, n) => ((x >>> n) | (x << (32 - n))) >>> 0;
function g(v, a, b, c, d, x, y) {
  v[a] = (v[a] + v[b] + x) >>> 0; v[d] = rotr(v[d] ^ v[a], 16);
  v[c] = (v[c] + v[d]) >>> 0; v[b] = rotr(v[b] ^ v[c], 12);
  v[a] = (v[a] + v[b] + y) >>> 0; v[d] = rotr(v[d] ^ v[a], 8);
  v[c] = (v[c] + v[d]) >>> 0; v[b] = rotr(v[b] ^ v[c], 7);
}
function compress(cv, block, counter, len, flags) {
  const v = [...cv, ...IV.slice(0, 4), counter % 2 ** 32, Math.floor(counter / 2 ** 32), len, flags];
  let m = block.slice();
  for (let r = 0; r < 7; r++) {
    g(v, 0, 4, 8, 12, m[0], m[1]); g(v, 1, 5, 9, 13, m[2], m[3]);
    g(v, 2, 6, 10, 14, m[4], m[5]); g(v, 3, 7, 11, 15, m[6], m[7]);
    g(v, 0, 5, 10, 15, m[8], m[9]); g(v, 1, 6, 11, 12, m[10], m[11]);
    g(v, 2, 7, 8, 13, m[12], m[13]); g(v, 3, 4, 9, 14, m[14], m[15]);
    m = PERM.map(i => m[i]);
  }
  return v.slice(0, 8).map((x, i) => (x ^ v[i + 8]) >>> 0);
}
function words(bytes, off, len) {
  const w = new Array(16).fill(0);
  for (let i = 0; i < len; i++) w[i >> 2] |= bytes[off + i] << (8 * (i & 3));
  return w.map(x => x >>> 0);
}
function chunkCv(bytes, start, end, counter, root) {
  let cv = IV.slice();
  const n = Math.max(1, Math.ceil((end - start) / 64));
  for (let b = 0; b < n; b++) {
    const off = start + 64 * b, len = Math.min(64, end - off);
    const flags = (b === 0 ? 1 : 0) | (b === n - 1 ? 2 | root : 0);
    cv = compress(cv, words(bytes, off, len), counter, len, flags);
  }
  return cv;
}
// Recursive tree: the left subtree holds the largest power-of-two number of
// whole chunks that leaves at least one byte for the right.
function node(bytes, start, end, counter, root) {
  if (end - start <= 1024) return chunkCv(bytes, start, end, counter, root);
  let left = 1024;
  while (left * 2 < end - start) left *= 2;
  const l = node(bytes, start, start + left, counter, 0);
  const r = node(bytes, start + left, end, counter + left / 1024, 0);
  return compress(IV, [...l, ...r], 0, 64, 4 | root);
}
function blake3(bytes) {
  const out = node(bytes, 0, bytes.length, 0, 8);
  return out.map(w => [0, 8, 16, 24].map(s => ((w >>> s) & 255).toString(16).padStart(2, "0")).join("")).join("");
}
const pattern = n => Uint8Array.from({ length: n }, (_, i) => i % 251);
const VECTORS = {
  0: "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
  1025: "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444",
  3073: "7124b49501012f81cc7f11ca069ec9226cecb8a2c850cfe644e327d22d3e1cd3",
};
for (const [n, hash] of Object.entries(VECTORS)) assert.equal(blake3(pattern(Number(n))), hash, "vector " + n);
// zlib.crc32 arrived in Node 20.15; the table below is the fallback.
const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = bytes =>
  zlib.crc32 ? zlib.crc32(bytes) >>> 0 : (bytes.reduce((c, b) => crcTable[(c ^ b) & 255] ^ (c >>> 8), 0xffffffff) ^ 0xffffffff) >>> 0;
assert.equal(crc32(Buffer.from("123456789")), 0xcbf43926);
const digestOf = (algo, bytes) => createHash(algo).update(bytes).digest("hex");
const size = n => (n === 0 ? "Empty input, 0 bytes" : n === 1 ? "1 byte" : n + " bytes");
function expected(bytes) {
  return [
    size(bytes.length),
    "MD5 " + digestOf("md5", bytes) + " (weak: collisions take seconds)",
    "SHA-1 " + digestOf("sha1", bytes) + " (weak: collisions shown in 2017)",
    "SHA-256 " + digestOf("sha256", bytes),
    "BLAKE3 " + blake3(bytes),
    "CRC32 " + crc32(bytes).toString(16).toUpperCase().padStart(8, "0") + " (checksum: no protection against tampering)",
  ];
}
let checked = 0;
function check(command, lines) {
  app.update(1, command);
  const records = app.records();
  assert.equal(records.ok, true, command);
  assert.deepEqual(records.lines, lines, command);
  assert.equal(snapshotBody(app.snapshot()), command);
  app.update(1, "reset");
  app.restore(command);
  assert.deepEqual(app.records().lines, lines, command);
  checked++;
}
// Every length around the 55, 56 and 64 byte padding edges, and longer.
const alphabet = "abcdefghijklmnopqrstuvwxyz0123456789 ";
for (let n = 0; n <= 200; n++) {
  const text = Array.from({ length: n }, (_, i) => alphabet[(i * 7 + n) % alphabet.length]).join("");
  check("hash " + text, expected(Buffer.from(text)));
}
for (const text of ["café ☕ 東京", "  two leading spaces", "trailing ", "x".repeat(1000)]) {
  check("hash " + text, expected(Buffer.from(text)));
}
// Whole bytes in hex, including bytes that are not valid UTF-8.
for (let n = 0; n < 256; n += 17) {
  const bytes = Buffer.from(Array.from({ length: n + 1 }, (_, i) => (i * 37 + n) & 255));
  check("hex " + bytes.toString("hex"), [size(bytes.length), ...expected(bytes).slice(1)]);
}
check("crc32 123456789", ["9 bytes", "CRC32 CBF43926 (checksum: no protection against tampering)"]);
check("sha256 abc", ["3 bytes", "SHA-256 ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"]);
for (const [algo, name] of [["md5", "MD5"], ["sha1", "SHA-1"], ["sha256", "SHA-256"]]) {
  const value = digestOf(algo, Buffer.from("verify me"));
  app.update(1, "verify " + value.toUpperCase() + " verify me");
  assert.match(app.records().message, new RegExp("^Matches " + name + "\\."));
  app.update(1, "verify " + value + " verify you");
  assert.match(app.records().message, /^Does not match/);
}
app.update(1, "verify " + blake3(Buffer.from("verify me")) + " verify me");
assert.equal(app.records().message, "Matches BLAKE3.");
console.log("Verified", checked, "hash commands against Node and an independent BLAKE3");
