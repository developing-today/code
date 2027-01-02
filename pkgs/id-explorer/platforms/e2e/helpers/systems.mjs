// 25-system specification table, public Contract #3 adapter loader, and
// SHA-256-matched fixture loader for Epic #31813 opaque-box E2E tests.
//
// Strict anti-cheating discipline:
// - NEVER imports private/internal adapter helpers.
// - NEVER silently skips or fabricates mock adapters when a system is missing.
// - Unmerged systems fail loudly with clear actionable diagnostics.

import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { getRepoRoot, sha256HexBytes } from "./env.mjs";

export const ALL_SYSTEM_IDS = Object.freeze([
  "wasm4",
  "chip8",
  "superchip",
  "xochip",
  "tic80",
  "uxn",
  "zmachine",
  "glulx",
  "pico8",
  "microw8",
  "pyxel",
  "vircon32",
  "liko12",
  "zzt",
  "makecode-arcade",
  "lowres-nx",
  "nes",
  "gb",
  "gbc",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
]);

export const CHIP8_FAMILY_SYSTEMS = Object.freeze(["chip8", "superchip", "xochip"]);

export const FANTASY_13_SYSTEMS = Object.freeze([
  "wasm4",
  "tic80",
  "uxn",
  "zmachine",
  "glulx",
  "pico8",
  "microw8",
  "pyxel",
  "vircon32",
  "liko12",
  "zzt",
  "makecode-arcade",
  "lowres-nx",
]);

export const RETRO_SYSTEMS = Object.freeze([
  "nes", "gb", "gbc", "gba", "dos", "snes", "genesis", "psx", "n64",
]);

const FORBIDDEN_LICENSE_RE =
  /(?:^|[-_.+\s(])(?:nc|(?:a|l)?gpl|sspl|busl|proprietary|unlicensed|unknown)(?:$|[-_.+\s)0-9])|commons[-_]?clause/i;

