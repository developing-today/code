import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const explorerRoot = path.resolve(__dirname, "..");
const spriteStudioRoot = path.resolve(explorerRoot, "../id/apps/sprite-studio");

function walkJsFiles(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === "node_modules" || entry.name === ".git" || entry.name === "dist") continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (full === path.join(explorerRoot, "test")) continue;
      walkJsFiles(full, out);
    } else if (/\.(m?js)$/.test(entry.name) && !/\.test\.m?js$/.test(entry.name)) {
      out.push(full);
    }
  }
  return out;
}

// Verify that every non-comment occurrence of setPointerCapture( or releasePointerCapture(
// is enclosed inside a try { ... } block (checking preceding lines for an open try block).
function isInsideTryBlock(lines, lineIdx) {
  const line = lines[lineIdx];
  // Same-line try { ... setPointerCapture(...) ... } catch
  if (/\btry\s*\{[^}]*(set|release)PointerCapture/.test(line)) return true;
  // Multi-line try { ... } catch enclosing this line: scan backwards tracking brace depth.
  let depth = 0;
  for (let i = lineIdx - 1; i >= Math.max(0, lineIdx - 40); i--) {
    const s = lines[i];
    for (let j = s.length - 1; j >= 0; j--) {
      if (s[j] === "}") depth++;
      else if (s[j] === "{") {
        if (depth === 0) {
          const prefix = s.slice(0, j).trimEnd();
          if (/\btry$/.test(prefix)) return true;
          // Keep scanning enclosing outer blocks in case we were inside an `if (...) {` within a `try {`
          continue;
        }
        depth--;
      }
    }
  }
  return false;
}

