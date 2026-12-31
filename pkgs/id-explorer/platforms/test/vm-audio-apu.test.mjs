import test from "node:test";
import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { defaultRegistry } from "../system-registry.mjs";
import { createAdapter as createNesAdapter } from "../adapters/nes.mjs";
import { createAdapter as createGbAdapter } from "../adapters/gb.mjs";
import { createAdapter as createGbaAdapter } from "../adapters/gba.mjs";
import { createAdapter as createDosAdapter } from "../adapters/dos.mjs";
import { createAdapter as createSnesAdapter } from "../adapters/snes.mjs";
import { createAdapter as createGenesisAdapter } from "../adapters/genesis.mjs";
import { createAdapter as createPsxAdapter } from "../adapters/psx.mjs";
import { createAdapter as createN64Adapter } from "../adapters/n64.mjs";
import { createAdapter as createChip8Adapter } from "../adapters/chip8.mjs";
import { createAdapter as createMicrow8Adapter } from "../adapters/microw8.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES = path.resolve(HERE, "../fixtures");

const EXPECTED_SAMPLE_RATE = 44100;
const EXPECTED_STEREO_FRAMES = 735;
const EXPECTED_SAMPLES_PER_FRAME = EXPECTED_STEREO_FRAMES * 2;

// ---------------------------------------------------------------------------
// Signal analysis & determinism helpers (Goertzel DFT, RMS, SHA-256)
// ---------------------------------------------------------------------------

function computeStats(samples) {
  let sumSq = 0;
  let maxAbs = 0;
  let maxAbsL = 0;
  let maxAbsR = 0;
  for (let i = 0; i < samples.length; i += 1) {
    const v = samples[i];
    const abs = Math.abs(v);
    if (abs > maxAbs) maxAbs = abs;
    if ((i & 1) === 0) {
      if (abs > maxAbsL) maxAbsL = abs;
    } else if (abs > maxAbsR) {
      maxAbsR = abs;
    }
    const norm = v / 32768;
    sumSq += norm * norm;
  }
  const rms = samples.length > 0 ? Math.sqrt(sumSq / samples.length) : 0;
  return { rms, maxAbs, maxAbsL, maxAbsR };
}

function goertzelPower(monoSamples, sampleRate, targetHz) {
  const n = monoSamples.length;
  const omega = (2 * Math.PI * targetHz) / sampleRate;
  const coeff = 2 * Math.cos(omega);
  let q0 = 0;
  let q1 = 0;
  let q2 = 0;
  for (let i = 0; i < n; i += 1) {
    q0 = coeff * q1 - q2 + monoSamples[i] / 32768;
    q2 = q1;
    q1 = q0;
  }
  return q1 * q1 + q2 * q2 - coeff * q1 * q2;
}

function estimateDominantFreq(interleavedStereo, sampleRate, minHz = 120, maxHz = 1200, stepHz = 1) {
  const frames = interleavedStereo.length >> 1;
  const mono = new Float64Array(frames);
  let mean = 0;
  for (let i = 0; i < frames; i += 1) {
    const s = 0.5 * (interleavedStereo[i * 2] + interleavedStereo[i * 2 + 1]);
    mono[i] = s;
    mean += s;
  }
  mean /= Math.max(1, frames);
  for (let i = 0; i < frames; i += 1) {
    mono[i] -= mean;
  }

  let bestHz = minHz;
  let bestPower = -1;
  for (let hz = minHz; hz <= maxHz; hz += stepHz) {
    const p = goertzelPower(mono, sampleRate, hz);
    if (p > bestPower) {
      bestPower = p;
      bestHz = hz;
    }
  }
  return { peakHz: bestHz, peakPower: bestPower };
}

function concatInt16(chunks) {
  let total = 0;
  for (const c of chunks) total += c.length;
  const out = new Int16Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.length;
  }
  return out;
}

function sha256Int16(samples) {
  const bytes = new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
  return crypto.createHash("sha256").update(bytes).digest("hex");
}

function collectFramesPcm(adapter, numFrames) {
  const chunks = [];
  for (let i = 0; i < numFrames; i += 1) {
    adapter.runFrame();
    const pcm = adapter.getAudioPcm();
    assert.ok(pcm !== null, `expected non-null PCM on frame ${i + 1}`);
    assert.equal(pcm.sampleRate, EXPECTED_SAMPLE_RATE);
    assert.equal(pcm.channels, 2);
    assert.equal(pcm.samples.length, EXPECTED_SAMPLES_PER_FRAME);
    assert.ok(pcm.samples instanceof Int16Array);
    chunks.push(pcm.samples);
  }
  return concatInt16(chunks);
}

// ---------------------------------------------------------------------------
// Clean-room minimal hardware-register audio test ROM builders
// ---------------------------------------------------------------------------

/** NES: iNES 1.0 Mapper 0 ROM driving 2A03 Pulse 1 at 440.40 Hz (timer = 253). */
function buildNesPulse440Rom() {
  const rom = new Uint8Array(16 + 16384 + 8192);
  rom[0] = 0x4e; rom[1] = 0x45; rom[2] = 0x53; rom[3] = 0x1a; // "NES\x1a"
  rom[4] = 1; // 1 x 16 KiB PRG
  rom[5] = 1; // 1 x 8 KiB CHR
  const prg = 16;
  const code = [
    0x78,                   // SEI
    0xa9, 0x01, 0x8d, 0x15, 0x40, // LDA #$01; STA $4015 (enable Pulse 1)
    0xa9, 0xbf, 0x8d, 0x00, 0x40, // LDA #$BF; STA $4000 (50% duty, halt, const vol 15)
    0xa9, 0x00, 0x8d, 0x01, 0x40, // LDA #$00; STA $4001 (sweep off)
    0xa9, 0xfd, 0x8d, 0x02, 0x40, // LDA #$FD; STA $4002 (timer lo = 253 -> 440.40 Hz)
    0xa9, 0x08, 0x8d, 0x03, 0x40, // LDA #$08; STA $4003 (timer hi = 0, trigger)
    0x4c, 0x1a, 0x80,             // JMP $801A (spin)
  ];
  rom.set(code, prg);
  // Reset vector at $FFFC/$FFFD (PRG offset 0x3FFC) -> $8000
  rom[prg + 0x3ffc] = 0x00;
  rom[prg + 0x3ffd] = 0x80;
  return rom;
}