// These five homebrew cores share the layout and the public factory
// contract, with a separate manifest and notice for each system.
function homebrewSystem(systemId) {
  const base = "pkgs/id-explorer/platforms";
  return Object.freeze({
    systemId,
    category: "retro",
    issue: "#31813",
    display: "framebuffer",
    stepModes: Object.freeze(["frame", "instruction"]),
    adapterPaths: Object.freeze([base + "/adapters/" + systemId + ".mjs"]),
    canonicalFactories: Object.freeze(["createAdapter"]),
    coreWasmPaths: Object.freeze([base + "/fixtures/" + systemId + "/core/" + systemId + "_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/" + systemId + ".toml"]),
    noticePaths: Object.freeze([base + "/notices/" + systemId + ".json"]),
    fixtureDirs: Object.freeze([base + "/fixtures/" + systemId]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT"]),
  });
}

export const SYSTEM_SPECS = Object.freeze({
  wasm4: Object.freeze({
    systemId: "wasm4",
    category: "fantasy",
    issue: "#31691",
    display: "framebuffer",
    stepMode: "frame",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/wasm4.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createWasm4Adapter"]),
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/wasm4.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/wasm4.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/wasm4"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT", "ISC"]),
  }),
  chip8: Object.freeze({
    systemId: "chip8",
    category: "chip8",
    issue: "#31684",
    display: "framebuffer",
    stepMode: "instruction",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/chip8.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createChip8Adapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/chip8/core/chip8_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/chip8.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/chip8-archive.json"]),
    fixtureDirs: Object.freeze(["pkgs/id/apps/chip8/fixtures"]),
    smokeFixturePath: "pkgs/id/apps/chip8/fixtures/base_smoke.ch8",
    cartridgeManifestPath: "pkgs/id/apps/chip8/cartridges/manifest.json",
    cartridgeRomsDir: "pkgs/id/apps/chip8/cartridges/roms",
    sampleKey: "5",
    sampleText: null,
    allowedSpdx: Object.freeze(["CC0-1.0", "MIT"]),
  }),
  superchip: Object.freeze({
    systemId: "superchip",
    category: "chip8",
    issue: "#31680",
    display: "framebuffer",
    stepMode: "instruction",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/chip8.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createChip8Adapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/chip8/core/chip8_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze([
      "pkgs/id/platforms/fantasy-console/superchip.toml",
      "pkgs/id/platforms/fantasy-console/chip8.toml",
    ]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/chip8-archive.json"]),
    fixtureDirs: Object.freeze(["pkgs/id/apps/chip8/fixtures"]),
    smokeFixturePath: "pkgs/id/apps/chip8/fixtures/schip_hires_smoke.ch8",
    sampleKey: "5",
    sampleText: null,
    allowedSpdx: Object.freeze(["CC0-1.0", "MIT"]),
  }),
  xochip: Object.freeze({
    systemId: "xochip",
    category: "chip8",
    issue: "#31680",
    display: "framebuffer",
    stepMode: "instruction",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/chip8.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createChip8Adapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/chip8/core/chip8_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze([
      "pkgs/id/platforms/fantasy-console/xochip.toml",
      "pkgs/id/platforms/fantasy-console/chip8.toml",
    ]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/chip8-archive.json"]),
    fixtureDirs: Object.freeze(["pkgs/id/apps/chip8/fixtures"]),
    smokeFixturePath: "pkgs/id/apps/chip8/fixtures/xochip_dualplane_smoke.ch8",
    sampleKey: "5",
    sampleText: null,
    allowedSpdx: Object.freeze(["CC0-1.0", "MIT"]),
  }),
  tic80: Object.freeze({
    systemId: "tic80",
    category: "fantasy",
    issue: "#31695",
    display: "framebuffer",
    stepMode: "frame",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/tic80.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createTic80Adapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/tic80/core/tic80_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/tic80.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/tic80.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/tic80"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT"]),
  }),
  uxn: Object.freeze({
    systemId: "uxn",
    category: "fantasy",
    issue: "#31697",
    display: "framebuffer",
    stepMode: "instruction",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/uxn.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createUxnAdapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/uxn/core/uxn_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/uxn.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/uxn.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/uxn"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT", "ISC"]),
  }),
  zmachine: Object.freeze({
    systemId: "zmachine",
    category: "fantasy",
    issue: "#31698",
    display: "text-stream",
    stepMode: "turn",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/zmachine.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createZmachineAdapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/zmachine/core/zmachine_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/zmachine.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/zmachine.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/zmachine"]),
    sampleKey: null,
    sampleText: "look",
    allowedSpdx: Object.freeze(["MIT"]),
  }),
  glulx: Object.freeze({
    systemId: "glulx",
    category: "fantasy",
    issue: "#31698",
    display: "text-stream",
    stepMode: "turn",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/glulx.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createGlulxAdapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/glulx/core/glulx_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/glulx.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/glulx.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/glulx"]),
    sampleKey: null,
    sampleText: "look",
    allowedSpdx: Object.freeze(["MIT"]),
  }),
  pico8: Object.freeze({
    systemId: "pico8",
    category: "fantasy",
    issue: "#31699",
    display: "framebuffer",
    stepMode: "frame",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/pico8.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createPico8Adapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/pico8/core/pico8_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/pico8.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/pico8.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/pico8"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT"]),
  }),
  microw8: Object.freeze({
    systemId: "microw8",
    category: "fantasy",
    issue: "#31700",
    display: "framebuffer",
    stepMode: "frame",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/microw8.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createMicrow8Adapter"]),
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/microw8.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/microw8.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/microw8"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["Unlicense", "MIT"]),
  }),
  pyxel: Object.freeze({
    systemId: "pyxel",
    category: "fantasy",
    issue: "#31696",
    display: "framebuffer",
    stepMode: "frame",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/pyxel.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createPyxelAdapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/pyxel/core/pyxel_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/pyxel.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/pyxel.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/pyxel"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT"]),
  }),
  vircon32: Object.freeze({
    systemId: "vircon32",
    category: "fantasy",
    issue: "#31703",
    display: "framebuffer",
    stepMode: "instruction",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/vircon32.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createVircon32Adapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/vircon32/core/vircon32_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/vircon32.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/vircon32.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/vircon32"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT", "BSD-3-Clause"]),
  }),
  liko12: Object.freeze({
    systemId: "liko12",
    category: "fantasy",
    issue: "#31705",
    display: "framebuffer",
    stepMode: "frame",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/liko12.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createLiko12Adapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/liko12/core/liko12_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/liko12.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/liko12.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/liko12"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT"]),
  }),
  zzt: Object.freeze({
    systemId: "zzt",
    category: "fantasy",
    issue: "#31706",
    display: "tile-text",
    stepMode: "turn",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/zzt.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createZztAdapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/zzt/core/zzt_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/zzt.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/zzt.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/zzt"]),
    sampleKey: "ArrowRight",
    sampleText: "east",
    allowedSpdx: Object.freeze(["MIT"]),
  }),
  "makecode-arcade": Object.freeze({
    systemId: "makecode-arcade",
    category: "fantasy",
    issue: "#31707",
    display: "framebuffer",
    stepMode: "frame",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/makecode-arcade.mjs"]),
    canonicalFactories: Object.freeze([
      "createAdapter",
      "default",
      "createMakeCodeArcadeAdapter",
      "createMakecodeArcadeAdapter",
    ]),
    coreWasmPaths: Object.freeze([
      "pkgs/id-explorer/platforms/fixtures/makecode-arcade/core/makecode_arcade_core.wasm",
    ]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/makecode-arcade.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/makecode-arcade.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/makecode-arcade"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT"]),
  }),
  "lowres-nx": Object.freeze({
    systemId: "lowres-nx",
    category: "fantasy",
    issue: "#31708",
    display: "framebuffer",
    stepMode: "frame",
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/lowres-nx.mjs"]),
    canonicalFactories: Object.freeze([
      "createAdapter",
      "default",
      "createLowresNxAdapter",
      "createLowResNxAdapter",
    ]),
    coreWasmPaths: Object.freeze([
      "pkgs/id-explorer/platforms/fixtures/lowres-nx/core/lowres_nx_core.wasm",
    ]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/lowres-nx.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/lowres-nx.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/lowres-nx"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["Zlib", "MIT"]),
    forbiddenUpstreamRevision: "d45b99c63d8f",
  }),
  nes: Object.freeze({
    systemId: "nes",
    category: "retro",
    issue: "#31719",
    display: "framebuffer",
    stepModes: Object.freeze(["frame", "instruction"]),
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/nes.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createNesAdapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/nes/core/nes_core.wasm"]),
    coreWasmOptionKey: "wasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/nes.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/nes.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/nes"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT", "Apache-2.0", "MIT OR Apache-2.0"]),
  }),
  gb: Object.freeze({
    systemId: "gb",
    category: "retro",
    issue: "#31717",
    display: "framebuffer",
    stepModes: Object.freeze(["frame", "instruction"]),
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/gb.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createGbAdapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/gb/core/gb_core.wasm"]),
    coreWasmOptionKey: "coreWasm",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/gb.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/gb.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/gb"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT", "Expat"]),
  }),
  gbc: Object.freeze({
    systemId: "gbc",
    category: "retro",
    issue: "#31717",
    display: "framebuffer",
    stepModes: Object.freeze(["frame", "instruction"]),
    adapterPaths: Object.freeze([
      "pkgs/id-explorer/platforms/adapters/gbc.mjs",
      "pkgs/id-explorer/platforms/adapters/gb.mjs",
    ]),
    canonicalFactories: Object.freeze([
      "createGbcAdapter",
      "createAdapter",
      "default",
      "createGbAdapter",
    ]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/gb/core/gb_core.wasm"]),
    coreWasmOptionKey: "coreWasm",
    tomlPaths: Object.freeze([
      "pkgs/id/platforms/fantasy-console/gbc.toml",
      "pkgs/id/platforms/fantasy-console/gb.toml",
    ]),
    noticePaths: Object.freeze([
      "pkgs/id-explorer/platforms/notices/gbc.json",
      "pkgs/id-explorer/platforms/notices/gb.json",
    ]),
    fixtureDirs: Object.freeze([
      "pkgs/id-explorer/platforms/fixtures/gbc",
      "pkgs/id-explorer/platforms/fixtures/gb",
    ]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MIT", "Expat"]),
  }),
  gba: Object.freeze({
    systemId: "gba",
    category: "retro",
    issue: "#31718",
    display: "framebuffer",
    stepModes: Object.freeze(["frame", "instruction"]),
    adapterPaths: Object.freeze(["pkgs/id-explorer/platforms/adapters/gba.mjs"]),
    canonicalFactories: Object.freeze(["createAdapter", "default", "createGbaAdapter"]),
    coreWasmPaths: Object.freeze(["pkgs/id-explorer/platforms/fixtures/gba/core/gba_core.wasm"]),
    coreWasmOptionKey: "coreWasmBytes",
    tomlPaths: Object.freeze(["pkgs/id/platforms/fantasy-console/gba.toml"]),
    noticePaths: Object.freeze(["pkgs/id-explorer/platforms/notices/gba.json"]),
    fixtureDirs: Object.freeze(["pkgs/id-explorer/platforms/fixtures/gba"]),
    sampleKey: "ArrowRight",
    sampleText: null,
    allowedSpdx: Object.freeze(["MPL-2.0", "MIT"]),
    requireMplSourceOfferWhenMpl: true,
  }),
  dos: homebrewSystem("dos"),
  snes: homebrewSystem("snes"),
  genesis: homebrewSystem("genesis"),
  psx: homebrewSystem("psx"),
  n64: homebrewSystem("n64"),
});

