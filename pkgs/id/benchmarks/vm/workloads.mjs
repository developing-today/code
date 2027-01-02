/**
 * Pinned deterministic VM benchmark workloads for #31724.
 *
 * Workloads:
 * 1. `chip8-micro-js` — Pure JS typed-array CHIP-8 micro-VM executing real
 *    synthetic CHIP-8 opcodes (LD, ADD, XOR, DRW sprite with VF collision,
 *    SKP, timers, RND, JMP) over a 64x32 framebuffer with dirty-rect tracking
 *    and binary typed-array snapshot/restore.
 * 2. `wasm4-micro-wasm` — Valid import-free WebAssembly MVP binary (160x160 2bpp
 *    framebuffer in linear memory, 6,400 bytes) compiled and executed through
 *    Node's real `WebAssembly.validate`, `WebAssembly.compile`, and
 *    `WebAssembly.instantiate`.
 * 3. `loadAdapterWorkload(adapterPath, options)` — Dynamic loader for external
 *    Contract #3 adapters (`createAdapter(options)`).
 *
 * No sleeps, no hardcoded timings, no JSON/base64 per pixel.
 */

import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { performance } from "node:perf_hooks";
import { pathToFileURL } from "node:url";

export const DEFAULT_SEED_CHIP8 = 0x43484950;
export const DEFAULT_SEED_WASM4 = 0x5741534d;
export const DEFAULT_FRAMES = 120;
export const MAX_FUEL_PER_FRAME = 10_000_000;

export const BUDGET_PROFILES = Object.freeze({
  "60hz": Object.freeze({
    budgetClass: "60hz",
    targetFrameMs: 16.7,
    maxGuestP95Ms: 10.0,
    maxActionLatencyMs: null,
  }),
  "30hz": Object.freeze({
    budgetClass: "30hz",
    targetFrameMs: 33.3,
    maxGuestP95Ms: 20.0,
    maxActionLatencyMs: null,
  }),
  turn: Object.freeze({
    budgetClass: "turn",
    targetFrameMs: 250.0,
    maxGuestP95Ms: 150.0,
    maxActionLatencyMs: 250.0,
  }),
});

export function sha256Hex(data) {
  return `sha256:${crypto.createHash("sha256").update(data).digest("hex")}`;
}

function u32(value) {
  return value >>> 0;
}

function xorshift32(state) {
  let x = u32(state);
  x = u32(x ^ u32(x << 13));
  x = u32(x ^ (x >>> 17));
  x = u32(x ^ u32(x << 5));
  return x === 0 ? 1 : x;
}

export function generateInputStream(seed, frameCount) {
  const inputs = new Uint8Array(frameCount);
  let state = u32(seed ^ 0x9e3779b9) || 1;
  for (let i = 0; i < frameCount; i += 1) {
    state = xorshift32(state);
    inputs[i] = state & 0x0f;
  }
  return inputs;
}

// ---------------------------------------------------------------------------
// Minimal deterministic WebAssembly MVP encoder (no external dependencies)
// ---------------------------------------------------------------------------

function encodeUleb128(value) {
  const out = [];
  let v = value >>> 0;
  do {
    let byte = v & 0x7f;
    v >>>= 7;
    if (v !== 0) byte |= 0x80;
    out.push(byte);
  } while (v !== 0);
  return out;
}

function encodeSleb128(value) {
  const out = [];
  let v = value | 0;
  let more = true;
  while (more) {
    let byte = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (byte & 0x40) === 0) || (v === -1 && (byte & 0x40) !== 0)) {
      more = false;
    } else {
      byte |= 0x80;
    }
    out.push(byte);
  }
  return out;
}

function encodeVec(items) {
  return [...encodeUleb128(items.length), ...items.flat()];
}

function encodeString(str) {
  const bytes = [...Buffer.from(str, "utf8")];
  return [...encodeUleb128(bytes.length), ...bytes];
}

function encodeSection(id, payload) {
  return [id, ...encodeUleb128(payload.length), ...payload];
}

const OP = {
  block: 0x02,
  loop: 0x03,
  if_: 0x04,
  end: 0x0b,
  br: 0x0c,
  brIf: 0x0d,
  localGet: 0x20,
  localSet: 0x21,
  i32Load: 0x28,
  i32Load8u: 0x2d,
  i32Store: 0x36,
  i32Store8: 0x3a,
  i32Const: 0x41,
  i32Eqz: 0x45,
  i32LtU: 0x49,
  i32GeU: 0x4f,
  i32Add: 0x6a,
  i32Sub: 0x6b,
  i32Mul: 0x6c,
  i32RemU: 0x70,
  i32And: 0x71,
  i32Xor: 0x73,
  i32Shl: 0x74,
  i32ShrU: 0x76,
};

function i32Const(n) {
  return [OP.i32Const, ...encodeSleb128(n)];
}

function localGet(idx) {
  return [OP.localGet, ...encodeUleb128(idx)];
}

function localSet(idx) {
  return [OP.localSet, ...encodeUleb128(idx)];
}

function i32Load(offset = 0) {
  return [OP.i32Load, 0x02, ...encodeUleb128(offset)];
}

function i32Store(offset = 0) {
  return [OP.i32Store, 0x02, ...encodeUleb128(offset)];
}

function i32Load8u(offset = 0) {
  return [OP.i32Load8u, 0x00, ...encodeUleb128(offset)];
}

function i32Store8(offset = 0) {
  return [OP.i32Store8, 0x00, ...encodeUleb128(offset)];
}

function encodeFuncBody(i32LocalCount, bodyBytes) {
  const locals = i32LocalCount > 0 ? [[...encodeUleb128(i32LocalCount), 0x7f]] : [];
  const raw = [...encodeVec(locals), ...bodyBytes, OP.end];
  return [...encodeUleb128(raw.length), ...raw];
}

/**
 * Builds a valid, import-free WebAssembly MVP module simulating a WASM-4
 * 160x160 2bpp framebuffer (6,400 bytes at 0x00A0..0x199F).
 *
 * Exports: memory (1 page, 64 KiB), init(i32), step(i32)->i32,
 * get_mem_ptr()->i32, get_checksum()->i32.
 */
