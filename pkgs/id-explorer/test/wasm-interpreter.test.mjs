import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  DEFAULT_MAX_MEMORIES,
  DEFAULT_MAX_TABLES,
  DEFAULT_MAX_TABLE_ELEMENTS,
  MAX_TOTAL_LOCALS_PER_MODULE,
  createInterpretedMemory,
  instantiateWasmInterpreted,
  parseWasmModule,
  WasmLinkError,
  WasmParseError,
  WasmTrapError,
} from "../platforms/wasm-interpreter.mjs";
import {
  createAdapter as createWasm4Adapter,
  validateWasm4Binary,
} from "../platforms/adapters/wasm4.mjs";
import {
  createAdapter as createMicrow8Adapter,
  createMicrow8Adapter as createMicrow8AdapterDirect,
  validateMicrow8Binary,
} from "../platforms/adapters/microw8.mjs";
import { createRecordedAdapter, replayVmRecording } from "../platforms/vm-replay.mjs";
import { sha256Hex } from "../platforms/sha256.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.resolve(__dirname, "../platforms/fixtures");

// ============================================================================
// Minimal Wasm binary encoder for unit test modules (Oracle: native WebAssembly)
// ============================================================================

const I32 = 0x7f;
const I64 = 0x7e;
const F32 = 0x7d;
const F64 = 0x7c;
const VOID = 0x40;

function lebU(n) {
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

function lebS(n) {
  const out = [];
  let v = n | 0;
  while (true) {
    const b = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
      out.push(b);
      break;
    }
    out.push(b | 0x80);
  }
  return out;
}

function lebS64(n) {
  const out = [];
  let v = BigInt.asIntN(64, BigInt(n));
  while (true) {
    const b = Number(v & 0x7fn);
    v >>= 7n;
    if ((v === 0n && (b & 0x40) === 0) || (v === -1n && (b & 0x40) !== 0)) {
      out.push(b);
      break;
    }
    out.push(b | 0x80);
  }
  return out;
}

function f32Bytes(v) {
  const buf = new ArrayBuffer(4);
  new DataView(buf).setFloat32(0, v, true);
  return [...new Uint8Array(buf)];
}

function f64Bytes(v) {
  const buf = new ArrayBuffer(8);
  new DataView(buf).setFloat64(0, v, true);
  return [...new Uint8Array(buf)];
}

function strBytes(s) {
  const enc = new TextEncoder().encode(s);
  return [...lebU(enc.length), ...enc];
}

function section(id, payload) {
  return [id, ...lebU(payload.length), ...payload];
}

function vec(items) {
  return [...lebU(items.length), ...items.flat()];
}

function encodeModule({
  custom = [],
  types = [],
  imports = [],
  funcs = [],
  tables = [],
  memories = [],
  globals = [],
  exports = [],
  start = null,
  elements = [],
  bodies = [],
  data = [],
}) {
  const out = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
  for (const c of custom) {
    out.push(...section(0, [...strBytes(c.name), ...c.bytes]));
  }
  if (types.length > 0) {
    out.push(
      ...section(
        1,
        vec(types.map((t) => [0x60, ...lebU(t.params.length), ...t.params, ...lebU(t.results.length), ...t.results])),
      ),
    );
  }
  if (imports.length > 0) {
    out.push(...section(2, vec(imports)));
  }
  if (funcs.length > 0) {
    out.push(...section(3, vec(funcs.map((idx) => lebU(idx)))));
  }
  if (tables.length > 0) {
    out.push(...section(4, vec(tables)));
  }
  if (memories.length > 0) {
    out.push(...section(5, vec(memories)));
  }
  if (globals.length > 0) {
    out.push(...section(6, vec(globals)));
  }
  if (exports.length > 0) {
    out.push(...section(7, vec(exports.map((e) => [...strBytes(e.name), e.kind, ...lebU(e.index)]))));
  }
  if (start !== null) {
    out.push(...section(8, lebU(start)));
  }
  if (elements.length > 0) {
    out.push(...section(9, vec(elements)));
  }
  if (bodies.length > 0) {
    const encBodies = bodies.map((b) => {
      const locals = b.locals ?? [];
      const localBytes = vec(locals.map(([cnt, vt]) => [...lebU(cnt), vt]));
      const payload = [...localBytes, ...b.code, 0x0b];
      return [...lebU(payload.length), ...payload];
    });
    out.push(...section(10, vec(encBodies)));
  }
  if (data.length > 0) {
    out.push(...section(11, vec(data)));
  }
  return new Uint8Array(out);
}

function assertBitEqualNumber(actual, expected, label) {
  if (Number.isNaN(expected)) {
    assert.equal(Number.isNaN(actual), true, `${label}: expected NaN, got ${actual}`);
    return;
  }
  if (expected === 0 && actual === 0) {
    assert.equal(Object.is(actual, expected), true, `${label}: sign of zero mismatch (${1 / actual} vs ${1 / expected})`);
    return;
  }
  assert.equal(actual, expected, `${label}: expected ${expected}, got ${actual}`);
}

function runParityModule(bytes, imports = {}, interpOptions = {}) {
  const nativeMod = new WebAssembly.Module(bytes);
  const nativeInst = new WebAssembly.Instance(nativeMod, imports);
  const interp = instantiateWasmInterpreted(bytes, imports, interpOptions);
  return { native: nativeInst.exports, interp: interp.instance.exports, interpMemory: interp.memory };
}

// ============================================================================
// 1. Static zero-native-WebAssembly check
// ============================================================================

test("1 — wasm-interpreter.mjs contains zero native WebAssembly API calls (oracle: static source inspection)", () => {
  const src = fs.readFileSync(path.resolve(__dirname, "../platforms/wasm-interpreter.mjs"), "utf8");
  assert.doesNotMatch(src, /\bWebAssembly\.(Module|compile|instantiate|Instance|Memory|Table|Global)\b/);
});

// ============================================================================
// 2. Numeric ops parity (i32, i64, f32, f64, conversions, sign-ext, sat-trunc)
// ============================================================================

test("2 — i32 arithmetic, bitwise, shift/rotate, clz/ctz/popcnt, and comparisons match native WebAssembly (oracle: V8 WebAssembly)", () => {
  const binOps = [
    ["add", 0x6a], ["sub", 0x6b], ["mul", 0x6c],
    ["div_s", 0x6d], ["div_u", 0x6e], ["rem_s", 0x6f], ["rem_u", 0x70],
    ["and", 0x71], ["or", 0x72], ["xor", 0x73],
    ["shl", 0x74], ["shr_s", 0x75], ["shr_u", 0x76], ["rotl", 0x77], ["rotr", 0x78],
    ["eq", 0x46], ["ne", 0x47], ["lt_s", 0x48], ["lt_u", 0x49],
    ["gt_s", 0x4a], ["gt_u", 0x4b], ["le_s", 0x4c], ["le_u", 0x4d],
    ["ge_s", 0x4e], ["ge_u", 0x4f],
  ];
  const unOps = [
    ["eqz", 0x45], ["clz", 0x67], ["ctz", 0x68], ["popcnt", 0x69],
    ["extend8_s", 0xc0], ["extend16_s", 0xc1],
  ];

  const types = [
    { params: [I32, I32], results: [I32] },
    { params: [I32], results: [I32] },
  ];
  const funcs = [...binOps.map(() => 0), ...unOps.map(() => 1)];
  const exports = [
    ...binOps.map(([name], i) => ({ name, kind: 0, index: i })),
    ...unOps.map(([name], i) => ({ name, kind: 0, index: binOps.length + i })),
  ];
  const bodies = [
    ...binOps.map(([, op]) => ({ code: [0x20, 0x00, 0x20, 0x01, op] })),
    ...unOps.map(([, op]) => ({ code: [0x20, 0x00, op] })),
  ];

  const bytes = encodeModule({ types, funcs, exports, bodies });
  const { native, interp } = runParityModule(bytes);

  const vals = [0, 1, -1, 7, -7, 31, 32, 33, 127, 128, 255, 32767, 32768, 65535, 0x12345678, -0x12345678, 0x7fffffff, -0x80000000];
  for (const [name] of binOps) {
    for (const a of vals) {
      for (const b of vals) {
        if ((name === "div_s" || name === "div_u" || name === "rem_s" || name === "rem_u") && b === 0) continue;
        if (name === "div_s" && a === -0x80000000 && b === -1) continue;
        assert.equal(interp[name](a, b), native[name](a, b), `i32.${name}(${a}, ${b})`);
      }
    }
  }
  for (const [name] of unOps) {
    for (const a of vals) {
      assert.equal(interp[name](a), native[name](a), `i32.${name}(${a})`);
    }
  }
});

test("3 — i64 arithmetic, bitwise, shift/rotate, clz/ctz/popcnt, sign-ext, and comparisons match native WebAssembly (oracle: V8 WebAssembly)", () => {
  const binOps = [
    ["add", 0x7c, 0], ["sub", 0x7d, 0], ["mul", 0x7e, 0],
    ["div_s", 0x7f, 0], ["div_u", 0x80, 0], ["rem_s", 0x81, 0], ["rem_u", 0x82, 0],
    ["and", 0x83, 0], ["or", 0x84, 0], ["xor", 0x85, 0],
    ["shl", 0x86, 0], ["shr_s", 0x87, 0], ["shr_u", 0x88, 0], ["rotl", 0x89, 0], ["rotr", 0x8a, 0],
    ["eq", 0x51, 1], ["ne", 0x52, 1], ["lt_s", 0x53, 1], ["lt_u", 0x54, 1],
    ["gt_s", 0x55, 1], ["gt_u", 0x56, 1], ["le_s", 0x57, 1], ["le_u", 0x58, 1],
    ["ge_s", 0x59, 1], ["ge_u", 0x5a, 1],
  ];
  const unOps = [
    ["eqz", 0x50, 3], ["clz", 0x79, 2], ["ctz", 0x7a, 2], ["popcnt", 0x7b, 2],
    ["extend8_s", 0xc2, 2], ["extend16_s", 0xc3, 2], ["extend32_s", 0xc4, 2],
  ];

  const types = [
    { params: [I64, I64], results: [I64] },
    { params: [I64, I64], results: [I32] },
    { params: [I64], results: [I64] },
    { params: [I64], results: [I32] },
  ];
  const funcs = [...binOps.map(([, , ti]) => ti), ...unOps.map(([, , ti]) => ti)];
  const exports = [
    ...binOps.map(([name], i) => ({ name, kind: 0, index: i })),
    ...unOps.map(([name], i) => ({ name, kind: 0, index: binOps.length + i })),
  ];
  const bodies = [
    ...binOps.map(([, op]) => ({ code: [0x20, 0x00, 0x20, 0x01, op] })),
    ...unOps.map(([, op]) => ({ code: [0x20, 0x00, op] })),
  ];

  const bytes = encodeModule({ types, funcs, exports, bodies });
  const { native, interp } = runParityModule(bytes);

  const vals = [
    0n, 1n, -1n, 7n, -7n, 63n, 64n, 128n, 32768n,
    0x80000000n, 0x123456789abcdef0n, -0x123456789abcdef0n,
    9223372036854775807n, -9223372036854775808n,
  ];
  for (const [name] of binOps) {
    for (const a of vals) {
      for (const b of vals) {
        if ((name === "div_s" || name === "div_u" || name === "rem_s" || name === "rem_u") && b === 0n) continue;
        if (name === "div_s" && a === -9223372036854775808n && b === -1n) continue;
        assert.equal(interp[name](a, b), native[name](a, b), `i64.${name}(${a}, ${b})`);
      }
    }
  }
  for (const [name] of unOps) {
    for (const a of vals) {
      assert.equal(interp[name](a), native[name](a), `i64.${name}(${a})`);
    }
  }
});

