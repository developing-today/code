// Round 6 Opaque-Box E2E — Tier 1 Feature Coverage: VM UX (F1, F2, F3)
// 15 tests: F1 (5), F2 (5), F3 (5)

import assert from "node:assert/strict";
import test from "node:test";

import {
  POSITIVE_FIXTURES,
  buildChip8BeepRom,
  createFakeDom,
  createSystemAdapter,
  loadContractModule,
  loadFixtureBytes,
  readExplorerFile,
  stripJsComments,
} from "./harness.mjs";

// ---------------------------------------------------------------------------
// F1: VM All-Apps & Vendored Cartridge Loader (5 tests)
// ---------------------------------------------------------------------------

test("F1.T1.1: Commit-pinned rawUrl resolution makes vendored cartridges loadable via vendorUrl or upstreamUrl fallback (oracle: resolveVendoredCartridgeUrl / vendored-cartridges.json)", async () => {
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  const vendored = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const entries = Array.isArray(vendored) ? vendored : vendored.cartridges ?? vendored.entries ?? [];
  assert.ok(entries.length >= 1000, `Expected >=1000 vendored cartridges, got ${entries.length}`);

  // Contract: system.mjs must derive commit-pinned rawUrl or /try/system/rom?id= proxy URL so canLoad is true for non-CHIP-8 systems
  const hasRomProxyOrRawUrl =
    /\/try\/system\/rom\?id=/.test(sysSrc) ||
    /raw\.githubusercontent\.com/.test(sysSrc) ||
    /resolveVendoredRomUrl|resolveCartridgeRawUrl|buildVendoredRawUrl/.test(sysSrc);
  assert.ok(
    hasRomProxyOrRawUrl,
    "system/system.mjs must resolve commit-pinned rawUrl or /try/system/rom?id= proxy URLs for vendored cartridges",
  );

  // Verify sample mirrored and non-mirrored entries have 40-hex commit-pinned URLs
  const sample = entries.slice(0, 25);
  for (const e of sample) {
    const url = e.mirrored ? e.vendorUrl : e.upstreamUrl;
    assert.ok(
      typeof url === "string" && /\/blob\/[0-9a-f]{40}\//.test(url),
      `Entry ${e.cartridgeId} must have 40-hex commit-pinned URL, got ${url}`,
    );
  }
});

test("F1.T1.2: Worker /try/system/rom?id=<cartridgeId> proxy route exists in src/starter.ts with SHA-256 verification (oracle: PROJECT_R6 Contract #4)", async () => {
  const starterSrc = stripJsComments(await readExplorerFile("src/starter.ts"));
  assert.ok(
    starterSrc.includes("/try/system/rom"),
    "src/starter.ts must implement same-origin /try/system/rom?id=<cartridgeId> read-only ROM proxy route",
  );
  assert.ok(
    /sha256|SHA-256/i.test(starterSrc),
    "src/starter.ts /try/system/rom route must verify fetched ROM bytes against entry.sha256",
  );
});

test("F1.T1.3: Global cross-system search across all 25 VMs and packaged Roc apps is wired in /try/system/ (oracle: F1 global picker contract)", async () => {
  const html = await readExplorerFile("system/index.html");
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));

  // Must support global/all-systems search scope and integrate /try/player/catalog.json or packaged Roc apps
  const hasAllAppsOrGlobal =
    /all-systems|allSystems|globalSearch|searchAll|all-apps|allApps|catalog\.json/i.test(sysSrc) &&
    /catalog\.json|packaged/i.test(sysSrc);
  assert.ok(
    hasAllAppsOrGlobal,
    "system/system.mjs must integrate global cross-system search across all 25 VMs and packaged Roc apps (/try/player/catalog.json)",
  );
  assert.ok(
    /search|filter/i.test(html),
    "system/index.html must expose search input for global cross-system/app discovery",
  );
});

test("F1.T1.4: Pagination / Load more removes the legacy 60-item unsearched display cap in /try/system/ (oracle: F1 pagination contract)", async () => {
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  const hasPagination =
    /load\s*more|loadMore|pageSize|visibleLimit|PAGE_SIZE|showMore/i.test(sysSrc);
  assert.ok(
    hasPagination,
    "system/system.mjs must implement pagination / 'Load more' instead of a hard 60-item unsearched display cap",
  );
});

