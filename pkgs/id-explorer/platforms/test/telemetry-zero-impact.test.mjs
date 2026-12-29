import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { sha256Hex } from "../sha256.mjs";
import { BUILTIN_SYSTEMS, defaultRegistry } from "../system-registry.mjs";
import { ALLOWED_DIAGNOSTIC_KEYS } from "../adapter-contract.mjs";
import {
  TELEMETRY_SCHEMA,
  MAX_TELEMETRY_EVENTS,
  decodeTelemetryKind,
  decodeTelemetryValue64,
  normalizeTelemetryEvent,
  parseTelemetryTraceLine,
  extractTraceTelemetryEvents,
  collectAdapterTelemetryEvents,
} from "../vm-telemetry.mjs";
import { createWasm4Adapter } from "../adapters/wasm4.mjs";
import { createMicrow8Adapter } from "../adapters/microw8.mjs";
import { createChip8Adapter } from "../adapters/chip8.mjs";
import { createTic80Adapter } from "../adapters/tic80.mjs";
import { createPico8Adapter } from "../adapters/pico8.mjs";
import { createLiko12Adapter } from "../adapters/liko12.mjs";
import { createPyxelAdapter } from "../adapters/pyxel.mjs";
import { createLowresNxAdapter } from "../adapters/lowres-nx.mjs";
import { createUxnAdapter } from "../adapters/uxn.mjs";
import { createVircon32Adapter } from "../adapters/vircon32.mjs";
import { createZztAdapter } from "../adapters/zzt.mjs";
import { createMakeCodeArcadeAdapter } from "../adapters/makecode-arcade.mjs";
import { createZmachineAdapter } from "../adapters/zmachine.mjs";
import { createGlulxAdapter } from "../adapters/glulx.mjs";
import { createNesAdapter } from "../adapters/nes.mjs";
import { createGbAdapter, createGbcAdapter } from "../adapters/gb.mjs";
import { createGbaAdapter, GBA_MAX_BUS_READ_BYTES } from "../adapters/gba.mjs";
import { createDosAdapter } from "../adapters/dos.mjs";
import { createSnesAdapter } from "../adapters/snes.mjs";
import { createGenesisAdapter } from "../adapters/genesis.mjs";
import { createPsxAdapter } from "../adapters/psx.mjs";
import { createN64Adapter } from "../adapters/n64.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(__dirname, "../fixtures");
const TEXT_ENCODER = new TextEncoder();
const ALLOWED_DIAG_SET = new Set(ALLOWED_DIAGNOSTIC_KEYS);

const moduleCache = new Map();
function loadCoreModule(relPath) {
  if (!relPath) return null;
  if (!moduleCache.has(relPath)) {
    const bytes = fs.readFileSync(path.join(FIXTURES_DIR, relPath));
    moduleCache.set(relPath, new WebAssembly.Module(bytes));
  }
  return moduleCache.get(relPath);
}