/**
 * Resolve existing first path from a list of repo-relative paths, or null.
 */
export function resolveFirstRepoFile(repoRoot, relPaths) {
  const root = path.resolve(repoRoot || getRepoRoot());
  for (const rel of relPaths) {
    const abs = path.join(root, rel);
    if (existsSync(abs)) return { rel, abs };
  }
  return null;
}

function resolveCoreWasmBytes(root, spec, options) {
  if (!spec.coreWasmOptionKey) return null;
  if (options && options[spec.coreWasmOptionKey] !== undefined) {
    return options[spec.coreWasmOptionKey];
  }
  if (!Array.isArray(spec.coreWasmPaths) || spec.coreWasmPaths.length === 0) return null;
  const found = resolveFirstRepoFile(root, spec.coreWasmPaths);
  if (!found) return null;
  return new Uint8Array(readFileSync(found.abs));
}

function instantiateAdapterFromModule({ spec, systemId, mod, factory, factoryName, coreWasmBytes, options }) {
  const safeOpts = options && typeof options === "object" ? options : {};

  if (CHIP8_FAMILY_SYSTEMS.includes(systemId)) {
    return factory({
      profileId: systemId,
      ...(coreWasmBytes && !safeOpts.vmHost ? { [spec.coreWasmOptionKey]: coreWasmBytes } : {}),
      ...safeOpts,
    });
  }

  if (systemId === "gba") {
    // gba.mjs strictly validates option keys ({ systemDescriptor, coreWasmBytes }) and rejects {}.
    const gbaOpts = {};
    if (coreWasmBytes !== null && coreWasmBytes !== undefined) {
      gbaOpts.coreWasmBytes = coreWasmBytes;
    }
    const sysDesc = safeOpts.systemDescriptor ?? safeOpts.descriptor;
    if (sysDesc !== undefined) {
      gbaOpts.systemDescriptor = sysDesc;
    }
    return Object.keys(gbaOpts).length > 0 ? factory(gbaOpts) : factory();
  }

  if (systemId === "gbc") {
    const gbcOpts = {
      ...(coreWasmBytes ? { [spec.coreWasmOptionKey]: coreWasmBytes } : {}),
      ...safeOpts,
    };
    if (factoryName === "createGbcAdapter") {
      return Object.keys(gbcOpts).length > 0 ? factory(gbcOpts) : factory();
    }
    // Shared gb.mjs createAdapter / createGbAdapter must explicitly request systemId: "gbc".
    return factory({ systemId: "gbc", ...gbcOpts });
  }

  if (spec.coreWasmOptionKey) {
    const retroOpts = {
      ...(coreWasmBytes ? { [spec.coreWasmOptionKey]: coreWasmBytes } : {}),
      ...safeOpts,
    };
    return Object.keys(retroOpts).length > 0 ? factory(retroOpts) : factory();
  }

  if (safeOpts.descriptor !== undefined) {
    return factory(safeOpts.descriptor);
  }
  return factory();
}