test("4 — f32/f64 ops, nearest ties-to-even, min/max/-0/NaN, conversions, reinterprets, and 0xFC saturating trunc match native WebAssembly (oracle: V8 WebAssembly)", () => {
  const types = [
    { params: [F32, F32], results: [F32] }, // 0
    { params: [F32], results: [F32] },      // 1
    { params: [F32, F32], results: [I32] }, // 2
    { params: [F64, F64], results: [F64] }, // 3
    { params: [F64], results: [F64] },      // 4
    { params: [F64, F64], results: [I32] }, // 5
    { params: [F32], results: [I32] },      // 6
    { params: [F64], results: [I32] },      // 7
    { params: [F32], results: [I64] },      // 8
    { params: [F64], results: [I64] },      // 9
    { params: [I64], results: [F32] },      // 10
    { params: [I64], results: [F64] },      // 11
    { params: [I32], results: [F32] },      // 12
    { params: [I32], results: [F64] },      // 13
    { params: [F64], results: [F32] },      // 14
    { params: [F32], results: [F64] },      // 15
    { params: [I64], results: [I32] },      // 16
    { params: [I32], results: [I64] },      // 17
  ];

  const defs = [
    ["f32_add", 0, [0x20, 0, 0x20, 1, 0x92]],
    ["f32_sub", 0, [0x20, 0, 0x20, 1, 0x93]],
    ["f32_mul", 0, [0x20, 0, 0x20, 1, 0x94]],
    ["f32_div", 0, [0x20, 0, 0x20, 1, 0x95]],
    ["f32_min", 0, [0x20, 0, 0x20, 1, 0x96]],
    ["f32_max", 0, [0x20, 0, 0x20, 1, 0x97]],
    ["f32_copysign", 0, [0x20, 0, 0x20, 1, 0x98]],
    ["f32_abs", 1, [0x20, 0, 0x8b]],
    ["f32_neg", 1, [0x20, 0, 0x8c]],
    ["f32_ceil", 1, [0x20, 0, 0x8d]],
    ["f32_floor", 1, [0x20, 0, 0x8e]],
    ["f32_trunc", 1, [0x20, 0, 0x8f]],
    ["f32_nearest", 1, [0x20, 0, 0x90]],
    ["f32_sqrt", 1, [0x20, 0, 0x91]],
    ["f32_eq", 2, [0x20, 0, 0x20, 1, 0x5b]],
    ["f32_ne", 2, [0x20, 0, 0x20, 1, 0x5c]],
    ["f32_lt", 2, [0x20, 0, 0x20, 1, 0x5d]],
    ["f32_gt", 2, [0x20, 0, 0x20, 1, 0x5e]],
    ["f32_le", 2, [0x20, 0, 0x20, 1, 0x5f]],
    ["f32_ge", 2, [0x20, 0, 0x20, 1, 0x60]],
    ["f64_add", 3, [0x20, 0, 0x20, 1, 0xa0]],
    ["f64_sub", 3, [0x20, 0, 0x20, 1, 0xa1]],
    ["f64_mul", 3, [0x20, 0, 0x20, 1, 0xa2]],
    ["f64_div", 3, [0x20, 0, 0x20, 1, 0xa3]],
    ["f64_min", 3, [0x20, 0, 0x20, 1, 0xa4]],
    ["f64_max", 3, [0x20, 0, 0x20, 1, 0xa5]],
    ["f64_copysign", 3, [0x20, 0, 0x20, 1, 0xa6]],
    ["f64_abs", 4, [0x20, 0, 0x99]],
    ["f64_neg", 4, [0x20, 0, 0x9a]],
    ["f64_ceil", 4, [0x20, 0, 0x9b]],
    ["f64_floor", 4, [0x20, 0, 0x9c]],
    ["f64_trunc", 4, [0x20, 0, 0x9d]],
    ["f64_nearest", 4, [0x20, 0, 0x9e]],
    ["f64_sqrt", 4, [0x20, 0, 0x9f]],
    ["f64_eq", 5, [0x20, 0, 0x20, 1, 0x61]],
    ["f64_ne", 5, [0x20, 0, 0x20, 1, 0x62]],
    ["f64_lt", 5, [0x20, 0, 0x20, 1, 0x63]],
    ["f64_gt", 5, [0x20, 0, 0x20, 1, 0x64]],
    ["f64_le", 5, [0x20, 0, 0x20, 1, 0x65]],
    ["f64_ge", 5, [0x20, 0, 0x20, 1, 0x66]],
    ["i32_reinterpret_f32", 6, [0x20, 0, 0xbc]],
    ["f32_reinterpret_i32", 12, [0x20, 0, 0xbe]],
    ["i64_reinterpret_f64", 9, [0x20, 0, 0xbd]],
    ["f64_reinterpret_i64", 11, [0x20, 0, 0xbf]],
    ["i32_wrap_i64", 16, [0x20, 0, 0xa7]],
    ["i64_extend_i32_s", 17, [0x20, 0, 0xac]],
    ["i64_extend_i32_u", 17, [0x20, 0, 0xad]],
    ["f32_convert_i32_s", 12, [0x20, 0, 0xb2]],
    ["f32_convert_i32_u", 12, [0x20, 0, 0xb3]],
    ["f32_convert_i64_s", 10, [0x20, 0, 0xb4]],
    ["f32_convert_i64_u", 10, [0x20, 0, 0xb5]],
    ["f32_demote_f64", 14, [0x20, 0, 0xb6]],
    ["f64_convert_i32_s", 13, [0x20, 0, 0xb7]],
    ["f64_convert_i32_u", 13, [0x20, 0, 0xb8]],
    ["f64_convert_i64_s", 11, [0x20, 0, 0xb9]],
    ["f64_convert_i64_u", 11, [0x20, 0, 0xba]],
    ["f64_promote_f32", 15, [0x20, 0, 0xbb]],
    ["sat_i32_f32_s", 6, [0x20, 0, 0xfc, 0x00]],
    ["sat_i32_f32_u", 6, [0x20, 0, 0xfc, 0x01]],
    ["sat_i32_f64_s", 7, [0x20, 0, 0xfc, 0x02]],
    ["sat_i32_f64_u", 7, [0x20, 0, 0xfc, 0x03]],
    ["sat_i64_f32_s", 8, [0x20, 0, 0xfc, 0x04]],
    ["sat_i64_f32_u", 8, [0x20, 0, 0xfc, 0x05]],
    ["sat_i64_f64_s", 9, [0x20, 0, 0xfc, 0x06]],
    ["sat_i64_f64_u", 9, [0x20, 0, 0xfc, 0x07]],
  ];

  const bytes = encodeModule({
    types,
    funcs: defs.map(([, ti]) => ti),
    exports: defs.map(([name], i) => ({ name, kind: 0, index: i })),
    bodies: defs.map(([, , code]) => ({ code })),
  });
  const { native, interp } = runParityModule(bytes);

  const fVals = [0, -0, 0.25, -0.25, 0.5, -0.5, 1.5, -1.5, 2.5, -2.5, 3.7, -3.7, 1e20, -1e20, Infinity, -Infinity, NaN];
  for (const name of ["f32_abs", "f32_neg", "f32_ceil", "f32_floor", "f32_trunc", "f32_nearest", "f32_sqrt"]) {
    for (const a of fVals) {
      assertBitEqualNumber(interp[name](a), native[name](a), `${name}(${a})`);
    }
  }
  for (const name of ["f64_abs", "f64_neg", "f64_ceil", "f64_floor", "f64_trunc", "f64_nearest", "f64_sqrt"]) {
    for (const a of fVals) {
      assertBitEqualNumber(interp[name](a), native[name](a), `${name}(${a})`);
    }
  }
  const pairs = [[0, -0], [-0, 0], [-0, -0], [1.5, 2.5], [-3.5, 2.25], [NaN, 1], [1, NaN], [Infinity, -Infinity]];
  for (const name of ["f32_add", "f32_sub", "f32_mul", "f32_div", "f32_min", "f32_max", "f32_copysign", "f64_add", "f64_sub", "f64_mul", "f64_div", "f64_min", "f64_max", "f64_copysign"]) {
    for (const [a, b] of pairs) {
      assertBitEqualNumber(interp[name](a, b), native[name](a, b), `${name}(${a}, ${b})`);
    }
  }
  for (const name of ["f32_eq", "f32_ne", "f32_lt", "f32_gt", "f32_le", "f32_ge", "f64_eq", "f64_ne", "f64_lt", "f64_gt", "f64_le", "f64_ge"]) {
    for (const [a, b] of pairs) {
      assert.equal(interp[name](a, b), native[name](a, b), `${name}(${a}, ${b})`);
    }
  }

  // Reinterprets & tricky 64-bit -> f32 conversion cases (double-rounding traps)
  const bigInts = [
    0n, 1n, -1n, 0x00ffffffn, 0x01000001n,
    (1n << 53n) + 1n,
    (1n << 55n) + (1n << 31n) + 1n,
    9223372036854775807n, -9223372036854775808n,
  ];
  for (const v of bigInts) {
    assertBitEqualNumber(interp.f32_convert_i64_s(v), native.f32_convert_i64_s(v), `f32_convert_i64_s(${v})`);
    assertBitEqualNumber(interp.f32_convert_i64_u(v), native.f32_convert_i64_u(v), `f32_convert_i64_u(${v})`);
    assertBitEqualNumber(interp.f64_convert_i64_s(v), native.f64_convert_i64_s(v), `f64_convert_i64_s(${v})`);
    assertBitEqualNumber(interp.f64_convert_i64_u(v), native.f64_convert_i64_u(v), `f64_convert_i64_u(${v})`);
    assert.equal(interp.i32_wrap_i64(v), native.i32_wrap_i64(v), `i32_wrap_i64(${v})`);
    assertBitEqualNumber(interp.f64_reinterpret_i64(v), native.f64_reinterpret_i64(v), `f64_reinterpret_i64(${v})`);
  }

  // Saturating truncations
  const satVals = [NaN, -Infinity, Infinity, -1e30, -9223372036854775808, -2147483649, -2147483648, -1.9, -0, 0, 42.9, 2147483647, 2147483648, 4294967295, 4294967296, 9223372036854775808, 1e30];
  for (const name of ["sat_i32_f32_s", "sat_i32_f32_u", "sat_i32_f64_s", "sat_i32_f64_u", "sat_i64_f32_s", "sat_i64_f32_u", "sat_i64_f64_s", "sat_i64_f64_u"]) {
    for (const v of satVals) {
      assert.equal(interp[name](v), native[name](v), `${name}(${v})`);
    }
  }
});

// ============================================================================
// 3. Control flow, recursion, call_indirect, globals, data/elem, bulk memory, imports
// ============================================================================

