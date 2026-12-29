// Usage: node pkgs/id/apps/data-schema-format/test-web.mjs after building the web target.
// Oracle: JavaScript's own JSON.parse and JSON.stringify. Seeded random
// documents are entered line by line; the formatted and minified output must
// match JSON.stringify exactly, and JSON -> TOML -> KDL -> JSON must give back
// the same data. Snapshots must restore the same panel.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/data-schema-format-web.wasm", import.meta.url));
const app = await WebWasmApp.instantiate(bytes);

// The worked examples.
app.update(1, 'json {"a":1}');
app.update(1, "format");
assert.deepEqual(app.records().lines, ["{", '  "a": 1', "}"]);
app.update(1, 'json {"a":[1,2]}');
app.update(1, "to toml");
assert.deepEqual(app.records().lines, ["a = [1, 2]"]);

// Arcade challenge smoke (seed-agnostic): document commands pause, hint
// is available on credit, and quit restores the exact pre-challenge view.
app.update(1, "Challenge");
assert.match(app.records().message, /DANGER/);
assert.equal(app.records().challenge.state, 1);
app.update(1, "format");
assert.match(app.records().message, /DANGER/);
app.update(1, "Hint");
assert.equal(app.records().ok, true);
assert.equal(app.records().challenge.debt, 30);
app.update(1, "Status");
assert.equal(app.records().ok, true);
app.update(1, "Quit");
assert.equal(app.records().challenge.state, 0);
assert.deepEqual(app.records().lines, ["a = [1, 2]"]);

let seed = 20261216;
const rand = n => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed % n;
};
const keys = ["a", "b", "c d", "x.y", "-z", "é", "say \"hi\"", "n_1"];
const strings = ["", "plain", "quote \" and \\ slash", "line\nbreak\ttab", "\u0001ctl", "ünï😀", "a/b"];
const numbers = [0, 7, -12, 1.5, -0.25, 1000000, 3.125];
function scalar(allowNull) {
  const pick = rand(allowNull ? 4 : 3);
  if (pick === 0) return strings[rand(strings.length)];
  if (pick === 1) return numbers[rand(numbers.length)];
  if (pick === 2) return rand(2) === 0;
  return null;
}
function value(depth, allowNull, allowEmpty) {
  const pick = depth >= 3 ? 0 : rand(4);
  if (pick <= 1) return scalar(allowNull);
  if (pick === 2) {
    const n = rand(4) + (allowEmpty ? 0 : 1);
    return Array.from({ length: n }, () => value(depth + 1, allowNull, allowEmpty));
  }
  return object(depth + 1, allowNull, allowEmpty);
}
function object(depth, allowNull, allowEmpty) {
  const out = {};
  const n = rand(4) + (allowEmpty || depth > 0 ? 0 : 1);
  for (let i = 0; i < n; i++) out[keys[rand(keys.length)]] = value(depth, allowNull, allowEmpty);
  return out;
}
// Keep each document within the 1000-byte line limit.
function small(make) {
  for (;;) {
    const doc = make();
    if (JSON.stringify(doc).length <= 600) return doc;
  }
}
function enter(syntax, text) {
  const lines = text.split("\n");
  app.update(1, `${syntax} ${lines[0]}`);
  for (const line of lines.slice(1)) app.update(1, `add ${line}`);
  assert.equal(app.records().lines.length, lines.length);
}
const lines = () => app.records().lines;

let checked = 0;
for (let round = 0; round < 60; round++) {
  const any = small(() => (round % 3 === 0 ? value(0, true, true) : object(0, true, true)));
  const pretty = JSON.stringify(any, null, 2);
  enter("json", JSON.stringify(any));
  app.update(1, "format");
  assert.deepEqual(lines(), pretty.split("\n"), `format ${pretty}`);
  app.update(1, "minify");
  assert.deepEqual(lines(), [JSON.stringify(any)]);
  enter("json", pretty);
  app.update(1, "minify");
  assert.deepEqual(lines(), [JSON.stringify(any)], "multi-line input");
  const saved = app.snapshot();
  const resumed = await WebWasmApp.instantiate(bytes);
  resumed.restore(saved);
  assert.equal(resumed.view(), app.view());

  // Lossless conversions round trip; key order may change, data may not.
  const data = small(() => object(0, false, false));
  enter("json", JSON.stringify(data));
  app.update(1, "to toml");
  assert.equal(app.records().ok, true, app.records().message);
  app.update(1, "to kdl");
  assert.equal(app.records().ok, true, app.records().message);
  app.update(1, "to json");
  assert.equal(app.records().ok, true, app.records().message);
  assert.deepEqual(JSON.parse(lines().join("\n")), data, JSON.stringify(data));
  checked++;
}

// Malformed documents are refused with a position and keep the draft.
for (const bad of ['{"a" 1}', "[1,]", "[01]", '{"a":tru}', '"open', "{} {}"]) {
  enter("json", bad);
  const before = lines();
  app.update(1, "check");
  assert.equal(app.records().ok, false, bad);
  assert.match(app.records().message, /^Line \d+, column \d+: /, bad);
  assert.throws(() => JSON.parse(bad));
  assert.deepEqual(lines(), before);
}
console.log(`data-schema-format matched JSON.stringify and round-tripped ${checked} documents through TOML and KDL`);