export function buildWasm4MicroModule() {
  const FB_PTR = 0xa0;
  const FB_LEN = 6400;

  // Type section:
  // 0: (i32) -> ()
  // 1: (i32) -> (i32)
  // 2: () -> (i32)
  const typeSection = encodeSection(
    1,
    encodeVec([
      [0x60, 1, 0x7f, 0],
      [0x60, 1, 0x7f, 1, 0x7f],
      [0x60, 0, 1, 0x7f],
    ]),
  );

  // Function section: init(0), step(1), get_mem_ptr(2), get_checksum(3)
  const funcSection = encodeSection(3, encodeVec([[0], [1], [2], [2]]));

  // Memory section: 1 page min, 1 page max (64 KiB)
  const memSection = encodeSection(5, encodeVec([[0x01, ...encodeUleb128(1), ...encodeUleb128(1)]]));

  // Export section
  const exportSection = encodeSection(
    7,
    encodeVec([
      [...encodeString("memory"), 0x02, 0x00],
      [...encodeString("init"), 0x00, 0x00],
      [...encodeString("step"), 0x00, 0x01],
      [...encodeString("get_mem_ptr"), 0x00, 0x02],
      [...encodeString("get_checksum"), 0x00, 0x03],
    ]),
  );

  // func 0: init(seed: local 0) { local i = 1 }
  const initBody = [
    // rng = (seed ^ 0x6d2b79f5) || 1
    ...i32Const(0x00),
    ...localGet(0),
    ...i32Const(0x6d2b79f5),
    OP.i32Xor,
    ...localSet(1),
    ...localGet(1),
    OP.i32Eqz,
    OP.if_,
    0x40,
    ...i32Const(1),
    ...localSet(1),
    OP.end,
    ...localGet(1),
    ...i32Store(0),
    // tick=0, input=0, checksum=0x811c9dc5, px=80, py=80, dirty=1
    ...i32Const(0x04),
    ...i32Const(0),
    ...i32Store(0),
    ...i32Const(0x08),
    ...i32Const(0),
    ...i32Store(0),
    ...i32Const(0x0c),
    ...i32Const(0x811c9dc5 | 0),
    ...i32Store(0),
    ...i32Const(0x10),
    ...i32Const(80),
    ...i32Store(0),
    ...i32Const(0x14),
    ...i32Const(80),
    ...i32Store(0),
    ...i32Const(0x18),
    ...i32Const(1),
    ...i32Store(0),
    // zero framebuffer: for (i = 0; i < 6400; i += 4) store32(0xA0 + i, 0)
    ...i32Const(0),
    ...localSet(1),
    OP.block,
    0x40,
    OP.loop,
    0x40,
    ...localGet(1),
    ...i32Const(FB_LEN),
    OP.i32GeU,
    OP.brIf,
    1,
    ...localGet(1),
    ...i32Const(FB_PTR),
    OP.i32Add,
    ...i32Const(0),
    ...i32Store(0),
    ...localGet(1),
    ...i32Const(4),
    OP.i32Add,
    ...localSet(1),
    OP.br,
    0,
    OP.end,
    OP.end,
  ];

  // func 1: step(input: local 0) -> i32
  // locals: 1=rng, 2=tick, 3=px, 4=py, 5=chk, 6=i, 7=idx, 8=val
  const stepBody = [
    // rng = xorshift32(load(0x00))
    ...i32Const(0x00),
    ...i32Load(0),
    ...localSet(1),
    ...localGet(1),
    ...localGet(1),
    ...i32Const(13),
    OP.i32Shl,
    OP.i32Xor,
    ...localSet(1),
    ...localGet(1),
    ...localGet(1),
    ...i32Const(17),
    OP.i32ShrU,
    OP.i32Xor,
    ...localSet(1),
    ...localGet(1),
    ...localGet(1),
    ...i32Const(5),
    OP.i32Shl,
    OP.i32Xor,
    ...localSet(1),
    ...localGet(1),
    OP.i32Eqz,
    OP.if_,
    0x40,
    ...i32Const(1),
    ...localSet(1),
    OP.end,
    ...i32Const(0x00),
    ...localGet(1),
    ...i32Store(0),

    // tick = load(0x04) + 1; store(0x04, tick); store(0x08, input)
    ...i32Const(0x04),
    ...i32Load(0),
    ...i32Const(1),
    OP.i32Add,
    ...localSet(2),
    ...i32Const(0x04),
    ...localGet(2),
    ...i32Store(0),
    ...i32Const(0x08),
    ...localGet(0),
    ...i32Store(0),

    // px = (load(0x10) + (input & 1) - ((input >> 1) & 1) + 160) % 160
    ...i32Const(0x10),
    ...i32Load(0),
    ...localGet(0),
    ...i32Const(1),
    OP.i32And,
    OP.i32Add,
    ...localGet(0),
    ...i32Const(1),
    OP.i32ShrU,
    ...i32Const(1),
    OP.i32And,
    OP.i32Sub,
    ...i32Const(160),
    OP.i32Add,
    ...i32Const(160),
    OP.i32RemU,
    ...localSet(3),
    ...i32Const(0x10),
    ...localGet(3),
    ...i32Store(0),

    // py = (load(0x14) + ((input >> 2) & 1) - ((input >> 3) & 1) + 160) % 160
    ...i32Const(0x14),
    ...i32Load(0),
    ...localGet(0),
    ...i32Const(2),
    OP.i32ShrU,
    ...i32Const(1),
    OP.i32And,
    OP.i32Add,
    ...localGet(0),
    ...i32Const(3),
    OP.i32ShrU,
    ...i32Const(1),
    OP.i32And,
    OP.i32Sub,
    ...i32Const(160),
    OP.i32Add,
    ...i32Const(160),
    OP.i32RemU,
    ...localSet(4),
    ...i32Const(0x14),
    ...localGet(4),
    ...i32Store(0),

    // chk = load(0x0c)
    ...i32Const(0x0c),
    ...i32Load(0),
    ...localSet(5),

    // Mutate 160 framebuffer bytes per frame and fold FNV-1a checksum
    ...i32Const(0),
    ...localSet(6),
    OP.block,
    0x40,
    OP.loop,
    0x40,
    ...localGet(6),
    ...i32Const(160),
    OP.i32GeU,
    OP.brIf,
    1,
    // idx = FB_PTR + ((py * 40 + (px >> 2) + i * 37 + tick * 7) % 6400)
    ...localGet(4),
    ...i32Const(40),
    OP.i32Mul,
    ...localGet(3),
    ...i32Const(2),
    OP.i32ShrU,
    OP.i32Add,
    ...localGet(6),
    ...i32Const(37),
    OP.i32Mul,
    OP.i32Add,
    ...localGet(2),
    ...i32Const(7),
    OP.i32Mul,
    OP.i32Add,
    ...i32Const(FB_LEN),
    OP.i32RemU,
    ...i32Const(FB_PTR),
    OP.i32Add,
    ...localSet(7),

    // val = ((rng ^ (i * 0x45d9f3b) ^ (input * 0x27d4eb2d)) >> ((i & 3) << 3)) & 0xFF
    ...localGet(1),
    ...localGet(6),
    ...i32Const(0x45d9f3b),
    OP.i32Mul,
    OP.i32Xor,
    ...localGet(0),
    ...i32Const(0x27d4eb2d),
    OP.i32Mul,
    OP.i32Xor,
    ...localGet(6),
    ...i32Const(3),
    OP.i32And,
    ...i32Const(3),
    OP.i32Shl,
    OP.i32ShrU,
    ...i32Const(0xff),
    OP.i32And,
    ...localSet(8),

    // mem[idx] = mem[idx] ^ val
    ...localGet(7),
    ...localGet(7),
    ...i32Load8u(0),
    ...localGet(8),
    OP.i32Xor,
    ...i32Store8(0),

    // chk = (chk ^ val) * 0x01000193
    ...localGet(5),
    ...localGet(8),
    OP.i32Xor,
    ...i32Const(0x01000193),
    OP.i32Mul,
    ...localSet(5),

    // i += 1
    ...localGet(6),
    ...i32Const(1),
    OP.i32Add,
    ...localSet(6),
    OP.br,
    0,
    OP.end,
    OP.end,

    ...i32Const(0x0c),
    ...localGet(5),
    ...i32Store(0),
    ...i32Const(0x18),
    ...i32Const(1),
    ...i32Store(0),
    ...localGet(5),
  ];

  // func 2: get_mem_ptr() -> i32
  const getMemPtrBody = [...i32Const(FB_PTR)];
  // func 3: get_checksum() -> i32
  const getChecksumBody = [...i32Const(0x0c), ...i32Load(0)];

  const codeSection = encodeSection(
    10,
    encodeVec([
      encodeFuncBody(1, initBody),
      encodeFuncBody(8, stepBody),
      encodeFuncBody(0, getMemPtrBody),
      encodeFuncBody(0, getChecksumBody),
    ]),
  );

  return new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...typeSection,
    ...funcSection,
    ...memSection,
    ...exportSection,
    ...codeSection,
  ]);
}