test("5 — Control flow (block, loop, if/else, br, br_if, br_table, call, call_indirect), globals, data/elem, custom section, and host imports", () => {
  let hostSumLog = [];
  const hostImports = {
    env: {
      log_pair: (a, b) => {
        hostSumLog.push([a, b]);
        return (a + b) | 0;
      },
      scale_f64: (x) => x * 2.5,
    },
  };

  // Module with:
  // - Custom section (skipped)
  // - Import func 0: env.log_pair (i32, i32) -> i32
  // - Import func 1: env.scale_f64 (f64) -> f64
  // - Defined func 2: fib(n) via recursion + if/else
  // - Defined func 3: br_table dispatch(n) -> 10, 20, 30, or 99
  // - Defined func 4: sum_loop(n) -> 1+2+...+n via loop + br_if + local.tee
  // - Defined func 5: indirect_call(slot, x) -> call_indirect table[slot](x)
  // - Defined func 6: bulk_mem_test() -> memory.fill + memory.copy (overlapping) + memory.grow + memory.size
  // - Defined func 7: host_bridge(a, b) -> calls env.log_pair + global mutation
  // - Table (size 2) populated by Element section with [func 2 (fib), func 4 (sum_loop)]
  // - Memory (1 page, max 2) initialized by Data section at offset 16 with "WASM"
  // - Global 0: mut i32 = 100
  const bytes = encodeModule({
    custom: [{ name: "name", bytes: [1, 2, 3, 4] }],
    types: [
      { params: [I32, I32], results: [I32] }, // 0
      { params: [F64], results: [F64] },      // 1
      { params: [I32], results: [I32] },      // 2
      { params: [], results: [I32] },         // 3
    ],
    imports: [
      [...strBytes("env"), ...strBytes("log_pair"), 0x00, 0],
      [...strBytes("env"), ...strBytes("scale_f64"), 0x00, 1],
    ],
    funcs: [2, 2, 2, 0, 3, 0],
    tables: [[0x70, 0x01, 2, 2]],
    memories: [[0x01, 1, 2]],
    globals: [[I32, 0x01, 0x41, ...lebS(100), 0x0b]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "g0", kind: 3, index: 0 },
      { name: "fib", kind: 0, index: 2 },
      { name: "dispatch", kind: 0, index: 3 },
      { name: "sum_loop", kind: 0, index: 4 },
      { name: "indirect_call", kind: 0, index: 5 },
      { name: "bulk_mem_test", kind: 0, index: 6 },
      { name: "host_bridge", kind: 0, index: 7 },
    ],
    elements: [[0x00, 0x41, 0x00, 0x0b, 2, 2, 4]],
    bodies: [
      // func 2: fib(n)
      {
        code: [
          0x20, 0, 0x41, 2, 0x48, // n < 2
          0x04, I32,
          0x20, 0,
          0x05,
          0x20, 0, 0x41, 1, 0x6b, 0x10, 2,
          0x20, 0, 0x41, 2, 0x6b, 0x10, 2,
          0x6a,
          0x0b,
        ],
      },
      // func 3: dispatch(n) using br_table
      {
        code: [
          0x02, I32, // outer block -> i32
            0x02, VOID, // b2
              0x02, VOID, // b1
                0x02, VOID, // b0
                  0x20, 0,
                  0x0e, 3, 0, 1, 2, 3, // br_table [0,1,2] default 3? Wait: depth 3 exits outer block (needs value), so use 4 blocks!
                0x0b,
                0x41, ...lebS(10), 0x0c, 2,
              0x0b,
              0x41, ...lebS(20), 0x0c, 1,
            0x0b,
            0x41, ...lebS(30), 0x0c, 0,
          0x0b,
        ].slice(0, 0).concat([
          // Clean 4-way br_table:
          0x02, VOID, // depth 3 (default)
            0x02, VOID, // depth 2 (case 2)
              0x02, VOID, // depth 1 (case 1)
                0x02, VOID, // depth 0 (case 0)
                  0x20, 0,
                  0x0e, 3, 0, 1, 2, 3,
                0x0b,
                0x41, ...lebS(10), 0x0f, // return 10
              0x0b,
              0x41, ...lebS(20), 0x0f, // return 20
            0x0b,
            0x41, ...lebS(30), 0x0f, // return 30
          0x0b,
          0x41, ...lebS(99), // default return 99
        ]),
      },
      // func 4: sum_loop(n) using loop, local.tee, br_if
      {
        locals: [[2, I32]], // local 1 = acc, local 2 = i
        code: [
          0x02, VOID,
            0x03, VOID,
              0x20, 2, 0x20, 0, 0x4a, 0x0d, 1, // if i > n break block
              0x20, 1, 0x20, 2, 0x6a, 0x21, 1, // acc += i
              0x20, 2, 0x41, 1, 0x6a, 0x22, 2, 0x1a, // i = i + 1 (tee + drop)
              0x0c, 0, // continue loop
            0x0b,
          0x0b,
          0x20, 1,
        ],
      },
      // func 5: indirect_call(slot, x)
      {
        code: [0x20, 1, 0x20, 0, 0x11, 2, 0],
      },
      // func 6: bulk_mem_test()
      {
        code: [
          // memory.fill(dst=32, val=0xAB, n=8)
          0x41, ...lebS(32), 0x41, ...lebS(0xab), 0x41, ...lebS(8), 0xfc, 0x0b, 0x00,
          // memory.copy(dst=34, src=16, n=4) -> copies "WASM" into 34..37
          0x41, ...lebS(34), 0x41, ...lebS(16), 0x41, ...lebS(4), 0xfc, 0x0a, 0x00, 0x00,
          // overlapping memory.copy(dst=35, src=34, n=4)
          0x41, ...lebS(35), 0x41, ...lebS(34), 0x41, ...lebS(4), 0xfc, 0x0a, 0x00, 0x00,
          // grow by 1 page (1 -> 2), then fail grow by 1 page (2 -> -1)
          0x41, 1, 0x40, 0x00, 0x1a,
          0x41, 1, 0x40, 0x00, 0x1a,
          // return memory.size (should be 2)
          0x3f, 0x00,
        ],
      },
      // func 7: host_bridge(a, b)
      {
        code: [
          0x20, 0, 0x20, 1, 0x10, 0, // call log_pair(a, b)
          0x23, 0, 0x6a,             // + g0
          0x24, 0,                   // g0 = result
          0x23, 0,                   // return g0
        ],
      },
    ],
    data: [
      [0x00, 0x41, 16, 0x0b, 4, 0x57, 0x41, 0x53, 0x4d], // "WASM" at offset 16
    ],
  });

  const { native, interp } = runParityModule(bytes, hostImports, { maxMemoryPages: 2 });

  assert.equal(interp.fib(10), native.fib(10));
  assert.equal(interp.fib(10), 55);

  for (const x of [0, 1, 2, 3, 99, -1]) {
    assert.equal(interp.dispatch(x), native.dispatch(x), `dispatch(${x})`);
  }
  assert.equal(interp.sum_loop(100), native.sum_loop(100));
  assert.equal(interp.sum_loop(100), 5050);

  assert.equal(interp.indirect_call(0, 8), native.indirect_call(0, 8)); // fib(8) = 21
  assert.equal(interp.indirect_call(1, 10), native.indirect_call(1, 10)); // sum_loop(10) = 55

  assert.equal(interp.bulk_mem_test(), native.bulk_mem_test());
  assert.equal(interp.memory.buffer.byteLength, 2 * 65536);
  assert.deepEqual(
    new Uint8Array(interp.memory.buffer, 16, 32),
    new Uint8Array(native.memory.buffer, 16, 32),
  );

  hostSumLog = [];
  assert.equal(interp.host_bridge(12, 30), 142);
  assert.equal(interp.g0.value, 142);
  assert.deepEqual(hostSumLog, [[12, 30]]);
});

// ============================================================================
// 4. Deterministic Traps (OOB memory, div-by-zero, unreachable, fuel, stack)
// ============================================================================

test("6 — Deterministic traps: OOB memory (incl. u32 wrap), div-by-zero, unreachable, fuel exhaustion, and call stack depth", () => {
  const bytes = encodeModule({
    types: [
      { params: [I32], results: [I32] },
      { params: [I32, I32], results: [I32] },
      { params: [], results: [] },
    ],
    funcs: [0, 1, 2, 2, 0],
    memories: [[0x01, 1, 1]],
    exports: [
      { name: "load_off1", kind: 0, index: 0 },
      { name: "div_s", kind: 0, index: 1 },
      { name: "trap_unreach", kind: 0, index: 2 },
      { name: "inf_loop", kind: 0, index: 3 },
      { name: "recurse", kind: 0, index: 4 },
    ],
    bodies: [
      // func 0: i32.load offset=1
      { code: [0x20, 0, 0x28, 0x02, 0x01] },
      // func 1: i32.div_s
      { code: [0x20, 0, 0x20, 1, 0x6d] },
      // func 2: unreachable
      { code: [0x00] },
      // func 3: loop { br 0 }
      { code: [0x03, VOID, 0x0c, 0x00, 0x0b] },
      // func 4: recurse(n) { return recurse(n + 1) }
      { code: [0x20, 0, 0x41, 1, 0x6a, 0x10, 4] },
    ],
  });

  const { instance } = instantiateWasmInterpreted(bytes, {}, { maxMemoryPages: 1, fuel: 2000, maxCallDepth: 24 });

  // OOB at 65536 and u32 wraparound attack (base = 0xffffffff, offset = 1 -> ea = 4294967296, MUST NOT wrap to 0!)
  assert.throws(() => instance.exports.load_off1(65532), (err) => err instanceof WasmTrapError && err.code === "memory_oob");
  assert.throws(() => instance.exports.load_off1(-1), (err) => err instanceof WasmTrapError && err.code === "memory_oob");

  // Division by zero & INT32_MIN / -1 overflow
  assert.throws(() => instance.exports.div_s(10, 0), (err) => err instanceof WasmTrapError && err.code === "divide_by_zero");
  assert.throws(() => instance.exports.div_s(-2147483648, -1), (err) => err instanceof WasmTrapError && err.code === "integer_overflow");

  // Unreachable
  assert.throws(() => instance.exports.trap_unreach(), (err) => err instanceof WasmTrapError && err.code === "unreachable");

  // Infinite loop -> fuel exhaustion in bounded time
  const t0 = performance.now();
  assert.throws(() => instance.exports.inf_loop(), (err) => err instanceof WasmTrapError && err.code === "fuel_exhausted");
  assert.ok(performance.now() - t0 < 500, "infinite loop must trap quickly via fuel budget");

  // Call stack depth limit
  assert.throws(() => instance.exports.recurse(0), (err) => err instanceof WasmTrapError && err.code === "call_stack_exhausted");
});

// ============================================================================
// 5. Bit-identical parity tests on REAL WASM-4 & MicroW8 cartridges
// ============================================================================

test("7 — WASM-4 bit-identical parity: native WebAssembly vs forceInterpreter on beacon.wasm and counter-save.wasm (oracle: native WebAssembly)", () => {
  for (const fixtureName of ["wasm4/beacon.wasm", "wasm4/counter-save.wasm"]) {
    const rom = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, fixtureName)));
    const romSha = sha256Hex(rom);

    const nativeAdapter = createWasm4Adapter();
    const interpAdapter = createWasm4Adapter({ forceInterpreter: true });

    const nativeRec = createRecordedAdapter(nativeAdapter, {
      systemId: "wasm4",
      profileId: nativeAdapter.describe().profileId,
      cartridgeSha256: romSha,
      keyframeInterval: 1,
    });
    const interpRec = createRecordedAdapter(interpAdapter, {
      systemId: "wasm4",
      profileId: interpAdapter.describe().profileId,
      cartridgeSha256: romSha,
      keyframeInterval: 1,
    });

    assert.equal(nativeRec.load(rom).ok, true);
    assert.equal(interpRec.load(rom).ok, true);

    const inputs = [
      { gamepad1: 0 },
      { gamepad1: 32 }, // RIGHT
      { gamepad1: 33 }, // RIGHT + BUTTON_1
      { gamepad1: 128 }, // DOWN
      { gamepad1: 1 }, // BUTTON_1
      { gamepad1: 0 },
    ];
    for (const inp of inputs) {
      nativeRec.setInput(inp);
      interpRec.setInput(inp);
      assert.equal(nativeRec.runFrame().ok, true);
      assert.equal(interpRec.runFrame().ok, true);

      const nFb = new Uint8Array(nativeRec.getFrame().rgba);
      const iFb = new Uint8Array(interpRec.getFrame().rgba);
      assert.equal(sha256Hex(iFb), sha256Hex(nFb), `${fixtureName}: RGBA framebuffer mismatch`);

      const nRam = nativeRec.readMemory(0, 65536);
      const iRam = interpRec.readMemory(0, 65536);
      assert.equal(sha256Hex(iRam), sha256Hex(nRam), `${fixtureName}: 64 KiB RAM mismatch`);
    }

    // Audio & trace parity
    assert.deepEqual(interpAdapter.getAudioEvents(), nativeAdapter.getAudioEvents(), `${fixtureName}: audio events mismatch`);
    assert.deepEqual(interpAdapter.getTraceEntries(), nativeAdapter.getTraceEntries(), `${fixtureName}: trace entries mismatch`);
    assert.deepEqual(interpAdapter.getDiskBuffer(), nativeAdapter.getDiskBuffer(), `${fixtureName}: disk buffer mismatch`);

    // Replay native recording on interpreter adapter -> bit-identical finalStateSha256!
    const recording = nativeRec.getReplayRecording();
    const replayNative = replayVmRecording({ adapter: createWasm4Adapter(), romBytes: rom, recording });
    const replayInterp = replayVmRecording({ adapter: createWasm4Adapter({ forceInterpreter: true }), romBytes: rom, recording });
    assert.equal(replayNative.ok, true, JSON.stringify(replayNative));
    assert.equal(replayInterp.ok, true, JSON.stringify(replayInterp));
    assert.equal(replayInterp.finalStateSha256, replayNative.finalStateSha256, `${fixtureName}: finalStateSha256 parity`);
    assert.equal(replayInterp.finalFbSha256, replayNative.finalFbSha256, `${fixtureName}: finalFbSha256 parity`);
  }
});

