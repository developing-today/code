import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { collectQuickActions, createToolForm, fieldType, legacyLedFormCommand, resolveToolDescriptor } from "../player/touch/tool-form.mjs";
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

  // safeText rejects symbols (never emits "Symbol(...)")
  assert.equal(safeText(Symbol("x"), "fb"), "fb");
  assert.equal(safeText(Symbol("x")), "");
  const symActions = collectQuickActions([{
    name: "Act",
    fields: [{
      name: "act",
      label: "Action",
      start: "check",
      options: [
        { value: Symbol("bad"), name: "Bad" },
        { value: "fold", name: "Fold" },
      ],
    }],
    commands: [[0]],
  }]);
  assert.deepEqual(symActions.map(a => a.command), ["fold"]);
  assert.ok(symActions.every(a => !a.command.includes("Symbol(") && !a.label.includes("Symbol(")));
});

test("oracle: createToolForm syncs programmatic select/input values on submit even without synthetic input/change events", async () => {
  const { schemaToJobs } = await import("../player/touch/tool-form.mjs");
  const jobs = schemaToJobs({
    jobs: [{
      name: "Act",
      fields: [{ name: "a", label: "A", options: [{ value: Symbol("y"), name: "Y" }, { value: "ok", name: "OK" }] }],
      commands: [[0]],
    }],
  });
  assert.ok(jobs[0].fields[0].options.every(o => !String(o.value).includes("Symbol(")));

  const makeEl = tag => {
    const listeners = new Map();
    const el = {
      tagName: tag.toUpperCase(),
      className: "",
      textContent: "",
      type: "",
      value: "",
      hidden: false,
      disabled: false,
      noValidate: false,
      dataset: {},
      children: [],
      attrs: new Map(),
      setAttribute(k, v) { this.attrs.set(k, String(v)); },
      getAttribute(k) { return this.attrs.get(k) ?? null; },
      append(...nodes) { for (const n of nodes) if (n && typeof n === "object") this.children.push(n); },
      replaceChildren(...nodes) { this.children = []; this.append(...nodes); },
      addEventListener(t, fn) {
        if (!listeners.has(t)) listeners.set(t, []);
        listeners.get(t).push(fn);
      },
      dispatchEvent(ev) {
        for (const fn of listeners.get(ev.type) ?? []) fn(ev);
      },
      focus() {},
      querySelectorAll(sel) {
        const out = [];
        const walk = n => {
          for (const c of n.children ?? []) {
            if (c.tagName === sel.toUpperCase()) out.push(c);
            walk(c);
          }
        };
        walk(this);
        return out;
      },
      querySelector(sel) { return this.querySelectorAll(sel)[0] ?? null; },
    };
    return el;
  };
  const oldDoc = Object.getOwnPropertyDescriptor(globalThis, "document");
  const oldOpt = Object.getOwnPropertyDescriptor(globalThis, "Option");
  Object.defineProperty(globalThis, "document", {
    value: { createElement: makeEl },
    configurable: true,
  });
  Object.defineProperty(globalThis, "Option", {
    value: function Option(text, value) {
      const opt = makeEl("option");
      opt.textContent = String(text ?? "");
      opt.value = String(value ?? text ?? "");
      return opt;
    },
    configurable: true,
  });
  try {
    const dispatched = [];
    const root = createToolForm("holdem", cmds => dispatched.push(cmds));
    const select = root.querySelector("select");
    const form = root.querySelector("form");
    assert.ok(select && form);
    // Programmatic/autofill update WITHOUT dispatching input/change
    select.value = "fold";
    form.dispatchEvent({ type: "submit", preventDefault() {} });
    assert.deepEqual(dispatched, [["fold"]], "submit must sync select.value directly before validating and dispatching");
  } finally {
    if (oldDoc) Object.defineProperty(globalThis, "document", oldDoc);
    else delete globalThis.document;
    if (oldOpt) Object.defineProperty(globalThis, "Option", oldOpt);
    else delete globalThis.Option;
  }
});