test("F1.T1.5: Embedded packaged Roc/WebWasmApp runner in /try/system/ supports pause/step and Open in Full Player link (oracle: F1 Roc runner contract)", async () => {
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(
    /Open in Full Player/i.test(sysSrc),
    "system/system.mjs must provide an 'Open in Full Player →' link when running a packaged Roc/WebWasmApp",
  );
  assert.ok(
    /\/try\/player\/apps\/|WebWasmApp|roc-app|rocApp/i.test(sysSrc),
    "system/system.mjs must load packaged Roc/WebWasmApp binaries inside /try/system/",
  );
});

// ---------------------------------------------------------------------------
// F2: Built-In Interactive User Controller (5 tests)
// ---------------------------------------------------------------------------

test("F2.T1.1: createControllerPad mounts pure-DOM zero-innerHTML D-pad + face/shoulder/Start/Select layout for classic gamepad systems (oracle: PROJECT_R6 Contract #3)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const nesDesc = defaultRegistry.get("nes");
  const pad = createControllerPad({
    mount,
    systemDescriptor: nesDesc,
    onKeyDown() {},
    onKeyUp() {},
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  assert.equal(typeof pad.setSystem, "function", "pad.setSystem must be a function");
  assert.equal(typeof pad.setPressedKeys, "function", "pad.setPressedKeys must be a function");
  assert.equal(typeof pad.pollGamepads, "function", "pad.pollGamepads must be a function");
  assert.equal(typeof pad.destroy, "function", "pad.destroy must be a function");

  const buttons = mount.querySelectorAll("button");
  assert.ok(buttons.length >= 8, `Expected >=8 controller buttons for NES (D-pad+A/B/Start/Select), got ${buttons.length}`);
  assert.equal(mount._innerHtmlCalls, 0, "Controller pad must never use innerHTML");
});

test("F2.T1.2: createControllerPad adapts layout to 4x4 hex keypad for CHIP-8 and quick-command pills for zmachine/glulx (oracle: F2 adaptive layout contract)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const commands = [];
  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("chip8"),
    onKeyDown() {},
    onKeyUp() {},
    onTextCommand(cmd) {
      commands.push(cmd);
    },
  });
  t.after(() => pad?.destroy?.());

  const hexButtons = mount.querySelectorAll("button");
  assert.ok(hexButtons.length >= 16, `CHIP-8 layout must render 16 hex keypad buttons (0-F), got ${hexButtons.length}`);

  pad.setSystem(defaultRegistry.get("zmachine"));
  const ifButtons = mount.querySelectorAll("button");
  assert.ok(ifButtons.length >= 4, `Z-Machine IF layout must render quick-command pills, got ${ifButtons.length}`);
  // Click first quick-command button and verify onTextCommand fires
  ifButtons[0].click();
  assert.ok(commands.length >= 1, "Clicking an IF quick-command pill must invoke onTextCommand");
});

test("F2.T1.3: Multi-touch pointerdown/pointerup dispatches simultaneous independent onKeyDown/onKeyUp and setPressedKeys updates visual state (oracle: F2 multi-touch contract)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const downKeys = [];
  const upKeys = [];
  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("snes"),
    onKeyDown(k) { downKeys.push(k); },
    onKeyUp(k) { upKeys.push(k); },
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  const buttons = mount.querySelectorAll("button");
  assert.ok(buttons.length >= 2, "SNES controller must expose at least 2 interactive buttons");

  buttons[0].dispatchEvent({ type: "pointerdown", pointerId: 1 });
  buttons[1].dispatchEvent({ type: "pointerdown", pointerId: 2 });
  assert.equal(downKeys.length, 2, "Two simultaneous pointerdown events must fire two onKeyDown callbacks");
  assert.notEqual(downKeys[0], downKeys[1], "Distinct buttons must dispatch distinct keys");

  buttons[0].dispatchEvent({ type: "pointerup", pointerId: 1 });
  buttons[1].dispatchEvent({ type: "pointerup", pointerId: 2 });
  assert.equal(upKeys.length, 2, "Both pointerup events must release their respective keys");

  pad.setPressedKeys(new Set([downKeys[0]]));
  assert.equal(buttons[0].getAttribute("data-pressed"), "true", "setPressedKeys must highlight active key");
  assert.equal(buttons[1].getAttribute("data-pressed"), "false", "setPressedKeys must not highlight inactive key");
  pad.setPressedKeys(new Set());
  assert.equal(buttons[0].getAttribute("data-pressed"), "false", "clearing setPressedKeys must unhighlight key");
});