async function prepareSystemAdapter(repoRoot = getRepoRoot(), systemId, options = {}) {
  const spec = SYSTEM_SPECS[systemId];
  if (!spec) {
    throw new Error(`Unknown systemId '${systemId}' (expected one of ALL_SYSTEM_IDS)`);
  }
  const root = path.resolve(repoRoot);

  const registryMod = await import(
    pathToFileURL(path.join(root, "pkgs/id-explorer/platforms/system-registry.mjs")).href
  );
  const contractMod = await import(
    pathToFileURL(path.join(root, "pkgs/id-explorer/platforms/adapter-contract.mjs")).href
  );

  const registeredDesc = registryMod.defaultRegistry?.get?.(systemId) ?? null;
  const candidateRelPaths = [
    ...(registeredDesc?.adapterModule ? [registeredDesc.adapterModule] : []),
    ...spec.adapterPaths,
  ];
  const resolved = resolveFirstRepoFile(root, candidateRelPaths);
  if (!resolved) {
    throw new Error(
      `Adapter module missing for '${systemId}' (${spec.issue}); checked: ${candidateRelPaths.join(", ")}`,
    );
  }

  const mod = await import(pathToFileURL(resolved.abs).href);
  let factory = null;
  let factoryName = null;
  for (const name of spec.canonicalFactories) {
    if (typeof mod[name] === "function") {
      factory = mod[name];
      factoryName = name;
      break;
    }
  }
  if (!factory) {
    throw new Error(
      `Adapter module '${resolved.rel}' for '${systemId}' exports no recognized public factory (checked: ${spec.canonicalFactories.join(", ")}; exported: ${Object.keys(mod).join(", ")})`,
    );
  }

  const coreWasmBytes = resolveCoreWasmBytes(root, spec, options);
  const instantiate = () => {
    const adapter = instantiateAdapterFromModule({
      spec,
      systemId,
      mod,
      factory,
      factoryName,
      coreWasmBytes,
      options,
    });
    const descriptor = contractMod.assertAdapterContract(adapter);
    if (!CHIP8_FAMILY_SYSTEMS.includes(systemId)) {
      assert.equal(
        descriptor.systemId,
        systemId,
        `Loaded adapter for '${systemId}' from '${resolved.rel}' (${factoryName}) reported mismatched systemId '${descriptor.systemId}'`,
      );
    }
    return { adapter, descriptor };
  };

  return {
    resolved,
    mod,
    factoryName,
    hasStandardCreateAdapter: typeof mod.createAdapter === "function",
    instantiate,
  };
}

