// Tier 1 — Area 4: CHIP-8 Ecosystem (#31013, #31678, #31684, #31680).
// Covers Feature Inventory #9, #10, #11, #12.

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import {
  importRepoModule,
  oracleName,
  repoPath,
  runCli,
  sha256HexBytes,
} from "../helpers/env.mjs";

test(
  oracleName(
    "ORA-CHIP8-31013",
    "commandPad('chip8') returns exact 4x4 COSMAC hex keypad layout and debugger toolbar",
  ),
  async () => {
    const { commandPad } = await importRepoModule("pkgs/id-explorer/player/commands.mjs");
    const pad = commandPad("chip8");
    assert.equal(pad.layout, "chip8-debugger");
    assert.deepEqual(pad.toolbarKeys, [
      ["step", "Step"],
      ["frame", "Run 4"],
      ["sample", "Load example"],
    ]);
    assert.deepEqual(pad.keypadRows, [
      [["1", "1"], ["2", "2"], ["3", "3"], ["c", "C"]],
      [["4", "4"], ["5", "5"], ["6", "6"], ["d", "D"]],
      [["7", "7"], ["8", "8"], ["9", "9"], ["e", "E"]],
      [["a", "A"], ["0", "0"], ["b", "B"], ["f", "F"]],
    ]);
    assert.equal(pad.keys.length, 19);
  },
);

test(
  oracleName(
    "ORA-CHIP8-31013",
    "validateChip8RomHex and formatChip8StateSummary accept valid hex ROMs and format VM register state",
  ),
  async () => {
    const { validateChip8RomHex, formatChip8StateSummary } = await importRepoModule(
      "pkgs/id-explorer/player/commands.mjs",
    );
    const res = validateChip8RomHex("00e0 6004 610e a212 d014");
    assert.equal(res.ok, true);
    assert.equal(res.bytes, 10);
    assert.equal(res.hex, "00E06004610EA212D014");
    assert.equal(res.command, "load 00E06004610EA212D014");

    const summary = formatChip8StateSummary({
      pc: 0x20a,
      cycles: 5,
      dt: 3,
      st: 1,
      sp: 2,
      halted: false,
    });
    assert.equal(summary, "PC 0x020A · Cycles 5 · DT 3 · ST 1 · SP 2 · Running");
  },
);

test(
  oracleName(
    "ORA-CHIP8-31678",
    "import_chip8_archive.py --verify exits 0 offline across all 104 inventory entries and 76 CC0 ROMs",
  ),
  () => {
    const res = runCli("python3", [
      "-I",
      repoPath("pkgs/id/apps/chip8/scripts/import_chip8_archive.py"),
      "--verify",
    ]);
    assert.equal(
      res.status,
      0,
      `import_chip8_archive.py --verify failed (exit ${res.status}):\nstdout: ${res.stdout}\nstderr: ${res.stderr}`,
    );
  },
);

test(
  oracleName(
    "ORA-CHIP8-31678",
    "chip8Archive inventory.json contains exact 104 entries (40/17/19/12/0/16) with zero NC/GPL",
  ),
  () => {
    const inv = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/inventory.json"), "utf8"),
    );
    assert.equal(inv.schema, "id.chip8-archive-inventory/v1");
    assert.equal(inv.upstreamRevision, "761e3ffc63f43e6a849e80714122feff2afca208");
    assert.equal(inv.totalEntries, 104);
    assert.equal(inv.entries.length, 104);
    assert.deepEqual(inv.counts, {
      ALLOW_BASE_CHIP8: 40,
      ALLOW_AFTER_31680_SCHIP: 17,
      ALLOW_AFTER_31680_XOCHIP: 19,
      HOLD_MISSING_LICENSE: 12,
      EXCLUDE_NC_OR_GPL: 0,
      EXCLUDE_TRADEMARK_CLONE: 16,
    });
  },
);

test(
  oracleName(
    "ORA-CHIP8-31678",
    "chip8 manifest.json lists 76 CC0-1.0 ROMs present on disk with exact SHA-256 digests and THIRD_PARTY_NOTICES.md",
  ),
  () => {
    const manifest = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"), "utf8"),
    );
    assert.equal(manifest.schema, "id.cartridge-manifest/v1");
    assert.equal(manifest.totalCartridges, 76);
    assert.equal(manifest.cartridges.length, 76);

    for (const cart of manifest.cartridges) {
      assert.equal(cart.spdx, "CC0-1.0", `${cart.cartridgeId} must be CC0-1.0`);
      const romFile = new URL(cart.upstreamUrl).pathname.split("/").pop();
      const romPath = repoPath("pkgs/id/apps/chip8/cartridges/roms", romFile);
      assert.equal(existsSync(romPath), true, `missing ROM on disk: ${romPath}`);
      const bytes = readFileSync(romPath);
      assert.equal(bytes.length, cart.sizeBytes, `size mismatch for ${romFile}`);
      assert.equal(sha256HexBytes(bytes), cart.sha256, `SHA-256 mismatch for ${romFile}`);
    }

    const noticesPath = repoPath("pkgs/id/apps/chip8/cartridges/THIRD_PARTY_NOTICES.md");
    assert.equal(existsSync(noticesPath), true);
    const noticesText = readFileSync(noticesPath, "utf8");
    assert.match(noticesText, /CC0-1\.0/);
  },
);