test("F2.T1.4: Web Gamepad API polling via pollGamepads() translates Standard Gamepad buttons/axes into onKeyDown/onKeyUp (oracle: F2 Gamepad API contract)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const downs = [];
  const ups = [];
  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("nes"),
    onKeyDown(k) { downs.push(k); },
    onKeyUp(k) { ups.push(k); },
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  const makeButtons = (pressedIndices = []) =>
    Array.from({ length: 16 }, (_, idx) => ({
      pressed: pressedIndices.includes(idx),
      value: pressedIndices.includes(idx) ? 1 : 0,
    }));

  // Press A (0) and D-pad Right (15)
  dom.setGamepads([{ connected: true, mapping: "standard", axes: [0, 0, 0, 0], buttons: makeButtons([0, 15]) }]);
  pad.pollGamepads();
  assert.ok(downs.length >= 2, `Expected >=2 onKeyDown events from pressed gamepad buttons, got ${downs.length}`);

  // Release all
  dom.setGamepads([{ connected: true, mapping: "standard", axes: [0, 0, 0, 0], buttons: makeButtons([]) }]);
  pad.pollGamepads();
  assert.ok(ups.length >= 2, `Expected >=2 onKeyUp events when gamepad buttons release, got ${ups.length}`);
});

test("F2.T1.5: Keyboard mapping legend renders per system and pointer-tagged systems forward canvas pointer input (oracle: F2 legend & pointer forwarding contract)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("nes"),
    onKeyDown() {},
    onKeyUp() {},
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  const text = mount.textContent;
  assert.ok(text.length > 0 && /arrow|z|x|enter|shift|wasd|key/i.test(text), "Controller pad must render keyboard mapping legend");

  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(
    /pointermove|pointerdown/.test(sysSrc) && /pointer/.test(sysSrc),
    "system/system.mjs must wire canvas pointer coordinate forwarding for pointer-tagged systems (pyxel/liko12/lowres-nx)",
  );
});

// ---------------------------------------------------------------------------
// F3: Live Pause, Step & Breakpoint Debugger (5 tests)
// ---------------------------------------------------------------------------

test("F3.T1.1: Patch-in-place debugger-panel.mjs preserves DOM node identity and scroll position across refreshes without mount.replaceChildren teardown (oracle: F3 patch-in-place DOM contract)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const dbgMod = await loadContractModule("system/debugger-panel.mjs", [
    "createDebuggerController",
    "createDebuggerPanelView",
  ]);
  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(10));

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const ctrl = dbgMod.createDebuggerController({ throttleMs: 0 });
  const view = dbgMod.createDebuggerPanelView(mount, dom.document, {});
  ctrl.setOpen(true);
  view.update(ctrl.getViewModel(adapter, { running: false, systemName: "CHIP-8", stepMode: "instruction" }));

  const firstBtn = mount.querySelector("button");
  const hexPre = mount.querySelector("pre");
  assert.ok(firstBtn, "Debugger panel must render controls when open");
  if (hexPre) hexPre.scrollTop = 128;

  const replaceCountBefore = mount._replaceChildrenCalls;
  adapter.runFrame();
  view.update(ctrl.getViewModel(adapter, { running: false, systemName: "CHIP-8", stepMode: "instruction" }));

  assert.equal(
    mount._replaceChildrenCalls,
    replaceCountBefore,
    "Patch-in-place refresh must NOT call mount.replaceChildren() on subsequent refreshes",
  );
  const secondBtn = mount.querySelector("button");
  assert.strictEqual(secondBtn, firstBtn, "Existing button DOM node identity must be preserved across refreshes");
  if (hexPre) {
    assert.equal(hexPre.scrollTop, 128, "Hex view scrollTop must be preserved across refreshes");
  }
});

test("F3.T1.2: Explicit Step Frame advances exactly 1 frame even while paused on gb and chip8 adapters (oracle: F3 paused step-frame contract)", async () => {
  for (const sysId of ["chip8", "gb"]) {
    const adapter = await createSystemAdapter(sysId);
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    await adapter.load(rom);
    adapter.pause?.();
    const readFrames = () =>
      adapter.getDiagnostics?.()?.frameCount ??
      adapter.getDiagnostics?.()?.frames ??
      adapter.getDebugState?.()?.frameCount ??
      adapter.getDebugState?.()?.frames ??
      0;
    const before = readFrames();
    // Step frame via explicit stepFrame() or runFrame() while paused
    if (typeof adapter.stepFrame === "function") {
      adapter.stepFrame();
    } else {
      adapter.runFrame();
    }
    const after = readFrames();
    assert.ok(
      after === before + 1,
      `${sysId}: stepping 1 frame while paused must advance frame counter from ${before} to ${before + 1}, got ${after}`,
    );
  }
});

