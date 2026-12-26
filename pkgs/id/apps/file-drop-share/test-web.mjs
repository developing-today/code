// Run with Node after web/build.sh. The BLAKE3 below is an independent
// JavaScript implementation, checked first against published test vectors.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// Game-mode guidance (goal, challenge and button lines) sits beside the
// tool's own answer lines; these checks are about the answer.
const isAnswer = (line) =>
  !/^(GOAL|Challenge|Buttons):|^Goal: \d+ \||^Type play to start/.test(line) && !/^(\[[^\]]+\]\s*)+$/.test(line);

const file = new URL("./web/file-drop-share-web.wasm", import.meta.url);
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
// From BLAKE3-team/BLAKE3 test_vectors/test_vectors.json.
const VECTORS = {
  0: "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
  1025: "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444",
  3073: "7124b49501012f81cc7f11ca069ec9226cecb8a2c850cfe644e327d22d3e1cd3",
  31744: "62b6960e1a44bcc1eb1a611a8d6235b6b4b78f32e7abc4fb4c6cdcce94895c47",
  102400: "bc3e3d41a1146b069abffad3c0d44860cf664390afce4d9661f7902e7943e085",
};
for (const [n, hash] of Object.entries(VECTORS)) assert.equal(blake3(pattern(Number(n))), hash, "vector " + n);
assert.equal(blake3(new TextEncoder().encode("abc")), "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85");

const grouped = n => n.toLocaleString("en-US");
const bytesText = n => (n === 1 ? "1 byte" : grouped(n) + " bytes");
let checked = 0;
function run(command) {
  app.update(1, command);
  return app.records();
}
function dropped(name, size, digest, ttl = "1h", limit = 3) {
  return [
    "Ticket d1-" + digest.slice(0, 8) + " for " + name + ", " + bytesText(size),
    "BLAKE3 " + digest,
    "Open for " + ttl + ", " + (limit === 1 ? "1 download" : limit + " downloads") + " allowed",
  ];
}

// The golden fixture: a 1 MB drop with a 1 hour lifetime and 3 downloads.
const golden = blake3(pattern(1000000));
run("reset");
assert.deepEqual(run("drop report.bin 1MB 1h 3").lines.filter(isAnswer), dropped("report.bin", 1000000, golden));
const ticket = "d1-" + golden.slice(0, 8);
const got = (n, left) => [
  "Downloaded report.bin, 1,000,000 bytes, with ticket " + ticket,
  "BLAKE3 verified " + golden,
  left === 0 ? n + " of 3 downloads used; the drop is now closed" : n + " of 3 downloads used, " + left + " left, open for 1h more",
];
assert.deepEqual(run("get " + ticket).lines.filter(isAnswer), got(1, 2));
assert.deepEqual(run("get " + ticket + " " + golden).lines.filter(isAnswer), got(2, 1));
const saved = app.snapshot();
run("reset");
app.restore(saved);
assert.equal(app.snapshot(), saved);
assert.deepEqual(app.records().lines.filter(isAnswer), got(2, 1));
assert.deepEqual(run("get " + ticket).lines.filter(isAnswer), got(3, 0));
const fourth = run("get " + ticket);
assert.equal(fourth.ok, false);
assert.deepEqual(fourth.lines.filter(isAnswer), got(3, 0));
checked++;

// Every size the tree shape distinguishes, and the largest allowed drop.
const sizes = [0, 1, 63, 64, 65, 1023, 1024, 1025, 2047, 2048, 2049, 3072, 3073, 4095, 4097, 5121, 65535, 65537, 100000, 999999, 1048576];
for (const size of sizes) {
  run("reset");
  assert.deepEqual(run("drop f.bin " + size + " 2h 5").lines.filter(isAnswer), dropped("f.bin", size, blake3(pattern(size)), "2h", 5), "size " + size);
  const restored = app.snapshot();
  run("reset");
  app.restore(restored);
  assert.equal(app.snapshot(), restored, "restore " + size);
  checked++;
}
for (const [size, unit] of [[64, "KiB"], [512, "KB"], [1, "MiB"]]) {
  const bytes = size * { KiB: 1024, KB: 1000, MiB: 1048576 }[unit];
  run("reset");
  assert.deepEqual(run("drop u.bin " + size + unit).lines.filter(isAnswer), dropped("u.bin", bytes, blake3(pattern(bytes))));
  checked++;
}

// Text drops hash their UTF-8 bytes.
for (const text of ["abc", "meet at noon", "café ☕ 東京", "x".repeat(140)]) {
  run("reset");
  const bytes = new TextEncoder().encode(text);
  assert.deepEqual(run("text note.txt " + text).lines.filter(isAnswer), dropped("note.txt", bytes.length, blake3(bytes)), text);
  checked++;
}

// The lease ends exactly at its lifetime, and a revoked ticket is refused.
run("reset");
run("drop a.bin 10 15m 2");
const t = "d1-" + blake3(pattern(10)).slice(0, 8);
run("wait 14m");
assert.equal(run("get " + t).lines.filter(isAnswer)[2], "1 of 2 downloads used, 1 left, open for 1m more");
run("wait 59s");
assert.equal(run("get " + t).ok, true);
run("reset");
run("drop a.bin 10 15m 2");
run("wait 15m");
assert.equal(run("get " + t).message, "Ticket " + t + " expired 15m after it was dropped, so it is refused.");
run("reset");
run("drop a.bin 10");
run("revoke " + t);
assert.equal(run("get " + t).message, "Ticket " + t + " was revoked, so it is refused.");

// A snapshot whose bytes no longer match its digest does not restore.
run("reset");
run("text note.txt abc");
const good = app.snapshot();
app.restore(good.replace(" abc\n", " abd\n"));
assert.equal(app.snapshot(), (run("reset"), app.snapshot()));
app.restore(good);
assert.equal(app.snapshot(), good);
console.log("Verified", checked, "drops against an independent BLAKE3");
