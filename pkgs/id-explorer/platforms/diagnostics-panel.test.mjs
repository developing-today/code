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

test("Roc measurements split Wasm calls, nested ABI and host work without retaining inputs", async () => {
  const { createPlayerMeasurements } = await import("./diagnostics-panel.mjs");
  let t = 0;
  const meter = createPlayerMeasurements(() => t);
  const app = {
    ex: { memory: new WebAssembly.Memory({initial: 1}), web_update(x) { t += 5; return x; } },
    update(x) { t += 2; return this.ex.web_update(x); },
    sendHostEvent(x) { t += 1; return this.update(x); },
    snapshot() { t += 3; return "private-save"; },
  };
  meter.instrument(app);
  meter.instrument(app);
  assert.equal(app.snapshot(), "private-save");
  t += 20;
  assert.equal(meter.begin("input"), true);
  assert.equal(meter.begin("paint"), false);
  assert.equal(app.sendHostEvent("private-input"), "private-input");
  t += 4;
  const s = meter.finish(app.ex.memory);
  assert.deepEqual([s.guestMs, s.abiMs, s.renderMs, s.frameMs], [5, 3, 4, 12]);
  assert.equal(s.inputLatencyMs, 12);
  assert.equal(s.coldLaunchMs, 35);
  assert.equal(s.saveMs, 3);
  assert.equal(s.memBytes, 65536);
  assert.equal(s.budgetClass, "turn");
  assert.equal(s.fps, null);
  assert.doesNotMatch(JSON.stringify(s), /private/);
  assert.ok(Object.isFrozen(s));
  app.ex.memory.grow(1);
  for (let i = 0; i < 10; i++) {
    meter.begin("tick");
    t += 20;
    assert.equal(meter.finish(app.ex.memory, [16]), null);
  }
  assert.equal(meter.latest().memBytes, 131072);
  assert.equal(meter.latest().fps, 50);
  assert.equal(meter.latest().frameBudgetMisses, 10);
  assert.equal(meter.latest().inputLatencyMs, 12);
  meter.begin("nextTick");
  assert.equal(meter.finish(null, [33]).budgetClass, "30hz");
  meter.begin("paint");
  meter.cancel();
  assert.equal(meter.finish(null), null);
});

test("low-rate tick streams measure their cadence without throttling simulation", async () => {
  const { createPlayerMeasurements } = await import("./diagnostics-panel.mjs");
  let t = 0;
  const meter = createPlayerMeasurements(() => t);
  for (let i = 0; i < 6; i++) {
    meter.begin("tick");
    t += 50;
    const sample = meter.finish(null, [50]);
    assert.equal(sample !== null, i === 0 || i === 5);
  }
  assert.equal(meter.latest().fps, 20);
  assert.equal(meter.latest().targetFrameMs, 50);
  assert.equal(meter.latest().frameBudgetMisses, 0);
});

test("profile follows the active guest across a switch and eject", async () => {
  const { playerProfile } = await import("./diagnostics-panel.mjs");
  for (const profile of ["chip8", "superchip", "xochip"]) {
    assert.equal(playerProfile("chip8", { cart_profile: profile, profile: "stale" }), profile);
  }
  assert.equal(playerProfile("chip8", {}), "chip8");
  assert.equal(playerProfile("chess", { cart_profile: "xochip" }), "default");
});