/** GB / GBC: 32 KiB SM83 ROM driving CH1 at 439.84 Hz (freq = 0x6D6) with configurable NR51. */
function buildGbCh1Rom({ cgbFlag = 0x00, nr51 = 0x11 } = {}) {
  const rom = new Uint8Array(32768);
  // Entry at 0x0100: NOP; JP 0x0150
  rom[0x0100] = 0x00;
  rom[0x0101] = 0xc3;
  rom[0x0102] = 0x50;
  rom[0x0103] = 0x01;
  // Header metadata
  const title = cgbFlag ? "GBC-APU-TEST" : "GB-APU-TEST";
  for (let i = 0; i < title.length; i += 1) rom[0x0134 + i] = title.charCodeAt(i);
  rom[0x0143] = cgbFlag;
  rom[0x0147] = 0x00; // ROM-only
  rom[0x0148] = 0x00; // 32 KiB
  rom[0x0149] = 0x00; // No RAM
  let chk = 0;
  for (let i = 0x0134; i <= 0x014c; i += 1) chk = (chk - rom[i] - 1) & 0xff;
  rom[0x014d] = chk;

  const code = [
    0xf3,             // DI
    0x3e, 0x80, 0xe0, 0x26, // LD A, $80; LDH ($26), A (NR52 power on)
    0x3e, 0x77, 0xe0, 0x24, // LD A, $77; LDH ($24), A (NR50 max vol L+R)
    0x3e, nr51, 0xe0, 0x25, // LD A, nr51; LDH ($25), A (NR51 stereo pan)
    0x3e, 0x00, 0xe0, 0x10, // LD A, $00; LDH ($10), A (NR10 sweep off)
    0x3e, 0x80, 0xe0, 0x11, // LD A, $80; LDH ($11), A (NR11 50% duty)
    0x3e, 0xf0, 0xe0, 0x12, // LD A, $F0; LDH ($12), A (NR12 vol 15, no decay)
    0x3e, 0xd6, 0xe0, 0x13, // LD A, $D6; LDH ($13), A (NR13 freq lo -> 0x6D6 = 1750 -> 439.84 Hz)
    0x3e, 0x86, 0xe0, 0x14, // LD A, $86; LDH ($14), A (NR14 trigger + freq hi 6)
    0x18, 0xfe,             // JR -2
  ];
  rom.set(code, 0x0150);
  return rom;
}

/** GBA: ARM7TDMI ROM driving PSG CH1 at 439.84 Hz (0x04000060..0x04000084). */
function buildGbaCh1Rom() {
  const rom = new Uint8Array(1024);
  const view = new DataView(rom.buffer);
  const put32 = (off, val) => view.setUint32(off, val >>> 0, true);
  // ARM helpers
  const movImm = (rd, imm8, rot = 0) =>
    (0xe3a00000 | ((rd & 0xf) << 12) | ((rot & 0xf) << 8) | (imm8 & 0xff)) >>> 0;
  const orrImm = (rd, rn, imm8, rot = 0) =>
    (0xe3800000 | ((rn & 0xf) << 16) | ((rd & 0xf) << 12) | ((rot & 0xf) << 8) | (imm8 & 0xff)) >>> 0;
  const strhImm = (rd, rn, off8) =>
    (0xe1c000b0 | ((rn & 0xf) << 16) | ((rd & 0xf) << 12) | (((off8 >> 4) & 0xf) << 8) | (off8 & 0xf)) >>> 0;

  // Entry branch at 0x00: B 0xC0 -> offset = (0xC0 - 0x08) >> 2 = 0x2E
  put32(0x00, 0xea00002e);
  // Header metadata (zero Nintendo logo bytes)
  const title = "GBA-APU-TEST";
  for (let i = 0; i < title.length; i += 1) rom[0xa0 + i] = title.charCodeAt(i);
  rom[0xb2] = 0x96;
  let chk = 0;
  for (let i = 0xa0; i <= 0xbc; i += 1) chk = (chk - rom[i]) & 0xff;
  rom[0xbd] = (chk - 0x19) & 0xff;

  let pc = 0xc0;
  const emit = (w) => { put32(pc, w); pc += 4; };
  emit(movImm(0, 0x04, 4));          // R0 = 0x04000000 (IO base)
  emit(movImm(1, 0x80, 0));          // R1 = 0x0080
  emit(strhImm(1, 0, 0x84));         // SOUNDCNT_X = 0x0080 (master enable)
  emit(movImm(1, 0x11, 12));         // R1 = 0x1100
  emit(orrImm(1, 1, 0x77, 0));       // R1 = 0x1177
  emit(strhImm(1, 0, 0x80));         // SOUNDCNT_L = 0x1177 (CH1 L+R, max vol)
  emit(movImm(1, 0x02, 0));          // R1 = 0x0002
  emit(strhImm(1, 0, 0x82));         // SOUNDCNT_H = 0x0002 (PSG 100%)
  emit(movImm(1, 0x00, 0));          // R1 = 0x0000
  emit(strhImm(1, 0, 0x60));         // SOUND1CNT_L = 0x0000 (sweep off)
  emit(movImm(1, 0xf0, 12));         // R1 = 0xF000
  emit(orrImm(1, 1, 0x80, 0));       // R1 = 0xF080 (vol 15, 50% duty)
  emit(strhImm(1, 0, 0x62));         // SOUND1CNT_H = 0xF080
  emit(movImm(1, 0x86, 12));         // R1 = 0x8600
  emit(orrImm(1, 1, 0xd6, 0));       // R1 = 0x86D6 (trigger + freq 1750 -> 439.84 Hz)
  emit(strhImm(1, 0, 0x64));         // SOUND1CNT_X = 0x86D6
  emit(0xeafffffe);                  // B .
  return rom;
}

/** DOS: flat 8086 .COM driving PIT Ch2 PC Speaker at 440.13 Hz (divisor = 2711 = 0x0A97). */
function buildDosSpeaker440Rom() {
  return Uint8Array.from([
    0xb0, 0xb6, 0xe6, 0x43, // MOV AL, 0xB6; OUT 0x43, AL (PIT Ch2 mode 3 square wave)
    0xb0, 0x97, 0xe6, 0x42, // MOV AL, 0x97; OUT 0x42, AL (divisor lo)
    0xb0, 0x0a, 0xe6, 0x42, // MOV AL, 0x0A; OUT 0x42, AL (divisor hi -> 2711 -> 440.13 Hz)
    0xb0, 0x03, 0xe6, 0x61, // MOV AL, 0x03; OUT 0x61, AL (gate + speaker enable)
    0xeb, 0xfe,             // JMP -2
  ]);
}

/** DOS: flat 8086 .COM driving AdLib OPL2 (0x388/0x389) channel 0 FM tone. */
function buildDosOpl2Rom() {
  const bytes = [];
  const outOpl = (reg, val) => {
    // MOV DX, 0x0388; MOV AL, reg; OUT DX, AL; INC DX; MOV AL, val; OUT DX, AL
    bytes.push(0xba, 0x88, 0x03, 0xb0, reg & 0xff, 0xee, 0x42, 0xb0, val & 0xff, 0xee);
  };
  outOpl(0x20, 0x01); // Modulator mult=1
  outOpl(0x40, 0x10); // Modulator level
  outOpl(0x60, 0xf0); // Modulator attack=15, decay=0
  outOpl(0x80, 0x77); // Modulator sustain/release
  outOpl(0x23, 0x01); // Carrier mult=1
  outOpl(0x43, 0x00); // Carrier max vol
  outOpl(0x63, 0xf0); // Carrier attack=15, decay=0
  outOpl(0x83, 0x77); // Carrier sustain/release
  outOpl(0xa0, 0x41); // F-num low
  outOpl(0xb0, 0x32); // Key-on + block 4 + F-num hi -> ~440 Hz
  bytes.push(0xeb, 0xfe); // JMP -2
  return Uint8Array.from(bytes);
}