const ALL_25_VM_SPECS = [
  {
    systemId: "wasm4",
    coreRel: null,
    romRel: "wasm4/counter-save.wasm",
    make: () => createWasm4Adapter(),
  },
  {
    systemId: "microw8",
    coreRel: null,
    romRel: "microw8/beacon.uw8",
    make: () => createMicrow8Adapter(),
  },
  {
    systemId: "chip8",
    coreRel: "chip8/core/chip8_core.wasm",
    romRel: "chip8/beacon.ch8",
    needsResume: true,
    make: (m) => createChip8Adapter({ coreWasmModule: m }),
  },
  {
    systemId: "superchip",
    coreRel: "chip8/core/chip8_core.wasm",
    romRel: "chip8/beacon-schip.sc8",
    needsResume: true,
    make: (m) =>
      createChip8Adapter({
        descriptor: defaultRegistry.get("superchip"),
        profileId: "superchip",
        coreWasmModule: m,
      }),
  },
  {
    systemId: "xochip",
    coreRel: "chip8/core/chip8_core.wasm",
    romRel: "chip8/beacon-xochip.xo8",
    needsResume: true,
    make: (m) =>
      createChip8Adapter({
        descriptor: defaultRegistry.get("xochip"),
        profileId: "xochip",
        coreWasmModule: m,
      }),
  },
  {
    systemId: "tic80",
    coreRel: "tic80/core/tic80_core.wasm",
    romRel: "tic80/beacon.tic",
    make: (m) => createTic80Adapter({ coreWasmModule: m }),
  },
  {
    systemId: "pico8",
    coreRel: "pico8/core/pico8_core.wasm",
    romRel: "pico8/beacon.p8",
    make: (m) => createPico8Adapter({ coreWasmModule: m }),
  },
  {
    systemId: "liko12",
    coreRel: "liko12/core/liko12_core.wasm",
    romRel: "liko12/scout.lk12",
    make: (m) => createLiko12Adapter({ coreWasmModule: m }),
  },
  {
    systemId: "pyxel",
    coreRel: "pyxel/core/pyxel_core.wasm",
    romRel: "pyxel/beacon.pyxapp",
    make: (m) => createPyxelAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "lowres-nx",
    coreRel: "lowres-nx/core/lowres_nx_core.wasm",
    romRel: "lowres-nx/starbox.nx",
    make: (m) => createLowresNxAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "uxn",
    coreRel: "uxn/core/uxn_core.wasm",
    romRel: "uxn/beacon.rom",
    make: (m) => createUxnAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "vircon32",
    coreRel: "vircon32/core/vircon32_core.wasm",
    romRel: "vircon32/beacon.v32",
    make: (m) => createVircon32Adapter({ coreWasmModule: m }),
  },
  {
    systemId: "zzt",
    coreRel: "zzt/core/zzt_core.wasm",
    romRel: "zzt/beacon_hall.zzt",
    make: (m) => createZztAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "makecode-arcade",
    coreRel: "makecode-arcade/core/makecode_arcade_core.wasm",
    romRel: "makecode-arcade/sprite_dash.mkcd",
    make: (m) => createMakeCodeArcadeAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "zmachine",
    coreRel: "zmachine/core/zmachine_core.wasm",
    romRel: "zmachine/beacon.z3",
    make: (m) => createZmachineAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "glulx",
    coreRel: "glulx/core/glulx_core.wasm",
    romRel: "glulx/beacon.ulx",
    make: (m) => createGlulxAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "nes",
    coreRel: "nes/core/nes_core.wasm",
    romRel: "nes/homebrew.nes",
    make: (m) => createNesAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "gb",
    coreRel: "gb/core/gb_core.wasm",
    romRel: "gb/homebrew.gb",
    make: (m) => createGbAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "gbc",
    coreRel: "gb/core/gb_core.wasm",
    romRel: "gb/homebrew.gbc",
    make: (m) => createGbcAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "gba",
    coreRel: "gba/core/gba_core.wasm",
    romRel: "gba/homebrew.gba",
    make: (m) => createGbaAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "dos",
    coreRel: "dos/core/dos_core.wasm",
    romRel: "dos/homebrew.com",
    make: (m) => createDosAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "snes",
    coreRel: "snes/core/snes_core.wasm",
    romRel: "snes/homebrew.sfc",
    make: (m) => createSnesAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "genesis",
    coreRel: "genesis/core/genesis_core.wasm",
    romRel: "genesis/homebrew-genesis.gen",
    make: (m) => createGenesisAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "psx",
    coreRel: "psx/core/psx_core.wasm",
    romRel: "psx/homebrew.exe",
    make: (m) => createPsxAdapter({ coreWasmModule: m }),
  },
  {
    systemId: "n64",
    coreRel: "n64/core/n64_core.wasm",
    romRel: "n64/homebrew.z64",
    make: (m) => createN64Adapter({ coreWasmModule: m }),
  },
];

function encodeUleb128(n) {
  const out = [];
  let v = n >>> 0;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return out;
}

function encodeSleb128(n) {
  const out = [];
  let v = n | 0;
  let more = true;
  while (more) {
    let b = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
      more = false;
    } else {
      b |= 0x80;
    }
    out.push(b);
  }
  return out;
}

function encodeStr(s) {
  const bytes = TEXT_ENCODER.encode(s);
  return [...encodeUleb128(bytes.length), ...bytes];
}

function encodeSection(id, body) {
  return [id, ...encodeUleb128(body.length), ...body];
}