test("hosted metrics isolate a single observed request and disclose only timing and build", async () => {
  const { observeHostedTiming, readHostedTiming } = await import("./diagnostics-panel.mjs");
  const origin = "https://id.test";
  const entry = {
    name: origin + "/try/runs?actor=private", requestStart: 12, responseStart: 48, transferSize: 700,
    serverTiming: [
      { name: "compute", duration: 29 }, { name: "catalog", duration: 25 },
      { name: "id-do", duration: 15 }, { name: "id-d1", duration: 10 },
      { name: "id-release", description: "a".repeat(40) },
    ],
  };
  for (const name of ["file:///try/runs", "custom:/try/runs", "ftp://id.test/try/runs"]) {
    assert.equal(readHostedTiming({ ...entry, name }, new URL(name).origin), null);
  }
  assert.equal(readHostedTiming(entry, "null"), null);
  const local = "http://127.0.0.1:8787";
  assert.equal(readHostedTiming({ ...entry, name: local + "/try/runs" }, local).workerMs, 29);
  const sample = readHostedTiming(entry, origin);
  assert.deepEqual(sample, {
    state: "measured", workerMs: 29, doMs: 15, d1Ms: 10,
    queueMs: null, networkMs: 7, release: "a".repeat(40),
  });
  const snap = buildDiagnosticSnapshot({ remotePhases: sample });
  assert.equal(snap.remotePhases.wallEqualsCpuClaimed, false);
  assert.doesNotMatch(JSON.stringify(snap), /private|actor|https:/);
  for (const patch of [
    { name: "https://foreign.invalid/try/runs" }, { transferSize: 0 }, { workerStart: 1 },
    { responseStatus: 304 }, { serverTiming: [...entry.serverTiming, entry.serverTiming[0]] },
  ]) assert.equal(readHostedTiming({ ...entry, ...patch }, origin), null);
  let callback;
  const read = observeHostedTiming({
    location: {origin},
    PerformanceObserver: class {
      constructor(fn) { callback = fn; }
      observe(opts) { assert.deepEqual(opts, {type: "resource", buffered: true}); }
    },
  });
  assert.equal(read(), null);
  callback({ getEntries: () => [entry] });
  assert.deepEqual(read(), sample);
  callback({ getEntries: () => [{...entry, responseStart: 13, serverTiming: [entry.serverTiming[0]]}] });
  assert.equal(read().networkMs, null);
  assert.equal(read().doMs, null);
  assert.equal(read().d1Ms, null);
  assert.equal(observeHostedTiming({})(), null);
});

test("cpuWallRatio and hostSensors render measured values and fall back to 'unknown' when unmeasured or out of bounds", () => {
  // Oracle: Honesty invariant (#31724) — unmeasured or out-of-range CPU/power/thermal
  // telemetry stays null internally and renders literally as "unknown".
  const unknownSnap = buildDiagnosticSnapshot({ systemId: "chip8" });
  assert.equal(unknownSnap.cpuWallRatio, null);
  assert.equal(Object.isFrozen(unknownSnap.hostSensors), true);
  assert.deepEqual(unknownSnap.hostSensors, {
    cpuTempC: null,
    batteryDischargeW: null,
    thermalStatus: null,
  });
  const unknownText = renderDiagnosticsText(unknownSnap);
  assert.match(unknownText, /CPU \/ Wall Ratio: unknown/);
  assert.match(unknownText, /CPU Temperature: unknown/);
  assert.match(unknownText, /Battery Discharge: unknown/);
  assert.match(unknownText, /Thermal Status: unknown/);

  const measuredSnap = buildDiagnosticSnapshot({
    systemId: "wasm4",
    cpuWallRatio: 0.925,
    hostSensors: {
      cpuTempC: 52.5,
      batteryDischargeW: 3.125,
      thermalStatus: "moderate",
    },
  });
  assert.equal(measuredSnap.cpuWallRatio, 0.925);
  assert.deepEqual(measuredSnap.hostSensors, {
    cpuTempC: 52.5,
    batteryDischargeW: 3.125,
    thermalStatus: "moderate",
  });
  const measuredText = renderDiagnosticsText(measuredSnap);
  assert.match(measuredText, /CPU \/ Wall Ratio: 0\.925/);
  assert.match(measuredText, /CPU Temperature: 52\.500 °C/);
  assert.match(measuredText, /Battery Discharge: 3\.125 W/);
  assert.match(measuredText, /Thermal Status: moderate/);

  const numericThermalSnap = buildDiagnosticSnapshot({
    cpuWallRatio: -1,
    hostSensors: {
      cpuTempC: 250,
      batteryDischargeW: -0.5,
      thermalStatus: 2,
    },
  });
  assert.equal(numericThermalSnap.cpuWallRatio, null);
  assert.equal(numericThermalSnap.hostSensors.cpuTempC, null);
  assert.equal(numericThermalSnap.hostSensors.batteryDischargeW, null);
  assert.equal(numericThermalSnap.hostSensors.thermalStatus, "moderate");

  const badThermalSnap = buildDiagnosticSnapshot({
    hostSensors: { thermalStatus: 99 },
  });
  assert.equal(badThermalSnap.hostSensors.thermalStatus, null);
  const badHtml = renderDiagnosticsHtml(badThermalSnap);
  assert.match(badHtml, /<dt>Thermal Status<\/dt><dd>unknown<\/dd>/);
});

