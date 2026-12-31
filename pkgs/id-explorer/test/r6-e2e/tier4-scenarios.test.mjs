// Round 6 Opaque-Box E2E — Tier 4 Real-World Application Scenarios (S1–S8)
// 8 end-to-end user-journey scenarios spanning F1–F12

import assert from "node:assert/strict";
import test from "node:test";

import {
  ALL_13_PCM_SYSTEMS,
  FIVE_NEW_VM_REGISTRY_IDS,
  NEW_ROC_GAMES_R6,
  POSITIVE_FIXTURES,
  buildChip8BeepRom,
  buildDosSpeakerRom,
  buildGbPulseRom,
  buildMicroW8TestWasm,
  buildNesPulseRom,
  computePcmRms,
  createFakeAudioContext,
  createFakeDom,
  createSystemAdapter,
  getLaunchpadApps,
  loadContractModule,
  loadFixtureBytes,
  readExplorerFile,
  repoFileExists,
  runPython,
  runPythonInline,
  runRocTest,
  sha256Hex,
  stripJsComments,
} from "./harness.mjs";

test("S1: Live play, built-in controller + Gamepad, mid-frame breakpoint, patch-in-place debug & WebAudio lockstep (oracle: S1 end-to-end VM play+debug journey)", async (t) => {
  const dom = createFakeDom();
  t.after(() => dom.restore());

  const { createControllerPad } = await loadContractModule("system/controller-pad.mjs", ["createControllerPad"]);
  const { createDebuggerController, createDebuggerPanelView, createBreakpointStore } = await loadContractModule(
    "system/debugger-panel.mjs",
    ["createDebuggerController", "createDebuggerPanelView", "createBreakpointStore"],
  );
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "suspended" });
  const vmAudio = createVmAudioController({ AudioContextClass });
  t.after(() => vmAudio.destroy());

  const adapter = await createSystemAdapter("chip8");
  await adapter.load(buildChip8BeepRom(45));
  await vmAudio.unlock();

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
  t.after(() => pad.destroy());

  const dbg = createDebuggerController({ throttleMs: 0 });
  const view = createDebuggerPanelView(dbgMount, dom.document, {});
  dbg.setOpen(true);
  view.update(dbg.getViewModel(adapter, { running: true, systemName: "CHIP-8", stepMode: "instruction" }));

  const stableBtn = dbgMount.querySelector("button");
  const replaceCount0 = dbgMount._replaceChildrenCalls;

  padMount.querySelector("button").dispatchEvent({ type: "pointerdown", pointerId: 1 });
  adapter.runFrame();
  assert.equal(typeof adapter.getAudioPcm, "function", "chip8 missing getAudioPcm()");
  vmAudio.pushPcm(adapter.getAudioPcm());
  assert.equal(records.bufferSources.length, 1);

  // 2. Pause -> suspend audio -> set PC breakpoint -> step to hit -> verify DOM identity
  adapter.pause?.();
  await vmAudio.suspend();
  assert.equal(records.instances[0].state, "suspended");

  const bps = createBreakpointStore();
  bps.add(0x0204);
  let hit = false;
  for (let i = 0; i < 10; i += 1) {
    adapter.step();
    const st = adapter.getDebugState?.() ?? adapter.getRegisters?.();
    if (bps.has(st?.pc ?? st?.PC)) {
      hit = true;
      break;
    }
  }
  assert.ok(hit, "PC breakpoint 0x0204 must halt mid-frame");
  view.update(dbg.getViewModel(adapter, { running: false, systemName: "CHIP-8", stepMode: "instruction" }));
  assert.equal(dbgMount._replaceChildrenCalls, replaceCount0, "Debugger must stay patch-in-place");
  assert.strictEqual(dbgMount.querySelector("button"), stableBtn);

  // 3. Resume -> audio resumes cleanly
  padMount.querySelector("button").dispatchEvent({ type: "pointerup", pointerId: 1 });
  adapter.resume?.();
  await vmAudio.resume();
  assert.equal(records.instances[0].state, "running");
});

