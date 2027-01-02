// The release build compiles the authoritative Roc simulation once.
// Tests that exercise only the catalog need no generated assets.
import launchpad, { PublicLaunchpad as Catalog } from "./public";
import live from "../built/try/live/driftline.wasm";
import garden from "../built/try/garden/rules.wasm";
import compiled from "../built/try/realms/realm.wasm";

import { runServices } from "./run-evidence.mjs";
import catalog from "../built/try/player/catalog.json";
import wake from "../built/try/player/apps/aurora-reach-web.wasm";
import core0 from "../built/try/player/apps/asteroids-web.wasm";
import core1 from "../built/try/player/apps/space-invaders-web.wasm";
import core2 from "../built/try/player/apps/trio-drop-web.wasm";
import core3 from "../built/try/player/apps/bricks-web.wasm";
import core4 from "../built/try/player/apps/yacht-web.wasm";
import core5 from "../built/try/player/apps/pacifism-web.wasm";

// 20 zero-import clean-room Zig WASM cores covering 23/25 cartridge VM profiles.
import chip8Core from "../platforms/fixtures/chip8/core/chip8_core.wasm";
import dosCore from "../platforms/fixtures/dos/core/dos_core.wasm";
import gbCore from "../platforms/fixtures/gb/core/gb_core.wasm";
import gbaCore from "../platforms/fixtures/gba/core/gba_core.wasm";
import genesisCore from "../platforms/fixtures/genesis/core/genesis_core.wasm";
import glulxCore from "../platforms/fixtures/glulx/core/glulx_core.wasm";
import liko12Core from "../platforms/fixtures/liko12/core/liko12_core.wasm";
import lowresNxCore from "../platforms/fixtures/lowres-nx/core/lowres_nx_core.wasm";
import makecodeArcadeCore from "../platforms/fixtures/makecode-arcade/core/makecode_arcade_core.wasm";
import n64Core from "../platforms/fixtures/n64/core/n64_core.wasm";
import nesCore from "../platforms/fixtures/nes/core/nes_core.wasm";
import pico8Core from "../platforms/fixtures/pico8/core/pico8_core.wasm";
import psxCore from "../platforms/fixtures/psx/core/psx_core.wasm";
import pyxelCore from "../platforms/fixtures/pyxel/core/pyxel_core.wasm";
import snesCore from "../platforms/fixtures/snes/core/snes_core.wasm";
import tic80Core from "../platforms/fixtures/tic80/core/tic80_core.wasm";
import uxnCore from "../platforms/fixtures/uxn/core/uxn_core.wasm";
import vircon32Core from "../platforms/fixtures/vircon32/core/vircon32_core.wasm";
import zmachineCore from "../platforms/fixtures/zmachine/core/zmachine_core.wasm";
import zztCore from "../platforms/fixtures/zzt/core/zzt_core.wasm";
// Deployed engines retained for recordings pinned to those exact bytes.
import previousZztCore from "./historical/zzt-5452a1a5.wasm";
import previousLiko12Core from "./historical/liko12-f8bf4850.wasm";
import diskOsLiko12Core from "./historical/liko12-330df629.wasm";

export const VM_CORE_MODULES: Readonly<Record<string, WebAssembly.Module>> = Object.freeze({
  chip8: chip8Core,
  superchip: chip8Core,
  xochip: chip8Core,
  dos: dosCore,
  gb: gbCore,
  gbc: gbCore,
  gba: gbaCore,
  genesis: genesisCore,
  glulx: glulxCore,
  liko12: liko12Core,
  "lowres-nx": lowresNxCore,
  "makecode-arcade": makecodeArcadeCore,
  n64: n64Core,
  nes: nesCore,
  pico8: pico8Core,
  psx: psxCore,
  pyxel: pyxelCore,
  snes: snesCore,
  tic80: tic80Core,
  uxn: uxnCore,
  vircon32: vircon32Core,
  zmachine: zmachineCore,
  zzt: zztCore,
  "zzt-5452a1a5": previousZztCore,
  "liko12-f8bf4850": previousLiko12Core,
  "liko12-330df629": diskOsLiko12Core,
});

const modules = new Map<string, WebAssembly.Module>([
  ["asteroids", core0],
  ["space-invaders", core1],
  ["trio-drop", core2],
  ["bricks", core3],
  ["yacht", core4],
  ["pacifism", core5],
]);

export const ROC_CATALOG_SHA256: Readonly<Record<string, string>> = Object.freeze(
  Object.fromEntries(
    catalog
      .filter((entry) => entry && typeof entry.id === "string" && /^[0-9a-f]{64}$/.test(entry.wasmSha256 ?? ""))
      .map((entry) => [entry.id, entry.wasmSha256]),
  ),
);

function withVerification(state: DurableObjectState, env: ConstructorParameters<typeof Catalog>[1]) {
  if (state.id.toString() !== env.STORE.idFromName("catalog").toString()) return env;
  const validators = Object.fromEntries(
    [...modules].map(([appId, module]) => {
      const hash = catalog.find((entry) => entry.id === appId)?.wasmSha256;
      if (!hash || !/^[0-9a-f]{64}$/.test(hash)) throw Error("Missing validator for " + appId);
      return [
        appId,
        { module, buildSha256: hash, validatorSha256: hash, revision: env.VERSION, abi: "id.roc-web-wasm/v1" },
      ];
    }),
  );
  return {
    ...env,
    RUN_SERVICES: runServices(state.storage, env.PACKAGES, env.RUN_ISSUER_ORIGIN),
    RUN_VALIDATORS: validators,
    ROC_CATALOG_SHA256,
    VM_CORE_MODULES,
    // Aurora Reach hosts several games. Wake Rush has its own controls and
    // rules, so do not register this guest as a generic transcript validator.
    WAKE_VALIDATOR: {
      module: wake,
      buildSha256: catalog.find((entry) => entry.id === "aurora-reach")?.wasmSha256,
      revision: env.VERSION,
    },
  };
}

export class PublicLaunchpad extends Catalog {
  constructor(state: DurableObjectState, env: ConstructorParameters<typeof Catalog>[1]) {
    super(state, withVerification(state, env));
  }

  liveModule = live;
  realmModule = compiled;
  gardenModule = garden;
  vmCoreModules = VM_CORE_MODULES;
}

export { SuperWorld } from "../super/world.mjs";
export { CurrencyLedger } from "./payments/currency-ledger.mjs";
export default launchpad;
