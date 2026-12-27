// Tier 2 — Area 4: CHIP-8 Ecosystem Boundary, Negative & Seeded PBT Cases.
// Covers #31013, #31678, #31684, #31680 negative bounds and #3352 CLI enforcement.

import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import {
  createSeededRng,
  importRepoModule,
  oracleName,
  repoPath,
  runCli,
  sha256HexBytes,
} from "../helpers/env.mjs";

const activeTempDirs = new Set();
process.on("exit", () => {
  for (const dir of activeTempDirs) {
    try {
      rmSync(dir, { recursive: true, force: true });
    } catch {
      // best-effort cleanup
    }
  }
  activeTempDirs.clear();
});

test(
  oracleName(
    "ORA-CHIP8-31013",
    "PBT (seeded, 64 trials): validateChip8RomHex round-trips valid ROMs and rejects empty, non-hex, odd-length, and >3584B ROMs",
  ),
  async () => {
    const { CHIP8_MAX_ROM_BYTES, validateChip8RomHex } = await importRepoModule(
      "pkgs/id-explorer/player/commands.mjs",
    );
    assert.equal(CHIP8_MAX_ROM_BYTES, 3584);

    assert.equal(validateChip8RomHex("").ok, false);
    assert.equal(validateChip8RomHex("   \n\t ").ok, false);
    assert.equal(validateChip8RomHex(null).ok, false);
    assert.equal(validateChip8RomHex("00E0F").ok, false);
    assert.equal(validateChip8RomHex("00E0ZZZZ").ok, false);
    assert.equal(validateChip8RomHex("AA".repeat(CHIP8_MAX_ROM_BYTES)).ok, true);
    assert.equal(validateChip8RomHex("AA".repeat(CHIP8_MAX_ROM_BYTES + 1)).ok, false);

    const rng = createSeededRng(0x31013);
    const badChars = ["G", "Z", "!", "?", "_", "-"];
    for (let i = 0; i < 64; i += 1) {
      const byteLen = rng.int(1, 128);
      const rawHex = rng.hex(byteLen * 2);
      const spaced = `${rawHex.slice(0, 2)}  ${rawHex.slice(2)}`;
      const okRes = validateChip8RomHex(spaced);
      assert.equal(okRes.ok, true, `trial ${i}: valid hex must pass`);
      assert.equal(okRes.bytes, byteLen);
      assert.equal(okRes.hex, rawHex.toUpperCase());

      // Corrupt one character with non-hex -> must reject.
      const idx = rng.int(0, rawHex.length - 1);
      const corrupted = rawHex.slice(0, idx) + rng.pick(badChars) + rawHex.slice(idx + 1);
      assert.equal(validateChip8RomHex(corrupted).ok, false, `trial ${i}: corrupted hex must fail`);

      // Drop one nibble -> odd length must reject.
      assert.equal(validateChip8RomHex(rawHex.slice(0, -1)).ok, false, `trial ${i}: odd hex must fail`);
    }
  },
);

test(
  oracleName(
    "ORA-CHIP8-31680",
    "createChip8Adapter({ host: null }) fails closed with 'missing_vm_host' on load and refuses runFrame/step/snapshot",
  ),
  async () => {
    const { createChip8Adapter } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    );
    const adapter = createChip8Adapter({ host: null, profileId: "chip8" });
    const rom = new Uint8Array(readFileSync(repoPath("pkgs/id/apps/chip8/fixtures/base_smoke.ch8")));

    // Static validation succeeds offline, while load() MUST fail closed with missing_vm_host.
    assert.equal(adapter.validate(rom).ok, true);
    const loadRes = adapter.load(rom, { cartId: "chip8/base-smoke" });
    assert.equal(loadRes.ok, false);
    assert.equal(loadRes.code, "missing_vm_host");
    assert.equal(adapter.getDiagnostics().loaded, false);
    assert.equal(adapter.getDiagnostics().lastErrorCode, "missing_vm_host");

    // Execution and snapshot methods MUST also refuse cleanly without faking execution.
    const runRes = adapter.runFrame();
    assert.equal(runRes.ok, false);
    assert.ok(runRes.code === "missing_vm_host" || runRes.code === "no_cartridge");

    const stepRes = adapter.step();
    assert.equal(stepRes.ok, false);
    assert.ok(stepRes.code === "missing_vm_host" || stepRes.code === "no_cartridge");

    const snapRes = adapter.snapshot();
    assert.equal(snapRes.ok, false);
    assert.ok(snapRes.code === "missing_vm_host" || snapRes.code === "no_cartridge");
  },
);