// ---------------------------------------------------------------------------
// Workload 1: chip8-micro-js (pure JS typed-array CHIP-8 micro-VM)
// ---------------------------------------------------------------------------

/**
 * Builds the pinned original CHIP-8 synthetic program (no third-party ROMs).
 * Exercises LD, ADD, XOR, LD I, RND, SKP, DRW sprite w/ VF collision, timers, JMP.
 */
export function buildChip8MicroRom() {
  const opcodes = [
    0x6008, // 0x200: V0 = 8 (x)
    0x6108, // 0x202: V1 = 8 (y)
    0x6201, // 0x204: V2 = 1 (dx)
    0x6301, // 0x206: V3 = 1 (dy)
    0x6404, // 0x208: V4 = 4 (dt value)
    0xa22e, // 0x20A: I = 0x22E (sprite addr)
    // Main loop at 0x20C:
    0xd014, // 0x20C: DRW V0, V1, 4 (erase/draw XOR sprite)
    0x7001, // 0x20E: V0 += 1
    0xc503, // 0x210: V5 = RND & 0x03
    0x8154, // 0x212: V1 += V5
    0x6600, // 0x214: V6 = 0
    0xe69e, // 0x216: SKP V6 (key 0 pressed?)
    0x7002, // 0x218: V0 += 2
    0x6701, // 0x21A: V7 = 1
    0xe79e, // 0x21C: SKP V7 (key 1 pressed?)
    0x7102, // 0x21E: V1 += 2
    0xf415, // 0x220: DT = V4
    0xf807, // 0x222: V8 = DT
    0x8983, // 0x224: V9 ^= V8
    0x6a3f, // 0x226: VA = 0x3F
    0x80a2, // 0x228: V0 &= VA
    0x6b1f, // 0x22A: VB = 0x1F
    0x81b2, // 0x22C: V1 &= VB
    0x120c, // 0x22E -> Wait: move sprite to 0x230!
  ];
  // Correct jump target & sprite offset cleanly
  opcodes[5] = 0xa230; // I = 0x230 (4-byte original sprite)
  const rom = new Uint8Array(opcodes.length * 2 + 4);
  for (let i = 0; i < opcodes.length; i += 1) {
    rom[i * 2] = (opcodes[i] >>> 8) & 0xff;
    rom[i * 2 + 1] = opcodes[i] & 0xff;
  }
  // 4x8 pixel original geometric diamond sprite at offset 0x30 (addr 0x230)
  const spriteOff = opcodes.length * 2;
  rom[spriteOff + 0] = 0b00111100;
  rom[spriteOff + 1] = 0b01100110;
  rom[spriteOff + 2] = 0b01100110;
  rom[spriteOff + 3] = 0b00111100;
  return rom;
}

class Chip8MicroVm {
  constructor(rom, seed) {
    this.rom = rom;
    this.seed = u32(seed);
    this.ram = new Uint8Array(4096);
    this.v = new Uint8Array(16);
    this.stack = new Uint16Array(16);
    this.fb = new Uint8Array(64 * 32);
    this.keys = new Uint8Array(16);
    this.dirty = { x0: 64, y0: 32, x1: 0, y1: 0, active: false };
    this.reset();
  }

  reset() {
    this.ram.fill(0);
    this.ram.set(this.rom, 0x200);
    this.v.fill(0);
    this.stack.fill(0);
    this.fb.fill(0);
    this.keys.fill(0);
    this.pc = 0x200;
    this.i = 0;
    this.sp = 0;
    this.dt = 0;
    this.st = 0;
    this.rng = u32(this.seed) || 1;
    this.cycles = 0;
    this.dirty = { x0: 0, y0: 0, x1: 63, y1: 31, active: true };
  }

  setInput(mask) {
    for (let k = 0; k < 16; k += 1) {
      this.keys[k] = (mask >>> k) & 1;
    }
  }

  stepInstruction() {
    const op = (this.ram[this.pc] << 8) | this.ram[this.pc + 1];
    this.pc = (this.pc + 2) & 0x0fff;
    const x = (op >>> 8) & 0x0f;
    const y = (op >>> 4) & 0x0f;
    const n = op & 0x0f;
    const nn = op & 0xff;
    const nnn = op & 0x0fff;

    switch (op & 0xf000) {
      case 0x1000:
        this.pc = nnn;
        break;
      case 0x6000:
        this.v[x] = nn;
        break;
      case 0x7000:
        this.v[x] = (this.v[x] + nn) & 0xff;
        break;
      case 0x8000:
        if (n === 0x2) this.v[x] &= this.v[y];
        else if (n === 0x3) this.v[x] ^= this.v[y];
        else if (n === 0x4) {
          const sum = this.v[x] + this.v[y];
          this.v[0xf] = sum > 0xff ? 1 : 0;
          this.v[x] = sum & 0xff;
        }
        break;
      case 0xa000:
        this.i = nnn;
        break;
      case 0xc000:
        this.rng = xorshift32(this.rng);
        this.v[x] = this.rng & nn;
        break;
      case 0xd000: {
        const vx = this.v[x] & 63;
        const vy = this.v[y] & 31;
        this.v[0xf] = 0;
        for (let row = 0; row < n; row += 1) {
          const sprite = this.ram[(this.i + row) & 0x0fff];
          const py = (vy + row) & 31;
          for (let col = 0; col < 8; col += 1) {
            if ((sprite & (0x80 >>> col)) !== 0) {
              const px = (vx + col) & 63;
              const idx = py * 64 + px;
              if (this.fb[idx] === 1) this.v[0xf] = 1;
              this.fb[idx] ^= 1;
              if (px < this.dirty.x0) this.dirty.x0 = px;
              if (py < this.dirty.y0) this.dirty.y0 = py;
              if (px > this.dirty.x1) this.dirty.x1 = px;
              if (py > this.dirty.y1) this.dirty.y1 = py;
              this.dirty.active = true;
            }
          }
        }
        break;
      }
      case 0xe000:
        if (nn === 0x9e && this.keys[this.v[x] & 0x0f] === 1) {
          this.pc = (this.pc + 2) & 0x0fff;
        }
        break;
      case 0xf000:
        if (nn === 0x07) this.v[x] = this.dt;
        else if (nn === 0x15) this.dt = this.v[x];
        break;
      default:
        break;
    }
    this.cycles += 1;
  }

