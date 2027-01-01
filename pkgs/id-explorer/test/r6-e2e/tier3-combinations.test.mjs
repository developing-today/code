// Round 6 Opaque-Box E2E — Tier 3 Cross-Feature Pairwise Combinatorial Matrix (P1–P16)
// 16 pairwise tests covering F1–F12 interactions

import assert from "node:assert/strict";
import test from "node:test";

import {
  CORE_WASM_REL_BY_CORE,
  FIVE_NEW_VM_REGISTRY_IDS,
  NEW_ROC_GAMES_R6,
  POSITIVE_FIXTURES,
  RETRO_PCM_ZIG_CORES,
  buildChip8BeepRom,
  buildDosSpeakerRom,
  buildGbPulseRom,
  buildNesPulseRom,
  computePcmRms,
  createFakeAudioContext,
  createFakeDom,
  createSystemAdapter,
  getLaunchpadApps,
  inspectWasmBinary,
  loadContractModule,
  loadFixtureBytes,
  readExplorerFile,
  repoFileExists,
  runPython,
  runRocTest,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

test("P1 (F1 x F2): Loading a vendored cartridge switches adaptive controller layout and drives live adapter input (oracle: F1xF2 controller-adapter binding)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const adapter = await createSystemAdapter("chip8");
  await adapter.load(loadFixtureBytes(POSITIVE_FIXTURES.chip8));

  const held = new Set();
  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);

  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("chip8"),
    onKeyDown(k) {
      held.add(k);
      adapter.setInput({ keys: [...held] });
    },
    onKeyUp(k) {
      held.delete(k);
      adapter.setInput({ keys: [...held] });
    },
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  const buttons = mount.querySelectorAll("button");
  assert.ok(buttons.length >= 16, "CHIP-8 adaptive controller must render 16 hex buttons");
  buttons[0].dispatchEvent({ type: "pointerdown", pointerId: 1 });
  assert.equal(held.size, 1, "Controller pointerdown must feed active key into adapter");
  assert.doesNotThrow(() => adapter.runFrame());
  buttons[0].dispatchEvent({ type: "pointerup", pointerId: 1 });
  assert.equal(held.size, 0, "Controller pointerup must release key cleanly");
});

test("P2 (F1 x F3): Packaged Roc app runner in /try/system/ integrates pause, step-tick, and debugger inspection (oracle: F1xF3 Roc runner debugger)", async () => {
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(
    /\/try\/player\/apps\/|WebWasmApp|rocApp|roc-app/i.test(sysSrc),
    "system.mjs must integrate packaged Roc app runner",
  );
  assert.ok(
    /Open in Full Player/i.test(sysSrc),
    "system.mjs must expose 'Open in Full Player →' link for packaged Roc apps",
  );
  assert.ok(
    /debugger/i.test(sysSrc) && /F10/.test(sysSrc),
    "system.mjs must wire debugger and step shortcuts alongside the Roc app runner",
  );
});

test("P3 (F2 x F3): Controller input -> Pause -> Step Frame / Step Instr updates debugger in-place without DOM teardown (oracle: F2xF3 live debug continuity)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { createDebuggerController, createDebuggerPanelView } = await loadContractModule("system/debugger-panel.mjs", [
    "createDebuggerController",
    "createDebuggerPanelView",
  ]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(20));

  const padMount = dom.document.createElement("div");
  const dbgMount = dom.document.createElement("div");
  dom.document.body.appendChild(padMount);
  dom.document.body.appendChild(dbgMount);

  const held = new Set();
  const pad = createControllerPad({
    mount: padMount,
    systemDescriptor: defaultRegistry.get("chip8"),
    onKeyDown(k) { held.add(k); adapter.setInput({ keys: [...held] }); },
    onKeyUp(k) { held.delete(k); adapter.setInput({ keys: [...held] }); },
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  const dbg = createDebuggerController({ throttleMs: 0 });
  const view = createDebuggerPanelView(dbgMount, dom.document, {});
  dbg.setOpen(true);
  view.update(dbg.getViewModel(adapter, { running: false, systemName: "CHIP-8", stepMode: "instruction" }));

  const btnRef = dbgMount.querySelector("button");
  const replacesBefore = dbgMount._replaceChildrenCalls;

  padMount.querySelector("button").dispatchEvent({ type: "pointerdown", pointerId: 3 });
  adapter.pause?.();
  if (typeof adapter.stepFrame === "function") adapter.stepFrame();
  else adapter.runFrame();
  adapter.step?.();
  view.update(dbg.getViewModel(adapter, { running: false, systemName: "CHIP-8", stepMode: "instruction" }));

  assert.equal(dbgMount._replaceChildrenCalls, replacesBefore, "Debugger must patch in-place without replaceChildren()");
  assert.strictEqual(dbgMount.querySelector("button"), btnRef, "Debugger DOM button identity must survive step cycle");
});