test("S2: Vendored retro cartridge end-to-end audio journey across NES, GB, DOS, CHIP-8, and MicroW8 into vm-audio.mjs (oracle: S2 full retro audio pipeline)", async () => {
  const { createVmAudioController } = await loadContractModule("system/vm-audio.mjs", ["createVmAudioController"]);
  const { AudioContextClass, records } = createFakeAudioContext({ sampleRate: 44100, initialState: "running" });
  const vmAudio = createVmAudioController({ AudioContextClass });
  await vmAudio.unlock();

  const lineup = [
    ["nes", buildNesPulseRom()],
    ["gb", buildGbPulseRom(false)],
    ["dos", buildDosSpeakerRom()],
    ["chip8", buildChip8BeepRom(50)],
    ["microw8", buildMicroW8TestWasm("tone")],
  ];

  for (const [sysId, rom] of lineup) {
    const adapter = await createSystemAdapter(sysId);
    await adapter.load(rom);
    assert.equal(typeof adapter.getAudioPcm, "function", `${sysId} missing getAudioPcm()`);
    let peakRms = 0;
    for (let f = 0; f < 3; f += 1) {
      adapter.runFrame();
      const pcm = adapter.getAudioPcm();
      assert.ok(pcm && pcm.samples instanceof Int16Array, `${sysId} must return PCM`);
      peakRms = Math.max(peakRms, computePcmRms(pcm.samples));
      vmAudio.pushPcm(pcm);
    }
    assert.ok(peakRms > 100, `${sysId}: expected audible RMS > 100, got ${peakRms.toFixed(2)}`);
  }

  assert.equal(records.bufferSources.length, lineup.length * 3, "All frames across 5 systems must schedule WebAudio buffers");
  vmAudio.setVolume(0.6);
  vmAudio.setMuted(true);
  assert.equal(vmAudio.getState().muted, true);
  vmAudio.destroy();
});

test("S3: Deterministic replay + save/restore + framebuffer & PCM audio parity across pause/step cycles (oracle: S3 deterministic replay+audio parity)", async () => {
  const { createRecordedAdapter } = await loadContractModule("platforms/vm-replay.mjs", ["createRecordedAdapter"]);
  const base = await createSystemAdapter("nes");
  const recorded = createRecordedAdapter(base, { systemId: "nes" });
  await recorded.load(buildNesPulseRom());

  recorded.runFrame();
  recorded.pause?.();
  if (typeof recorded.stepFrame === "function") recorded.stepFrame();
  else recorded.runFrame();
  recorded.resume?.();

  const snap = recorded.snapshot();
  recorded.runFrame();
  const fbA = sha256Hex(recorded.getFrame().rgba);
  assert.equal(typeof recorded.getAudioPcm, "function", "createRecordedAdapter must forward getAudioPcm()");
  const pcmA = recorded.getAudioPcm();
  assert.ok(pcmA && pcmA.samples instanceof Int16Array);
  const audioA = sha256Hex(new Uint8Array(pcmA.samples.buffer, pcmA.samples.byteOffset, pcmA.samples.byteLength));

  const restoreRes = recorded.restore(snap);
  assert.equal(restoreRes?.ok, true, "restore(snap) must succeed");
  recorded.runFrame();
  const fbB = sha256Hex(recorded.getFrame().rgba);
  const pcmB = recorded.getAudioPcm();
  assert.ok(pcmB && pcmB.samples instanceof Int16Array);
  const audioB = sha256Hex(new Uint8Array(pcmB.samples.buffer, pcmB.samples.byteOffset, pcmB.samples.byteLength));

  assert.equal(fbB, fbA, "Framebuffer SHA-256 must match identically after save/restore");
  assert.equal(audioB, audioA, "PCM audio SHA-256 must match identically after save/restore");
});

test("S4: Global cross-system & all-apps discovery journey across 25 VMs + 383+ Roc apps with pagination and SHA-256 ROM loading (oracle: S4 all-apps discovery)", async () => {
  const vendoredRaw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const vendored = Array.isArray(vendoredRaw) ? vendoredRaw : vendoredRaw.cartridges ?? vendoredRaw.entries ?? [];
  const packagedRaw = JSON.parse(await readExplorerFile("src/packaged.json"));
  const packaged = Array.isArray(packagedRaw) ? packagedRaw : packagedRaw.apps ?? [];

  // Deduplicated vendored cartridges + >= 383 packaged Roc apps
  const dedupKeys = new Set(vendored.map((e) => `${e.systemId}:${e.sha256}`));
  assert.equal(dedupKeys.size, vendored.length, "vendored-cartridges.json must have 0 exact-byte duplicates");
  assert.ok(packaged.length >= 383, `Expected >= 383 packaged Roc apps, got ${packaged.length}`);

  const sysSrc = stripJsComments(await readExplorerFile("system/system.mjs"));
  assert.ok(/\/try\/system\/rom|raw\.githubusercontent\.com/.test(sysSrc), "system.mjs must load vendored cartridges");
  assert.ok(/load\s*more|loadMore|pageSize|visibleLimit|PAGE_SIZE/i.test(sysSrc), "system.mjs must paginate past 60 items");
  assert.ok(/Open in Full Player/i.test(sysSrc), "system.mjs must provide Open in Full Player link for Roc apps");
});

