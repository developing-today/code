import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { defaultRegistry } from "../platforms/system-registry.mjs";
import { sha256Hex } from "../platforms/sha256.mjs";
import {
  CARTRIDGE_COMPILER_REGISTRY,
  COMPILER_MODES,
  SOURCE_BUILD_SCHEMA,
  admitCartridgeIsolatedBuild,
  buildCartridgeProofStatement,
  compileCartridgeSource,
  getCartridgeCompilerInfo,
  listSupportedCartridgeCompilers,
  prepareCartridgeIsolatedBuild,
  validateCartridgeArtifact,
} from "../platforms/cartridge-compiler.mjs";
import { createChip8Adapter } from "../platforms/adapters/chip8.mjs";
import { parseTicCartridge } from "../platforms/adapters/tic80.mjs";
import { parseP8Cartridge } from "../platforms/adapters/pico8.mjs";
import { parseLk12Disk } from "../platforms/adapters/liko12.mjs";
import { parsePyxapp } from "../platforms/adapters/pyxel.mjs";
import { parseLowresNx } from "../platforms/adapters/lowres-nx.mjs";
import { validateUxnRom } from "../platforms/adapters/uxn.mjs";
import { parseV32Rom } from "../platforms/adapters/vircon32.mjs";
import { parseZztWorld } from "../platforms/adapters/zzt.mjs";
import { parseArcadeBundle } from "../platforms/adapters/makecode-arcade.mjs";
import { validateZmachineStory } from "../platforms/adapters/zmachine.mjs";
import { validateGlulxStory } from "../platforms/adapters/glulx.mjs";
import { validateNesRom } from "../platforms/adapters/nes.mjs";
import { validateGbRom } from "../platforms/adapters/gb.mjs";
import { validateDosRom } from "../platforms/adapters/dos.mjs";

const REAL_ADAPTER_VALIDATORS = {
  pico8: (bytes) => parseP8Cartridge(bytes),
  "lowres-nx": (bytes) => parseLowresNx(bytes),
  liko12: (bytes) => parseLk12Disk(bytes),
  tic80: (bytes) => parseTicCartridge(bytes),
  pyxel: (bytes) => parsePyxapp(bytes),
  chip8: (bytes) => createChip8Adapter({ profileId: "chip8" }).validate(bytes, { profileId: "chip8" }),
  superchip: (bytes) => createChip8Adapter({ profileId: "superchip" }).validate(bytes, { profileId: "superchip" }),
  xochip: (bytes) => createChip8Adapter({ profileId: "xochip" }).validate(bytes, { profileId: "xochip" }),
  uxn: (bytes) => validateUxnRom(bytes),
  vircon32: (bytes) => parseV32Rom(bytes),
  zzt: (bytes) => parseZztWorld(bytes),
  "makecode-arcade": (bytes) => parseArcadeBundle(bytes),
  zmachine: (bytes) => validateZmachineStory(bytes),
  glulx: (bytes) => validateGlulxStory(bytes),
  nes: (bytes) => validateNesRom(bytes),
  gb: (bytes) => validateGbRom(bytes, { profileId: "dmg-homebrew" }),
  gbc: (bytes) => validateGbRom(bytes, { profileId: "cgb-homebrew" }),
  dos: (bytes) => validateDosRom(bytes),
};

const encode = (text) => new TextEncoder().encode(text);
const hex = (buf) => Buffer.from(buf).toString("hex");
const genKeyPair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);