test("8 — MicroW8 bit-identical parity: native WebAssembly vs forceInterpreter on beacon.wasm and beacon.uw8 (oracle: native WebAssembly)", () => {
  for (const fixtureName of ["microw8/beacon.wasm", "microw8/beacon.uw8"]) {
    const rom = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, fixtureName)));
    const romSha = sha256Hex(rom);

    const nativeAdapter = createMicrow8Adapter();
    const interpAdapter = createMicrow8Adapter({ forceInterpreter: true });

    const nativeRec = createRecordedAdapter(nativeAdapter, {
      systemId: "microw8",
      profileId: nativeAdapter.describe().profileId,
      cartridgeSha256: romSha,
      keyframeInterval: 1,
    });
    const interpRec = createRecordedAdapter(interpAdapter, {
      systemId: "microw8",
      profileId: interpAdapter.describe().profileId,
      cartridgeSha256: romSha,
      keyframeInterval: 1,
    });

    assert.equal(nativeRec.load(rom).ok, true);
    assert.equal(interpRec.load(rom).ok, true);

    const inputs = [
      { buttons: 0, mouseX: 10, mouseY: 20, mouseButtons: 0 },
      { buttons: 0x08, mouseX: 50, mouseY: 60, mouseButtons: 1 },
      { buttons: 0x11, mouseX: 120, mouseY: 80, mouseButtons: 0 },
      { buttons: 0x02, mouseX: 160, mouseY: 120, mouseButtons: 2 },
    ];
    for (const inp of inputs) {
      nativeRec.setInput(inp);
      interpRec.setInput(inp);
      assert.equal(nativeRec.runFrame().ok, true);
      assert.equal(interpRec.runFrame().ok, true);

      const nFb = new Uint8Array(nativeRec.getFrame().rgba);
      const iFb = new Uint8Array(interpRec.getFrame().rgba);
      assert.equal(sha256Hex(iFb), sha256Hex(nFb), `${fixtureName}: 320x240 RGBA framebuffer mismatch`);

      const memSize = nativeAdapter.getDiagnostics().memBytes;
      assert.equal(interpAdapter.getDiagnostics().memBytes, memSize, `${fixtureName}: memBytes mismatch`);
      const nRam = nativeRec.readMemory(0, memSize);
      const iRam = interpRec.readMemory(0, memSize);
      assert.equal(sha256Hex(iRam), sha256Hex(nRam), `${fixtureName}: linear RAM mismatch`);
    }

    // Replay native recording on interpreter adapter -> bit-identical finalStateSha256!
    const recording = nativeRec.getReplayRecording();
    const replayNative = replayVmRecording({ adapter: createMicrow8Adapter(), romBytes: rom, recording });
    const replayInterp = replayVmRecording({ adapter: createMicrow8Adapter({ forceInterpreter: true }), romBytes: rom, recording });
    assert.equal(replayNative.ok, true, JSON.stringify(replayNative));
    assert.equal(replayInterp.ok, true, JSON.stringify(replayInterp));
    assert.equal(replayInterp.finalStateSha256, replayNative.finalStateSha256, `${fixtureName}: finalStateSha256 parity`);
    assert.equal(replayInterp.finalFbSha256, replayNative.finalFbSha256, `${fixtureName}: finalFbSha256 parity`);
  }
});

test("9 — Automatic fallback when WebAssembly.Module throws workerd CompileError ('Wasm code generation disallowed by embedder')", () => {
  const origModule = WebAssembly.Module;
  const origMemory = WebAssembly.Memory;
  try {
    // Simulate Cloudflare workerd disallowing dynamic Wasm compilation
    WebAssembly.Module = function BlockedModule() {
      throw new WebAssembly.CompileError("Wasm code generation disallowed by embedder");
    };
    WebAssembly.Memory = function BlockedMemory() {
      throw new Error("WebAssembly.Memory unavailable");
    };

    for (const [factory, fixture] of [
      [createWasm4Adapter, "wasm4/beacon.wasm"],
      [createMicrow8Adapter, "microw8/beacon.wasm"],
    ]) {
      const rom = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, fixture)));
      const adapter = factory(); // NOT passing forceInterpreter!
      const loadRes = adapter.load(rom);
      assert.equal(loadRes.ok, true, `${fixture} auto-fallback load failed: ${JSON.stringify(loadRes)}`);
      const f1 = adapter.runFrame();
      assert.equal(f1.ok, true, `${fixture} auto-fallback runFrame failed: ${JSON.stringify(f1)}`);
      const frame = adapter.getFrame();
      assert.ok(frame.rgba.some((v, idx) => idx % 4 !== 3 && v !== 0), `${fixture} rendered non-empty pixels`);
    }
  } finally {
    WebAssembly.Module = origModule;
    WebAssembly.Memory = origMemory;
  }
});

test("10 — createInterpretedMemory enforces initialPages/maxPages bounds and preserves bytes on grow()", () => {
  const mem = createInterpretedMemory(1, 2);
  assert.equal(mem.buffer.byteLength, 65536);
  new Uint8Array(mem.buffer)[123] = 0x5a;
  assert.equal(mem.grow(1), 1);
  assert.equal(mem.buffer.byteLength, 131072);
  assert.equal(new Uint8Array(mem.buffer)[123], 0x5a);
  assert.equal(mem.grow(1), -1);
  assert.equal(mem.buffer.byteLength, 131072);
  assert.equal(parseWasmModule(new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00])).exports.length, 0);
});

test("11 — All 23 memory load/store ops, Start section, select, call_indirect traps, trunc traps, and bulk-memory OOB traps (oracle: V8 WebAssembly)", () => {
  const bytes = encodeModule({
    types: [
      { params: [], results: [] },            // 0: start
      { params: [I32], results: [I32] },      // 1
      { params: [I32], results: [I64] },      // 2
      { params: [I32], results: [F32] },      // 3
      { params: [I32], results: [F64] },      // 4
      { params: [F64], results: [I32] },      // 5
      { params: [F64], results: [I64] },      // 6
      { params: [I32, I32, I32], results: [I32] }, // 7: select / bulk
    ],
    funcs: [
      0, // 0: start() writes magic 0xDEADBEEF at 0
      1, // 1: mem_roundtrip_i32(base) -> tests store/store8/store16 + load/load8_s/u/load16_s/u with offset
      2, // 2: mem_roundtrip_i64(base) -> tests i64 store/store8/store16/store32 + load/load8/16/32 s/u
      3, // 3: mem_roundtrip_f32(base)
      4, // 4: mem_roundtrip_f64(base)
      7, // 5: sel(a, b, c)
      1, // 6: call_ind(idx) -> table[idx](7) with type 1
      5, // 7: trunc_f64_i32_s
      6, // 8: trunc_f64_i64_u
      7, // 9: mem_copy_oob(dst, src, n)
      7, // 10: mem_fill_oob(dst, val, n)
    ],
    tables: [[0x70, 0x01, 3, 3]],
    memories: [[0x01, 1, 1]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "mem_roundtrip_i32", kind: 0, index: 1 },
      { name: "mem_roundtrip_i64", kind: 0, index: 2 },
      { name: "mem_roundtrip_f32", kind: 0, index: 3 },
      { name: "mem_roundtrip_f64", kind: 0, index: 4 },
      { name: "sel", kind: 0, index: 5 },
      { name: "call_ind", kind: 0, index: 6 },
      { name: "trunc_f64_i32_s", kind: 0, index: 7 },
      { name: "trunc_f64_i64_u", kind: 0, index: 8 },
      { name: "mem_copy_oob", kind: 0, index: 9 },
      { name: "mem_fill_oob", kind: 0, index: 10 },
    ],
    start: 0,
    // Table slot 0 = func 1 (type 1), slot 1 = func 0 (type 0 -> mismatch!), slot 2 = uninitialized
    elements: [[0x00, 0x41, 0x00, 0x0b, 2, 1, 0]],
    bodies: [
      // 0: start() -> store 0xdeadbeef at 0
      { code: [0x41, 0, 0x41, ...lebS(-559038737), 0x36, 0x02, 0x00] },
      // 1: mem_roundtrip_i32(base)
      {
        code: [
          // store32 0x80ff80ff at base+4, store8 0xfe at base+8, store16 0x8001 at base+10
          0x20, 0, 0x41, ...lebS(-2130738945), 0x36, 0x02, 0x04,
          0x20, 0, 0x41, ...lebS(0xfe), 0x3a, 0x00, 0x08,
          0x20, 0, 0x41, ...lebS(0x8001), 0x3b, 0x01, 0x0a,
          // combine loads: load(base+4) ^ load8_s(base+8) ^ load8_u(base+8) ^ load16_s(base+10) ^ load16_u(base+10)
          0x20, 0, 0x28, 0x02, 0x04,
          0x20, 0, 0x2c, 0x00, 0x08, 0x73,
          0x20, 0, 0x2d, 0x00, 0x08, 0x73,
          0x20, 0, 0x2e, 0x01, 0x0a, 0x73,
          0x20, 0, 0x2f, 0x01, 0x0a, 0x73,
        ],
      },
      // 2: mem_roundtrip_i64(base)
      {
        code: [
          0x20, 0, 0x42, ...lebS64(-0x123456789abcdef0n), 0x37, 0x03, 0x00,
          0x20, 0, 0x42, ...lebS64(0x81n), 0x3c, 0x00, 0x08,
          0x20, 0, 0x42, ...lebS64(0x8002n), 0x3d, 0x01, 0x0a,
          0x20, 0, 0x42, ...lebS64(0x80000003n), 0x3e, 0x02, 0x0c,
          0x20, 0, 0x29, 0x03, 0x00,
          0x20, 0, 0x30, 0x00, 0x08, 0x85,
          0x20, 0, 0x31, 0x00, 0x08, 0x85,
          0x20, 0, 0x32, 0x01, 0x0a, 0x85,
          0x20, 0, 0x33, 0x01, 0x0a, 0x85,
          0x20, 0, 0x34, 0x02, 0x0c, 0x85,
          0x20, 0, 0x35, 0x02, 0x0c, 0x85,
        ],
      },
      // 3: mem_roundtrip_f32(base)
      { code: [0x20, 0, 0x43, ...f32Bytes(-3.25), 0x38, 0x02, 0x00, 0x20, 0, 0x2a, 0x02, 0x00] },
      // 4: mem_roundtrip_f64(base)
      { code: [0x20, 0, 0x44, ...f64Bytes(Math.PI), 0x39, 0x03, 0x00, 0x20, 0, 0x2b, 0x03, 0x00] },
      // 5: sel(a, b, c)
      { code: [0x20, 0, 0x20, 1, 0x20, 2, 0x1b] },
      // 6: call_ind(idx) -> call_indirect type 1 (param 64)
      { code: [0x41, ...lebS(64), 0x20, 0, 0x11, 1, 0] },
      // 7: i32.trunc_f64_s
      { code: [0x20, 0, 0xaa] },
      // 8: i64.trunc_f64_u
      { code: [0x20, 0, 0xb1] },
      // 9: memory.copy
      { code: [0x20, 0, 0x20, 1, 0x20, 2, 0xfc, 0x0a, 0x00, 0x00, 0x41, 1] },
      // 10: memory.fill
      { code: [0x20, 0, 0x20, 1, 0x20, 2, 0xfc, 0x0b, 0x00, 0x41, 1] },
    ],
  });

  const { native, interp } = runParityModule(bytes, {}, { maxMemoryPages: 1 });

  // Start section ran during instantiation
  assert.equal(new DataView(interp.memory.buffer).getInt32(0, true), -559038737);
  assert.equal(new DataView(interp.memory.buffer).getInt32(0, true), new DataView(native.memory.buffer).getInt32(0, true));

  // All 23 load/store ops parity
  assert.equal(interp.mem_roundtrip_i32(64), native.mem_roundtrip_i32(64));
  assert.equal(interp.mem_roundtrip_i64(128), native.mem_roundtrip_i64(128));
  assertBitEqualNumber(interp.mem_roundtrip_f32(192), native.mem_roundtrip_f32(192), "f32 load/store");
  assertBitEqualNumber(interp.mem_roundtrip_f64(200), native.mem_roundtrip_f64(200), "f64 load/store");

  // select
  assert.equal(interp.sel(11, 22, 1), 11);
  assert.equal(interp.sel(11, 22, 0), 22);

  // call_indirect: valid slot 0, type-mismatch slot 1, uninitialized slot 2, OOB slot 9
  assert.equal(interp.call_ind(0), native.call_ind(0));
  assert.throws(() => interp.call_ind(1), (err) => err instanceof WasmTrapError && err.code === "indirect_call_type_mismatch");
  assert.throws(() => interp.call_ind(2), (err) => err instanceof WasmTrapError && err.code === "uninitialized_element");
  assert.throws(() => interp.call_ind(9), (err) => err instanceof WasmTrapError && err.code === "undefined_element");

  // trunc traps on NaN & overflow
  assert.throws(() => interp.trunc_f64_i32_s(NaN), (err) => err instanceof WasmTrapError && err.code === "invalid_conversion");
  assert.throws(() => interp.trunc_f64_i32_s(2147483648), (err) => err instanceof WasmTrapError && err.code === "integer_overflow");
  assert.throws(() => interp.trunc_f64_i64_u(-1), (err) => err instanceof WasmTrapError && err.code === "integer_overflow");
  assert.throws(() => interp.trunc_f64_i64_u(1e30), (err) => err instanceof WasmTrapError && err.code === "integer_overflow");

  // memory.copy & memory.fill OOB traps
  assert.throws(() => interp.mem_copy_oob(65530, 0, 10), (err) => err instanceof WasmTrapError && err.code === "memory_oob");
  assert.throws(() => interp.mem_fill_oob(65530, 0xaa, 10), (err) => err instanceof WasmTrapError && err.code === "memory_oob");
});

