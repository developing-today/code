#!/usr/bin/env node
// Clean-room 8086 Real-Mode mini-assembler & DOS (.COM) fixture builder.
// Argument contract (#3352): takes NO arguments; any argument exits 2.
// Generates genuine homebrew.com (real 8086 machine code for VGA Mode 13h + INT 10h/16h),
// negative .com/.wasm fixtures, and manifest.json (id.cartridge-manifest/v1).

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs  (takes no arguments)\n");
  process.exit(2);
}

const HERE = path.dirname(fileURLToPath(import.meta.url));
const COM_ORIGIN = 0x0100;

class Asm8086 {
  constructor() {
    this.bytes = [];
    this.labels = new Map();
    this.fixups = [];
  }
  pc() {
    return COM_ORIGIN + this.bytes.length;
  }
  label(name) {
    this.labels.set(name, this.pc());
  }
  emit(...vals) {
    for (const v of vals) this.bytes.push(v & 0xff);
  }
  emit16(val) {
    this.bytes.push(val & 0xff, (val >> 8) & 0xff);
  }
  // Short conditional jump (rel8)
  jcc8(opcode, target) {
    this.emit(opcode);
    const patchIdx = this.bytes.length;
    this.emit(0);
    this.fixups.push({ kind: "rel8", patchIdx, nextPc: this.pc(), target });
  }
  jmp16(target) {
    this.emit(0xe9);
    const patchIdx = this.bytes.length;
    this.emit16(0);
    this.fixups.push({ kind: "rel16", patchIdx, nextPc: this.pc(), target });
  }
  // Common 8086 instruction helpers
  cld() { this.emit(0xfc); }
  int(vec) { this.emit(0xcd, vec); }
  inAlDx() { this.emit(0xec); }
  repStosb() { this.emit(0xf3, 0xaa); }
  repStosw() { this.emit(0xf3, 0xab); }
  movReg16Imm(reg, imm) { this.emit(0xb8 + (reg & 7)); this.emit16(imm); }
  movReg8Imm(reg, imm) { this.emit(0xb0 + (reg & 7), imm); }
  movEsAx() { this.emit(0x8e, 0xc0); } // MOV ES, AX
  movAhAl() { this.emit(0x88, 0xc4); } // MOV AH, AL
  movDiAx() { this.emit(0x89, 0xc7); } // MOV DI, AX
  xorDiDi() { this.emit(0x31, 0xff); } // XOR DI, DI
  xorAhAh() { this.emit(0x30, 0xe4); } // XOR AH, AH
  subAxBx() { this.emit(0x29, 0xd8); } // SUB AX, BX
  addAxSi() { this.emit(0x01, 0xf0); } // ADD AX, SI
  shrAxImm(cnt) { this.emit(0xc1, 0xe8, cnt); } // SHR AX, imm8
  andAlImm(imm) { this.emit(0x24, imm); }
  addAlImm(imm) { this.emit(0x04, imm); }
  testAlImm(imm) { this.emit(0xa8, imm); }
  mulDx() { this.emit(0xf7, 0xe2); } // MUL DX
  decBx() { this.emit(0x4b); }
  addDiImm16(imm) { this.emit(0x81, 0xc7); this.emit16(imm); }

  // Memory [disp16] helpers (ModR/M mod=00, rm=110 => 0x06)
  movMem16Imm(addr, imm) { this.emit(0xc7, 0x06); this.emit16(addr); this.emit16(imm); }
  incMem16(addr) { this.emit(0xff, 0x06); this.emit16(addr); }
  movMem16Ax(addr) { this.emit(0xa3); this.emit16(addr); }
  movAxMem16(addr) { this.emit(0xa1); this.emit16(addr); }
  movAlMem8(addr) { this.emit(0xa0); this.emit16(addr); }
  movSiMem16(addr) { this.emit(0x8b, 0x36); this.emit16(addr); }
  addAxMem16(addr) { this.emit(0x03, 0x06); this.emit16(addr); }
  addMem16Imm8(addr, imm8) { this.emit(0x83, 0x06); this.emit16(addr); this.emit(imm8); }
  subMem16Imm8(addr, imm8) { this.emit(0x83, 0x2e); this.emit16(addr); this.emit(imm8); }
  andMem16Imm8(addr, imm8) { this.emit(0x83, 0x26); this.emit16(addr); this.emit(imm8); }
  orMem16Imm8(addr, imm8) { this.emit(0x83, 0x0e); this.emit16(addr); this.emit(imm8); }
  cmpMem16Imm16(addr, imm16) { this.emit(0x81, 0x3e); this.emit16(addr); this.emit16(imm16); }