test("P4 (F2 x F3): Active PC breakpoint hit mid-frame halts gameplay and controller releases keys cleanly (oracle: F2xF3 breakpoint halt)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { createBreakpointStore } = await loadContractModule("system/debugger-panel.mjs", ["createBreakpointStore"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(15));
  const bps = createBreakpointStore();
  bps.add(0x0204);

  const mount = dom.document.createElement("div");
  dom.document.body.appendChild(mount);
  const pad = createControllerPad({
    mount,
    systemDescriptor: defaultRegistry.get("chip8"),
    onKeyDown() {},
    onKeyUp() {},
    onTextCommand() {},
  });
  t.after(() => pad?.destroy?.());

  let hitPc = null;
  for (let i = 0; i < 10; i += 1) {
    adapter.step();
    const st = adapter.getDebugState?.() ?? adapter.getRegisters?.();
    const pc = st?.pc ?? st?.PC;
    if (bps.has(pc)) {
      hitPc = pc;
      break;
    }
  }
  assert.equal(hitPc, 0x0204, "Instruction-level stepping must hit PC breakpoint 0x0204 mid-frame");
  pad.setPressedKeys(new Set());
});

test("P5 (F3 x F7): Pause / Breakpoint / Reset / Eject suspends vm-audio.mjs and Run resumes it (oracle: F3xF7 audio-debugger lockstep)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "suspended" });
  const vmAudio = createVmAudioController({ AudioContextClass });

  await vmAudio.unlock();
  assert.equal(records.instances[0].state, "running");

  await vmAudio.suspend();
  assert.equal(records.instances[0].state, "suspended", "Pause/Breakpoint must suspend AudioContext");

  await vmAudio.resume();
  assert.equal(records.instances[0].state, "running", "Resume/Run must resume AudioContext");

  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(sysSrc.includes("vmAudio") && /suspend\s*\(/.test(sysSrc), "system.mjs must suspend vmAudio on pause/breakpoint/eject");
  vmAudio.destroy();
});

test("P6 (F4 x F5): Every retro Zig core satisfies both zero-import Audio ABI v1 and deterministic PCM generation (oracle: F4xF5 all-9-core parity)", async () => {
  for (const core of RETRO_PCM_ZIG_CORES) {
    const info = inspectWasmBinary(loadFixtureBytes(CORE_WASM_REL_BY_CORE[core]));
    assert.ok(info.ok, `${core}: WASM binary invalid: ${info.errors.join("; ")}`);
    assert.equal(info.imports.length, 0, `${core}: must have 0 imports`);
    assert.ok(info.exports.includes(`${core}_get_audio_ptr`), `${core}: missing get_audio_ptr`);
    assert.ok(info.exports.includes(`${core}_get_audio_len`), `${core}: missing get_audio_len`);
    assert.ok(info.exports.includes(`${core}_get_audio_sample_rate`), `${core}: missing get_audio_sample_rate`);

    const adapter = await createSystemAdapter(core);
    const rom =
      core === "nes"
        ? buildNesPulseRom()
        : core === "gb"
          ? buildGbPulseRom(false)
          : core === "dos"
            ? buildDosSpeakerRom()
            : core === "chip8"
              ? buildChip8BeepRom(40)
              : loadFixtureBytes(POSITIVE_FIXTURES[core]);
    await adapter.load(rom);
    adapter.runFrame();
    assert.equal(typeof adapter.getAudioPcm, "function", `${core}: missing getAudioPcm()`);
    const pcm = adapter.getAudioPcm();
    assert.ok(pcm && pcm.samples instanceof Int16Array && pcm.samples.length === 735 * 2, `${core}: invalid PCM frame`);
  }
});