test("12 — WASM-4 & MicroW8 snapshot/restore, resetSameRom, MicroW8 memory.grow(1), and MicroW8 snd() PCM parity under forceInterpreter", () => {
  // WASM-4 snapshot/restore & resetSameRom parity
  const w4Rom = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "wasm4/counter-save.wasm")));
  const w4Native = createWasm4Adapter();
  const w4Interp = createWasm4Adapter({ forceInterpreter: true });
  assert.equal(w4Native.load(w4Rom).ok, true);
  assert.equal(w4Interp.load(w4Rom).ok, true);

  for (let i = 0; i < 4; i++) {
    w4Native.setInput({ gamepad1: i % 2 === 0 ? 1 : 0 });
    w4Interp.setInput({ gamepad1: i % 2 === 0 ? 1 : 0 });
    assert.equal(w4Native.runFrame().ok, true);
    assert.equal(w4Interp.runFrame().ok, true);
  }
  const snapNative = w4Native.snapshot();
  const snapInterp = w4Interp.snapshot();
  assert.equal(snapNative.ok, true);
  assert.equal(snapInterp.ok, true);
  assert.equal(snapInterp.envelope.payload.memoryBase64, snapNative.envelope.payload.memoryBase64);
  assert.equal(snapInterp.envelope.payload.diskBase64, snapNative.envelope.payload.diskBase64);

  // Reset preserving disk, advance, restore, verify exact parity
  assert.equal(w4Native.resetSameRom({ preserveDisk: true }).ok, true);
  assert.equal(w4Interp.resetSameRom({ preserveDisk: true }).ok, true);
  assert.equal(w4Native.runFrame().ok, true);
  assert.equal(w4Interp.runFrame().ok, true);
  assert.equal(sha256Hex(w4Interp.readMemory(0, 65536)), sha256Hex(w4Native.readMemory(0, 65536)));
  assert.equal(w4Interp.restore(snapInterp.envelope).ok, true);
  assert.equal(w4Native.restore(snapNative.envelope).ok, true);
  assert.equal(sha256Hex(w4Interp.readMemory(0, 65536)), sha256Hex(w4Native.readMemory(0, 65536)));

  // MicroW8 custom cart with start() calling memory.grow(1) + upd() + snd(i32)->f32
  const mw8Custom = encodeModule({
    types: [
      { params: [], results: [] },
      { params: [I32], results: [F32] },
    ],
    funcs: [0, 0, 1],
    memories: [[0x01, 1, 2]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "start", kind: 0, index: 0 },
      { name: "upd", kind: 0, index: 1 },
      { name: "snd", kind: 0, index: 2 },
    ],
    bodies: [
      // start(): grow memory by 1 page (1 -> 2 pages) and write 42 to address 70000
      { code: [0x41, 1, 0x40, 0x00, 0x1a, 0x41, ...lebS(70000), 0x41, 42, 0x3a, 0x00, 0x00] },
      // upd(): write frame-dependent byte into framebuffer at 0x00078
      { code: [0x41, ...lebS(0x00078), 0x41, ...lebS(0x00040), 0x28, 0x02, 0x00, 0x3a, 0x00, 0x00] },
      // snd(sampleIdx): (sampleIdx & 63) / 64.0 - 0.5
      {
        code: [
          0x20, 0, 0x41, ...lebS(63), 0x71, 0xb2,
          0x43, ...f32Bytes(64.0), 0x95,
          0x43, ...f32Bytes(0.5), 0x93,
        ],
      },
    ],
  });

  const mwNative = createMicrow8Adapter();
  const mwInterp = createMicrow8Adapter({ forceInterpreter: true });
  assert.equal(mwNative.load(mw8Custom).ok, true);
  assert.equal(mwInterp.load(mw8Custom).ok, true);
  assert.equal(mwNative.getDiagnostics().memBytes, 2 * 65536);
  assert.equal(mwInterp.getDiagnostics().memBytes, 2 * 65536);
  assert.equal(mwInterp.readMemory(70000, 1)[0], 42);

  assert.equal(mwNative.runFrame().ok, true);
  assert.equal(mwInterp.runFrame().ok, true);
  assert.equal(sha256Hex(mwInterp.getFrame().rgba), sha256Hex(mwNative.getFrame().rgba));
  assert.deepEqual(mwInterp.getAudioPcm().samples, mwNative.getAudioPcm().samples);
});

test("13 — Real Zig-compiled chip8_core.wasm executes bit-identically in instantiateWasmInterpreted vs native WebAssembly (oracle: V8 WebAssembly)", () => {
  const coreBytes = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "chip8/core/chip8_core.wasm")));
  const nativeInst = new WebAssembly.Instance(new WebAssembly.Module(coreBytes), {});
  const interpRes = instantiateWasmInterpreted(coreBytes, {}, { maxMemoryPages: 64, fuel: 10_000_000 });
  const nExp = nativeInst.exports;
  const iExp = interpRes.instance.exports;

  assert.equal(iExp.plaza_abi_version(), nExp.plaza_abi_version());
  nExp.chip8_reset(0);
  iExp.chip8_reset(0);
  assert.equal(iExp.chip8_get_fb_w(), nExp.chip8_get_fb_w());
  assert.equal(iExp.chip8_get_fb_h(), nExp.chip8_get_fb_h());

  // Load a small CHIP-8 program (sets V0=4, V1=4, I=0x050 font '0', draws 5-byte sprite at (4,4), loops)
  const prog = new Uint8Array([0x60, 0x04, 0x61, 0x04, 0xa0, 0x50, 0xd0, 0x15, 0x12, 0x08]);
  new Uint8Array(nExp.memory.buffer, nExp.chip8_get_rom_ptr(), prog.length).set(prog);
  new Uint8Array(iExp.memory.buffer, iExp.chip8_get_rom_ptr(), prog.length).set(prog);
  assert.equal(iExp.chip8_load_rom(prog.length), nExp.chip8_load_rom(prog.length));

  for (let f = 0; f < 3; f++) {
    assert.equal(iExp.chip8_run_frame(), nExp.chip8_run_frame());
  }
  assert.equal(iExp.chip8_get_pc(), nExp.chip8_get_pc());
  assert.equal(iExp.chip8_get_lit_pixels(), nExp.chip8_get_lit_pixels());
  assert.ok(iExp.chip8_get_lit_pixels() > 0, "CHIP-8 sprite should light pixels");

  const nFb = new Uint8Array(nExp.memory.buffer, nExp.chip8_get_fb_ptr(), nExp.chip8_get_fb_len());
  const iFb = new Uint8Array(iExp.memory.buffer, iExp.chip8_get_fb_ptr(), iExp.chip8_get_fb_len());
  assert.equal(sha256Hex(iFb), sha256Hex(nFb), "chip8_core.wasm framebuffer bit-exact parity");
});

// ============================================================================
// 6. Security & Spec Hardening Regression Tests (Challenger #1 Defects #1 & #2)
// ============================================================================

test("14 — Defect #1: Unbounded table OOM bombs rejected before allocation in WASM-4, MicroW8, parseWasmModule, and instantiateWasmInterpreted", () => {
  assert.equal(DEFAULT_MAX_TABLE_ELEMENTS, 65536);

  // 63-byte valid WASM-4 cartridge declaring (table 67108864 funcref) -> would allocate 256 MiB if uncapped
  const wasm4TableBomb = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 1, 1]],
    funcs: [0],
    tables: [[0x70, 0x00, ...lebU(67_108_864)]],
    exports: [{ name: "update", kind: 0, index: 0 }],
    bodies: [{ code: [] }],
  });
  assert.ok(wasm4TableBomb.length < 80, `expected tiny bomb binary, got ${wasm4TableBomb.length} bytes`);

  const abBefore = process.memoryUsage().arrayBuffers;

  const w4Val = validateWasm4Binary(wasm4TableBomb);
  assert.equal(w4Val.ok, false);
  assert.equal(w4Val.code, "oversized_table");

  const w4Adapter = createWasm4Adapter({ forceInterpreter: true });
  const w4Load = w4Adapter.load(wasm4TableBomb);
  assert.equal(w4Load.ok, false);
  assert.equal(w4Load.code, "oversized_table");

  assert.throws(() => parseWasmModule(wasm4TableBomb), (err) => err instanceof WasmParseError);
  assert.throws(
    () => instantiateWasmInterpreted(wasm4TableBomb, { env: { memory: createInterpretedMemory(1, 1) } }),
    (err) => err instanceof WasmParseError,
  );

  // Even a synthetic pre-parsed module with oversized table must fail closed with WasmLinkError before Int32Array allocation
  const forgedMod = {
    __wasmParsedModule: true,
    types: [],
    imports: [],
    funcTypeIndices: [],
    tables: [{ elemType: 0x70, min: 67_108_864, max: null }],
    memories: [],
    globals: [],
    exports: [],
    startFuncIdx: null,
    elements: [],
    bodies: [],
    dataSegments: [],
  };
  assert.throws(() => instantiateWasmInterpreted(forgedMod, {}), (err) => err instanceof WasmLinkError);

  // Imported table exceeding maxTableElements (both declared min and runtime host length)
  const importedTableBomb = encodeModule({
    imports: [[...strBytes("env"), ...strBytes("tbl"), 0x01, 0x70, 0x00, ...lebU(67_108_864)]],
  });
  assert.throws(() => parseWasmModule(importedTableBomb), (err) => err instanceof WasmParseError);
  assert.throws(
    () => instantiateWasmInterpreted(importedTableBomb, { env: { tbl: { length: 67_108_864 } } }),
    (err) => err instanceof WasmParseError,
  );
  const smallImportedTable = encodeModule({
    imports: [[...strBytes("env"), ...strBytes("tbl"), 0x01, 0x70, 0x00, ...lebU(1)]],
  });
  assert.throws(
    () => instantiateWasmInterpreted(smallImportedTable, { env: { tbl: { length: 67_108_864 } } }),
    (err) => err instanceof WasmLinkError,
  );

  // MicroW8 oversized table & max < min table limits
  const mw8TableBomb = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    tables: [[0x70, 0x00, ...lebU(67_108_864)]],
    memories: [[0x01, 1, 1]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "upd", kind: 0, index: 0 },
    ],
    bodies: [{ code: [] }],
  });
  const mw8Val = validateMicrow8Binary(mw8TableBomb);
  assert.equal(mw8Val.ok, false);
  assert.equal(mw8Val.code, "oversized_table");
  const mw8Load = createMicrow8Adapter({ forceInterpreter: true }).load(mw8TableBomb);
  assert.equal(mw8Load.ok, false);
  assert.equal(mw8Load.code, "oversized_table");

  const mw8InvertedTable = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    tables: [[0x70, 0x01, ...lebU(16), ...lebU(4)]], // max (4) < min (16)
    memories: [[0x01, 1, 1]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "upd", kind: 0, index: 0 },
    ],
    bodies: [{ code: [] }],
  });
  assert.equal(validateMicrow8Binary(mw8InvertedTable).ok, false);
  assert.equal(validateMicrow8Binary(mw8InvertedTable).code, "invalid_table_limits");
  assert.throws(() => parseWasmModule(mw8InvertedTable), (err) => err instanceof WasmParseError);

  const w4InvertedTable = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 1, 1]],
    funcs: [0],
    tables: [[0x70, 0x01, ...lebU(16), ...lebU(4)]],
    exports: [{ name: "update", kind: 0, index: 0 }],
    bodies: [{ code: [] }],
  });
  assert.equal(validateWasm4Binary(w4InvertedTable).ok, false);
  assert.equal(validateWasm4Binary(w4InvertedTable).code, "invalid_table_limits");

  const abDelta = process.memoryUsage().arrayBuffers - abBefore;
  assert.ok(abDelta < 4 * 1024 * 1024, `expected near-zero ArrayBuffer growth, got ${abDelta} bytes`);
});