  finalize() {
    for (const f of this.fixups) {
      const targetPc = this.labels.get(f.target);
      if (targetPc === undefined) {
        throw new Error(`Undefined label: ${f.target}`);
      }
      const delta = targetPc - f.nextPc;
      if (f.kind === "rel8") {
        if (delta < -128 || delta > 127) {
          throw new Error(`rel8 out of range for ${f.target}: ${delta}`);
        }
        this.bytes[f.patchIdx] = delta & 0xff;
      } else if (f.kind === "rel16") {
        this.bytes[f.patchIdx] = delta & 0xff;
        this.bytes[f.patchIdx + 1] = (delta >> 8) & 0xff;
      }
    }
    return new Uint8Array(this.bytes);
  }
}

// Register numbers for movReg16Imm
const AX = 0, CX = 1, DX = 2, BX = 3;
// Register numbers for movReg8Imm
const AH = 4;

// State variable addresses in DS (0x1000:0300h..030Bh -> physical 0x10300..0x1030B)
const VAR_FRAME_COUNT = 0x0300;
const VAR_BEACON_X = 0x0302;
const VAR_BEACON_Y = 0x0304;
const VAR_BEACON_COLOR = 0x0306;
const VAR_INPUT_MASK = 0x0308;
const VAR_LAST_KEY = 0x030a;

