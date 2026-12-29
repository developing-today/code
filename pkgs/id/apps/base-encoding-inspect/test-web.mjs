// Run with Node after web/build.sh. Node's Buffer gives hex, base64 and
// base64url; base32 and base58 come from small independent encoders below,
// checked first against RFC 4648 and Bitcoin Core test vectors.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/base-encoding-inspect-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const B32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
function base32(bytes) {
  let bits = "";
  for (const b of bytes) bits += b.toString(2).padStart(8, "0");
  let out = "";
  for (let i = 0; i < bits.length; i += 5) out += B32[parseInt(bits.slice(i, i + 5).padEnd(5, "0"), 2)];
  return out + "=".repeat((8 - (out.length % 8)) % 8);
}
const B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
function base58(bytes) {
  let n = 0n;
  for (const b of bytes) n = n * 256n + BigInt(b);
  let out = "";
  while (n > 0n) {
    out = B58[Number(n % 58n)] + out;
    n /= 58n;
  }
  let zeros = 0;
  while (zeros < bytes.length && bytes[zeros] === 0) zeros++;
  return "1".repeat(zeros) + out;
}
const rfc = ["", "f", "fo", "foo", "foob", "fooba", "foobar"].map(s => base32(Buffer.from(s)));
assert.deepEqual(rfc, ["", "MY======", "MZXQ====", "MZXW6===", "MZXW6YQ=", "MZXW6YTB", "MZXW6YTBOI======"]);
assert.equal(base58(Buffer.from("00eb15231dfceb60925886b67d065299925915aeb172c06647", "hex")), "1NS17iag9jJgTHD1VXjvLCEnZuQ3rJDE9L");
assert.equal(base58(Buffer.from("bf4f89001e670274dd", "hex")), "3SEo3LWLoPntC");
assert.equal(base58(Buffer.alloc(10)), "1111111111");
const size = n => (n === 1 ? "1 byte" : n + " bytes");
function asText(bytes) {
  try {
    const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    return bytes.every(b => b >= 32 && b !== 127) ? text : "(not printable UTF-8)";
  } catch {
    return "(not printable UTF-8)";
  }
}
const buttonRow = "Buttons: [play] [guess] [hint] [undo] [next] [quit] [reset]";
const goalLine = "GOAL: clear all 6 decode rounds (hex, base64, base32, base58, longer base64, longer hex). Type play to start.";
function expected(bytes) {
  if (bytes.length === 0) return [goalLine, "Empty input, 0 bytes", buttonRow];
  return [
    goalLine,
    size(bytes.length),
    "Text " + asText(bytes),
    "Hex " + bytes.toString("hex"),
    "Base32 " + base32(bytes),
    "Base58 " + base58(bytes),
    "Base64 " + bytes.toString("base64"),
    "Base64url " + bytes.toString("base64url"),
    buttonRow,
  ];
}
let checked = 0;
function check(command, lines) {
  app.update(1, command);
  const records = app.records();
  assert.equal(records.ok, true, command + ": " + records.message);
  // The idle prompt for the decode challenge leads the answer lines.
  assert.deepEqual(records.lines.filter((line) => !line.startsWith("Decode challenge:")), lines, command);
  assert.equal(snapshotBody(app.snapshot()), command);
  app.update(1, "reset");
  app.restore(command);
  assert.deepEqual(app.records().lines.filter((line) => !line.startsWith("Decode challenge:")), lines, command);
  checked++;
}
// The issue's worked example, and the fixture's base58 string, which is
// "hello world".
check("encode hello", expected(Buffer.from("hello")));
assert.deepEqual(expected(Buffer.from("hello")).slice(4, 8), ["Base32 NBSWY3DP", "Base58 Cn8eVZg", "Base64 aGVsbG8=", "Base64url aGVsbG8"]);
check("base58 StV1DL6CwTryKyV", expected(Buffer.from("hello world")));
// Every length to 120, with leading zero bytes for base58, decoded back
// from each encoding.
let seed = 7;
const next = () => (seed = (seed * 48271) % 2147483647) & 255;
for (let n = 0; n <= 120; n++) {
  const bytes = Buffer.from(Array.from({ length: n }, (_, i) => (i < n % 4 ? 0 : next())));
  const lines = expected(bytes);
  if (n > 0) check("hex " + bytes.toString("hex"), lines);
  if (n > 0) check("base32 " + base32(bytes), lines);
  if (n > 0) check("base58 " + base58(bytes), lines);
  if (n > 0) check("base64 " + bytes.toString("base64"), lines);
  if (n > 0) check("base64url " + bytes.toString("base64url"), lines);
}
for (const text of ["café ☕ 東京", "  two leading spaces", "trailing ", "x".repeat(700), ""]) {
  check(text === "" ? "encode" : "encode " + text, expected(Buffer.from(text)));
}
// The first character outside each alphabet is named by position.
const cases = [
  ["hex 68656c6c6g", "Hex cannot contain 'g' at position 10. Hex uses only 0 to 9 and a to f."],
  ["base32 NBSWY0DP", "Base32 cannot contain '0' at position 6."],
  ["base58 Cn8eVZIg", "Base58 cannot contain 'I' at position 7. Base58 leaves out 0, O, I and l so that no two characters look alike."],
  ["base64 aGVs_G8=", "Base64 cannot contain '_' at position 5. It looks like base64url: try base64url."],
  ["base64url aGVs/G8", "Base64url cannot contain '/' at position 5. It looks like standard base64: try base64."],
  ["base64 aGVsbG8==", "The = padding does not fit: Base64 pads to a multiple of 4 characters."],
  ["base32 NBSWY3", "6 Base32 characters do not make whole bytes: one is missing or extra."],
];
app.update(1, "encode hello");
for (const [command, message] of cases) {
  app.update(1, command);
  const records = app.records();
  assert.equal(records.ok, false, command);
  assert.equal(records.message, message, command);
  assert.deepEqual(records.lines.filter((line) => !line.startsWith("Decode challenge:")), expected(Buffer.from("hello")), command);
  assert.equal(snapshotBody(app.snapshot()), "encode hello");
}
app.update(1, "detect aGVsbG8=");
assert.equal(app.records().message, "Base64 and Base64url accept this text.");
console.log("Verified", checked, "commands against Node's Buffer and independent base32 and base58 encoders");