test("P7 (F4 x F6): Save-state -> restore-state across PCM cores preserves getAudioPcm() SHA-256 identically (oracle: F4xF6 save/restore PCM hash)", async () => {
  for (const sysId of ["nes", "gb", "dos", "chip8"]) {
    const adapter = await createSystemAdapter(sysId);
    const rom =
      sysId === "nes"
        ? buildNesPulseRom()
        : sysId === "gb"
          ? buildGbPulseRom(false)
          : sysId === "dos"
            ? buildDosSpeakerRom()
            : buildChip8BeepRom(50);
    await adapter.load(rom);
    adapter.runFrame();
    const snap = adapter.snapshot();
    adapter.runFrame();
    assert.equal(typeof adapter.getAudioPcm, "function", `${sysId}: missing getAudioPcm()`);
    const p1 = adapter.getAudioPcm();
    assert.ok(p1 && p1.samples instanceof Int16Array);
    const h1 = sha256Hex(new Uint8Array(p1.samples.buffer, p1.samples.byteOffset, p1.samples.byteLength));

    adapter.restore(snap);
    adapter.runFrame();
    const p2 = adapter.getAudioPcm();
    assert.ok(p2 && p2.samples instanceof Int16Array);
    const h2 = sha256Hex(new Uint8Array(p2.samples.buffer, p2.samples.byteOffset, p2.samples.byteLength));
    assert.equal(h2, h1, `${sysId}: restored PCM SHA-256 mismatch`);
  }
});

test("P8 (F5 x F6 x F7): Live retro core PCM feeds vmAudio.pushPcm() -> valid 44.1 kHz stereo AudioBuffers with non-zero float samples and zero underruns (oracle: F5xF6xF7 end-to-end PCM pipe)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
  const vmAudio = createVmAudioController({ AudioContextClass });
  await vmAudio.unlock();

  const nes = await createSystemAdapter("nes");
  await nes.load(buildNesPulseRom());
  assert.equal(typeof nes.getAudioPcm, "function", "nes missing getAudioPcm()");

  let nonZeroFloat = false;
  for (let i = 0; i < 4; i += 1) {
    nes.runFrame();
    const pcm = nes.getAudioPcm();
    assert.ok(pcm && pcm.samples instanceof Int16Array);
    vmAudio.pushPcm(pcm);
  }
  assert.equal(records.bufferSources.length, 4, "4 frames must schedule 4 AudioBufferSourceNodes");
  for (const buf of records.buffers) {
    assert.equal(buf.sampleRate, 44100);
    assert.equal(buf.numberOfChannels, 2);
    const ch0 = buf.getChannelData(0);
    for (let j = 0; j < ch0.length; j += 1) {
      if (Math.abs(ch0[j]) > 0.001) nonZeroFloat = true;
    }
  }
  assert.ok(nonZeroFloat, "Scheduled WebAudio buffers must contain non-zero float samples from NES APU");
  const underruns = vmAudio.getState().audioUnderruns ?? vmAudio.getState().underruns ?? 0;
  assert.equal(underruns, 0, "Steady 60Hz pushPcm must report 0 underruns");
  vmAudio.destroy();
});

test("P9 (F3 x F6 x F7): Stepping while paused yields deterministic PCM without leaving WebAudio running continuously (oracle: F3xF6xF7 paused step audio)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
  const vmAudio = createVmAudioController({ AudioContextClass });
  await vmAudio.unlock();
  await vmAudio.suspend();
  assert.equal(records.instances[0].state, "suspended");

  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(40));
  adapter.pause?.();
  if (typeof adapter.stepFrame === "function") adapter.stepFrame();
  else adapter.runFrame();
  assert.equal(typeof adapter.getAudioPcm, "function", "chip8 missing getAudioPcm()");
  const pcm = adapter.getAudioPcm();
  assert.ok(pcm && computePcmRms(pcm.samples) > 0, "Stepped frame while paused must still produce deterministic PCM");
  assert.equal(records.instances[0].state, "suspended", "WebAudio must remain suspended while paused");
  vmAudio.destroy();
});

test("P10 (F7 x F8): Opening a Warehouse cabinet for a non-duplicate game ducks Super ambience and restores on close (oracle: F7xF8 Warehouse ambience ducking)", async () => {
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);
  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const whCatalog = catalog(getLaunchpadApps(storeMod));
  assert.equal(new Set(whCatalog.map((x) => x.id)).size, whCatalog.length, "Warehouse catalog must have 0 duplicate IDs");

  const cabSrc = stripJsComments(await readExplorerFile("super/cabinet.mjs"));
  assert.ok(
    /ambience|duck|audioDuck|pauseAmbience|setAmbienceDucked|muteAmbience/i.test(cabSrc),
    "super/cabinet.mjs must duck/restore Super ambience around cabinet modal lifecycle",
  );
});