test("15 — Defect #1: Pre-bounds LEB128 vector allocation bombs (br_table, Type, Element, Locals) rejected before allocation", () => {
  const HUGE_COUNT = 0x04000000; // 67,108,864 -> 256 MiB if Uint32Array(count) allocated before bounds check
  const abBefore = process.memoryUsage().arrayBuffers;

  // 1) 30-byte malformed br_table bomb (count = 0x04000000)
  const brTableBomb = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    bodies: [{ code: [0x41, 0x00, 0x0e, ...lebU(HUGE_COUNT)] }],
  });
  assert.ok(brTableBomb.length <= 40, `expected tiny br_table bomb, got ${brTableBomb.length} bytes`);
  assert.throws(() => parseWasmModule(brTableBomb), (err) => err instanceof WasmParseError);

  // 2) Malformed Type section params bomb (pCount = 0x04000000)
  const typeParamsBomb = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...section(1, [0x01, 0x60, ...lebU(HUGE_COUNT), 0x00]),
  ]);
  assert.throws(() => parseWasmModule(typeParamsBomb), (err) => err instanceof WasmParseError);

  // 3) Malformed Type section results bomb (rCount = 0x04000000)
  const typeResultsBomb = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...section(1, [0x01, 0x60, 0x00, ...lebU(HUGE_COUNT)]),
  ]);
  assert.throws(() => parseWasmModule(typeResultsBomb), (err) => err instanceof WasmParseError);

  // 4) Malformed Element section bombs across flags 0, 1, 2, 3
  for (const elemPayload of [
    [0x01, 0x00, 0x41, 0x00, 0x0b, ...lebU(HUGE_COUNT)],             // flags=0 active
    [0x01, 0x01, 0x00, ...lebU(HUGE_COUNT)],                         // flags=1 passive
    [0x01, 0x02, 0x00, 0x41, 0x00, 0x0b, 0x00, ...lebU(HUGE_COUNT)], // flags=2 active tableIdx
    [0x01, 0x03, 0x00, ...lebU(HUGE_COUNT)],                         // flags=3 declarative
  ]) {
    const elemBomb = new Uint8Array([
      0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
      ...section(4, [0x01, 0x70, 0x00, 0x01]),
      ...section(9, elemPayload),
    ]);
    assert.throws(() => parseWasmModule(elemBomb), (err) => err instanceof WasmParseError);
  }

  // 5) Malformed local declaration bomb (rep = 0x04000000 and cumulative > 65536)
  const localRepBomb = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    bodies: [{ locals: [[HUGE_COUNT, I32]], code: [] }],
  });
  assert.throws(() => parseWasmModule(localRepBomb), (err) => err instanceof WasmParseError);

  const localSumBomb = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    bodies: [{ locals: [[40_000, I32], [40_000, I32]], code: [] }],
  });
  assert.throws(() => parseWasmModule(localSumBomb), (err) => err instanceof WasmParseError);

  const abDelta = process.memoryUsage().arrayBuffers - abBefore;
  assert.ok(abDelta < 4 * 1024 * 1024, `expected < 4 MiB ArrayBuffer growth, got ${abDelta} bytes`);
});

test("16 — Defect #2: Immutable global.set, OOB indices (call/call_indirect/global/local/export/start/element), and orphan DataCount rejected (oracle: V8 WebAssembly)", () => {
  // 1) global.set on immutable defined global
  const immGlobalWrite = encodeModule({
    types: [{ params: [], results: [I32] }],
    funcs: [0],
    globals: [[I32, 0x00, 0x41, ...lebS(7), 0x0b]], // immutable i32 = 7
    exports: [{ name: "mutate", kind: 0, index: 0 }],
    bodies: [{ code: [0x41, ...lebS(42), 0x24, 0x00, 0x23, 0x00] }],
  });
  assert.throws(() => new WebAssembly.Module(immGlobalWrite), WebAssembly.CompileError);
  assert.throws(() => parseWasmModule(immGlobalWrite), (err) => err instanceof WasmParseError);
  assert.throws(() => instantiateWasmInterpreted(immGlobalWrite), (err) => err instanceof WasmParseError);

  // 2) global.set on immutable imported global
  const immImpGlobalWrite = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("g"), 0x03, I32, 0x00]],
    funcs: [0],
    exports: [{ name: "mutate", kind: 0, index: 0 }],
    bodies: [{ code: [0x41, ...lebS(99), 0x24, 0x00] }],
  });
  assert.throws(() => new WebAssembly.Module(immImpGlobalWrite), WebAssembly.CompileError);
  assert.throws(() => parseWasmModule(immImpGlobalWrite), (err) => err instanceof WasmParseError);

  // 3) OOB call 99, global.get 99, global.set 99, local.get 99, local.set 99, local.tee 99, call_indirect OOB type/table
  const oobModules = [
    ["call 99", { types: [{ params: [], results: [] }], funcs: [0], bodies: [{ code: [0x10, ...lebU(99)] }] }],
    ["call_indirect type 99", { types: [{ params: [], results: [] }], funcs: [0], tables: [[0x70, 0x00, 1]], bodies: [{ code: [0x41, 0, 0x11, ...lebU(99), 0x00] }] }],
    ["call_indirect table 99", { types: [{ params: [], results: [] }], funcs: [0], tables: [[0x70, 0x00, 1]], bodies: [{ code: [0x41, 0, 0x11, 0x00, ...lebU(99)] }] }],
    ["global.get 99", { types: [{ params: [], results: [I32] }], funcs: [0], bodies: [{ code: [0x23, ...lebU(99)] }] }],
    ["global.set 99", { types: [{ params: [], results: [] }], funcs: [0], bodies: [{ code: [0x41, 1, 0x24, ...lebU(99)] }] }],
    ["local.get 99", { types: [{ params: [], results: [I32] }], funcs: [0], bodies: [{ code: [0x20, ...lebU(99)] }] }],
    ["local.set 99", { types: [{ params: [], results: [] }], funcs: [0], bodies: [{ code: [0x41, 1, 0x21, ...lebU(99)] }] }],
    ["local.tee 99", { types: [{ params: [], results: [I32] }], funcs: [0], bodies: [{ code: [0x41, 1, 0x22, ...lebU(99)] }] }],
    ["export func 99", { types: [{ params: [], results: [] }], funcs: [0], exports: [{ name: "f", kind: 0, index: 99 }], bodies: [{ code: [] }] }],
    ["export table 99", { exports: [{ name: "t", kind: 1, index: 99 }] }],
    ["export memory 99", { exports: [{ name: "m", kind: 2, index: 99 }] }],
    ["export global 99", { exports: [{ name: "g", kind: 3, index: 99 }] }],
    ["start func 99", { types: [{ params: [], results: [] }], funcs: [0], start: 99, bodies: [{ code: [] }] }],
    ["element func 99", { types: [{ params: [], results: [] }], funcs: [0], tables: [[0x70, 0x00, 1]], elements: [[0x00, 0x41, 0x00, 0x0b, 1, 99]], bodies: [{ code: [] }] }],
    ["element table 99", { types: [{ params: [], results: [] }], funcs: [0], tables: [[0x70, 0x00, 1]], elements: [[0x02, ...lebU(99), 0x41, 0x00, 0x0b, 0x00, 1, 0]], bodies: [{ code: [] }] }],
  ];

  for (const [label, spec] of oobModules) {
    const bytes = encodeModule(spec);
    assert.throws(() => new WebAssembly.Module(bytes), WebAssembly.CompileError, `V8 should reject ${label}`);
    assert.throws(
      () => parseWasmModule(bytes),
      (err) => err instanceof WasmParseError,
      `parseWasmModule should throw WasmParseError on ${label}`,
    );
    assert.throws(
      () => instantiateWasmInterpreted(bytes),
      (err) => err instanceof WasmParseError,
      `instantiateWasmInterpreted should throw WasmParseError on ${label}`,
    );
  }

  // 4) Runtime defense-in-depth guards if a synthetic pre-parsed module bypasses parseWasmModule
  const makeSyntheticMod = (code, extra = {}) => ({
    __wasmParsedModule: true,
    types: [{ params: new Uint8Array(0), results: new Uint8Array(0) }],
    imports: [],
    funcTypeIndices: [0],
    tables: [],
    memories: [],
    globals: [{ valType: I32, mutable: false, initExpr: [{ op: 0x41, v: 7 }] }],
    exports: [
      { name: "run", kind: "function", kindByte: 0, index: 0 },
      { name: "g0", kind: "global", kindByte: 3, index: 0 },
    ],
    startFuncIdx: null,
    elements: [],
    bodies: [{ localTypes: [], code: [...code, { op: 0x0b }] }],
    dataSegments: [],
    ...extra,
  });

  const immRuntimeInst = instantiateWasmInterpreted(makeSyntheticMod([{ op: 0x41, v: 42 }, { op: 0x24, a: 0 }])).instance;
  assert.throws(() => immRuntimeInst.exports.run(), (err) => err instanceof WasmTrapError && err.code === "immutable_global");
  assert.equal(immRuntimeInst.exports.g0.value, 7, "immutable global must remain unmutated after trapped global.set");

  const oobCallInst = instantiateWasmInterpreted(makeSyntheticMod([{ op: 0x10, a: 99 }])).instance;
  assert.throws(() => oobCallInst.exports.run(), (err) => err instanceof WasmTrapError && err.code === "invalid_func");

  const oobGGetInst = instantiateWasmInterpreted(makeSyntheticMod([{ op: 0x23, a: 99 }, { op: 0x1a }])).instance;
  assert.throws(() => oobGGetInst.exports.run(), (err) => err instanceof WasmTrapError && err.code === "invalid_global");

  const oobGSetInst = instantiateWasmInterpreted(makeSyntheticMod([{ op: 0x41, v: 1 }, { op: 0x24, a: 99 }])).instance;
  assert.throws(() => oobGSetInst.exports.run(), (err) => err instanceof WasmTrapError && err.code === "invalid_global");

  const oobLGetInst = instantiateWasmInterpreted(makeSyntheticMod([{ op: 0x20, a: 99 }, { op: 0x1a }])).instance;
  assert.throws(() => oobLGetInst.exports.run(), (err) => err instanceof WasmTrapError && err.code === "invalid_local");

  const oobLSetInst = instantiateWasmInterpreted(makeSyntheticMod([{ op: 0x41, v: 1 }, { op: 0x21, a: 99 }])).instance;
  assert.throws(() => oobLSetInst.exports.run(), (err) => err instanceof WasmTrapError && err.code === "invalid_local");

  const oobLTeeInst = instantiateWasmInterpreted(makeSyntheticMod([{ op: 0x41, v: 1 }, { op: 0x22, a: 99 }, { op: 0x1a }])).instance;
  assert.throws(() => oobLTeeInst.exports.run(), (err) => err instanceof WasmTrapError && err.code === "invalid_local");

  // 5) Orphan DataCount section (> 0) without matching Data section
  const orphanDataCount = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...section(12, lebU(5)), // DataCount = 5, no Data section (id 11)
  ]);
  assert.throws(() => new WebAssembly.Module(orphanDataCount), WebAssembly.CompileError);
  assert.throws(() => parseWasmModule(orphanDataCount), (err) => err instanceof WasmParseError);
  assert.throws(() => instantiateWasmInterpreted(orphanDataCount), (err) => err instanceof WasmParseError);

  // Zero DataCount with no Data section matches V8 (valid)
  const zeroDataCount = new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...section(12, lebU(0)),
  ]);
  assert.doesNotThrow(() => new WebAssembly.Module(zeroDataCount));
  assert.doesNotThrow(() => parseWasmModule(zeroDataCount));
});