/** SNES: 32 KiB LoROM uploading a looping 16-sample BRR square wave via IPL and playing S-DSP V0 at 439.94 Hz. */
function buildSnesDsp440Rom() {
  const rom = new Uint8Array(32768);
  const code = [];
  const emit = (...xs) => code.push(...xs);
  const ldaImm = (v) => emit(0xa9, v & 0xff);
  const staAbs = (addr) => emit(0x8d, addr & 0xff, (addr >> 8) & 0xff);

  // Clean-room 65816 init
  emit(0x78, 0x18, 0xfb, 0xe2, 0x30); // SEI; CLC; XCE; SEP #$30 (8-bit A/X/Y)

  // IPL transfer 1: upload 4-byte DIR table at ARAM $0200 -> start=$0300, loop=$0300
  const dirBytes = [0x00, 0x03, 0x00, 0x03];
  ldaImm(0x00); staAbs(0x2142);
  ldaImm(0x02); staAbs(0x2143);
  ldaImm(0x01); staAbs(0x2141);
  ldaImm(0xcc); staAbs(0x2140);
  for (let i = 0; i < dirBytes.length; i += 1) {
    ldaImm(dirBytes[i]); staAbs(0x2141);
    ldaImm(i & 0xff); staAbs(0x2140);
  }

  // IPL transfer 2: upload 9-byte looping BRR square block at ARAM $0300
  // Header 0x93: shift=9, filter=0, loop=1, end=1; 8 samples +7 (0x77 x4), 8 samples -7 (0x99 x4)
  const brrBytes = [0x93, 0x77, 0x77, 0x77, 0x77, 0x99, 0x99, 0x99, 0x99];
  ldaImm(0x00); staAbs(0x2142);
  ldaImm(0x03); staAbs(0x2143);
  ldaImm(0x01); staAbs(0x2141);
  ldaImm((dirBytes.length + 2) & 0xff); staAbs(0x2140);
  for (let i = 0; i < brrBytes.length; i += 1) {
    ldaImm(brrBytes[i]); staAbs(0x2141);
    ldaImm(i & 0xff); staAbs(0x2140);
  }

  // Finish IPL transfer (jump to $0400 which contains 0x00 NOPs / idle)
  ldaImm(0x00); staAbs(0x2142);
  ldaImm(0x04); staAbs(0x2143);
  ldaImm(0x00); staAbs(0x2141);
  ldaImm((brrBytes.length + 2) & 0xff); staAbs(0x2140);

  // Direct S-DSP register commands ($2141=0, $2142=reg, $2143=val, $2140=0xDD)
  const dspWrite = (reg, val) => {
    ldaImm(0x00); staAbs(0x2141);
    ldaImm(reg); staAbs(0x2142);
    ldaImm(val); staAbs(0x2143);
    ldaImm(0xdd); staAbs(0x2140);
  };
  dspWrite(0x6c, 0x00); // FLG = unmute, clear soft reset
  dspWrite(0x0c, 0x7f); // MVOLL
  dspWrite(0x1c, 0x7f); // MVOLR
  dspWrite(0x5d, 0x02); // DIR = $0200
  dspWrite(0x00, 0x7f); // V0 VOLL
  dspWrite(0x01, 0x7f); // V0 VOLR
  dspWrite(0x02, 0x85); // V0 PITCH lo (901 = 0x0385 -> 32000*(901/4096)/16 = 439.94 Hz)
  dspWrite(0x03, 0x03); // V0 PITCH hi
  dspWrite(0x04, 0x00); // V0 SRCN = 0
  dspWrite(0x05, 0x00); // V0 ADSR1 = 0 (use direct GAIN)
  dspWrite(0x07, 0x7f); // V0 GAIN = direct max
  dspWrite(0x4c, 0x01); // KON = Voice 0

  emit(0x80, 0xfe); // BRA -2

  rom.set(code, 0x0000);

  // Internal LoROM header at $7FC0..$7FFF
  const title = "SNES APU 440 TEST    ";
  for (let i = 0; i < 21; i += 1) rom[0x7fc0 + i] = title.charCodeAt(i);
  rom[0x7fd5] = 0x20; // LoROM
  rom[0x7fd6] = 0x00; // ROM only
  rom[0x7fd7] = 0x05; // 32 KiB
  rom[0x7fd8] = 0x00; // 0 RAM
  // Reset vector at $7FFC/$7FFD -> $8000
  rom[0x7ffc] = 0x00;
  rom[0x7ffd] = 0x80;
  // LoROM checksum
  rom[0x7fdc] = 0xff; rom[0x7fdd] = 0xff; rom[0x7fde] = 0x00; rom[0x7fdf] = 0x00;
  let sum = 0;
  for (let i = 0; i < rom.length; i += 1) sum = (sum + rom[i]) & 0xffff;
  const comp = sum ^ 0xffff;
  rom[0x7fdc] = comp & 0xff;
  rom[0x7fdd] = (comp >> 8) & 0xff;
  rom[0x7fde] = sum & 0xff;
  rom[0x7fdf] = (sum >> 8) & 0xff;
  return rom;
}

/** Genesis: 8 KiB M68K ROM driving SN76489 PSG Ch0 at 440.40 Hz (period 0x0FE = 254). */
function buildGenesisPsg440Rom() {
  const rom = new Uint8Array(8192);
  const view = new DataView(rom.buffer);
  // 68K Vector table
  view.setUint32(0x0000, 0x00fffe00, false); // Initial SP
  view.setUint32(0x0004, 0x00000200, false); // Initial PC
  // Sega Mega Drive Header at 0x0100
  const magic = "SEGA MEGA DRIVE ";
  for (let i = 0; i < 16; i += 1) rom[0x0100 + i] = magic.charCodeAt(i);
  const title = "GENESIS APU 440 TEST";
  for (let i = 0; i < title.length; i += 1) rom[0x0120 + i] = title.charCodeAt(i);
  view.setUint32(0x01a0, 0x00000000, false);
  view.setUint32(0x01a4, rom.length - 1, false);

  // 68K code at 0x0200: MOVE.B #imm8, ($00C00011).L
  let pos = 0x0200;
  const w16 = (v) => { view.setUint16(pos, v & 0xffff, false); pos += 2; };
  const moveBImmAbsL = (addr, val) => {
    w16(0x13fc);
    w16(val & 0xff);
    w16((addr >>> 16) & 0xffff);
    w16(addr & 0xffff);
  };
  moveBImmAbsL(0x00c00011, 0x8e); // Latch Ch0 tone lo = 0xE
  moveBImmAbsL(0x00c00011, 0x0f); // Ch0 tone hi = 0x0F -> 0x0FE (254 -> 440.40 Hz)
  moveBImmAbsL(0x00c00011, 0x90); // Ch0 atten = 0 (max)
  w16(0x60fe);                    // BRA.S -2

  // Sega header checksum at 0x018E
  let sum = 0;
  for (let i = 0x0200; i < rom.length; i += 2) sum = (sum + view.getUint16(i, false)) & 0xffff;
  view.setUint16(0x018e, sum, false);
  return rom;
}

