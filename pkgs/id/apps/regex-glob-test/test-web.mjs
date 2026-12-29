// Run with Node after web/build.sh. JavaScript's own RegExp engine is the
// independent oracle for matches, and a separate glob-to-RegExp translation
// is the oracle for globs. Inputs are ASCII, so byte and UTF-16 offsets agree.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/regex-glob-test-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
let tested = 0;
function check(command, expected) {
  app.update(1, command);
  const records = app.records();
  assert.equal(records.ok, true, command);
  assert.deepEqual(records.lines, expected, command);
  assert.equal(snapshotBody(app.snapshot()), command);
  app.update(1, "reset");
  app.restore(command);
  assert.deepEqual(app.records().lines, expected, command);
  tested++;
}
// Group spans come from the d flag, so recompute matches with it.
function withIndices(pattern, text) {
  const re = new RegExp(pattern, "gd");
  const out = [];
  let m;
  while (out.length < 11 && (m = re.exec(text)) !== null) {
    out.push(m);
    if (m[0].length === 0) re.lastIndex++;
  }
  return out;
}
function oracle(pattern, text) {
  const ms = withIndices(pattern, text);
  const groups = new RegExp(pattern + "|").exec("").length - 1;
  const subject = `${pattern} in "${text}"`;
  const head =
    ms.length === 0
      ? `No match of ${subject}`
      : ms.length === 1
        ? `1 match of ${subject}`
        : ms.length > 10
          ? `More than 10 matches of ${subject}; the first 10 follow`
          : `${ms.length} matches of ${subject}`;
  const lines = [head];
  ms.slice(0, 10).forEach((m, i) => {
    lines.push(
      `Match ${i + 1} at ${m.index}-${m.index + m[0].length}: "${m[0]}"`,
    );
    for (let g = 1; g <= groups; g++) {
      if (m[g] === undefined) lines.push(`  Group ${g} did not take part`);
      else
        lines.push(
          `  Group ${g} at ${m.indices[g][0]}-${m.indices[g][1]}: "${m[g]}"`,
        );
    }
  });
  return lines;
}
// The golden fixture, by hand.
check("match ^(\\w+)@(\\w+)\\.com$ sam@mail.com", [
  '1 match of ^(\\w+)@(\\w+)\\.com$ in "sam@mail.com"',
  'Match 1 at 0-12: "sam@mail.com"',
  '  Group 1 at 0-3: "sam"',
  '  Group 2 at 4-8: "mail"',
]);
check("glob *.roc main.roc main.rs", [
  "main.roc matches *.roc",
  "main.rs does not match *.roc",
]);
const patterns = [
  "a+",
  "a*",
  "a?",
  "a+?",
  "a*?b",
  "ab|a",
  "a|ab",
  "(a)|(b)",
  "(a)(b)?",
  "(?:ab)+",
  "(ab|cd)e",
  "x{0}",
  "\\d+",
  "\\d{2,3}",
  "\\d{2,3}?",
  "\\d{2,}",
  "\\D+",
  "\\w+",
  "\\W",
  "\\s+",
  "\\S+",
  "\\bcat\\b",
  "\\Bat",
  "[a-c]+",
  "[^a-c]+",
  "[a-c-]+",
  "[\\d.]+",
  "[^\\s]+",
  "^\\w+",
  "\\w+$",
  "^$",
  "^",
  "$",
  ".",
  ".+",
  ".*?",
  "c.t",
  "c[aeiou]t",
  "(c)(a)(t)",
  "(\\w+)@(\\w+)\\.com",
  "<.+?>",
  "<.+>",
  "(\\d+)-(\\d+)",
  "\\.",
  "\\$\\d+",
  "(a|b)*c",
  "(?:a|b){2}",
  "a{3}",
  "b{1,2}a",
  "colou?r",
  "gr(a|e)y",
  "[A-Z][a-z]+",
  "\\w+?\\d",
];
const texts = [
  "",
  "a",
  "aaa",
  "baaab",
  "abab",
  "abcde",
  "12345",
  "2026-12-16",
  "cat concat cat.",
  "<a><b>",
  "sam@mail.com and kim@site.com",
  "color colour",
  "gray grey",
  "Hello World",
  "a.b.c",
  "$42 or $7",
  "aabbc",
  "ccc",
];
for (const p of patterns)
  for (const t of texts) {
    const command = t === "" ? `match ${p}` : `match ${p} ${t}`;
    check(command, oracle(p, t));
  }
