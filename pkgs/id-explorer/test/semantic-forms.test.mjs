import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import {
  ALL_SEMANTIC_FALLBACK_IDS,
  isSemanticFallbackApp,
  normalizeJobDescriptor,
  resolveToolDescriptor,
  schemaToJobs,
  semanticFallbackTools,
} from "../player/touch/semantic-fallback.mjs";
import { createToolForm, fieldType, aquariumFormCommand, submittedFormCommand } from "../player/touch/tool-form.mjs";
import { jobCommands, tools } from "../player/touch/tools.mjs";

const appsDir = path.resolve(import.meta.dirname, "../../id/apps");
const packagedPath = path.resolve(import.meta.dirname, "../src/packaged.json");

function loadSemanticAppIds() {
  const out = [];
  for (const name of readdirSync(appsDir).sort()) {
    const tomlPath = path.join(appsDir, name, "app.toml");
    if (!existsSync(tomlPath)) continue;
    const toml = readFileSync(tomlPath, "utf8");
    const m = toml.match(/^\s*default_surface\s*=\s*"([^"]+)"/m);
    if (m?.[1] === "semantic") out.push(name);
  }
  return out;
}

function createFakeDom() {
  const listeners = new WeakMap();
  class FakeNode {
    constructor(tagName) {
      this.tagName = tagName.toUpperCase();
      this.className = "";
      this.id = "";
      this.name = "";
      this.type = "";
      this.value = "";
      this.htmlFor = "";
      this.textContent = "";
      this.hidden = false;
      this.noValidate = false;
      this.dataset = {};
      this.attributes = new Map();
      this.children = [];
      this.parentNode = null;
      this.focused = false;
    }
    setAttribute(k, v) { this.attributes.set(k, String(v)); }
    getAttribute(k) { return this.attributes.has(k) ? this.attributes.get(k) : null; }
    removeAttribute(k) { this.attributes.delete(k); }
    append(...nodes) {
      for (const n of nodes) {
        n.parentNode = this;
        this.children.push(n);
      }
    }
    replaceChildren(...nodes) {
      this.children = [];
      this.append(...nodes);
    }
    addEventListener(type, fn) {
      let map = listeners.get(this);
      if (!map) { map = new Map(); listeners.set(this, map); }
      const arr = map.get(type) ?? [];
      arr.push(fn);
      map.set(type, arr);
    }
    dispatch(type, event = {}) {
      const map = listeners.get(this);
      const evt = { preventDefault() {}, target: this, ...event };
      for (const fn of map?.get(type) ?? []) fn(evt);
    }
    focus() { this.focused = true; }
    querySelectorAll(selector) {
      const out = [];
      const walk = node => {
        for (const child of node.children) {
          if (selector === "[aria-invalid]" && child.attributes.has("aria-invalid")) out.push(child);
          else if (child.tagName.toLowerCase() === selector) out.push(child);
          else if (selector.startsWith(".") && child.className.split(/\s+/).includes(selector.slice(1))) out.push(child);
          walk(child);
        }
      };
      walk(this);
      return out;
    }
    querySelector(selector) {
      return this.querySelectorAll(selector)[0] ?? null;
    }
  }
  class FakeOption extends FakeNode {
    constructor(text, value) {
      super("option");
      this.textContent = text;
      this.value = value;
    }
  }
  const prevDoc = globalThis.document;
  const prevOpt = globalThis.Option;
  globalThis.document = {
    createElement: tag => new FakeNode(tag),
    activeElement: null,
  };
  globalThis.Option = FakeOption;
  return () => {
    globalThis.document = prevDoc;
    globalThis.Option = prevOpt;
  };
}

function makeRng(seed) {
  let s = seed >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 0x100000000;
  };
}

test("oracle: all 161 default_surface=semantic apps resolve to valid descriptors and exist in packaged.json", () => {
  const semanticIds = loadSemanticAppIds();
  const packaged = new Set(JSON.parse(readFileSync(packagedPath, "utf8")).map(entry => entry.id));

  assert.ok(semanticIds.length >= 161, `expected >= 161 semantic apps, got ${semanticIds.length}`);

  for (const id of semanticIds) {
    assert.ok(packaged.has(id), `semantic app missing from packaged.json: ${id}`);
    const resolved = resolveToolDescriptor(id);
    assert.ok(resolved, `semantic app unresolved: ${id}`);
    assert.ok(resolved.jobs.length >= 1, `${id}: expected >= 1 job`);
    assert.equal(new Set(resolved.jobs.map(j => j.name)).size, resolved.jobs.length, `${id}: duplicate job names`);

    for (const job of resolved.jobs) {
      assert.ok(job.name.trim().length > 0, `${id}: empty job name`);
      assert.ok(job.fields.length >= 1, `${id}/${job.name}: expected >= 1 field`);
      for (const field of job.fields) {
        assert.ok(field.label.trim().length > 0, `${id}/${job.name}: empty field label`);
        assert.ok(
          field.start.length > 0 || field.optional || (Array.isArray(field.options) && field.options.length > 0),
          `${id}/${job.name}/${field.label}: missing default, optional flag, or options`,
        );
      }
      const cmds = jobCommands(job);
      assert.ok(cmds.length >= 1, `${id}/${job.name}: default jobCommands empty`);
      for (const cmd of cmds) {
        assert.ok(cmd.trim().length > 0, `${id}/${job.name}: blank default command`);
        assert.doesNotMatch(cmd, /\b(undefined|null)\b/, `${id}/${job.name}: leaked undefined/null in "${cmd}"`);
      }
    }
  }
});