/** Genesis: 8 KiB M68K ROM driving YM2612 Ch0 FM (Alg 7 OP1). */
function buildGenesisYm2612Rom() {
  const rom = new Uint8Array(8192);
  const view = new DataView(rom.buffer);
  view.setUint32(0x0000, 0x00fffe00, false);
  view.setUint32(0x0004, 0x00000200, false);
  const magic = "SEGA MEGA DRIVE ";
  for (let i = 0; i < 16; i += 1) rom[0x0100 + i] = magic.charCodeAt(i);
  view.setUint32(0x01a4, rom.length - 1, false);

  let pos = 0x0200;
  const w16 = (v) => { view.setUint16(pos, v & 0xffff, false); pos += 2; };
  const moveBImmAbsL = (addr, val) => {
    w16(0x13fc);
    w16(val & 0xff);
    w16((addr >>> 16) & 0xffff);
    w16(addr & 0xffff);
  };
  const ymWrite = (reg, val) => {
    moveBImmAbsL(0x00a04000, reg);
    moveBImmAbsL(0x00a04001, val);
  };
  ymWrite(0xb0, 0x07); // Ch0 Algorithm 7 (all 4 ops carriers)
  ymWrite(0xb4, 0xc0); // L+R panning
  ymWrite(0x30, 0x01); // OP1 MUL=1
  ymWrite(0x40, 0x00); // OP1 TL=0 (max)
  ymWrite(0x50, 0x1f); // OP1 AR=31 (instant attack)
  ymWrite(0x60, 0x00); // OP1 D1R=0
  ymWrite(0x70, 0x00); // OP1 D2R=0
  ymWrite(0x80, 0x0f); // OP1 D1L=0, RR=15
  ymWrite(0xa4, 0x22); // Block 4, Fnum hi
  ymWrite(0xa0, 0x69); // Fnum lo
  ymWrite(0x28, 0x10); // Key On OP1, Ch0
  w16(0x60fe);         // BRA.S -2

  let sum = 0;
  for (let i = 0x0200; i < rom.length; i += 2) sum = (sum + view.getUint16(i, false)) & 0xffff;
  view.setUint16(0x018e, sum, false);
  return rom;
}

/** PSX: PS-X EXE uploading a 28-sample looping ADPCM square wave via SPU PIO and playing V0 at 441.05 Hz. */
function buildPsxSpu441Rom() {
  const HEADER_SIZE = 2048;
  const CODE_SIZE = 2048;
  const exe = new Uint8Array(HEADER_SIZE + CODE_SIZE);
  const view = new DataView(exe.buffer);
  const magic = "PS-X EXE";
  for (let i = 0; i < magic.length; i += 1) exe[i] = magic.charCodeAt(i);
  view.setUint32(0x10, 0x80010000, true); // PC
  view.setUint32(0x14, 0x80020000, true); // GP
  view.setUint32(0x18, 0x80010000, true); // Load addr
  view.setUint32(0x1c, CODE_SIZE, true);  // Code size
  view.setUint32(0x30, 0x801ffff0, true); // SP

  const words = [];
  const iType = (op, rs, rt, imm) =>
    (((op & 0x3f) << 26) | ((rs & 0x1f) << 21) | ((rt & 0x1f) << 16) | (imm & 0xffff)) >>> 0;
  const lui = (rt, imm) => words.push(iType(0x0f, 0, rt, imm));
  const ori = (rt, rs, imm) => words.push(iType(0x0d, rs, rt, imm));
  const sh = (rt, off, rs) => words.push(iType(0x29, rs, rt, off));
  const T0 = 8;
  const T1 = 9;
  const writeSpu16 = (offset, val) => {
    ori(T1, 0, val & 0xffff);
    sh(T1, offset, T0);
  };

  lui(T0, 0x1f80); // T0 = 0x1F800000
  // Upload 16-byte looping ADPCM square wave to SPU RAM 0x1000 (0x0200 * 8)
  writeSpu16(0x1da6, 0x0200);
  // Byte 0 = 0x00 (filter=0, shift=0 -> full scale), Byte 1 = 0x03 (end + repeat)
  // Bytes 2..8 (14 nibbles) = 0x7 (+7), Bytes 9..15 (14 nibbles) = 0x9 (-7)
  const adpcmHalfwords = [0x0300, 0x7777, 0x7777, 0x7777, 0x9977, 0x9999, 0x9999, 0x9999];
  for (const hw of adpcmHalfwords) writeSpu16(0x1da8, hw);

  // Main volume + SPUCNT enable/unmute
  writeSpu16(0x1d80, 0x3fff); // MVOLL
  writeSpu16(0x1d82, 0x3fff); // MVOLR
  writeSpu16(0x1daa, 0xc000); // SPUCNT = Enable + Unmute

  // Voice 0 registers (0x1C00..0x1C0E)
  writeSpu16(0x1c00, 0x3fff); // V0 VOLL
  writeSpu16(0x1c02, 0x3fff); // V0 VOLR
  writeSpu16(0x1c04, 0x047b); // V0 PITCH = 1147 -> 44100*(1147/4096)/28 = 441.05 Hz
  writeSpu16(0x1c06, 0x0200); // V0 START_ADDR / 8
  writeSpu16(0x1c08, 0x000f); // V0 ADSR1 (fast attack)
  writeSpu16(0x1c0a, 0x1f00); // V0 ADSR2 (infinite sustain)
  writeSpu16(0x1c0e, 0x0200); // V0 REPEAT_ADDR / 8

  writeSpu16(0x1d88, 0x0001); // KON Voice 0

  // Infinite loop: BEQ zero, zero, -1; NOP
  words.push(iType(0x04, 0, 0, 0xffff));
  words.push(0x00000000);

  for (let i = 0; i < words.length; i += 1) {
    view.setUint32(HEADER_SIZE + i * 4, words[i], true);
  }
  return exe;
}