/**
 * Build a minimal valid WASM-4 or MicroW8 cartridge that imports `env.memory`
 * and `env.id_telemetry_v1(i32, i32, i32, i32, i32) -> ()`, calling it from
 * `start()` and `update()` / `upd()`.
 */
function buildOptInTelemetryWasm({ updateExportName = "update", emitCallsPerUpdate = 1, maxPages = 1 }) {
  const typeSec = encodeSection(1, [
    2,
    0x60, 5, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0,
    0x60, 0, 0,
  ]);
  const importSec = encodeSection(2, [
    2,
    ...encodeStr("env"), ...encodeStr("memory"), 0x02, 0x01, 1, maxPages,
    ...encodeStr("env"), ...encodeStr("id_telemetry_v1"), 0x00, 0,
  ]);
  const funcSec = encodeSection(3, [2, 1, 1]);
  const exportSec = encodeSection(7, [
    2,
    ...encodeStr("start"), 0x00, 1,
    ...encodeStr(updateExportName), 0x00, 2,
  ]);
  const startInstrs = [
    0x41, ...encodeSleb128(1),
    0x41, ...encodeSleb128(0),
    0x41, ...encodeSleb128(1),
    0x41, ...encodeSleb128(0),
    0x41, ...encodeSleb128(7),
    0x10, 0,
    0x0b,
  ];
  const startBody = [0, ...startInstrs];

  const updInstrs = [];
  for (let i = 0; i < emitCallsPerUpdate; i++) {
    updInstrs.push(
      0x41, ...encodeSleb128(0),
      0x41, ...encodeSleb128(2),
      0x41, ...encodeSleb128(12345 + i),
      0x41, ...encodeSleb128(0),
      0x41, ...encodeSleb128(9),
      0x10, 0,
    );
  }
  updInstrs.push(0x0b);
  const updBody = [0, ...updInstrs];

  const codeSec = encodeSection(10, [
    2,
    ...encodeUleb128(startBody.length), ...startBody,
    ...encodeUleb128(updBody.length), ...updBody,
  ]);

  return new Uint8Array([
    0x00, 0x61, 0x73, 0x6d,
    0x01, 0x00, 0x00, 0x00,
    ...typeSec,
    ...importSec,
    ...funcSec,
    ...exportSec,
    ...codeSec,
  ]);
}

/**
 * Build a minimal Uxn ROM that writes a score telemetry event to device ports
 * 0xF0..0xFF and triggers commit via port 0xFF (`DEO 0xFF`).
 */
function buildUxnTelemetryRom() {
  const code = [];
  const deoByte = (port, val) => {
    code.push(0x80, val & 0xff, 0x80, port & 0xff, 0x17);
  };
  deoByte(0xf0, 0); // kind = 0 ("score")
  deoByte(0xf1, 0x03); // flags = 3
  deoByte(0xf2, 0x00); // boardId hi
  deoByte(0xf3, 0x05); // boardId lo -> 5
  deoByte(0xf4, 0x00);
  deoByte(0xf5, 0x00);
  deoByte(0xf6, 0x01);
  deoByte(0xf7, 0xf4);
  deoByte(0xf8, 0x00);
  deoByte(0xf9, 0x00);
  deoByte(0xfa, 0x00);
  deoByte(0xfb, 0x00);
  deoByte(0xfc, 0x00);
  deoByte(0xfd, 0x2a);
  deoByte(0xfe, 0x07);
  deoByte(0xff, 0x01);
  code.push(0x00); // BRK
  return new Uint8Array(code);
}

