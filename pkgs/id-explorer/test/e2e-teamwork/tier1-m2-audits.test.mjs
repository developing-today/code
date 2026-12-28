// Tier 1 — Feature Coverage: Milestone M2 (Cross-App Bug Fixes & Audits, F6–F10).
// Validates observable requirements for catalog parity, multitouch controls,
// sprite-studio pointer/shortcut/shelf migration, publish.mjs error & preview race,
// reach/app.mjs safety, and repo-wide guarded setPointerCapture hygiene.

import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";

import { discoverCatalog } from "../../src/store.mjs";
import { tapTarget, DRAG_DEADZONE_PX, DRAG_RUN_PX } from "../../super/controls.mjs";
import { putRelease, publishForm } from "../../store/publish.mjs";
import { touchControls } from "../../super/touch.mjs";
import { createTerminal } from "../../player/default-controls.mjs";
import { createTouch } from "../../player/touch/view.mjs";
import {
  readShelf,
} from "../../../id/apps/sprite-studio/studio/shelf.mjs";
import {
  makeFakeDom,
  makeFakeIndexedDb,
  makePointerEvent,
  patchGlobal,
  DELETE_GLOBAL,
} from "./helpers/doubles.mjs";
import {
  ID_EXPLORER_DIR,
  PKGS_DIR,
  SPRITE_STUDIO_DIR,
  withBrowserHarness,
} from "./helpers/browser-server.mjs";
import { TOUCH_FIXTURES } from "./helpers/fixtures.mjs";

function parseTomlStringArray(toml, key) {
  const m = toml.match(new RegExp(`^\\s*${key}\\s*=\\s*\\[([\\s\\S]*?)\\]`, "m"));
  assert.ok(m, `expected array key "${key}" in app.toml`);
  return [...m[1].matchAll(/"([^"]+)"/g)].map(x => x[1]);
}

function parseTomlScalar(toml, key) {
  const m = toml.match(new RegExp(`^\\s*${key}\\s*=\\s*"([^"]*)"`, "m"));
  assert.ok(m, `expected scalar key "${key}" in app.toml`);
  return m[1];
}

function walkMjsFiles(dir, out = []) {
  for (const name of readdirSync(dir)) {
    if (name === "node_modules" || name === "built" || name === "test" || name.startsWith(".")) continue;
    const full = path.join(dir, name);
    const st = statSync(full);
    if (st.isDirectory()) walkMjsFiles(full, out);
    else if (name.endsWith(".mjs") && !name.endsWith(".test.mjs")) out.push(full);
  }
  return out;
}