function withFormDocument(run) {
  const makeEl = tag => {
    const listeners = new Map();
    const el = {
      tagName: tag.toUpperCase(), className: "", textContent: "", type: "", value: "",
      hidden: false, disabled: false, noValidate: false, dataset: {}, children: [], attrs: new Map(),
      setAttribute(k, v) { this.attrs.set(k, String(v)); },
      getAttribute(k) { return this.attrs.get(k) ?? null; },
      append(...nodes) { for (const n of nodes) if (n && typeof n === "object") this.children.push(n); },
      replaceChildren(...nodes) { this.children = []; this.append(...nodes); },
      addEventListener(t, fn) { if (!listeners.has(t)) listeners.set(t, []); listeners.get(t).push(fn); },
      dispatchEvent(ev) { for (const fn of listeners.get(ev.type) ?? []) fn(ev); },
      focus() {},
      querySelectorAll(sel) {
        const out = [];
        const walk = n => { for (const c of n.children ?? []) {
          if (c.tagName === sel.toUpperCase()) out.push(c);
          walk(c);
        } };
        walk(this);
        return out;
      },
      querySelector(sel) { return this.querySelectorAll(sel)[0] ?? null; },
    };
    return el;
  };
  const oldDoc = Object.getOwnPropertyDescriptor(globalThis, "document");
  const oldOpt = Object.getOwnPropertyDescriptor(globalThis, "Option");
  Object.defineProperty(globalThis, "document", { value: { createElement: makeEl }, configurable: true });
  Object.defineProperty(globalThis, "Option", {
    value: function Option(text, value) {
      const opt = makeEl("option");
      opt.textContent = String(text ?? "");
      opt.value = String(value ?? text ?? "");
      return opt;
    },
    configurable: true,
  });
  try {
    run();
  } finally {
    if (oldDoc) Object.defineProperty(globalThis, "document", oldDoc);
    else delete globalThis.document;
    if (oldOpt) Object.defineProperty(globalThis, "Option", oldOpt);
    else delete globalThis.Option;
  }
}

test("oracle: guest records own only the viewer navigation field", () => {
  withFormDocument(() => {
    const deck = createToolForm("decks", () => {});
    const sync = (clamped_index, preserve) => deck.syncViewer({ app_id: "decks", clamped_index }, preserve);
    const field = deck.querySelector("input");
    sync(3);
    assert.equal(field.value, "3");
    field.value = "2";
    sync(3, true);
    assert.equal(field.value, "2", "resize preserves an edit");
    sync(3);
    assert.equal(field.value, "3", "unchanged guest index wins after rejection");
    deck.querySelectorAll("button").find(b => b.textContent === "New deck").dispatchEvent({ type: "click" });
    const draft = deck.querySelector("textarea");
    draft.value = "# Draft";
    sync(0);
    assert.equal(draft.value, "# Draft");
    deck.querySelectorAll("button").find(b => b.textContent === "Go to slide").dispatchEvent({ type: "click" });
    assert.equal(deck.querySelector("input").value, "0");

    const graph = createToolForm("graph-explorer", () => {});
    for (const radius of [1, 2, 3, 4, 0, 5, "1", null]) {
      graph.syncViewer({ app_id: "graph-explorer", radius });
      assert.equal(graph.querySelector("select").value, String([1, 2, 3, 4].includes(radius) ? radius : 4));
    }
    assert.equal(createToolForm("resistor-code", () => {}).syncViewer, undefined);
  });
});

test("oracle: navigation mirrors only exact fixture records and never dispatches query secrets", () => {
  withFormDocument(() => {
    for (const [id, key, value] of [
      ["gemini-viewer", "url", "gemini://capsule.local:1965/about"],
      ["gopher-viewer", "selector", "/"],
      ["html-viewer", "path", "/apps/docs-viewer"],
    ]) {
      const sent = [];
      const viewer = createToolForm(id, commands => sent.push(commands));
      const sync = (location, preserve) => viewer.syncViewer({ app_id: id, [key]: location }, preserve);
      const field = viewer.querySelector("input");
      sync(value);
      assert.equal(field.value, value);
      field.value = "draft";
      sync(value, true);
      assert.equal(field.value, "draft");
      for (const bad of [null, 1, value + "?token=test", value + "#private", "gemini://user:pw@capsule.local:1965/"]) {
        sync(bad);
        assert.equal(field.value, "");
        assert.match(field.placeholder, /hidden/);
      }
      sync(value);
      field.value = value + "?token=test";
      viewer.querySelector("form").dispatchEvent({ type: "submit", preventDefault() {} });
      assert.deepEqual(sent, []);
      assert.equal(field.value, value);
    }
  });
});