function buildHomebrewCom() {
  const a = new Asm8086();

  // Setup: clear DF, enter VGA Mode 13h (320x200x256), ES = 0xA000
  a.cld();
  a.movReg16Imm(AX, 0x0013);
  a.int(0x10);
  a.movReg16Imm(AX, 0xa000);
  a.movEsAx();

  // Initialize state variables in DS RAM
  a.movMem16Imm(VAR_FRAME_COUNT, 0);
  a.movMem16Imm(VAR_BEACON_X, 152);
  a.movMem16Imm(VAR_BEACON_Y, 92);
  a.movMem16Imm(VAR_BEACON_COLOR, 14); // VGA bright yellow
  a.movMem16Imm(VAR_INPUT_MASK, 0);
  a.movMem16Imm(VAR_LAST_KEY, 0);

  a.label("main_loop");

  // 1. Wait until active display (VRetrace bit 3 == 0)
  a.movReg16Imm(DX, 0x03da);
  a.label("wait_active");
  a.inAlDx();
  a.testAlImm(0x08);
  a.jcc8(0x75, "wait_active"); // JNZ wait_active

  // 2. Increment 16-bit frame counter in DS RAM
  a.incMem16(VAR_FRAME_COUNT);

  // 3. Check BIOS keyboard buffer via INT 16h AH=01
  a.movReg8Imm(AH, 0x01);
  a.int(0x16);
  a.jcc8(0x74, "no_key"); // JZ no_key
  a.movMem16Ax(VAR_LAST_KEY);
  a.label("no_key");

  // 4. Read active button mask via INT 16h AH=02
  a.movReg8Imm(AH, 0x02);
  a.int(0x16);
  a.xorAhAh();
  a.movMem16Ax(VAR_INPUT_MASK);

  // Bit 0: Up -> beacon_y -= 4 (min 8)
  a.testAlImm(0x01);
  a.jcc8(0x74, "skip_up");
  a.cmpMem16Imm16(VAR_BEACON_Y, 8);
  a.jcc8(0x76, "skip_up"); // JBE skip_up
  a.subMem16Imm8(VAR_BEACON_Y, 4);
  a.label("skip_up");

  // Bit 1: Down -> beacon_y += 4 (max 176)
  a.movAxMem16(VAR_INPUT_MASK);
  a.testAlImm(0x02);
  a.jcc8(0x74, "skip_down");
  a.cmpMem16Imm16(VAR_BEACON_Y, 176);
  a.jcc8(0x73, "skip_down"); // JAE skip_down
  a.addMem16Imm8(VAR_BEACON_Y, 4);
  a.label("skip_down");

  // Bit 2: Left -> beacon_x -= 4 (min 8)
  a.movAxMem16(VAR_INPUT_MASK);
  a.testAlImm(0x04);
  a.jcc8(0x74, "skip_left");
  a.cmpMem16Imm16(VAR_BEACON_X, 8);
  a.jcc8(0x76, "skip_left"); // JBE skip_left
  a.subMem16Imm8(VAR_BEACON_X, 4);
  a.label("skip_left");

  // Bit 3: Right -> beacon_x += 4 (max 296)
  a.movAxMem16(VAR_INPUT_MASK);
  a.testAlImm(0x08);
  a.jcc8(0x74, "skip_right");
  a.cmpMem16Imm16(VAR_BEACON_X, 296);
  a.jcc8(0x73, "skip_right"); // JAE skip_right
  a.addMem16Imm8(VAR_BEACON_X, 4);
  a.label("skip_right");

  // Bit 4: Action A -> cycle beacon color (bright VGA indices 9..15)
  a.movAxMem16(VAR_INPUT_MASK);
  a.testAlImm(0x10);
  a.jcc8(0x74, "skip_color");
  a.addMem16Imm8(VAR_BEACON_COLOR, 1);
  a.andMem16Imm8(VAR_BEACON_COLOR, 0x0f);
  a.orMem16Imm8(VAR_BEACON_COLOR, 0x09);
  a.label("skip_color");

  // 5. Render deterministic 320x200 gradient background into ES:0000..F9FF
  a.xorDiDi();
  a.movReg16Imm(BX, 200);
  a.movSiMem16(VAR_FRAME_COUNT);
  a.label("row_loop");
  a.movReg16Imm(AX, 200);
  a.subAxBx(); // y = 200 - BX
  a.shrAxImm(2); // y / 4
  a.addAxSi(); // (y / 4) + frame_count
  a.andAlImm(0x3f);
  a.addAlImm(32); // palette cube indices 32..95
  a.movAhAl();
  a.movReg16Imm(CX, 160); // 160 words = 320 pixels
  a.repStosw();
  a.decBx();
  a.jcc8(0x75, "row_loop"); // JNZ row_loop

  // 6. Render 16x16 movable beacon square at (beacon_x, beacon_y)
  a.movAxMem16(VAR_BEACON_Y);
  a.movReg16Imm(DX, 320);
  a.mulDx(); // AX = y * 320
  a.addAxMem16(VAR_BEACON_X); // AX = y * 320 + x
  a.movDiAx();
  a.movAlMem8(VAR_BEACON_COLOR);
  a.movReg16Imm(BX, 16);
  a.label("beacon_row");
  a.movReg16Imm(CX, 16);
  a.repStosb();
  a.addDiImm16(304); // 320 - 16
  a.decBx();
  a.jcc8(0x75, "beacon_row"); // JNZ beacon_row

  // 7. Wait for VRetrace (bit 3 == 1) and loop
  a.movReg16Imm(DX, 0x03da);
  a.label("wait_vblank");
  a.inAlDx();
  a.testAlImm(0x08);
  a.jcc8(0x74, "wait_vblank"); // JZ wait_vblank

  a.jmp16("main_loop");

  return a.finalize();
}

const homebrewBytes = buildHomebrewCom();
fs.writeFileSync(path.join(HERE, "homebrew.com"), homebrewBytes);