  runFrame(instructions = 12) {
    for (let i = 0; i < instructions; i += 1) {
      this.stepInstruction();
    }
    if (this.dt > 0) this.dt -= 1;
    if (this.st > 0) this.st -= 1;
    return instructions;
  }

  copyDirtyFrame() {
    if (!this.dirty.active) return new Uint8Array(0);
    const w = this.dirty.x1 - this.dirty.x0 + 1;
    const h = this.dirty.y1 - this.dirty.y0 + 1;
    const out = new Uint8Array(w * h);
    for (let row = 0; row < h; row += 1) {
      const srcStart = (this.dirty.y0 + row) * 64 + this.dirty.x0;
      out.set(this.fb.subarray(srcStart, srcStart + w), row * w);
    }
    this.dirty = { x0: 64, y0: 32, x1: 0, y1: 0, active: false };
    return out;
  }

  snapshot() {
    const out = new Uint8Array(this.ram.length + this.v.length + this.fb.length + 16);
    const view = new DataView(out.buffer);
    view.setUint16(0, this.pc, true);
    view.setUint16(2, this.i, true);
    view.setUint8(4, this.sp);
    view.setUint8(5, this.dt);
    view.setUint8(6, this.st);
    view.setUint32(8, this.rng, true);
    view.setUint32(12, this.cycles, true);
    let off = 16;
    out.set(this.ram, off);
    off += this.ram.length;
    out.set(this.v, off);
    off += this.v.length;
    out.set(this.fb, off);
    return out;
  }

  restore(blob) {
    const view = new DataView(blob.buffer, blob.byteOffset, blob.byteLength);
    this.pc = view.getUint16(0, true);
    this.i = view.getUint16(2, true);
    this.sp = view.getUint8(4);
    this.dt = view.getUint8(5);
    this.st = view.getUint8(6);
    this.rng = view.getUint32(8, true);
    this.cycles = view.getUint32(12, true);
    let off = 16;
    this.ram.set(blob.subarray(off, off + this.ram.length));
    off += this.ram.length;
    this.v.set(blob.subarray(off, off + this.v.length));
    off += this.v.length;
    this.fb.set(blob.subarray(off, off + this.fb.length));
  }

  stateDigest() {
    return sha256Hex(this.snapshot());
  }

  memoryFootprintBytes() {
    return this.ram.byteLength + this.v.byteLength + this.stack.byteLength + this.fb.byteLength + this.keys.byteLength;
  }
}

export function percentile(sorted, p) {
  if (sorted.length === 0) return 0;
  const rank = Math.ceil((p / 100) * sorted.length) - 1;
  const idx = Math.max(0, Math.min(sorted.length - 1, rank));
  return sorted[idx];
}

function roundMs(value) {
  return Math.round(value * 1_000_000) / 1_000_000;
}

function runChip8Iteration(rom, seed, inputs) {
  const tLaunchStart = performance.now();
  const tValidateStart = performance.now();
  const valid = rom.byteLength >= 4 && rom.byteLength <= 3584;
  const validateMs = performance.now() - tValidateStart;
  if (!valid) {
    throw new Error("chip8-micro-js ROM failed bounds validation");
  }

  const compileMs = 0; // pure JS typed-array interpreter, no Wasm compile step
  const vm = new Chip8MicroVm(rom, seed);
  const coldLaunchMs = performance.now() - tLaunchStart;

  const frameTimes = [];
  const guestTimes = [];
  let guestTotal = 0;
  let abiTotal = 0;
  let renderTotal = 0;
  let inputToVisibleTotal = 0;
  let fuelUsedTotal = 0;
  let lastFrameBytes = null;
  let allFramesAreTypedArray = inputs.length > 0;

  for (let f = 0; f < inputs.length; f += 1) {
    const tFrameStart = performance.now();
    const tAbiStart = performance.now();
    vm.setInput(inputs[f]);
    const tAbiEnd = performance.now();

    const tGuestStart = performance.now();
    const cycles = vm.runFrame(12);
    const tGuestEnd = performance.now();

    const tRenderStart = performance.now();
    lastFrameBytes = vm.copyDirtyFrame();
    if (!(lastFrameBytes instanceof Uint8Array)) {
      allFramesAreTypedArray = false;
    }
    const tRenderEnd = performance.now();

    const frameElapsed = tRenderEnd - tFrameStart;
    const guestElapsed = tGuestEnd - tGuestStart;
    frameTimes.push(frameElapsed);
    guestTimes.push(guestElapsed);
    abiTotal += tAbiEnd - tAbiStart;
    guestTotal += guestElapsed;
    renderTotal += tRenderEnd - tRenderStart;
    inputToVisibleTotal += tRenderEnd - tFrameStart;
    fuelUsedTotal += cycles;
  }

  const tSnapStart = performance.now();
  const snap = vm.snapshot();
  const snapshotMs = performance.now() - tSnapStart;

  const beforeRestoreDigest = vm.stateDigest();
  const tRestoreStart = performance.now();
  vm.restore(snap);
  const restoreMs = performance.now() - tRestoreStart;
  const afterRestoreDigest = vm.stateDigest();
  if (afterRestoreDigest !== beforeRestoreDigest) {
    throw new Error("chip8-micro-js snapshot/restore digest mismatch");
  }

  return {
    validateMs,
    compileMs,
    coldLaunchMs,
    frameTimes,
    guestTimes,
    guestMsAvg: guestTotal / inputs.length,
    abiMsAvg: abiTotal / inputs.length,
    renderMsAvg: renderTotal / inputs.length,
    snapshotMs,
    restoreMs,
    inputToVisibleMsAvg: inputToVisibleTotal / inputs.length,
    finalDigest: afterRestoreDigest,
    ticksExecuted: inputs.length,
    ticksSkipped: 0,
    peakMemoryBytes: vm.memoryFootprintBytes(),
    fuelUsedMaxPerFrame: Math.ceil(fuelUsedTotal / inputs.length),
    artifactBytes: rom.byteLength,
    allFramesAreTypedArray,
    lastFrameIsTypedArray: lastFrameBytes instanceof Uint8Array,
    audioUnderruns: 0,
  };
}