test("oracle: semanticFallbackTools partitions cleanly from tools.mjs with zero stale overlap", () => {
  const semanticSet = new Set(loadSemanticAppIds());
  for (const id of ALL_SEMANTIC_FALLBACK_IDS) {
    assert.ok(semanticSet.has(id), `fallback entry is not default_surface=semantic: ${id}`);
    assert.equal(Object.hasOwn(tools, id), false, `duplicate entry in both tools.mjs and semanticFallbackTools: ${id}`);
    assert.equal(isSemanticFallbackApp(id), true, `isSemanticFallbackApp(${id}) must be true`);
  }
  assert.equal(Object.keys(semanticFallbackTools).length, ALL_SEMANTIC_FALLBACK_IDS.length);
  assert.equal(isSemanticFallbackApp("chess"), false);
  assert.equal(resolveToolDescriptor("chess"), null);
});

test("oracle: createToolForm mounts accessible typed controls, reset, error, and output for all semantic apps", () => {
  const restore = createFakeDom();
  try {
    const semanticIds = loadSemanticAppIds();
    for (const id of semanticIds) {
      const formRoot = createToolForm(id, () => {}, { title: id });
      assert.ok(formRoot, `createToolForm returned null for semantic app ${id}`);
      assert.equal(formRoot.getAttribute("role"), "region");
      assert.ok(formRoot.getAttribute("aria-label")?.includes(id));

      const buttons = formRoot.querySelectorAll("button");
      assert.ok(buttons.length >= 2, `${id}: expected submit + reset buttons`);
      for (const btn of buttons) {
        assert.ok(btn.type === "button" || btn.type === "submit", `${id}: invalid button type "${btn.type}"`);
        assert.ok(btn.textContent.trim().length > 0, `${id}: empty button label`);
      }

      const labels = formRoot.querySelectorAll("label");
      assert.ok(labels.length >= 1, `${id}: expected >= 1 label`);
      for (const lbl of labels) {
        assert.ok(lbl.htmlFor.length > 0, `${id}: label missing htmlFor`);
        const control = lbl.children[1];
        assert.ok(control, `${id}: label missing control child`);
        assert.equal(control.id, lbl.htmlFor, `${id}: label htmlFor mismatch`);
      }

      assert.ok(formRoot.querySelector(".tool-form-error"), `${id}: missing inline error box`);
      assert.ok(formRoot.querySelector(".tool-form-output"), `${id}: missing output box`);
      assert.ok(formRoot.querySelector(".tool-reset"), `${id}: missing reset button`);
    }
    assert.equal(createToolForm("chess", () => {}), null);
  } finally {
    restore();
  }
});

test("oracle: coffee-brew-ratio validates, submits commands, resets defaults, and surfaces send errors", () => {
  const restore = createFakeDom();
  try {
    const sent = [];
    let shouldThrow = false;
    let resetCalls = 0;
    const root = createToolForm(
      "coffee-brew-ratio",
      cmds => {
        if (shouldThrow) throw new Error("WASM offline");
        sent.push(cmds);
        return `Calculated: ${cmds.join("; ")}`;
      },
      { title: "Coffee Brew Ratio", onReset: () => { resetCalls++; } },
    );

    assert.equal(root.dataset.toolSource, "tools");
    const form = root.querySelector("form");
    const errorBox = root.querySelector(".tool-form-error");
    const outputBox = root.querySelector(".tool-form-output");
    const inputs = form.querySelectorAll("input");
    assert.equal(inputs.length, 2);
    assert.equal(inputs[0].value, "30");
    assert.equal(inputs[1].value, "15");

    // Default submit
    form.dispatch("submit");
    assert.deepEqual(sent, [["brew 30 15"]]);
    assert.equal(outputBox.hidden, false);
    assert.equal(outputBox.textContent, "Calculated: brew 30 15");

    // Modified valid submit
    inputs[0].value = "18";
    inputs[0].dispatch("input");
    inputs[1].value = "16";
    inputs[1].dispatch("input");
    form.dispatch("submit");
    assert.deepEqual(sent, [["brew 30 15"], ["brew 18 16"]]);

    // Blank required field shows inline error and blocks submit
    inputs[0].value = "   ";
    inputs[0].dispatch("input");
    form.dispatch("submit");
    assert.equal(sent.length, 2);
    assert.equal(errorBox.hidden, false);
    assert.match(errorBox.textContent, /Enter Coffee, grams/i);
    assert.equal(inputs[0].getAttribute("aria-invalid"), "true");

    // Reset restores defaults and clears error
    root.querySelector(".tool-reset").dispatch("click");
    assert.equal(resetCalls, 1);
    assert.equal(errorBox.hidden, true);
    const resetInputs = form.querySelectorAll("input");
    assert.equal(resetInputs[0].value, "30");
    assert.equal(resetInputs[1].value, "15");

    // Error thrown by send() surfaces in alert region instead of crashing
    shouldThrow = true;
    form.dispatch("submit");
    assert.equal(errorBox.hidden, false);
    assert.equal(errorBox.textContent, "WASM offline");
  } finally {
    restore();
  }
});

