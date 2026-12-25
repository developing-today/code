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
import { createToolForm, fieldType } from "../player/touch/tool-form.mjs";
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
