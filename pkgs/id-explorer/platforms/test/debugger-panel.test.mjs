import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  createBreakpointStore,
  createDebuggerController,
  createDebuggerPanelView,
  formatFlagsValue,
  formatHexAddress,
  formatHexDump,
  parseAddressInput,
  parseByteInput,
  parseSearchPattern,
  pokeAdapterMemory,
  readAdapterDebugSnapshot,
  renderDebuggerDom,
  searchMemoryBytes,
} from "../../system/debugger-panel.mjs";
import {
  handleDebuggerShortcut,
  runFrameWithBreakpoints,
  stepSingleFrame,
  stepSingleInstruction,
} from "../../system/system.mjs";
import { buildDiagnosticSnapshot, renderDiagnosticsText } from "../diagnostics-panel.mjs";
import { createAdapter as createWasm4Adapter } from "../adapters/wasm4.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const debuggerMjsPath = path.resolve(here, "../../system/debugger-panel.mjs");
const systemMjsPath = path.resolve(here, "../../system/system.mjs");

function createMockDoc() {
  class MockElement {
    constructor(tag) {
      this.tagName = tag.toUpperCase();
      this.className = "";
      this.type = "";
      this.value = "";
      this.placeholder = "";
      this.open = false;
      this.attributes = new Map();
      this.children = [];
      this.listeners = new Map();
      this._text = "";
    }
    set innerHTML(_v) {
      throw new Error("SECURITY VIOLATION: innerHTML must never be used in debugger-panel.mjs");
    }
    set outerHTML(_v) {
      throw new Error("SECURITY VIOLATION: outerHTML must never be used in debugger-panel.mjs");
    }
    insertAdjacentHTML() {
      throw new Error("SECURITY VIOLATION: insertAdjacentHTML must never be used");
    }
    get textContent() {
      if (this.children.length === 0) return this._text;
      return this._text + this.children.map((c) => c.textContent).join("");
    }
    set textContent(v) {
      this._text = String(v ?? "");
      this.children = [];
    }
    setAttribute(k, v) {
      this.attributes.set(k, String(v));
      if (k === "open") this.open = true;
    }
    getAttribute(k) {
      return this.attributes.has(k) ? this.attributes.get(k) : null;
    }
    appendChild(child) {
      this.children.push(child);
      return child;
    }
    addEventListener(type, fn) {
      if (!this.listeners.has(type)) this.listeners.set(type, []);
      this.listeners.get(type).push(fn);
    }
    dispatch(type, event = {}) {
      for (const fn of this.listeners.get(type) || []) {
        fn(event);
      }
    }
    findAll(pred, acc = []) {
      if (pred(this)) acc.push(this);
      for (const c of this.children) c.findAll(pred, acc);
      return acc;
    }
  }
  return {
    createElement(tag) {
      return new MockElement(tag);
    },
  };
}

test("F16 parseAddressInput & formatHexDump parse hex/decimal addresses and format 16-byte hex+ASCII rows (oracle: M3 F16 memory viewer formatting)", () => {
  assert.deepEqual(parseAddressInput("0x200", 0x1000), { ok: true, address: 0x200, clamped: false });
  assert.deepEqual(parseAddressInput("$200", 0x1000), { ok: true, address: 0x200, clamped: false });
  assert.deepEqual(parseAddressInput("512", 0x1000), { ok: true, address: 0x200, clamped: false });
  assert.deepEqual(parseAddressInput("0x9999", 0x0fff), { ok: true, address: 0x0fff, clamped: true });
  assert.equal(parseAddressInput("", 0x1000).ok, false);
  assert.equal(parseAddressInput("not-hex", 0x1000).ok, false);
  assert.equal(parseAddressInput(-5, 0x1000).ok, false);

  assert.equal(formatHexAddress(0x200), "0x0200");
  assert.equal(formatHexAddress(null), "—");

  const sample = new Uint8Array([
    0x48, 0x65, 0x6c, 0x6c, 0x6f, 0x00, 0x1f, 0x7e,
    0x7f, 0xff, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46,
    0x31, 0x32,
  ]);
  const lines = formatHexDump(sample, 0x0200, 16);
  assert.equal(lines.length, 2);
  assert.equal(lines[0].addressHex, "0200");
  assert.equal(lines[0].ascii, "Hello..~..ABCDEF");
  assert.match(lines[0].line, /^0200: 48 65 6C 6C 6F 00 1F 7E 7F FF 41 42 43 44 45 46  \|Hello\.\.~\.\.ABCDEF\|$/);
  assert.equal(lines[1].addressHex, "0210");
  assert.equal(lines[1].ascii.trim(), "12");
});