test("oracle: jobCommands coerces null/undefined/short values to empty string safely", () => {
  const job = normalizeJobDescriptor("Pack: pack {Volts|3.7} {Rate?|}");
  assert.deepEqual(jobCommands(job, [undefined, null]), ["pack"]);
  assert.deepEqual(jobCommands(job, ["4.2"]), ["pack 4.2"]);
});

test("oracle: fieldType safely handles missing, null, and non-string starting values", () => {
  assert.equal(fieldType(), "text");
  assert.equal(fieldType({ start: null }), "text");
  assert.equal(fieldType({ start: undefined }), "text");
  assert.equal(fieldType({ start: 42 }), "number");
  assert.equal(fieldType({ start: "2026-12-25" }), "date");
  assert.equal(fieldType({ start: "09:30" }), "time");
  assert.equal(fieldType({ start: "#fff", colour: true }), "color");
  assert.equal(fieldType({ start: "a", options: [{ value: "a", name: "A" }] }), "select");
  assert.equal(fieldType({ start: "hi", large: true }), "textarea");
});

test("PBT oracle: schemaToJobs and normalizeJobDescriptor never throw on arbitrary or malformed schemas (100 seeds)", () => {
  const rng = makeRng(0x5eed2026);
  const garbagePool = [null, undefined, "", "   ", 0, -1, NaN, true, false, {}, [], "broken:no-braces", "bad: {unclosed", { fields: [] }, { jobs: [null, "", {}] }, { actions: ["", null, 123] }];

  for (const sample of garbagePool) {
    const jobs = schemaToJobs(sample);
    assert.ok(Array.isArray(jobs) && jobs.length >= 1, `expected safe fallback for ${String(sample)}`);
    assert.ok(jobs[0].fields.length >= 1);
    assert.ok(jobs[0].fields[0].label.length > 0);
    assert.ok(jobCommands(jobs[0]).length >= 1);
  }

  for (let i = 0; i < 100; i++) {
    const fieldCount = Math.floor(rng() * 4);
    const fields = [];
    for (let j = 0; j < fieldCount; j++) {
      const kind = Math.floor(rng() * 5);
      if (kind === 0) fields.push(null);
      else if (kind === 1) fields.push({ label: rng() > 0.5 ? `Field${j}` : "", default: rng() > 0.5 ? Math.floor(rng() * 100) : null });
      else if (kind === 2) fields.push({ name: `opt${j}`, options: rng() > 0.5 ? ["alpha", { value: "b", name: "Beta" }, null] : "not-an-array" });
      else if (kind === 3) fields.push({ type: "textarea", label: `Notes ${j}`, required: false });
      else fields.push({ type: "color", label: `Tint ${j}`, default: "#3366cc" });
    }
    const schema = rng() > 0.25
      ? { title: rng() > 0.5 ? `Job ${i}` : "", command: rng() > 0.5 ? "run" : "", fields }
      : { actions: Array.from({ length: Math.floor(rng() * 4) }, (_, k) => (rng() > 0.4 ? `act${k}` : null)) };

    const jobs = schemaToJobs(schema);
    assert.ok(jobs.length >= 1, `seed ${i}: expected >= 1 job`);
    for (const job of jobs) {
      assert.ok(job.name.length > 0);
      assert.ok(job.fields.length >= 1);
      for (const f of job.fields) assert.ok(f.label.length > 0);
      const cmds = jobCommands(job);
      assert.ok(Array.isArray(cmds) && cmds.length >= 1);
    }
  }

  // Explicit schema resolves cleanly for an arbitrary non-catalog app id.
  const custom = resolveToolDescriptor("custom-test-tool", {
    schema: { title: "Double", command: "calc", fields: [{ label: "Amount", default: "7" }] },
  });
  assert.equal(custom.source, "schema");
  assert.deepEqual(jobCommands(custom.jobs[0]), ["calc 7"]);
});

