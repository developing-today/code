import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { collectQuickActions, createToolForm, fieldType, resolveToolDescriptor } from "../player/touch/tool-form.mjs";
import { jobCommands, readJob, safeText, tools } from "../player/touch/tools.mjs";

test("a job line gives its name, fields and command", () => {
  const job = readJob("Split a bill: split {Bill|42.50} {People|3} {Tip, %|18}");
  assert.equal(job.name, "Split a bill");
  assert.deepEqual(job.fields.map(field => field.label), ["Bill", "People", "Tip, %"]);
  assert.deepEqual(jobCommands(job), ["split 42.50 3 18"]);
  assert.deepEqual(jobCommands(job, ["80", " 4 ", "20"]), ["split 80 4 20"]);
});

test("an empty optional field leaves no gap at the end", () => {
  const job = readJob("Pack: pack {Volts|3.7} {Rate?|}");
  assert.equal(job.fields[1].optional, true);
  assert.deepEqual(jobCommands(job), ["pack 3.7"]);
});

test("choices show names and send values", () => {
  const { fields } = readJob("Join: join {With|=- _ :None} {Sex|=m:Male f:Female} {Mode|=major harmonic_minor}");
  assert.deepEqual(fields[0].options.map(option => option.value), ["-", "_", ""]);
  assert.deepEqual(fields[1].options[0], { value: "m", name: "Male" });
  assert.equal(fields[2].options[1].value, "harmonic minor");
  assert.equal(fields[1].start, "m");
});

test("a large box can send one command per line and keeps its indentation", () => {
  const job = readJob("Diff: paste¶{Diff**|a}¶end");
  assert.deepEqual(jobCommands(job, [" kept\n-old\r\n+new"]), ["paste", " kept", "-old", "+new", "end"]);
  assert.deepEqual(jobCommands(readJob("Env: add {Lines**|}"), ["A=1\nB=2"]), ["add A=1", "add B=2"]);
});

test("a field's text may hold braces and bars", () => {
  const job = readJob('Read: json {Document*|{"a":{"b":1}}}');
  assert.deepEqual(jobCommands(job), ['json {"a":{"b":1}}']);
  assert.deepEqual(jobCommands(readJob("Quote: submit {Who|Ana} | {Quote|Hi}")), ["submit Ana | Hi"]);
});

test("the starting value picks the keyboard", () => {
  const types = ["2026-12-24", "2026-12", "22:15", "50:00", "42.50", "-10", "10k"].map(start => fieldType({ start }));
  assert.deepEqual(types, ["date", "month", "time", "text", "number", "number", "text"]);
});

test("every form belongs to an app in the catalog and is complete", async () => {
  const known = new Set(JSON.parse(await readFile(new URL("../src/packaged.json", import.meta.url), "utf8")).map(({ id }) => id));
  for (const [id, jobs] of Object.entries(tools)) {
    assert.ok(known.has(id), id);
    const read = jobs.map(readJob);
    assert.equal(new Set(read.map(job => job.name)).size, read.length, `${id} names a form twice`);
    for (const { name, fields } of read) {
      assert.ok(fields.length, `${id}: ${name}`);
      for (const { label, start, optional, options } of fields) assert.ok(start || optional || options, `${id}: ${name}: ${label} has no example`);
    }
  }
  assert.equal(createToolForm("chess"), null);
});

test("oracle: safeText and jobCommands safely handle throwing toString and null-prototype objects", () => {
  const bomb = () => ({ toString() { throw new Error("boom"); } });
  const nullProto = Object.create(null);
  assert.equal(safeText(null), "");
  assert.equal(safeText(undefined, "fb"), "fb");
  assert.equal(safeText(42), "42");
  assert.equal(safeText(bomb(), "fb"), "fb");
  assert.equal(safeText(nullProto, "fb"), "fb");

  const job = readJob("Pack: pack {Volts|3.7} {Note*|ok}");
  assert.deepEqual(jobCommands(job, [bomb(), nullProto]), ["pack"]);

  const throwingStartField = {};
  Object.defineProperty(throwingStartField, "start", { get() { throw new Error("start boom"); } });
  const throwingLinesField = {};
  Object.defineProperty(throwingLinesField, "lines", { get() { throw new Error("lines boom"); } });
  const throwingLargeField = {};
  Object.defineProperty(throwingLargeField, "large", { get() { throw new Error("large boom"); } });
  const hostileJob = {
    name: "Hostile",
    fields: [throwingStartField, throwingLinesField, throwingLargeField],
    commands: [
      ["run ", 0, " ", nullProto, " ", bomb(), " ", 1, " ", 2],
    ],
  };
  assert.deepEqual(jobCommands(hostileJob), ["run"]);
  assert.deepEqual(jobCommands(hostileJob, ["a", "b", "c"]), ["run a   b c"]);
});

test("oracle: F19 collectQuickActions extracts 1-tap actions across single-enum semantic fallback games including tab 1/2 jobs", () => {
  for (const [id, expectedCmd] of [
    ["holdem", "check"],
    ["gin-rummy", "draw"],
    ["freecell", "auto"],
    ["koi-koi", "koikoi"],
    ["spider-solitaire", "deal"],
    ["pinochle", "trump spades"],
    ["hanabi", "seats 2"],
    ["fifteen-puzzle", "up"],
  ]) {
    const desc = resolveToolDescriptor(id);
    assert.ok(desc, `${id} should resolve descriptor`);
    const actions = collectQuickActions(desc.jobs, desc.source);
    assert.ok(actions.some(a => a.command === expectedCmd), `${id} should expose quick action "${expectedCmd}"`);
    for (const a of actions) {
      assert.ok(a.label.trim().length > 0, `${id} quick action label must be non-empty`);
    }
  }
});

test("oracle: fieldType requires non-empty array options and collectQuickActions falls back on whitespace/Symbol opt.name", () => {
  assert.equal(fieldType({ options: [] }), "text");
  assert.equal(fieldType({ options: {} }), "text");
  assert.equal(fieldType({ options: "yes" }), "text");
  assert.equal(fieldType({ options: [{ value: "x", name: "X" }] }), "select");

  const actions = collectQuickActions([{
    name: "Act",
    fields: [{
      name: "act",
      label: "Action",
      start: "check",
      options: [
        { value: "check", name: "   " },
        { value: "fold", name: Symbol("bad") },
      ],
    }],
    commands: [[0]],
  }]);
  assert.deepEqual(actions.map(a => a.label), ["Check", "Fold"]);
});


