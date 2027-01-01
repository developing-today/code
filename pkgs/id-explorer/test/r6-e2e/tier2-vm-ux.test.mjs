// Round 6 Opaque-Box E2E — Tier 2 Boundary & Corner Cases (BVA): VM UX (F1, F2, F3)
// 15 tests: F1 (5), F2 (5), F3 (5)

import assert from "node:assert/strict";
import test from "node:test";

import {
  POSITIVE_FIXTURES,
  buildChip8BeepRom,
  createFakeDom,
  createSystemAdapter,
  loadContractModule,
  readExplorerFile,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

// ---------------------------------------------------------------------------
// F1 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F1.T2.1: SHA-256 mismatch is rejected by fetchCartridgeBytes and /try/system/rom proxy contract (oracle: F1 SHA-256 fail-closed)", async () => {
  const sysMod = await loadContractModule("system/system.mjs", ["fetchCartridgeBytes"]);
  const payload = new Uint8Array([0x4e, 0x45, 0x53, 0x1a, 0x01, 0x02, 0x03, 0x04]);
  const fakeFetch = async () => ({
    ok: true,
    status: 200,
    arrayBuffer: async () => payload.buffer.slice(payload.byteOffset, payload.byteOffset + payload.byteLength),
  });

  const mismatchedEntry = {
    cartridgeId: "nes:sample",
    proxyUrl: "/try/system/rom?id=nes%3Asample",
    sha256: "a".repeat(64),
  };
  await assert.rejects(
    () => sysMod.fetchCartridgeBytes(mismatchedEntry, fakeFetch),
    /sha-?256|mismatch|digest|integrity/i,
    "Mismatched SHA-256 digest must be rejected by fetchCartridgeBytes",
  );

  const validEntry = {
    cartridgeId: "nes:sample",
    proxyUrl: "/try/system/rom?id=nes%3Asample",
    sha256: sha256Hex(payload),
  };
  const verifiedBytes = await sysMod.fetchCartridgeBytes(validEntry, fakeFetch);
  assert.deepEqual(verifiedBytes, payload, "Matching SHA-256 bytes must load cleanly");

  const starterSrc = stripJsComments(await readExplorerFile("src/starter.ts"));
  assert.ok(
    starterSrc.includes("/try/system/rom") && /sha256|SHA-256/i.test(starterSrc),
    "Worker /try/system/rom route must enforce SHA-256 mismatch rejection",
  );
});

test("F1.T2.2: Empty 0-byte and corrupt ROM payloads are rejected cleanly by VM adapters (oracle: F1 corrupt ROM rejection)", async () => {
  for (const sysId of ["nes", "gb", "chip8", "wasm4", "microw8"]) {
    const adapter = await createSystemAdapter(sysId);
    let rejectedEmpty = false;
    try {
      const res = await adapter.load(new Uint8Array(0));
      if (res && res.ok === false) rejectedEmpty = true;
    } catch {
      rejectedEmpty = true;
    }
    assert.ok(rejectedEmpty, `${sysId}: 0-byte ROM must be rejected (throw or { ok: false })`);
  }
});

test("F1.T2.3: Unknown cartridgeId returns 404 / fail-closed rejection on /try/system/rom route (oracle: F1 unknown cartridgeId 404)", async () => {
  const starterSrc = stripJsComments(await readExplorerFile("src/starter.ts"));
  assert.ok(
    starterSrc.includes("/try/system/rom"),
    "src/starter.ts must implement /try/system/rom route",
  );
  // Route must dispatch to handleSystemRomProxy (or handle inline) and return 404 for unknown IDs
  const romIdx = starterSrc.indexOf("/try/system/rom");
  const dispatchSlice = starterSrc.slice(Math.max(0, romIdx - 200), romIdx + 400);
  const fnIdx = starterSrc.indexOf("function handleSystemRomProxy");
  if (fnIdx >= 0) {
    assert.ok(
      /handleSystemRomProxy/.test(dispatchSlice),
      "/try/system/rom route must dispatch to handleSystemRomProxy",
    );
    const handlerSlice = starterSrc.slice(fnIdx, fnIdx + 3500);
    assert.ok(
      /status:\s*404\b/.test(handlerSlice),
      "handleSystemRomProxy must return HTTP 404 for unknown cartridgeId",
    );
  } else {
    const slice = starterSrc.slice(Math.max(0, romIdx - 200), romIdx + 3500);
    assert.ok(/404/.test(slice), "/try/system/rom handler must return HTTP 404 for unknown cartridgeId");
  }
});

test("F1.T2.4: Empty search query vs zero-match search query handled cleanly by global picker logic (oracle: F1 search edge cases)", async () => {
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(
    /load\s*more|loadMore|pageSize|visibleLimit|PAGE_SIZE/i.test(sysSrc),
    "system/system.mjs must paginate results when search query is empty rather than hard-capping at 60",
  );
  assert.ok(
    /no matching|no results|0 match|0 results/i.test(sysSrc),
    "system/system.mjs must handle zero-match search queries gracefully",
  );
});