test("17 — Cumulative multi-table OOM bomb (256x65536, 2x40000, 17x1) rejected by WASM-4, MicroW8, parseWasmModule, and instantiateWasmInterpreted with near-zero ArrayBuffer growth", () => {
  assert.equal(DEFAULT_MAX_TABLES, 16);
  assert.equal(DEFAULT_MAX_TABLE_ELEMENTS, 65536);

  const abBefore = process.memoryUsage().arrayBuffers;

  // 1) 256-table x 65,536-element WASM-4 cartridge (~1.3 KiB -> would allocate 64 MiB uncapped)
  const tables256x64k = Array.from({ length: 256 }, () => [0x70, 0x00, ...lebU(65536)]);
  const wasm4MultiTableBomb = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 1, 1]],
    funcs: [0],
    tables: tables256x64k,
    exports: [{ name: "update", kind: 0, index: 0 }],
    bodies: [{ code: [] }],
  });
  assert.ok(wasm4MultiTableBomb.length < 2048, `expected small cart, got ${wasm4MultiTableBomb.length}B`);

  const w4Val = validateWasm4Binary(wasm4MultiTableBomb);
  assert.equal(w4Val.ok, false);
  assert.equal(w4Val.code, "oversized_table");
  const w4Load = createWasm4Adapter({ forceInterpreter: true }).load(wasm4MultiTableBomb);
  assert.equal(w4Load.ok, false);
  assert.equal(w4Load.code, "oversized_table");
  assert.throws(() => parseWasmModule(wasm4MultiTableBomb), (err) => err instanceof WasmParseError);
  assert.throws(
    () => instantiateWasmInterpreted(wasm4MultiTableBomb, { env: { memory: createInterpretedMemory(1, 1) } }),
    (err) => err instanceof WasmParseError,
  );

  // 2) 256-table x 65,536-element MicroW8 cartridge (~1.3 KiB -> would allocate 64 MiB uncapped)
  const mw8MultiTableBomb = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    tables: tables256x64k,
    memories: [[0x01, 4, 4]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "upd", kind: 0, index: 0 },
    ],
    bodies: [{ code: [] }],
  });
  assert.ok(mw8MultiTableBomb.length < 2048, `expected small cart, got ${mw8MultiTableBomb.length}B`);

  const mw8Val = validateMicrow8Binary(mw8MultiTableBomb);
  assert.equal(mw8Val.ok, false);
  assert.equal(mw8Val.code, "oversized_table");
  const mw8Load = createMicrow8Adapter({ forceInterpreter: true }).load(mw8MultiTableBomb);
  assert.equal(mw8Load.ok, false);
  assert.equal(mw8Load.code, "oversized_table");
  assert.throws(() => parseWasmModule(mw8MultiTableBomb), (err) => err instanceof WasmParseError);
  assert.throws(() => instantiateWasmInterpreted(mw8MultiTableBomb), (err) => err instanceof WasmParseError);

  // 3) 2-table x 40,000-element cumulative overflow (under maxTables=16 and per-table 65536, but 80000 > 65536)
  const twoTables80k = [
    [0x70, 0x00, ...lebU(40_000)],
    [0x70, 0x00, ...lebU(40_000)],
  ];
  const w4TwoTableOverflow = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 1, 1]],
    funcs: [0],
    tables: twoTables80k,
    exports: [{ name: "update", kind: 0, index: 0 }],
    bodies: [{ code: [] }],
  });
  assert.equal(validateWasm4Binary(w4TwoTableOverflow).code, "oversized_table");
  assert.throws(() => parseWasmModule(w4TwoTableOverflow), (err) => err instanceof WasmParseError);

  const mw8TwoTableOverflow = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    tables: twoTables80k,
    memories: [[0x01, 1, 1]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "upd", kind: 0, index: 0 },
    ],
    bodies: [{ code: [] }],
  });
  assert.equal(validateMicrow8Binary(mw8TwoTableOverflow).code, "oversized_table");
  assert.throws(() => parseWasmModule(mw8TwoTableOverflow), (err) => err instanceof WasmParseError);

  // 4) 17-table x 1-element (exceeds DEFAULT_MAX_TABLES = 16)
  const tables17x1 = Array.from({ length: 17 }, () => [0x70, 0x00, 1]);
  const w4SeventeenTables = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 1, 1]],
    funcs: [0],
    tables: tables17x1,
    exports: [{ name: "update", kind: 0, index: 0 }],
    bodies: [{ code: [] }],
  });
  assert.equal(validateWasm4Binary(w4SeventeenTables).code, "oversized_table");
  assert.throws(() => parseWasmModule(w4SeventeenTables), (err) => err instanceof WasmParseError);

  // 5) Forged pre-parsed module with 2x40000 tables must throw WasmLinkError BEFORE allocating any Int32Array
  const forgedMultiTable = {
    __wasmParsedModule: true,
    types: [],
    imports: [],
    funcTypeIndices: [],
    tables: [
      { elemType: 0x70, min: 40_000, max: null },
      { elemType: 0x70, min: 40_000, max: null },
    ],
    memories: [],
    globals: [],
    exports: [],
    startFuncIdx: null,
    elements: [],
    bodies: [],
    dataSegments: [],
  };
  assert.throws(() => instantiateWasmInterpreted(forgedMultiTable, {}), (err) => err instanceof WasmLinkError);

  // 6) Cumulative imported + defined table elements exceeding maxTableElements
  const impPlusDefTable = encodeModule({
    imports: [[...strBytes("env"), ...strBytes("t0"), 0x01, 0x70, 0x00, ...lebU(40_000)]],
    tables: [[0x70, 0x00, ...lebU(40_000)]],
  });
  assert.throws(() => parseWasmModule(impPlusDefTable), (err) => err instanceof WasmParseError);

  const abDelta = process.memoryUsage().arrayBuffers - abBefore;
  assert.ok(abDelta < 4 * 1024 * 1024, `expected near-zero ArrayBuffer growth, got ${abDelta} bytes`);
});

test("18 — Cumulative multi-memory OOM bomb (3x1024 pages in 20-byte module) rejected before allocation", () => {
  assert.equal(DEFAULT_MAX_MEMORIES, 1);

  const abBefore = process.memoryUsage().arrayBuffers;

  // 20-byte WASM module declaring 3 memories of 1024 pages each (would allocate 192 MiB if uncapped)
  const multiMemBomb = encodeModule({
    memories: [
      [0x00, ...lebU(1024)],
      [0x00, ...lebU(1024)],
      [0x00, ...lebU(1024)],
    ],
  });
  assert.ok(multiMemBomb.length <= 24, `expected tiny multi-memory bomb, got ${multiMemBomb.length}B`);

  // Rejected under default maxMemories = 1
  assert.throws(() => parseWasmModule(multiMemBomb), (err) => err instanceof WasmParseError);
  assert.throws(() => instantiateWasmInterpreted(multiMemBomb), (err) => err instanceof WasmParseError);

  // Even when maxMemories is raised to 3, cumulative pages (3072 > 1024) MUST still be rejected!
  assert.throws(
    () => parseWasmModule(multiMemBomb, { maxMemories: 3 }),
    (err) => err instanceof WasmParseError,
  );
  assert.throws(
    () => instantiateWasmInterpreted(multiMemBomb, {}, { maxMemories: 3 }),
    (err) => err instanceof WasmParseError,
  );

  // Forged pre-parsed multi-memory module rejected with WasmLinkError before any ArrayBuffer allocation
  const forgedMultiMem = {
    __wasmParsedModule: true,
    types: [],
    imports: [],
    funcTypeIndices: [],
    tables: [],
    memories: [
      { min: 1024, max: null },
      { min: 1024, max: null },
      { min: 1024, max: null },
    ],
    globals: [],
    exports: [],
    startFuncIdx: null,
    elements: [],
    bodies: [],
    dataSegments: [],
  };
  assert.throws(() => instantiateWasmInterpreted(forgedMultiMem, {}), (err) => err instanceof WasmLinkError);
  assert.throws(
    () => instantiateWasmInterpreted(forgedMultiMem, {}, { maxMemories: 3 }),
    (err) => err instanceof WasmLinkError,
  );

  // memory.grow respects cumulative pages across all memories when maxMemories > 1
  const twoSmallMems = encodeModule({
    types: [{ params: [I32], results: [I32] }],
    funcs: [0],
    memories: [
      [0x01, 1, 4],
      [0x01, 2, 2],
    ],
    exports: [{ name: "grow0", kind: 0, index: 0 }],
    bodies: [{ code: [0x20, 0, 0x40, 0x00] }],
  });
  const { instance } = instantiateWasmInterpreted(twoSmallMems, {}, { maxMemories: 2, maxMemoryPages: 4 });
  assert.equal(instance.exports.grow0(1), 1); // cumulative 3 -> 4 (ok)
  assert.equal(instance.exports.grow0(1), -1); // cumulative 4 -> 5 > maxMemoryPages=4 (rejected!)

  const abDelta = process.memoryUsage().arrayBuffers - abBefore;
  assert.ok(abDelta < 4 * 1024 * 1024, `expected near-zero ArrayBuffer growth, got ${abDelta} bytes`);
});

test("19 — Module-wide cumulative localTypes expansion bomb (20x65536 locals) rejected before allocation & compact Uint8Array storage", () => {
  assert.equal(MAX_TOTAL_LOCALS_PER_MODULE, 262144);

  // 20 functions each declaring 65,536 i32 locals = 1,310,720 total locals in a ~211-byte valid WASM-4 cart
  const nFuncs = 20;
  const localBomb = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 1, 1]],
    funcs: Array.from({ length: nFuncs }, () => 0),
    exports: [{ name: "update", kind: 0, index: 0 }],
    bodies: Array.from({ length: nFuncs }, () => ({ locals: [[65536, I32]], code: [] })),
  });
  assert.ok(localBomb.length < 300, `expected tiny locals bomb, got ${localBomb.length}B`);

  assert.throws(() => parseWasmModule(localBomb), (err) => err instanceof WasmParseError);
  assert.throws(
    () => instantiateWasmInterpreted(localBomb, { env: { memory: createInterpretedMemory(1, 1) } }),
    (err) => err instanceof WasmParseError,
  );
  const w4Load = createWasm4Adapter({ forceInterpreter: true }).load(localBomb);
  assert.equal(w4Load.ok, false);

  // Valid module within budget stores localTypes as compact Uint8Array
  const compactMod = parseWasmModule(
    encodeModule({
      types: [{ params: [], results: [I32] }],
      funcs: [0],
      bodies: [{ locals: [[4, I32], [2, I64]], code: [0x20, 0] }],
    }),
  );
  assert.ok(compactMod.bodies[0].localTypes instanceof Uint8Array);
  assert.equal(compactMod.bodies[0].localTypes.length, 6);
  assert.deepEqual([...compactMod.bodies[0].localTypes], [I32, I32, I32, I32, I64, I64]);

  // Runtime recursive locals call-stack amplification traps cleanly with call_stack_exhausted before OOM
  const recursiveLocals = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    exports: [{ name: "bomb", kind: 0, index: 0 }],
    bodies: [{ locals: [[65536, I32]], code: [0x10, 0] }],
  });
  const recInst = instantiateWasmInterpreted(recursiveLocals).instance;
  assert.throws(
    () => recInst.exports.bomb(),
    (err) => err instanceof WasmTrapError && err.code === "call_stack_exhausted",
  );
});