/**
 * Load a system adapter via its public module contract ONLY.
 * Validates the resulting instance with assertAdapterContract() and asserts systemId alignment.
 * Throws clearly if the adapter module or factory does not exist.
 */
export async function loadSystemAdapter(repoRoot = getRepoRoot(), systemId, options = {}) {
  const prepared = await prepareSystemAdapter(repoRoot, systemId, options);
  const { adapter, descriptor } = prepared.instantiate();
  return {
    adapter,
    descriptor,
    modulePath: prepared.resolved.abs,
    moduleRelPath: prepared.resolved.rel,
    factoryName: prepared.factoryName,
    hasStandardCreateAdapter: prepared.hasStandardCreateAdapter,
    mod: prepared.mod,
  };
}

/**
 * Create a synchronous adapter factory compatible with createConsoleSwitcher({ adapterFactories })
 * reusing the exact same public module loading, core WASM resolution, and GBC handling as loadSystemAdapter.
 */
export async function createSwitcherAdapterFactory(repoRoot = getRepoRoot(), systemId, options = {}) {
  const prepared = await prepareSystemAdapter(repoRoot, systemId, options);
  return (_targetSys) => prepared.instantiate().adapter;
}

const IGNORED_FIXTURE_FILES = new Set([
  "manifest.json",
  "build.sh",
  "build_fixtures.mjs",
  "generate_negative_fixtures.mjs",
  "README.md",
  ".gitattributes",
]);

