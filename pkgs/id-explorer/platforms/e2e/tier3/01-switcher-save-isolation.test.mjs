// Tier 3 — Cross-Feature Pairwise Interactions: Console Switcher + Save Isolation.
// Exercises createConsoleSwitcher + createMemorySaveStore across real system pairs,
// verifying Contract #4 save key isolation, state preservation on return, retro homebrew
// pairwise switching, and atomic failure rollback without cross-contamination.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  oracleName,
  repoPath,
  sha256HexBytes,
} from "../helpers/env.mjs";
import {
  assertCompactTypedFrame,
  createSwitcherAdapterFactory,
  loadSystemAdapter,
  loadSystemFixtures,
} from "../helpers/systems.mjs";

async function buildPairwiseSwitcher(systemIds) {
  const root = getRepoRoot();
  const { createSystemRegistry } = await importRepoModule(
    "pkgs/id-explorer/platforms/system-registry.mjs",
  );
  const { createCartridgeCatalog } = await importRepoModule(
    "pkgs/id-explorer/platforms/cartridge-manifest.mjs",
  );
  const { createMemorySaveStore, buildSaveKey } = await importRepoModule(
    "pkgs/id-explorer/platforms/save-envelope.mjs",
  );
  const { createConsoleSwitcher } = await importRepoModule(
    "pkgs/id-explorer/platforms/console-switcher.mjs",
  );

  const descriptors = [];
  const manifestEntries = [];
  const adapterFactories = {};
  const primaries = {};

  for (const sysId of systemIds) {
    const loaded = await loadSystemAdapter(root, sysId);
    const fixtures = loadSystemFixtures(root, sysId);
    const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
    assert.ok(primary, `${sysId}: expected a positive fixture on disk`);

    assert.equal(
      loaded.descriptor.runtimeKind,
      "cartridge-machine",
      `${sysId}: expected runtimeKind === "cartridge-machine"`,
    );
    assert.equal(
      loaded.descriptor.rocAppPlatform,
      false,
      `${sysId}: expected rocAppPlatform === false`,
    );

    descriptors.push(loaded.descriptor);
    adapterFactories[sysId] = await createSwitcherAdapterFactory(root, sysId);
    if (primary.entry) {
      manifestEntries.push(primary.entry);
    }
    primaries[sysId] = {
      descriptor: loaded.descriptor,
      fixture: primary,
      cartridgeId: primary.entry ? primary.entry.cartridgeId : null,
      expectedSaveKey: buildSaveKey(
        loaded.descriptor.systemId,
        loaded.descriptor.profileId,
        primary.sha256,
      ),
    };
  }

  const registry = createSystemRegistry(descriptors);
  const catalog = createCartridgeCatalog(manifestEntries, registry);
  const saveStore = createMemorySaveStore();
  const switcher = createConsoleSwitcher({
    registry,
    catalog,
    adapterFactories,
    saveStore,
  });

  return { switcher, saveStore, primaries, buildSaveKey };
}