test("oracle: media-viewer, default-view, and layout fallback verbs match real Roc App.roc parsers", () => {
  const extractCommands = (rocPath) => {
    const src = readFileSync(path.join(appsDir, rocPath), "utf8");
    const verbs = new Set();
    for (const m of src.matchAll(/\bcmd\s*==\s*"([^"]+)"/g)) verbs.add(m[1]);
    for (const m of src.matchAll(/^\s*"([a-z0-9_]+)"\s*=>/gm)) verbs.add(m[1]);
    return verbs;
  };

  const cases = [
    { id: "media-viewer", roc: "media-viewer/core/App.roc", expectedVerbs: ["play", "pause", "mute", "unmute", "stream_open"] },
    { id: "default-view", roc: "default-view/core/App.roc", expectedVerbs: ["page", "bp", "resize", "drawer", "step", "quit"] },
    { id: "layout", roc: "layout/core/App.roc", expectedVerbs: ["presets", "sessions", "step", "page"] },
  ];

  for (const { id, roc, expectedVerbs } of cases) {
    const supported = extractCommands(roc);
    const resolved = resolveToolDescriptor(id);
    assert.ok(resolved, `${id} should resolve`);
    const emittedVerbs = new Set();
    for (const job of resolved.jobs) {
      // Check default command and every option value for select fields.
      for (const cmd of jobCommands(job)) emittedVerbs.add(cmd.trim().split(/\s+/)[0]);
      job.fields.forEach((field, idx) => {
        if (!field.options) return;
        for (const opt of field.options) {
          const vals = job.fields.map((f, i) => (i === idx ? opt.value : f.start));
          for (const cmd of jobCommands(job, vals)) {
            assert.doesNotMatch(cmd, /\sstream open\b|\bstream open\b/, `${id}: underscored command corrupted to space in "${cmd}"`);
            emittedVerbs.add(cmd.trim().split(/\s+/)[0]);
          }
        }
      });
    }
    for (const verb of expectedVerbs) {
      assert.ok(emittedVerbs.has(verb), `${id}: expected form to emit verb "${verb}", got ${[...emittedVerbs].join(", ")}`);
    }
    for (const verb of emittedVerbs) {
      assert.ok(supported.has(verb), `${id}: emitted verb "${verb}" is NOT handled in ${roc}`);
    }
  }

  // Specific check for media-viewer stream_open with optional ceiling argument.
  const mv = resolveToolDescriptor("media-viewer");
  const streamJob = mv.jobs.find(j => j.name === "Open stream");
  assert.ok(streamJob, "media-viewer should expose Open stream job");
  assert.deepEqual(jobCommands(streamJob, [""]), ["stream_open"]);
  assert.deepEqual(jobCommands(streamJob, ["4096"]), ["stream_open 4096"]);

  // Specific check that default-view options match normalize_bp arms (no xs).
  const dv = resolveToolDescriptor("default-view");
  const bpJob = dv.jobs.find(j => j.name === "Breakpoint");
  assert.deepEqual(bpJob.fields[0].options.map(o => o.value), ["xl", "lg", "md", "sm"]);
});

