// Tier 4 — Real-World End-User & Graduation Pipeline Scenarios S08–S12:
// S08: Multi-console user session with save isolation (fantasy + retro homebrew)
// S09: Interactive fiction (Z-machine v3/v5, Glulx .ulx/.gblorb) & ZZT tile-world multi-turn session
// S10: Complete #31724 performance & observability pipeline (bench -> schema -> regression -> diag panel)
// S11: Complete release gate pipeline (declarations, licenses/notices, CHIP-8 verify, cabinet, roster, #21467)
// S12: Full 20-system cold-start, bounded execution & snapshot graduation sweep.

import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  createRealChip8WasmHost,
  resolveOrBuildChip8WebWasm,
} from "../helpers/chip8-host.mjs";
import {
  getRepoRoot,
  importRepoModule,
  oracleName,
  repoPath,
  runCli,
  sha256HexBytes,
} from "../helpers/env.mjs";
import {
  ALL_20_SYSTEMS,
  assertCompactTypedFrame,
  CHIP8_FAMILY_SYSTEMS,
  createSwitcherAdapterFactory,
  loadSystemAdapter,
  loadSystemFixtures,
} from "../helpers/systems.mjs";

const CHIP8_PINNED_DIGEST =
  "sha256:33d3d223e2dadbdc22b1e832c0ce63144260d53ba9e7b476ebb504cb9c2552ea";
const WASM4_PINNED_DIGEST =
  "sha256:1b816589281620675853a6723fdc8de9b3598a218cdd2b5f28fc7a65241ee8e5";

function frameDigest(frame) {
  const view = frame?.rgba ?? frame?.pixels ?? frame?.buffer ?? frame?.data ?? frame?.cells;
  assert.ok(ArrayBuffer.isView(view), "expected compact typed frame view");
  return sha256HexBytes(new Uint8Array(view.buffer, view.byteOffset, view.byteLength));
}