test("F16 searchMemoryBytes finds hex and ASCII patterns including across 4096-byte chunk boundaries (oracle: M3 F16 memory search)", () => {
  const ram = new Uint8Array(8192);
  // Put ASCII "BEACON" straddling the 4096 chunk boundary (4093..4098)
  const tag = new TextEncoder().encode("BEACON");
  ram.set(tag, 4093);
  // Put hex sequence A9 01 8D at 0x0020 and 0x1200
  ram.set([0xa9, 0x01, 0x8d], 0x0020);
  ram.set([0xa9, 0x01, 0x8d], 0x1200);

  const readMem = (off, len) => ram.slice(off, Math.min(ram.length, off + len));

  const asciiRes = searchMemoryBytes(readMem, ram.length, "BEACON");
  assert.equal(asciiRes.ok, true);
  assert.equal(asciiRes.mode, "ascii");
  assert.deepEqual(asciiRes.matches, [4093]);

  const hexSpaced = searchMemoryBytes(readMem, ram.length, "A9 01 8D");
  assert.equal(hexSpaced.ok, true);
  assert.equal(hexSpaced.mode, "hex");
  assert.deepEqual(hexSpaced.matches, [0x0020, 0x1200]);

  const hexCompact = searchMemoryBytes(readMem, ram.length, "0xA9018D");
  assert.equal(hexCompact.ok, true);
  assert.equal(hexCompact.mode, "hex");
  assert.deepEqual(hexCompact.matches, [0x0020, 0x1200]);

  // Empty query fails cleanly
  assert.equal(parseSearchPattern("   ").ok, false);
});

test("F16 createBreakpointStore & createDebuggerController handle breakpoints, toggle, throttle, and stepping (oracle: M3 F16 concurrent play & breakpoint pause)", () => {
  const bps = createBreakpointStore();
  assert.equal(bps.add(0x0204).ok, true);
  assert.equal(bps.add(0x0200).ok, true);
  assert.deepEqual(bps.list(), [0x0200, 0x0204]);
  assert.equal(bps.has(0x0200), true);

  // Toggling disables breakpoint without deleting it
  assert.equal(bps.toggle(0x0200), false);
  assert.equal(bps.has(0x0200), false);
  assert.equal(bps.hasEntry(0x0200), true);
  assert.deepEqual(bps.list(), [0x0204]);

  assert.equal(bps.remove(0x0204), true);
  assert.deepEqual(bps.list(), []);

  // Controller throttle + breakpoint hit detection
  const ctrl = createDebuggerController({ open: false, pageSize: 256, throttleMs: 100 });
  assert.equal(ctrl.shouldRefreshNow(1000, false), false); // closed -> no live refresh
  assert.equal(ctrl.shouldRefreshNow(1000, true), true); // forced refresh always runs

  ctrl.setOpen(true);
  assert.equal(ctrl.shouldRefreshNow(1050, false), false); // < 100ms since 1000
  assert.equal(ctrl.shouldRefreshNow(1105, false), true); // >= 100ms -> ~10 Hz refresh

  let currentPc = 0x0200;
  const mockAdapter = {
    getDebugState: () => ({
      pc: currentPc,
      sp: 0x01fd,
      flags: "NV-BDIZC",
      cycleCount: 1234,
      frameCount: 12,
      registers: { A: 0x42, X: 0x10, Y: 0xff },
      memorySize: 1024,
      vramSize: 2048,
      regions: [{ name: "RAM", offset: 0, size: 512 }, { name: "WRAM", offset: 512, size: 512 }],
    }),
    readMemory: (off, len) => new Uint8Array(len).fill(off & 0xff),
    getVramSnapshot: () => ({ width: 256, height: 240, pixels: new Uint8Array(256 * 240), palette: [0, 1, 2, 3] }),
  };

  assert.equal(ctrl.addBreakpoint("0x0210").ok, true);
  assert.deepEqual(ctrl.checkBreakpointHit(mockAdapter), { hit: false, pc: 0x0200 });

  currentPc = 0x0210;
  assert.deepEqual(ctrl.checkBreakpointHit(mockAdapter), { hit: true, pc: 0x0210 });
  assert.equal(ctrl.state.lastHitBp, 0x0210);

  // Disable breakpoint -> does not hit (short-circuits without reading getDebugState)
  ctrl.toggleBreakpoint(0x0210);
  assert.deepEqual(ctrl.checkBreakpointHit(mockAdapter), { hit: false, pc: null });

  // Paging & jump
  assert.equal(ctrl.jumpTo("0x0100", 1024).ok, true);
  assert.equal(ctrl.state.memOffset, 0x0100);
  assert.equal(ctrl.nextPage(1024), 0x0200);
  assert.equal(ctrl.prevPage(), 0x0100);
});