/** N64: .z64 big-endian ROM filling RDRAM with a 441 Hz stereo square wave and streaming via AI DMA. */
function buildN64Ai441Rom() {
  const rom = new Uint8Array(8192);
  const view = new DataView(rom.buffer);
  // .z64 big-endian header
  view.setUint32(0x00, 0x80371240, false); // PI BSD DOM1 magic
  view.setUint32(0x08, 0x80000400, false); // Entry PC (KSEG0)
  const title = "N64 AI 441 TEST     ";
  for (let i = 0; i < 20; i += 1) rom[0x20 + i] = title.charCodeAt(i);

  const words = [];
  const encR = (rs, rt, rd, sa, fn) =>
    (((rs & 0x1f) << 21) | ((rt & 0x1f) << 16) | ((rd & 0x1f) << 11) | ((sa & 0x1f) << 6) | (fn & 0x3f)) >>> 0;
  const encI = (op, rs, rt, imm) =>
    (((op & 0x3f) << 26) | ((rs & 0x1f) << 21) | ((rt & 0x1f) << 16) | (imm & 0xffff)) >>> 0;
  const lui = (rt, imm) => words.push(encI(0x0f, 0, rt, imm));
  const ori = (rt, rs, imm) => words.push(encI(0x0d, rs, rt, imm));
  const addiu = (rt, rs, imm) => words.push(encI(0x09, rs, rt, imm));
  const lw = (rt, off, rs) => words.push(encI(0x23, rs, rt, off));
  const sw = (rt, off, rs) => words.push(encI(0x2b, rs, rt, off));
  const sltiu = (rt, rs, imm) => words.push(encI(0x0b, rs, rt, imm));
  const and_ = (rd, rs, rt) => words.push(encR(rs, rt, rd, 0, 0x24));
  const bne = (rs, rt, rel) => words.push(encI(0x05, rs, rt, rel));
  const nop = () => words.push(0x00000000);

  const T0 = 8, T1 = 9, T2 = 10, T3 = 11, T4 = 12, T5 = 13, T6 = 14, T7 = 15;

  // Fill RDRAM 0x80100000 with 8 periods of 100 stereo frames (3200 bytes = 800 words)
  // Each stereo frame = 1 word: +16384 stereo = 0x40004000, -16384 stereo = 0xC000C000
  lui(T0, 0x8010);        // T0 = write ptr (0x80100000)
  ori(T1, 0, 8);          // T1 = period counter = 8
  lui(T2, 0x4000); ori(T2, T2, 0x4000); // T2 = +16384 L/R
  lui(T3, 0xc000); ori(T3, T3, 0xc000); // T3 = -16384 L/R

  const periodLoop = words.length;
  ori(T4, 0, 50);         // 50 positive samples
  const posLoop = words.length;
  sw(T2, 0, T0);
  addiu(T0, T0, 4);
  addiu(T4, T4, 0xffff);
  bne(T4, 0, posLoop - (words.length + 1));
  nop();

  ori(T4, 0, 50);         // 50 negative samples
  const negLoop = words.length;
  sw(T3, 0, T0);
  addiu(T0, T0, 4);
  addiu(T4, T4, 0xffff);
  bne(T4, 0, negLoop - (words.length + 1));
  nop();

  addiu(T1, T1, 0xffff);
  bne(T1, 0, periodLoop - (words.length + 1));
  nop();

  // Configure AI at 0xA4500000
  lui(T5, 0xa450);        // T5 = AI base
  ori(T6, 0, 1103);       // AI_DACRATE = 1103 -> 48681812 / 1104 = 44095.8 Hz
  sw(T6, 0x10, T5);
  ori(T6, 0, 15);         // AI_BITRATE = 15
  sw(T6, 0x14, T5);
  ori(T6, 0, 1);          // AI_CONTROL = 1 (DMA enable)
  sw(T6, 0x08, T5);

  lui(T7, 0x8000);        // T7 = AI_STATUS full bit mask (bit 31)
  lui(T2, 0x0010);        // T2 = RDRAM phys addr 0x00100000
  ori(T3, 0, 3200);       // T3 = AI_LEN = 3200 bytes (800 stereo frames)

  const dmaLoop = words.length;
  lw(T4, 0x0c, T5);       // T4 = AI_STATUS
  and_(T4, T4, T7);       // Check bit 31 (DMA FIFO full)
  bne(T4, 0, dmaLoop - (words.length + 1));
  nop();
  sw(T2, 0x00, T5);       // AI_DRAM_ADDR = 0x00100000
  sw(T3, 0x04, T5);       // AI_LEN = 3200
  // Unconditional loop back to dmaLoop (T3 != 0)
  bne(T3, 0, dmaLoop - (words.length + 1));
  nop();

  // Suppress unused helper warning
  void sltiu;

  for (let i = 0; i < words.length; i += 1) {
    view.setUint32(0x1000 + i * 4, words[i], false);
  }
  return rom;
}

/** CHIP-8 / SUPER-CHIP: 6-byte ROM setting ST=60 and looping (440 Hz beep). */
function buildChip8BeepRom() {
  return Uint8Array.from([
    0x60, 0x3c, // LD V0, 60
    0xf0, 0x18, // LD ST, V0
    0x12, 0x04, // JP 0x204
  ]);
}

/** XO-CHIP: ROM loading 16-byte alternating pattern (0xFF, 0x00 x8 -> 250 Hz at pitch=64) and setting ST=60. */
function buildXochipPattern250Rom() {
  const rom = new Uint8Array(32);
  rom.set([
    0x60, 0x40, // LD V0, 64 (pitch = 64 -> 4000 bits/s)
    0xf0, 0x3a, // PITCH V0
    0xa2, 0x10, // LD I, 0x210
    0xf0, 0x02, // AUDIO (load 16-byte pattern from I)
    0x60, 0x3c, // LD V0, 60
    0xf0, 0x18, // LD ST, V0
    0x12, 0x0c, // JP 0x20C
  ], 0);
  // 16-byte pattern at 0x210 (offset 16): 8 cycles of 8x1 + 8x0 -> 4000 / 16 = 250 Hz
  for (let i = 0; i < 16; i += 1) {
    rom[16 + i] = (i & 1) === 0 ? 0xff : 0x00;
  }
  return rom;
}