async function runWasm4Iteration(wasmBytes, seed, inputs) {
  const FB_LEN = 6400;
  const STATE_LEN = 0x19a0; // header (0x00..0x9F) + 160x160 2bpp framebuffer (0xA0..0x199F)

  const tLaunchStart = performance.now();
  const tValidateStart = performance.now();
  const isValid = WebAssembly.validate(wasmBytes);
  const validateMs = performance.now() - tValidateStart;
  if (!isValid) {
    throw new Error("wasm4-micro-wasm failed WebAssembly.validate()");
  }

  const tCompileStart = performance.now();
  const compiled = await WebAssembly.compile(wasmBytes);
  const compileMs = performance.now() - tCompileStart;

  const instance = await WebAssembly.instantiate(compiled, {});
  const { memory, init, step, get_mem_ptr: getMemPtr, get_checksum: getChecksum } = instance.exports;
  init(seed | 0);
  const fbPtr = getMemPtr() >>> 0;
  const coldLaunchMs = performance.now() - tLaunchStart;

  const frameTimes = [];
  const guestTimes = [];
  let guestTotal = 0;
  let abiTotal = 0;
  let renderTotal = 0;
  let inputToVisibleTotal = 0;
  let lastFrameBytes = null;
  let allFramesAreTypedArray = inputs.length > 0;
  const fbScratch = new Uint8Array(FB_LEN);

  for (let f = 0; f < inputs.length; f += 1) {
    const tFrameStart = performance.now();
    const tGuestStart = performance.now();
    step(inputs[f] | 0);
    const tGuestEnd = performance.now();

    const tAbiStart = performance.now();
    // Measure genuine host->guest ABI read boundary
    getChecksum();
    const tAbiEnd = performance.now();

    const tRenderStart = performance.now();
    const memView = new Uint8Array(memory.buffer, fbPtr, FB_LEN);
    fbScratch.set(memView);
    lastFrameBytes = fbScratch;
    if (!(lastFrameBytes instanceof Uint8Array)) {
      allFramesAreTypedArray = false;
    }
    const tRenderEnd = performance.now();

    const guestElapsed = tGuestEnd - tGuestStart;
    frameTimes.push(tRenderEnd - tFrameStart);
    guestTimes.push(guestElapsed);
    guestTotal += guestElapsed;
    abiTotal += tAbiEnd - tAbiStart;
    renderTotal += tRenderEnd - tRenderStart;
    inputToVisibleTotal += tRenderEnd - tFrameStart;
  }

  const checksumBefore = getChecksum() >>> 0;
  const tSnapStart = performance.now();
  const snapshot = new Uint8Array(STATE_LEN);
  snapshot.set(new Uint8Array(memory.buffer, 0, STATE_LEN));
  const snapshotMs = performance.now() - tSnapStart;

  const tRestoreStart = performance.now();
  new Uint8Array(memory.buffer, 0, STATE_LEN).set(snapshot);
  const restoreMs = performance.now() - tRestoreStart;
  const checksumAfter = getChecksum() >>> 0;
  if (checksumAfter !== checksumBefore) {
    throw new Error("wasm4-micro-wasm snapshot/restore checksum mismatch");
  }

  const finalDigest = sha256Hex(new Uint8Array(memory.buffer, 0, STATE_LEN));

  return {
    validateMs,
    compileMs,
    coldLaunchMs,
    frameTimes,
    guestTimes,
    guestMsAvg: guestTotal / inputs.length,
    abiMsAvg: abiTotal / inputs.length,
    renderMsAvg: renderTotal / inputs.length,
    snapshotMs,
    restoreMs,
    inputToVisibleMsAvg: inputToVisibleTotal / inputs.length,
    finalDigest,
    ticksExecuted: inputs.length,
    ticksSkipped: 0,
    peakMemoryBytes: memory.buffer.byteLength,
    fuelUsedMaxPerFrame: 160, // exact bounded framebuffer loop iterations in Wasm step()
    artifactBytes: wasmBytes.byteLength,
    allFramesAreTypedArray,
    lastFrameIsTypedArray: lastFrameBytes instanceof Uint8Array,
    audioUnderruns: 0,
  };
}

function isTypedFramebuffer(frame) {
  return (
    frame instanceof Uint8Array ||
    frame instanceof Uint32Array ||
    ArrayBuffer.isView(frame) ||
    ArrayBuffer.isView(frame?.rgba) ||
    ArrayBuffer.isView(frame?.data)
  );
}

const REQUIRED_ADAPTER_METHODS = [
  "describe",
  "validate",
  "load",
  "runFrame",
  "setInput",
  "getFrame",
  "snapshot",
  "restore",
  "getDiagnostics",
];

function frameBytesFromAdapter(frame) {
  if (frame instanceof Uint8Array) return frame;
  if (ArrayBuffer.isView(frame)) {
    return new Uint8Array(frame.buffer, frame.byteOffset, frame.byteLength);
  }
  if (frame && frame.rgba && ArrayBuffer.isView(frame.rgba)) {
    return new Uint8Array(frame.rgba.buffer, frame.rgba.byteOffset, frame.rgba.byteLength);
  }
  if (frame && frame.data && ArrayBuffer.isView(frame.data)) {
    return new Uint8Array(frame.data.buffer, frame.data.byteOffset, frame.data.byteLength);
  }
  if (typeof frame === "string") return Buffer.from(frame, "utf8");
  return Buffer.from(JSON.stringify(frame ?? null), "utf8");
}

function serializeSnapshot(blob) {
  if (blob instanceof Uint8Array) return blob;
  if (ArrayBuffer.isView(blob)) {
    return new Uint8Array(blob.buffer, blob.byteOffset, blob.byteLength);
  }
  return Buffer.from(JSON.stringify(blob ?? null), "utf8");
}

function unwrapSnapshotResult(snap, systemId, phase) {
  if (snap && typeof snap === "object" && snap.ok === false) {
    throw new Error(
      `adapter ${systemId} ${phase} snapshot failed: ${snap.code || "snapshot_failed"} ${snap.reason || ""}`,
    );
  }
  if (snap && typeof snap === "object" && !ArrayBuffer.isView(snap) && "envelope" in snap) {
    return snap.envelope;
  }
  return snap;
}

export function isFixtureFile(systemId, name) {
  // .md also denotes a Mega Drive binary. Permit only the reviewed filename,
  // and still require the manifest digest below for the actual bytes.
  if (/\.md$/i.test(name)) return systemId === "genesis" && name === "homebrew.md";
  return !/\.(?:mjs|json)$/i.test(name);
}