function frameDigest(frame) {
  const view = frame?.rgba ?? frame?.pixels ?? frame?.buffer ?? frame?.data ?? frame?.cells;
  assert.ok(ArrayBuffer.isView(view), "expected typed array view on frame");
  return sha256HexBytes(new Uint8Array(view.buffer, view.byteOffset, view.byteLength));
}

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "pairwise switcher + saveStore isolates wasm4 <-> tic80 saves under distinct id:vm:v1 keys and restores on return",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher(["wasm4", "tic80"]);

    const swWasm = switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: primaries.wasm4.cartridgeId,
      romBytes: primaries.wasm4.fixture.bytes,
    });
    assert.equal(swWasm.ok, true, `wasm4 switch failed: ${swWasm.code} ${swWasm.reason}`);
    assert.equal(swWasm.restored, false);

    const wasmAdapter = switcher.getState().adapter;
    wasmAdapter.keyDown("ArrowRight");
    assert.equal(wasmAdapter.runFrame().ok, true);
    assert.equal(wasmAdapter.runFrame().ok, true);
    wasmAdapter.keyUp("ArrowRight");
    const wasmPreSwitchFrames = wasmAdapter.getDiagnostics().frameCount;
    const wasmPreSwitchDigest = frameDigest(wasmAdapter.getFrame());

    const swTic = switcher.switchTo({
      systemId: "tic80",
      cartridgeId: primaries.tic80.cartridgeId,
      romBytes: primaries.tic80.fixture.bytes,
    });
    assert.equal(swTic.ok, true, `tic80 switch failed: ${swTic.code} ${swTic.reason}`);
    assert.equal(swTic.restored, false);
    assert.equal(saveStore.size(), 1);
    assert.deepEqual(saveStore.keys(), [primaries.wasm4.expectedSaveKey]);

    const ticAdapter = switcher.getState().adapter;
    ticAdapter.keyDown("ArrowRight");
    assert.equal(ticAdapter.runFrame().ok, true);
    assert.equal(ticAdapter.runFrame().ok, true);
    ticAdapter.keyUp("ArrowRight");
    const ticPreSwitchFrames = ticAdapter.getDiagnostics().frameCount;

    const swBackWasm = switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: primaries.wasm4.cartridgeId,
      romBytes: primaries.wasm4.fixture.bytes,
    });
    assert.equal(swBackWasm.ok, true);
    assert.equal(swBackWasm.restored, true, "wasm4 save must auto-restore cleanly on return");
    assert.equal(saveStore.size(), 2);
    assert.deepEqual(
      saveStore.keys(),
      [primaries.wasm4.expectedSaveKey, primaries.tic80.expectedSaveKey].sort(),
    );

    const restoredWasm = switcher.getState().adapter;
    assert.equal(restoredWasm.getDiagnostics().frameCount, wasmPreSwitchFrames);
    assert.equal(frameDigest(restoredWasm.getFrame()), wasmPreSwitchDigest);

    const swBackTic = switcher.switchTo({
      systemId: "tic80",
      cartridgeId: primaries.tic80.cartridgeId,
      romBytes: primaries.tic80.fixture.bytes,
    });
    assert.equal(swBackTic.ok, true);
    assert.equal(swBackTic.restored, true, "tic80 save must auto-restore cleanly on return");
    assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, ticPreSwitchFrames);
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "pairwise switcher + saveStore isolates tic80 <-> pico8 framebuffers (240x136 vs 128x128) and saves",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher(["tic80", "pico8"]);

    assert.equal(
      switcher.switchTo({
        systemId: "tic80",
        cartridgeId: primaries.tic80.cartridgeId,
        romBytes: primaries.tic80.fixture.bytes,
      }).ok,
      true,
    );
    const ticAdapter = switcher.getState().adapter;
    assert.equal(ticAdapter.runFrame().ok, true);
    assert.equal(ticAdapter.runFrame().ok, true);
    const ticFrame = ticAdapter.getFrame();
    assertCompactTypedFrame(ticFrame, primaries.tic80.descriptor, "tic80");
    assert.equal(ticFrame.width, 240);
    assert.equal(ticFrame.height, 136);
    const ticDigest = frameDigest(ticFrame);

    assert.equal(
      switcher.switchTo({
        systemId: "pico8",
        cartridgeId: primaries.pico8.cartridgeId,
        romBytes: primaries.pico8.fixture.bytes,
      }).ok,
      true,
    );
    const picoAdapter = switcher.getState().adapter;
    picoAdapter.keyDown("ArrowRight");
    assert.equal(picoAdapter.runFrame().ok, true);
    assert.equal(picoAdapter.runFrame().ok, true);
    picoAdapter.keyUp("ArrowRight");
    const picoFrame = picoAdapter.getFrame();
    assertCompactTypedFrame(picoFrame, primaries.pico8.descriptor, "pico8");
    assert.equal(picoFrame.width, 128);
    assert.equal(picoFrame.height, 128);
    const picoDigest = frameDigest(picoFrame);
    assert.notEqual(picoDigest, ticDigest);

    const backTic = switcher.switchTo({
      systemId: "tic80",
      cartridgeId: primaries.tic80.cartridgeId,
      romBytes: primaries.tic80.fixture.bytes,
    });
    assert.equal(backTic.ok, true);
    assert.equal(backTic.restored, true);
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), ticDigest);
    assert.equal(saveStore.size(), 2);
    assert.ok(saveStore.keys().includes(primaries.tic80.expectedSaveKey));
    assert.ok(saveStore.keys().includes(primaries.pico8.expectedSaveKey));

    const backPico = switcher.switchTo({
      systemId: "pico8",
      cartridgeId: primaries.pico8.cartridgeId,
      romBytes: primaries.pico8.fixture.bytes,
    });
    assert.equal(backPico.ok, true);
    assert.equal(backPico.restored, true);
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), picoDigest);
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "pairwise switcher + saveStore isolates uxn (instruction-stepped stack VM) <-> microw8 (WASM framebuffer VM)",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher(["uxn", "microw8"]);

    assert.equal(primaries.uxn.descriptor.capabilities.stepMode, "instruction");
    assert.equal(primaries.microw8.descriptor.capabilities.stepMode, "frame");

    assert.equal(
      switcher.switchTo({
        systemId: "uxn",
        cartridgeId: primaries.uxn.cartridgeId,
        romBytes: primaries.uxn.fixture.bytes,
      }).ok,
      true,
    );
    const uxnAdapter = switcher.getState().adapter;
    assert.equal(uxnAdapter.step().ok, true);
    assert.equal(uxnAdapter.step().ok, true);
    assert.equal(uxnAdapter.runFrame().ok, true);
    const uxnCycles = uxnAdapter.getDiagnostics().cycles;
    assert.ok(uxnCycles > 0, "uxn must advance instruction cycles");

    assert.equal(
      switcher.switchTo({
        systemId: "microw8",
        cartridgeId: primaries.microw8.cartridgeId,
        romBytes: primaries.microw8.fixture.bytes,
      }).ok,
      true,
    );
    const mw8Adapter = switcher.getState().adapter;
    assert.equal(mw8Adapter.runFrame().ok, true);
    assert.equal(mw8Adapter.runFrame().ok, true);
    assertCompactTypedFrame(mw8Adapter.getFrame(), primaries.microw8.descriptor, "microw8");
    const mw8Frames = mw8Adapter.getDiagnostics().frameCount;

    const backUxn = switcher.switchTo({
      systemId: "uxn",
      cartridgeId: primaries.uxn.cartridgeId,
      romBytes: primaries.uxn.fixture.bytes,
    });
    assert.equal(backUxn.ok, true);
    assert.equal(backUxn.restored, true);
    assert.equal(switcher.getState().adapter.getDiagnostics().cycles, uxnCycles);

    const backMw8 = switcher.switchTo({
      systemId: "microw8",
      cartridgeId: primaries.microw8.cartridgeId,
      romBytes: primaries.microw8.fixture.bytes,
    });
    assert.equal(backMw8.ok, true);
    assert.equal(backMw8.restored, true);
    assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, mw8Frames);
    assert.equal(saveStore.size(), 2);
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "pairwise switcher + saveStore isolates zmachine <-> glulx text-stream IF turn histories and saves",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher(["zmachine", "glulx"]);

    assert.equal(primaries.zmachine.descriptor.capabilities.display, "text-stream");
    assert.equal(primaries.glulx.descriptor.capabilities.display, "text-stream");

    assert.equal(
      switcher.switchTo({
        systemId: "zmachine",
        cartridgeId: primaries.zmachine.cartridgeId,
        romBytes: primaries.zmachine.fixture.bytes,
      }).ok,
      true,
    );
    const zm = switcher.getState().adapter;
    assert.equal(zm.runFrame().ok, true);
    assert.equal(zm.sendText("take").ok, true);
    assert.match(zm.getTextOutput(), /Taken: brass lantern/i);

    assert.equal(
      switcher.switchTo({
        systemId: "glulx",
        cartridgeId: primaries.glulx.cartridgeId,
        romBytes: primaries.glulx.fixture.bytes,
      }).ok,
      true,
    );
    const gl = switcher.getState().adapter;
    assert.equal(gl.runFrame().ok, true);
    assert.equal(gl.sendText("go").ok, true);
    assert.match(gl.getTextOutput(), /Glulx Beacon Observatory/i);
    assert.doesNotMatch(gl.getTextOutput(), /Taken: brass lantern/i);

    const backZm = switcher.switchTo({
      systemId: "zmachine",
      cartridgeId: primaries.zmachine.cartridgeId,
      romBytes: primaries.zmachine.fixture.bytes,
    });
    assert.equal(backZm.ok, true);
    assert.equal(backZm.restored, true);
    const zmRestored = switcher.getState().adapter;
    assert.deepEqual(zmRestored.getInputHistory(), ["take"]);
    assert.equal(zmRestored.sendText("look").ok, true);
    assert.match(zmRestored.getTextOutput(), /holding the brass lantern/i);
    assert.doesNotMatch(zmRestored.getTextOutput(), /Glulx Beacon Observatory/i);

    const backGl = switcher.switchTo({
      systemId: "glulx",
      cartridgeId: primaries.glulx.cartridgeId,
      romBytes: primaries.glulx.fixture.bytes,
    });
    assert.equal(backGl.ok, true);
    assert.equal(backGl.restored, true);
    const glRestored = switcher.getState().adapter;
    assert.deepEqual(glRestored.getInputHistory(), ["go"]);
    assert.equal(saveStore.size(), 2);
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "pairwise switcher + saveStore isolates vircon32 (640x360 rgba8888) <-> zzt (80x25 tile-text world)",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher(["vircon32", "zzt"]);

    assert.equal(
      switcher.switchTo({
        systemId: "vircon32",
        cartridgeId: primaries.vircon32.cartridgeId,
        romBytes: primaries.vircon32.fixture.bytes,
      }).ok,
      true,
    );
    const v32 = switcher.getState().adapter;
    assert.equal(v32.step().ok, true);
    assert.equal(v32.runFrame().ok, true);
    const v32Frame = v32.getFrame();
    assertCompactTypedFrame(v32Frame, primaries.vircon32.descriptor, "vircon32");
    assert.equal(v32Frame.width, 640);
    assert.equal(v32Frame.height, 360);
    const v32Digest = frameDigest(v32Frame);
    const v32Cycles = v32.getDiagnostics().cycles;

    assert.equal(
      switcher.switchTo({
        systemId: "zzt",
        cartridgeId: primaries.zzt.cartridgeId,
        romBytes: primaries.zzt.fixture.bytes,
      }).ok,
      true,
    );
    const zzt = switcher.getState().adapter;
    assert.equal(zzt.runFrame().ok, true);
    zzt.keyDown("ArrowRight");
    assert.equal(zzt.step().ok, true);
    zzt.keyUp("ArrowRight");
    const zztGems = zzt.getWorldState().gems;
    assert.equal(zztGems, 1, "moving east on Beacon Hall collects first gem");

    const backV32 = switcher.switchTo({
      systemId: "vircon32",
      cartridgeId: primaries.vircon32.cartridgeId,
      romBytes: primaries.vircon32.fixture.bytes,
    });
    assert.equal(backV32.ok, true);
    assert.equal(backV32.restored, true);
    assert.equal(switcher.getState().adapter.getDiagnostics().cycles, v32Cycles);
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), v32Digest);

    const backZzt = switcher.switchTo({
      systemId: "zzt",
      cartridgeId: primaries.zzt.cartridgeId,
      romBytes: primaries.zzt.fixture.bytes,
    });
    assert.equal(backZzt.ok, true);
    assert.equal(backZzt.restored, true);
    assert.equal(switcher.getState().adapter.getWorldState().gems, zztGems);
    assert.equal(saveStore.size(), 2);
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "pairwise switcher + saveStore isolates makecode-arcade (30Hz sprite bundle) <-> wasm4 (60Hz WASM console)",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher([
      "makecode-arcade",
      "wasm4",
    ]);

    assert.equal(primaries["makecode-arcade"].descriptor.limits.targetHz, 30);
    assert.equal(primaries.wasm4.descriptor.limits.targetHz, 60);

    assert.equal(
      switcher.switchTo({
        systemId: "makecode-arcade",
        cartridgeId: primaries["makecode-arcade"].cartridgeId,
        romBytes: primaries["makecode-arcade"].fixture.bytes,
      }).ok,
      true,
    );
    const mk = switcher.getState().adapter;
    mk.keyDown("ArrowRight");
    assert.equal(mk.runFrame().ok, true);
    assert.equal(mk.runFrame().ok, true);
    mk.keyUp("ArrowRight");
    const mkFrame = mk.getFrame();
    assertCompactTypedFrame(mkFrame, primaries["makecode-arcade"].descriptor, "makecode-arcade");
    assert.equal(mkFrame.width, 160);
    assert.equal(mkFrame.height, 120);
    const mkDigest = frameDigest(mkFrame);

    assert.equal(
      switcher.switchTo({
        systemId: "wasm4",
        cartridgeId: primaries.wasm4.cartridgeId,
        romBytes: primaries.wasm4.fixture.bytes,
      }).ok,
      true,
    );
    const w4 = switcher.getState().adapter;
    assert.equal(w4.runFrame().ok, true);
    assert.equal(w4.runFrame().ok, true);
    const w4Digest = frameDigest(w4.getFrame());

    const backMk = switcher.switchTo({
      systemId: "makecode-arcade",
      cartridgeId: primaries["makecode-arcade"].cartridgeId,
      romBytes: primaries["makecode-arcade"].fixture.bytes,
    });
    assert.equal(backMk.ok, true);
    assert.equal(backMk.restored, true);
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), mkDigest);

    const backW4 = switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: primaries.wasm4.cartridgeId,
      romBytes: primaries.wasm4.fixture.bytes,
    });
    assert.equal(backW4.ok, true);
    assert.equal(backW4.restored, true);
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), w4Digest);
    assert.equal(saveStore.size(), 2);
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "pairwise switcher + saveStore isolates retro homebrew pair nes <-> gb <-> gba without cross-family bleed",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher(["nes", "gb", "gba"]);

    for (const sysId of ["nes", "gb", "gba"]) {
      const sw = switcher.switchTo({
        systemId: sysId,
        cartridgeId: primaries[sysId].cartridgeId,
        romBytes: primaries[sysId].fixture.bytes,
      });
      assert.equal(sw.ok, true, `${sysId} switch failed: ${sw.code} ${sw.reason}`);
      const adapter = switcher.getState().adapter;
      assert.equal(adapter.runFrame().ok, true);
      assert.equal(adapter.runFrame().ok, true);
      assertCompactTypedFrame(adapter.getFrame(), primaries[sysId].descriptor, sysId);
    }

    const backNes = switcher.switchTo({
      systemId: "nes",
      cartridgeId: primaries.nes.cartridgeId,
      romBytes: primaries.nes.fixture.bytes,
    });
    assert.equal(backNes.ok, true);
    assert.equal(backNes.restored, true, "nes save must auto-restore cleanly after gb/gba switches");
    assert.equal(saveStore.size(), 3);
    for (const sysId of ["nes", "gb", "gba"]) {
      assert.ok(
        saveStore.keys().includes(primaries[sysId].expectedSaveKey),
        `missing isolated save key for ${sysId}`,
      );
    }
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "atomic failure rollback preserves active wasm4 live state, frame digest, and save store when switch to tic80 fails on bad ROM",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher(["wasm4", "tic80"]);

    assert.equal(
      switcher.switchTo({
        systemId: "wasm4",
        cartridgeId: primaries.wasm4.cartridgeId,
        romBytes: primaries.wasm4.fixture.bytes,
      }).ok,
      true,
    );
    const liveAdapter = switcher.getState().adapter;
    liveAdapter.keyDown("ArrowRight");
    assert.equal(liveAdapter.runFrame().ok, true);
    assert.equal(liveAdapter.runFrame().ok, true);
    assert.equal(liveAdapter.runFrame().ok, true);
    liveAdapter.keyUp("ArrowRight");

    const beforeFrames = liveAdapter.getDiagnostics().frameCount;
    const beforeDigest = frameDigest(liveAdapter.getFrame());
    assert.equal(saveStore.size(), 0, "save store must remain empty before any committed switch");

    // Attempt switch to tic80 with real bad ROM bytes (unmatched garbage / bad header).
    const badRomBytes = new Uint8Array([0x00, 0xff, 0xde, 0xad, 0xbe, 0xef]);
    const failed = switcher.switchTo({
      systemId: "tic80",
      cartridgeId: primaries.tic80.cartridgeId,
      romBytes: badRomBytes,
    });
    assert.equal(failed.ok, false, "switching to tic80 with invalid ROM bytes MUST fail closed");

    // Active console MUST remain untouched wasm4 with identical instance, frameCount, framebuffer, and saveStore.
    const afterState = switcher.getState();
    assert.equal(afterState.system.systemId, "wasm4");
    assert.equal(afterState.adapter, liveAdapter);
    assert.equal(afterState.adapter.getDiagnostics().loaded, true);
    assert.equal(afterState.adapter.getDiagnostics().paused, false);
    assert.equal(afterState.adapter.getDiagnostics().frameCount, beforeFrames);
    assert.equal(frameDigest(afterState.adapter.getFrame()), beforeDigest);
    assert.equal(saveStore.size(), 0, "failed switch must not mutate saveStore");

    // Also test non-manifest custom bad bytes against tic80 (exercises validate() failure directly).
    const failedCustom = switcher.switchTo({
      systemId: "tic80",
      romBytes: new Uint8Array(
        readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/wasm4/bad-import.wasm")),
      ),
    });
    assert.equal(failedCustom.ok, false);
    assert.equal(switcher.getState().system.systemId, "wasm4");
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), beforeDigest);
    assert.equal(saveStore.size(), 0);
    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-SWI-ATOMIC",
    "pairwise switcher + saveStore isolates pyxel <-> liko12 <-> lowres-nx saves and preserves cartridge-machine classification",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher([
      "pyxel",
      "liko12",
      "lowres-nx",
    ]);

    const digests = {};
    for (const sysId of ["pyxel", "liko12", "lowres-nx"]) {
      const sw = switcher.switchTo({
        systemId: sysId,
        cartridgeId: primaries[sysId].cartridgeId,
        romBytes: primaries[sysId].fixture.bytes,
      });
      assert.equal(sw.ok, true, `${sysId} switch failed: ${sw.code} ${sw.reason}`);
      assert.equal(sw.restored, false);
      const state = switcher.getState();
      assert.equal(state.system.runtimeKind, "cartridge-machine");
      assert.equal(state.system.rocAppPlatform, false);
      assert.equal(state.adapter.describe().runtimeKind, "cartridge-machine");
      assert.equal(state.adapter.describe().rocAppPlatform, false);

      assert.equal(state.adapter.runFrame().ok, true);
      assert.equal(state.adapter.runFrame().ok, true);
      const frame = state.adapter.getFrame();
      assertCompactTypedFrame(frame, primaries[sysId].descriptor, sysId);
      digests[sysId] = frameDigest(frame);
    }

    assert.equal(switcher.saveActive().ok, true);
    assert.equal(saveStore.size(), 3);
    assert.deepEqual(
      saveStore.keys(),
      [
        primaries.pyxel.expectedSaveKey,
        primaries.liko12.expectedSaveKey,
        primaries["lowres-nx"].expectedSaveKey,
      ].sort(),
    );

    for (const sysId of ["pyxel", "liko12", "lowres-nx"]) {
      const ret = switcher.switchTo({
        systemId: sysId,
        cartridgeId: primaries[sysId].cartridgeId,
        romBytes: primaries[sysId].fixture.bytes,
      });
      assert.equal(ret.ok, true, `${sysId} return switch failed: ${ret.code} ${ret.reason}`);
      assert.equal(ret.restored, true, `${sysId} save must auto-restore cleanly on return`);
      assert.equal(switcher.getState().adapter.describe().runtimeKind, "cartridge-machine");
      assert.equal(switcher.getState().adapter.describe().rocAppPlatform, false);
      assert.equal(frameDigest(switcher.getState().adapter.getFrame()), digests[sysId]);
    }

    assert.equal(switcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-RETRO-HOMEBREW",
    "pairwise switcher + saveStore isolates gb <-> gbc shared-core saves without cross-profile bleed and preserves cartridge-machine classification",
  ),
  async () => {
    const { switcher, saveStore, primaries } = await buildPairwiseSwitcher(["gb", "gbc"]);

    const digests = {};
    for (const sysId of ["gb", "gbc"]) {
      const sw = switcher.switchTo({
        systemId: sysId,
        cartridgeId: primaries[sysId].cartridgeId,
        romBytes: primaries[sysId].fixture.bytes,
      });
      assert.equal(sw.ok, true, `${sysId} switch failed: ${sw.code} ${sw.reason}`);
      assert.equal(sw.restored, false);
      const state = switcher.getState();
      assert.equal(state.system.runtimeKind, "cartridge-machine");
      assert.equal(state.system.rocAppPlatform, false);
      assert.equal(state.adapter.describe().runtimeKind, "cartridge-machine");
      assert.equal(state.adapter.describe().rocAppPlatform, false);

      assert.equal(state.adapter.runFrame().ok, true);
      assert.equal(state.adapter.runFrame().ok, true);
      const frame = state.adapter.getFrame();
      assertCompactTypedFrame(frame, primaries[sysId].descriptor, sysId);
      digests[sysId] = frameDigest(frame);
    }

    assert.equal(switcher.saveActive().ok, true);
    assert.equal(saveStore.size(), 2);
    assert.notEqual(primaries.gb.expectedSaveKey, primaries.gbc.expectedSaveKey);
    assert.deepEqual(
      saveStore.keys(),
      [primaries.gb.expectedSaveKey, primaries.gbc.expectedSaveKey].sort(),
    );

    for (const sysId of ["gb", "gbc"]) {
      const ret = switcher.switchTo({
        systemId: sysId,
        cartridgeId: primaries[sysId].cartridgeId,
        romBytes: primaries[sysId].fixture.bytes,
      });
      assert.equal(ret.ok, true, `${sysId} return switch failed: ${ret.code} ${ret.reason}`);
      assert.equal(ret.restored, true, `${sysId} save must auto-restore cleanly on return`);
      assert.equal(switcher.getState().adapter.describe().runtimeKind, "cartridge-machine");
      assert.equal(switcher.getState().adapter.describe().rocAppPlatform, false);
      assert.equal(frameDigest(switcher.getState().adapter.getFrame()), digests[sysId]);
    }

    assert.equal(switcher.ejectActive().ok, true);
  },
);