test("Option 3 pure helpers decode kinds, 64-bit signed values, reject floats, and parse @IDTV1 trace lines fail-closed (oracle: id.vm-telemetry/v1)", () => {
  assert.equal(TELEMETRY_SCHEMA, "id.vm-telemetry/v1");
  assert.equal(decodeTelemetryKind(0), "score");
  assert.equal(decodeTelemetryKind(4), "match");
  assert.equal(decodeTelemetryKind(5), null);
  assert.equal(decodeTelemetryKind("finish"), "finish");
  assert.equal(decodeTelemetryKind("unknown"), null);

  assert.equal(decodeTelemetryValue64(500, 0), 500);
  assert.equal(decodeTelemetryValue64(0xffffffff, -1), -1);
  assert.equal(decodeTelemetryValue64(0, 1), 4294967296);

  // Strict safe-integer validation in normalizeTelemetryEvent (reject floats, normalize -0)
  assert.equal(normalizeTelemetryEvent({ kind: "score", boardId: 1.5, value: 10 }), null);
  assert.equal(normalizeTelemetryEvent({ kind: "score", boardId: 0, value: 10, frame: 2.9 }), null);
  assert.equal(normalizeTelemetryEvent({ kind: "score", boardId: 0, value: 10, aux1: 0.5 }), null);
  assert.equal(normalizeTelemetryEvent({ kind: "score", boardId: 0, value: 10, aux2: -1.1 }), null);
  assert.equal(normalizeTelemetryEvent({ kind: "score", boardId: 0, value: 10, flags: 1.2 }), null);
  const normZero = normalizeTelemetryEvent({ kind: "score", boardId: -0, value: -0, frame: -0, aux1: -0 });
  assert.ok(normZero);
  assert.equal(Object.is(normZero.value, 0), true);
  assert.equal(Object.is(normZero.frame, 0), true);
  assert.equal(Object.is(normZero.boardId, 0), true);
  assert.equal(Object.is(normZero.aux1, 0), true);

  const ev = parseTelemetryTraceLine("@IDTV1:score,2,1500,42,-3,1,120");
  assert.deepEqual(ev, {
    frame: 120,
    kind: "score",
    boardId: 2,
    value: 1500,
    aux1: 42,
    aux2: -3,
    flags: 1,
  });

  // Fail-closed on oversized, unknown kind, non-integer, or malformed lines
  assert.equal(parseTelemetryTraceLine("@IDTV1:" + "0".repeat(300)), null);
  assert.equal(parseTelemetryTraceLine("@IDTV1:bogus,0,100"), null);
  assert.equal(parseTelemetryTraceLine("@IDTV1:score,0,12.5"), null);
  assert.equal(parseTelemetryTraceLine("regular trace line"), null);

  const extracted = extractTraceTelemetryEvents(
    ["boot ok", "@IDTV1:level,0,2", "@IDTV1:finish,1,42000,14000", "bad line"],
    { defaultFrame: 99 },
  );
  assert.equal(extracted.length, 2);
  assert.equal(extracted[0].kind, "level");
  assert.equal(extracted[0].frame, 99);
  assert.equal(extracted[1].kind, "finish");
  assert.equal(extracted[1].value, 42000);
  assert.equal(extracted[1].aux1, 14000);
});

test("Option 3 WASM-4: opt-in env.id_telemetry_v1 works and existing ROMs have guaranteed zero impact (oracle: wasm4.mjs)", () => {
  const existingBytes = fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm"));
  const w4Existing = createWasm4Adapter();
  assert.equal(w4Existing.load(existingBytes).ok, true);
  w4Existing.keyDown("z");
  w4Existing.runFrame();
  w4Existing.keyUp("z");
  w4Existing.runFrame();
  assert.equal(w4Existing.getTelemetryEvents().length, 0);
  assert.equal(w4Existing.getDiagnostics().frameCount, 2);

  const optInRom = buildOptInTelemetryWasm({ updateExportName: "update", emitCallsPerUpdate: 2, maxPages: 1 });
  const w4OptIn = createWasm4Adapter();
  assert.equal(w4OptIn.validate(optInRom).ok, true);
  assert.equal(w4OptIn.load(optInRom).ok, true);
  assert.equal(w4OptIn.getTelemetryEvents().length, 1);
  assert.equal(w4OptIn.getTelemetryEvents()[0].kind, "level");
  assert.equal(w4OptIn.getTelemetryEvents()[0].aux1, 7);

  for (let i = 0; i < 40; i++) w4OptIn.runFrame();
  const events = w4OptIn.getTelemetryEvents();
  assert.equal(events.length, MAX_TELEMETRY_EVENTS);
  assert.equal(events[1].kind, "score");
  assert.equal(events[1].boardId, 2);
  assert.equal(events[1].value, 12345);
});