test(
  oracleName(
    "ORA-CHIP8-31684",
    "createChip8Catalog supports browse, search, slug extraction, and deep-link round-trip",
  ),
  async () => {
    const {
      createChip8Catalog,
      extractCartridgeSlug,
      buildChip8DeepLink,
    } = await importRepoModule("pkgs/id-explorer/platforms/chip8-console.mjs");
    const manifest = JSON.parse(
      readFileSync(repoPath("pkgs/id/apps/chip8/cartridges/manifest.json"), "utf8"),
    );

    const catalog = createChip8Catalog(manifest);
    const all = catalog.list();
    assert.equal(all.length, 76);

    const first = all[0];
    const slug = extractCartridgeSlug(first.cartridgeId);
    assert.ok(slug.length > 0);
    const link = buildChip8DeepLink(first);
    assert.match(link, new RegExp(`^/try/system/${first.systemId}/cart/${slug}/\\?sha256=[0-9a-f]{8,64}$`));

    const searchHits = catalog.search({ query: first.title.slice(0, 6) });
    assert.ok(searchHits.some((e) => e.cartridgeId === first.cartridgeId));
  },
);

test(
  oracleName(
    "ORA-CHIP8-31680",
    "buildChip8Descriptor builds valid immutable descriptors for chip8, superchip, and xochip profiles",
  ),
  async () => {
    const { validateSystemDescriptor } = await importRepoModule(
      "pkgs/id-explorer/platforms/system-registry.mjs",
    );
    const { buildChip8Descriptor, CHIP8_SUPPORTED_PROFILES } = await importRepoModule(
      "pkgs/id-explorer/platforms/adapters/chip8.mjs",
    );

    assert.deepEqual([...CHIP8_SUPPORTED_PROFILES].sort(), ["chip8", "superchip", "xochip"]);

    const dBase = buildChip8Descriptor("chip8");
    const dSchip = buildChip8Descriptor("superchip");
    const dXochip = buildChip8Descriptor("xochip");

    assert.equal(validateSystemDescriptor(dBase).ok, true);
    assert.equal(validateSystemDescriptor(dSchip).ok, true);
    assert.equal(validateSystemDescriptor(dXochip).ok, true);

    assert.equal(dBase.limits.width, 64);
    assert.equal(dBase.limits.height, 32);
    assert.equal(dSchip.limits.width, 128);
    assert.equal(dSchip.limits.height, 64);
    assert.equal(dXochip.limits.width, 128);
    assert.equal(dXochip.limits.height, 64);
    assert.ok(dXochip.limits.maxRomBytes > dBase.limits.maxRomBytes);
  },
);

test(
  oracleName(
    "ORA-CHIP8-31680",
    "three multi-profile smoke fixtures exist on disk (base_smoke, schip_hires_smoke, xochip_dualplane_smoke)",
  ),
  () => {
    for (const file of [
      "base_smoke.ch8",
      "schip_hires_smoke.ch8",
      "xochip_dualplane_smoke.ch8",
    ]) {
      const p = repoPath("pkgs/id/apps/chip8/fixtures", file);
      assert.equal(existsSync(p), true, `missing CHIP-8 smoke fixture: ${p}`);
      const bytes = readFileSync(p);
      assert.ok(bytes.length >= 2 && bytes.length % 2 === 0, `${file} must be non-empty even-byte CHIP-8 ROM`);
    }
  },
);

test(
  oracleName(
    "ORA-CHIP8-31680",
    "CHIP-8 app.toml and Game.roc preserve pure Roc sandbox contract with all 3 explicit profiles",
  ),
  () => {
    const appToml = readFileSync(repoPath("pkgs/id/apps/chip8/app.toml"), "utf8");
    assert.match(appToml, /purity\s*=\s*"pure"/);
    assert.match(appToml, /permissions\s*=\s*\[\s*\]/);

    const gameRoc = readFileSync(repoPath("pkgs/id/apps/chip8/game/Game.roc"), "utf8");
    assert.match(gameRoc, /superchip/i);
    assert.match(gameRoc, /xochip/i);
    assert.equal(/^\s*import\s+(?:io|net|fs|time|os|http|env)\./m.test(gameRoc), false);
  },
);