test(
  oracleName(
    "ORA-CHIP8-31680",
    "createChip8Adapter, getChip8Profile, and chip8-console selectProfile reject unsupported profile IDs",
  ),
  async () => {
    const { createChip8Adapter } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    );
    const { getChip8Profile, createChip8Console } = await importRepoModule(
      "pkgs/id-explorer/platforms/chip8-console.mjs",
    );
    const manifest = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"), "utf8"),
    );
    const consoleCtrl = createChip8Console({ manifest });

    for (const badProfile of ["unknown-profile", "chip16", "CHIP8", "../xochip"]) {
      assert.throws(
        () => createChip8Adapter({ profileId: badProfile }),
        `createChip8Adapter({ profileId: '${badProfile}' }) must throw`,
      );
      assert.equal(getChip8Profile(badProfile), null);
      const sel = consoleCtrl.selectProfile(badProfile);
      assert.equal(sel.ok, false);
      assert.equal(sel.code, "unknown_profile");
    }
  },
);

test(
  oracleName(
    "ORA-CHIP8-31684",
    "cross-profile CHIP-8 save isolation rejects chip8/superchip/xochip mismatches without overwriting prior save",
  ),
  async () => {
    const {
      createSaveEnvelope,
      validateSaveEnvelope,
      createMemorySaveStore,
    } = await importRepoModule("pkgs/id-explorer/platforms/save-envelope.mjs");

    const rom = new Uint8Array(readFileSync(repoPath("pkgs/id/apps/chip8/fixtures/base_smoke.ch8")));
    const sha = sha256HexBytes(rom);

    const store = createMemorySaveStore();
    const baseSave = createSaveEnvelope({
      systemId: "chip8",
      profileId: "chip8",
      cartId: "chip8/base-smoke",
      sha256: sha,
      stateVersion: 3,
      payload: { v_ver: 3, profile: "chip8", pc: 0x208 },
    });
    const schipSave = createSaveEnvelope({
      systemId: "chip8",
      profileId: "superchip",
      cartId: "chip8/base-smoke",
      sha256: sha,
      stateVersion: 3,
      payload: { v_ver: 3, profile: "superchip", pc: 0x210 },
    });
    const xochipSave = createSaveEnvelope({
      systemId: "chip8",
      profileId: "xochip",
      cartId: "chip8/base-smoke",
      sha256: sha,
      stateVersion: 3,
      payload: { v_ver: 3, profile: "xochip", pc: 0x220 },
    });

    assert.equal(store.put(baseSave).ok, true);
    assert.equal(store.put(schipSave).ok, true);
    assert.equal(store.put(xochipSave).ok, true);
    assert.equal(store.size(), 3, "same ROM sha under 3 profiles MUST occupy 3 distinct save keys");

    // Cross-profile validation MUST reject without altering stored saves.
    assert.equal(
      validateSaveEnvelope(baseSave, { systemId: "chip8", profileId: "superchip", sha256: sha }).code,
      "profile_mismatch",
    );
    assert.equal(
      validateSaveEnvelope(schipSave, { systemId: "chip8", profileId: "xochip", sha256: sha }).code,
      "profile_mismatch",
    );
    assert.equal(store.get("chip8", "chip8", sha).payload.pc, 0x208);
    assert.equal(store.get("chip8", "superchip", sha).payload.pc, 0x210);
    assert.equal(store.get("chip8", "xochip", sha).payload.pc, 0x220);
  },
);