test("Option 3 MicroW8: opt-in env.id_telemetry_v1 works and existing beacon.uw8 has zero impact (oracle: microw8.mjs)", () => {
  const beaconBytes = fs.readFileSync(path.join(FIXTURES_DIR, "microw8/beacon.uw8"));
  const mwExisting = createMicrow8Adapter();
  assert.equal(mwExisting.load(beaconBytes).ok, true);
  mwExisting.runFrame();
  mwExisting.runFrame();
  assert.equal(mwExisting.getTelemetryEvents().length, 0);

  const optInRom = buildOptInTelemetryWasm({ updateExportName: "upd", emitCallsPerUpdate: 1, maxPages: 4 });
  const mwOptIn = createMicrow8Adapter();
  assert.equal(mwOptIn.validate(optInRom).ok, true);
  assert.equal(mwOptIn.load(optInRom).ok, true);
  mwOptIn.runFrame();
  mwOptIn.runFrame();
  const evs = mwOptIn.getTelemetryEvents();
  assert.equal(evs.length, 3);
  assert.equal(evs[0].kind, "level");
  assert.equal(evs[1].kind, "score");
  assert.equal(evs[1].frame, 0);
  assert.equal(evs[2].frame, 1);
});

test("Option 3 Uxn: port 0xF0..0xFF stays default-denied on unmodified ROMs, records telemetry ONLY when opted in, and resets telemetryOptIn on eject() (oracle: deny-probe.rom & uxn_core.wasm)", () => {
  const uxnCore = loadCoreModule("uxn/core/uxn_core.wasm");

  // 1. Existing deny-probe.rom MUST have exact denials.total === 16 & reserved-0xf0 === 2 by default
  const denyRom = fs.readFileSync(path.join(FIXTURES_DIR, "uxn/deny-probe.rom"));
  const uxnDeny = createUxnAdapter({ coreWasmModule: uxnCore });
  assert.equal(uxnDeny.load(denyRom).ok, true);
  uxnDeny.runFrame();
  const denySummary = uxnDeny.getDeviceDenials();
  assert.equal(denySummary.total, 16);
  assert.equal(denySummary.byDevice["reserved-0xf0"], 2);
  assert.equal(uxnDeny.getTelemetryEvents().length, 0);

  // 2. Telemetry ROM WITHOUT opt-in: port 0xF0..0xFF writes are denied, 0 telemetry events
  const telRom = buildUxnTelemetryRom();
  const uxnNoOpt = createUxnAdapter({ coreWasmModule: uxnCore });
  assert.equal(uxnNoOpt.load(telRom).ok, true);
  uxnNoOpt.runFrame();
  assert.ok(uxnNoOpt.getDeviceDenials().byDevice["reserved-0xf0"] > 0);
  assert.equal(uxnNoOpt.getTelemetryEvents().length, 0);

  // 3. Telemetry ROM WITH opt-in ({ enableTelemetry: true }): 0 denials on 0xF0, exact event decoded
  const uxnOpt = createUxnAdapter({ coreWasmModule: uxnCore });
  assert.equal(uxnOpt.load(telRom, { enableTelemetry: true }).ok, true);
  uxnOpt.runFrame();
  assert.equal(uxnOpt.getDeviceDenials().byDevice["reserved-0xf0"] ?? 0, 0);
  const evs = uxnOpt.getTelemetryEvents();
  assert.equal(evs.length, 1);
  assert.deepEqual(evs[0], {
    frame: 0,
    kind: "score",
    boardId: 5,
    value: 500,
    aux1: 42,
    aux2: 7,
    flags: 3,
  });

  // 4. eject() hygiene: after eject(), default load(denyRom) restores full default denials & 0 telemetry
  uxnOpt.eject();
  assert.equal(uxnOpt.load(denyRom).ok, true);
  uxnOpt.runFrame();
  const postEjectDenials = uxnOpt.getDeviceDenials();
  assert.equal(postEjectDenials.total, 16);
  assert.equal(postEjectDenials.byDevice["reserved-0xf0"], 2);
  assert.equal(uxnOpt.getTelemetryEvents().length, 0);
});