test("F16 readAdapterDebugSnapshot and renderDebuggerDom work safely with both full and minimal adapters and zero innerHTML (oracle: M3 F16 safe DOM rendering)", () => {
  // Minimal adapter with no debug methods never throws
  const minimalSnap = readAdapterDebugSnapshot({
    getFrame: () => ({ width: 160, height: 144, rgba: new Uint8Array(160 * 144 * 4) }),
  });
  assert.equal(minimalSnap.supported, false);
  assert.equal(minimalSnap.vram.width, 160);
  assert.equal(minimalSnap.vram.height, 144);

  const doc = createMockDoc();
  const ram = new Uint8Array(512);
  ram.set(new TextEncoder().encode("HELLO_VRAM"), 0x0010);

  const fullAdapter = {
    getDebugState: () => ({
      pc: 0x0208,
      sp: 0x00ff,
      flags: 0x04,
      cycleCount: 99,
      frameCount: 3,
      registers: { V0: 0x0a, I: 0x0300 },
      memorySize: 512,
      vramSize: 256,
      regions: [{ name: "RAM", offset: 0, size: 512 }],
    }),
    readMemory: (off, len) => ram.slice(off, off + len),
    getVramSnapshot: () => ({ width: 64, height: 32, pixels: new Uint8Array(2048), palette: [0, 1] }),
  };

  const ctrl = createDebuggerController({ open: true });
  ctrl.addBreakpoint("0x0208");
  ctrl.checkBreakpointHit(fullAdapter);
  ctrl.search(fullAdapter, "HELLO");

  const calls = [];
  const vm = ctrl.getViewModel(fullAdapter, { running: false, systemName: "CHIP-8" });
  const dom = renderDebuggerDom(vm, doc, {
    onRun: () => calls.push("run"),
    onPause: () => calls.push("pause"),
    onStep: () => calls.push("step"),
    onJumpAddress: (addr) => calls.push(["jump", addr]),
    onRemoveBreakpoint: (addr) => calls.push(["rmBp", addr]),
  });

  assert.equal(dom.tagName, "DETAILS");
  assert.equal(dom.open, true);
  assert.ok(dom.textContent.includes("0x0208"));
  assert.ok(dom.textContent.includes("HELLO_VRAM"));
  assert.ok(dom.textContent.includes("64×32"));
  assert.ok(dom.textContent.includes("VRAM 256 B"));

  // Exercise Resume / Pause / Step buttons
  const buttons = dom.findAll((el) => el.tagName === "BUTTON");
  buttons.find((b) => b.getAttribute("data-dbg-action") === "run").dispatch("click");
  buttons.find((b) => b.getAttribute("data-dbg-action") === "pause").dispatch("click");
  buttons.find((b) => b.getAttribute("data-dbg-action") === "step").dispatch("click");
  assert.deepEqual(calls.slice(0, 3), ["run", "pause", "step"]);

  // Assert zero innerHTML in debugger-panel.mjs source
  const dbgSrc = fs.readFileSync(debuggerMjsPath, "utf8");
  assert.doesNotMatch(dbgSrc, /\.innerHTML\b/);
  assert.doesNotMatch(dbgSrc, /\.outerHTML\b/);
  assert.doesNotMatch(dbgSrc, /insertAdjacentHTML/);
});

