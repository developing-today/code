import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { defaultRegistry } from "../system-registry.mjs";
import { pokeAdapterMemory } from "../../system/debugger-panel.mjs";

import { createAdapter as createChip8Adapter } from "../adapters/chip8.mjs";
import { createAdapter as createDosAdapter } from "../adapters/dos.mjs";
import { createAdapter as createGbAdapter } from "../adapters/gb.mjs";
import { createAdapter as createGbaAdapter } from "../adapters/gba.mjs";
import { createAdapter as createGenesisAdapter } from "../adapters/genesis.mjs";
import { createAdapter as createGlulxAdapter } from "../adapters/glulx.mjs";
import { createAdapter as createLiko12Adapter } from "../adapters/liko12.mjs";
import { createAdapter as createLowresNxAdapter } from "../adapters/lowres-nx.mjs";
import { createAdapter as createMakecodeAdapter } from "../adapters/makecode-arcade.mjs";
import { createAdapter as createMicrow8Adapter } from "../adapters/microw8.mjs";
import { createAdapter as createN64Adapter } from "../adapters/n64.mjs";
import { createAdapter as createNesAdapter } from "../adapters/nes.mjs";
import { createAdapter as createPico8Adapter } from "../adapters/pico8.mjs";
import { createAdapter as createPsxAdapter } from "../adapters/psx.mjs";
import { createAdapter as createPyxelAdapter } from "../adapters/pyxel.mjs";
import { createAdapter as createSnesAdapter } from "../adapters/snes.mjs";
import { createAdapter as createTic80Adapter } from "../adapters/tic80.mjs";
import { createAdapter as createUxnAdapter } from "../adapters/uxn.mjs";
import { createAdapter as createVircon32Adapter } from "../adapters/vircon32.mjs";
import { createAdapter as createWasm4Adapter } from "../adapters/wasm4.mjs";
import { createAdapter as createZmachineAdapter } from "../adapters/zmachine.mjs";
import { createAdapter as createZztAdapter } from "../adapters/zzt.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixturesDir = path.resolve(here, "../fixtures");

function readFixture(relPath) {
  return new Uint8Array(fs.readFileSync(path.join(fixturesDir, relPath)));
}