test("P11 (F1 x F10): Deduplicated vendored-cartridges.json entries all resolve valid commit-pinned URLs and pass global search (oracle: F1xF10 dedup-to-loader)", async () => {
  const raw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const entries = Array.isArray(raw) ? raw : raw.cartridges ?? raw.entries ?? [];
  const seen = new Set();
  for (const e of entries) {
    const k = `${e.systemId}:${e.sha256}`;
    assert.ok(!seen.has(k), `Duplicate (systemId, sha256) in vendored-cartridges.json: ${k}`);
    seen.add(k);
    const url = e.mirrored ? e.vendorUrl : e.upstreamUrl;
    assert.match(url, /\/blob\/[0-9a-f]{40}\//, `Entry ${e.cartridgeId} missing 40-hex commit-pinned URL`);
  }
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(/\/try\/system\/rom|raw\.githubusercontent\.com/.test(sysSrc), "system.mjs must load commit-pinned vendored cartridges");
});

test("P12 (F9 x F10): Hardened vendor_sync.py preserves vendor_lock.json zero-loss invariants and passes check_licenses.py (oracle: F9xF10 vendor pipeline integrity)", () => {
  const lic = runPython("pkgs/id/scripts/check_licenses.py", ["--check"]);
  assert.equal(lic.status, 0, `check_licenses.py --check failed:\n${lic.stdout}\n${lic.stderr}`);

  const vs = runPython("pkgs/id/scripts/vendor_sync.py", ["--check", "--json"]);
  assert.equal(vs.status, 0, `vendor_sync.py --check --json failed:\n${vs.stdout}\n${vs.stderr}`);
});

test("P13 (F1 x F10): /try/system/rom?id=<cartridgeId> proxy contract verifies SHA-256 for deduplicated cartridges (oracle: F1xF10 proxy SHA-256 enforcement)", async () => {
  const starterSrc = stripJsComments(await readExplorerFile("src/starter.ts"));
  assert.ok(starterSrc.includes("/try/system/rom"), "src/starter.ts must serve /try/system/rom");
  assert.ok(/sha256|SHA-256/i.test(starterSrc), "src/starter.ts must verify SHA-256 on proxied ROM bytes");

  const raw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const entries = Array.isArray(raw) ? raw : raw.cartridges ?? raw.entries ?? [];
  const seen = new Set(entries.map((e) => `${e.systemId}:${e.sha256}`));
  assert.equal(seen.size, entries.length, "vendored-cartridges.json must be deduplicated before serving via /try/system/rom");
});

test("P14 (F1 x F11 x F12): All 5 new M5 Roc games appear in packaged.json and are discoverable in /try/system/ global app picker (oracle: F1xF11xF12 Roc-in-VM discovery)", async () => {
  const packaged = JSON.parse(await readExplorerFile("src/packaged.json"));
  const list = Array.isArray(packaged) ? packaged : packaged.apps ?? [];
  const ids = new Set(list.map((a) => (typeof a === "string" ? a : a.id)));
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(ids.has(appId), `src/packaged.json missing new Roc game "${appId}"`);
  }
  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(/catalog\.json|packaged/i.test(sysSrc), "system/system.mjs must expose packaged Roc apps in global picker");
});

test("P15 (F8 x F11 x F12): All 5 new M5 Roc games appear once in Warehouse with append-only CABINET_REGISTRY entries and SVG icons (oracle: F8xF11xF12 Warehouse registration)", async () => {
  const { CABINET_REGISTRY } = await loadContractModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);
  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);

  const whCatalog = catalog(getLaunchpadApps(storeMod));
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(CABINET_REGISTRY.includes(appId), `CABINET_REGISTRY missing "${appId}"`);
    const matches = whCatalog.filter((x) => x.id === appId);
    assert.equal(matches.length, 1, `Warehouse catalog must contain "${appId}" exactly once, got ${matches.length}`);
    assert.ok(repoFileExists(`pkgs/id-explorer/store/cabinet-icons/${appId}.svg`), `Missing SVG icon for "${appId}"`);
  }
  for (const vmId of FIVE_NEW_VM_REGISTRY_IDS) {
    assert.ok(CABINET_REGISTRY.includes(vmId), `CABINET_REGISTRY missing newer VM "${vmId}"`);
  }
});

test("P16 (F11 x F12): All 5 new Roc games pass roc test and all catalog/registry/metadata/icon consistency checks together (oracle: F11xF12 full check gate)", () => {
  for (const appId of NEW_ROC_GAMES_R6) {
    const r = runRocTest(appId);
    assert.equal(r.status, 0, `roc test failed for ${appId}:\n${r.stdout}\n${r.stderr}`);
  }
  for (const [script, args] of [
    ["pkgs/id/scripts/app_roster.py", ["--check"]],
    ["pkgs/id/scripts/sync_cabinet_registry.py", ["--check"]],
    ["pkgs/id-explorer/catalog.py", ["--check"]],
  ]) {
    const res = runPython(script, args);
    assert.equal(res.status, 0, `${script} ${args.join(" ")} failed:\n${res.stdout}\n${res.stderr}`);
  }
});