// ---------- Genuine Relocatable MZ .EXE Fixture ----------
// Code segment at para 0 (CS = load_seg + 0), Data segment at para 4 (DS = load_seg + 4):
//   B8 04 00     MOV AX, 0x0004      ; <-- relocated (+= load_seg) via relocation table!
//   8E D8        MOV DS, AX          ; DS = load_seg + 4 (points to data segment!)
//   BA 00 00     MOV DX, 0x0000      ; DS:0000 = "MZ OK!$"
//   B4 09        MOV AH, 0x09        ; DOS print '$'-terminated string
//   CD 21        INT 21h
//   A1 10 00     MOV AX, [0x0010]    ; load sentinel 0xBEEF from relocated data seg
//   B8 00 4C     MOV AX, 0x4C00      ; DOS exit (preserve BX = sentinel first!)
// Let's put sentinel in BX so tests can verify BX === 0xBEEF!
function buildHomebrewMzExe() {
  const code = new Uint8Array(64); // 4 paragraphs (0x00..0x3F)
  code.set([
    0xb8, 0x04, 0x00, // 0x00: MOV AX, 0x0004 (offset 1..2 relocated by += load_seg!)
    0x8e, 0xd8,       // 0x03: MOV DS, AX
    0xba, 0x00, 0x00, // 0x05: MOV DX, 0x0000 ("MZ OK!$")
    0xb4, 0x09,       // 0x08: MOV AH, 0x09
    0xcd, 0x21,       // 0x0A: INT 21h
    0x8b, 0x1e, 0x10, 0x00, // 0x0C: MOV BX, [0x0010] (reads 0xBEEF from relocated DS!)
    0xb8, 0x00, 0x4c, // 0x10: MOV AX, 0x4C00
    0xcd, 0x21,       // 0x13: INT 21h
  ], 0);
  const data = new Uint8Array(64); // 4 paragraphs at para 4
  const msg = "MZ OK!$";
  for (let i = 0; i < msg.length; i++) data[i] = msg.charCodeAt(i);
  data[0x10] = 0xef;
  data[0x11] = 0xbe; // 0xBEEF little-endian

  const headerParas = 4; // 64 bytes header (28B MZ header + 4B reloc at 0x1C + padding)
  const headerBytes = headerParas * 16;
  const moduleBytes = new Uint8Array(code.length + data.length);
  moduleBytes.set(code, 0);
  moduleBytes.set(data, code.length);
  const totalBytes = headerBytes + moduleBytes.length;
  const eCp = Math.ceil(totalBytes / 512);
  const eCblp = totalBytes % 512;

  const exe = new Uint8Array(totalBytes);
  const dv = new DataView(exe.buffer);
  exe[0] = 0x4d; // 'M'
  exe[1] = 0x5a; // 'Z'
  dv.setUint16(2, eCblp, true);
  dv.setUint16(4, eCp, true);
  dv.setUint16(6, 1, true);           // e_crlc = 1 relocation
  dv.setUint16(8, headerParas, true); // e_cparhdr = 4 (64 bytes)
  dv.setUint16(10, 16, true);         // e_minalloc
  dv.setUint16(12, 0xffff, true);     // e_maxalloc
  dv.setUint16(14, 8, true);          // e_ss = para 8 (above code+data)
  dv.setUint16(16, 0x0100, true);     // e_sp = 0x0100
  dv.setUint16(20, 0x0000, true);     // e_ip = 0
  dv.setUint16(22, 0x0000, true);     // e_cs = 0
  dv.setUint16(24, 28, true);         // e_lfarlc = 28 (0x1C)
  // Relocation #0: off=0x0001, seg=0x0000 (the immediate operand of MOV AX, 0x0004)
  dv.setUint16(28, 0x0001, true);
  dv.setUint16(30, 0x0000, true);
  exe.set(moduleBytes, headerBytes);
  return exe;
}

const homebrewMzExe = buildHomebrewMzExe();
// Use .bin extension so git tracks the MZ .EXE fixture (repo .gitignore ignores **/*.exe).
fs.writeFileSync(path.join(HERE, "homebrew-mz.bin"), homebrewMzExe);

// ---------- Negative .com / .exe Fixtures ----------
const emptyCom = new Uint8Array(0);
fs.writeFileSync(path.join(HERE, "empty.com"), emptyCom);