test("oracle: normalizeJobDescriptor drops invalid command indices and survives throwing getters/toString", () => {
  // All commands out-of-bounds or negative -> rejected (null)
  assert.equal(normalizeJobDescriptor({ name: "Bad", fields: [{ label: "A", start: "1" }], commands: [["cmd ", 99]] }), null);
  assert.equal(normalizeJobDescriptor({ name: "Bad", fields: [{ label: "A", start: "1" }], commands: [["cmd ", -1]] }), null);
  assert.equal(normalizeJobDescriptor({ name: "Bad", fields: [{ label: "A", start: "1" }], commands: [["cmd ", 0.5]] }), null);
  assert.equal(normalizeJobDescriptor({ name: "Bad", fields: [{ label: "A", start: "1" }], commands: [["cmd ", NaN]] }), null);

  // Mixed valid + invalid commands -> invalid entry dropped, valid entry kept
  const mixed = normalizeJobDescriptor({
    name: "Mixed",
    fields: [{ label: "A", start: "ok" }],
    commands: [["bad ", 99], ["good ", 0], ["neg ", -1]],
  });
  assert.ok(mixed);
  assert.deepEqual(jobCommands(mixed), ["good ok"]);

  // Throwing toString() on option.value and field.start
  const evilString = { toString() { throw new Error("boom toString"); } };
  const withEvil = normalizeJobDescriptor({
    name: "Evil",
    fields: [
      { label: "Text", start: evilString },
      { label: "Choice", options: [{ value: evilString, name: "Fallback" }, "safe"] },
    ],
  });
  assert.ok(withEvil);
  assert.equal(withEvil.fields[0].start, "");
  assert.deepEqual(jobCommands(withEvil), ["safe"]);

  // Throwing getters on schema/job objects
  const evilSchema = {};
  Object.defineProperty(evilSchema, "jobs", { get() { throw new Error("getter boom"); } });
  const fallback = schemaToJobs(evilSchema);
  assert.ok(fallback.length >= 1);
  assert.deepEqual(jobCommands(fallback[0]), ["help"]);

  const evilEntry = { fields: [{ label: "X", start: "1" }] };
  Object.defineProperty(evilEntry, "name", { get() { throw new Error("name boom"); } });
  assert.equal(normalizeJobDescriptor(evilEntry), null);

  // Throwing getter on action list item
  const evilAction = {};
  Object.defineProperty(evilAction, "command", { get() { throw new Error("action boom"); } });
  const actionJobs = schemaToJobs({ actions: [evilAction, "ping"] });
  assert.equal(actionJobs.length, 1);
  assert.deepEqual(jobCommands(actionJobs[0]), ["ping"]);
});

test("oracle: fieldType and jobCommands guard null, undefined, and non-object/non-array inputs", () => {
  assert.equal(fieldType(null), "text");
  assert.equal(fieldType(undefined), "text");
  assert.equal(fieldType("string"), "text");
  assert.equal(fieldType(123), "text");
  assert.equal(fieldType(true), "text");

  const job = normalizeJobDescriptor("Pack: pack {Volts|3.7} {Rate?|}");
  assert.deepEqual(jobCommands(job, null), ["pack"]);
  assert.deepEqual(jobCommands(job, "not-an-array"), ["pack"]);
  assert.deepEqual(jobCommands(job, {}), ["pack"]);
  assert.deepEqual(jobCommands(job, undefined), ["pack 3.7"]);
  assert.deepEqual(jobCommands(null, null), []);
  assert.deepEqual(jobCommands({ commands: [["x ", 99]], fields: [{ label: "A", start: "1" }] }, ["1"]), ["x"]);
});

test("oracle: tool-form handles rejecting/resolving async send(), restores initialOutput on Reset, and avoids conflicting aria-live on role=alert", async () => {
  const restore = createFakeDom();
  const unhandled = [];
  const onUnhandled = (reason) => unhandled.push(reason);
  process.on("unhandledRejection", onUnhandled);
  try {
    let mode = "reject";
    const root = createToolForm(
      "coffee-brew-ratio",
      async (cmds) => {
        if (mode === "reject") throw new Error("async boom");
        return `Async ok: ${cmds.join("; ")}`;
      },
      { title: "Coffee Brew Ratio", initialOutput: "Ready to brew." },
    );

    const form = root.querySelector("form");
    const errorBox = root.querySelector(".tool-form-error");
    const outputBox = root.querySelector(".tool-form-output");

    // role="alert" must NOT be downgraded with aria-live="polite"
    assert.equal(errorBox.getAttribute("role"), "alert");
    assert.equal(errorBox.getAttribute("aria-live"), null);

    // Initial output shown
    assert.equal(outputBox.hidden, false);
    assert.equal(outputBox.textContent, "Ready to brew.");

    // Async rejection surfaces cleanly in errorBox without unhandledRejection
    form.dispatch("submit");
    await new Promise(resolve => setTimeout(resolve, 20));
    assert.equal(unhandled.length, 0, `unexpected unhandledRejection: ${unhandled.join(", ")}`);
    assert.equal(errorBox.hidden, false);
    assert.equal(errorBox.textContent, "async boom");

    // Async resolution updates outputBox
    mode = "resolve";
    form.dispatch("submit");
    await new Promise(resolve => setTimeout(resolve, 20));
    assert.equal(errorBox.hidden, true);
    assert.equal(outputBox.textContent, "Async ok: brew 30 15");

    // Reset restores options.initialOutput instead of leaving stale submit output
    root.querySelector(".tool-reset").dispatch("click");
    assert.equal(outputBox.hidden, false);
    assert.equal(outputBox.textContent, "Ready to brew.");
  } finally {
    process.off("unhandledRejection", onUnhandled);
    restore();
  }
});