/** MicroW8: minimal valid guest WASM exporting memory (4 pages), upd(), and snd(i32)->f32 (441 Hz square). */
function buildMicrow8Snd441Wasm() {
  const encodeUleb = (v) => {
    const out = [];
    let n = v >>> 0;
    do {
      let b = n & 0x7f;
      n >>>= 7;
      if (n !== 0) b |= 0x80;
      out.push(b);
    } while (n !== 0);
    return out;
  };
  const encodeSleb = (v) => {
    const out = [];
    let n = v | 0;
    let more = true;
    while (more) {
      let b = n & 0x7f;
      n >>= 7;
      if ((n === 0 && (b & 0x40) === 0) || (n === -1 && (b & 0x40) !== 0)) {
        more = false;
      } else {
        b |= 0x80;
      }
      out.push(b);
    }
    return out;
  };
  const f32Bytes = (val) => {
    const b = new ArrayBuffer(4);
    new DataView(b).setFloat32(0, val, true);
    return [...new Uint8Array(b)];
  };
  const section = (id, payload) => [id, ...encodeUleb(payload.length), ...payload];
  const str = (s) => [s.length, ...[...s].map((c) => c.charCodeAt(0))];

  // Type section: 0: ()->(), 1: (i32)->(f32)
  const typeSec = section(1, [
    2,
    0x60, 0, 0,
    0x60, 1, 0x7f, 1, 0x7d,
  ]);
  // Function section: func 0 -> type 0, func 1 -> type 1
  const funcSec = section(3, [2, 0, 1]);
  // Memory section: 1 memory, limits min=4 max=4 (256 KiB)
  const memSec = section(5, [1, 0x01, 4, 4]);
  // Export section: "memory" (mem 0), "upd" (func 0), "snd" (func 1)
  const expSec = section(7, [
    3,
    ...str("memory"), 0x02, 0,
    ...str("upd"), 0x00, 0,
    ...str("snd"), 0x00, 1,
  ]);
  // Code bodies
  const updBody = [0, 0x0b]; // 0 locals, end
  const sndBody = [
    0,                          // 0 locals
    0x20, 0,                    // local.get 0 (sampleIndex)
    0x41, ...encodeSleb(100),   // i32.const 100 (44100 / 100 = 441 Hz)
    0x70,                       // i32.rem_u
    0x41, ...encodeSleb(50),    // i32.const 50
    0x49,                       // i32.lt_u
    0x04, 0x7d,                 // if (result f32)
    0x43, ...f32Bytes(0.5),     //   f32.const 0.5
    0x05,                       // else
    0x43, ...f32Bytes(-0.5),    //   f32.const -0.5
    0x0b,                       // end
    0x0b,                       // end
  ];
  const codeSec = section(10, [
    2,
    ...encodeUleb(updBody.length), ...updBody,
    ...encodeUleb(sndBody.length), ...sndBody,
  ]);

  return Uint8Array.from([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...typeSec,
    ...funcSec,
    ...memSec,
    ...expSec,
    ...codeSec,
  ]);
}

// ---------------------------------------------------------------------------
// 1. Zero-Import & Audio PCM ABI v1 Verification (all 9 Zig .wasm cores)
// ---------------------------------------------------------------------------

test("All 9 Zig WASM cores have 0 imports, plaza_abi_version === 1, and uniform 44.1 kHz Audio PCM ABI v1 exports", () => {
  const cores = [
    { sys: "nes", prefix: "nes", wasm: "nes/core/nes_core.wasm" },
    { sys: "gb", prefix: "gb", wasm: "gb/core/gb_core.wasm" },
    { sys: "gba", prefix: "gba", wasm: "gba/core/gba_core.wasm" },
    { sys: "dos", prefix: "dos", wasm: "dos/core/dos_core.wasm" },
    { sys: "snes", prefix: "snes", wasm: "snes/core/snes_core.wasm" },
    { sys: "genesis", prefix: "genesis", wasm: "genesis/core/genesis_core.wasm" },
    { sys: "psx", prefix: "psx", wasm: "psx/core/psx_core.wasm" },
    { sys: "n64", prefix: "n64", wasm: "n64/core/n64_core.wasm" },
    { sys: "chip8", prefix: "chip8", wasm: "chip8/core/chip8_core.wasm" },
  ];

  for (const { sys, prefix, wasm } of cores) {
    const wasmBytes = fs.readFileSync(path.join(FIXTURES, wasm));
    const mod = new WebAssembly.Module(wasmBytes);
    assert.equal(
      WebAssembly.Module.imports(mod).length,
      0,
      `${sys} core must declare 0 WASM imports`
    );

    const inst = new WebAssembly.Instance(mod, {});
    const exp = inst.exports;
    assert.equal(typeof exp.plaza_abi_version, "function", `${sys} missing plaza_abi_version`);
    assert.equal(exp.plaza_abi_version(), 1, `${sys} plaza_abi_version must equal 1`);

    const getPtr = exp[`${prefix}_get_audio_ptr`];
    const getLen = exp[`${prefix}_get_audio_len`];
    const getRate = exp[`${prefix}_get_audio_sample_rate`];
    assert.equal(typeof getPtr, "function", `${sys} missing ${prefix}_get_audio_ptr`);
    assert.equal(typeof getLen, "function", `${sys} missing ${prefix}_get_audio_len`);
    assert.equal(typeof getRate, "function", `${sys} missing ${prefix}_get_audio_sample_rate`);

    assert.equal(getRate() >>> 0, EXPECTED_SAMPLE_RATE, `${sys} sample rate must be 44100`);
    assert.equal(getLen() >>> 0, 0, `${sys} audio len must be 0 before stepping`);
    assert.ok((getPtr() >>> 0) > 0, `${sys} audio ptr must be > 0`);
  }
});

// ---------------------------------------------------------------------------
// 2. Registry & Adapter Descriptor Audio Capability Parity
// ---------------------------------------------------------------------------

test("system-registry.mjs reports capabilities.audio === 'pcm' for all 10 newly audible systems and matches adapter descriptors", () => {
  const pcmSystems = [
    ["nes", () => createNesAdapter()],
    ["gb", () => createGbAdapter({ systemId: "gb" })],
    ["gbc", () => createGbAdapter({ systemId: "gbc" })],
    ["gba", () => createGbaAdapter()],
    ["dos", () => createDosAdapter()],
    ["snes", () => createSnesAdapter()],
    ["genesis", () => createGenesisAdapter()],
    ["psx", () => createPsxAdapter()],
    ["n64", () => createN64Adapter()],
    ["microw8", () => createMicrow8Adapter()],
  ];

  for (const [id, factory] of pcmSystems) {
    const reg = defaultRegistry.get(id);
    assert.ok(reg, `registry missing ${id}`);
    assert.equal(reg.capabilities.audio, "pcm", `registry ${id} audio capability must be "pcm"`);
    const adapter = factory();
    assert.equal(
      adapter.describe().capabilities.audio,
      "pcm",
      `adapter ${id} describe().capabilities.audio must match registry ("pcm")`
    );
    assert.equal(typeof adapter.getAudioPcm, "function", `adapter ${id} must expose getAudioPcm()`);
  }

  // Preserved non-PCM audio capability classifications
  assert.equal(defaultRegistry.get("chip8").capabilities.audio, "beep");
  assert.equal(defaultRegistry.get("superchip").capabilities.audio, "beep");
  assert.equal(defaultRegistry.get("xochip").capabilities.audio, "pattern");
  assert.equal(defaultRegistry.get("wasm4").capabilities.audio, "tone");
  assert.equal(defaultRegistry.get("uxn").capabilities.audio, "tone");
  assert.equal(defaultRegistry.get("zmachine").capabilities.audio, "none");
  assert.equal(defaultRegistry.get("glulx").capabilities.audio, "none");
  for (const id of ["tic80", "pico8", "liko12", "pyxel", "lowres-nx", "vircon32", "zzt", "makecode-arcade"]) {
    assert.equal(defaultRegistry.get(id).capabilities.audio, "tone", `${id} must declare tone audio (event-driven WebAudio synthesis)`);
  }
});

