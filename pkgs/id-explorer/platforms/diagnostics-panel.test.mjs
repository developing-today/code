/**
 * Tests for pkgs/id-explorer/platforms/diagnostics-panel.mjs (#31724).
 * Every test names its oracle.
 */

import assert from "node:assert/strict";
import test from "node:test";
import {
  FORBIDDEN_TELEMETRY_KEYS,
  buildDiagnosticSnapshot,
  renderDiagnosticsDom,
  renderDiagnosticsHtml,
  renderDiagnosticsText,
  sanitizeTelemetry,
} from "./diagnostics-panel.mjs";

function createMockDocument() {
  return {
    createElement(tag) {
      const attrs = new Map();
      const children = [];
      return {
        tagName: tag.toUpperCase(),
        textContent: "",
        children,
        setAttribute(k, v) {
          attrs.set(k, String(v));
        },
        getAttribute(k) {
          return attrs.get(k) ?? null;
        },
        appendChild(child) {
          children.push(child);
          return child;
        },
      };
    },
  };
}

test("sanitizeTelemetry strips nested forbidden and prototype-pollution keys without mutating input", () => {
  // Oracle: FORBIDDEN_TELEMETRY_KEYS contract — no forbidden key survives
  // anywhere in nested objects/arrays, and original input stays untouched.
  const raw = JSON.parse(
    '{"systemId":"wasm4","romBytes":[1,2,3],"nested":{"apiKey":"secret-val","input_transcript":"udlr","savePayload":{"x":1},"arr":[{"token":"tok","ok":true}]},"__proto__":{"polluted":true},"constructor":{"bad":1},"user_name":"alice"}',
  );
  const snapshotBefore = JSON.stringify(Object.getOwnPropertyNames(raw));
  const { clean, strippedKeys, strippedCount } = sanitizeTelemetry(raw);

  assert.equal(strippedCount, strippedKeys.length);
  assert.ok(strippedCount >= 6, `expected >=6 stripped keys, got ${strippedCount}`);
  assert.equal(clean.systemId, "wasm4");
  assert.equal("romBytes" in clean, false);
  assert.equal("apiKey" in clean.nested, false);
  assert.equal("input_transcript" in clean.nested, false);
  assert.equal("savePayload" in clean.nested, false);
  assert.equal("token" in clean.nested.arr[0], false);
  assert.equal(clean.nested.arr[0].ok, true);
  assert.equal(Object.prototype.hasOwnProperty.call(clean, "__proto__"), false);
  assert.equal(Object.prototype.hasOwnProperty.call(clean, "constructor"), false);
  assert.equal(({}).polluted, undefined);
  assert.equal(JSON.stringify(Object.getOwnPropertyNames(raw)), snapshotBefore);
});

test("unknown, null, undefined, and empty remote fields render literally as 'unknown', never blank or 0", () => {
  // Oracle: Honesty invariant — missing/empty/unmeasured metrics stay null and
  // render as the literal string "unknown" across text, HTML, and DOM outputs.
  const snap = buildDiagnosticSnapshot({
    systemId: "chip8",
    degradedReason: "",
    remotePhases: {
      state: "unknown",
      workerMs: "",
      doMs: null,
      d1Ms: undefined,
      queueMs: 12.3,
      networkMs: 99,
    },
  });

  assert.equal(snap.degradedReason, null);
  assert.equal(snap.remotePhases.state, "unknown");
  assert.equal(snap.remotePhases.workerMs, null);
  assert.equal(snap.remotePhases.queueMs, null);
  assert.equal(snap.remotePhases.networkMs, null);
  assert.equal(snap.frameMs, null);
  assert.equal(Object.isFrozen(snap), true);
  assert.equal(Object.isFrozen(snap.remotePhases), true);

  const text = renderDiagnosticsText(snap);
  assert.match(text, /Degraded Reason: unknown/);
  assert.match(text, /Remote State: unknown/);
  assert.match(text, /Remote Worker: unknown/);
  assert.match(text, /Remote Queue: unknown/);
  assert.match(text, /Frame Time: unknown/);
  assert.doesNotMatch(text, /Remote Worker: 0/);

  const html = renderDiagnosticsHtml(snap);
  assert.match(html, /<dt>Remote Worker<\/dt><dd>unknown<\/dd>/);
  assert.match(html, /<dt>Degraded Reason<\/dt><dd>unknown<\/dd>/);
});