const IN_RUNTIME_SOURCES = {
  pico8: {
    files: [{ path: "main.lua", content: "function _init()\n  x = 64\nend\nfunction _draw()\n  cls(1)\n  pset(x, 64, 7)\nend\n" }],
  },
  "lowres-nx": {
    files: [{ path: "main.nx", content: "PRINT \"HELLO LOWRES\"\nWAIT VBL\nEND\n" }],
  },
  liko12: {
    files: [{ path: "main.lua", content: "function _init()\n  clear(0)\nend\nfunction _draw()\n  rect(10, 10, 20, 20, 7)\nend\n" }],
  },
  tic80: {
    files: [{ path: "main.lua", content: "-- title: Demo\nfunction TIC()\n  cls(0)\n  print('HELLO TIC80', 10, 10, 12)\nend\n" }],
  },
  pyxel: {
    files: [
      {
        path: "main.py",
        content: "import pyxel\npyxel.init(160, 120)\ndef update():\n    pass\ndef draw():\n    pyxel.cls(0)\npyxel.run(update, draw)\n",
      },
    ],
  },
  chip8: {
    files: [
      {
        path: "main.8o",
        content: [
          "; Minimal CHIP-8 program",
          "start:",
          "  CLS",
          "  LD V0, 0x10",
          "  LD V1, 0x08",
          "  LD I, sprite",
          "  DRW V0, V1, 2",
          "  JP start",
          "sprite:",
          "  DB 0xF0, 0x90",
        ].join("\n"),
      },
    ],
  },
  superchip: {
    files: [
      {
        path: "main.8o",
        content: "HIGH\nCLS\nLD V0, 10\nLD V1, 10\nADD V0, 1\nLOW\nEXIT\n",
      },
    ],
  },
  xochip: {
    files: [
      {
        path: "main.8o",
        content: "PLANE 3\nCLS\nLD I, LONG sprite\nLD V0, 4\nLD V1, 4\nDRW V0, V1, 2\nloop:\nJP loop\nsprite:\nDB 0xFF, 0x81\n",
      },
    ],
  },
  uxn: {
    files: [
      {
        path: "main.tal",
        content: "( Minimal Uxntal ROM )\n|0100 @reset\n  #01 #02 ADD\n  #18 DEO\n  ;done JMP2\n@done\n  BRK\n",
      },
    ],
  },
  vircon32: {
    files: [
      {
        path: "main.asm",
        content: "; Minimal Vircon32 program\nstart:\n  MOV R0, 42\n  ADD R0, 1\n  WAIT\n  HLT\n",
      },
    ],
  },
  zzt: {
    files: [
      {
        path: "main.oop",
        content: "@Beacon\n#cycle 1\n:loop\n/idle\n#loop\n",
      },
    ],
  },
  "makecode-arcade": {
    files: [
      {
        path: "game.mkcd",
        content: JSON.stringify({
          schema: "id.arcade-bundle/v1",
          title: "Tiny Arcade",
          sprites: {},
          onStart: [],
          onUpdate: [],
        }),
      },
    ],
  },
  zmachine: {
    files: [
      {
        path: "story.zasm",
        content: 'start:\n  PRINTLN "Welcome to the Z-machine."\n  QUIT\n',
      },
    ],
  },
  glulx: {
    files: [
      {
        path: "story.gasm",
        content: 'start:\n  PRINTLN "Welcome to Glulx."\n  QUIT\n',
      },
    ],
  },
  nes: {
    files: [
      {
        path: "main.asm",
        content: [
          "; Minimal 6502 NROM",
          "reset:",
          "  SEI",
          "  CLD",
          "  LDX #$FF",
          "  TXS",
          "  LDA #$01",
          "  STA $00",
          "loop:",
          "  INX",
          "  BNE loop",
          "  JMP loop",
          "nmi:",
          "  RTI",
          "irq:",
          "  RTI",
        ].join("\n"),
      },
    ],
  },
  gb: {
    files: [
      {
        path: "main.asm",
        content: [
          "; Minimal DMG SM83",
          "start:",
          "  DI",
          "  LD A, 0x42",
          "  INC A",
          "loop:",
          "  NOP",
          "  JR loop",
        ].join("\n"),
      },
    ],
  },
  gbc: {
    files: [
      {
        path: "main.asm",
        content: "start:\n  DI\n  LD A, 0x01\n  HALT\n  JR start\n",
      },
    ],
    options: { cgbFlag: 0xc0, title: "GBC DEMO" },
  },
  dos: {
    files: [
      {
        path: "main.asm",
        content: [
          "ORG 0x0100",
          "start:",
          "  MOV AH, 0x09",
          "  MOV DX, msg",
          "  INT 0x21",
          "  MOV AX, 0x4C00",
          "  INT 0x21",
          "  HLT",
          'msg: ',
          '  DB "HELLO DOS$"',
        ].join("\n").replace("msg: \n", "msg:\n"),
      },
    ],
  },
};