test("oracle: restored snapshot commands select matching tool jobs and inputs", () => {
  withFormDocument(() => {
    for (const [id, command, jobName, values] of [
      ["subnet-cidr", "cidr 192.0.2.129/26", "Network", ["192.0.2.129/26"]],
      ["resistor-code", "bands4 red red red gold", "4 bands", ["red", "red", "red", "gold"]],
      ["ohms-led-divider", "led supply=5 vf=2 i=20mA count=1", "LED resistor", ["5", "2", "20", "1"]],
    ]) {
      const root = createToolForm(id, () => {}, { initialCommand: command });
      const active = root.querySelectorAll("button").find(button => button.getAttribute("aria-pressed") === "true");
      assert.equal(active?.textContent, jobName, id + " active job");
      const controls = [
        ...root.querySelectorAll("input"),
        ...root.querySelectorAll("select"),
        ...root.querySelectorAll("textarea"),
      ];
      assert.deepEqual(controls.map(control => control.value), values, id + " restored inputs");
    }
  });
});




test("legacy OHMS1 LED form only fills matching milliamp values without altering the snapshot", () => {
  const base={v:"OHMS1",game_on:0,input:"led supply=5 vf=2 i=20mA"};
  assert.equal(legacyLedFormCommand(base),"led supply=5 vf=2 i=20mA count=1");
  assert.equal(base.input,"led supply=5 vf=2 i=20mA");
  assert.equal(legacyLedFormCommand({...base,input:"led supply=9 vf=2 i=15mA count=2"}),"led supply=9 vf=2 i=15mA count=2");
  for (const snapshot of [{...base,game_on:1},{...base,v:"other"},{...base,input:"led supply=5 vf=2 i=0.02A"},{...base,input:"led supply=5 vf=2 i=20mA trailing"}])
    assert.equal(legacyLedFormCommand(snapshot),"");
});

test("oracle: forums, issue-board, vault, and workspace-pages tool forms match core/App.roc command syntax", () => {
  const jobByName = (id, name) => {
    const job = tools[id].map(readJob).find(item => item.name === name);
    assert.ok(job, `${id} should define job "${name}"`);
    return job;
  };

  // forums/core/App.roc: hide <topic_id> <post_id>
  const hideJob = jobByName("forums", "Hide post");
  assert.deepEqual(jobCommands(hideJob), ["hide 1 1"]);
  assert.deepEqual(jobCommands(hideJob, ["2", "5"]), ["hide 2 5"]);

  // issue-board/core/App.roc: status_rank = backlog | todo | in_progress | review | done
  const moveJob = jobByName("issue-board", "Move issue");
  assert.deepEqual(
    moveJob.fields[1].options.map(opt => opt.value),
    ["backlog", "todo", "in_progress", "review", "done"],
  );
  assert.equal(moveJob.fields[1].options[2].name, "In progress");
  assert.deepEqual(jobCommands(moveJob, ["ISS-1", "in_progress"]), ["move ISS-1 in_progress"]);
  assert.deepEqual(jobCommands(moveJob, ["ISS-1", "review"]), ["move ISS-1 review"]);

  // vault/core/App.roc: graph [export]
  const graphJob = jobByName("vault", "Graph");
  assert.deepEqual(jobCommands(graphJob), ["graph"]);
  assert.deepEqual(jobCommands(graphJob, ["export"]), ["graph export"]);
  assert.equal(
    tools.vault.some(line => line.includes("graph_export")),
    false,
    "vault form should not emit graph_export",
  );

  // workspace-pages/core/App.roc: block <page_id> <kind> <text>
  const blockJob = jobByName("workspace-pages", "Add block");
  assert.deepEqual(jobCommands(blockJob), ["block p1 text First task"]);
  assert.deepEqual(jobCommands(blockJob, ["p2", "todo", "Ship it"]), ["block p2 todo Ship it"]);
});