const VM_SPECS = [
  {
    systemId: "wasm4",
    factory: () => createWasm4Adapter(),
    fixture: "wasm4/beacon.wasm",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "microw8",
    factory: () => createMicrow8Adapter(),
    fixture: "microw8/beacon.uw8",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "chip8",
    factory: () =>
      createChip8Adapter({
        profileId: "chip8",
        coreWasmBytes: readFixture("chip8/core/chip8_core.wasm"),
      }),
    fixture: "chip8/beacon.ch8",
    offset: 0x0200,
    strictBool: false,
  },
  {
    systemId: "superchip",
    factory: () =>
      createChip8Adapter({
        profileId: "superchip",
        coreWasmBytes: readFixture("chip8/core/chip8_core.wasm"),
      }),
    fixture: "chip8/beacon-schip.sc8",
    offset: 0x0200,
    strictBool: false,
  },
  {
    systemId: "xochip",
    factory: () =>
      createChip8Adapter({
        profileId: "xochip",
        coreWasmBytes: readFixture("chip8/core/chip8_core.wasm"),
      }),
    fixture: "chip8/beacon-xochip.xo8",
    offset: 0x0200,
    strictBool: false,
  },
  {
    systemId: "tic80",
    factory: () =>
      createTic80Adapter({ coreWasmBytes: readFixture("tic80/core/tic80_core.wasm") }),
    fixture: "tic80/beacon.tic",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "pico8",
    factory: () =>
      createPico8Adapter({ coreWasmBytes: readFixture("pico8/core/pico8_core.wasm") }),
    fixture: "pico8/beacon.p8",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "liko12",
    factory: () =>
      createLiko12Adapter({ coreWasmBytes: readFixture("liko12/core/liko12_core.wasm") }),
    fixture: "liko12/scout.lk12",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "pyxel",
    factory: () =>
      createPyxelAdapter({ coreWasmBytes: readFixture("pyxel/core/pyxel_core.wasm") }),
    fixture: "pyxel/beacon.pyxapp",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "lowres-nx",
    factory: () =>
      createLowresNxAdapter({ coreWasmBytes: readFixture("lowres-nx/core/lowres_nx_core.wasm") }),
    fixture: "lowres-nx/starbox.nx",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "uxn",
    factory: () =>
      createUxnAdapter({ coreWasmBytes: readFixture("uxn/core/uxn_core.wasm") }),
    fixture: "uxn/beacon.rom",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "vircon32",
    factory: () =>
      createVircon32Adapter({ coreWasmBytes: readFixture("vircon32/core/vircon32_core.wasm") }),
    fixture: "vircon32/beacon.v32",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "zzt",
    factory: () =>
      createZztAdapter({ coreWasmBytes: readFixture("zzt/core/zzt_core.wasm") }),
    fixture: "zzt/beacon_hall.zzt",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "makecode-arcade",
    factory: () =>
      createMakecodeAdapter({
        coreWasmBytes: readFixture("makecode-arcade/core/makecode_arcade_core.wasm"),
      }),
    fixture: "makecode-arcade/sprite_dash.mkcd",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "zmachine",
    factory: () =>
      createZmachineAdapter({ coreWasmBytes: readFixture("zmachine/core/zmachine_core.wasm") }),
    fixture: "zmachine/beacon.z3",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "glulx",
    factory: () =>
      createGlulxAdapter({ coreWasmBytes: readFixture("glulx/core/glulx_core.wasm") }),
    fixture: "glulx/beacon.gblorb",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "nes",
    factory: () =>
      createNesAdapter({ coreWasmBytes: readFixture("nes/core/nes_core.wasm") }),
    fixture: "nes/homebrew.nes",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "gb",
    factory: () =>
      createGbAdapter({
        systemId: "gb",
        coreWasmBytes: readFixture("gb/core/gb_core.wasm"),
      }),
    fixture: "gb/homebrew.gb",
    offset: 0xc010,
    strictBool: true,
  },
  {
    systemId: "gbc",
    factory: () =>
      createGbAdapter({
        systemId: "gbc",
        coreWasmBytes: readFixture("gb/core/gb_core.wasm"),
      }),
    fixture: "gb/homebrew.gbc",
    offset: 0xc010,
    strictBool: true,
  },
  {
    systemId: "gba",
    factory: () =>
      createGbaAdapter({ coreWasmBytes: readFixture("gba/core/gba_core.wasm") }),
    fixture: "gba/homebrew.gba",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "dos",
    factory: () =>
      createDosAdapter({ coreWasmBytes: readFixture("dos/core/dos_core.wasm") }),
    fixture: "dos/homebrew.com",
    offset: 0x0100,
    strictBool: true,
  },
  {
    systemId: "snes",
    factory: () =>
      createSnesAdapter({ coreWasmBytes: readFixture("snes/core/snes_core.wasm") }),
    fixture: "snes/homebrew.sfc",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "genesis",
    factory: () =>
      createGenesisAdapter({ coreWasmBytes: readFixture("genesis/core/genesis_core.wasm") }),
    fixture: "genesis/homebrew-genesis.gen",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "psx",
    factory: () =>
      createPsxAdapter({ coreWasmBytes: readFixture("psx/core/psx_core.wasm") }),
    fixture: "psx/homebrew.exe",
    offset: 0x0010,
    strictBool: true,
  },
  {
    systemId: "n64",
    factory: () =>
      createN64Adapter({ coreWasmBytes: readFixture("n64/core/n64_core.wasm") }),
    fixture: "n64/homebrew.z64",
    offset: 0x0010,
    strictBool: true,
  },
];

function isWriteOk(res, strictBool) {
  return strictBool ? res === true : res === true || res?.ok === true;
}

function isWriteRejected(res, strictBool) {
  return strictBool ? res === false : res === false || res?.ok === false;
}

test("R7 G5 coverage: VM_SPECS covers all 25 registered cartridge systems (oracle: system-registry.mjs)", () => {
  const registered = defaultRegistry
    .list()
    .map((s) => s.systemId)
    .sort();
  const covered = VM_SPECS.map((s) => s.systemId).sort();
  assert.equal(registered.length, 25);
  assert.deepEqual(covered, registered);
});