function isFixtureDataFile(filename, systemId) {
  if (IGNORED_FIXTURE_FILES.has(filename)) return false;
  // Mega Drive uses .md for both valid and deliberately invalid ROMs.
  if (filename.endsWith(".md")) return systemId === "genesis";
  if (filename.endsWith(".mjs") || filename.endsWith(".sh") || filename.endsWith(".zig") || filename.endsWith(".asm") || filename.endsWith(".c") || filename.endsWith(".rs") || filename.endsWith(".py")) {
    return false;
  }
  return true;
}

/**
 * Load positive & negative fixtures for a system using manifest.json + SHA-256 matching.
 * Throws clearly if the fixture directory, manifest, or positive fixtures are missing.
 */
export function loadSystemFixtures(repoRoot = getRepoRoot(), systemId) {
  const spec = SYSTEM_SPECS[systemId];
  if (!spec) {
    throw new Error(`Unknown systemId '${systemId}'`);
  }
  const root = path.resolve(repoRoot);

  // CHIP-8 family (chip8 / superchip / xochip) uses profile smoke ROMs under pkgs/id/apps/chip8/fixtures/
  // plus the 40-ROM curated archive manifest at pkgs/id/apps/chip8/cartridges/manifest.json.
  if (CHIP8_FAMILY_SYSTEMS.includes(systemId)) {
    const smokeAbs = path.join(root, spec.smokeFixturePath);
    if (!existsSync(smokeAbs) || !statSync(smokeAbs).isFile()) {
      throw new Error(
        `CHIP-8 family smoke fixture missing for '${systemId}' (${spec.issue}) at ${smokeAbs}`,
      );
    }
    const smokeBytes = new Uint8Array(readFileSync(smokeAbs));
    if (smokeBytes.byteLength === 0) {
      throw new Error(`CHIP-8 family smoke fixture is empty for '${systemId}' at ${smokeAbs}`);
    }
    const smokeSha = sha256HexBytes(smokeBytes);
    const smokeFile = path.basename(smokeAbs);
    const smokeSlug = path.parse(smokeFile).name.replace(/_/g, "-");
    const positive = [
      {
        file: smokeFile,
        path: smokeAbs,
        bytes: smokeBytes,
        sha256: smokeSha,
        entry: {
          cartridgeId: `${systemId}/${smokeSlug}`,
          systemId,
          profileId: systemId,
          sha256: smokeSha,
          sizeBytes: smokeBytes.byteLength,
        },
      },
    ];

    let manifestPath = null;
    let manifestEntries = [];
    if (spec.cartridgeManifestPath) {
      manifestPath = path.join(root, spec.cartridgeManifestPath);
      if (!existsSync(manifestPath)) {
        throw new Error(`CHIP-8 cartridge manifest.json missing at ${manifestPath}`);
      }
      const rawManifest = JSON.parse(readFileSync(manifestPath, "utf8"));
      manifestEntries = Array.isArray(rawManifest?.cartridges) ? rawManifest.cartridges : [];
      if (spec.cartridgeRomsDir && manifestEntries.length > 0) {
        const romsDir = path.join(root, spec.cartridgeRomsDir);
        const bySha = new Map();
        if (existsSync(romsDir) && statSync(romsDir).isDirectory()) {
          for (const name of readdirSync(romsDir).sort()) {
            const abs = path.join(romsDir, name);
            if (!statSync(abs).isFile() || !name.endsWith(".ch8")) continue;
            const bytes = new Uint8Array(readFileSync(abs));
            const sha256 = sha256HexBytes(bytes);
            if (!bySha.has(sha256)) bySha.set(sha256, { file: name, path: abs, bytes, sha256 });
          }
        }
        for (const entry of manifestEntries) {
          const rec = entry.sha256 ? bySha.get(entry.sha256) ?? null : null;
          if (!rec) {
            throw new Error(
              `CHIP-8 archive cartridge '${entry.cartridgeId}' failed SHA-256 match in ${romsDir}`,
            );
          }
          positive.push({
            file: rec.file,
            path: rec.path,
            bytes: rec.bytes,
            sha256: rec.sha256,
            entry,
          });
        }
      }
    }

    return {
      dir: path.dirname(smokeAbs),
      manifestPath,
      manifestEntries,
      positive,
      negative: [],
    };
  }

  const foundDir = resolveFirstRepoFile(root, spec.fixtureDirs);
  if (!foundDir) {
    throw new Error(
      `Fixture directory missing for '${systemId}' (${spec.issue}); checked: ${spec.fixtureDirs.join(", ")}`,
    );
  }
  const dir = foundDir.abs;
  const manifestPath = path.join(dir, "manifest.json");
  if (!existsSync(manifestPath)) {
    throw new Error(`Fixture manifest.json missing for '${systemId}' at ${manifestPath}`);
  }

  const rawManifest = JSON.parse(readFileSync(manifestPath, "utf8"));
  const manifestEntries = Array.isArray(rawManifest)
    ? rawManifest
    : Array.isArray(rawManifest?.cartridges)
      ? rawManifest.cartridges
      : [];

  const fileRecords = [];
  const bySha = new Map();
  for (const name of readdirSync(dir).sort()) {
    const abs = path.join(dir, name);
    if (!statSync(abs).isFile() || !isFixtureDataFile(name, systemId)) continue;
    const bytes = new Uint8Array(readFileSync(abs));
    const sha256 = sha256HexBytes(bytes);
    const rec = { file: name, path: abs, bytes, sha256 };
    fileRecords.push(rec);
    if (!bySha.has(sha256)) bySha.set(sha256, []);
    bySha.get(sha256).push(rec);
  }

  const positive = [];
  const negative = [];
  const matchedFiles = new Set();

  for (const entry of manifestEntries) {
    const matches = entry.sha256 ? bySha.get(entry.sha256) || [] : [];
    const rec = matches[0] ?? null;
    // Mark ALL manifest-matched files BEFORE filtering by systemId so shared directories
    // (such as fixtures/gb/ containing both homebrew.gb and homebrew.gbc) never misclassify
    // sibling positive ROMs as negative fixtures.
    if (rec) matchedFiles.add(rec.file);

    if (entry.systemId !== systemId) {
      if ((systemId === "gb" && entry.systemId === "gbc") ||
          (systemId === "gbc" && entry.systemId === "gb")) continue;
      throw new Error("Unexpected system in " + manifestPath + ": " + entry.systemId);
    }

    const item = {
      file: rec?.file ?? null,
      path: rec?.path ?? null,
      bytes: rec?.bytes ?? null,
      sha256: rec?.sha256 ?? entry.sha256 ?? null,
      entry,
    };
    if (entry.quirks?.negativeFixture === true) {
      negative.push(item);
    } else {
      positive.push(item);
    }
  }

  // Unlisted binary/text fixture files in the directory are negative/refusal fixtures (e.g., bad-import.wasm, bomb.uw8, valid-container.p8.png).
  for (const rec of fileRecords) {
    if (matchedFiles.has(rec.file)) continue;
    negative.push({ ...rec, entry: null });
  }

  const unmatchedPositive = positive.filter((p) => !(p.bytes instanceof Uint8Array));
  if (unmatchedPositive.length > 0) {
    const ids = unmatchedPositive
      .map((p) => p.entry?.cartridgeId || p.sha256 || "unknown")
      .join(", ");
    throw new Error(
      `Positive manifest fixture(s) for '${systemId}' in ${dir} failed SHA-256 on-disk match (missing or tampered): ${ids}`,
    );
  }

  if (positive.length === 0) {
    throw new Error(
      `No positive fixture bytes matched manifest.json for '${systemId}' in ${dir}`,
    );
  }

  return {
    dir,
    manifestPath,
    manifestEntries,
    positive,
    negative,
  };
}