// Globs against an independent translation to a JavaScript RegExp.
function globSource(glob) {
  let out = "";
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === "*" && glob[i + 1] === "*") {
      if (glob[i + 2] === "/") {
        out += "(?:.*/)?";
        i += 2;
      } else {
        out += ".*";
        i += 1;
      }
    } else if (c === "*") out += "[^/]*";
    else if (c === "?") out += "[^/]";
    else if (c === "[") {
      const end = glob.indexOf("]", i + 2);
      let body = glob.slice(i + 1, end);
      if (body[0] === "!") body = "^" + body.slice(1);
      out += "[" + body + "]";
      i = end;
    } else if (c === "{") {
      const end = glob.indexOf("}", i);
      out +=
        "(?:" +
        glob
          .slice(i + 1, end)
          .split(",")
          .map(globSource)
          .join("|") +
        ")";
      i = end;
    } else if (c === "\\") {
      out += "\\" + glob[i + 1];
      i += 1;
    } else out += c.replace(/[.+^$()|]/g, "\\$&");
  }
  return out;
}
const globRegex = (glob) => new RegExp("^" + globSource(glob) + "$", "s");
const globs = [
  "*.roc",
  "*",
  "**",
  "src/*",
  "src/**",
  "src/**/*.roc",
  "**/*.md",
  "?.txt",
  "??",
  "[a-c]*",
  "[!a-c]*",
  "*.{js,ts}",
  "{src,lib}/*",
  "a\\*b",
  "*/*",
  "*.*",
];
const paths = [
  "main.roc",
  "main.rs",
  "a.txt",
  "ab",
  "src/main.roc",
  "src/a/b/x.roc",
  "lib/x.js",
  "README.md",
  "doc/a/b.md",
  "a*b",
  "b.ts",
  ".hidden",
  "x",
];
for (const g of globs) {
  for (let i = 0; i < paths.length; i += 5) {
    const chunk = paths.slice(i, i + 5);
    const re = globRegex(g);
    check(
      `glob ${g} ${chunk.join(" ")}`,
      chunk.map((p) =>
        re.test(p) ? `${p} matches ${g}` : `${p} does not match ${g}`,
      ),
    );
  }
}
// The explanation of the golden fixture.
check("explain ^(\\w+)@(\\w+)\\.com$", [
  "^(\\w+)@(\\w+)\\.com$ means:",
  "- the start of the text",
  "- group 1, captured:",
  "  - one or more times:",
  "    - a word character (letter, digit or _)",
  '- the character "@"',
  "- group 2, captured:",
  "  - one or more times:",
  "    - a word character (letter, digit or _)",
  '- the text ".com"',
  "- the end of the text",
]);
// Bad input is a typed error that keeps the last result.
const kept = app.records().lines;
for (const bad of [
  "match (ab x",
  "match ab) x",
  "match *a x",
  "match a** x",
  "match [z-a] x",
  "match [abc x",
  "match a{3,1} x",
  "match a{101} x",
  "match \\q x",
  "match (?=a) x",
  "match (a{100}){100} x",
  "glob [abc x",
  "glob {a,b x",
  "glob *.roc",
  "explain",
  "match",
  "nonsense",
]) {
  app.update(1, bad);
  const r = app.records();
  assert.equal(r.ok, false, bad);
  assert.deepEqual(r.lines, kept, bad);
}
app.update(1, "match " + "a".repeat(200));
assert.equal(app.records().ok, false);
console.log(
  `Verified ${tested} regex-glob-test commands against JavaScript's RegExp engine and a glob translation.`,
);