test(
  oracleName(
    "ORA-E2E-PIPELINE",
    "S08 multi-console user session preserves isolated saves across wasm4 -> tic80 -> pico8 -> wasm4 and retro homebrew (nes/gb/gba)",
  ),
  async () => {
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

    // Phase 1: Full M1/M4 merged session (wasm4 -> tic80 -> pico8 -> wasm4).
    const fantasyIds = ["wasm4", "tic80", "pico8"];
    const fDescriptors = [];
    const fManifests = [];
    const fFactories = {};
    const fData = {};

    for (const sysId of fantasyIds) {
      const loaded = await loadSystemAdapter(root, sysId);
      const fixtures = loadSystemFixtures(root, sysId);
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
      assert.ok(primary, `${sysId}: missing positive fixture`);
      fDescriptors.push(loaded.descriptor);
      fFactories[sysId] = await createSwitcherAdapterFactory(root, sysId);
      if (primary.entry) fManifests.push(primary.entry);
      fData[sysId] = {
        descriptor: loaded.descriptor,
        primary,
        cartridgeId: primary.entry ? primary.entry.cartridgeId : null,
        saveKey: buildSaveKey(loaded.descriptor.systemId, loaded.descriptor.profileId, primary.sha256),
      };
    }

    const saveStore = createMemorySaveStore();
    const switcher = createConsoleSwitcher({
      registry: createSystemRegistry(fDescriptors),
      catalog: createCartridgeCatalog(fManifests, createSystemRegistry(fDescriptors)),
      adapterFactories: fFactories,
      saveStore,
    });

    assert.equal(
      switcher.switchTo({
        systemId: "wasm4",
        cartridgeId: fData.wasm4.cartridgeId,
        romBytes: fData.wasm4.primary.bytes,
      }).ok,
      true,
    );
    switcher.getState().adapter.keyDown("ArrowRight");
    assert.equal(switcher.getState().adapter.runFrame().ok, true);
    assert.equal(switcher.getState().adapter.runFrame().ok, true);
    switcher.getState().adapter.keyUp("ArrowRight");
    const wasm4SavedDigest = frameDigest(switcher.getState().adapter.getFrame());
    const wasm4SavedFrames = switcher.getState().adapter.getDiagnostics().frameCount;

    assert.equal(
      switcher.switchTo({
        systemId: "tic80",
        cartridgeId: fData.tic80.cartridgeId,
        romBytes: fData.tic80.primary.bytes,
      }).ok,
      true,
    );
    switcher.getState().adapter.keyDown("ArrowRight");
    assert.equal(switcher.getState().adapter.runFrame().ok, true);
    assert.equal(switcher.getState().adapter.runFrame().ok, true);
    switcher.getState().adapter.keyUp("ArrowRight");
    const tic80SavedDigest = frameDigest(switcher.getState().adapter.getFrame());

    assert.equal(
      switcher.switchTo({
        systemId: "pico8",
        cartridgeId: fData.pico8.cartridgeId,
        romBytes: fData.pico8.primary.bytes,
      }).ok,
      true,
    );
    assert.equal(switcher.getState().adapter.runFrame().ok, true);
    assert.equal(switcher.getState().adapter.runFrame().ok, true);
    const pico8SavedDigest = frameDigest(switcher.getState().adapter.getFrame());

    const returnWasm4 = switcher.switchTo({
      systemId: "wasm4",
      cartridgeId: fData.wasm4.cartridgeId,
      romBytes: fData.wasm4.primary.bytes,
    });
    assert.equal(returnWasm4.ok, true);
    assert.equal(returnWasm4.restored, true, "wasm4 save must restore cleanly after tic80 + pico8");
    assert.equal(switcher.getState().adapter.getDiagnostics().frameCount, wasm4SavedFrames);
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), wasm4SavedDigest);
    assert.equal(saveStore.size(), 3);
    assert.ok(saveStore.keys().includes(fData.tic80.saveKey));
    assert.ok(saveStore.keys().includes(fData.pico8.saveKey));

    // Confirm tic80 & pico8 saves remain intact & restorable.
    assert.equal(
      switcher.switchTo({
        systemId: "tic80",
        cartridgeId: fData.tic80.cartridgeId,
        romBytes: fData.tic80.primary.bytes,
      }).restored,
      true,
    );
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), tic80SavedDigest);
    assert.equal(
      switcher.switchTo({
        systemId: "pico8",
        cartridgeId: fData.pico8.cartridgeId,
        romBytes: fData.pico8.primary.bytes,
      }).restored,
      true,
    );
    assert.equal(frameDigest(switcher.getState().adapter.getFrame()), pico8SavedDigest);
    assert.equal(switcher.ejectActive().ok, true);

    // Phase 2: Extend session across retro homebrew (nes, gb, gba) sharing the same saveStore.
    const retroIds = ["nes", "gb", "gba"];
    const rDescriptors = [...fDescriptors];
    const rManifests = [...fManifests];
    const rFactories = { ...fFactories };
    const rData = { ...fData };

    for (const sysId of retroIds) {
      const loaded = await loadSystemAdapter(root, sysId);
      const fixtures = loadSystemFixtures(root, sysId);
      const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
      assert.ok(primary, `${sysId}: missing positive retro fixture`);
      rDescriptors.push(loaded.descriptor);
      rFactories[sysId] = await createSwitcherAdapterFactory(root, sysId);
      if (primary.entry) rManifests.push(primary.entry);
      rData[sysId] = {
        descriptor: loaded.descriptor,
        primary,
        cartridgeId: primary.entry ? primary.entry.cartridgeId : null,
        saveKey: buildSaveKey(loaded.descriptor.systemId, loaded.descriptor.profileId, primary.sha256),
      };
    }

    const fullRegistry = createSystemRegistry(rDescriptors);
    const fullSwitcher = createConsoleSwitcher({
      registry: fullRegistry,
      catalog: createCartridgeCatalog(rManifests, fullRegistry),
      adapterFactories: rFactories,
      saveStore,
    });

    for (const sysId of retroIds) {
      const sw = fullSwitcher.switchTo({
        systemId: sysId,
        cartridgeId: rData[sysId].cartridgeId,
        romBytes: rData[sysId].primary.bytes,
      });
      assert.equal(sw.ok, true, `${sysId} switch failed: ${sw.code} ${sw.reason}`);
      assert.equal(fullSwitcher.getState().adapter.runFrame().ok, true);
      assertCompactTypedFrame(fullSwitcher.getState().adapter.getFrame(), rData[sysId].descriptor, sysId);
    }

    const backToWasm4 = fullSwitcher.switchTo({
      systemId: "wasm4",
      cartridgeId: rData.wasm4.cartridgeId,
      romBytes: rData.wasm4.primary.bytes,
    });
    assert.equal(backToWasm4.ok, true);
    assert.equal(backToWasm4.restored, true);
    assert.equal(saveStore.size(), 6, "all 6 consoles must maintain isolated saves with zero cross-family bleed");
    assert.equal(fullSwitcher.ejectActive().ok, true);
  },
);