/**
 * Validate a system's notice JSON file against authoritative commercial-safe license rules.
 */
export function loadAndCheckSystemNotice(repoRoot = getRepoRoot(), systemId) {
  const spec = SYSTEM_SPECS[systemId];
  if (!spec) throw new Error(`Unknown systemId '${systemId}'`);
  const found = resolveFirstRepoFile(repoRoot, spec.noticePaths);
  if (!found) {
    throw new Error(
      `Notice file missing for '${systemId}' (${spec.issue}); checked: ${spec.noticePaths.join(", ")}`,
    );
  }
  const notice = JSON.parse(readFileSync(found.abs, "utf8"));
  assert.equal(notice.schema, "id.license-notice/v1", `${found.rel}: schema must be id.license-notice/v1`);
  assert.equal(notice.commercialUse, true, `${found.rel}: commercialUse must be true`);
  assert.equal(
    FORBIDDEN_LICENSE_RE.test(String(notice.spdx || "")),
    false,
    `${found.rel}: spdx '${notice.spdx}' violates NO-NC/NO-GPL policy`,
  );
  if (spec.forbiddenUpstreamRevision) {
    assert.notEqual(
      String(notice.revision || "").slice(0, spec.forbiddenUpstreamRevision.length),
      spec.forbiddenUpstreamRevision,
      `${found.rel}: must NOT pin LGPL-3.0 revision ${spec.forbiddenUpstreamRevision}`,
    );
  }
  if (spec.requireMplSourceOfferWhenMpl && String(notice.spdx).includes("MPL-2.0")) {
    assert.equal(
      notice.copyleftFamily,
      "weak-mpl2",
      `${found.rel}: MPL-2.0 notice must declare copyleftFamily='weak-mpl2'`,
    );
    const hasOffer =
      (typeof notice.sourceOfferUrl === "string" && notice.sourceOfferUrl.trim().length > 0) ||
      (typeof notice.correspondingSourceNote === "string" &&
        notice.correspondingSourceNote.trim().length > 0);
    assert.equal(
      hasOffer,
      true,
      `${found.rel}: MPL-2.0 notice must provide sourceOfferUrl or correspondingSourceNote`,
    );
  }
  return { ...found, notice };
}