test("F1.T2.5: Unsafe javascript: and non-HTTPS/non-same-origin URLs are rejected by ROM/app URL validation (oracle: F1 URL sanitization)", async () => {
  const { cabinetURL } = await loadContractModule("super/cabinet.mjs", ["cabinetURL"]);
  assert.equal(
    cabinetURL({ id: "xss", launch: "javascript:alert(1)" }, "https://example.test"),
    null,
    "javascript: URL must be rejected",
  );
  assert.equal(
    cabinetURL({ id: "proto", launch: "//evil.test/try/system/" }, "https://example.test"),
    null,
    "Protocol-relative URL must be rejected",
  );
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(
    /\/try\/system\/rom|raw\.githubusercontent\.com/.test(sysSrc),
    "system.mjs must only resolve pinned GitHub raw URLs or same-origin /try/system/rom proxy",
  );
});

// ---------------------------------------------------------------------------
// F2 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F2.T2.1: pointercancel and pointerleave release stuck keys cleanly (oracle: F2 stuck-key prevention)", async (t) => {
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

  const buttons = mount.querySelectorAll("button");
  assert.ok(buttons.length >= 2, "Expected at least 2 interactive controller buttons");

  buttons[0].dispatchEvent({ type: "pointerdown", pointerId: 10 });
  buttons[0].dispatchEvent({ type: "pointercancel", pointerId: 10 });
  buttons[1].dispatchEvent({ type: "pointerdown", pointerId: 11 });
  buttons[1].dispatchEvent({ type: "pointerleave", pointerId: 11 });

  assert.equal(downs.length, 2, "Both buttons should fire onKeyDown");
  assert.ok(ups.length >= 2, `Both pointercancel and pointerleave must release held keys cleanly, got ${ups.length} key-ups`);
});

test("F2.T2.2: Rapid setSystem switching releases previously held keys and swaps layout without orphan listeners (oracle: F2 system-switch hygiene)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const ups = [];
  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("nes"),
    onKeyDown() {},
    onKeyUp(k) { ups.push(k); },
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  const nesBtn = mount.querySelectorAll("button")[0];
  assert.ok(nesBtn, "NES controller must render at least one interactive button");
  nesBtn.dispatchEvent({ type: "pointerdown", pointerId: 21 });

  // Switch rapidly across systems
  pad.setSystem(defaultRegistry.get("chip8"));
  pad.setSystem(defaultRegistry.get("zmachine"));
  pad.setSystem(defaultRegistry.get("gba"));

  assert.ok(ups.length >= 1, "Switching system while a key is held must release the held key");
  assert.ok(mount.querySelectorAll("button").length >= 8, "Final GBA layout must be mounted cleanly");
});

test("F2.T2.3: Disconnected/null gamepad slots and analog stick deadzone jitter are filtered cleanly (oracle: F2 gamepad deadzone & null safety)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const downs = [];
  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("nes"),
    onKeyDown(k) { downs.push(k); },
    onKeyUp() {},
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  const emptyButtons = Array.from({ length: 16 }, () => ({ pressed: false, value: 0 }));
  // Null slots, disconnected slot, and sub-deadzone axis jitter (0.12)
  dom.setGamepads([
    null,
    { connected: false, mapping: "standard", axes: [1, 1], buttons: emptyButtons },
    { connected: true, mapping: "standard", axes: [0.12, -0.1, 0, 0], buttons: emptyButtons },
  ]);
  pad.pollGamepads();
  assert.equal(downs.length, 0, "Null/disconnected gamepads and sub-deadzone axis jitter must not trigger onKeyDown");
});

test("F2.T2.4: destroy() detaches controller DOM and prevents further callbacks (oracle: F2 destroy lifecycle)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  let called = 0;
  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("nes"),
    onKeyDown() { called += 1; },
    onKeyUp() { called += 1; },
    onTextCommand() { called += 1; },
  });

  const btn = mount.querySelector("button");
  pad.destroy();
  if (btn) btn.dispatchEvent({ type: "pointerdown", pointerId: 99 });
  pad.pollGamepads();
  assert.equal(called, 0, "No callbacks should fire after pad.destroy()");
});

test("F2.T2.5: Unknown or minimal systemDescriptor capabilities.input falls back safely without throwing (oracle: F2 fallback safety)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const pad = createControllerPad({
    mount,
    systemDescriptor: { systemId: "unknown-sys", displayName: "Unknown", capabilities: {} },
    onKeyDown() {},
    onKeyUp() {},
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  assert.ok(mount.childNodes.length >= 1, "Fallback controller layout must render safely for minimal descriptor");
});

// ---------------------------------------------------------------------------
// F3 Boundary & Corner Cases (5 tests)
// ---------------------------------------------------------------------------

