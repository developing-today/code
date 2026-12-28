// Tier 1 — Area 5: Fantasy Consoles & Interpreters (13 Systems, Happy Path).
// Covers Feature Inventory #1, #13–#23 (#31691, #31695–#31700, #31703, #31705–#31708).

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  oracleName,
  repoPath,
} from "../helpers/env.mjs";
import {
  assertCompactTypedFrame,
  FANTASY_13_SYSTEMS,
  loadAndCheckSystemNotice,
  loadSystemAdapter,
  loadSystemFixtures,
  resolveFirstRepoFile,
  SYSTEM_SPECS,
} from "../helpers/systems.mjs";

for (const systemId of FANTASY_13_SYSTEMS) {
  const spec = SYSTEM_SPECS[systemId];
  test(
    oracleName(
      "ORA-ADAPT-FANTASY",
      `${spec.issue} ${systemId} adapter executes positive fixture through full Contract #3 lifecycle, TOML & license notice`,
    ),
    async () => {
      const root = getRepoRoot();
      const { validateDiagnostics } = await importRepoModule(
        "pkgs/id-explorer/platforms/adapter-contract.mjs",
      );
      const { validateSaveEnvelope } = await importRepoModule(
        "pkgs/id-explorer/platforms/save-envelope.mjs",
      );

      // 1. Verify TOML declaration and commercial-safe notice JSON.
      const toml = resolveFirstRepoFile(root, spec.tomlPaths);
      assert.ok(
        toml,
        `Missing cartridge-machine TOML for '${systemId}' (${spec.issue}); checked: ${spec.tomlPaths.join(", ")}`,
      );
      const { notice } = loadAndCheckSystemNotice(root, systemId);
      assert.ok(
        spec.allowedSpdx.some((allowed) => String(notice.spdx).includes(allowed)),
        `${systemId} notice SPDX '${notice.spdx}' expected one of [${spec.allowedSpdx.join(", ")}]`,
      );

      // 2. Load public adapter and verify Contract #3 descriptor alignment.
      const { adapter, descriptor } = await loadSystemAdapter(root, systemId);
      assert.equal(descriptor.systemId, systemId);
      assert.equal(descriptor.capabilities.display, spec.display);
      assert.equal(descriptor.capabilities.stepMode, spec.stepMode);

      // 3. Load positive fixture via SHA-256 manifest match and validate.
      const fixtures = loadSystemFixtures(root, systemId);
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
      assert.ok(primary, `${systemId}: no positive fixture bytes found`);

      const val = adapter.validate(primary.bytes);
      assert.equal(val.ok, true, `${systemId}: validate(${primary.file}) failed: ${val?.code} ${val?.reason}`);
      assert.equal(val.digest, primary.sha256, `${systemId}: validate() digest must match fixture SHA-256`);

      // 4. Load cartridge, run bounded execution, inject deterministic input.
      const cartId = primary.entry?.cartridgeId || `${systemId}/fixture`;
      const loadRes = adapter.load(primary.bytes, { cartId });
      assert.equal(loadRes.ok, true, `${systemId}: load() failed: ${loadRes?.code} ${loadRes?.reason}`);

      const run1 = adapter.runFrame();
      assert.equal(run1.ok, true, `${systemId}: first runFrame() failed: ${run1?.error || run1?.code}`);

      if (spec.sampleText) {
        const textRes = adapter.sendText(spec.sampleText);
        assert.equal(
          textRes.ok,
          true,
          `${systemId}: sendText('${spec.sampleText}') failed: ${textRes?.reason || textRes?.code}`,
        );
      }
      if (spec.sampleKey) {
        adapter.keyDown(spec.sampleKey);
        const run2 = adapter.runFrame();
        assert.equal(run2.ok, true, `${systemId}: runFrame() with input failed`);
        adapter.keyUp(spec.sampleKey);
      }

      if (spec.stepMode === "instruction") {
        const stepRes = adapter.step();
        assert.equal(stepRes.ok, true, `${systemId}: instruction step() failed`);
      }

      // 5. Assert compact typed getFrame() (no base64/JSON per pixel).
      const frame = adapter.getFrame();
      assertCompactTypedFrame(frame, descriptor, `${systemId}/${primary.file}`);

      // 6. Pause -> resume -> snapshot -> restore -> resetSameRom -> diagnostics -> eject.
      adapter.pause();
      assert.equal(adapter.getDiagnostics().paused, true, `${systemId}: paused must be true after pause()`);
      adapter.resume();
      assert.equal(adapter.getDiagnostics().paused, false, `${systemId}: paused must be false after resume()`);

      if (descriptor.capabilities.save) {
        const snap = adapter.snapshot();
        assert.equal(snap.ok, true, `${systemId}: snapshot() failed: ${snap?.reason || snap?.code}`);
        const envCheck = validateSaveEnvelope(snap.envelope, {
          systemId: descriptor.systemId,
          profileId: descriptor.profileId,
          sha256: primary.sha256,
        });
        assert.equal(
          envCheck.ok,
          true,
          `${systemId}: snapshot envelope failed Contract #4 validation: ${envCheck.code} ${envCheck.reason}`,
        );
        const restoreRes = adapter.restore(snap.envelope);
        assert.equal(restoreRes.ok, true, `${systemId}: restore() failed: ${restoreRes?.reason || restoreRes?.code}`);
      }

      if (descriptor.capabilities.resetSameRom) {
        const resetRes = adapter.resetSameRom();
        assert.equal(resetRes.ok, true, `${systemId}: resetSameRom() failed`);
        const afterReset = adapter.runFrame();
        assert.equal(afterReset.ok, true, `${systemId}: runFrame() after resetSameRom() failed`);
      }

      const diag = adapter.getDiagnostics();
      const diagCheck = validateDiagnostics(diag);
      assert.equal(diagCheck.ok, true, `${systemId}: getDiagnostics() invalid: ${diagCheck.errors?.join("; ")}`);
      assert.equal(diag.loaded, true);

      adapter.eject();
      assert.equal(adapter.getDiagnostics().loaded, false, `${systemId}: loaded must be false after eject()`);
    },
  );
}