test(
  oracleName(
    "ORA-E2E-PIPELINE",
    "S09 interactive fiction (zmachine .z3/.z5, glulx .ulx/.gblorb) and ZZT tile-world multi-turn session with snapshot/restore and resetSameRom",
  ),
  async () => {
    const root = getRepoRoot();

    // 1. Z-machine beacon.z3 and beacon.z5 multi-turn interactive fiction sessions.
    for (const [verLabel, fileName, cartId] of [
      ["v3", "beacon.z3", "zmachine/beacon-z3"],
      ["v5", "beacon.z5", "zmachine/beacon-z5"],
    ]) {
      const { adapter, descriptor } = await loadSystemAdapter(root, "zmachine");
      const bytes = new Uint8Array(
        readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/zmachine", fileName)),
      );
      assert.equal(adapter.load(bytes, { cartId }).ok, true);
      assert.equal(adapter.runFrame().ok, true);
      assert.match(adapter.getTextOutput(), new RegExp(`Beacon Station \\(${verLabel}\\)`));
      assertCompactTypedFrame(adapter.getFrame(), descriptor, `zmachine/${fileName}`);

      assert.equal(adapter.sendText("go").ok, true);
      assert.match(adapter.getTextOutput(), /too dark/i);

      const snap = adapter.snapshot();
      assert.equal(snap.ok, true);

      assert.equal(adapter.sendText("take").ok, true);
      assert.match(adapter.getTextOutput(), /Taken: brass lantern/i);
      assert.equal(adapter.sendText("look").ok, true);
      assert.match(adapter.getTextOutput(), /holding the brass lantern/i);
      assert.equal(adapter.sendText("go").ok, true);
      assert.match(adapter.getTextOutput(), /light the beacon/i);

      // Restore rewinds cleanly prior to taking the lantern.
      assert.equal(adapter.restore(snap.envelope).ok, true);
      assert.deepEqual(adapter.getInputHistory(), ["go"]);
      assert.equal(adapter.sendText("go").ok, true);
      assert.equal(adapter.getTextOutput().split("too dark").length - 1, 2);

      // resetSameRom returns to clean initial state.
      assert.equal(adapter.resetSameRom().ok, true);
      assert.deepEqual(adapter.getInputHistory(), []);
      assert.equal(adapter.runFrame().ok, true);
      assert.match(adapter.getTextOutput(), new RegExp(`Beacon Station \\(${verLabel}\\)`));
      adapter.eject();
    }

    // 2. Glulx beacon.ulx and beacon.gblorb multi-turn sessions with default-deny Glk probing.
    for (const [fileName, cartId] of [
      ["beacon.ulx", "glulx/beacon-ulx"],
      ["beacon.gblorb", "glulx/beacon-gblorb"],
    ]) {
      const { adapter, descriptor } = await loadSystemAdapter(root, "glulx");
      const bytes = new Uint8Array(
        readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/glulx", fileName)),
      );
      assert.equal(adapter.load(bytes, { cartId }).ok, true);
      assert.equal(adapter.runFrame().ok, true);
      assert.match(adapter.getTextOutput(), /Glulx Beacon Observatory/);
      assertCompactTypedFrame(adapter.getFrame(), descriptor, `glulx/${fileName}`);

      assert.equal(adapter.sendText("probe").ok, true);
      assert.ok(adapter.getGlkDenials().total >= 2, "Glulx must default-deny file/sound Glk selectors");
      assert.equal(adapter.sendText("go").ok, true);
      assert.match(adapter.getTextOutput(), /Too dark/i);

      const snap = adapter.snapshot();
      assert.equal(snap.ok, true);

      assert.equal(adapter.sendText("take").ok, true);
      assert.match(adapter.getTextOutput(), /Taken: lantern/i);
      assert.equal(adapter.sendText("go").ok, true);
      assert.match(adapter.getTextOutput(), /sweep the beacon/i);

      assert.equal(adapter.restore(snap.envelope).ok, true);
      assert.equal(adapter.sendText("go").ok, true);
      assert.equal(adapter.getTextOutput().split("Too dark").length - 1, 2);

      assert.equal(adapter.resetSameRom().ok, true);
      assert.equal(adapter.runFrame().ok, true);
      assert.match(adapter.getTextOutput(), /Glulx Beacon Observatory/);
      adapter.eject();
    }

    // 3. ZZT beacon_hall.zzt multi-turn tile-world session (640x400 RGBA + 80x25 text).
    const { adapter: zzt, descriptor: zztDesc } = await loadSystemAdapter(root, "zzt");
    const zztBytes = new Uint8Array(
      readFileSync(repoPath("pkgs/id-explorer/platforms/fixtures/zzt/beacon_hall.zzt")),
    );
    assert.equal(zzt.load(zztBytes, { cartId: "zzt/beacon-hall" }).ok, true);
    assert.equal(zzt.runFrame().ok, true);
    assertCompactTypedFrame(zzt.getFrame(), zztDesc, "zzt/beacon_hall.zzt");

    const screen = zzt.getTextScreen();
    assert.equal(screen.width, 80);
    assert.equal(screen.height, 25);
    assert.equal(screen.lines.length, 25);
    assert.match(screen.lines.join("\n"), /Entry Hall/);

    const zztSnap = zzt.snapshot();
    assert.equal(zztSnap.ok, true);

    for (let i = 0; i < 4; i += 1) {
      zzt.keyDown("ArrowRight");
      assert.equal(zzt.step().ok, true);
      zzt.keyUp("ArrowRight");
    }
    assert.equal(zzt.getWorldState().gems, 1);
    assert.ok(zzt.getWorldState().score >= 35);

    assert.equal(zzt.restore(zztSnap.envelope).ok, true);
    assert.equal(zzt.getWorldState().gems, 0);
    assert.equal(zzt.getWorldState().score, 0);

    assert.equal(zzt.resetSameRom().ok, true);
    assert.equal(zzt.getWorldState().flags.length, 0);
    zzt.eject();
  },
);