test("S5: Cold-boot Warehouse exploration without duplicates, 5 newer VMs registered, and cabinet audio ducking (oracle: S5 zero-dupe Warehouse)", async () => {
  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);
  const { warehouse, WAREHOUSE_W, WAREHOUSE_H } = await loadContractModule("super/tube.mjs", [
    "warehouse",
    "WAREHOUSE_W",
    "WAREHOUSE_H",
  ]);
  const { CABINET_REGISTRY } = await loadContractModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);

  const whCatalog = catalog(getLaunchpadApps(storeMod));
  assert.ok(!whCatalog.some((x) => x.id === "chip-8"), "chip-8 semantic duplicate must not appear in Warehouse");
  for (const vmId of FIVE_NEW_VM_REGISTRY_IDS) {
    assert.ok(CABINET_REGISTRY.includes(vmId), `CABINET_REGISTRY missing "${vmId}"`);
  }

  const store = new Map();
  const wh = warehouse({
    player: { x: 0, y: 0 },
    catalog: whCatalog,
    local: (k, d) => store.get(k) ?? d,
    save: (k, v) => store.set(k, v),
  });
  const seen = new Map();
  for (let gx = 0; gx < 6; gx += 1) {
    for (let gy = 0; gy < 5; gy += 1) {
      for (const o of wh.objects(gx * WAREHOUSE_W, -gy * WAREHOUSE_H)) {
        if (o.kind !== "cabinet") continue;
        assert.notEqual(o.primary, false, `Found primary:false duplicate cabinet at ${gx},${gy}`);
        const id = o.game?.id;
        const loc = `${gx},${gy}:${o.slot}`;
        if (seen.has(id) && seen.get(id) !== loc) {
          assert.fail(`Duplicate cabinet "${id}" at ${loc} and ${seen.get(id)}`);
        }
        seen.set(id, loc);
      }
    }
  }
  assert.ok(seen.size > 0, "Expected at least one cabinet placed across explored Warehouse stations");

  const cabSrc = stripJsComments(await readExplorerFile("super/cabinet.mjs"));
  assert.ok(/ambience|duck|audioDuck|pauseAmbience|setAmbienceDucked|muteAmbience/i.test(cabSrc));
});

test("S6: New Roc Arcade game lifecycle from roc test -> Launchpad catalog -> Warehouse placement -> /try/system/ visibility (oracle: S6 5-game E2E lifecycle)", async () => {
  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);
  const packagedRaw = JSON.parse(await readExplorerFile("src/packaged.json"));
  const packagedIds = new Set((Array.isArray(packagedRaw) ? packagedRaw : packagedRaw.apps ?? []).map((a) => (typeof a === "string" ? a : a.id)));
  const lpApps = getLaunchpadApps(storeMod);
  const launchpadIds = new Set(lpApps.map((x) => x.id));
  const whIds = new Set(catalog(lpApps).map((x) => x.id));

  for (const appId of NEW_ROC_GAMES_R6) {
    const r = runRocTest(appId);
    assert.equal(r.status, 0, `roc test failed for ${appId}:\n${r.stdout}\n${r.stderr}`);
    assert.ok(packagedIds.has(appId), `packaged.json missing ${appId}`);
    assert.ok(launchpadIds.has(appId), `Launchpad discoverCatalog() missing ${appId}`);
    assert.ok(whIds.has(appId), `Warehouse catalog() missing ${appId}`);
    assert.ok(repoFileExists(`pkgs/id-explorer/store/cabinet-icons/${appId}.svg`), `Missing SVG icon for ${appId}`);
  }
});