test("F3.T1.3: Explicit Step Instruction advances 1 CPU instruction via adapter.step() on instruction-mode VMs (oracle: F3 step-instruction contract)", async () => {
  for (const sysId of ["chip8", "nes", "gb"]) {
    const adapter = await createSystemAdapter(sysId);
    const rom = loadFixtureBytes(POSITIVE_FIXTURES[sysId]);
    await adapter.load(rom);
    assert.equal(typeof adapter.step, "function", `${sysId} adapter must implement step()`);
    const before = adapter.getDebugState?.() ?? adapter.getRegisters?.();
    adapter.step();
    const after = adapter.getDebugState?.() ?? adapter.getRegisters?.();
    assert.ok(after && typeof after === "object", `${sysId} must return debug state after step()`);
    // Either cycle/instruction count or PC must advance
    const moved =
      after.pc !== before?.pc ||
      after.PC !== before?.PC ||
      after.cycles !== before?.cycles ||
      after.instructions !== before?.instructions ||
      JSON.stringify(after) !== JSON.stringify(before);
    assert.ok(moved, `${sysId}: adapter.step() must advance CPU state`);
  }
});

test("F3.T1.4: Instruction-level PC breakpoint halts mid-frame at the exact target PC (oracle: F3 instruction-level breakpoint contract)", async () => {
  const { createBreakpointStore } = await loadContractModule("system/debugger-panel.mjs", ["createBreakpointStore"]);
  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(15));

  const bps = createBreakpointStore();
  const addRes = bps.add(0x0204);
  assert.equal(addRes.ok, true, "Breakpoint store must accept target PC 0x0204");
  assert.equal(bps.has(0x0204), true, "Breakpoint store must report 0x0204 as active");

  let hitPc = null;
  let stepsTaken = 0;
  for (let i = 0; i < 10; i += 1) {
    adapter.step();
    stepsTaken += 1;
    const st = adapter.getDebugState?.() ?? adapter.getRegisters?.();
    const pc = st?.pc ?? st?.PC;
    if (bps.has(pc)) {
      hitPc = pc;
      break;
    }
  }
  assert.equal(hitPc, 0x0204, `Instruction-level stepping must halt at exact breakpoint PC 0x0204, got ${hitPc}`);
  assert.ok(stepsTaken >= 1 && stepsTaken < 10, `Breakpoint must halt mid-frame before exhausting step budget (steps=${stepsTaken})`);

  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  const dbgSrc = stripJsComments(await readExplorerFile("system/debugger-panel.mjs"));
  const combined = sysSrc + "\n" + dbgSrc;
  const hasMidFrameBpStepping =
    /stepWithBreakpoints|runFrameWithBreakpoints|breakpoints\.has|shouldBreak|checkBreakpoint/i.test(combined) &&
    /\.step\s*\(/.test(combined);
  assert.ok(
    hasMidFrameBpStepping,
    "Debugger / system runner must step instructions when breakpoints are active so PC breakpoints halt mid-frame",
  );
});

test("F3.T1.5: Live memory write/poke and keyboard shortcuts (P/F8/F10/F11) + auto-run on load are wired (oracle: F3 poke & shortcut contract)", async () => {
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  const dbgSrc = stripJsComments(await readExplorerFile("system/debugger-panel.mjs"));

  // Keyboard shortcuts: F8, F10, F11
  assert.ok(/F8/.test(sysSrc), "system.mjs must bind F8 for pause/resume toggle");
  assert.ok(/F10/.test(sysSrc), "system.mjs must bind F10 for Step Frame");
  assert.ok(/F11/.test(sysSrc), "system.mjs must bind F11 for Step Instruction");

  // Memory poke UI / handler in debugger-panel.mjs
  assert.ok(
    /writeMemory|pokeMemory|onWriteMemory|onPoke/i.test(dbgSrc),
    "debugger-panel.mjs must expose live memory write/poke support",
  );
});