function findUnguardedPointerCaptureSites(files) {
  const unguarded = [];
  for (const file of files) {
    const src = readFileSync(file, "utf8");
    const lines = src.split("\n");
    for (let i = 0; i < lines.length; i++) {
      if (!/setPointerCapture(?:\?\.)?\(/.test(lines[i])) continue;
      // Check current line and up to 4 preceding lines for an enclosing try { ... } catch
      const windowStart = Math.max(0, i - 4);
      const windowEnd = Math.min(lines.length - 1, i + 4);
      const snippet = lines.slice(windowStart, windowEnd + 1).join("\n");
      const hasTryCatch = /\btry\s*\{[\s\S]*setPointerCapture(?:\?\.)?\([\s\S]*\}\s*catch\b/.test(snippet);
      if (!hasTryCatch) {
        unguarded.push(`${path.relative(PKGS_DIR, file)}:${i + 1}: ${lines[i].trim()}`);
      }
    }
  }
  return unguarded;
}

// --- F6: store-discovery & catalog.py --check ---

test("T1-F6-1: discoverCatalog() atlas-notes cliCommands and mirror-market metadata match app.toml manifests", () => {
  const { apps: catalog } = discoverCatalog();
  const atlasEntry = catalog.find(a => a.id === "atlas-notes");
  assert.ok(atlasEntry, "discoverCatalog() must include atlas-notes");

  const atlasToml = readFileSync(path.join(PKGS_DIR, "id", "apps", "atlas-notes", "app.toml"), "utf8");
  const expectedCommands = parseTomlStringArray(atlasToml, "commands");
  assert.ok(expectedCommands.includes("restart"), "atlas-notes/app.toml must declare restart command");
  assert.deepEqual(
    atlasEntry.hosts?.stdio?.cliCommands,
    expectedCommands,
    "F6: atlas-notes cliCommands in discoverCatalog() must exactly match app.toml (all 34 commands including restart)",
  );

  const mirrorEntry = catalog.find(a => a.id === "mirror-market");
  assert.ok(mirrorEntry, "discoverCatalog() must include mirror-market");
  const mirrorToml = readFileSync(path.join(PKGS_DIR, "id", "apps", "mirror-market", "app.toml"), "utf8");
  assert.equal(mirrorEntry.version, parseTomlScalar(mirrorToml, "version"), "F6: mirror-market version must match app.toml");
  assert.equal(
    mirrorEntry.description,
    parseTomlScalar(mirrorToml, "description"),
    "F6: mirror-market description must match app.toml",
  );
});

test("T1-F6-2: python3 catalog.py --check exits 0 with up-to-date packaged.json", () => {
  const res = spawnSync("python3", ["catalog.py", "--check"], {
    cwd: ID_EXPLORER_DIR,
    encoding: "utf8",
    timeout: 30000,
  });
  assert.equal(
    res.status,
    0,
    `F6: catalog.py --check must exit 0 (got ${res.status}):\nstdout: ${res.stdout}\nstderr: ${res.stderr}`,
  );
  assert.match(res.stdout || "", /Found \d+ ID apps/, `F6: catalog.py --check must report scanned ID apps:\n${res.stdout}`);
  assert.doesNotMatch(
    res.stderr || "",
    /Regenerate packaged\.json/i,
    `F6: src/packaged.json must not be out of sync:\n${res.stderr}`,
  );
});

// --- F7: super/controls.mjs multitouch secondary-finger preservation ---

test("T1-F7: super/controls.mjs tapTarget primary drag continues uninterrupted across secondary finger lifecycle", () => {
  const dragEvents = [];
  const commits = [];
  const canvas = { setPointerCapture() {} };
  tapTarget(
    canvas,
    () => true,
    pt => commits.push(pt),
    e => ({ x: e.clientX, y: e.clientY }),
    (dx, dy, tier) => dragEvents.push([dx, dy, tier]),
  );

  // Start primary drag past deadzone into walk/run
  canvas.onpointerdown({ pointerId: 1, isPrimary: true, button: 0, clientX: 100, clientY: 100 });
  canvas.onpointermove({ pointerId: 1, isPrimary: true, clientX: 100 + DRAG_RUN_PX + 10, clientY: 100 });
  assert.ok(dragEvents.length >= 1, "primary drag should emit drag events");
  const countBeforeSecondary = dragEvents.length;

  // Secondary finger touches down, moves, lifts, and cancels while primary is still held
  canvas.onpointerdown({ pointerId: 2, isPrimary: false, button: 0, clientX: 300, clientY: 200 });
  canvas.onpointermove({ pointerId: 2, isPrimary: false, clientX: 340, clientY: 210 });
  canvas.onpointerup({ pointerId: 2, isPrimary: false, clientX: 340, clientY: 210 });
  canvas.onpointercancel({ pointerId: 2, isPrimary: false });

  const cancelsDuringSecondary = dragEvents.slice(countBeforeSecondary).filter(d => d[2] === null);
  assert.equal(
    cancelsDuringSecondary.length,
    0,
    "F7: secondary finger (!e.isPrimary) must NOT cancel an active primary drag",
  );

  // Primary pointer continues dragging smoothly
  canvas.onpointermove({ pointerId: 1, isPrimary: true, clientX: 240, clientY: 100 });
  assert.ok(dragEvents.length > countBeforeSecondary, "primary drag must keep emitting after secondary touch");
  assert.notEqual(dragEvents.at(-1)[2], null);

  // Releasing primary ends drag cleanly without spurious tap commit
  canvas.onpointerup({ pointerId: 1, isPrimary: true, clientX: 240, clientY: 100 });
  assert.deepEqual(dragEvents.at(-1), [0, 0, null]);
  assert.equal(commits.length, 0);
});

// --- F8: sprite-studio shelf.mjs concurrent ConstraintError migration & studio.mjs Chromium ---

test("T1-F8-1: sprite-studio shelf.mjs readShelf() survives concurrent-tab ConstraintError during legacy localStorage migration", async t => {
  const dom = makeFakeDom();
  dom.installGlobals(t);
  patchGlobal(t, "idSaveSuffix", DELETE_GLOBAL);

  const legacyDrawings = [
    { name: "hero-a", width: 8, height: 8, frames: [{ ms: 100, pixels: Array(64).fill("#ffffff") }] },
    { name: "hero-b", width: 8, height: 8, frames: [{ ms: 100, pixels: Array(64).fill("#00ff00") }] },
  ];
  dom.localStorage.setItem("id.sprite-studio.saved.v1", JSON.stringify(legacyDrawings));

  // Simulate another tab inserting hero-a between getAll() and add(hero-a)
  const fakeIdb = makeFakeIndexedDb({ failAddOnceNames: ["hero-a"] });
  patchGlobal(t, "indexedDB", fakeIdb);

  const rows = await readShelf();
  assert.ok(Array.isArray(rows), "F8: readShelf() must resolve cleanly when legacy migration hits ConstraintError");
  assert.ok(rows.some(r => r.name === "hero-b"), "remaining drawings after ConstraintError must still migrate");
  assert.equal(dom.localStorage.getItem("id.sprite-studio.saved.v1"), null, "legacy localStorage key must be cleared");
});

test("T1-F8-2: sprite-studio studio.mjs in Chromium survives throwing setPointerCapture, ends drag on pointerup/pointercancel, and supports Ctrl/Cmd+Shift+Z redo", async t => {
  const { server, browser } = await withBrowserHarness(t);

  const context = await browser.newContext({ viewport: { width: 1280, height: 850 }, serviceWorkers: "block" });
  const page = await context.newPage();
  const pageErrors = [];
  page.on("pageerror", err => pageErrors.push(err.message));

  await page.goto(`${server.baseUrl}/pkgs/id/apps/sprite-studio/studio/index.html`, { waitUntil: "domcontentloaded" });
  await page.waitForSelector("#draw");

  const result = await page.evaluate(() => {
    const canvas = document.getElementById("draw");
    // Override setPointerCapture to throw InvalidStateError
    canvas.setPointerCapture = () => { throw new DOMException("Invalid pointer", "InvalidStateError"); };
    const rect = canvas.getBoundingClientRect();
    const ctx = canvas.getContext("2d");

    const pixelAt = (px, py) => {
      const d = ctx.getImageData(px, py, 1, 1).data;
      return `${d[0]},${d[1]},${d[2]},${d[3]}`;
    };

    const beforePx = pixelAt(0, 0);
    const farBefore = pixelAt(Math.max(1, canvas.width - 1), Math.max(1, canvas.height - 1));

    // Paint pixel (0,0) with throwing setPointerCapture and end with pointerup
    canvas.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, buttons: 1, pointerId: 7,
      clientX: rect.left + 2, clientY: rect.top + 2,
    }));
    canvas.dispatchEvent(new PointerEvent("pointerup", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, buttons: 0, pointerId: 7,
      clientX: rect.left + 2, clientY: rect.top + 2,
    }));
    const afterDownUp = pixelAt(0, 0);

    // Subsequent pointermove to far corner MUST NOT paint if pointerup ended drag!
    canvas.dispatchEvent(new PointerEvent("pointermove", {
      bubbles: true, cancelable: true, isPrimary: true, buttons: 0, pointerId: 7,
      clientX: rect.right - 2, clientY: rect.bottom - 2,
    }));
    const farAfterUp = pixelAt(Math.max(1, canvas.width - 1), Math.max(1, canvas.height - 1));

    // Second stroke ended by pointercancel
    canvas.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, buttons: 1, pointerId: 8,
      clientX: rect.left + 2, clientY: rect.top + 2,
    }));
    canvas.dispatchEvent(new PointerEvent("pointercancel", {
      bubbles: true, cancelable: true, isPrimary: true, pointerId: 8,
    }));
    canvas.dispatchEvent(new PointerEvent("pointermove", {
      bubbles: true, cancelable: true, isPrimary: true, buttons: 0, pointerId: 8,
      clientX: rect.right - 2, clientY: rect.bottom - 2,
    }));
    const farAfterCancel = pixelAt(Math.max(1, canvas.width - 1), Math.max(1, canvas.height - 1));

    // Undo (Ctrl+Z) then Redo (Ctrl+Shift+Z) and (Cmd+Shift+Z)
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true }));
    const afterUndo1 = pixelAt(0, 0);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true }));
    const afterUndo2 = pixelAt(0, 0);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Z", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    const afterCtrlShiftZ = pixelAt(0, 0);
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true }));
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Z", metaKey: true, shiftKey: true, bubbles: true, cancelable: true }));
    const afterCmdShiftZ = pixelAt(0, 0);

    return {
      beforePx, afterDownUp, farBefore, farAfterUp, farAfterCancel,
      afterUndo1, afterUndo2, afterCtrlShiftZ, afterCmdShiftZ,
    };
  });

  await context.close();
  assert.deepEqual(pageErrors, [], `F8: studio.mjs must not throw uncaught errors: ${pageErrors.join("; ")}`);
  assert.notEqual(result.afterDownUp, result.beforePx, "F8: drawing must succeed even when setPointerCapture throws");
  assert.equal(result.farAfterUp, result.farBefore, "F8: pointerup must end drag so later pointermove does not paint");
  assert.equal(result.farAfterCancel, result.farBefore, "F8: pointercancel must end drag so later pointermove does not paint");
  assert.equal(result.afterUndo2, result.beforePx, "Ctrl+Z must undo painted stroke");
  assert.equal(result.afterCtrlShiftZ, result.afterDownUp, "Ctrl+Shift+Z must redo stroke");
  assert.equal(result.afterCmdShiftZ, result.afterDownUp, "Cmd+Shift+Z must redo stroke");
});