/**
 * Assert Contract #3 compact typed framebuffer invariant (no base64/JSON per pixel).
 */
export function assertCompactTypedFrame(frame, descriptor, label = "frame") {
  assert.ok(frame !== null && typeof frame === "object", `${label}: getFrame() must return an object or typed array`);
  if (ArrayBuffer.isView(frame)) {
    assert.ok(frame.byteLength > 0, `${label}: typed framebuffer must be non-empty`);
    return;
  }
  const typedField = ["rgba", "pixels", "buffer", "data", "cells"].find((k) =>
    ArrayBuffer.isView(frame[k]),
  );
  assert.ok(
    typedField,
    `${label}: getFrame() must expose a compact typed array (rgba/pixels/buffer/data/cells); got keys [${Object.keys(frame).join(", ")}]`,
  );
  const view = frame[typedField];
  assert.ok(view.byteLength > 0, `${label}: frame.${typedField} must be non-empty`);
  assert.notEqual(typeof frame.rgba, "string", `${label}: frame.rgba must not be base64 string`);
  assert.equal(Array.isArray(frame.rgba), false, `${label}: frame.rgba must not be JSON pixel array`);
  if (typedField === "rgba" && typeof frame.width === "number" && typeof frame.height === "number") {
    assert.equal(
      view.length,
      frame.width * frame.height * 4,
      `${label}: rgba length must equal width*height*4 (${frame.width}*${frame.height}*4)`,
    );
    if (descriptor?.limits?.width && descriptor?.limits?.height) {
      assert.ok(
        frame.width >= 1 && frame.width <= descriptor.limits.width,
        `${label}: frame width ${frame.width} must be within 1..${descriptor.limits.width}`,
      );
      assert.ok(
        frame.height >= 1 && frame.height <= descriptor.limits.height,
        `${label}: frame height ${frame.height} must be within 1..${descriptor.limits.height}`,
      );
    }
  }
}