test("S7: Resilient vendor sync under simulated GitHub 403/429 rate limits + license check + 0-duplicate vendored-cartridges.json (oracle: S7 resilient vendor pipeline)", async () => {
  const backoffRes = runPythonInline(`
import os, subprocess, sys
from unittest.mock import patch
os.environ.pop("GITHUB_TOKEN", None)
sys.path.insert(0, "pkgs/id/scripts")
import vendor_sync

assert vendor_sync.FORK_CREATE_DELAY_SECONDS >= 2.5
attempts = []
sleeps = []

def flaky(cmd, capture_output=True, text=True, check=False, **kwargs):
    attempts.append(list(cmd))
    if len(attempts) == 1:
        return subprocess.CompletedProcess(
            cmd,
            1,
            "",
            "gh: was submitted too quickly (HTTP 403)\\nRetry-After: 5",
        )
    return subprocess.CompletedProcess(cmd, 0, '{"full_name":"developing-today-vendored/sample"}', "")

with patch.object(vendor_sync.subprocess, "run", side_effect=flaky), patch.object(vendor_sync.time, "sleep", side_effect=lambda s: sleeps.append(s)):
    data = vendor_sync._gh_api_json("repos/x/y/forks", method="POST")
assert data["full_name"] == "developing-today-vendored/sample"
assert any(s >= 5 for s in sleeps)
print("OK")
`);
  assert.equal(backoffRes.status, 0, `Simulated 403/Retry-After failed:\n${backoffRes.stdout}\n${backoffRes.stderr}`);

  const licRes = runPython("pkgs/id/scripts/check_licenses.py", ["--check"]);
  assert.equal(licRes.status, 0, `check_licenses.py --check failed:\n${licRes.stdout}\n${licRes.stderr}`);

  const vsRes = runPython("pkgs/id/scripts/vendor_sync.py", ["--check", "--json"]);
  assert.equal(vsRes.status, 0, `vendor_sync.py --check --json failed:\n${vsRes.stdout}\n${vsRes.stderr}`);

  const raw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const entries = Array.isArray(raw) ? raw : raw.cartridges ?? raw.entries ?? [];
  assert.equal(new Set(entries.map((e) => `${e.systemId}:${e.sha256}`)).size, entries.length, "0 exact-byte duplicates required");
});

test("S8: Full Round 6 cross-catalog integrity audit across Launchpad, Warehouse, Vendored Cartridges, and 5 new Roc games (oracle: S8 global invariants)", async () => {
  const storeMod = await loadContractModule("src/store.mjs", ["discoverCatalog"]);
  const { catalog } = await loadContractModule("super/play.mjs", ["catalog"]);
  const { CABINET_REGISTRY } = await loadContractModule("super/cabinet-registry.mjs", ["CABINET_REGISTRY"]);
  const { defaultRegistry } = await loadContractModule("platforms/system-registry.mjs", ["defaultRegistry"]);

  // 1. Launchpad zero duplicates + 5 new Roc games present
  const lp = getLaunchpadApps(storeMod);
  const lpIds = lp.map((x) => x.id);
  assert.equal(new Set(lpIds).size, lpIds.length, "Launchpad must have 0 duplicate IDs");
  for (const appId of NEW_ROC_GAMES_R6) {
    assert.ok(lpIds.includes(appId), `Launchpad missing new R6 game "${appId}"`);
  }

  // 2. Warehouse zero duplicates, no chip-8, all 5 new VMs in CABINET_REGISTRY
  const wh = catalog(lp);
  assert.equal(new Set(wh.map((x) => x.id)).size, wh.length, "Warehouse catalog must have 0 duplicate IDs");
  assert.ok(!wh.some((x) => x.id === "chip-8"), "chip-8 duplicate must be absent from Warehouse");
  assert.equal(new Set(CABINET_REGISTRY).size, CABINET_REGISTRY.length, "CABINET_REGISTRY must have 0 duplicate IDs");
  for (const vmId of FIVE_NEW_VM_REGISTRY_IDS) {
    assert.ok(CABINET_REGISTRY.includes(vmId), `CABINET_REGISTRY missing "${vmId}"`);
  }

  // 3. Vendored cartridges 0 exact-byte duplicates
  const vendoredRaw = JSON.parse(await readExplorerFile("src/vendored-cartridges.json"));
  const vendored = Array.isArray(vendoredRaw) ? vendoredRaw : vendoredRaw.cartridges ?? vendoredRaw.entries ?? [];
  assert.equal(
    new Set(vendored.map((e) => `${e.systemId}:${e.sha256}`)).size,
    vendored.length,
    "vendored-cartridges.json must have 0 exact-byte (systemId, sha256) duplicates",
  );

  // 4. All 13 PCM systems registered and audible
  for (const sysId of ALL_13_PCM_SYSTEMS) {
    const desc = defaultRegistry.get(sysId);
    assert.ok(desc, `Missing system descriptor for ${sysId}`);
    assert.ok(
      desc.capabilities?.audio && desc.capabilities.audio !== "none",
      `${sysId} must declare audible capabilities.audio (got "${desc.capabilities?.audio}")`,
    );
  }
});