const ISOLATED_SYSTEM_FIXTURES = {
  wasm4: {
    sourceFiles: [{ path: "src/main.zig", content: "export fn update() void {}\n" }],
    fixturePath: "../platforms/fixtures/wasm4/beacon.wasm",
  },
  microw8: {
    sourceFiles: [{ path: "src/main.c", content: "void upd(void) {}\n" }],
    fixturePath: "../platforms/fixtures/microw8/beacon.wasm",
  },
  gba: {
    sourceFiles: [{ path: "src/main.c", content: "int main(void) { return 0; }\n" }],
    fixturePath: "../platforms/fixtures/gba/homebrew.gba",
  },
  snes: {
    sourceFiles: [{ path: "src/main.asm", content: "; SNES homebrew\n" }],
    fixturePath: "../platforms/fixtures/snes/homebrew.sfc",
  },
  genesis: {
    sourceFiles: [{ path: "src/main.c", content: "int main(void) { return 0; }\n" }],
    fixturePath: "../platforms/fixtures/genesis/homebrew-genesis.gen",
  },
  psx: {
    sourceFiles: [{ path: "src/main.c", content: "int main(void) { return 0; }\n" }],
    fixturePath: "../platforms/fixtures/psx/homebrew.exe",
  },
  n64: {
    sourceFiles: [{ path: "src/main.c", content: "int main(void) { return 0; }\n" }],
    fixturePath: "../platforms/fixtures/n64/homebrew.z64",
  },
};