function resolveRepoFixtureAndCore(absAdapterPath, systemId) {
  const adapterDir = path.dirname(absAdapterPath);
  if (path.basename(adapterDir) !== "adapters") {
    return null;
  }
  const fixturesRoot = path.resolve(adapterDir, "..", "fixtures");
  const dirName = systemId === "gbc" ? "gb" :
    ["superchip", "xochip"].includes(systemId) ? "chip8" : systemId;
  const dir = path.join(fixturesRoot, dirName);
  const manifestPath = path.join(dir, "manifest.json");
  if (!fs.existsSync(manifestPath)) {
    return null;
  }

  let manifest;
  try {
    manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8"));
  } catch {
    return null;
  }
  if (!Array.isArray(manifest)) {
    return null;
  }

  const positiveEntries = manifest.filter(
    (entry) =>
      entry &&
      typeof entry === "object" &&
      entry.quirks?.negativeFixture !== true &&
      entry.systemId === systemId &&
      typeof entry.sha256 === "string" &&
      /^[0-9a-f]{64}$/i.test(entry.sha256),
  );
  if (positiveEntries.length === 0) {
    return null;
  }

  const fileHashMap = new Map();
  for (const dirent of fs.readdirSync(dir, { withFileTypes: true })) {
    if (!dirent.isFile() || !isFixtureFile(systemId, dirent.name)) continue;
    const fullPath = path.join(dir, dirent.name);
    const bytes = new Uint8Array(fs.readFileSync(fullPath));
    const digest = crypto.createHash("sha256").update(bytes).digest("hex");
    if (!fileHashMap.has(digest)) {
      fileHashMap.set(digest, bytes);
    }
  }

  let matchedBytes = null;
  let matchedEntry = null;
  for (const entry of positiveEntries) {
    const candidate = fileHashMap.get(entry.sha256.toLowerCase());
    if (candidate) {
      matchedBytes = candidate;
      matchedEntry = entry;
      break;
    }
  }
  if (!matchedBytes || !matchedEntry) {
    return null;
  }

  if (systemId === "superchip") {
    // The cabinet's positive smoke image deliberately executes 00FD EXIT.
    // Use the original looping high-resolution fixture pinned in the native
    // bridge evidence for a full 120-frame run. Keep the exit smoke intact.
    const loop = new Uint8Array(fs.readFileSync(path.join(dir, "schip_hires_bench.ch8")));
    if (sha256Hex(loop) !== "sha256:236e2e031ed020703f256e0a67f82488acab7815477857ab90e232928d0a52c4") {
      throw new Error("Super-CHIP benchmark fixture digest mismatch");
    }
    matchedBytes = loop;
    matchedEntry = { cartridgeId: "superchip/schip-hires-bench" };
  }

  let coreFactoryOptions = null;
  if (systemId === "nes") {
    const corePath = path.join(dir, "core", "nes_core.wasm");
    if (fs.existsSync(corePath)) {
      coreFactoryOptions = { wasmBytes: new Uint8Array(fs.readFileSync(corePath)) };
    }
  } else if (systemId === "gb" || systemId === "gbc") {
    const corePath = path.join(dir, "core", "gb_core.wasm");
    if (fs.existsSync(corePath)) {
      coreFactoryOptions =
        systemId === "gbc"
          ? { systemId: "gbc", coreWasm: new Uint8Array(fs.readFileSync(corePath)) }
          : { coreWasm: new Uint8Array(fs.readFileSync(corePath)) };
    }
  } else if (systemId !== "wasm4" && systemId !== "microw8") {
    const corePath = path.join(dir, "core", `${dirName.replaceAll("-", "_")}_core.wasm`);
    if (fs.existsSync(corePath)) {
      coreFactoryOptions = { coreWasmBytes: new Uint8Array(fs.readFileSync(corePath)) };
      if (dirName === "chip8") coreFactoryOptions.profileId = systemId;
    }
  }

  return {
    fixtureBytes: matchedBytes,
    cartId:
      typeof matchedEntry.cartridgeId === "string" && matchedEntry.cartridgeId
        ? matchedEntry.cartridgeId
        : `${systemId}/fixture`,
    coreFactoryOptions,
  };
}

export function adapterInput(id, bits) {
  const flags = () => Array.from({ length: 16 }, (_, i) => Boolean(bits & (1 << i)));
  switch (id) {
    case "chip8":
    case "superchip":
    case "xochip":
      return { keys: flags() };
    case "liko12":
      return { buttons: flags() };
    case "pyxel":
      return { keysDown: ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "a", "b", "x", "z"]
        .filter((_, i) => bits & (1 << i)) };
    case "zzt":
      return { dir: ["up", "down", "left", "right"][bits & 3] };
    case "gb":
    case "gbc":
    case "zmachine":
    case "glulx":
      return bits;
    default:
      return { gamepad1: bits, buttons: bits, joyMask: bits };
  }
}

export function tickCompleted(res) {
  return res?.ok === true && res.ran !== false && res.completed !== false &&
    !res.skipped && !res.paused && !res.error && !res.records?.halted;
}