test("F16 privacy/telemetry boundary: debugger never touches diagnostics/network and diagnostics-panel never emits ROM/RAM bytes (oracle: M3 F16 telemetry isolation invariant)", () => {
  const dbgCodeOnly = fs
    .readFileSync(debuggerMjsPath, "utf8")
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/\/\/.*$/gm, "");
  assert.doesNotMatch(dbgCodeOnly, /buildDiagnosticSnapshot/);
  assert.doesNotMatch(dbgCodeOnly, /sanitizeTelemetry/);
  assert.doesNotMatch(dbgCodeOnly, /\bfetch\s*\(/);
  assert.doesNotMatch(dbgCodeOnly, /sendBeacon/);

  // Extract renderDiagnostics() body from system.mjs and confirm it never reads debug state or memory
  const sysSrc = fs.readFileSync(systemMjsPath, "utf8");
  const match = sysSrc.match(/function renderDiagnostics\(\)\s*\{[\s\S]*?\n\}/);
  assert.ok(match, "expected renderDiagnostics() in system.mjs");
  const renderDiagBody = match[0];
  assert.doesNotMatch(renderDiagBody, /getDebugState/);
  assert.doesNotMatch(renderDiagBody, /readMemory/);
  assert.doesNotMatch(renderDiagBody, /getVramSnapshot/);
  assert.doesNotMatch(renderDiagBody, /debuggerController/);

  // Even if someone tried to inject ROM/RAM bytes or register dumps into buildDiagnosticSnapshot,
  // diagnostics-panel strips forbidden keys and allowlists only scalar telemetry fields.
  const secretMarker = "SECRET_RAM_BYTES_0xDEADBEEF";
  const snapshot = buildDiagnosticSnapshot({
    systemId: "nes",
    profileId: "nes-homebrew",
    romBytes: secretMarker,
    romContents: secretMarker,
    memoryBytes: secretMarker,
    debugState: { pc: 0x8000, registers: { A: secretMarker } },
  });
  const text = renderDiagnosticsText(snapshot);
  assert.equal(text.includes(secretMarker), false);
  assert.equal(JSON.stringify(snapshot).includes(secretMarker), false);
});

test("F16 formatFlagsValue & renderDebuggerDom render plain-object CPU flags cleanly without [object Object] (oracle: M3 F16 object flags rendering)", () => {
  assert.equal(formatFlagsValue({}), "—");
  assert.equal(formatFlagsValue(null), "—");
  assert.equal(formatFlagsValue(undefined), "—");
  assert.equal(formatFlagsValue({ Z: 1, N: 0, H: 1, C: 0 }), "Z=1 N=0 H=1 C=0");
  assert.equal(formatFlagsValue({ carry: true, zero: false, mode: "SYS" }), "carry=1 zero=0 mode=SYS");
  assert.equal(formatFlagsValue(0x04), "0x04");
  assert.equal(formatFlagsValue("NV-BDIZC"), "NV-BDIZC");

  const doc = createMockDoc();
  const ctrl = createDebuggerController({ open: true });

  // 1. Empty flags object {} renders "—" and never "[object Object]"
  const emptyFlagsAdapter = {
    getDebugState: () => ({
      pc: 0x0200,
      sp: 0x00ff,
      flags: {},
      registers: { A: 0x01 },
      memorySize: 64,
    }),
    readMemory: () => new Uint8Array(64),
  };
  const emptyDom = renderDebuggerDom(
    ctrl.getViewModel(emptyFlagsAdapter, { running: false, systemName: "Test" }),
    doc,
  );
  assert.equal(emptyDom.textContent.includes("[object Object]"), false);

  // 2. Populated flags object (e.g. NES / GB / GBA shape) renders key=value pairs
  const populatedFlagsAdapter = {
    getDebugState: () => ({
      pc: 0x8000,
      sp: 0x01fd,
      flags: { Z: 1, N: 0, H: 1, C: 0, halted: false },
      registers: { A: 0x42 },
      memorySize: 64,
    }),
    readMemory: () => new Uint8Array(64),
  };
  const popDom = renderDebuggerDom(
    ctrl.getViewModel(populatedFlagsAdapter, { running: true, systemName: "NES" }),
    doc,
  );
  assert.equal(popDom.textContent.includes("[object Object]"), false);
  assert.ok(popDom.textContent.includes("Z=1 N=0 H=1 C=0 halted=0"));

  // 3. Real WASM-4 adapter returns object flags and renders cleanly
  const realWasm4 = createWasm4Adapter();
  const realDom = renderDebuggerDom(
    ctrl.getViewModel(realWasm4, { running: false, systemName: "WASM-4" }),
    doc,
  );
  assert.equal(realDom.textContent.includes("[object Object]"), false);
});