test("Option 3 Fantasy Console read-only @IDTV1 trace extraction never mutates VM state (oracle: pico8.mjs)", () => {
  const picoCore = loadCoreModule("pico8/core/pico8_core.wasm");
  const cartSrc = TEXT_ENCODER.encode(
    "pico-8 cartridge // http://www.pico-8.com\nversion 41\n__lua__\nscore=0\nfunction _update()\n score+=10\n printh('@IDTV1:score,0,'..score)\nend\nfunction _draw()\n cls(1)\nend\n",
  );
  const p8 = createPico8Adapter({ coreWasmModule: picoCore });
  assert.equal(p8.load(cartSrc).ok, true);
  p8.runFrame();
  p8.runFrame();
  const beforeFb = sha256Hex(p8.getFrame().rgba);
  const beforeDiag = JSON.stringify(p8.getDiagnostics());

  const events = collectAdapterTelemetryEvents(p8);
  assert.equal(events.length, 2);
  assert.equal(events[0].kind, "score");
  assert.equal(events[0].value, 10);
  assert.equal(events[1].value, 20);

  assert.equal(sha256Hex(p8.getFrame().rgba), beforeFb);
  assert.equal(JSON.stringify(p8.getDiagnostics()), beforeDiag);
});

test("All 20 Zig WASM cores: 0 imports, plaza_abi_version() === 1, uxn state len === 152448, and precompiled { coreWasmModule } + resetSameRom() lifecycle (oracle: F2/F5 contract)", () => {
  // Dynamically discover every *_core.wasm under fixtures/*/core/
  const discoveredCores = [];
  for (const entry of fs.readdirSync(FIXTURES_DIR, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const coreDir = path.join(FIXTURES_DIR, entry.name, "core");
    if (!fs.existsSync(coreDir)) continue;
    for (const f of fs.readdirSync(coreDir)) {
      if (f.endsWith("_core.wasm")) {
        discoveredCores.push(path.join(entry.name, "core", f));
      }
    }
  }
  discoveredCores.sort();
  assert.equal(discoveredCores.length, 20, `expected 20 Zig WASM cores, found ${discoveredCores.length}`);

  for (const coreRel of discoveredCores) {
    const mod = loadCoreModule(coreRel);
    assert.equal(
      WebAssembly.Module.imports(mod).length,
      0,
      `${coreRel}: Zig WASM core must have 0 imports`,
    );
    const inst = new WebAssembly.Instance(mod, {});
    assert.equal(
      typeof inst.exports.plaza_abi_version,
      "function",
      `${coreRel}: must export plaza_abi_version()`,
    );
    assert.equal(
      inst.exports.plaza_abi_version(),
      1,
      `${coreRel}: plaza_abi_version() must equal 1`,
    );
    if (coreRel === "uxn/core/uxn_core.wasm") {
      assert.equal(
        inst.exports.uxn_get_state_len(),
        152448,
        "uxn_get_state_len() must equal 152448",
      );
    }
  }

  // Exercise every Zig-backed adapter (all 23 Zig profiles across all 20 cores) with { coreWasmModule } + resetSameRom()
  for (const spec of ALL_25_VM_SPECS) {
    if (!spec.coreRel) continue;
    const mod = loadCoreModule(spec.coreRel);
    const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, spec.romRel));
    const adapter = spec.make(mod);
    const loadRes = adapter.load(romBytes);
    assert.equal(loadRes.ok, true, `${spec.systemId}: load failed: ${loadRes.reason || loadRes.code}`);
    if (spec.needsResume && typeof adapter.resume === "function") adapter.resume();
    assert.equal(adapter.runFrame().ok, true, `${spec.systemId}: first runFrame failed`);
    const resetRes = adapter.resetSameRom();
    assert.equal(resetRes.ok, true, `${spec.systemId}: resetSameRom failed: ${resetRes.reason || resetRes.code}`);
    if (spec.needsResume && typeof adapter.resume === "function") adapter.resume();
    assert.equal(adapter.runFrame().ok, true, `${spec.systemId}: post-reset runFrame failed`);
  }

  // Explicitly test DOS adapter with load(rom, { coreWasmModule }) -> runFrame() -> resetSameRom() -> runFrame()
  const dosMod = loadCoreModule("dos/core/dos_core.wasm");
  const dosRom = fs.readFileSync(path.join(FIXTURES_DIR, "dos/homebrew.com"));
  const dosAdapter = createDosAdapter();
  assert.equal(dosAdapter.load(dosRom, { coreWasmModule: dosMod }).ok, true);
  assert.equal(dosAdapter.runFrame().ok, true);
  const dosReset = dosAdapter.resetSameRom();
  assert.equal(dosReset.ok, true, `dos load(rom, { coreWasmModule }) resetSameRom failed: ${dosReset.reason || dosReset.code}`);
  assert.equal(dosAdapter.runFrame().ok, true);
});