// ---------------------------------------------------------------------------
// 3. Per-System Deterministic Audio Oracles (All 13 Profiles)
// ---------------------------------------------------------------------------

const coreWasmCache = new Map();
function loadCoreWasm(relPath) {
  if (!coreWasmCache.has(relPath)) {
    coreWasmCache.set(relPath, fs.readFileSync(path.join(FIXTURES, relPath)));
  }
  return coreWasmCache.get(relPath);
}

const PROFILE_ORACLES = [
  {
    id: "nes",
    name: "NES 2A03 Pulse 1 (440 Hz)",
    create: () => createNesAdapter({ coreWasmBytes: loadCoreWasm("nes/core/nes_core.wasm") }),
    toneRom: () => buildNesPulse440Rom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "nes/homebrew.nes")),
    expectedHz: 440.4,
    warmupFrames: 2,
    measureFrames: 12,
    minRms: 0.01,
    silentExpectNull: false,
  },
  {
    id: "gb",
    name: "Game Boy DMG SM83 CH1 (440 Hz)",
    create: () => createGbAdapter({ systemId: "gb", coreWasmBytes: loadCoreWasm("gb/core/gb_core.wasm") }),
    toneRom: () => buildGbCh1Rom({ cgbFlag: 0x00, nr51: 0x11 }),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "gb/homebrew.gb")),
    expectedHz: 439.84,
    warmupFrames: 1,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "gbc",
    name: "Game Boy Color CGB SM83 CH1 (440 Hz)",
    create: () => createGbAdapter({ systemId: "gbc", coreWasmBytes: loadCoreWasm("gb/core/gb_core.wasm") }),
    toneRom: () => buildGbCh1Rom({ cgbFlag: 0x80, nr51: 0x11 }),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "gb/homebrew.gbc")),
    expectedHz: 439.84,
    warmupFrames: 1,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "gba",
    name: "GBA Sound CH1 (440 Hz)",
    create: () => createGbaAdapter({ coreWasmBytes: loadCoreWasm("gba/core/gba_core.wasm") }),
    toneRom: () => buildGbaCh1Rom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "gba/homebrew.gba")),
    expectedHz: 439.84,
    warmupFrames: 1,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "dos",
    name: "DOS PIT Ch2 PC Speaker (440 Hz)",
    create: () => createDosAdapter({ coreWasmBytes: loadCoreWasm("dos/core/dos_core.wasm") }),
    toneRom: () => buildDosSpeaker440Rom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "dos/homebrew.com")),
    expectedHz: 440.13,
    warmupFrames: 1,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "snes",
    name: "SNES IPL ARAM BRR + S-DSP Voice 0 (440 Hz)",
    create: () => createSnesAdapter({ coreWasmBytes: loadCoreWasm("snes/core/snes_core.wasm") }),
    toneRom: () => buildSnesDsp440Rom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "snes/homebrew.sfc")),
    expectedHz: 439.94,
    warmupFrames: 2,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "genesis",
    name: "Genesis SN76489 PSG Ch0 (440 Hz)",
    create: () => createGenesisAdapter({ coreWasmBytes: loadCoreWasm("genesis/core/genesis_core.wasm") }),
    toneRom: () => buildGenesisPsg440Rom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "genesis/homebrew.md")),
    expectedHz: 440.4,
    warmupFrames: 1,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "psx",
    name: "PSX SPU Voice 0 ADPCM (441 Hz)",
    create: () => createPsxAdapter({ coreWasmBytes: loadCoreWasm("psx/core/psx_core.wasm") }),
    toneRom: () => buildPsxSpu441Rom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "psx/homebrew.exe")),
    expectedHz: 441.05,
    warmupFrames: 2,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "n64",
    name: "N64 AI DMA RDRAM Stereo PCM (441 Hz)",
    create: () => createN64Adapter({ coreWasmBytes: loadCoreWasm("n64/core/n64_core.wasm") }),
    toneRom: () => buildN64Ai441Rom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "n64/homebrew.z64")),
    expectedHz: 440.96,
    warmupFrames: 2,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "chip8",
    name: "CHIP-8 440 Hz Beep",
    create: () => createChip8Adapter({ systemId: "chip8", coreWasmBytes: loadCoreWasm("chip8/core/chip8_core.wasm") }),
    toneRom: () => buildChip8BeepRom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "chip8/base_smoke.ch8")),
    expectedHz: 440.0,
    warmupFrames: 1,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "superchip",
    name: "SUPER-CHIP 440 Hz Beep",
    create: () => createChip8Adapter({ systemId: "superchip", coreWasmBytes: loadCoreWasm("chip8/core/chip8_core.wasm") }),
    toneRom: () => buildChip8BeepRom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "chip8/schip_hires_smoke.ch8")),
    expectedHz: 440.0,
    warmupFrames: 1,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "xochip",
    name: "XO-CHIP 128-bit Audio Pattern (250 Hz)",
    create: () => createChip8Adapter({ systemId: "xochip", coreWasmBytes: loadCoreWasm("chip8/core/chip8_core.wasm") }),
    toneRom: () => buildXochipPattern250Rom(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "chip8/xochip_dualplane_smoke.ch8")),
    expectedHz: 250.0,
    warmupFrames: 1,
    measureFrames: 12,
    minRms: 0.05,
    silentExpectNull: false,
  },
  {
    id: "microw8",
    name: "MicroW8 Guest snd(i32)->f32 (441 Hz)",
    create: () => createMicrow8Adapter(),
    toneRom: () => buildMicrow8Snd441Wasm(),
    silentRom: () => fs.readFileSync(path.join(FIXTURES, "microw8/beacon.wasm")),
    expectedHz: 441.0,
    warmupFrames: 0,
    measureFrames: 12,
    minRms: 0.1,
    silentExpectNull: true,
  },
];