test(
  oracleName(
    "ORA-CHIP8-31678",
    "import_chip8_archive.py --validate-rom rejects tampered digest, NC license, GPL license, and >3584B oversized ROM",
  ),
  () => {
    const script = repoPath("pkgs/id/apps/chip8/scripts/import_chip8_archive.py");
    const tmpDir = mkdtempSync(path.join(os.tmpdir(), "e2e-chip8-validate-"));
    activeTempDirs.add(tmpDir);
    try {
      const romBytes = Buffer.from([0x00, 0xe0, 0x12, 0x00]);
      const romFile = path.join(tmpDir, "probe.ch8");
      writeFileSync(romFile, romBytes);
      const realSha = sha256HexBytes(romBytes);

      const makeCandidate = (overrides = {}) => ({
        id: "probe",
        title: "Probe ROM",
        authors: ["Probe"],
        license: "CC0-1.0",
        spdx: "CC0-1.0",
        platform: "chip8",
        sha256: realSha,
        sizeBytes: romBytes.length,
        ...overrides,
      });

      const badCases = [
        ["tampered-digest", makeCandidate({ sha256: "0".repeat(64) }), romFile],
        ["nc-license", makeCandidate({ license: "CC-BY-NC-SA-4.0", spdx: "CC-BY-NC-SA-4.0" }), romFile],
        ["gpl-license", makeCandidate({ license: "GPL-3.0-only", spdx: "GPL-3.0-only" }), romFile],
      ];

      // Oversized ROM (>3584 bytes for base CHIP-8)
      const bigRomFile = path.join(tmpDir, "oversized.ch8");
      const bigBytes = Buffer.alloc(3586, 0x00);
      writeFileSync(bigRomFile, bigBytes);
      badCases.push([
        "oversized-rom",
        makeCandidate({ sha256: sha256HexBytes(bigBytes), sizeBytes: bigBytes.length }),
        bigRomFile,
      ]);

      for (const [label, cand, file] of badCases) {
        const candPath = path.join(tmpDir, `${label}.json`);
        writeFileSync(candPath, JSON.stringify(cand, null, 2), "utf8");
        const res = runCli("python3", [
          "-I",
          "-B",
          script,
          "--validate-rom",
          "--candidate-json",
          candPath,
          "--rom-file",
          file,
        ]);
        assert.equal(
          res.status,
          1,
          `import_chip8_archive.py --validate-rom (${label}) must exit 1 (got ${res.status}): ${res.stdout} ${res.stderr}`,
        );
      }
    } finally {
      activeTempDirs.delete(tmpDir);
      rmSync(tmpDir, { recursive: true, force: true });
    }
  },
);

test(
  oracleName(
    "ORA-CLI-3352",
    "import_chip8_archive.py enforces #3352 exit 2 on unknown, abbreviated, missing, and conflicting flags",
  ),
  () => {
    const script = repoPath("pkgs/id/apps/chip8/scripts/import_chip8_archive.py");
    for (const args of [
      [],
      ["--verify", "--generate"],
      ["--ver"],
      ["--bogus"],
      ["--verify", "stray-positional"],
    ]) {
      const res = runCli("python3", ["-I", "-B", script, ...args]);
      assert.equal(
        res.status,
        2,
        `import_chip8_archive.py ${args.join(" ")} must exit 2 (got ${res.status})`,
      );
    }
  },
);

test(
  oracleName(
    "ORA-CLI-3352",
    "smoke_chip8_roms.py enforces #3352 exit 2 on unknown flags, out-of-range --steps, and missing binary",
  ),
  () => {
    const script = repoPath("pkgs/id/apps/chip8/scripts/smoke_chip8_roms.py");
    for (const args of [
      ["--bogus"],
      ["--ste", "10"],
      ["--steps", "0"],
      ["--steps", "10001"],
      ["--binary", "/nonexistent/path/chip8-stdio"],
    ]) {
      const res = runCli("python3", ["-I", "-B", script, ...args]);
      assert.equal(
        res.status,
        2,
        `smoke_chip8_roms.py ${args.join(" ")} must exit 2 (got ${res.status})`,
      );
    }
  },
);