test("R6 F3 createDebuggerPanelView patches DOM in-place without mount.replaceChildren teardown and preserves button identity + hex scrollTop (oracle: R6 F3 patch-in-place debugger)", () => {
  const doc = createMockDoc();
  const mount = doc.createElement("div");
  let replaceCount = 0;
  mount.replaceChildren = (...nodes) => {
    replaceCount += 1;
    mount.children = [...nodes];
  };

  const ram = new Uint8Array(512);
  ram[0] = 0x11;
  let pc = 0x0200;
  let frames = 1;
  const adapter = {
    getDebugState: () => ({
      pc,
      sp: 0x01ff,
      flags: { Z: 0 },
      cycleCount: frames * 100,
      frameCount: frames,
      registers: { A: frames },
      memorySize: ram.length,
      regions: [{ name: "RAM", offset: 0, size: 512 }],
    }),
    readMemory: (off, len) => ram.slice(off, off + len),
    writeMemory: (off, byte) => {
      ram[off] = byte & 0xff;
      return { ok: true };
    },
  };

  const ctrl = createDebuggerController({ open: true });
  const actions = [];
  const view = createDebuggerPanelView(mount, doc, {
    onPause: () => actions.push("pause"),
    onStepFrame: () => actions.push("step-frame"),
    onStepInstr: () => actions.push("step-instr"),
    onPokeMemory: (a, b) => {
      ctrl.poke(adapter, a, b);
      view.update(ctrl.getViewModel(adapter, { running: false, stepMode: "instruction" }));
    },
  });

  view.update(ctrl.getViewModel(adapter, { running: true, systemName: "NES", stepMode: "instruction" }));
  assert.equal(replaceCount, 1);

  const pauseBtnRef = view.elements.pauseBtn;
  const stepFrameBtnRef = view.elements.stepFrameBtn;
  const stepInstrBtnRef = view.elements.stepInstrBtn;
  view.elements.hexPre.scrollTop = 128;

  // Simulate 5 live 10Hz ticks while running
  for (let i = 0; i < 5; i += 1) {
    pc += 2;
    frames += 1;
    ram[0] = (ram[0] + 1) & 0xff;
    view.update(ctrl.getViewModel(adapter, { running: true, systemName: "NES", stepMode: "instruction" }));
  }

  // Mount was NEVER replaced after initial mount!
  assert.equal(replaceCount, 1);
  // Exact DOM node identity preserved for buttons
  assert.equal(view.elements.pauseBtn, pauseBtnRef);
  assert.equal(view.elements.stepFrameBtn, stepFrameBtnRef);
  assert.equal(view.elements.stepInstrBtn, stepInstrBtnRef);
  // scrollTop preserved
  assert.equal(view.elements.hexPre.scrollTop, 128);
  // Live values updated in-place
  assert.ok(view.root.textContent.includes("0x020A"));

  // Buttons remain clickable
  pauseBtnRef.dispatch("click");
  stepFrameBtnRef.dispatch("click");
  stepInstrBtnRef.dispatch("click");
  assert.deepEqual(actions, ["pause", "step-frame", "step-instr"]);

  // Live memory poke writes byte and refreshes hex dump immediately
  view.elements.pokeAddrInput.value = "0x0000";
  view.elements.pokeValInput.value = "0xAB";
  view.elements.pokeBtn.dispatch("click");
  assert.equal(ram[0], 0xab);
  assert.ok(view.elements.hexPre.textContent.includes("0000: AB"));

  // Read-only adapter returns clear readOnly status without throwing
  const roRes = pokeAdapterMemory({ readMemory: () => new Uint8Array(16) }, "0x00", "0x42", 16);
  assert.equal(roRes.ok, false);
  assert.equal(roRes.readOnly, true);
  assert.equal(parseByteInput("0xFF").byte, 255);
  assert.equal(parseByteInput("256").ok, false);
});