for (const spec of VM_SPECS) {
  test(`R7 G5 live memory poke writeMemory/readMemory round-trip and bounds for ${spec.systemId} (oracle: Area 6 live memory poke)`, async () => {
    const adapter = spec.factory();
    assert.equal(
      typeof adapter.writeMemory,
      "function",
      `${spec.systemId} adapter must expose writeMemory(offset, byte)`,
    );

    // Unloaded state must fail closed without throwing
    const unloadedRes = adapter.writeMemory(spec.offset, 0x42);
    assert.ok(
      isWriteRejected(unloadedRes, spec.strictBool),
      `${spec.systemId}: unloaded writeMemory must fail closed (got ${JSON.stringify(unloadedRes)})`,
    );

    // Load real positive fixture ROM and run one frame
    const romBytes = readFixture(spec.fixture);
    const loadRes = await adapter.load(romBytes);
    assert.equal(
      loadRes?.ok,
      true,
      `${spec.systemId}: failed to load fixture ${spec.fixture}: ${JSON.stringify(loadRes)}`,
    );
    adapter.runFrame();

    const dbg = adapter.getDebugState();
    const memorySize = dbg?.memorySize ?? 0;
    assert.ok(
      memorySize > spec.offset,
      `${spec.systemId}: expected memorySize > ${spec.offset}, got ${memorySize}`,
    );

    // Read original byte, mutate via writeMemory, read back and confirm exact mutation
    const origSlice = adapter.readMemory(spec.offset, 1);
    assert.equal(origSlice.length, 1, `${spec.systemId}: readMemory(${spec.offset}, 1) must return 1 byte`);
    const origByte = origSlice[0];
    const newByte = (origByte ^ 0x5a) & 0xff;

    const writeRes = adapter.writeMemory(spec.offset, newByte);
    assert.ok(
      isWriteOk(writeRes, spec.strictBool),
      `${spec.systemId}: writeMemory(0x${spec.offset.toString(16)}, 0x${newByte.toString(16)}) must succeed (got ${JSON.stringify(writeRes)})`,
    );
    const afterWrite = adapter.readMemory(spec.offset, 1);
    assert.equal(
      afterWrite[0],
      newByte,
      `${spec.systemId}: readMemory must reflect live mutated byte 0x${newByte.toString(16)}`,
    );

    // Verify debugger-panel.mjs pokeAdapterMemory integration
    const pokeByte = (newByte ^ 0xa5) & 0xff;
    const pokeRes = pokeAdapterMemory(
      adapter,
      `0x${spec.offset.toString(16)}`,
      `0x${pokeByte.toString(16)}`,
      memorySize,
    );
    assert.equal(
      pokeRes.ok,
      true,
      `${spec.systemId}: pokeAdapterMemory must succeed: ${JSON.stringify(pokeRes)}`,
    );
    assert.equal(
      adapter.readMemory(spec.offset, 1)[0],
      pokeByte,
      `${spec.systemId}: readMemory must reflect pokeAdapterMemory byte 0x${pokeByte.toString(16)}`,
    );

    // Verify out-of-bounds, negative, non-finite, and non-integer inputs fail closed without throwing
    const badOffsets = [-1, memorySize, memorySize + 64, NaN, Infinity, -Infinity, 1.5];
    for (const badOff of badOffsets) {
      const r = adapter.writeMemory(badOff, 0x77);
      assert.ok(
        isWriteRejected(r, spec.strictBool),
        `${spec.systemId}: writeMemory(${String(badOff)}, 0x77) must fail closed (got ${JSON.stringify(r)})`,
      );
    }
    for (const badByte of [NaN, Infinity, -Infinity, 1.5]) {
      const r = adapter.writeMemory(spec.offset, badByte);
      assert.ok(
        isWriteRejected(r, spec.strictBool),
        `${spec.systemId}: writeMemory(offset, ${String(badByte)}) must fail closed (got ${JSON.stringify(r)})`,
      );
    }

    // Confirm no corruption occurred from rejected writes
    assert.equal(
      adapter.readMemory(spec.offset, 1)[0],
      pokeByte,
      `${spec.systemId}: failed writes must not corrupt previously poked byte`,
    );
  });
}