test("All 25/25 BUILTIN_SYSTEMS profiles: bit-exact framebuffer SHA-256 & state SHA-256 zero-impact across default vs { enableTelemetry: false }, 0 telemetry events, and ALLOWED_DIAGNOSTIC_KEYS intact (oracle: Option 3 zero-impact guarantee)", () => {
  assert.equal(ALL_25_VM_SPECS.length, 25);
  const builtinIds = BUILTIN_SYSTEMS.map((s) => s.systemId).sort();
  const specIds = ALL_25_VM_SPECS.map((s) => s.systemId).sort();
  assert.deepEqual(specIds, builtinIds, "ALL_25_VM_SPECS must cover every BUILTIN_SYSTEMS profile exactly");

  for (const spec of ALL_25_VM_SPECS) {
    const mod = loadCoreModule(spec.coreRel);
    const romBytes = fs.readFileSync(path.join(FIXTURES_DIR, spec.romRel));

    const adapterA = spec.make(mod);
    const adapterB = spec.make(mod);

    assert.equal(adapterA.load(romBytes).ok, true, `${spec.systemId}: default load failed`);
    assert.equal(
      adapterB.load(romBytes, { enableTelemetry: false }).ok,
      true,
      `${spec.systemId}: enableTelemetry:false load failed`,
    );

    if (spec.needsResume) {
      adapterA.resume();
      adapterB.resume();
    }

    for (let i = 0; i < 3; i++) {
      assert.equal(adapterA.runFrame().ok, true, `${spec.systemId}: adapterA frame ${i}`);
      assert.equal(adapterB.runFrame().ok, true, `${spec.systemId}: adapterB frame ${i}`);
    }

    const frameA = adapterA.getFrame();
    const frameB = adapterB.getFrame();
    assert.ok(frameA.rgba instanceof Uint8Array && frameA.rgba.length > 0, `${spec.systemId}: frameA rgba`);
    assert.ok(frameB.rgba instanceof Uint8Array && frameB.rgba.length > 0, `${spec.systemId}: frameB rgba`);
    const fbA = sha256Hex(frameA.rgba);
    const fbB = sha256Hex(frameB.rgba);
    assert.equal(fbB, fbA, `${spec.systemId}: framebuffer SHA-256 diverged`);

    const snapA = adapterA.snapshot();
    const snapB = adapterB.snapshot();
    assert.equal(snapA.ok, true, `${spec.systemId}: snapA failed`);
    assert.equal(snapB.ok, true, `${spec.systemId}: snapB failed`);
    const stateA = sha256Hex(TEXT_ENCODER.encode(JSON.stringify(snapA.envelope.payload)));
    const stateB = sha256Hex(TEXT_ENCODER.encode(JSON.stringify(snapB.envelope.payload)));
    assert.equal(stateB, stateA, `${spec.systemId}: state SHA-256 diverged`);

    // Collecting telemetry events must produce 0 events on unmodified fixtures and mutate zero state
    const events = collectAdapterTelemetryEvents(adapterB);
    assert.equal(events.length, 0, `${spec.systemId}: unexpected telemetry events on unmodified fixture`);

    const fbAfter = sha256Hex(adapterB.getFrame().rgba);
    const stateAfter = sha256Hex(
      TEXT_ENCODER.encode(JSON.stringify(adapterB.snapshot().envelope.payload)),
    );
    assert.equal(fbAfter, fbB, `${spec.systemId}: collectAdapterTelemetryEvents mutated framebuffer`);
    assert.equal(stateAfter, stateB, `${spec.systemId}: collectAdapterTelemetryEvents mutated state`);

    // Diagnostics keys must stay strictly within ALLOWED_DIAGNOSTIC_KEYS and match between A and B
    const diagKeysA = Object.keys(adapterA.getDiagnostics()).sort();
    const diagKeysB = Object.keys(adapterB.getDiagnostics()).sort();
    assert.deepEqual(diagKeysB, diagKeysA, `${spec.systemId}: diagnostic keys diverged`);
    for (const k of diagKeysB) {
      assert.equal(ALLOWED_DIAG_SET.has(k), true, `${spec.systemId}: unexpected diagnostic key '${k}'`);
    }
  }
});