test("oracle: registry covers all 25 BUILTIN_SYSTEMS (18 in-runtime + 7 isolated-builder) with zero Node-only imports", async () => {
  const registered = defaultRegistry.list().map((s) => s.systemId).sort();
  const compilers = listSupportedCartridgeCompilers();
  assert.equal(compilers.length, 25);
  assert.deepEqual(compilers.map((c) => c.systemId).sort(), registered);
  assert.equal(Object.keys(CARTRIDGE_COMPILER_REGISTRY).length, 25);

  const inRuntime = compilers.filter((c) => c.mode === COMPILER_MODES.IN_RUNTIME);
  const isolated = compilers.filter((c) => c.mode === COMPILER_MODES.ISOLATED_BUILDER);
  assert.equal(inRuntime.length, 18);
  assert.equal(isolated.length, 7);

  for (const id of registered) {
    const info = getCartridgeCompilerInfo(id);
    assert.ok(info, `missing compiler info for ${id}`);
    assert.equal(info.systemId, id);
  }
  assert.equal(getCartridgeCompilerInfo("nonexistent"), null);

  // Verify pure-ESM portability (no child_process, node:fs, node:zlib, or ./adapters/* imports)
  const src = await readFile(new URL("../platforms/cartridge-compiler.mjs", import.meta.url), "utf8");
  assert.doesNotMatch(src, /from\s+["']node:/);
  assert.doesNotMatch(src, /(?:import|require)[^\n]*["'](?:node:)?(?:child_process|fs|zlib)["']/);
  assert.doesNotMatch(src, /from\s+["']\.\/adapters\//);
});

test("oracle: all 18 in-runtime systems compile deterministically and pass real adapter validators", async () => {
  const ids = Object.keys(IN_RUNTIME_SOURCES);
  assert.equal(ids.length, 18);

  for (const systemId of ids) {
    const { files, options } = IN_RUNTIME_SOURCES[systemId];
    const r1 = await compileCartridgeSource({ systemId, files, options, spdx: "MIT OR Apache-2.0" });
    assert.equal(r1.ok, true, `${systemId} compile failed: ${r1.reason}`);
    assert.equal(r1.mode, COMPILER_MODES.IN_RUNTIME);
    assert.equal(r1.status, "compiled");
    assert.ok(r1.artifactBytes instanceof Uint8Array && r1.artifactBytes.byteLength > 0);
    assert.equal(r1.artifactSha256, sha256Hex(r1.artifactBytes));
    assert.equal(r1.validation.ok, true);

    // Direct self-contained validateCartridgeArtifact check
    const directVal = validateCartridgeArtifact(systemId, r1.artifactBytes);
    assert.equal(directVal.ok, true, `${systemId} validateCartridgeArtifact failed: ${directVal.reason}`);

    // Cross-check against the real adapter validator (test-only, never bundled into workerd)
    const adapterVal = REAL_ADAPTER_VALIDATORS[systemId](r1.artifactBytes);
    assert.equal(adapterVal.ok, true, `${systemId} real adapter validator failed: ${adapterVal.reason}`);

    // Determinism check across repeated compilations
    const r2 = await compileCartridgeSource({ systemId, files, options, spdx: "MIT OR Apache-2.0" });
    assert.equal(r2.ok, true);
    assert.deepEqual(r2.artifactBytes, r1.artifactBytes, `${systemId} compilation is not deterministic`);
    assert.equal(r2.buildPlan.buildKey, r1.buildPlan.buildKey);
  }
});

test("oracle: format-specific semantics (GB vs GBC flag, Glulx Blorb, Pyxel startup script, ZZT JSON)", async () => {
  // GB vs GBC CGB-only flag enforcement
  const gbcRes = await compileCartridgeSource({
    systemId: "gbc",
    files: IN_RUNTIME_SOURCES.gbc.files,
    options: { cgbFlag: 0xc0, title: "COLORONLY" },
  });
  assert.equal(gbcRes.ok, true);
  assert.equal(gbcRes.artifactBytes[0x0143], 0xc0);
  assert.equal(validateCartridgeArtifact("gbc", gbcRes.artifactBytes).ok, true);
  assert.equal(validateCartridgeArtifact("gb", gbcRes.artifactBytes).ok, false);

  // Glulx Blorb (.gblorb) format
  const blorbRes = await compileCartridgeSource({
    systemId: "glulx",
    files: IN_RUNTIME_SOURCES.glulx.files,
    options: { format: "gblorb" },
  });
  assert.equal(blorbRes.ok, true);
  assert.equal(blorbRes.extension, ".gblorb");
  assert.equal(new TextDecoder().decode(blorbRes.artifactBytes.slice(0, 4)), "FORM");
  assert.equal(validateCartridgeArtifact("glulx", blorbRes.artifactBytes).ok, true);

  // ZZT JSON world spec
  const zztJsonRes = await compileCartridgeSource({
    systemId: "zzt",
    files: [
      {
        path: "world.zzt.json",
        content: JSON.stringify({
          worldName: "Test Hall",
          ammo: 25,
          health: 100,
          boards: [{ name: "Room 1", enterX: 10, enterY: 10, message: "Welcome!" }],
        }),
      },
    ],
  });
  assert.equal(zztJsonRes.ok, true);
  assert.equal(validateCartridgeArtifact("zzt", zztJsonRes.artifactBytes).ok, true);
});

test("oracle: all 7 isolated-builder systems emit id.source.build/v1 plans, admit signed proofs, and reject tampering", async () => {
  const ids = Object.keys(ISOLATED_SYSTEM_FIXTURES);
  assert.equal(ids.length, 7);

  const builderKey = await genKeyPair();
  const strangerKey = await genKeyPair();
  const service = {
    builder: hex(await crypto.subtle.exportKey("raw", builderKey.publicKey)),
    isolate: sha256Hex(encode("sealed-builder-image")),
  };

  for (const systemId of ids) {
    const { sourceFiles, fixturePath } = ISOLATED_SYSTEM_FIXTURES[systemId];
    const fixtureBytes = new Uint8Array(await readFile(new URL(fixturePath, import.meta.url)));

    // 1. Without proof -> deterministic isolated-build-required plan
    const planRes = await compileCartridgeSource({ systemId, files: sourceFiles, service });
    assert.equal(planRes.ok, false);
    assert.equal(planRes.status, "isolated-build-required");
    assert.equal(planRes.buildPlan.schema, SOURCE_BUILD_SCHEMA);
    assert.equal(planRes.buildPlan.systemId, systemId);
    assert.ok(planRes.buildPlan.sourceHash.length === 64);
    assert.ok(planRes.buildPlan.toolchain && planRes.buildPlan.recipe);

    const directPrep = prepareCartridgeIsolatedBuild({ systemId, files: sourceFiles, service });
    assert.equal(directPrep.ok, true);
    assert.equal(directPrep.buildPlan.buildKey, planRes.buildPlan.buildKey);

    // 2. With validly signed Ed25519 proof + valid fixture ROM -> admitted!
    const record = buildCartridgeProofStatement(planRes.buildPlan, fixtureBytes, Date.now());
    const signature = hex(await crypto.subtle.sign("Ed25519", builderKey.privateKey, encode(record)));
    const proof = { record, signature, bytes: fixtureBytes };

    const admitted = await compileCartridgeSource({
      systemId,
      files: sourceFiles,
      service,
      buildProof: proof,
    });
    assert.equal(admitted.ok, true, `${systemId} admission failed: ${admitted.reason}`);
    assert.equal(admitted.status, "compiled");
    assert.equal(admitted.validation.ok, true);
    assert.equal(admitted.artifactSha256, sha256Hex(fixtureBytes));

    // 3. Reject tampered signature
    const badSig = await admitCartridgeIsolatedBuild({
      systemId,
      files: sourceFiles,
      service,
      proof: { record, signature: "0".repeat(128), bytes: fixtureBytes },
    });
    assert.equal(badSig.ok, false);
    assert.equal(badSig.code, "invalid_proof_signature");

    // 4. Reject signature from untrusted key
    const wrongKeySig = hex(await crypto.subtle.sign("Ed25519", strangerKey.privateKey, encode(record)));
    const wrongKeyRes = await admitCartridgeIsolatedBuild({
      systemId,
      files: sourceFiles,
      service,
      proof: { record, signature: wrongKeySig, bytes: fixtureBytes },
    });
    assert.equal(wrongKeyRes.ok, false);
    assert.equal(wrongKeyRes.code, "invalid_proof_signature");

    // 5. Reject tampered artifact bytes (hash mismatch)
    const tamperedBytes = fixtureBytes.slice();
    tamperedBytes[tamperedBytes.length - 1] ^= 0xff;
    const mismatchRes = await admitCartridgeIsolatedBuild({
      systemId,
      files: sourceFiles,
      service,
      proof: { record, signature, bytes: tamperedBytes },
    });
    assert.equal(mismatchRes.ok, false);
    assert.equal(mismatchRes.code, "proof_mismatch");

    // 6. Reject validly signed proof over invalid/garbage cartridge bytes
    const garbage = encode("NOT-A-VALID-CARTRIDGE-BINARY-0123456789");
    const garbageRecord = buildCartridgeProofStatement(planRes.buildPlan, garbage, Date.now());
    const garbageSig = hex(await crypto.subtle.sign("Ed25519", builderKey.privateKey, encode(garbageRecord)));
    const invalidArtRes = await admitCartridgeIsolatedBuild({
      systemId,
      files: sourceFiles,
      service,
      proof: { record: garbageRecord, signature: garbageSig, bytes: garbage },
    });
    assert.equal(invalidArtRes.ok, false, `${systemId} should reject garbage cartridge bytes`);
  }
});

test("oracle: fail-closed security & negative tests (unknown system, path traversal, disallowed SPDX, compile errors)", async () => {
  // Unknown system
  const unknown = await compileCartridgeSource({
    systemId: "atari2600",
    files: [{ path: "main.asm", content: "NOP" }],
  });
  assert.equal(unknown.ok, false);
  assert.equal(unknown.code, "unknown_system");

  // Path traversal & unsafe paths
  for (const badPath of ["../evil.lua", "/etc/passwd", "a\\b.lua", "a\0b.lua", "sub/../x.lua"]) {
    const res = await compileCartridgeSource({
      systemId: "pico8",
      files: [{ path: badPath, content: "cls()" }],
    });
    assert.equal(res.ok, false, `expected rejection for ${JSON.stringify(badPath)}`);
    assert.equal(res.code, "invalid_source_path");
  }

  // Disallowed SPDX licenses
  for (const badSpdx of ["GPL-3.0-only", "CC-BY-NC-4.0", "AGPL-3.0-or-later", "Proprietary"]) {
    const res = await compileCartridgeSource({
      systemId: "pico8",
      files: IN_RUNTIME_SOURCES.pico8.files,
      spdx: badSpdx,
    });
    assert.equal(res.ok, false);
    assert.equal(res.code, "disallowed_spdx");
  }

  // Invalid source / syntax / opcodes fail closed
  const badPico8 = await compileCartridgeSource({
    systemId: "pico8",
    files: [{ path: "main.lua", content: "#include evil.lua\ncls()\n" }],
  });
  assert.equal(badPico8.ok, false);

  const badLowres = await compileCartridgeSource({
    systemId: "lowres-nx",
    files: [{ path: "main.nx", content: "IF 1 THEN\nPRINT \"UNCLOSED\"\n" }],
  });
  assert.equal(badLowres.ok, false);

  for (const [sys, badSrc] of [
    ["chip8", "BOGUS_OP V0, 1"],
    ["uxn", "NOT_A_TOKEN_XYZ"],
    ["vircon32", "FAKEOP R0, 1"],
    ["nes", "FOOBAR #$01"],
    ["gb", "INVALID_SM83 A, B"],
    ["dos", "INVALID_X86 AX, BX"],
  ]) {
    const res = await compileCartridgeSource({
      systemId: sys,
      files: [{ path: "main.asm", content: badSrc }],
    });
    assert.equal(res.ok, false, `expected compile failure for ${sys}`);
    assert.equal(res.code, "compile_error");
  }
});