export async function loadAdapterWorkload(adapterPath, descriptor = null) {
  const absPath = path.resolve(adapterPath);
  const mod = await import(pathToFileURL(absPath).href);
  const factory = mod.createAdapter ?? mod.default;
  if (typeof factory !== "function") {
    throw new Error(`adapter module ${adapterPath} does not export createAdapter(options)`);
  }
  let probe;
  if (descriptor) {
    probe = factory({ descriptor });
  } else {
    try {
      probe = factory();
    } catch {
      probe = factory({});
    }
  }
  for (const method of REQUIRED_ADAPTER_METHODS) {
    if (typeof probe?.[method] !== "function") {
      throw new Error(`adapter module ${adapterPath} is missing Contract #3 method: ${method}`);
    }
  }
  const desc = probe.describe() ?? {};
  // The three dialects share the CHIP-8 save namespace and adapter.
  // Select fixtures by registry ID, then verify the core's own profile.
  const reportedId = String(desc.systemId || "external-adapter");
  const systemId = descriptor?.systemId ?? reportedId;
  const profileId = String(desc.profileId || "default");
  const runtimeId = String(desc.runtimeId || systemId);
  const repoResolved = resolveRepoFixtureAndCore(absPath, systemId);
  const isRepoAdapter = repoResolved !== null;
  if (descriptor) {
    const expected = ["superchip", "xochip"].includes(systemId) ? "chip8" : systemId;
    if (reportedId !== expected || profileId !== descriptor.profileId) {
      throw new Error("adapter does not match the requested registry profile");
    }
    if (!isRepoAdapter || (!repoResolved.coreFactoryOptions && !["wasm4", "microw8"].includes(systemId))) {
      throw new Error("registered adapter missing a positive manifest fixture or core");
    }
  }
  const fixtureBytes =
    probe.fixtureBytes instanceof Uint8Array
      ? probe.fixtureBytes
      : mod.fixtureBytes instanceof Uint8Array
        ? mod.fixtureBytes
        : repoResolved
          ? repoResolved.fixtureBytes
          : new Uint8Array(0);
  const cartId = repoResolved?.cartId ?? null;
  const coreFactoryOptions = repoResolved?.coreFactoryOptions ?? null;
  const fixtureDigest = sha256Hex(fixtureBytes);
  const budgetClass =
    desc.capabilities?.stepMode === "turn"
      ? "turn"
      : desc.limits?.targetHz === 30
        ? "30hz"
        : "60hz";
  const fuelLimit =
    Number.isInteger(desc.limits?.maxFuelPerFrame) && desc.limits.maxFuelPerFrame > 0
      ? desc.limits.maxFuelPerFrame
      : MAX_FUEL_PER_FRAME;

  return {
    id: `adapter-${systemId}`,
    systemId,
    profileId,
    runtimeName: runtimeId,
    runtimeVersion: String(desc.runtimeVersion || "adapter-v1"),
    buildId: String(desc.buildId || "external"),
    budgetClass,
    fuelLimit,
    requiresTypedFramebuffer: desc.capabilities?.display === "framebuffer",
    // The v2 save envelope includes private callback state. Do not learn a
    // replacement digest from the first repetition of the registered fixture.
    pinnedExpectedDigests: isRepoAdapter && systemId === "liko12"
      ? Object.freeze({ 120: "sha256:d639f2952ecf9ff83b9b6578c70a232315c10c6d8d13c28aa9da83f983e30f75" })
      : undefined,
    seed: DEFAULT_SEED_WASM4,
    fixtureBytes,
    fixtureDigest,
    guestHash: fixtureDigest,
    async runIteration(seed, inputs) {
      const adapter = coreFactoryOptions
        ? factory(coreFactoryOptions)
        : isRepoAdapter
          ? factory()
          : factory({ seed });
      const loadMeta = isRepoAdapter ? { cartId, profileId } : { systemId, profileId, seed };
      const tLaunchStart = performance.now();
      const tValStart = performance.now();
      const val = adapter.validate(fixtureBytes, loadMeta);
      const validateMs = performance.now() - tValStart;
      if (val && val.ok === false) {
        throw new Error(`adapter validate failed: ${val.code || "invalid"} ${val.reason || ""}`);
      }
      const loadRes = await adapter.load(fixtureBytes, loadMeta);
      if (loadRes && loadRes.ok === false) {
        throw new Error(`adapter load failed: ${loadRes.code || "load_failed"} ${loadRes.reason || ""}`);
      }
      if (isRepoAdapter) adapter.resume?.();
      if (isRepoAdapter && (systemId === "gb" || systemId === "gbc")) {
        // Cold-boot LCD-off VRAM upload frame (e.g., homebrew.gb Frame 1) warms
        // into steady-state VBlank cadence before the measured loop.
        const warmRes = adapter.runFrame();
        if (warmRes && warmRes.ok === false) {
          throw new Error(
            `adapter warmup failed: ${warmRes.code || "warmup_failed"} ${warmRes.reason || ""}`,
          );
        }
      }
      const coldLaunchMs = performance.now() - tLaunchStart;

      const frameTimes = [];
      const guestTimes = [];
      let guestTotal = 0;
      let abiTotal = 0;
      let renderTotal = 0;
      let inputToVisibleTotal = 0;
      let ticksSkipped = 0;
      let audioUnderruns = 0;
      let fuelUsed = 0;
      let memBytes = 0;
      let lastFrame = null;
      let allFramesAreTypedArray = inputs.length > 0;

      for (let f = 0; f < inputs.length; f += 1) {
        const tFrameStart = performance.now();
        const tAbiStart = performance.now();
        const bits = inputs[f] & 0xff;
        const inputVal = isRepoAdapter ? adapterInput(systemId, bits) : bits;
        const accepted = adapter.setInput(inputVal);
        if (isRepoAdapter && (accepted === false || accepted?.ok === false)) {
          throw new Error(`adapter ${systemId} refused the benchmark input at tick ${f}`);
        }
        const tAbiEnd = performance.now();

        const tGuestStart = performance.now();
        let res = adapter.runFrame();
        if (
          res &&
          res.ok === true &&
          res.code === "waiting_for_input" &&
          typeof adapter.sendText === "function"
        ) {
          const turnRes = adapter.sendText("look");
          if (turnRes && turnRes.ok === false) {
            res = turnRes;
          } else if (turnRes && Number.isInteger(turnRes.fuelUsed)) {
            res = turnRes;
          }
        }
        const tGuestEnd = performance.now();
        if (isRepoAdapter ? !tickCompleted(res) : res && res.ok === false) {
          ticksSkipped += 1;
        }
        if (res && Number.isInteger(res.fuelUsed)) {
          fuelUsed = Math.max(fuelUsed, res.fuelUsed);
        }

        const tRenderStart = performance.now();
        const frame = adapter.getFrame();
        lastFrame = frame;
        if (!isTypedFramebuffer(frame)) {
          allFramesAreTypedArray = false;
        }
        frameBytesFromAdapter(frame);
        const tRenderEnd = performance.now();

        const guestElapsed = tGuestEnd - tGuestStart;
        frameTimes.push(tRenderEnd - tFrameStart);
        guestTimes.push(guestElapsed);
        abiTotal += tAbiEnd - tAbiStart;
        guestTotal += guestElapsed;
        renderTotal += tRenderEnd - tRenderStart;
        inputToVisibleTotal += tRenderEnd - tFrameStart;
      }

      const diag = adapter.getDiagnostics() ?? {};
      audioUnderruns = Number.isInteger(diag.audioUnderruns) ? Math.max(0, diag.audioUnderruns) : 0;
      if (Number.isInteger(diag.fuelUsed)) {
        fuelUsed = Math.max(fuelUsed, diag.fuelUsed);
      }
      memBytes = Number.isInteger(diag.memBytes) ? Math.max(0, diag.memBytes) : 0;

      const tSnapStart = performance.now();
      const snap = adapter.snapshot();
      const snapshotMs = performance.now() - tSnapStart;
      const snapBlob = unwrapSnapshotResult(snap, systemId, "pre-restore");
      const preRestoreDigest = sha256Hex(serializeSnapshot(snapBlob));
      const tRestoreStart = performance.now();
      const restoreRes = adapter.restore(snapBlob);
      const restoreMs = performance.now() - tRestoreStart;
      if (restoreRes && typeof restoreRes === "object" && restoreRes.ok === false) {
        throw new Error(
          `adapter ${systemId} restore failed: ${restoreRes.code || "restore_failed"} ${restoreRes.reason || ""}`,
        );
      }

      const afterSnap = unwrapSnapshotResult(adapter.snapshot(), systemId, "post-restore");
      const finalDigest = sha256Hex(serializeSnapshot(afterSnap));
      if (finalDigest !== preRestoreDigest) {
        throw new Error(`adapter ${systemId} snapshot/restore digest mismatch`);
      }

      return {
        validateMs,
        compileMs: 0,
        coldLaunchMs,
        frameTimes,
        guestTimes,
        guestMsAvg: guestTotal / inputs.length,
        abiMsAvg: abiTotal / inputs.length,
        renderMsAvg: renderTotal / inputs.length,
        snapshotMs,
        restoreMs,
        inputToVisibleMsAvg: inputToVisibleTotal / inputs.length,
        finalDigest,
        ticksExecuted: inputs.length - ticksSkipped,
        ticksSkipped,
        peakMemoryBytes: memBytes,
        fuelUsedMaxPerFrame: fuelUsed,
        artifactBytes: fixtureBytes.byteLength,
        allFramesAreTypedArray,
        lastFrameIsTypedArray: isTypedFramebuffer(lastFrame),
        audioUnderruns,
      };
    },
  };
}