// Corrupt MZ header (e_cp=0, e_cparhdr=0) — kept at mz-exe.com & bad-mz.exe for fail-closed coverage
const mzExe = new Uint8Array(64);
mzExe[0] = 0x4d; // 'M'
mzExe[1] = 0x5a; // 'Z'
fs.writeFileSync(path.join(HERE, "mz-exe.com"), mzExe);

// Corrupt MZ with out-of-bounds relocation table
const badMzExe = new Uint8Array(48);
badMzExe[0] = 0x4d;
badMzExe[1] = 0x5a;
new DataView(badMzExe.buffer).setUint16(2, 48, true);
new DataView(badMzExe.buffer).setUint16(4, 1, true);
new DataView(badMzExe.buffer).setUint16(6, 10, true); // 10 relocs (40 bytes) overflows 48-byte file!
new DataView(badMzExe.buffer).setUint16(8, 2, true);
new DataView(badMzExe.buffer).setUint16(24, 28, true);
fs.writeFileSync(path.join(HERE, "bad-mz.bin"), badMzExe);

const elfHeader = new Uint8Array(64);
elfHeader[0] = 0x7f;
elfHeader[1] = 0x45; // 'E'
elfHeader[2] = 0x4c; // 'L'
elfHeader[3] = 0x46; // 'F'
fs.writeFileSync(path.join(HERE, "elf-header.com"), elfHeader);

const oversizedCom = new Uint8Array(65_281); // 65,280 + 1
oversizedCom.fill(0x90); // NOP sled exceeding .COM 65,280 B limit
fs.writeFileSync(path.join(HERE, "oversized.com"), oversizedCom);

// ---------- Negative .wasm Fixtures ----------
// 1. bad-import.wasm: imports env.forbidden () -> ()
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x02, 0x11, 0x01,
  0x03, 0x65, 0x6e, 0x76,
  0x09, 0x66, 0x6f, 0x72, 0x62, 0x69, 0x64, 0x64, 0x65, 0x6e,
  0x00, 0x00,
]);
fs.writeFileSync(path.join(HERE, "bad-import.wasm"), badImportWasm);

// 2. oversized-mem.wasm: declares min=257, max=257 pages (> 16 MiB = 256 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(HERE, "oversized-mem.wasm"), oversizedMemWasm);

// 3. start-section.wasm: contains forbidden start section (id 8)
const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00,
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(HERE, "start-section.wasm"), startSectionWasm);

// ---------- Cartridge Manifest (id.cartridge-manifest/v1) ----------
const hbHash = sha256Hex(homebrewBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "dos/homebrew-vga-beacon",
    systemId: "dos",
    profileId: "dos-homebrew",
    title: "VGA Beacon (DOS .COM)",
    creator: "developing.today",
    releaseDate: "2026-12-28",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: hbHash,
    sizeBytes: homebrewBytes.length,
    description:
      "Original clean-room 8086 Real-Mode DOS .COM homebrew fixture exercising VGA Mode 13h (320x200 256-color) via INT 10h, keyboard/button polling via INT 16h, VRetrace sync on port 0x3DA, and RAM state counters. Zero SeaBIOS and zero FreeDOS.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/dos.json",
    quirks: {
      firmwareFreeHle: true,
      videoMode: 19,
      zeroSeaBios: true,
      zeroFreeDos: true,
    },
    keyMap: {
      ArrowLeft: "Move beacon left",
      ArrowRight: "Move beacon right",
      ArrowUp: "Move beacon up",
      ArrowDown: "Move beacon down",
      z: "Cycle beacon color",
    },
    deepLink: `/try/system/dos/cart/homebrew-vga-beacon/?sha256=${hbHash.slice(0, 12)}`,
  },
];

fs.writeFileSync(path.join(HERE, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(
  JSON.stringify(
    {
      homebrewCom: homebrewBytes.length,
      homebrewSha256: hbHash,
      emptyCom: emptyCom.length,
      mzExe: mzExe.length,
      elfHeader: elfHeader.length,
      oversizedCom: oversizedCom.length,
      badImportWasm: badImportWasm.length,
      oversizedMemWasm: oversizedMemWasm.length,
      startSectionWasm: startSectionWasm.length,
    },
    null,
    2
  )
);