test("F2 hardening: all 5 fantasy consoles deep-freeze getVariables() and GBA bus-mode reads cap at GBA_MAX_BUS_READ_BYTES (oracle: F2 immutability & DoS bounds)", () => {
  const fantasySpecs = [
    {
      name: "pico8",
      adapter: createPico8Adapter({ coreWasmModule: loadCoreModule("pico8/core/pico8_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "pico8/beacon.p8")),
    },
    {
      name: "tic80",
      adapter: createTic80Adapter({ coreWasmModule: loadCoreModule("tic80/core/tic80_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "tic80/beacon.tic")),
    },
    {
      name: "liko12",
      adapter: createLiko12Adapter({ coreWasmModule: loadCoreModule("liko12/core/liko12_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "liko12/scout.lk12")),
    },
    {
      name: "pyxel",
      adapter: createPyxelAdapter({ coreWasmModule: loadCoreModule("pyxel/core/pyxel_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "pyxel/beacon.pyxapp")),
    },
    {
      name: "lowres-nx",
      adapter: createLowresNxAdapter({ coreWasmModule: loadCoreModule("lowres-nx/core/lowres_nx_core.wasm") }),
      rom: fs.readFileSync(path.join(FIXTURES_DIR, "lowres-nx/starbox.nx")),
    },
  ];

  for (const f of fantasySpecs) {
    // Unloaded returns frozen empty plain object
    const unloadedVars = f.adapter.getVariables();
    assert.equal(Object.isFrozen(unloadedVars), true, `${f.name}: unloaded getVariables must be frozen`);
    assert.deepEqual(unloadedVars, {});

    assert.equal(f.adapter.load(f.rom).ok, true, `${f.name}: load failed`);
    f.adapter.runFrame();
    const vars = f.adapter.getVariables();
    assert.equal(Object.isFrozen(vars), true, `${f.name}: loaded getVariables must be frozen`);
    const keys = Object.keys(vars);
    assert.ok(keys.length > 0, `${f.name}: expected at least 1 variable`);

    const targetKey = keys[0];
    const origVal = f.adapter.readVariable(targetKey);
    assert.throws(() => {
      vars[targetKey] = "__MUTATED__";
    }, TypeError, `${f.name}: mutating returned getVariables() must throw TypeError`);
    assert.deepEqual(
      f.adapter.readVariable(targetKey),
      origVal,
      `${f.name}: readVariable() must remain unpoisoned`,
    );

    // Check nested object freezing too (e.g. pyxel self)
    for (const k of keys) {
      if (vars[k] && typeof vars[k] === "object") {
        assert.equal(Object.isFrozen(vars[k]), true, `${f.name}: nested object '${k}' must be frozen`);
        const nestedKeys = Object.keys(vars[k]);
        if (nestedKeys.length > 0) {
          const nk = nestedKeys[0];
          const origNested = f.adapter.readVariable(`${k}.${nk}`);
          assert.throws(() => {
            vars[k][nk] = "__MUTATED_NESTED__";
          }, TypeError);
          assert.deepEqual(f.adapter.readVariable(`${k}.${nk}`), origNested);
        }
      }
    }
  }

  // GBA bus-mode readMemory / readMemoryDomain capped at GBA_MAX_BUS_READ_BYTES
  const gba = createGbaAdapter({ coreWasmModule: loadCoreModule("gba/core/gba_core.wasm") });
  const gbaRom = fs.readFileSync(path.join(FIXTURES_DIR, "gba/homebrew.gba"));
  assert.equal(gba.load(gbaRom).ok, true);
  gba.runFrame();
  assert.equal(GBA_MAX_BUS_READ_BYTES, 1_048_576);
  assert.equal(gba.readMemory(0x02000000, 100_000_000).length, GBA_MAX_BUS_READ_BYTES);
  assert.equal(gba.readMemoryDomain("bus", 0x02000000, 100_000_000).length, GBA_MAX_BUS_READ_BYTES);
  assert.equal(gba.readMemoryDomain("ram", 0x02000000, 100_000_000).length, GBA_MAX_BUS_READ_BYTES);
});