test("R6 F3 stepSingleFrame works on paused adapters, runFrameWithBreakpoints halts mid-frame on exact PC, and keyboard shortcuts ignore inputs (oracle: R6 F3 live stepping & breakpoints)", () => {
  // 1. Paused adapter that skips runFrame() when paused (like gb / chip8)
  let paused = true;
  let frames = 0;
  const gbLikeAdapter = {
    pause() { paused = true; },
    resume() { paused = false; },
    getDebugState: () => ({ pc: 0x0100 + frames, paused, frameCount: frames }),
    runFrame() {
      if (paused) return { ok: true, paused: true, skipped: true };
      frames += 1;
      return { ok: true, frameCount: frames };
    },
  };
  const stepRes = stepSingleFrame(gbLikeAdapter);
  assert.equal(stepRes.ok, true);
  assert.equal(frames, 1);
  assert.equal(paused, true, "adapter must be re-paused after stepping 1 frame");

  // 2. stepSingleInstruction refuses frame-only VMs cleanly
  const frameOnlyRes = stepSingleInstruction(gbLikeAdapter, { capabilities: { stepMode: "frame" } });
  assert.equal(frameOnlyRes.ok, false);
  assert.equal(frameOnlyRes.code, "frame_only");

  // 3. runFrameWithBreakpoints steps instruction-by-instruction and halts mid-frame on exact PC
  let pc = 0x8000;
  let instrs = 0;
  const nesLikeAdapter = {
    step() {
      pc += 2;
      instrs += 1;
      return { ok: true, pc };
    },
    runFrame() {
      pc += 10000;
      return { ok: true };
    },
    getDebugState: () => ({ pc }),
  };
  const ctrl = createDebuggerController({ open: true });
  ctrl.addBreakpoint("0x800A");
  const { bpHit } = runFrameWithBreakpoints(
    nesLikeAdapter,
    { capabilities: { stepMode: "instruction" } },
    ctrl,
    500,
  );
  assert.equal(bpHit.hit, true);
  assert.equal(bpHit.pc, 0x800a);
  assert.equal(instrs, 5);

  // 4. Keyboard shortcuts P / F8 / F10 / F11 fire outside inputs and are ignored inside inputs
  const fired = [];
  const handlers = {
    onTogglePause: () => fired.push("pause"),
    onStepFrame: () => fired.push("frame"),
    onStepInstr: () => fired.push("instr"),
  };
  assert.equal(handleDebuggerShortcut({ key: "p", target: { tagName: "BODY" } }, handlers), true);
  assert.equal(handleDebuggerShortcut({ key: "F8", target: { tagName: "BODY" } }, handlers), true);
  assert.equal(handleDebuggerShortcut({ key: "F10", target: { tagName: "BODY" } }, handlers), true);
  assert.equal(handleDebuggerShortcut({ key: "F11", target: { tagName: "BODY" } }, handlers), true);
  assert.equal(handleDebuggerShortcut({ key: "p", target: { tagName: "INPUT" } }, handlers), false);
  assert.equal(handleDebuggerShortcut({ key: "F10", target: { tagName: "TEXTAREA" } }, handlers), false);
  assert.deepEqual(fired, ["pause", "pause", "frame", "instr"]);
});

test("R7 M4: pokeAdapterMemory treats boolean false from adapter.writeMemory as a rejected read-only write", () => {
  const romAdapter = {
    getDebugState: () => ({ memorySize: 0x10000 }),
    writeMemory: (addr, _byte) => addr >= 0xc000,
  };
  const rejected = pokeAdapterMemory(romAdapter, "0x0000", "0xAB", 0x10000);
  assert.equal(rejected.ok, false);
  assert.equal(rejected.readOnly, true);
  assert.match(rejected.reason, /rejected|read-only/i);

  const accepted = pokeAdapterMemory(romAdapter, "0xC000", "0xAB", 0x10000);
  assert.equal(accepted.ok, true);
  assert.equal(accepted.address, 0xc000);
  assert.equal(accepted.byte, 0xab);
});