for (const spec of PROFILE_ORACLES) {
  test(`[${spec.id}] ${spec.name}: RMS, Goertzel frequency (+/-2.5%), silence, SHA-256 determinism, save/load parity & defensive copy`, async () => {
    const toneBytes = spec.toneRom();
    const silentBytes = spec.silentRom();

    // --- A. Tone generation, RMS, Goertzel peak frequency, Defensive Copy ---
    const a1 = spec.create();
    const loadRes1 = await a1.load(toneBytes, { cartId: `${spec.id}-tone` });
    assert.equal(loadRes1.ok, true, `${spec.id} tone ROM load failed: ${JSON.stringify(loadRes1)}`);
    assert.equal(a1.getAudioPcm(), null, `${spec.id} getAudioPcm() must be null before first runFrame`);
    a1.resume();

    for (let i = 0; i < spec.warmupFrames; i += 1) a1.runFrame();

    // Defensive copy invariant on an active frame
    a1.runFrame();
    const copy1 = a1.getAudioPcm();
    assert.ok(copy1 !== null);
    const original0 = copy1.samples[0];
    copy1.samples[0] = original0 ^ 0x7fff;
    const copy2 = a1.getAudioPcm();
    assert.equal(
      copy2.samples[0],
      original0,
      `${spec.id} mutating getAudioPcm().samples must not alter subsequent reads`
    );

    const measuredPcm = collectFramesPcm(a1, spec.measureFrames);
    const stats = computeStats(measuredPcm);
    assert.ok(
      stats.rms > spec.minRms,
      `${spec.id} expected RMS > ${spec.minRms}, got ${stats.rms.toFixed(5)} (maxAbs=${stats.maxAbs})`
    );

    const { peakHz } = estimateDominantFreq(measuredPcm, EXPECTED_SAMPLE_RATE, 120, 1200, 1);
    const relErr = Math.abs(peakHz - spec.expectedHz) / spec.expectedHz;
    assert.ok(
      relErr <= 0.025,
      `${spec.id} dominant frequency ${peakHz} Hz outside +/-2.5% of expected ${spec.expectedHz} Hz (err=${(relErr * 100).toFixed(2)}%)`
    );

    // --- B. Cross-Instance Bit-Exact SHA-256 Determinism ---
    const a2 = spec.create();
    const loadRes2 = await a2.load(toneBytes, { cartId: `${spec.id}-tone` });
    assert.equal(loadRes2.ok, true);
    a2.resume();
    for (let i = 0; i < spec.warmupFrames + 1; i += 1) a2.runFrame();
    const measuredPcm2 = collectFramesPcm(a2, spec.measureFrames);
    assert.equal(
      sha256Int16(measuredPcm),
      sha256Int16(measuredPcm2),
      `${spec.id} two fresh instances must produce bit-exact identical PCM SHA-256`
    );

    // --- C. Save/Load State Parity ---
    const snap = a1.snapshot();
    assert.equal(snap.ok, true, `${spec.id} snapshot() failed: ${JSON.stringify(snap)}`);
    const envelope = snap.envelope ?? snap;
    const afterSnapA = collectFramesPcm(a1, 8);
    const restoreRes = a1.restore(envelope);
    assert.equal(restoreRes.ok, true, `${spec.id} restore() failed: ${JSON.stringify(restoreRes)}`);
    a1.resume();
    const afterSnapB = collectFramesPcm(a1, 8);
    assert.equal(
      sha256Int16(afterSnapA),
      sha256Int16(afterSnapB),
      `${spec.id} save/restore must produce bit-exact identical PCM SHA-256`
    );

    // --- D. Silence Oracle ---
    const silentAdapter = spec.create();
    const silentLoad = await silentAdapter.load(silentBytes, { cartId: `${spec.id}-silent` });
    assert.equal(silentLoad.ok, true);
    silentAdapter.resume();
    for (let i = 0; i < spec.warmupFrames; i += 1) silentAdapter.runFrame();
    for (let i = 0; i < 4; i += 1) {
      silentAdapter.runFrame();
      const sPcm = silentAdapter.getAudioPcm();
      if (spec.silentExpectNull) {
        assert.equal(sPcm, null, `${spec.id} without snd export must return null PCM`);
      } else {
        assert.ok(sPcm !== null, `${spec.id} silent frame must still emit valid PCM buffer`);
        assert.equal(sPcm.sampleRate, EXPECTED_SAMPLE_RATE);
        assert.equal(sPcm.channels, 2);
        assert.equal(sPcm.samples.length, EXPECTED_SAMPLES_PER_FRAME);
        const sStats = computeStats(sPcm.samples);
        assert.equal(sStats.maxAbs, 0, `${spec.id} silent ROM must produce exact-zero PCM (got maxAbs=${sStats.maxAbs})`);
      }
    }
  });
}

// ---------------------------------------------------------------------------
// 4. Secondary Hardware Feature Oracles (GB stereo NR51, DOS OPL2, Genesis YM2612)
// ---------------------------------------------------------------------------

test("Secondary hardware APU features: GB stereo NR51 panning, DOS AdLib OPL2 FM, and Genesis YM2612 FM", async () => {
  // GB left-only panning (NR51 = 0x10)
  const gbLeft = createGbAdapter({ systemId: "gb", coreWasmBytes: loadCoreWasm("gb/core/gb_core.wasm") });
  assert.equal((await gbLeft.load(buildGbCh1Rom({ cgbFlag: 0x00, nr51: 0x10 }), { cartId: "gb-pan-l" })).ok, true);
  gbLeft.resume();
  gbLeft.runFrame();
  const gbLeftPcm = collectFramesPcm(gbLeft, 4);
  const gbLeftStats = computeStats(gbLeftPcm);
  assert.ok(gbLeftStats.maxAbsL > 1000, `GB NR51=0x10 expected left signal, got maxAbsL=${gbLeftStats.maxAbsL}`);
  assert.equal(gbLeftStats.maxAbsR, 0, `GB NR51=0x10 expected silent right channel, got maxAbsR=${gbLeftStats.maxAbsR}`);

  // DOS AdLib OPL2 FM synthesis (0x388/0x389)
  const dosOpl = createDosAdapter({ coreWasmBytes: loadCoreWasm("dos/core/dos_core.wasm") });
  assert.equal((await dosOpl.load(buildDosOpl2Rom(), { cartId: "dos-opl2" })).ok, true);
  dosOpl.resume();
  dosOpl.runFrame();
  const oplPcm = collectFramesPcm(dosOpl, 6);
  const oplStats = computeStats(oplPcm);
  assert.ok(oplStats.rms > 0.01, `DOS OPL2 expected RMS > 0.01, got ${oplStats.rms.toFixed(5)}`);

  // Genesis YM2612 FM synthesis ($A04000/$A04001)
  const genYm = createGenesisAdapter({ coreWasmBytes: loadCoreWasm("genesis/core/genesis_core.wasm") });
  assert.equal((await genYm.load(buildGenesisYm2612Rom(), { cartId: "genesis-ym2612" })).ok, true);
  genYm.resume();
  genYm.runFrame();
  const ymPcm = collectFramesPcm(genYm, 6);
  const ymStats = computeStats(ymPcm);
  assert.ok(ymStats.rms > 0.01, `Genesis YM2612 expected RMS > 0.01, got ${ymStats.rms.toFixed(5)}`);
});
