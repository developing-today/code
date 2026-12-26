// Run with Node after web/build.sh. BigInt arithmetic and Date are an
// independent oracle for the app's byte-list arithmetic.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/uuid-ulid-inspect-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const crockford = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const toUlid = n => { let s = ""; for (let i = 0; i < 26; i++) { s = crockford[Number(n % 32n)] + s; n /= 32n; } return s; };
const hex = n => n.toString(16).padStart(32, "0");
const toUuid = n => { const h = hex(n); return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`; };
let seed = 0x9e3779b97f4a7c15n;
const next = () => { seed = (seed * 6364136223846793005n + 1442695040888963407n) % (1n << 64n); return seed; };
const random128 = () => (next() << 64n) | next();
const iso = ms => new Date(Number(ms)).toISOString();
const grouped = n => n.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",");
// The button row the challenge mode adds is not part of a result.
const resultLines = () => app.records().lines.filter((line) => !line.startsWith("Buttons:"));
let tested = 0;
const ids = [];
for (let round = 0; round < 60; round++) {
  // A version 7 UUID with a time between 1970 and 2200.
  const ms = next() % 7258118400000n;
  const v7 = (ms << 80n) | (7n << 76n) | (random128() & ((1n << 76n) - 1n) & ~(0xfn << 76n) & ~(3n << 62n)) | (2n << 62n);
  app.update(1, "inspect " + toUuid(v7).toUpperCase());
  let lines = resultLines();
  assert.deepEqual(lines, [`UUID ${toUuid(v7)}`, "Version 7: Unix time, ordered", "Variant: RFC 4122 (RFC 9562)", `Time: ${iso(ms)}`, `Unix milliseconds: ${grouped(ms)}`, `As ULID: ${toUlid(v7)}`]);
  // The v2 snapshot adds a checksum after the command.
  assert.match(snapshotBody(app.snapshot()), new RegExp(`^v2;inspect ${toUuid(v7)};check \\d+$`));
  app.update(1, "reset");
  app.restore("inspect " + toUuid(v7));
  assert.deepEqual(resultLines(), lines);
  // A random ULID.
  const ulid = random128() >> 2n;
  app.update(1, "inspect " + toUlid(ulid).toLowerCase());
  lines = resultLines();
  const ulidMs = ulid >> 80n;
  assert.equal(lines[0], `ULID ${toUlid(ulid)}`);
  assert.equal(lines[2], `Unix milliseconds: ${grouped(ulidMs)}`);
  assert.equal(lines[3], `Randomness: ${hex(ulid).slice(12)}`);
  assert.equal(lines[4], `As UUID: ${toUuid(ulid)}`);
  if (ulidMs < 8640000000000000n) assert.equal(lines[1], `Time: ${iso(ulidMs)}`);
  // A version 4 UUID shows no time.
  const v4 = (random128() & ~(0xfn << 76n) & ~(3n << 62n)) | (4n << 76n) | (2n << 62n);
  app.update(1, "inspect {" + toUuid(v4) + "}");
  assert.deepEqual(resultLines(), [`UUID ${toUuid(v4)}`, "Version 4: random", "Variant: RFC 4122 (RFC 9562)", `As ULID: ${toUlid(v4)}`]);
  ids.push(v7, ulid, v4);
  tested += 3;
}
for (let start = 0; start + 8 <= ids.length; start += 8) {
  const group = ids.slice(start, start + 8);
  const words = group.map((n, i) => (i % 2 ? toUlid(n) : toUuid(n)));
  app.update(1, "sort " + words.join(" "));
  const order = group.map((n, i) => [n, i]).sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : a[1] - b[1]));
  const shown = resultLines().slice(1).map(line => line.split(" ")[1]);
  assert.deepEqual(shown, order.map(([, i]) => words[i].toLowerCase() === words[i] ? words[i] : words[i]));
  const [a, b] = [group[0], group[1]];
  app.update(1, `compare ${toUuid(a)} ${toUlid(b)}`);
  const expected = a === b ? "the same 128-bit value" : a < b ? "the first sorts before the second" : "the first sorts after the second";
  assert.equal(resultLines()[2], "Order: " + expected);
  tested += 8;
}
console.log("Verified", tested, "identifiers, conversions, sorts and restores");