test(
  oracleName(
    "ORA-PERF-31724",
    "S10 complete #31724 performance & observability pipeline: bench -> schema -> check_regression.py -> diagnostics-panel.mjs",
  ),
  async () => {
    const {
      FORBIDDEN_TELEMETRY_KEYS,
      buildDiagnosticSnapshot,
      renderDiagnosticsText,
      renderDiagnosticsHtml,
    } = await importRepoModule("pkgs/id-explorer/platforms/diagnostics-panel.mjs");
    const schema = JSON.parse(
      readFileSync(repoPath("pkgs/id/benchmarks/vm/vm-result-v1.schema.json"), "utf8"),
    );

    const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-s10-perf-pipeline-"));
    try {
      const outPath = path.join(tmpDir, "vm-bench-s10.json");
      const benchRes = runCli(process.execPath, [
        repoPath("pkgs/id/benchmarks/vm/run_vm_bench.mjs"),
        "--workload",
        "all",
        "--frames",
        "120",
        "--reps",
        "3",
        "--out",
        outPath,
      ]);
      assert.equal(benchRes.status, 0, `run_vm_bench.mjs failed: ${benchRes.stderr}`);
      assert.equal(existsSync(outPath), true, "benchmark output file must be written");

      const suite = JSON.parse(readFileSync(outPath, "utf8"));
      assert.equal(suite.schema, "id.vm-bench-suite/v1");
      assert.equal(suite.results.length, 2);

      // Verify exact 3 physicalPending targets.
      assert.deepEqual(
        suite.physicalPending.map((p) => p.targetId),
        ["android-webview-midrange", "android-webview-lowend", "desktop-arm64"],
      );
      for (const pend of suite.physicalPending) {
        assert.equal(pend.status, "physical-pending");
        assert.equal(pend.measured, null);
      }

      // Verify pinned SHA-256 digests, schema conformance, 60Hz budget pass, and local remotePhases honesty.
      const byId = new Map(suite.results.map((r) => [r.workload.id, r]));
      assert.equal(byId.get("chip8-micro-js").workload.actualFinalDigest, CHIP8_PINNED_DIGEST);
      assert.equal(byId.get("wasm4-micro-wasm").workload.actualFinalDigest, WASM4_PINNED_DIGEST);

      for (const r of suite.results) {
        for (const reqKey of schema.required) {
          assert.ok(reqKey in r, `missing required schema key '${reqKey}'`);
        }
        for (const key of Object.keys(r)) {
          assert.ok(key in schema.properties, `unexpected schema key '${key}'`);
        }
        assert.equal(r.workload.ticksSkipped, 0);
        assert.equal(r.budget.budgetClass, "60hz");
        assert.equal(r.budget.passed, true);
        assert.equal(r.remotePhases.state, "unknown");
        assert.equal(r.remotePhases.wallEqualsCpuClaimed, false);
        assert.equal(r.privacy.sanitized, true);
      }

      // Run check_regression.py against baselines.json & alerting-thresholds.json.
      const regRes = runCli("python3", [
        "-I",
        repoPath("pkgs/id/benchmarks/vm/check_regression.py"),
        "--results",
        outPath,
        "--baseline",
        repoPath("pkgs/id/benchmarks/vm/baselines.json"),
        "--thresholds",
        repoPath("pkgs/id/benchmarks/vm/alerting-thresholds.json"),
        "--strict-budgets",
      ]);
      assert.equal(
        regRes.status,
        0,
        `check_regression.py failed (exit ${regRes.status}):\nstdout: ${regRes.stdout}\nstderr: ${regRes.stderr}`,
      );

      // Feed emitted telemetry into diagnostics-panel.mjs and verify privacy + honesty.
      for (const r of suite.results) {
        const snap = buildDiagnosticSnapshot({
          buildId: suite.metadata?.gitSha ?? "local",
          runtimeId: r.target.tier,
          runtimeVersion: suite.metadata?.nodeVersion ?? process.version,
          systemId: r.workload.systemId,
          profileId: r.workload.profileId,
          guestHash: r.workload.fixtureHash,
          budgetClass: r.budget.budgetClass,
          targetFrameMs: r.budget.targetFrameMs,
          frameMs: r.timings.warmFrameP95Ms,
          guestMs: r.timings.guestMs,
          abiMs: r.timings.abiMs,
          renderMs: r.timings.renderMs,
          coldLaunchMs: r.timings.coldLaunchMs,
          saveMs: r.timings.snapshotMs,
          inputLatencyMs: r.timings.inputToVisibleMs,
          remotePhases: r.remotePhases,
        });
        assert.equal(snap.privacy.sanitized, true);
        assert.equal(snap.privacy.strippedCount, 0);
        assert.equal(snap.remotePhases.state, "unknown");

        const text = renderDiagnosticsText(snap);
        const html = renderDiagnosticsHtml(snap);
        assert.match(text, /Remote State: unknown/);
        assert.match(html, /role="region"/);
        for (const forbidden of FORBIDDEN_TELEMETRY_KEYS) {
          if (forbidden === "__proto__" || forbidden === "constructor" || forbidden === "prototype") continue;
          assert.equal(text.includes(forbidden), false, `forbidden key '${forbidden}' in text`);
          assert.equal(html.includes(forbidden), false, `forbidden key '${forbidden}' in HTML`);
        }
      }
    } finally {
      rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

test(
  oracleName(
    "ORA-E2E-PIPELINE",
    "S11 complete release gate pipeline: check_declarations, check_licenses + THIRD_PARTY_NOTICES.md, import_chip8_archive, sync_cabinet_registry, app_roster, #21467 shortfall",
  ),
  () => {
    const failures = [];

    // Gate 1: check_declarations.py
    const decl = runCli("python3", [
      "-I",
      repoPath("pkgs/id/platforms/fantasy-console/check_declarations.py"),
    ]);
    if (decl.status !== 0 || !/^CHECK_OK\b/.test(decl.stdout)) {
      failures.push(`check_declarations.py (exit=${decl.status}): ${decl.stderr || decl.stdout}`);
    }

    // Gate 2: check_licenses.py --check --output <unified THIRD_PARTY_NOTICES.md>
    const unifiedCandidates = [
      repoPath("pkgs/id-explorer/platforms/notices/THIRD_PARTY_NOTICES.md"),
      repoPath("THIRD_PARTY_NOTICES.md"),
    ];
    const unifiedPath = unifiedCandidates.find((p) => existsSync(p));
    if (!unifiedPath) {
      failures.push(
        `check_licenses.py --output: unified THIRD_PARTY_NOTICES.md missing (M7 release gate pending); checked ${unifiedCandidates.join(", ")}`,
      );
    } else {
      const lic = runCli("python3", [
        "-I",
        repoPath("pkgs/id/scripts/check_licenses.py"),
        "--check",
        "--notices-dir",
        repoPath("pkgs/id-explorer/platforms/notices"),
        "--output",
        unifiedPath,
      ]);
      if (lic.status !== 0) {
        failures.push(`check_licenses.py --check --output (exit=${lic.status}): ${lic.stderr || lic.stdout}`);
      }
    }

    // Gate 3: import_chip8_archive.py --verify
    const chip8Verify = runCli("python3", [
      "-I",
      repoPath("pkgs/id/apps/chip8/scripts/import_chip8_archive.py"),
      "--verify",
    ]);
    if (chip8Verify.status !== 0) {
      failures.push(`import_chip8_archive.py --verify (exit=${chip8Verify.status}): ${chip8Verify.stderr || chip8Verify.stdout}`);
    }

    // Gate 4: sync_cabinet_registry.py --check
    const cab = runCli("python3", [
      "-I",
      repoPath("pkgs/id/scripts/sync_cabinet_registry.py"),
      "--check",
    ]);
    if (cab.status !== 0) {
      failures.push(`sync_cabinet_registry.py --check (exit=${cab.status}): ${cab.stderr || cab.stdout}`);
    }

    // Gate 5: app_roster.py --check
    const roster = runCli("python3", [
      "-I",
      repoPath("pkgs/id/scripts/app_roster.py"),
      "--check",
    ]);
    if (roster.status !== 0) {
      failures.push(`app_roster.py --check (exit=${roster.status}): ${roster.stderr || roster.stdout}`);
    }

    // Gate 6: #21467 platform_conformance_shortfall.py unit tests
    const conf = runCli("python3", [
      "-B",
      "-m",
      "unittest",
      "discover",
      "-s",
      repoPath("scripts/tests"),
      "-p",
      "test_platform_conformance_shortfall.py",
    ]);
    if (conf.status !== 0) {
      failures.push(`#21467 platform_conformance_shortfall tests (exit=${conf.status}): ${conf.stderr || conf.stdout}`);
    }

    assert.deepEqual(
      failures,
      [],
      `Release gate pipeline failed (${failures.length}/6 gates):\n${failures.join("\n")}`,
    );
  },
);

test(
  oracleName(
    "ORA-E2E-PIPELINE",
    "S12 full 20-system graduation sweep: defaultRegistry, adapter cold-start, pinned fixture execution, diagnostics, and snapshot/restore",
  ),
  async () => {
    const root = getRepoRoot();
    const { defaultRegistry } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { validateDiagnostics } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapter-contract.mjs",
    );
    const { validateSaveEnvelope } = await importRepoModule(
      "pkgs/id-explorer/platforms/save-envelope.mjs",
    );

    // Compile/locate genuine Roc Game.roc chip8-web.wasm once for real chip8/superchip/xochip execution.
    const chip8WasmBytes = resolveOrBuildChip8WebWasm(root);

    const failures = [];
    for (const systemId of ALL_20_SYSTEMS) {
      const sysErrors = [];
      if (!defaultRegistry.has(systemId)) {
        sysErrors.push("not registered in defaultRegistry");
      }
      try {
        const isChip8Family = CHIP8_FAMILY_SYSTEMS.includes(systemId);
        const adapterOpts = isChip8Family
          ? { host: await createRealChip8WasmHost(chip8WasmBytes, { repoRoot: root }) }
          : {};
        const { adapter, descriptor } = await loadSystemAdapter(root, systemId, adapterOpts);
        const fixtures = loadSystemFixtures(root, systemId);
        const primary = fixtures.positive.find((f) => f.bytes instanceof Uint8Array);
        assert.ok(primary, "no positive fixture bytes matched manifest");

        const val = adapter.validate(primary.bytes);
        assert.equal(val.ok, true, `validate failed: ${val?.code} ${val?.reason}`);

        const loadRes = adapter.load(primary.bytes, {
          cartId: primary.entry?.cartridgeId || `${systemId}/fixture`,
        });
        assert.equal(loadRes.ok, true, `load failed: ${loadRes?.code} ${loadRes?.reason}`);

        if (adapter.getDiagnostics().paused) {
          const resRes = adapter.resume();
          assert.equal(resRes.ok, true, `resume failed: ${resRes?.code} ${resRes?.reason}`);
        }

        const runRes = adapter.runFrame();
        assert.equal(runRes.ok, true, `runFrame failed: ${runRes?.code || runRes?.error}`);
        if (isChip8Family) {
          assert.notEqual(runRes.skipped, true, "CHIP-8 runFrame must execute real Game.roc instructions");
        }

        const diag = adapter.getDiagnostics();
        const diagCheck = validateDiagnostics(diag);
        assert.equal(diagCheck.ok, true, `invalid diagnostics: ${diagCheck.errors?.join("; ")}`);
        if (isChip8Family) {
          assert.equal(diag.executionTier, "roc-wasm", "CHIP-8 family must execute via real roc-wasm host");
          assert.ok(diag.cycles > 0, `expected genuine Game.roc cycles > 0, got ${diag.cycles}`);
        }

        if (descriptor.capabilities.save) {
          const snap = adapter.snapshot();
          assert.equal(snap.ok, true, `snapshot failed: ${snap?.code} ${snap?.reason}`);
          const envCheck = validateSaveEnvelope(snap.envelope, {
            systemId: descriptor.systemId,
            profileId: descriptor.profileId,
            sha256: primary.sha256,
          });
          assert.equal(envCheck.ok, true, `invalid save envelope: ${envCheck.code}`);
          const restoreRes = adapter.restore(snap.envelope);
          assert.equal(restoreRes.ok, true, `restore failed: ${restoreRes?.code} ${restoreRes?.reason}`);
        }
        adapter.eject();
      } catch (err) {
        sysErrors.push(err instanceof Error ? err.message : String(err));
      }
      if (sysErrors.length > 0) {
        failures.push(`${systemId}: ${sysErrors.join("; ")}`);
      }
    }

    assert.deepEqual(
      failures,
      [],
      `20-system graduation sweep failed on ${failures.length}/20 systems:\n${failures.join("\n")}`,
    );
  },
);