test("20 — Bulk memory proportional fuel accounting (memory.fill / memory.copy / memory.init) + MicroW8 default fuel & fuel_exhausted preservation", () => {
  // Module with 1 page (65536 bytes), 1 passive data segment (256 bytes), and bulk memory helpers
  const passivePayload = new Array(256).fill(0x5a);
  const bytes = encodeModule({
    types: [
      { params: [I32, I32], results: [] }, // (val, n) -> void
      { params: [I32], results: [] },      // (n) -> void
      { params: [], results: [] },
    ],
    funcs: [0, 1, 1, 2],
    memories: [[0x01, 1, 1]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "do_fill", kind: 0, index: 0 },
      { name: "do_copy", kind: 0, index: 1 },
      { name: "do_init", kind: 0, index: 2 },
      { name: "fill_loop", kind: 0, index: 3 },
    ],
    bodies: [
      // func 0: do_fill(val, n) -> memory.fill(dst=0, val, n)
      { code: [0x41, 0, 0x20, 0, 0x20, 1, 0xfc, 0x0b, 0x00] },
      // func 1: do_copy(n) -> memory.copy(dst=0, src=0, n)
      { code: [0x41, 0, 0x41, 0, 0x20, 0, 0xfc, 0x0a, 0x00, 0x00] },
      // func 2: do_init(n) -> memory.init seg=0 (dst=0, src=0, n)
      { code: [0x41, 0, 0x41, 0, 0x20, 0, 0xfc, 0x08, 0x00, 0x00] },
      // func 3: fill_loop() -> loop { memory.fill(0, 0xAA, 65536); br 0 }
      {
        code: [
          0x03, VOID,
          0x41, 0, 0x41, ...lebS(0xaa), 0x41, ...lebS(65536), 0xfc, 0x0b, 0x00,
          0x0c, 0x00,
          0x0b,
        ],
      },
    ],
    data: [
      // passive data segment 0 (flag 0x01)
      [0x01, ...lebU(passivePayload.length), ...passivePayload],
    ],
  });

  // 1) Proportional fuel check: 65536 bytes costs 1024 bulk fuel (1 per 64 bytes)
  const { instance: instMeter, getFuelUsed } = instantiateWasmInterpreted(bytes, {}, { maxMemoryPages: 1, fuel: 5000 });
  instMeter.exports.do_fill(0x33, 65536);
  const fillFuel = getFuelUsed();
  assert.ok(fillFuel >= 1024, `expected memory.fill(65536) to consume >= 1024 fuel, got ${fillFuel}`);

  instMeter.exports.do_copy(65536);
  const copyFuel = getFuelUsed();
  assert.ok(copyFuel >= 1024, `expected memory.copy(65536) to consume >= 1024 fuel, got ${copyFuel}`);

  instMeter.exports.do_init(256);
  const initFuel = getFuelUsed();
  assert.ok(initFuel >= 4, `expected memory.init(256) to consume >= 4 bulk fuel, got ${initFuel}`);

  // 2) Fuel exhaustion traps BEFORE touching memory
  const { instance: instTight } = instantiateWasmInterpreted(bytes, {}, { maxMemoryPages: 1, fuel: 50 });
  const mem = new Uint8Array(instTight.exports.memory.buffer);
  assert.equal(mem[0], 0);
  assert.throws(
    () => instTight.exports.do_fill(0xff, 65536),
    (err) => err instanceof WasmTrapError && err.code === "fuel_exhausted",
  );
  assert.equal(mem[0], 0, "memory.fill must trap BEFORE mutating memory when fuel is exhausted");
  assert.throws(
    () => instTight.exports.do_copy(65536),
    (err) => err instanceof WasmTrapError && err.code === "fuel_exhausted",
  );

  // 3) memory.fill loop traps quickly under fuel budget
  const t0 = performance.now();
  assert.throws(
    () => instMeter.exports.fill_loop(),
    (err) => err instanceof WasmTrapError && err.code === "fuel_exhausted",
  );
  assert.ok(performance.now() - t0 < 500, "memory.fill loop must trap quickly via fuel_exhausted");

  // 4) MicroW8 adapter defaults to descriptor.limits.maxFuelPerFrame and preserves fuel_exhausted in start() & runFrame()
  const mw8InfUpd = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 4, 4]],
    funcs: [0],
    exports: [{ name: "upd", kind: 0, index: 0 }],
    bodies: [{ code: [0x03, VOID, 0x0c, 0x00, 0x0b] }],
  });
  const mw8Adapter = createMicrow8Adapter({ forceInterpreter: true });
  const mw8Loaded = mw8Adapter.load(mw8InfUpd);
  assert.equal(mw8Loaded.ok, true);
  const mw8Frame = mw8Adapter.runFrame();
  assert.equal(mw8Frame.ok, false);
  assert.equal(mw8Frame.code, "fuel_exhausted", "MicroW8 runFrame() must preserve fuel_exhausted code");

  const mw8InfStart = encodeModule({
    types: [{ params: [], results: [] }],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 4, 4]],
    funcs: [0],
    exports: [{ name: "start", kind: 0, index: 0 }],
    bodies: [{ code: [0x03, VOID, 0x0c, 0x00, 0x0b] }],
  });
  const mw8StartAdapter = createMicrow8Adapter({ forceInterpreter: true });
  const mw8StartLoaded = mw8StartAdapter.load(mw8InfStart);
  assert.equal(mw8StartLoaded.ok, false);
  assert.equal(mw8StartLoaded.code, "fuel_exhausted", "MicroW8 start() must preserve fuel_exhausted code");
});

test("21 — Active data/element segment with i64.const offset throws WasmParseError (not JS TypeError)", () => {
  // Active data segment with i64.const 0 (0x42 0x00 0x0b)
  const i64DataSegMod = encodeModule({
    memories: [[0x01, 1, 1]],
    data: [
      [0x00, 0x42, 0x00, 0x0b, 1, 0x41],
    ],
  });
  assert.throws(
    () => instantiateWasmInterpreted(i64DataSegMod, {}, { maxMemoryPages: 1 }),
    (err) => err instanceof WasmParseError,
  );

  // Active element segment with i64.const 0 (0x42 0x00 0x0b)
  const i64ElemSegMod = encodeModule({
    types: [{ params: [], results: [] }],
    funcs: [0],
    tables: [[0x70, 0x01, 1, 1]],
    elements: [[0x00, 0x42, 0x00, 0x0b, 1, 0]],
    bodies: [{ code: [] }],
  });
  assert.throws(
    () => instantiateWasmInterpreted(i64ElemSegMod, {}, { maxMemoryPages: 1 }),
    (err) => err instanceof WasmParseError,
  );
});

test("22 — Shared per-frame fuel (resetFuelPerCall: false, resetFuel, getFuelRemaining), MicroW8 snd() 736x bypass fix, and memory.grow proportional fuel", () => {
  // 1) Direct test of resetFuelPerCall: false + resetFuel() + getFuelRemaining()
  // spin(n): loops n times (~6 instructions/iter) and returns n
  const spinMod = encodeModule({
    types: [{ params: [I32], results: [I32] }],
    funcs: [0],
    exports: [{ name: "spin", kind: 0, index: 0 }],
    bodies: [
      {
        locals: [[1, I32]], // local 1 = counter
        code: [
          0x20, 0, 0x21, 1, // counter = n
          0x03, VOID,
            0x20, 1, 0x41, 1, 0x6b, 0x22, 1, // counter = counter - 1 (tee)
            0x0d, 0,                         // br_if 0 (while counter != 0)
          0x0b,
          0x20, 0,
        ],
      },
    ],
  });

  const shared = instantiateWasmInterpreted(spinMod, {}, { fuel: 1000, resetFuelPerCall: false });
  assert.equal(shared.getFuelRemaining(), 1000);
  assert.equal(shared.instance.exports.spin(50), 50); // ~300-400 fuel
  const remAfter1 = shared.getFuelRemaining();
  assert.ok(remAfter1 > 0 && remAfter1 < 1000, `expected partial fuel remaining, got ${remAfter1}`);
  assert.equal(shared.instance.exports.spin(50), 50); // cumulative ~600-800 fuel
  const remAfter2 = shared.getFuelRemaining();
  assert.ok(remAfter2 < remAfter1, `expected fuel to decrease across calls (${remAfter2} < ${remAfter1})`);

  // Next call exhausts the remaining shared fuel
  assert.throws(
    () => shared.instance.exports.spin(100),
    (err) => err instanceof WasmTrapError && err.code === "fuel_exhausted",
  );
  assert.ok(shared.getFuelRemaining() <= 0);

  // Subsequent call while fuelRemaining <= 0 traps immediately before executing
  assert.throws(
    () => shared.instance.exports.spin(1),
    (err) => err instanceof WasmTrapError && err.code === "fuel_exhausted",
  );

  // resetFuel() restores default fuelPerCall; resetFuel(amount) sets explicit budget
  shared.resetFuel();
  assert.equal(shared.getFuelRemaining(), 1000);
  assert.equal(shared.instance.exports.spin(10), 10);

  shared.resetFuel(500);
  assert.equal(shared.getFuelRemaining(), 500);
  assert.equal(shared.instance.exports.spin(10), 10);
  assert.ok(shared.getFuelRemaining() < 500);

  // 2) MicroW8 snd(i32) -> f32 736x per-frame fuel budget bypass regression
  // Each snd() call executes 18,000 loop iterations (~90,006 fuel): fits inside 100,000 fuel
  // for 1 call, but 2 calls (~180,000 fuel) MUST trap fuel_exhausted in a single runFrame()!
  const mw8ExpensiveSnd = encodeModule({
    types: [
      { params: [], results: [] },         // 0: upd() -> void
      { params: [I32], results: [F32] },   // 1: snd(i32) -> f32
    ],
    imports: [[...strBytes("env"), ...strBytes("memory"), 0x02, 0x01, 4, 4]],
    funcs: [0, 1],
    exports: [
      { name: "upd", kind: 0, index: 0 },
      { name: "snd", kind: 0, index: 1 },
    ],
    bodies: [
      { code: [] },
      {
        locals: [[1, I32]],
        code: [
          0x41, ...lebS(18000), 0x21, 1, // counter = 18000
          0x03, VOID,
            0x20, 1, 0x41, 1, 0x6b, 0x22, 1,
            0x0d, 0,
          0x0b,
          0x43, ...f32Bytes(0.0),
        ],
      },
    ],
  });

  // Sanity check: 1 direct snd() call fits comfortably inside 100,000 fuel (~90k)
  const singleSndCheck = instantiateWasmInterpreted(
    mw8ExpensiveSnd,
    { env: { memory: createInterpretedMemory(4, 4) } },
    { maxMemoryPages: 4, fuel: 100_000 },
  );
  assert.equal(singleSndCheck.instance.exports.snd(0), 0);
  const oneCallFuel = singleSndCheck.getFuelUsed();
  assert.ok(oneCallFuel > 80_000 && oneCallFuel < 100_000, `expected ~90k fuel per snd() call, got ${oneCallFuel}`);

  // Under MicroW8 adapter with fuel: 100_000, upd() + 735 snd() share ONE 100,000 fuel budget
  const mw8Adapter = createMicrow8AdapterDirect(undefined, { forceInterpreter: true, fuel: 100_000 });
  assert.equal(mw8Adapter.load(mw8ExpensiveSnd).ok, true);
  const t0 = performance.now();
  const frameRes = mw8Adapter.runFrame();
  const elapsedMs = performance.now() - t0;
  assert.equal(frameRes.ok, false);
  assert.equal(frameRes.code, "fuel_exhausted", "MicroW8 runFrame() must trap fuel_exhausted across upd()+snd()");
  assert.ok(elapsedMs < 100, `MicroW8 snd() fuel trap took too long (${elapsedMs.toFixed(1)} ms)`);

  // 3) memory.grow proportional copy fuel accounting (nextPages * 1024) charged BEFORE allocating
  const growMod = encodeModule({
    types: [{ params: [I32], results: [I32] }],
    funcs: [0],
    memories: [[0x01, 1, 4]],
    exports: [
      { name: "memory", kind: 2, index: 0 },
      { name: "grow", kind: 0, index: 0 },
    ],
    bodies: [{ code: [0x20, 0, 0x40, 0x00] }],
  });

  // With plenty of fuel: 1 -> 2 pages charges 2 * 1024 = 2048 fuel
  const growOk = instantiateWasmInterpreted(growMod, {}, { maxMemoryPages: 4, fuel: 10_000 });
  assert.equal(growOk.instance.exports.grow(1), 1);
  assert.ok(growOk.getFuelUsed() >= 2048, `expected >= 2048 fuel for 1->2 page grow, got ${growOk.getFuelUsed()}`);
  assert.equal(growOk.memory.buffer.byteLength, 2 * 65536);

  // With tight fuel (500 < 2048): traps fuel_exhausted BEFORE growing memory
  const growTight = instantiateWasmInterpreted(growMod, {}, { maxMemoryPages: 4, fuel: 500 });
  assert.throws(
    () => growTight.instance.exports.grow(1),
    (err) => err instanceof WasmTrapError && err.code === "fuel_exhausted",
  );
  assert.equal(growTight.memory.buffer.byteLength, 65536, "memory.grow must trap BEFORE allocating/growing");
});