test("oracle: tool-form survives Object.create(null), throwing toString(), and throwing .message errors without unhandled rejections", async () => {
  const restore = createFakeDom();
  const unhandled = [];
  const onUnhandled = (reason) => unhandled.push(reason);
  process.on("unhandledRejection", onUnhandled);
  try {
    const nullProto = Object.create(null);
    const throwingToString = { toString() { throw new Error("boom toString"); } };
    const throwingMessageObj = {};
    Object.defineProperty(throwingMessageObj, "message", { get() { throw new Error("boom getter"); } });
    const throwingMessageErr = new Error("hidden");
    Object.defineProperty(throwingMessageErr, "message", { get() { throw new Error("boom error getter"); } });
    const bombMessageErr = { message: throwingToString };

    const evils = [nullProto, throwingToString, throwingMessageObj, throwingMessageErr, bombMessageErr, undefined, null];

    for (const mode of ["sync", "async"]) {
      let currentErr;
      const root = createToolForm("coffee-brew-ratio", () => {
        if (mode === "sync") throw currentErr;
        return Promise.reject(currentErr);
      });
      const form = root.querySelector("form");
      const errorBox = root.querySelector(".tool-form-error");

      for (const evil of evils) {
        currentErr = evil;
        form.dispatch("submit");
        if (mode === "async") await new Promise(resolve => setTimeout(resolve, 5));
        assert.equal(unhandled.length, 0, `${mode}: unexpected unhandledRejection`);
        assert.equal(errorBox.hidden, false, `${mode}: error box must show fallback message`);
        assert.ok(errorBox.textContent.trim().length > 0, `${mode}: error message must be non-empty`);
        assert.doesNotMatch(errorBox.textContent, /\[object Object\]/);
      }
    }
  } finally {
    process.off("unhandledRejection", onUnhandled);
    restore();
  }
});

test("oracle: submitSeq cancels stale in-flight async send() results on Reset, tab switch, and newer submit", async () => {
  const restore = createFakeDom();
  try {
    const pending = [];
    const root = createToolForm(
      "aquarium-stocking",
      () => new Promise((resolve, reject) => pending.push({ resolve, reject })),
      { initialOutput: "Initial" },
    );
    const form = root.querySelector("form");
    const tabs = root.querySelector(".tool-jobs").children;
    const outputBox = root.querySelector(".tool-form-output");
    const errorBox = root.querySelector(".tool-form-error");

    // 1. Stale resolve/reject after Reset must NOT overwrite cleared UI.
    form.dispatch("submit");
    assert.equal(pending.length, 1);
    root.querySelector(".tool-reset").dispatch("click");
    assert.equal(outputBox.textContent, "Initial");
    assert.equal(errorBox.hidden, true);
    pending[0].resolve("STALE OUTPUT");
    await new Promise(resolve => setTimeout(resolve, 10));
    assert.equal(outputBox.textContent, "Initial");

    form.dispatch("submit");
    assert.equal(pending.length, 2);
    root.querySelector(".tool-reset").dispatch("click");
    pending[1].reject(new Error("STALE ERROR"));
    await new Promise(resolve => setTimeout(resolve, 10));
    assert.equal(errorBox.hidden, true);
    assert.equal(errorBox.textContent, "");

    // 2. Stale resolve/reject after tab switch show(i) must NOT leak onto the new tab.
    form.dispatch("submit");
    assert.equal(pending.length, 3);
    tabs[1].dispatch("click");
    pending[2].resolve("STALE TAB OUTPUT");
    await new Promise(resolve => setTimeout(resolve, 10));
    assert.equal(outputBox.textContent, "Initial");

    form.dispatch("submit");
    assert.equal(pending.length, 4);
    tabs[0].dispatch("click");
    pending[3].reject(new Error("STALE TAB ERROR"));
    await new Promise(resolve => setTimeout(resolve, 10));
    assert.equal(errorBox.hidden, true);

    // 3. Out-of-order concurrent submits: newer response wins.
    form.dispatch("submit");
    form.dispatch("submit");
    assert.equal(pending.length, 6);
    pending[5].resolve("NEW");
    await new Promise(resolve => setTimeout(resolve, 10));
    assert.equal(outputBox.textContent, "NEW");
    pending[4].resolve("OLD");
    await new Promise(resolve => setTimeout(resolve, 10));
    assert.equal(outputBox.textContent, "NEW");
  } finally {
    restore();
  }
});