test("renderDiagnosticsHtml escapes XSS payloads in all string fields", () => {
  // Oracle: Output encoding invariant — raw <script>, quotes, and ampersands
  // must never appear unescaped in rendered HTML.
  const xss = `<script>alert("x&'y")</script>`;
  const snap = buildDiagnosticSnapshot({
    buildId: xss,
    degradedReason: xss,
    supportMode: "degraded",
  });
  const html = renderDiagnosticsHtml(snap);
  assert.doesNotMatch(html, /<script>/);
  assert.match(html, /&lt;script&gt;alert\(&quot;x&amp;&#39;y&quot;\)&lt;\/script&gt;/);
  assert.match(html, /role="region"/);
  assert.match(html, /aria-label="VM Performance Diagnostics"/);
});

test("renderDiagnosticsDom and renderDiagnosticsText maintain accessible parity", () => {
  // Oracle: DOM structure invariant — section has role="region" and aria-label,
  // every <dt>/<dd> pair uses textContent matching line-mode text output.
  const doc = createMockDocument();
  const snap = buildDiagnosticSnapshot({
    buildId: "b-123",
    runtimeId: "wasmtime",
    runtimeVersion: "49.0.7",
    systemId: "wasm4",
    profileId: "default",
    guestHash: "sha256:abcd",
    fps: 60,
    budgetClass: "60hz",
    targetFrameMs: 16.7,
    frameMs: 4.2,
    frameBudgetMisses: 0,
    guestMs: 1.1,
    abiMs: 0.2,
    renderMs: 0.5,
    memBytes: 65536,
    memLimitBytes: 67108864,
    fuelUsed: 160,
    fuelLimit: 10000000,
    fuelRefused: false,
    audioUnderruns: 0,
    inputLatencyMs: 2.1,
    schedulerBackpressure: 0,
    coldLaunchMs: 2.0,
    saveMs: 0.3,
    syncMs: null,
    supportMode: "supported",
    remotePhases: {
      state: "measured",
      workerMs: 5.5,
      doMs: 8.2,
      d1Ms: 4.1,
      queueMs: 1.0,
      networkMs: 12.4,
    },
  });

  const el = renderDiagnosticsDom(snap, doc);
  assert.equal(el.tagName, "SECTION");
  assert.equal(el.getAttribute("role"), "region");
  assert.equal(el.getAttribute("aria-label"), "VM Performance Diagnostics");
  const dl = el.children.find((c) => c.tagName === "DL");
  assert.ok(dl);
  const text = renderDiagnosticsText(snap);
  for (let i = 0; i < dl.children.length; i += 2) {
    const dt = dl.children[i];
    const dd = dl.children[i + 1];
    assert.equal(dt.tagName, "DT");
    assert.equal(dd.tagName, "DD");
    assert.ok(text.includes(`${dt.textContent}: ${dd.textContent}`), `missing line: ${dt.textContent}: ${dd.textContent}`);
  }
});

test("property-style randomized inputs never leak forbidden values or emit NaN/Infinity", () => {
  // Oracle: Invariant over 200 randomized inputs — forbidden keys are always
  // stripped and formatted outputs never contain "NaN", "Infinity", or leaked secrets.
  let seed = 0x13579bdf;
  const next = () => {
    seed = ((seed * 1664525) + 1013904223) >>> 0;
    return seed;
  };
  for (let i = 0; i < 200; i += 1) {
    const secretVal = `LEAK_${next().toString(16)}`;
    const forbiddenKey = FORBIDDEN_TELEMETRY_KEYS[next() % FORBIDDEN_TELEMETRY_KEYS.length];
    const badNum = i % 3 === 0 ? Number.NaN : i % 3 === 1 ? Number.POSITIVE_INFINITY : -(next() % 100);
    const input = {
      systemId: "wasm4",
      frameMs: i % 4 === 0 ? badNum : (next() % 1000) / 10,
      guestMs: i % 5 === 0 ? badNum : (next() % 100) / 10,
      [forbiddenKey]: secretVal,
      remotePhases: {
        state: i % 2 === 0 ? "unknown" : "measured",
        workerMs: i % 3 === 0 ? badNum : (next() % 500) / 10,
      },
    };
    const snap = buildDiagnosticSnapshot(input);
    const text = renderDiagnosticsText(snap);
    const html = renderDiagnosticsHtml(snap);
    assert.equal(text.includes(secretVal), false);
    assert.equal(html.includes(secretVal), false);
    assert.equal(text.includes("NaN"), false);
    assert.equal(text.includes("Infinity"), false);
    assert.equal(html.includes("NaN"), false);
    assert.equal(html.includes("Infinity"), false);
    assert.ok(snap.privacy.strippedCount >= 1);
  }
});

test("sanitizeTelemetry and buildDiagnosticSnapshot handle circular references and preserve shared DAG refs", () => {
  // Oracle: Cycle-safety invariant — circular objects/arrays never throw RangeError
  // and back-edges become "[circular]", while non-cyclic shared objects are preserved.
  const shared = { note: "dag" };
  const input = { systemId: "chip8", a: shared, b: shared };
  input.self = input;
  const arr = [1, shared];
  arr.push(arr);
  input.arr = arr;

  const { clean } = sanitizeTelemetry(input);
  assert.equal(clean.self, "[circular]");
  assert.equal(clean.arr[2], "[circular]");
  assert.deepEqual(clean.a, { note: "dag" });
  assert.deepEqual(clean.b, { note: "dag" });
  assert.doesNotThrow(() => JSON.stringify(clean));

  const snap = buildDiagnosticSnapshot(input);
  assert.equal(snap.systemId, "chip8");
  assert.equal(snap.remotePhases.wallEqualsCpuClaimed, false);
});

test("crafted unbranded object with truthy privacy cannot bypass sanitization or remote-phase honesty", () => {
  // Oracle: Snapshot-branding invariant — only WeakSet-branded snapshots returned by
  // buildDiagnosticSnapshot skip re-sanitization; crafted inputs are rebuilt.
  const crafted = {
    privacy: { sanitized: false, strippedCount: 0 },
    remotePhases: { state: "unknown", workerMs: 99 },
    apiKey: "should-strip",
  };

  const text = renderDiagnosticsText(crafted);
  assert.match(text, /Remote Worker: unknown/);
  assert.match(text, /Privacy Sanitized: yes \(stripped 1\)/);
  assert.equal(text.includes("should-strip"), false);

  const html = renderDiagnosticsHtml(crafted);
  assert.match(html, /<dt>Remote Worker<\/dt><dd>unknown<\/dd>/);
  assert.match(html, /<dt>Privacy Sanitized<\/dt><dd>yes \(stripped 1\)<\/dd>/);
  assert.equal(html.includes("should-strip"), false);

  const doc = createMockDocument();
  const el = renderDiagnosticsDom(crafted, doc);
  const dl = el.children.find((c) => c.tagName === "DL");
  const pairs = [];
  for (let i = 0; i < dl.children.length; i += 2) {
    pairs.push([dl.children[i].textContent, dl.children[i + 1].textContent]);
  }
  const map = new Map(pairs);
  assert.equal(map.get("Remote Worker"), "unknown");
  assert.equal(map.get("Privacy Sanitized"), "yes (stripped 1)");
});

test("buildDiagnosticSnapshot always sets remotePhases.wallEqualsCpuClaimed to false", () => {
  // Oracle: Contract #5 wall-vs-CPU honesty invariant — wallEqualsCpuClaimed is
  // always false even if caller attempts to pass true.
  const unknownSnap = buildDiagnosticSnapshot({
    remotePhases: { state: "unknown", wallEqualsCpuClaimed: true },
  });
  assert.equal(unknownSnap.remotePhases.wallEqualsCpuClaimed, false);

  const measuredSnap = buildDiagnosticSnapshot({
    remotePhases: { state: "measured", workerMs: 3.5, wallEqualsCpuClaimed: true },
  });
  assert.equal(measuredSnap.remotePhases.wallEqualsCpuClaimed, false);
  assert.equal(measuredSnap.remotePhases.workerMs, 3.5);
});