// --- F9: store/publish.mjs non-JSON error handling & preview race ---

test("T1-F9-1: store/publish.mjs putRelease handles 502 HTML non-JSON error body cleanly and extracts JSON error when present", async t => {
  patchGlobal(t, "location", { href: "https://id.test/try/store/" });
  patchGlobal(t, "fetch", globalThis.fetch);

  // 1. 502 HTML gateway error must NOT throw SyntaxError
  globalThis.fetch = async () => new Response("<html><body>502 Bad Gateway</body></html>", {
    status: 502,
    headers: { "content-type": "text/html" },
  });
  await assert.rejects(
    () => putRelease({ op: "prepare", file: new Uint8Array([1, 2, 3]) }, async () => ({ upload: "up-502" })),
    err => {
      assert.ok(!(err instanceof SyntaxError), `F9: putRelease threw JSON SyntaxError on 502 HTML: ${err}`);
      assert.doesNotMatch(err.message, /Unexpected token/i);
      assert.ok(err.message.length > 0);
      return true;
    },
  );

  // 2. JSON { error } body still surfaces server error message
  globalThis.fetch = async () => new Response(JSON.stringify({ error: "Checksum mismatch" }), {
    status: 400,
    headers: { "content-type": "application/json" },
  });
  await assert.rejects(
    () => putRelease({ op: "prepare", file: new Uint8Array([1, 2, 3]) }, async () => ({ upload: "up-400" })),
    /Checksum mismatch/,
  );

  // 3. 200 OK JSON still resolves normally
  globalThis.fetch = async () => new Response(JSON.stringify({ ok: true, id: "rel-99" }), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
  const ok = await putRelease({ op: "prepare", file: new Uint8Array([1, 2, 3]) }, async () => ({ upload: "up-200" }));
  assert.deepEqual(ok, { ok: true, id: "rel-99" });
});

test("T1-F9-2: store/publish.mjs publishForm ignores stale out-of-order async file preview resolutions", async t => {
  // Minimal form stub compatible with publishForm's template selectors & form.elements.namedItem
  const listeners = new Map();
  const makeStub = (tag, extra = {}) => ({
    tagName: tag.toUpperCase(),
    className: "",
    textContent: "",
    value: "",
    checked: false,
    disabled: false,
    hidden: false,
    files: [],
    children: [],
    parentElement: { hidden: false },
    attributes: new Map(),
    setAttribute(k, v) { this.attributes.set(k, String(v)); },
    getAttribute(k) { return this.attributes.get(k) ?? null; },
    append(...xs) { this.children.push(...xs); },
    replaceChildren(...xs) { this.children = [...xs]; },
    add(o) { this.children.push(o); },
    remove() {},
    focus() {},
    addEventListener(ev, fn) {
      if (!listeners.has(this)) listeners.set(this, new Map());
      const m = listeners.get(this);
      if (!m.has(ev)) m.set(ev, []);
      m.get(ev).push(fn);
    },
    async dispatch(ev) {
      for (const fn of listeners.get(this)?.get(ev) ?? []) await fn({ preventDefault() {}, target: this });
    },
    ...extra,
  });

  const fields = {
    release: makeStub("input", { type: "file" }),
    id: makeStub("input"),
    namespace: makeStub("select"),
    topology: makeStub("select"),
    shards: makeStub("input"),
    title: makeStub("input"),
    version: makeStub("input"),
    summary: makeStub("input"),
    genre: makeStub("select"),
    kind: makeStub("select"),
    visibility: makeStub("select"),
    license: makeStub("input"),
    source: makeStub("input"),
    changelog: makeStub("textarea"),
    readme: makeStub("textarea"),
    controls: makeStub("input"),
    tags: makeStub("input"),
  };
  const previewEl = makeStub("small");
  const limitEl = makeStub("small");
  const submitEl = makeStub("button");
  const errorEl = makeStub("p");
  const pagesEl = makeStub("div");
  const addEl = makeStub("button");
  const formStub = makeStub("form", {
    elements: { namedItem: name => fields[name] ?? makeStub("input") },
    querySelector: sel => ({
      ".pub-limit": limitEl,
      ".pub-preview": previewEl,
      '[type="submit"]': submitEl,
      ".pub-error": errorEl,
      ".pub-pages": pagesEl,
      ".pub-add": addEl,
    }[sel] ?? makeStub("div")),
    querySelectorAll: () => [],
  });
  patchGlobal(t, "document", { createElement: tag => (tag === "form" ? formStub : makeStub(tag)) });
  patchGlobal(t, "Option", function FakeOption(text = "", value = text) {
    return makeStub("option", { textContent: String(text), value: String(value) });
  });

  const container = makeStub("div");
  publishForm(
    container,
    { actor: { id: "u-alice" }, maxPackageBytes: 1048576, namespaces: [] },
    async () => ({}),
    null,
    async () => ({}),
  );

  let resolveSlow;
  const slowPromise = new Promise(r => { resolveSlow = r; });
  const slowFile = { name: "slow-old.bin", size: 16, arrayBuffer: () => slowPromise };
  const fastFile = { name: "fast-new.bin", size: 4, arrayBuffer: () => Promise.resolve(new Uint8Array([1, 2, 3, 4]).buffer) };

  // Select slow file first (in flight)
  fields.release.files = [slowFile];
  const pSlow = fields.release.dispatch("change");

  // Select fast file before slow resolves
  fields.release.files = [fastFile];
  await fields.release.dispatch("change");
  const fastText = previewEl.textContent;
  assert.ok(fastText.includes("sha256"), `expected fast file preview summary, got "${fastText}"`);

  // Now resolve the stale slow file — preview MUST NOT be overwritten
  resolveSlow(new Uint8Array(16).fill(9).buffer);
  await pSlow;
  await new Promise(r => setImmediate(r));
  assert.equal(
    previewEl.textContent,
    fastText,
    `F9: stale slow file preview overwrote newer selection: "${previewEl.textContent}" !== "${fastText}"`,
  );
});

// --- F10: reach/app.mjs safety + behavioral pointer-capture + repo-wide invariant ---

test("T1-F10-1: reach/app.mjs in Chromium survives pagehide when water is null, zero-dim chart.onclick, and throwing setPointerCapture", async t => {
  const { server, browser } = await withBrowserHarness(t, { reachRuntimeStub: true });

  const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, serviceWorkers: "block" });
  const page = await context.newPage();
  const pageErrors = [];
  page.on("pageerror", err => pageErrors.push(err.message));

  await page.goto(`${server.baseUrl}/pkgs/id-explorer/reach/index.html#free`, { waitUntil: "domcontentloaded" });
  await page.waitForFunction(() => Boolean(window.__reachStubMoves), { timeout: 10000 });

  const res = await page.evaluate(() => {
    const movesBefore = window.__reachStubMoves.length;
    const btn = document.querySelector('[data-key="d"]');
    btn.setPointerCapture = () => { throw new DOMException("Invalid pointer", "InvalidStateError"); };
    btn.dispatchEvent(new PointerEvent("pointerdown", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 11,
    }));
    const movesAfterBtn = window.__reachStubMoves.length;
    btn.dispatchEvent(new PointerEvent("pointerup", {
      bubbles: true, cancelable: true, isPrimary: true, button: 0, pointerId: 11,
    }));

    // Zero-dim chart click must be a safe no-op (no NaN destination)
    const chart = document.getElementById("chart");
    chart.getBoundingClientRect = () => ({ left: 0, top: 0, width: 0, height: 0, right: 0, bottom: 0 });
    chart.click();

    // Dispatch pagehide event
    window.dispatchEvent(new Event("pagehide"));
    return {
      movesBefore,
      movesAfterBtn,
      posText: document.getElementById("position")?.textContent || "",
      msgText: document.getElementById("message")?.textContent || "",
    };
  });

  await context.close();
  assert.deepEqual(pageErrors, [], `F10: reach/app.mjs threw uncaught errors: ${pageErrors.join("; ")}`);
  assert.ok(
    res.movesAfterBtn > res.movesBefore,
    "F10: reach/app.mjs [data-key] pointerdown must still issue sail hold when setPointerCapture throws",
  );
  assert.ok(!res.msgText.includes("NaN") && !res.posText.includes("NaN"), "F10: zero-dim chart.onclick must never produce NaN");
});