test("oracle: fieldType, control, validateJob, and jobCommands survive bombs, Object.create(null), and throwing getters", () => {
  const bomb = () => ({ toString() { throw new Error("bomb"); } });
  const nullProto = Object.create(null);
  const throwingStart = {};
  Object.defineProperty(throwingStart, "start", { get() { throw new Error("getter bomb"); } });
  const throwingLarge = {};
  Object.defineProperty(throwingLarge, "large", { get() { throw new Error("large getter bomb"); } });

  assert.equal(fieldType({ start: bomb() }), "text");
  assert.equal(fieldType({ start: nullProto }), "text");
  assert.equal(fieldType(throwingStart), "text");
  assert.equal(fieldType(throwingLarge), "text");

  const job = normalizeJobDescriptor("Pack: pack {Volts|3.7} {Rate?|}");
  assert.deepEqual(jobCommands(job, [bomb(), nullProto]), ["pack"]);
  const throwingArr = [];
  Object.defineProperty(throwingArr, 0, { get() { throw new Error("index bomb"); } });
  assert.deepEqual(jobCommands(job, throwingArr), ["pack"]);

  const restore = createFakeDom();
  try {
    const root = createToolForm(
      "bomb-custom",
      cmds => cmds.join("|"),
      {
        initialOutput: bomb(),
        schema: {
          name: "Bomb",
          fields: [{ label: "A", start: bomb() }, { label: "B", start: nullProto, large: true }],
        },
      },
    );
    assert.ok(root);
    assert.equal(root.querySelector(".tool-form-output").textContent, "");
    root.setOutput(bomb());
    assert.equal(root.querySelector(".tool-form-output").textContent, "");
  } finally {
    restore();
  }
});

test("oracle: normalizeJobDescriptor skips non-string non-array entry.commands items instead of coercing to [object Object]", () => {
  const bomb = { toString() { throw new Error("bomb"); } };
  const normalized = normalizeJobDescriptor({
    name: "Mixed",
    fields: [{ label: "A", start: "1" }],
    commands: [{}, 123, true, false, null, undefined, bomb, "help", Object.create(null)],
  });
  assert.ok(normalized);
  assert.deepEqual(normalized.commands, [["help"]]);
  assert.deepEqual(jobCommands(normalized), ["help"]);

  const allBad = normalizeJobDescriptor({
    name: "AllBad",
    fields: [{ label: "A", start: "1" }],
    commands: [{}, 123, true, null, undefined, bomb, Object.create(null)],
  });
  assert.equal(allBad, null);

  // Inner command arrays reject non-string/non-number pieces and empty/all-bomb commands.
  assert.equal(normalizeJobDescriptor({
    name: "BadInner",
    fields: [{ label: "A", start: "1" }],
    commands: [[0, {}, null, true, "ok"]],
  }), null);
  assert.equal(normalizeJobDescriptor({
    name: "EmptyInner",
    fields: [{ label: "A", start: "1" }],
    commands: [[bomb], [""], ["   "]],
  }), null);

  // normalizeOptions safely skips Object.create(null) values via safeString sentinel (matching line 415).
  const optJob = normalizeJobDescriptor({
    name: "Opt",
    fields: [{ label: "Pick", options: [{ value: Object.create(null), label: "BadVal" }] }],
  });
  assert.ok(optJob);
  assert.equal(optJob.fields[0].options, null);
});

test("oracle: safeErrorMessage filters { message: {} } and validation increments submitSeq before async settle", async () => {
  const restore = createFakeDom();
  try {
    let rejectFirst;
    let callCount = 0;
    const root = createToolForm(
      "validation-race",
      () => {
        callCount++;
        if (callCount === 1) {
          return new Promise((_, reject) => { rejectFirst = reject; });
        }
        throw { message: {} };
      },
      {
        schema: {
          name: "Race",
          fields: [{ label: "Count", start: "5", optional: false }],
        },
      },
    );
    const form = root.querySelector("form");
    const input = form.querySelector("input");
    const errorBox = root.querySelector(".tool-form-error");

    // First submit is in-flight.
    form.dispatch("submit");
    // Second submit fails local validation.
    input.value = "";
    input.dispatch("input");
    form.dispatch("submit");
    assert.match(errorBox.textContent, /Enter Count/i);

    // First async rejection arrives late and must NOT overwrite the validation error.
    rejectFirst(new Error("STALE ASYNC ERROR"));
    await new Promise(resolve => setTimeout(resolve, 10));
    assert.match(errorBox.textContent, /Enter Count/i);

    // Object with non-descriptive object `.message` must fall back instead of "[object Object]".
    input.value = "7";
    input.dispatch("input");
    form.dispatch("submit");
    assert.equal(errorBox.textContent, "Command failed.");
  } finally {
    restore();
  }
});