export function getBuiltinWorkloads() {
  const chip8Rom = buildChip8MicroRom();
  const chip8Digest = sha256Hex(chip8Rom);
  const wasm4Bytes = buildWasm4MicroModule();
  const wasm4Digest = sha256Hex(wasm4Bytes);

  return [
    {
      id: "chip8-micro-js",
      systemId: "chip8",
      profileId: "chip8-classic",
      runtimeName: "chip8-micro-js",
      runtimeVersion: "1.0.0",
      buildId: "builtin-chip8-micro-v1",
      budgetClass: "60hz",
      requiresTypedFramebuffer: true,
      seed: DEFAULT_SEED_CHIP8,
      fixtureBytes: chip8Rom,
      fixtureDigest: chip8Digest,
      guestHash: chip8Digest,
      pinnedExpectedDigests: Object.freeze({
        120: "sha256:33d3d223e2dadbdc22b1e832c0ce63144260d53ba9e7b476ebb504cb9c2552ea",
      }),
      async runIteration(seed, inputs) {
        return runChip8Iteration(chip8Rom, seed, inputs);
      },
    },
    {
      id: "wasm4-micro-wasm",
      systemId: "wasm4",
      profileId: "default",
      runtimeName: "node-v8-wasm",
      runtimeVersion: process.version,
      buildId: "builtin-wasm4-micro-v1",
      budgetClass: "60hz",
      requiresTypedFramebuffer: true,
      seed: DEFAULT_SEED_WASM4,
      fixtureBytes: wasm4Bytes,
      fixtureDigest: wasm4Digest,
      guestHash: wasm4Digest,
      pinnedExpectedDigests: Object.freeze({
        120: "sha256:1b816589281620675853a6723fdc8de9b3598a218cdd2b5f28fc7a65241ee8e5",
      }),
      async runIteration(seed, inputs) {
        return runWasm4Iteration(wasm4Bytes, seed, inputs);
      },
    },
  ];
}

export function summarizeIterations(
  iterations,
  budgetProfile,
  fuelLimit = MAX_FUEL_PER_FRAME,
  opts = {},
) {
  const allWarm = [];
  const allGuest = [];
  const p95SamplesMs = [];
  let deadlineMisses = 0;

  for (const it of iterations) {
    const sorted = [...it.frameTimes].sort((a, b) => a - b);
    p95SamplesMs.push(roundMs(percentile(sorted, 95)));
    for (const ft of it.frameTimes) {
      allWarm.push(ft);
      if (ft > budgetProfile.targetFrameMs) deadlineMisses += 1;
    }
    const gTimes = Array.isArray(it.guestTimes) ? it.guestTimes : [it.guestMsAvg];
    for (const gt of gTimes) {
      allGuest.push(gt);
    }
  }
  allWarm.sort((a, b) => a - b);
  allGuest.sort((a, b) => a - b);

  const avg = (fn) => roundMs(iterations.reduce((acc, it) => acc + fn(it), 0) / iterations.length);
  const first = iterations[0];
  const warmFrameP50Ms = roundMs(percentile(allWarm, 50));
  const warmFrameP95Ms = roundMs(percentile(allWarm, 95));
  const warmFrameP99Ms = roundMs(percentile(allWarm, 99));
  const warmFrameMaxMs = roundMs(allWarm[allWarm.length - 1] ?? 0);
  const guestMs = avg((it) => it.guestMsAvg);
  const guestP95Ms = roundMs(percentile(allGuest, 95));
  const coldLaunchMs = avg((it) => it.coldLaunchMs);
  const validateMs = avg((it) => it.validateMs);
  const compileMs = avg((it) => it.compileMs);
  const abiMs = avg((it) => it.abiMsAvg);
  const renderMs = avg((it) => it.renderMsAvg);
  const snapshotMs = avg((it) => it.snapshotMs);
  const restoreMs = avg((it) => it.restoreMs);
  const inputToVisibleMs = avg((it) => it.inputToVisibleMsAvg);
  const firstPlayableMs = roundMs(coldLaunchMs + (first.frameTimes[0] ?? 0));

  const ticksSkippedTotal = iterations.reduce((acc, it) => acc + it.ticksSkipped, 0);
  const noSilentTickSkip = ticksSkippedTotal === 0;
  const reasons = [];
  if (warmFrameP95Ms > budgetProfile.targetFrameMs) {
    reasons.push(`warmFrameP95Ms ${warmFrameP95Ms} exceeds targetFrameMs ${budgetProfile.targetFrameMs}`);
  }
  if (guestP95Ms > budgetProfile.maxGuestP95Ms) {
    reasons.push(`guestP95Ms ${guestP95Ms} exceeds maxGuestP95Ms ${budgetProfile.maxGuestP95Ms}`);
  }
  if (budgetProfile.maxActionLatencyMs !== null && inputToVisibleMs > budgetProfile.maxActionLatencyMs) {
    reasons.push(`inputToVisibleMs ${inputToVisibleMs} exceeds maxActionLatencyMs ${budgetProfile.maxActionLatencyMs}`);
  }
  if (!noSilentTickSkip) {
    reasons.push(`ticksSkipped ${ticksSkippedTotal} violates noSilentTickSkip`);
  }
  if (
    opts?.requiresTypedFramebuffer &&
    iterations.some((it) => !it.allFramesAreTypedArray || !it.lastFrameIsTypedArray)
  ) {
    reasons.push("framebuffer adapter returned non-TypedArray frame");
  }

  return {
    timings: {
      coldLaunchMs,
      validateMs,
      compileMs,
      warmFrameP50Ms,
      warmFrameP95Ms,
      warmFrameP99Ms,
      warmFrameMaxMs,
      guestMs,
      guestP95Ms,
      abiMs,
      renderMs,
      snapshotMs,
      restoreMs,
      inputToVisibleMs,
      audioUnderruns: Math.max(...iterations.map((it) => it.audioUnderruns)),
      frameDeadlineMisses: deadlineMisses,
      peakMemoryBytes: Math.max(...iterations.map((it) => it.peakMemoryBytes)),
      fuelUsed: Math.max(...iterations.map((it) => it.fuelUsedMaxPerFrame)),
      fuelLimit,
      artifactBytes: first.artifactBytes,
      firstPlayableMs,
      cpuWallRatio: null,
    },
    p95SamplesMs,
    budget: {
      budgetClass: budgetProfile.budgetClass,
      targetFrameMs: budgetProfile.targetFrameMs,
      maxGuestP95Ms: budgetProfile.maxGuestP95Ms,
      maxActionLatencyMs: budgetProfile.maxActionLatencyMs,
      passed: reasons.length === 0,
      noSilentTickSkip,
      reasons,
    },
    ticksExecuted: first.ticksExecuted,
    ticksSkipped: ticksSkippedTotal,
    actualFinalDigest: iterations[iterations.length - 1].finalDigest,
    expectedFinalDigest: first.finalDigest,
    allDigestsMatch: iterations.every((it) => it.finalDigest === first.finalDigest),
  };
}