test("T1-F10-2: Behavioral throwing setPointerCapture safety in super/touch.mjs, default-controls.mjs, and touch/view.mjs + repo-wide guard audit", t => {
  // 1. super/touch.mjs
  const joy = { x: 0, y: 0 };
  const items = {};
  for (const id of ["controls", "stick", "run", "jump", "act"]) {
    const cls = new Set();
    items[id] = {
      dataset: {},
      firstElementChild: { style: {} },
      lastElementChild: {},
      setAttribute() {},
      classList: { add: k => cls.add(k), remove: k => cls.delete(k), toggle: (k, v) => (v ? cls.add(k) : cls.delete(k)) },
      getBoundingClientRect: () => ({ left: 0, top: 0, width: 100, height: 100, right: 100, bottom: 100 }),
      setPointerCapture() { throw new DOMException("Invalid", "InvalidStateError"); },
      hasPointerCapture: () => false,
      releasePointerCapture() {},
    };
  }
  const doc = {
    defaultView: { addEventListener() {}, removeEventListener() {} },
    getElementById: id => items[id],
  };
  touchControls({ doc, joy, settings: {}, log() {}, enabled: () => true, jump() {}, act() {} });
  assert.doesNotThrow(() => {
    items.stick.onpointerdown({ type: "pointerdown", pointerId: 1, button: 0, clientX: 90, clientY: 50, preventDefault() {} });
  }, "F10: super/touch.mjs must survive throwing setPointerCapture");
  assert.ok(joy.x > 0, "F10: super/touch.mjs stick must still steer after throwing setPointerCapture");

  // 2. player/default-controls.mjs createTerminal drag bar
  const dom = makeFakeDom();
  dom.installGlobals(t);
  const term = createTerminal({ send() {}, view: () => "", title: "Test" });
  dom.body.append(term.panel);
  const bar = term.panel.querySelector(".quake-bar");
  assert.ok(bar, "F10: createTerminal must render .quake-bar drag bar");
  bar._throwOnCapture = true;
  assert.doesNotThrow(() => {
    bar.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 3, clientX: 20, clientY: 20 }));
    bar.dispatchEvent(makePointerEvent("pointermove", { pointerId: 3, clientX: 80, clientY: 60 }));
    bar.dispatchEvent(makePointerEvent("pointerup", { pointerId: 3, clientX: 80, clientY: 60 }));
  }, "F10: default-controls.mjs createTerminal .quake-bar must survive throwing setPointerCapture");
  assert.match(term.panel.style.left, /^-?\d+px$/, "F10: createTerminal drag must still position panel after throwing setPointerCapture");
  term.destroy();

  // 3. player/touch/view.mjs canvas pointerdown
  const sent = [];
  const touch = createTouch("sand-factory", { send: c => sent.push(c) });
  const surface = dom.document.createElement("div");
  dom.body.append(surface);
  const fix = TOUCH_FIXTURES["sand-factory"];
  touch.paint(surface, fix.records, fix.text);
  const boardCanvas = surface.querySelector("canvas");
  assert.ok(boardCanvas, "touch view must render canvas for sand-factory");
  boardCanvas._throwOnCapture = true;
  assert.doesNotThrow(() => {
    boardCanvas.dispatchEvent(makePointerEvent("pointerdown", { pointerId: 4, clientX: 20, clientY: 20 }));
  }, "F10: touch/view.mjs canvas must survive throwing setPointerCapture");
  touch.stop();

  // 4. Repo-wide invariant: zero unguarded setPointerCapture calls across production .mjs files
  const prodFiles = [
    ...walkMjsFiles(ID_EXPLORER_DIR),
    ...walkMjsFiles(SPRITE_STUDIO_DIR),
  ];
  const unguarded = findUnguardedPointerCaptureSites(prodFiles);
  assert.deepEqual(
    unguarded,
    [],
    `F10: found ${unguarded.length} unguarded setPointerCapture call sites:\n${unguarded.join("\n")}`,
  );
});