test("aquarium restore uses current canonical mode, not workspace history or game state", () => {
  for (const command of ["change 100.00 40 20", "mix 80.00 40 20 5",
      "series 120.00 50 25 3", "stock 90.00 30"]) {
    assert.equal(aquariumFormCommand(command), command);
    assert.equal(aquariumFormCommand(command + "\n#status 1 Restored calculation"), command);
    assert.equal(aquariumFormCommand(command + "\ngame2 0 1 0\n#status 1 Ready"), command);
    assert.equal(aquariumFormCommand("ws1\nstate\t" + command + "\nhistory\tchange 75 40 20"), command);
    assert.equal(aquariumFormCommand(command + "\ngame2 0 1 0"), command);
  }
  for (const snapshot of ["", "change 100 40", "stock 1 2 extra", "change 75 40 20\ngame2 1 1 1",
      "ws1\nstate\t\nhistory\tchange 75 40 20", "x".repeat(131073)]) {
    assert.equal(aquariumFormCommand(snapshot), "");
  }
});


test("Calc Basic exposes all explicit decimal rounding modes and precisions", () => {
  const { jobs } = resolveToolDescriptor("calc-basic");
  const round = jobs.find(job => job.name === "Round");
  assert.ok(round);
  assert.deepEqual(jobCommands(round), ["round 2 half-even 1.005"]);
  assert.deepEqual(round.fields[0].options.map(opt => Number(opt.value)).sort((a,b)=>a-b), Array.from({length:19},(_,i)=>i));
  assert.deepEqual(round.fields[1].options.map(opt => opt.value), ["half-even","half-up","floor","ceiling"]);
  assert.deepEqual(jobCommands(round,["3","floor","-1.0055"]),["round 3 floor -1.0055"]);
});

test("Shared Calendar forms keep UTC recurrence and viewer/writer commands distinct", () => {
  const { jobs } = resolveToolDescriptor("cal-shared");
  const job = name => {
    const found = jobs.find(item => item.name === name);
    assert.ok(found, name);
    return found;
  };
  assert.deepEqual(jobCommands(job("Repeat event")), ["repeat ev1 daily 3 1"]);
  assert.deepEqual(jobCommands(job("Repeat event"), ["team","weekly","6","2"]), ["repeat team weekly 6 2"]);
  assert.deepEqual(jobCommands(job("Repeat in zone")), ["repeat-wall ev1 America/New_York daily 3 1"]);
  assert.deepEqual(jobCommands(job("Repeat in zone"), ["team","Asia/Kathmandu","weekly","6","2"]), ["repeat-wall team Asia/Kathmandu weekly 6 2"]);
  assert.deepEqual(jobCommands(job("Stop repeating"), ["team"]), ["repeat team off"]);
  assert.deepEqual(jobCommands(job("Cancel instance"), ["team","2027-01-01","17:30"]), ["cancel-instance team 2027-01-01 17:30"]);
  assert.deepEqual(jobCommands(job("Clear instance change"), ["team","2027-01-01","17:30"]), ["clear-instance team 2027-01-01 17:30"]);
  assert.deepEqual(jobCommands(job("Move instance"), ["team","2027-01-01","17:30","2027-01-03","12:00","45"]), ["move-instance team 2027-01-01 17:30 2027-01-03 12:00 45"]);
  assert.deepEqual(jobCommands(job("Move event"), ["team","2027-01-01","17:30","45"]), ["move team 2027-01-01 17:30 45"]);
  assert.deepEqual(jobCommands(job("Window")), ["range 2026-12-15 7"]);
  assert.deepEqual(jobCommands(job("Write as"), ["bob"]), ["as bob"]);
  assert.deepEqual(jobCommands(job("View as"), ["bob"]), ["viewer bob"]);
  assert.deepEqual(jobCommands(job("Access"), ["bob","none"]), ["grant bob none"]);
  assert.deepEqual(jobCommands(job("Sync replica")), ["sync alice bob"]);
  assert.deepEqual(jobCommands(job("Commands"), ["syncall"]), ["syncall"]);
});

test("size and roof forms use only the committed calculator mode, including seeded saves", () => {
  const shoe = "shoe-size-convert", roof = "roof-pitch-calc";
  const idle = " #ch 0 0 0 0 0 0 0 0 1 0 1 7 ~Shoe sizes converted.";
  assert.equal(submittedFormCommand(shoe, "shoe women 10" + idle), "shoe women 10");
  assert.equal(submittedFormCommand(shoe, "clothing XL\n#status 1 OK"), "clothing XL");
  assert.equal(submittedFormCommand(roof, "pitch 9 12 meta 3 0 0\n#status 1 OK"), "pitch 9 12");
  assert.equal(submittedFormCommand(roof, "area 12.25 8.5 5"), "area 12.25 8.5 5");
  for (const bad of ["pitch 9 12 game 1", "rafter 3 4", "shoe women 10", "area 2 3 4 extra"]) {
    assert.equal(submittedFormCommand(roof, bad), "");
  }
  for (const bad of ["shoe women 10 #ch 1", "clothing XS", "pitch 9 12", "#ch 0 ~shoe women 10"]) {
    assert.equal(submittedFormCommand(shoe, bad), "");
  }
});