test("oracle: zero unguarded setPointerCapture or releasePointerCapture calls remain across id-explorer and sprite-studio", () => {
  const files = [
    ...walkJsFiles(explorerRoot),
    ...walkJsFiles(spriteStudioRoot),
  ];
  const violations = [];
  let checkedCalls = 0;
  for (const file of files) {
    const text = fs.readFileSync(file, "utf8");
    const lines = text.split("\n");
    for (let i = 0; i < lines.length; i++) {
      const stripped = lines[i].replace(/\/\/.*$/, "");
      if (/\.(set|release)PointerCapture\??\.\(|\.(set|release)PointerCapture\(/.test(stripped)) {
        checkedCalls++;
        if (!isInsideTryBlock(lines, i)) {
          violations.push(`${path.relative(path.resolve(explorerRoot, "../.."), file)}:${i + 1}: ${lines[i].trim()}`);
        }
      }
    }
  }
  assert.ok(checkedCalls >= 25, `expected to inspect >= 25 capture call sites, found ${checkedCalls}`);
  assert.deepEqual(violations, [], `unguarded pointer capture calls found:\n${violations.join("\n")}`);
});

test("oracle: reach/app.mjs uses guarded water?.close() on pagehide and chartTarget for chart clicks", () => {
  const reachApp = fs.readFileSync(path.join(explorerRoot, "reach/app.mjs"), "utf8");
  assert.match(reachApp, /addEventListener\("pagehide",[^\n]*water\?\.close\(\)/, "pagehide must guard water?.close()");
  assert.doesNotMatch(reachApp, /water\.close\(\)/, "no unguarded water.close() may remain in reach/app.mjs");
  assert.match(reachApp, /import\s*\{[^}]*\bchartTarget\b[^}]*\}\s*from\s*"\.\/sea\.mjs"/, "reach/app.mjs must import chartTarget");
  assert.match(reachApp, /chart\.onclick\s*=\s*e\s*=>\s*steer\(chartTarget\(/, "chart.onclick must route through chartTarget");
  assert.match(
    reachApp,
    /button\.onpointerup\s*=\s*button\.onpointercancel\s*=\s*button\.onlostpointercapture\s*=\s*e\s*=>\s*\{\s*if\s*\(\s*held\s*===\s*button\.dataset\.key\s*&&\s*heldPointer\s*!==\s*null\s*&&\s*e\.pointerId\s*===\s*heldPointer\s*\)\s*halt\(\)\s*;\s*\}/,
    "button.onpointerup/onpointercancel/onlostpointercapture must gate on heldPointer !== null && e.pointerId === heldPointer"
  );
});

test("oracle: reach/app.mjs button pointer release ignores unrelated pointers during keyboard and primary pointer holds", async (t) => {
  const { registerHooks } = await import("node:module");
  const prevKeys = ["window", "document", "location", "history", "localStorage", "matchMedia", "addEventListener", "removeEventListener", "requestAnimationFrame", "performance"];
  const prevDesc = new Map(prevKeys.map((k) => [k, Object.getOwnPropertyDescriptor(globalThis, k)]));
  const winListeners = new Map();
  const docListeners = new Map();
  const orders = [];
  const makeClassList = () => {
    const s = new Set();
    return {
      add: (c) => s.add(c),
      remove: (c) => s.delete(c),
      toggle: (c, f) => (f ? s.add(c) : s.delete(c)),
      contains: (c) => s.has(c),
    };
  };
  const makeEl = (tag = "div", id = "") => ({
    id,
    tagName: tag.toUpperCase(),
    textContent: "",
    value: "",
    hidden: false,
    open: false,
    dataset: {},
    classList: makeClassList(),
    style: {},
    setAttribute() {},
    append() {},
    focus() {},
    select() {},
    querySelector: () => makeEl("summary"),
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 256, height: 256 }),
    getContext: () => ({
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
      fillRect() {},
      beginPath() {},
      arc() {},
      fill() {},
      strokeRect() {},
      clearRect() {},
    }),
  });
  const byId = new Map();
  const getEl = (id) => {
    if (!byId.has(id)) byId.set(id, makeEl(id === "sea" || id === "chart" ? "canvas" : "div", id));
    return byId.get(id);
  };
  const keyButtons = ["w", "a", "s", "d"].map((k) => {
    const b = makeEl("button");
    b.dataset.key = k;
    return b;
  });
  const hook = registerHooks({
    resolve(specifier, context, nextResolve) {
      if (specifier === "../runtime.mjs") return { url: "virtual:reach-test-runtime", shortCircuit: true };
      if (specifier === "./surf-records.mjs") return { url: "virtual:reach-test-noop", shortCircuit: true };
      return nextResolve(specifier, context);
    },
    load(url, context, nextLoad) {
      if (url === "virtual:reach-test-runtime") {
        return {
          format: "module",
          shortCircuit: true,
          source: `export class WebWasmApp {
            static async load() { return new WebWasmApp(); }
            update(_n, line) { globalThis.__reachOrders.push(line); }
            records() { return { score: 0, visits: 0, z: 0, x: 10, y: 10, tx: 12, ty: 12, distance: 4, h: 0, message: "Ready" }; }
            snapshot() { return "snap"; }
            restore() {}
            reset() {}
          }`,
        };
      }
      if (url === "virtual:reach-test-noop") {
        return { format: "module", shortCircuit: true, source: "" };
      }
      return nextLoad(url, context);
    },
  });
  const dispatchWin = (type, ev) => { for (const fn of [...(winListeners.get(type) || [])]) fn(ev); };
  t.after(() => {
    dispatchWin("pagehide", {});
    hook.deregister();
    delete globalThis.__reachOrders;
    for (const [k, d] of prevDesc) {
      if (d) Object.defineProperty(globalThis, k, d);
      else delete globalThis[k];
    }
  });
  globalThis.__reachOrders = orders;
  globalThis.location = new URL("https://example.test/reach/#free");
  globalThis.history = { replaceState() {} };
  globalThis.localStorage = { getItem: () => null, setItem() {} };
  globalThis.matchMedia = () => ({ matches: false, addEventListener() {} });
  globalThis.requestAnimationFrame = () => 1;
  globalThis.addEventListener = (type, fn) => {
    if (!winListeners.has(type)) winListeners.set(type, new Set());
    winListeners.get(type).add(fn);
  };
  globalThis.removeEventListener = (type, fn) => { winListeners.get(type)?.delete(fn); };
  globalThis.window = globalThis;
  globalThis.document = {
    body: makeEl("body"),
    hidden: false,
    createElement: (tag) => makeEl(tag),
    getElementById: getEl,
    querySelector(sel) {
      const m = /^\[data-key="([^"]+)"\]$/.exec(sel);
      if (m) return keyButtons.find((b) => b.dataset.key === m[1]) || null;
      return null;
    },
    querySelectorAll(sel) {
      if (sel === "[data-key]") return keyButtons;
      return [];
    },
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
  };

  await import(new URL("../reach/app.mjs?pointer-guard-test=" + Date.now(), import.meta.url));
  await new Promise((resolve) => setTimeout(resolve, 25));

  const btnW = keyButtons[0];
  // 1. Active keyboard hold must NOT be cancelled by unrelated button pointerup/pointercancel/lostpointercapture.
  dispatchWin("keydown", { key: "w", repeat: false, target: { matches: () => false }, preventDefault() {} });
  assert.equal(btnW.classList.contains("active"), true, "keyboard hold activates W button");
  btnW.onpointerup({ isPrimary: false, pointerId: 99 });
  btnW.onpointercancel({ isPrimary: false, pointerId: 99 });
  btnW.onlostpointercapture({ isPrimary: false, pointerId: 99 });
  assert.equal(btnW.classList.contains("active"), true, "unrelated button pointer release must not cancel keyboard hold");
  dispatchWin("keyup", { key: "w" });
  assert.equal(btnW.classList.contains("active"), false, "matching keyup ends keyboard hold");

  // 2. Active primary pointer hold (id=42) must NOT be cancelled by secondary pointer (id=99), and MUST end on id=42.
  btnW.onpointerdown({ isPrimary: true, button: 0, pointerId: 42 });
  assert.equal(btnW.classList.contains("active"), true, "primary pointerdown activates W button");
  btnW.onpointerup({ isPrimary: false, pointerId: 99 });
  btnW.onpointercancel({ isPrimary: false, pointerId: 99 });
  btnW.onlostpointercapture({ isPrimary: false, pointerId: 99 });
  assert.equal(btnW.classList.contains("active"), true, "secondary pointer release must not cancel primary pointer hold");
  btnW.onpointerup({ isPrimary: true, pointerId: 42 });
  assert.equal(btnW.classList.contains("active"), false, "primary pointerup ends primary pointer hold");
});