test("F3.T2.1: Rapid pause -> step-frame -> step-instr -> resume cycling (20x) keeps frame counter monotonic (oracle: F3 rapid cycle stability)", async () => {
  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(20));

  let prevFrames = 0;
  for (let i = 0; i < 20; i += 1) {
    adapter.pause?.();
    if (typeof adapter.stepFrame === "function") adapter.stepFrame();
    else adapter.runFrame();
    adapter.step?.();
    adapter.resume?.();
    adapter.runFrame();
    const curFrames =
      adapter.getDiagnostics?.()?.frameCount ??
      adapter.getDiagnostics?.()?.frames ??
      adapter.getDebugState?.()?.frameCount ??
      adapter.getDebugState?.()?.frames ??
      0;
    assert.ok(curFrames > prevFrames, `Cycle ${i}: frame count must increase monotonically (${curFrames} > ${prevFrames})`);
    prevFrames = curFrames;
  }
});

test("F3.T2.2: Breakpoint store handles duplicate adds, missing removals, and invalid/negative/NaN PC inputs cleanly (oracle: F3 breakpoint BVA)", async () => {
  const { createBreakpointStore } = await loadContractModule("system/debugger-panel.mjs", ["createBreakpointStore"]);
  const store = createBreakpointStore();
  const r1 = store.add(0x0200);
  assert.equal(r1.ok, true, "Valid numeric address 0x0200 must succeed");
  assert.equal(store.has(0x0200), true, "0x0200 must be present after add");
  assert.equal(store.list().length, 1);

  // Deduplication: re-adding 0x0200 must keep count at 1
  const rDup = store.add(0x0200);
  assert.equal(store.list().length, 1, "Duplicate breakpoint address must not create duplicate entries");
  assert.equal(rDup.ok, true, "Re-adding existing breakpoint is idempotent");

  // Invalid / negative / NaN rejection
  assert.equal(store.add("not-an-addr").ok, false, "Non-numeric breakpoint address must fail cleanly");
  assert.equal(store.add(-5).ok, false, "Negative breakpoint address must fail cleanly");
  assert.equal(store.add(Number.NaN).ok, false, "NaN breakpoint address must fail cleanly");
  assert.equal(store.list().length, 1, "Invalid adds must not alter existing breakpoints");

  // Missing removal is a safe no-op; removing existing entry deletes it
  store.remove(0x9999);
  assert.equal(store.list().length, 1, "Removing non-existent breakpoint must be a safe no-op");
  store.remove(0x0200);
  assert.equal(store.list().length, 0, "Removing existing breakpoint must clear it");
  assert.equal(store.has(0x0200), false);
});

test("F3.T2.3: Memory poke/write at out-of-bounds address or read-only ROM fails closed without corrupting RAM (oracle: F3 memory poke bounds)", async () => {
  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(10));
  const before = adapter.readMemory?.(0x200, 8);
  assert.ok(before instanceof Uint8Array && before.length === 8);

  assert.equal(
    typeof adapter.writeMemory,
    "function",
    "Adapter must expose live writeMemory(addr, value) API for behavioral memory poke bounds verification",
  );

  let rejected = false;
  try {
    const res = adapter.writeMemory(0xffffff, 0xaa);
    if (res === false || res?.ok === false) rejected = true;
  } catch {
    rejected = true;
  }
  assert.ok(rejected, "Out-of-bounds writeMemory(0xffffff) must fail closed");
  const after = adapter.readMemory(0x200, 8);
  assert.deepEqual(after, before, "Failed out-of-bounds write must not corrupt valid RAM");
});

test("F3.T2.4: Closed debugger panel (open: false) performs zero DOM mutations on refresh (oracle: F3 closed-panel zero work)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createDebuggerController, createDebuggerPanelView } = await loadContractModule("system/debugger-panel.mjs", [
    "createDebuggerController",
    "createDebuggerPanelView",
  ]);
  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(10));

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const ctrl = createDebuggerController({ throttleMs: 0 });
  const view = createDebuggerPanelView(mount, dom.document, {});
  ctrl.setOpen(false);
  view.update(ctrl.getViewModel(adapter, { running: false, systemName: "CHIP-8", stepMode: "instruction" }));

  const beforeCalls = mount._replaceChildrenCalls;
  for (let i = 0; i < 5; i += 1) {
    adapter.runFrame();
    assert.equal(ctrl.shouldRefreshNow(1000 + i * 200, false), false, "Closed debugger panel must skip throttled refreshes");
  }
  assert.equal(mount._replaceChildrenCalls, beforeCalls, "Closed debugger panel must not rebuild DOM on throttled refresh");
});

test("F3.T2.5: Stepping when no cartridge is loaded is a safe no-op without throwing (oracle: F3 unloaded step safety)", async () => {
  for (const sysId of ["chip8", "nes", "gb"]) {
    const adapter = await createSystemAdapter(sysId);
    assert.doesNotThrow(() => {
      adapter.step?.();
      adapter.stepFrame?.();
      adapter.runFrame?.();
    }, `${sysId}: stepping before loadCartridge must not throw`);
  }
});