test(
  oracleName(
    "ORA-ADAPT-CONTRACT3",
    "all 13 fantasy-console adapters export standard Contract #3 createAdapter factory",
  ),
  async () => {
    const root = getRepoRoot();
    const missingModules = [];
    const missingStandardExport = [];

    for (const systemId of FANTASY_13_SYSTEMS) {
      try {
        const loaded = await loadSystemAdapter(root, systemId);
        if (!loaded.hasStandardCreateAdapter) {
          missingStandardExport.push(`${systemId} (exports ${loaded.factoryName}, missing createAdapter)`);
        }
      } catch (err) {
        missingModules.push(`${systemId}: ${err instanceof Error ? err.message : String(err)}`);
      }
    }

    assert.deepEqual(
      [...missingModules, ...missingStandardExport],
      [],
      `Fantasy-console Contract #3 createAdapter export gaps:\n${[...missingModules, ...missingStandardExport].join("\n")}`,
    );
  },
);

test(
  oracleName(
    "ORA-ADAPT-FANTASY",
    "secondary positive container formats execute cleanly (wasm4 counter-save, microw8 .uw8, zmachine .z5, glulx .gblorb)",
  ),
  async () => {
    const root = getRepoRoot();
    const cases = [
      ["wasm4", "counter-save.wasm"],
      ["microw8", "beacon.uw8"],
      ["zmachine", "beacon.z5"],
      ["glulx", "beacon.gblorb"],
    ];

    for (const [systemId, fileName] of cases) {
      const { adapter, descriptor } = await loadSystemAdapter(root, systemId);
      const bytes = new Uint8Array(
        readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures", systemId, fileName)),
      );
      const val = adapter.validate(bytes);
      assert.equal(val.ok, true, `${systemId}/${fileName}: validate failed: ${val?.code} ${val?.reason}`);
      const loaded = adapter.load(bytes, { cartId: `${systemId}/${path.parse(fileName).name}` });
      assert.equal(loaded.ok, true, `${systemId}/${fileName}: load failed: ${loaded?.code} ${loaded?.reason}`);
      const ran = adapter.runFrame();
      assert.equal(ran.ok, true, `${systemId}/${fileName}: runFrame failed`);
      assertCompactTypedFrame(adapter.getFrame(), descriptor, `${systemId}/${fileName}`);
      adapter.eject();
    }
  },
);
