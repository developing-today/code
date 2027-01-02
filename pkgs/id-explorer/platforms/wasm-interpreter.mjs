// Pure-ESM, zero-dependency, deterministic WebAssembly 1.0 MVP binary parser
// and fuel-bounded stack-machine interpreter.
//
// Designed for Cloudflare workerd and constrained runtimes where dynamic native
// WASM compilation is disallowed, providing bit-identical execution for guest
// WebAssembly cartridges (WASM-4, MicroW8) and general MVP+ modules.
//
// Supports:
// - All Wasm 1.0 MVP sections (Custom, Type, Import, Function, Table, Memory,
//   Global, Export, Start, Element, Code, Data) plus DataCount (12).
// - Full Wasm 1.0 MVP instruction set (control, parametric, variables, memory,
//   i32/i64/f32/f64 numeric, conversions, reinterprets, call, call_indirect).
// - Sign-extension ops (0xC0-0xC4), saturating truncations (0xFC 0x00-0x07),
//   and bulk memory ops (memory.init, data.drop, memory.copy, memory.fill).
// - Deterministic fuel-bounded execution and call-stack depth protection.

const WASM_PAGE_SIZE = 65536;
const MAX_WASM_PAGES = 65536;
const DEFAULT_MAX_MEMORY_PAGES = 1024;
export const DEFAULT_MAX_MEMORIES = 1;
export const DEFAULT_MAX_TABLES = 16;
export const DEFAULT_MAX_TABLE_ELEMENTS = 65536;
export const MAX_TOTAL_LOCALS_PER_MODULE = 262144;
const MAX_PARSE_VEC_LEN = 1_000_000;
const MAX_LOCALS_PER_FUNC = 65536;
const MAX_ACTIVE_CALL_LOCALS = 524288;
const MAX_BR_TABLE_TARGETS = 65536;
const MAX_FUNC_PARAMS = 65536;
const MAX_FUNC_RESULTS = 65536;
const DEFAULT_FUEL = 2_000_000;
const DEFAULT_MAX_CALL_DEPTH = 512;
const EMPTY_U8 = new Uint8Array(0);

const VALTYPE_I32 = 0x7f;
const VALTYPE_I64 = 0x7e;
const VALTYPE_F32 = 0x7d;
const VALTYPE_F64 = 0x7c;
const VALTYPE_FUNCREF = 0x70;
const VALTYPE_EXTERNREF = 0x6f;

const KIND_FUNC = 0x00;
const KIND_TABLE = 0x01;
const KIND_MEMORY = 0x02;
const KIND_GLOBAL = 0x03;

const KIND_NAMES = Object.freeze(["function", "table", "memory", "global"]);

const I32_MIN = -2147483648;
const I32_MAX = 2147483647;
const U32_MAX = 4294967295;
const I64_MIN = -9223372036854775808n;
const I64_MAX = 9223372036854775807n;
const U64_MAX = 18446744073709551615n;
const POW2_63 = 9223372036854775808;
const POW2_64 = 18446744073709551616;

// Shared 8-byte scratch buffer for bit-exact float/int reinterprets and IEEE-754 sign ops.
const SCRATCH_BUF = new ArrayBuffer(8);
const SCRATCH_DV = new DataView(SCRATCH_BUF);

const utf8Decoder = new TextDecoder("utf-8", { fatal: true });

export class WasmParseError extends Error {
  constructor(message) {
    super(message);
    this.name = "WasmParseError";
  }
}

export class WasmLinkError extends Error {
  constructor(message) {
    super(message);
    this.name = "WasmLinkError";
  }
}

export class WasmTrapError extends Error {
  constructor(code, message) {
    super(message || code);
    this.name = "WasmTrapError";
    this.code = code;
  }
}

/**
 * Create a standalone interpreted linear memory object matching the
 * `{ buffer: ArrayBuffer, grow(delta): number }` contract without touching
 * native host WASM APIs.
 */
export function createInterpretedMemory(initialPages = 1, maxPages = null) {
  if (!Number.isInteger(initialPages) || initialPages < 0 || initialPages > MAX_WASM_PAGES) {
    throw new RangeError(`Invalid initialPages: ${initialPages}`);
  }
  const hasMax = maxPages !== null && maxPages !== undefined;
  if (hasMax && (!Number.isInteger(maxPages) || maxPages < initialPages || maxPages > MAX_WASM_PAGES)) {
    throw new RangeError(`Invalid maxPages: ${maxPages} (initial=${initialPages})`);
  }
  const effectiveMax = hasMax ? maxPages : MAX_WASM_PAGES;
  let currentPages = initialPages;
  let buf = new ArrayBuffer(initialPages * WASM_PAGE_SIZE);

  return {
    get buffer() {
      return buf;
    },
    get maxPages() {
      return effectiveMax;
    },
    grow(delta) {
      if (typeof delta !== "number" || !Number.isFinite(delta)) return -1;
      const d = delta >>> 0;
      if (d !== delta) return -1;
      const prev = currentPages;
      const next = prev + d;
      if (next > effectiveMax || next > MAX_WASM_PAGES) {
        return -1;
      }
      if (d === 0) return prev;
      try {
        const nextBuf = new ArrayBuffer(next * WASM_PAGE_SIZE);
        new Uint8Array(nextBuf).set(new Uint8Array(buf));
        buf = nextBuf;
        currentPages = next;
        return prev;
      } catch {
        return -1;
      }
    },
  };
}

class BinaryReader {
  constructor(bytes) {
    this.bytes = bytes;
    this.pos = 0;
    this.end = bytes.length;
    this.dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }

  ensure(n) {
    if (n < 0 || this.pos + n > this.end) {
      throw new WasmParseError("unexpected EOF in WASM binary");
    }
  }

  readBoundedCount(minEntryBytes = 1, maxCount = MAX_PARSE_VEC_LEN, label = "vector") {
    const count = this.readU32();
    const remaining = this.end - this.pos;
    if (count > maxCount) {
      throw new WasmParseError(`${label} count (${count}) exceeds limit (${maxCount})`);
    }
    if (count * minEntryBytes > remaining) {
      throw new WasmParseError(`${label} count (${count}) exceeds remaining bytes (${remaining})`);
    }
    return count;
  }

  readU8() {
    this.ensure(1);
    return this.bytes[this.pos++];
  }

  readU32() {
    let result = 0;
    let shift = 0;
    for (let i = 0; i < 5; i++) {
      this.ensure(1);
      const b = this.bytes[this.pos++];
      if (i === 4 && (b & 0xf0) !== 0) {
        throw new WasmParseError("u32 LEB128 overflow");
      }
      result |= (b & 0x7f) << shift;
      if ((b & 0x80) === 0) return result >>> 0;
      shift += 7;
    }
    throw new WasmParseError("u32 LEB128 too long");
  }

  readI32() {
    let result = 0;
    let shift = 0;
    for (let i = 0; i < 5; i++) {
      this.ensure(1);
      const b = this.bytes[this.pos++];
      result |= (b & 0x7f) << shift;
      shift += 7;
      if ((b & 0x80) === 0) {
        if (i === 4) {
          const sign = b & 0x08;
          const upper = b & 0x70;
          if ((sign === 0 && upper !== 0) || (sign !== 0 && upper !== 0x70)) {
            throw new WasmParseError("i32 LEB128 overflow");
          }
        }
        if (shift < 32 && (b & 0x40) !== 0) {
          result |= ~0 << shift;
        }
        return result | 0;
      }
    }
    throw new WasmParseError("i32 LEB128 too long");
  }

  readI33() {
    let result = 0n;
    let shift = 0n;
    for (let i = 0; i < 5; i++) {
      this.ensure(1);
      const b = this.bytes[this.pos++];
      result |= BigInt(b & 0x7f) << shift;
      shift += 7n;
      if ((b & 0x80) === 0) {
        if (shift < 33n && (b & 0x40) !== 0) {
          result |= -1n << shift;
        }
        if (i === 4) {
          const sign = b & 0x10;
          const upper = b & 0x60;
          if ((sign === 0 && upper !== 0) || (sign !== 0 && upper !== 0x60)) {
            throw new WasmParseError("s33 LEB128 overflow");
          }
          if (sign !== 0) {
            result |= -1n << 33n;
          }
        }
        return Number(result);
      }
    }
    throw new WasmParseError("s33 LEB128 too long");
  }

  readI64() {
    let result = 0n;
    let shift = 0n;
    for (let i = 0; i < 10; i++) {
      this.ensure(1);
      const b = this.bytes[this.pos++];
      result |= BigInt(b & 0x7f) << shift;
      shift += 7n;
      if ((b & 0x80) === 0) {
        if (i === 9) {
          const sign = b & 0x01;
          const upper = b & 0x7e;
          if ((sign === 0 && upper !== 0) || (sign !== 0 && upper !== 0x7e)) {
            throw new WasmParseError("i64 LEB128 overflow");
          }
        }
        if (shift < 64n && (b & 0x40) !== 0) {
          result |= -1n << shift;
        }
        return BigInt.asIntN(64, result);
      }
    }
    throw new WasmParseError("i64 LEB128 too long");
  }

  readF32() {
    this.ensure(4);
    const v = this.dv.getFloat32(this.pos, true);
    this.pos += 4;
    return v;
  }

  readF64() {
    this.ensure(8);
    const v = this.dv.getFloat64(this.pos, true);
    this.pos += 8;
    return v;
  }

  readBytes(len) {
    this.ensure(len);
    const slice = this.bytes.subarray(this.pos, this.pos + len);
    this.pos += len;
    return slice;
  }

  readName() {
    const len = this.readU32();
    const slice = this.readBytes(len);
    try {
      return utf8Decoder.decode(slice);
    } catch {
      throw new WasmParseError("invalid UTF-8 in WASM name");
    }
  }

  readValType() {
    const t = this.readU8();
    if (
      t !== VALTYPE_I32 &&
      t !== VALTYPE_I64 &&
      t !== VALTYPE_F32 &&
      t !== VALTYPE_F64 &&
      t !== VALTYPE_FUNCREF &&
      t !== VALTYPE_EXTERNREF
    ) {
      throw new WasmParseError(`invalid value type 0x${t.toString(16)}`);
    }
    return t;
  }

  readLimits() {
    const flags = this.readU8();
    if (flags !== 0x00 && flags !== 0x01) {
      throw new WasmParseError(`unsupported limits flags 0x${flags.toString(16)}`);
    }
    const min = this.readU32();
    const max = flags === 0x01 ? this.readU32() : null;
    if (max !== null && max < min) {
      throw new WasmParseError(`limits max (${max}) < min (${min})`);
    }
    return { min, max };
  }
}

function readConstExpr(reader) {
  const ops = [];
  while (true) {
    const op = reader.readU8();
    if (op === 0x0b) break;
    if (op === 0x41) {
      ops.push({ op, v: reader.readI32() });
    } else if (op === 0x42) {
      ops.push({ op, v: reader.readI64() });
    } else if (op === 0x43) {
      ops.push({ op, v: reader.readF32() });
    } else if (op === 0x44) {
      ops.push({ op, v: reader.readF64() });
    } else if (op === 0x23) {
      ops.push({ op, idx: reader.readU32() });
    } else if (op === 0xd0) {
      ops.push({ op, t: reader.readU8() });
    } else if (op === 0xd2) {
      ops.push({ op, idx: reader.readU32() });
    } else {
      throw new WasmParseError(`unsupported constant expression opcode 0x${op.toString(16)}`);
    }
  }
  return ops;
}

function resolveBlockArity(blockType, types) {
  if (blockType === -64) {
    // 0x40 empty block type
    return { params: 0, results: 0 };
  }
  if (
    blockType === -1 || // 0x7f i32
    blockType === -2 || // 0x7e i64
    blockType === -3 || // 0x7d f32
    blockType === -4 || // 0x7c f64
    blockType === -16 || // 0x70 funcref
    blockType === -17 // 0x6f externref
  ) {
    return { params: 0, results: 1 };
  }
  if (blockType >= 0 && blockType < types.length) {
    const sig = types[blockType];
    return { params: sig.params.length, results: sig.results.length };
  }
  throw new WasmParseError(`invalid block type ${blockType}`);
}

function decodeBody(bytes, startPos, endPos, types, paramCount = 0, budget = null) {
  const reader = new BinaryReader(bytes);
  reader.pos = startPos;
  reader.end = endPos;

  const maxTotalLocals = budget ? budget.maxTotalLocals : MAX_TOTAL_LOCALS_PER_MODULE;
  const localDeclCount = reader.readBoundedCount(2, MAX_LOCALS_PER_FUNC, "local declarations");
  let funcLocalCount = 0;
  let localTypes;
  if (localDeclCount === 0) {
    localTypes = EMPTY_U8;
  } else {
    const groupCounts = new Uint32Array(localDeclCount);
    const groupTypes = new Uint8Array(localDeclCount);
    for (let i = 0; i < localDeclCount; i++) {
      const count = reader.readU32();
      const valType = reader.readValType();
      if (count > MAX_LOCALS_PER_FUNC || paramCount + funcLocalCount + count > MAX_LOCALS_PER_FUNC) {
        throw new WasmParseError(`too many locals in function (limit ${MAX_LOCALS_PER_FUNC})`);
      }
      const nextModuleLocals = (budget ? budget.totalLocals : funcLocalCount) + count;
      if (count > maxTotalLocals || nextModuleLocals > maxTotalLocals) {
        throw new WasmParseError(
          `too many locals in module (${nextModuleLocals} exceeds limit ${maxTotalLocals})`,
        );
      }
      funcLocalCount += count;
      if (budget) {
        budget.totalLocals += count;
      }
      groupCounts[i] = count;
      groupTypes[i] = valType;
    }
    localTypes = new Uint8Array(funcLocalCount);
    let localOffset = 0;
    for (let i = 0; i < localDeclCount; i++) {
      const count = groupCounts[i];
      if (count > 0) {
        localTypes.fill(groupTypes[i], localOffset, localOffset + count);
        localOffset += count;
      }
    }
  }

  const code = [];
  const ctrlStack = [{ kind: "func", pc: -1 }];

  while (reader.pos < endPos) {
    const op = reader.readU8();
    const pc = code.length;

    switch (op) {
      case 0x00: // unreachable
      case 0x01: // nop
      case 0x0f: // return
      case 0x1a: // drop
      case 0x1b: // select
        code.push({ op });
        break;

      case 0x1c: {
        // typed select t*
        const n = reader.readBoundedCount(1, MAX_PARSE_VEC_LEN, "typed select");
        for (let i = 0; i < n; i++) reader.readValType();
        code.push({ op: 0x1b });
        break;
      }

      case 0x02: // block
      case 0x03: // loop
      case 0x04: {
        // if
        const bt = reader.readI33();
        const arity = resolveBlockArity(bt, types);
        const inst = {
          op,
          params: arity.params,
          results: arity.results,
          elsePc: -1,
          endPc: -1,
        };
        code.push(inst);
        ctrlStack.push({
          kind: op === 0x02 ? "block" : op === 0x03 ? "loop" : "if",
          pc,
        });
        break;
      }

      case 0x05: {
        // else
        const top = ctrlStack[ctrlStack.length - 1];
        if (!top || top.kind !== "if" || code[top.pc].elsePc !== -1) {
          throw new WasmParseError("unexpected else instruction");
        }
        code[top.pc].elsePc = pc;
        code.push({ op });
        break;
      }

      case 0x0b: {
        // end
        if (ctrlStack.length === 0) {
          throw new WasmParseError("unexpected end instruction");
        }
        const top = ctrlStack.pop();
        code.push({ op });
        if (top.pc >= 0) {
          code[top.pc].endPc = pc + 1;
        }
        if (ctrlStack.length === 0) {
          if (reader.pos !== endPos) {
            throw new WasmParseError("trailing bytes after function body end");
          }
          return { localTypes, code };
        }
        break;
      }

      case 0x0c: // br
      case 0x0d: {
        // br_if
        const depth = reader.readU32();
        if (depth >= ctrlStack.length) {
          throw new WasmParseError(`branch depth ${depth} out of bounds (nesting ${ctrlStack.length})`);
        }
        code.push({ op, a: depth });
        break;
      }

      case 0x10: // call
      case 0x20: // local.get
      case 0x21: // local.set
      case 0x22: // local.tee
      case 0x23: // global.get
      case 0x24: // global.set
        code.push({ op, a: reader.readU32() });
        break;

      case 0x0e: {
        // br_table: count targets (>= 1 byte each) + 1 default target (>= 1 byte)
        const count = reader.readBoundedCount(1, MAX_BR_TABLE_TARGETS, "br_table");
        if (count + 1 > reader.end - reader.pos) {
          throw new WasmParseError(
            `br_table count (${count}) exceeds remaining bytes (${reader.end - reader.pos})`,
          );
        }
        const targets = new Uint32Array(count);
        for (let i = 0; i < count; i++) {
          const depth = reader.readU32();
          if (depth >= ctrlStack.length) {
            throw new WasmParseError(`br_table target depth ${depth} out of bounds (nesting ${ctrlStack.length})`);
          }
          targets[i] = depth;
        }
        const def = reader.readU32();
        if (def >= ctrlStack.length) {
          throw new WasmParseError(`br_table default depth ${def} out of bounds (nesting ${ctrlStack.length})`);
        }
        code.push({ op, targets, def });
        break;
      }

      case 0x11: {
        // call_indirect
        const typeIdx = reader.readU32();
        const tableIdx = reader.readU32();
        code.push({ op, a: typeIdx, b: tableIdx });
        break;
      }

      // Memory loads & stores (0x28..0x3e)
      case 0x28: case 0x29: case 0x2a: case 0x2b:
      case 0x2c: case 0x2d: case 0x2e: case 0x2f:
      case 0x30: case 0x31: case 0x32: case 0x33:
      case 0x34: case 0x35: case 0x36: case 0x37:
      case 0x38: case 0x39: case 0x3a: case 0x3b:
      case 0x3c: case 0x3d: case 0x3e: {
        const align = reader.readU32();
        const offset = reader.readU32();
        code.push({ op, align, offset });
        break;
      }

      case 0x3f: // memory.size
      case 0x40: {
        // memory.grow
        const memIdx = reader.readU8();
        if (memIdx !== 0) {
          throw new WasmParseError(`unsupported memory index ${memIdx}`);
        }
        code.push({ op, a: memIdx });
        break;
      }

      case 0x41: // i32.const
        code.push({ op, v: reader.readI32() });
        break;
      case 0x42: // i64.const
        code.push({ op, v: reader.readI64() });
        break;
      case 0x43: // f32.const
        code.push({ op, v: reader.readF32() });
        break;
      case 0x44: // f64.const
        code.push({ op, v: reader.readF64() });
        break;

      case 0xfc: {
        const sub = reader.readU32();
        if (sub <= 0x07) {
          // Saturating truncations
          code.push({ op: 0xfc, sub });
        } else if (sub === 0x08) {
          // memory.init dataidx memidx
          const dataIdx = reader.readU32();
          const memIdx = reader.readU8();
          if (memIdx !== 0) throw new WasmParseError(`unsupported memory.init memIdx ${memIdx}`);
          code.push({ op: 0xfc, sub, a: dataIdx, b: memIdx });
        } else if (sub === 0x09) {
          // data.drop dataidx
          const dataIdx = reader.readU32();
          code.push({ op: 0xfc, sub, a: dataIdx });
        } else if (sub === 0x0a) {
          // memory.copy dstMemIdx srcMemIdx
          const dstMem = reader.readU8();
          const srcMem = reader.readU8();
          if (dstMem !== 0 || srcMem !== 0) {
            throw new WasmParseError(`unsupported memory.copy memIdx (${dstMem}, ${srcMem})`);
          }
          code.push({ op: 0xfc, sub });
        } else if (sub === 0x0b) {
          // memory.fill memidx
          const memIdx = reader.readU8();
          if (memIdx !== 0) throw new WasmParseError(`unsupported memory.fill memIdx ${memIdx}`);
          code.push({ op: 0xfc, sub });
        } else {
          throw new WasmParseError(`unsupported 0xFC sub-opcode ${sub}`);
        }
        break;
      }

      default:
        if (op >= 0x45 && op <= 0xc4) {
          code.push({ op });
        } else {
          throw new WasmParseError(`unsupported WASM opcode 0x${op.toString(16)}`);
        }
        break;
    }
  }

  throw new WasmParseError("function body missing terminating end opcode");
}

/**
 * Parse a WebAssembly 1.0 binary into a validated module structure without
 * invoking any native WebAssembly APIs.
 */
export function parseWasmModule(input, options = {}) {
  let bytes;
  if (input instanceof Uint8Array) {
    bytes = input;
  } else if (input instanceof ArrayBuffer) {
    bytes = new Uint8Array(input);
  } else if (ArrayBuffer.isView(input)) {
    bytes = new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  } else {
    throw new WasmParseError("WASM input must be a Uint8Array or ArrayBuffer");
  }

  const maxTableElements =
    Number.isInteger(options?.maxTableElements) && options.maxTableElements >= 0
      ? options.maxTableElements
      : DEFAULT_MAX_TABLE_ELEMENTS;
  const maxTables =
    Number.isInteger(options?.maxTables) && options.maxTables >= 0
      ? options.maxTables
      : DEFAULT_MAX_TABLES;
  const maxMemories =
    Number.isInteger(options?.maxMemories) && options.maxMemories >= 0
      ? options.maxMemories
      : DEFAULT_MAX_MEMORIES;
  const maxMemoryPages =
    Number.isInteger(options?.maxMemoryPages) && options.maxMemoryPages >= 0
      ? Math.min(options.maxMemoryPages, MAX_WASM_PAGES)
      : DEFAULT_MAX_MEMORY_PAGES;
  const maxTotalLocals =
    Number.isInteger(options?.maxTotalLocals) && options.maxTotalLocals >= 0
      ? options.maxTotalLocals
      : MAX_TOTAL_LOCALS_PER_MODULE;

  if (bytes.length < 8) {
    throw new WasmParseError("WASM binary shorter than 8-byte header");
  }
  if (bytes[0] !== 0x00 || bytes[1] !== 0x61 || bytes[2] !== 0x73 || bytes[3] !== 0x6d) {
    throw new WasmParseError("invalid WASM magic header");
  }
  if (bytes[4] !== 0x01 || bytes[5] !== 0x00 || bytes[6] !== 0x00 || bytes[7] !== 0x00) {
    throw new WasmParseError("unsupported WASM binary version");
  }

  const reader = new BinaryReader(bytes);
  reader.pos = 8;

  const types = [];
  const imports = [];
  const funcTypeIndices = [];
  const tables = [];
  const memories = [];
  const globals = [];
  const exports = [];
  let startFuncIdx = null;
  const elements = [];
  const bodies = [];
  const dataSegments = [];
  let dataCount = null;

  let cumulativeTables = 0;
  let cumulativeTableElements = 0;
  let cumulativeMemories = 0;
  let cumulativeMemoryPages = 0;
  const localsBudget = { totalLocals: 0, maxTotalLocals };

  // Section order ranks: DataCount (12) is ordered between Element (9) and Code (10).
  const sectionOrder = (id) => {
    if (id === 12) return 9.5;
    return id;
  };
  let lastOrder = 0;

  while (reader.pos < bytes.length) {
    const secId = reader.readU8();
    if (secId > 12) {
      throw new WasmParseError(`unknown WASM section id ${secId}`);
    }
    const secSize = reader.readU32();
    const secStart = reader.pos;
    const secEnd = secStart + secSize;
    if (secEnd > bytes.length) {
      throw new WasmParseError(`WASM section ${secId} exceeds EOF`);
    }

    if (secId !== 0) {
      const ord = sectionOrder(secId);
      if (ord <= lastOrder) {
        throw new WasmParseError(`out-of-order or duplicate WASM section ${secId}`);
      }
      lastOrder = ord;
    }

    const prevEnd = reader.end;
    reader.end = secEnd;

    switch (secId) {
      case 0: // Custom
        reader.pos = secEnd;
        break;

      case 1: {
        // Type
        const count = reader.readBoundedCount(3, MAX_PARSE_VEC_LEN, "type section");
        for (let i = 0; i < count; i++) {
          const form = reader.readU8();
          if (form !== 0x60) {
            throw new WasmParseError(`invalid function type form 0x${form.toString(16)}`);
          }
          const pCount = reader.readBoundedCount(1, MAX_FUNC_PARAMS, "type params");
          if (pCount + 1 > reader.end - reader.pos) {
            throw new WasmParseError(`type params count (${pCount}) exceeds remaining section bytes`);
          }
          const params = new Uint8Array(pCount);
          for (let p = 0; p < pCount; p++) params[p] = reader.readValType();
          const rCount = reader.readBoundedCount(1, MAX_FUNC_RESULTS, "type results");
          const results = new Uint8Array(rCount);
          for (let r = 0; r < rCount; r++) results[r] = reader.readValType();
          types.push({ params, results });
        }
        break;
      }

      case 2: {
        // Import
        const count = reader.readBoundedCount(4, MAX_PARSE_VEC_LEN, "import section");
        for (let i = 0; i < count; i++) {
          const moduleName = reader.readName();
          const fieldName = reader.readName();
          const kindByte = reader.readU8();
          if (kindByte === KIND_FUNC) {
            const typeIdx = reader.readU32();
            if (typeIdx >= types.length) {
              throw new WasmParseError(`import function type index ${typeIdx} out of bounds`);
            }
            imports.push({ module: moduleName, name: fieldName, kind: "function", kindByte, typeIdx });
          } else if (kindByte === KIND_TABLE) {
            const elemType = reader.readU8();
            if (elemType !== VALTYPE_FUNCREF) {
              throw new WasmParseError(`unsupported table elemType 0x${elemType.toString(16)}`);
            }
            const limits = reader.readLimits();
            if (cumulativeTables + 1 > maxTables) {
              throw new WasmParseError(`total tables (${cumulativeTables + 1}) exceeds maxTables (${maxTables})`);
            }
            if (limits.min > maxTableElements || cumulativeTableElements + limits.min > maxTableElements) {
              throw new WasmParseError(
                `cumulative table min elements (${cumulativeTableElements + limits.min}) exceeds maxTableElements (${maxTableElements})`,
              );
            }
            cumulativeTables += 1;
            cumulativeTableElements += limits.min;
            imports.push({ module: moduleName, name: fieldName, kind: "table", kindByte, elemType, limits });
          } else if (kindByte === KIND_MEMORY) {
            const limits = reader.readLimits();
            if (limits.min > MAX_WASM_PAGES || (limits.max !== null && limits.max > MAX_WASM_PAGES)) {
              throw new WasmParseError(`imported memory limits exceed ${MAX_WASM_PAGES} pages`);
            }
            if (cumulativeMemories + 1 > maxMemories) {
              throw new WasmParseError(
                `total memories (${cumulativeMemories + 1}) exceeds maxMemories (${maxMemories})`,
              );
            }
            if (limits.min > maxMemoryPages || cumulativeMemoryPages + limits.min > maxMemoryPages) {
              throw new WasmParseError(
                `cumulative memory min pages (${cumulativeMemoryPages + limits.min}) exceeds maxMemoryPages (${maxMemoryPages})`,
              );
            }
            cumulativeMemories += 1;
            cumulativeMemoryPages += limits.min;
            imports.push({ module: moduleName, name: fieldName, kind: "memory", kindByte, limits });
          } else if (kindByte === KIND_GLOBAL) {
            const valType = reader.readValType();
            const mut = reader.readU8();
            if (mut !== 0 && mut !== 1) {
              throw new WasmParseError(`invalid global mutability ${mut}`);
            }
            imports.push({
              module: moduleName,
              name: fieldName,
              kind: "global",
              kindByte,
              valType,
              mutable: mut === 1,
            });
          } else {
            throw new WasmParseError(`invalid import kind ${kindByte}`);
          }
        }
        break;
      }

      case 3: {
        // Function
        const count = reader.readBoundedCount(1, MAX_PARSE_VEC_LEN, "function section");
        for (let i = 0; i < count; i++) {
          const typeIdx = reader.readU32();
          if (typeIdx >= types.length) {
            throw new WasmParseError(`function type index ${typeIdx} out of bounds`);
          }
          funcTypeIndices.push(typeIdx);
        }
        break;
      }

      case 4: {
        // Table
        const count = reader.readBoundedCount(3, MAX_PARSE_VEC_LEN, "table section");
        if (cumulativeTables + count > maxTables) {
          throw new WasmParseError(`total tables (${cumulativeTables + count}) exceeds maxTables (${maxTables})`);
        }
        for (let i = 0; i < count; i++) {
          const elemType = reader.readU8();
          if (elemType !== VALTYPE_FUNCREF) {
            throw new WasmParseError(`unsupported table elemType 0x${elemType.toString(16)}`);
          }
          const limits = reader.readLimits();
          if (limits.min > maxTableElements || cumulativeTableElements + limits.min > maxTableElements) {
            throw new WasmParseError(
              `cumulative table min elements (${cumulativeTableElements + limits.min}) exceeds maxTableElements (${maxTableElements})`,
            );
          }
          cumulativeTables += 1;
          cumulativeTableElements += limits.min;
          tables.push({ elemType, min: limits.min, max: limits.max });
        }
        break;
      }

      case 5: {
        // Memory
        const count = reader.readBoundedCount(2, MAX_PARSE_VEC_LEN, "memory section");
        if (cumulativeMemories + count > maxMemories) {
          throw new WasmParseError(
            `total memories (${cumulativeMemories + count}) exceeds maxMemories (${maxMemories})`,
          );
        }
        for (let i = 0; i < count; i++) {
          const limits = reader.readLimits();
          if (limits.min > MAX_WASM_PAGES || (limits.max !== null && limits.max > MAX_WASM_PAGES)) {
            throw new WasmParseError(`memory limits exceed ${MAX_WASM_PAGES} pages`);
          }
          if (limits.min > maxMemoryPages || cumulativeMemoryPages + limits.min > maxMemoryPages) {
            throw new WasmParseError(
              `cumulative memory min pages (${cumulativeMemoryPages + limits.min}) exceeds maxMemoryPages (${maxMemoryPages})`,
            );
          }
          cumulativeMemories += 1;
          cumulativeMemoryPages += limits.min;
          memories.push({ min: limits.min, max: limits.max });
        }
        break;
      }

      case 6: {
        // Global
        const count = reader.readBoundedCount(3, MAX_PARSE_VEC_LEN, "global section");
        for (let i = 0; i < count; i++) {
          const valType = reader.readValType();
          const mut = reader.readU8();
          if (mut !== 0 && mut !== 1) {
            throw new WasmParseError(`invalid global mutability ${mut}`);
          }
          const initExpr = readConstExpr(reader);
          globals.push({ valType, mutable: mut === 1, initExpr });
        }
        break;
      }

      case 7: {
        // Export
        const count = reader.readBoundedCount(3, MAX_PARSE_VEC_LEN, "export section");
        const seenNames = new Set();
        for (let i = 0; i < count; i++) {
          const name = reader.readName();
          if (seenNames.has(name)) {
            throw new WasmParseError(`duplicate export name '${name}'`);
          }
          seenNames.add(name);
          const kindByte = reader.readU8();
          if (kindByte > 3) {
            throw new WasmParseError(`invalid export kind ${kindByte}`);
          }
          const index = reader.readU32();
          exports.push({ name, kind: KIND_NAMES[kindByte], kindByte, index });
        }
        break;
      }

      case 8: {
        // Start
        startFuncIdx = reader.readU32();
        break;
      }

      case 9: {
        // Element
        const count = reader.readBoundedCount(2, MAX_PARSE_VEC_LEN, "element section");
        for (let i = 0; i < count; i++) {
          const flags = reader.readU32();
          if (flags === 0) {
            const offsetExpr = readConstExpr(reader);
            const n = reader.readBoundedCount(1, MAX_PARSE_VEC_LEN, "element segment");
            const funcIndices = new Uint32Array(n);
            for (let j = 0; j < n; j++) funcIndices[j] = reader.readU32();
            elements.push({ mode: "active", tableIdx: 0, offsetExpr, funcIndices });
          } else if (flags === 2) {
            const tableIdx = reader.readU32();
            const offsetExpr = readConstExpr(reader);
            const elemKind = reader.readU8();
            if (elemKind !== 0x00) {
              throw new WasmParseError(`unsupported element kind 0x${elemKind.toString(16)}`);
            }
            const n = reader.readBoundedCount(1, MAX_PARSE_VEC_LEN, "element segment");
            const funcIndices = new Uint32Array(n);
            for (let j = 0; j < n; j++) funcIndices[j] = reader.readU32();
            elements.push({ mode: "active", tableIdx, offsetExpr, funcIndices });
          } else if (flags === 1 || flags === 3) {
            // Passive or declarative funcidx segment
            const elemKind = reader.readU8();
            if (elemKind !== 0x00) {
              throw new WasmParseError(`unsupported element kind 0x${elemKind.toString(16)}`);
            }
            const n = reader.readBoundedCount(1, MAX_PARSE_VEC_LEN, "element segment");
            const funcIndices = new Uint32Array(n);
            for (let j = 0; j < n; j++) funcIndices[j] = reader.readU32();
            elements.push({ mode: flags === 1 ? "passive" : "declarative", tableIdx: 0, offsetExpr: null, funcIndices });
          } else {
            throw new WasmParseError(`unsupported element segment flags ${flags}`);
          }
        }
        break;
      }

      case 12: {
        // DataCount
        dataCount = reader.readU32();
        break;
      }

      case 10: {
        // Code
        const count = reader.readBoundedCount(2, MAX_PARSE_VEC_LEN, "code section");
        if (count !== funcTypeIndices.length) {
          throw new WasmParseError(`code section count (${count}) != function section count (${funcTypeIndices.length})`);
        }
        for (let i = 0; i < count; i++) {
          const bodySize = reader.readU32();
          const bodyStart = reader.pos;
          const bodyEnd = bodyStart + bodySize;
          if (bodyEnd > secEnd) {
            throw new WasmParseError("function body exceeds code section bounds");
          }
          const paramCount = types[funcTypeIndices[i]].params.length;
          bodies.push(decodeBody(bytes, bodyStart, bodyEnd, types, paramCount, localsBudget));
          reader.pos = bodyEnd;
        }
        break;
      }

      case 11: {
        // Data
        const count = reader.readBoundedCount(2, MAX_PARSE_VEC_LEN, "data section");
        if (dataCount !== null && count !== dataCount) {
          throw new WasmParseError(`data section count (${count}) != data count section (${dataCount})`);
        }
        for (let i = 0; i < count; i++) {
          const flags = reader.readU32();
          if (flags === 0) {
            const offsetExpr = readConstExpr(reader);
            const len = reader.readU32();
            const init = new Uint8Array(reader.readBytes(len));
            dataSegments.push({ mode: "active", memIdx: 0, offsetExpr, bytes: init });
          } else if (flags === 1) {
            const len = reader.readU32();
            const init = new Uint8Array(reader.readBytes(len));
            dataSegments.push({ mode: "passive", memIdx: 0, offsetExpr: null, bytes: init });
          } else if (flags === 2) {
            const memIdx = reader.readU32();
            const offsetExpr = readConstExpr(reader);
            const len = reader.readU32();
            const init = new Uint8Array(reader.readBytes(len));
            dataSegments.push({ mode: "active", memIdx, offsetExpr, bytes: init });
          } else {
            throw new WasmParseError(`unsupported data segment flags ${flags}`);
          }
        }
        break;
      }
    }

    if (reader.pos !== secEnd) {
      throw new WasmParseError(`section ${secId} trailing or unconsumed bytes`);
    }
    reader.end = prevEnd;
  }

  if (bodies.length !== funcTypeIndices.length) {
    throw new WasmParseError("function and code section counts mismatch");
  }

  if (dataCount !== null && dataCount !== dataSegments.length) {
    throw new WasmParseError(
      `data count section (${dataCount}) != data section count (${dataSegments.length})`,
    );
  }

  // Validate index spaces, immutability, exports, start, elements, data, and instructions.
  const importedFuncTypes = [];
  let importedTableCount = 0;
  let importedMemoryCount = 0;
  const allGlobals = [];
  for (const imp of imports) {
    if (imp.kind === "function") importedFuncTypes.push(imp.typeIdx);
    else if (imp.kind === "table") importedTableCount++;
    else if (imp.kind === "memory") importedMemoryCount++;
    else if (imp.kind === "global") allGlobals.push({ valType: imp.valType, mutable: imp.mutable });
  }
  const importedGlobalCount = allGlobals.length;
  const totalFuncs = importedFuncTypes.length + funcTypeIndices.length;
  const totalTables = importedTableCount + tables.length;
  const totalMemories = importedMemoryCount + memories.length;

  for (let i = 0; i < globals.length; i++) {
    const g = globals[i];
    for (const ins of g.initExpr) {
      if (ins.op === 0x23) {
        if (ins.idx >= importedGlobalCount + i) {
          throw new WasmParseError(`global init global.get index ${ins.idx} out of bounds`);
        }
        if (allGlobals[ins.idx].mutable) {
          throw new WasmParseError(`global init cannot reference mutable global ${ins.idx}`);
        }
      } else if (ins.op === 0xd2 && ins.idx >= totalFuncs) {
        throw new WasmParseError(`global init ref.func index ${ins.idx} out of bounds`);
      }
    }
    allGlobals.push({ valType: g.valType, mutable: g.mutable });
  }
  const totalGlobals = allGlobals.length;

  for (const exp of exports) {
    if (exp.kind === "function" && exp.index >= totalFuncs) {
      throw new WasmParseError(`export function index ${exp.index} out of bounds`);
    } else if (exp.kind === "table" && exp.index >= totalTables) {
      throw new WasmParseError(`export table index ${exp.index} out of bounds`);
    } else if (exp.kind === "memory" && exp.index >= totalMemories) {
      throw new WasmParseError(`export memory index ${exp.index} out of bounds`);
    } else if (exp.kind === "global" && exp.index >= totalGlobals) {
      throw new WasmParseError(`export global index ${exp.index} out of bounds`);
    }
  }

  if (startFuncIdx !== null) {
    if (startFuncIdx >= totalFuncs) {
      throw new WasmParseError(`start function index ${startFuncIdx} out of bounds`);
    }
    const startTypeIdx =
      startFuncIdx < importedFuncTypes.length
        ? importedFuncTypes[startFuncIdx]
        : funcTypeIndices[startFuncIdx - importedFuncTypes.length];
    const startSig = types[startTypeIdx];
    if (startSig.params.length !== 0 || startSig.results.length !== 0) {
      throw new WasmParseError("start function must have signature () -> ()");
    }
  }

  for (const el of elements) {
    if (el.mode === "active") {
      if (el.tableIdx >= totalTables) {
        throw new WasmParseError(`element segment table index ${el.tableIdx} out of bounds`);
      }
      for (const ins of el.offsetExpr) {
        if (ins.op === 0x23) {
          if (ins.idx >= totalGlobals) {
            throw new WasmParseError(`element offset global.get index ${ins.idx} out of bounds`);
          }
          if (allGlobals[ins.idx].mutable) {
            throw new WasmParseError(`element offset cannot reference mutable global ${ins.idx}`);
          }
        }
      }
    }
    for (let j = 0; j < el.funcIndices.length; j++) {
      if (el.funcIndices[j] >= totalFuncs) {
        throw new WasmParseError(`element segment function index ${el.funcIndices[j]} out of bounds`);
      }
    }
  }

  for (const seg of dataSegments) {
    if (seg.mode === "active") {
      if (seg.memIdx >= totalMemories) {
        throw new WasmParseError(`data segment memory index ${seg.memIdx} out of bounds`);
      }
      for (const ins of seg.offsetExpr) {
        if (ins.op === 0x23) {
          if (ins.idx >= totalGlobals) {
            throw new WasmParseError(`data offset global.get index ${ins.idx} out of bounds`);
          }
          if (allGlobals[ins.idx].mutable) {
            throw new WasmParseError(`data offset cannot reference mutable global ${ins.idx}`);
          }
        }
      }
    }
  }

  for (let i = 0; i < bodies.length; i++) {
    const sig = types[funcTypeIndices[i]];
    const totalLocals = sig.params.length + bodies[i].localTypes.length;
    const code = bodies[i].code;
    for (let pc = 0; pc < code.length; pc++) {
      const inst = code[pc];
      const op = inst.op;
      if (op === 0x10) {
        if (inst.a >= totalFuncs) {
          throw new WasmParseError(`call function index ${inst.a} out of bounds`);
        }
      } else if (op === 0x11) {
        if (inst.a >= types.length) {
          throw new WasmParseError(`call_indirect type index ${inst.a} out of bounds`);
        }
        if (inst.b >= totalTables) {
          throw new WasmParseError(`call_indirect table index ${inst.b} out of bounds`);
        }
      } else if (op === 0x20 || op === 0x21 || op === 0x22) {
        if (inst.a >= totalLocals) {
          throw new WasmParseError(`local index ${inst.a} out of bounds (total locals: ${totalLocals})`);
        }
      } else if (op === 0x23) {
        if (inst.a >= totalGlobals) {
          throw new WasmParseError(`global.get index ${inst.a} out of bounds`);
        }
      } else if (op === 0x24) {
        if (inst.a >= totalGlobals) {
          throw new WasmParseError(`global.set index ${inst.a} out of bounds`);
        }
        if (!allGlobals[inst.a].mutable) {
          throw new WasmParseError(`cannot mutate immutable global ${inst.a}`);
        }
      } else if (op >= 0x28 && op <= 0x40) {
        if (totalMemories === 0) {
          throw new WasmParseError(`memory instruction 0x${op.toString(16)} requires a linear memory`);
        }
      } else if (op === 0xfc) {
        if (inst.sub === 0x08 || inst.sub === 0x09) {
          if (inst.sub === 0x08 && totalMemories === 0) {
            throw new WasmParseError("memory.init requires a linear memory");
          }
          if (inst.a >= dataSegments.length) {
            throw new WasmParseError(`data segment index ${inst.a} out of bounds`);
          }
        } else if (inst.sub === 0x0a || inst.sub === 0x0b) {
          if (totalMemories === 0) {
            throw new WasmParseError("bulk memory instruction requires a linear memory");
          }
        }
      }
    }
  }

  return {
    __wasmParsedModule: true,
    types,
    imports,
    funcTypeIndices,
    tables,
    memories,
    globals,
    exports,
    startFuncIdx,
    elements,
    bodies,
    dataSegments,
  };
}

// ============================================================================
// Numeric helpers (bit-exact IEEE-754 & Wasm 1.0 semantics)
// ============================================================================

function popcnt32(x) {
  let v = x >>> 0;
  v = v - ((v >>> 1) & 0x55555555);
  v = (v & 0x33333333) + ((v >>> 2) & 0x33333333);
  return (Math.imul((v + (v >>> 4)) & 0x0f0f0f0f, 0x01010101) >>> 24) | 0;
}

function clz64(v) {
  const hi = Number(BigInt.asUintN(32, v >> 32n));
  if (hi !== 0) return BigInt(Math.clz32(hi));
  const lo = Number(BigInt.asUintN(32, v));
  return BigInt(32 + Math.clz32(lo));
}

function ctz64(v) {
  const lo = Number(BigInt.asUintN(32, v));
  if (lo !== 0) return BigInt(31 - Math.clz32(lo & -lo));
  const hi = Number(BigInt.asUintN(32, v >> 32n));
  if (hi !== 0) return BigInt(32 + (31 - Math.clz32(hi & -hi)));
  return 64n;
}

function popcnt64(v) {
  const hi = Number(BigInt.asUintN(32, v >> 32n));
  const lo = Number(BigInt.asUintN(32, v));
  return BigInt(popcnt32(hi) + popcnt32(lo));
}

function nearestFloat(x) {
  if (!Number.isFinite(x) || x === 0) return x;
  const f = Math.floor(x);
  const d = x - f;
  if (d < 0.5) {
    return f === 0 && x < 0 ? -0 : f;
  }
  if (d > 0.5) {
    const r = f + 1;
    return r === 0 && x < 0 ? -0 : r;
  }
  // Exact midpoint: round to even
  if (f % 2 === 0) {
    return f === 0 && x < 0 ? -0 : f;
  }
  const r = f + 1;
  return r === 0 && x < 0 ? -0 : r;
}

function wasmMin(a, b) {
  if (Number.isNaN(a) || Number.isNaN(b)) return NaN;
  if (a === 0 && b === 0) {
    return Object.is(a, -0) || Object.is(b, -0) ? -0 : 0;
  }
  return a < b ? a : b;
}

function wasmMax(a, b) {
  if (Number.isNaN(a) || Number.isNaN(b)) return NaN;
  if (a === 0 && b === 0) {
    return Object.is(a, -0) && Object.is(b, -0) ? -0 : 0;
  }
  return a > b ? a : b;
}

function f32Abs(a) {
  SCRATCH_DV.setFloat32(0, a, true);
  SCRATCH_DV.setUint32(0, SCRATCH_DV.getUint32(0, true) & 0x7fffffff, true);
  return SCRATCH_DV.getFloat32(0, true);
}

function f32Neg(a) {
  SCRATCH_DV.setFloat32(0, a, true);
  SCRATCH_DV.setUint32(0, (SCRATCH_DV.getUint32(0, true) ^ 0x80000000) >>> 0, true);
  return SCRATCH_DV.getFloat32(0, true);
}

function f32Copysign(a, b) {
  SCRATCH_DV.setFloat32(0, a, true);
  const aBits = SCRATCH_DV.getUint32(0, true);
  SCRATCH_DV.setFloat32(0, b, true);
  const bBits = SCRATCH_DV.getUint32(0, true);
  SCRATCH_DV.setUint32(0, ((aBits & 0x7fffffff) | (bBits & 0x80000000)) >>> 0, true);
  return SCRATCH_DV.getFloat32(0, true);
}

function f64Abs(a) {
  SCRATCH_DV.setFloat64(0, a, true);
  SCRATCH_DV.setUint32(4, SCRATCH_DV.getUint32(4, true) & 0x7fffffff, true);
  return SCRATCH_DV.getFloat64(0, true);
}

function f64Neg(a) {
  SCRATCH_DV.setFloat64(0, a, true);
  SCRATCH_DV.setUint32(4, (SCRATCH_DV.getUint32(4, true) ^ 0x80000000) >>> 0, true);
  return SCRATCH_DV.getFloat64(0, true);
}

function f64Copysign(a, b) {
  SCRATCH_DV.setFloat64(0, a, true);
  const aHi = SCRATCH_DV.getUint32(4, true);
  const aLo = SCRATCH_DV.getUint32(0, true);
  SCRATCH_DV.setFloat64(0, b, true);
  const bHi = SCRATCH_DV.getUint32(4, true);
  SCRATCH_DV.setUint32(0, aLo, true);
  SCRATCH_DV.setUint32(4, ((aHi & 0x7fffffff) | (bHi & 0x80000000)) >>> 0, true);
  return SCRATCH_DV.getFloat64(0, true);
}

function i32ReinterpretF32(a) {
  SCRATCH_DV.setFloat32(0, a, true);
  return SCRATCH_DV.getInt32(0, true);
}

function f32ReinterpretI32(a) {
  SCRATCH_DV.setInt32(0, a | 0, true);
  return SCRATCH_DV.getFloat32(0, true);
}

function i64ReinterpretF64(a) {
  SCRATCH_DV.setFloat64(0, a, true);
  return SCRATCH_DV.getBigInt64(0, true);
}

function f64ReinterpretI64(a) {
  SCRATCH_DV.setBigInt64(0, a, true);
  return SCRATCH_DV.getFloat64(0, true);
}

// Avoids double-rounding when converting 64-bit integer to IEEE-754 f32.
function bigIntToF32(n) {
  if (n === 0n) return 0;
  const neg = n < 0n;
  const abs = neg ? -n : n;
  // Numbers <= 2^53 are exact in f64, so Math.fround performs a single exact rounding to f32.
  if (abs <= 0x20000000000000n) {
    const f = Math.fround(Number(abs));
    return neg ? -f : f;
  }
  // Fold lower bits beyond 53 into a sticky LSB so f64 preserves exact rounding for Math.fround.
  const bits = abs.toString(2).length;
  const shift = BigInt(bits - 53);
  const mask = (1n << shift) - 1n;
  const sticky = (abs & mask) !== 0n ? 1n : 0n;
  const reduced = (abs >> shift) | sticky;
  const f = Math.fround(Number(reduced) * Math.pow(2, Number(shift)));
  return neg ? -f : f;
}

function truncFtoI32S(x) {
  if (Number.isNaN(x)) throw new WasmTrapError("invalid_conversion", "cannot convert NaN to i32");
  const t = Math.trunc(x);
  if (!Number.isFinite(t) || t < I32_MIN || t > I32_MAX) {
    throw new WasmTrapError("integer_overflow", "float out of i32 signed range");
  }
  return t | 0;
}

function truncFtoI32U(x) {
  if (Number.isNaN(x)) throw new WasmTrapError("invalid_conversion", "cannot convert NaN to u32");
  const t = Math.trunc(x);
  if (!Number.isFinite(t) || t < 0 || t > U32_MAX) {
    throw new WasmTrapError("integer_overflow", "float out of i32 unsigned range");
  }
  return t | 0;
}

function truncFtoI64S(x) {
  if (Number.isNaN(x)) throw new WasmTrapError("invalid_conversion", "cannot convert NaN to i64");
  const t = Math.trunc(x);
  if (!Number.isFinite(t) || t < -POW2_63 || t >= POW2_63) {
    throw new WasmTrapError("integer_overflow", "float out of i64 signed range");
  }
  return BigInt.asIntN(64, BigInt(t));
}

function truncFtoI64U(x) {
  if (Number.isNaN(x)) throw new WasmTrapError("invalid_conversion", "cannot convert NaN to u64");
  const t = Math.trunc(x);
  if (!Number.isFinite(t) || t < 0 || t >= POW2_64) {
    throw new WasmTrapError("integer_overflow", "float out of i64 unsigned range");
  }
  return BigInt.asIntN(64, BigInt(t));
}

function truncSatFtoI32S(x) {
  if (Number.isNaN(x)) return 0;
  const t = Math.trunc(x);
  if (t <= I32_MIN) return I32_MIN;
  if (t >= I32_MAX) return I32_MAX;
  return t | 0;
}

function truncSatFtoI32U(x) {
  if (Number.isNaN(x)) return 0;
  const t = Math.trunc(x);
  if (t <= 0) return 0;
  if (t >= U32_MAX) return -1; // 0xffffffff as signed i32
  return t | 0;
}

function truncSatFtoI64S(x) {
  if (Number.isNaN(x)) return 0n;
  const t = Math.trunc(x);
  if (t <= -POW2_63) return I64_MIN;
  if (t >= POW2_63) return I64_MAX;
  return BigInt.asIntN(64, BigInt(t));
}

function truncSatFtoI64U(x) {
  if (Number.isNaN(x)) return 0n;
  const t = Math.trunc(x);
  if (t <= 0) return 0n;
  if (t >= POW2_64) return BigInt.asIntN(64, U64_MAX);
  return BigInt.asIntN(64, BigInt(t));
}

function defaultValueForType(valType) {
  if (valType === VALTYPE_I64) return 0n;
  return 0;
}

function coerceJsToWasm(val, valType) {
  if (valType === VALTYPE_I32) return val | 0;
  if (valType === VALTYPE_I64) {
    if (typeof val === "bigint") return BigInt.asIntN(64, val);
    return BigInt.asIntN(64, BigInt(val ?? 0));
  }
  if (valType === VALTYPE_F32) return Math.fround(Number(val));
  if (valType === VALTYPE_F64) return Number(val);
  return val;
}

function typesEqual(a, b) {
  if (a === b) return true;
  if (a.params.length !== b.params.length || a.results.length !== b.results.length) return false;
  for (let i = 0; i < a.params.length; i++) {
    if (a.params[i] !== b.params[i]) return false;
  }
  for (let i = 0; i < a.results.length; i++) {
    if (a.results[i] !== b.results[i]) return false;
  }
  return true;
}

function evalConstExpr(ops, globals) {
  let val = 0;
  for (let i = 0; i < ops.length; i++) {
    const ins = ops[i];
    if (ins.op === 0x41 || ins.op === 0x42 || ins.op === 0x43 || ins.op === 0x44) {
      val = ins.v;
    } else if (ins.op === 0x23) {
      if (ins.idx >= globals.length) {
        throw new WasmLinkError(`const expr global.get ${ins.idx} out of bounds`);
      }
      val = globals[ins.idx].value;
    } else if (ins.op === 0xd0) {
      val = -1;
    } else if (ins.op === 0xd2) {
      val = ins.idx;
    }
  }
  return val;
}

/**
 * Instantiate a WebAssembly 1.0 module using the pure-JS deterministic
 * stack-machine interpreter.
 *
 * @param {Uint8Array|ArrayBuffer|object} input - Raw WASM bytes or pre-parsed module from `parseWasmModule`.
 * @param {Record<string, Record<string, unknown>>} imports - Import object (`{ env: { ... } }`).
 * @param {{ maxMemoryPages?: number, fuel?: number, maxCallDepth?: number, resetFuelPerCall?: boolean }} options
 * @returns {{ instance: { exports: Record<string, unknown> }, getFuelUsed: () => number | null, getFuelRemaining: () => number, resetFuel: (amount?: number) => void, memory: { buffer: ArrayBuffer, grow(delta: number): number } | null }}
 */
export function instantiateWasmInterpreted(input, imports = {}, options = {}) {
  const maxMemoryPages =
    Number.isInteger(options?.maxMemoryPages) && options.maxMemoryPages >= 0
      ? Math.min(options.maxMemoryPages, MAX_WASM_PAGES)
      : DEFAULT_MAX_MEMORY_PAGES;
  const maxMemories =
    Number.isInteger(options?.maxMemories) && options.maxMemories >= 0
      ? options.maxMemories
      : DEFAULT_MAX_MEMORIES;
  const maxTableElements =
    Number.isInteger(options?.maxTableElements) && options.maxTableElements >= 0
      ? options.maxTableElements
      : DEFAULT_MAX_TABLE_ELEMENTS;
  const maxTables =
    Number.isInteger(options?.maxTables) && options.maxTables >= 0
      ? options.maxTables
      : DEFAULT_MAX_TABLES;
  const maxTotalLocals =
    Number.isInteger(options?.maxTotalLocals) && options.maxTotalLocals >= 0
      ? options.maxTotalLocals
      : MAX_TOTAL_LOCALS_PER_MODULE;
  const fuelPerCall =
    typeof options?.fuel === "number" && (options.fuel === Infinity || (Number.isFinite(options.fuel) && options.fuel > 0))
      ? options.fuel
      : DEFAULT_FUEL;
  const resetFuelPerCall = options?.resetFuelPerCall !== false;
  const maxCallDepth =
    Number.isInteger(options?.maxCallDepth) && options.maxCallDepth > 0
      ? options.maxCallDepth
      : DEFAULT_MAX_CALL_DEPTH;

  const mod =
    input && input.__wasmParsedModule
      ? input
      : parseWasmModule(input, { maxMemoryPages, maxMemories, maxTableElements, maxTables, maxTotalLocals });

  const importObj = imports !== null && typeof imports === "object" ? imports : {};

  // 1. Resolve imports
  const funcs = []; // { kind: 'host', typeIdx, fn } | { kind: 'wasm', typeIdx, localTypes, code }
  const tables = []; // { elems: Int32Array, max: number | null }
  const memories = []; // { buffer: ArrayBuffer, grow(delta): number }
  const globals = []; // { valType, mutable, value }

  let totalTables = 0;
  let totalTableElements = 0;
  let totalMemories = 0;
  let totalMemoryPages = 0;

  for (const imp of mod.imports) {
    const ns = importObj[imp.module];
    if (ns === null || ns === undefined || typeof ns !== "object") {
      throw new WasmLinkError(`missing import module '${imp.module}'`);
    }
    const val = ns[imp.name];
    if (val === undefined) {
      throw new WasmLinkError(`missing import '${imp.module}.${imp.name}'`);
    }

    if (imp.kind === "function") {
      if (typeof val !== "function") {
        throw new WasmLinkError(`import '${imp.module}.${imp.name}' must be a function`);
      }
      funcs.push({ kind: "host", typeIdx: imp.typeIdx, fn: val });
    } else if (imp.kind === "memory") {
      if (!val || !(val.buffer instanceof ArrayBuffer)) {
        throw new WasmLinkError(`import '${imp.module}.${imp.name}' must provide an ArrayBuffer`);
      }
      const pages = Math.floor(val.buffer.byteLength / WASM_PAGE_SIZE);
      if (pages < imp.limits.min) {
        throw new WasmLinkError(`imported memory too small (${pages} < ${imp.limits.min})`);
      }
      if (imp.limits.max !== null && pages > imp.limits.max) {
        throw new WasmLinkError(`imported memory exceeds declared max (${pages} > ${imp.limits.max})`);
      }
      if (totalMemories + 1 > maxMemories) {
        throw new WasmLinkError(`total memories (${totalMemories + 1}) exceeds maxMemories (${maxMemories})`);
      }
      if (pages > maxMemoryPages || totalMemoryPages + pages > maxMemoryPages) {
        throw new WasmLinkError(
          `cumulative memory pages (${totalMemoryPages + pages}) exceeds maxMemoryPages (${maxMemoryPages})`,
        );
      }
      totalMemories += 1;
      totalMemoryPages += pages;
      memories.push(val);
    } else if (imp.kind === "table") {
      if (!Number.isInteger(imp.limits.min) || imp.limits.min < 0) {
        throw new WasmLinkError(`invalid imported table min (${imp.limits.min})`);
      }
      if (imp.limits.max !== null && imp.limits.max < imp.limits.min) {
        throw new WasmLinkError(`imported table max (${imp.limits.max}) < min (${imp.limits.min})`);
      }
      if (totalTables + 1 > maxTables) {
        throw new WasmLinkError(`total tables (${totalTables + 1}) exceeds maxTables (${maxTables})`);
      }
      if (imp.limits.min > maxTableElements || totalTableElements + imp.limits.min > maxTableElements) {
        throw new WasmLinkError(
          `cumulative table elements (${totalTableElements + imp.limits.min}) exceeds maxTableElements (${maxTableElements})`,
        );
      }
      if (!val || typeof val.length !== "number" || !Number.isInteger(val.length) || val.length < 0) {
        throw new WasmLinkError(`import '${imp.module}.${imp.name}' must be a table`);
      }
      if (val.length < imp.limits.min) {
        throw new WasmLinkError(`imported table too small (${val.length} < ${imp.limits.min})`);
      }
      if (imp.limits.max !== null && val.length > imp.limits.max) {
        throw new WasmLinkError(`imported table exceeds declared max (${val.length} > ${imp.limits.max})`);
      }
      if (val.length > maxTableElements || totalTableElements + val.length > maxTableElements) {
        throw new WasmLinkError(
          `cumulative table elements (${totalTableElements + val.length}) exceeds maxTableElements (${maxTableElements})`,
        );
      }
      const elems = new Int32Array(val.length);
      elems.fill(-1);
      totalTables += 1;
      totalTableElements += val.length;
      tables.push({ elems, max: imp.limits.max, external: val });
    } else if (imp.kind === "global") {
      const rawVal = typeof val === "object" && val !== null && "value" in val ? val.value : val;
      globals.push({
        valType: imp.valType,
        mutable: imp.mutable,
        value: coerceJsToWasm(rawVal, imp.valType),
        external: typeof val === "object" && val !== null && "value" in val ? val : null,
      });
    }
  }

  // 2. Define module functions, tables, memories, globals
  for (let i = 0; i < mod.funcTypeIndices.length; i++) {
    funcs.push({
      kind: "wasm",
      typeIdx: mod.funcTypeIndices[i],
      localTypes: mod.bodies[i].localTypes,
      code: mod.bodies[i].code,
    });
  }

  // Pre-validate cumulative table & memory budgets BEFORE allocating any buffers
  {
    let checkTables = totalTables;
    let checkTableElems = totalTableElements;
    for (const t of mod.tables) {
      if (!Number.isInteger(t.min) || t.min < 0) {
        throw new WasmLinkError(`invalid table min (${t.min})`);
      }
      if (t.max !== null && t.max < t.min) {
        throw new WasmLinkError(`table max (${t.max}) < min (${t.min})`);
      }
      checkTables += 1;
      if (checkTables > maxTables) {
        throw new WasmLinkError(`total tables (${checkTables}) exceeds maxTables (${maxTables})`);
      }
      if (t.min > maxTableElements || checkTableElems + t.min > maxTableElements) {
        throw new WasmLinkError(
          `cumulative table elements (${checkTableElems + t.min}) exceeds maxTableElements (${maxTableElements})`,
        );
      }
      checkTableElems += t.min;
    }

    let checkMemories = totalMemories;
    let checkMemPages = totalMemoryPages;
    for (const m of mod.memories) {
      if (!Number.isInteger(m.min) || m.min < 0) {
        throw new WasmLinkError(`invalid memory min (${m.min})`);
      }
      if (m.max !== null && m.max < m.min) {
        throw new WasmLinkError(`memory max (${m.max}) < min (${m.min})`);
      }
      checkMemories += 1;
      if (checkMemories > maxMemories) {
        throw new WasmLinkError(`total memories (${checkMemories}) exceeds maxMemories (${maxMemories})`);
      }
      if (m.min > maxMemoryPages || checkMemPages + m.min > maxMemoryPages) {
        throw new WasmLinkError(
          `cumulative memory pages (${checkMemPages + m.min}) exceeds maxMemoryPages (${maxMemoryPages})`,
        );
      }
      checkMemPages += m.min;
    }
  }

  for (const t of mod.tables) {
    const elems = new Int32Array(t.min);
    elems.fill(-1);
    totalTables += 1;
    totalTableElements += t.min;
    tables.push({ elems, max: t.max, external: null });
  }

  for (const m of mod.memories) {
    const effectiveMax = m.max !== null ? Math.min(m.max, maxMemoryPages) : maxMemoryPages;
    totalMemories += 1;
    totalMemoryPages += m.min;
    memories.push(createInterpretedMemory(m.min, effectiveMax));
  }

  for (const g of mod.globals) {
    const initVal = evalConstExpr(g.initExpr, globals);
    globals.push({
      valType: g.valType,
      mutable: g.mutable,
      value: coerceJsToWasm(initVal, g.valType),
      external: null,
    });
  }

  const primaryMemory = memories.length > 0 ? memories[0] : null;

  // Cached typed views over primaryMemory (refreshed whenever buffer changes via grow()).
  let cachedBuf = null;
  let memU8 = null;
  let memDV = null;

  function ensureMemoryViews() {
    if (!primaryMemory) {
      throw new WasmTrapError("no_memory", "module has no linear memory");
    }
    const buf = primaryMemory.buffer;
    if (buf !== cachedBuf) {
      cachedBuf = buf;
      memU8 = new Uint8Array(buf);
      memDV = new DataView(buf);
    }
  }

  // 3. Apply active Element segments
  for (const el of mod.elements) {
    if (el.mode !== "active") continue;
    if (el.tableIdx >= tables.length) {
      throw new WasmLinkError(`element segment table index ${el.tableIdx} out of bounds`);
    }
    const table = tables[el.tableIdx];
    const rawOffset = evalConstExpr(el.offsetExpr, globals);
    if (typeof rawOffset !== "number") {
      throw new WasmParseError("segment offset must evaluate to i32");
    }
    const offset = rawOffset >>> 0;
    if (offset + el.funcIndices.length > table.elems.length) {
      throw new WasmLinkError("element segment out of table bounds");
    }
    for (let i = 0; i < el.funcIndices.length; i++) {
      const fIdx = el.funcIndices[i];
      if (fIdx >= funcs.length) {
        throw new WasmLinkError(`element segment function index ${fIdx} out of bounds`);
      }
      table.elems[offset + i] = fIdx;
    }
  }

  // 4. Initialize passive & apply active Data segments
  const runtimeDataSegments = mod.dataSegments.map((seg) => ({
    dropped: seg.mode === "active",
    bytes: seg.bytes,
  }));

  for (const seg of mod.dataSegments) {
    if (seg.mode !== "active") continue;
    if (seg.memIdx >= memories.length) {
      throw new WasmLinkError(`data segment memory index ${seg.memIdx} out of bounds`);
    }
    const mem = memories[seg.memIdx];
    const rawOffset = evalConstExpr(seg.offsetExpr, globals);
    if (typeof rawOffset !== "number") {
      throw new WasmParseError("segment offset must evaluate to i32");
    }
    const offset = rawOffset >>> 0;
    if (offset + seg.bytes.length > mem.buffer.byteLength) {
      throw new WasmLinkError(
        `data segment out of memory bounds (offset=${offset}, len=${seg.bytes.length}, mem=${mem.buffer.byteLength})`,
      );
    }
    new Uint8Array(mem.buffer).set(seg.bytes, offset);
  }

  // 5. Execution state (fuel + call depth)
  let currentFuelBudget = fuelPerCall;
  let fuelRemaining = fuelPerCall;
  let callDepth = 0;
  let activeLocalSlots = 0;

  function checkBounds(base, offset, size) {
    ensureMemoryViews();
    const ea = (base >>> 0) + offset;
    if (ea < 0 || ea + size > memU8.length) {
      throw new WasmTrapError(
        "memory_oob",
        `out-of-bounds memory access at ${ea} (size ${size}, mem ${memU8.length})`,
      );
    }
    return ea;
  }

  function invokeFunc(funcIdx, args) {
    if (funcIdx < 0 || funcIdx >= funcs.length) {
      throw new WasmTrapError("invalid_func", `function index ${funcIdx} out of bounds`);
    }
    const fnEntry = funcs[funcIdx];
    const sig = mod.types[fnEntry.typeIdx];
    if (!sig) {
      throw new WasmTrapError("invalid_type", `function type index ${fnEntry.typeIdx} out of bounds`);
    }

    if (fnEntry.kind === "host") {
      const ret = fnEntry.fn(...args);
      if (sig.results.length === 0) return [];
      if (sig.results.length === 1) {
        return [coerceJsToWasm(ret, sig.results[0])];
      }
      const out = new Array(sig.results.length);
      for (let i = 0; i < sig.results.length; i++) {
        out[i] = coerceJsToWasm(Array.isArray(ret) ? ret[i] : undefined, sig.results[i]);
      }
      return out;
    }

    if (callDepth >= maxCallDepth) {
      throw new WasmTrapError("call_stack_exhausted", `max call stack depth (${maxCallDepth}) exceeded`);
    }

    const paramCount = sig.params.length;
    const localTypes = fnEntry.localTypes;
    const frameLocalCount = paramCount + localTypes.length;
    if (activeLocalSlots + frameLocalCount > MAX_ACTIVE_CALL_LOCALS) {
      throw new WasmTrapError(
        "call_stack_exhausted",
        `active call stack local slots (${activeLocalSlots + frameLocalCount}) exceeded limit (${MAX_ACTIVE_CALL_LOCALS})`,
      );
    }

    callDepth += 1;
    activeLocalSlots += frameLocalCount;
    try {
      const locals = new Array(frameLocalCount);
      for (let i = 0; i < paramCount; i++) {
        locals[i] = args[i];
      }
      for (let i = 0; i < localTypes.length; i++) {
        locals[paramCount + i] = defaultValueForType(localTypes[i]);
      }

      const code = fnEntry.code;
      const stack = [];
      const labels = [
        {
          kind: "func",
          startPc: 0,
          endPc: code.length,
          stackHeight: 0,
          paramArity: paramCount,
          resultArity: sig.results.length,
        },
      ];

      let pc = 0;

      const doBranch = (depth) => {
        const targetIdx = labels.length - 1 - depth;
        if (targetIdx < 0) {
          throw new WasmTrapError("invalid_branch", `branch depth ${depth} out of bounds`);
        }
        const target = labels[targetIdx];
        const arity = target.kind === "loop" ? target.paramArity : target.resultArity;
        let carry;
        if (arity === 1) {
          carry = stack.pop();
        } else if (arity > 1) {
          carry = stack.splice(stack.length - arity, arity);
        }
        stack.length = target.stackHeight;
        if (arity === 1) {
          stack.push(carry);
        } else if (arity > 1) {
          for (let i = 0; i < arity; i++) stack.push(carry[i]);
        }

        if (target.kind === "loop") {
          labels.length = targetIdx + 1;
          pc = target.startPc;
          return false;
        }
        labels.length = targetIdx;
        if (target.kind === "func") {
          return true; // signal return
        }
        pc = target.endPc;
        return false;
      };

      while (pc < code.length) {
        if (--fuelRemaining <= 0) {
          throw new WasmTrapError("fuel_exhausted", "WASM interpreter fuel budget exhausted");
        }
        const inst = code[pc++];
        const op = inst.op;

        switch (op) {
          // ---- Control ----
          case 0x00: // unreachable
            throw new WasmTrapError("unreachable", "executed unreachable instruction");

          case 0x01: // nop
            break;

          case 0x02: // block
            labels.push({
              kind: "block",
              startPc: pc,
              endPc: inst.endPc,
              stackHeight: stack.length - inst.params,
              paramArity: inst.params,
              resultArity: inst.results,
            });
            break;

          case 0x03: // loop
            labels.push({
              kind: "loop",
              startPc: pc,
              endPc: inst.endPc,
              stackHeight: stack.length - inst.params,
              paramArity: inst.params,
              resultArity: inst.results,
            });
            break;

          case 0x04: {
            // if
            const cond = stack.pop() | 0;
            if (cond !== 0) {
              labels.push({
                kind: "if",
                startPc: pc,
                endPc: inst.endPc,
                stackHeight: stack.length - inst.params,
                paramArity: inst.params,
                resultArity: inst.results,
              });
            } else if (inst.elsePc !== -1) {
              labels.push({
                kind: "if",
                startPc: inst.elsePc + 1,
                endPc: inst.endPc,
                stackHeight: stack.length - inst.params,
                paramArity: inst.params,
                resultArity: inst.results,
              });
              pc = inst.elsePc + 1;
            } else {
              pc = inst.endPc;
            }
            break;
          }

          case 0x05: {
            // else (reached at end of then-branch)
            const lbl = labels.pop();
            pc = lbl.endPc;
            break;
          }

          case 0x0b: {
            // end
            labels.pop();
            if (labels.length === 0) {
              if (sig.results.length === 0) return [];
              if (sig.results.length === 1) return [stack.pop()];
              return stack.slice(stack.length - sig.results.length);
            }
            break;
          }

          case 0x0c: // br
            if (doBranch(inst.a)) {
              if (sig.results.length === 0) return [];
              if (sig.results.length === 1) return [stack.pop()];
              return stack.slice(stack.length - sig.results.length);
            }
            break;

          case 0x0d: {
            // br_if
            const cond = stack.pop() | 0;
            if (cond !== 0) {
              if (doBranch(inst.a)) {
                if (sig.results.length === 0) return [];
                if (sig.results.length === 1) return [stack.pop()];
                return stack.slice(stack.length - sig.results.length);
              }
            }
            break;
          }

          case 0x0e: {
            // br_table
            const idx = stack.pop() >>> 0;
            const depth = idx < inst.targets.length ? inst.targets[idx] : inst.def;
            if (doBranch(depth)) {
              if (sig.results.length === 0) return [];
              if (sig.results.length === 1) return [stack.pop()];
              return stack.slice(stack.length - sig.results.length);
            }
            break;
          }

          case 0x0f: // return
            if (sig.results.length === 0) return [];
            if (sig.results.length === 1) return [stack.pop()];
            return stack.slice(stack.length - sig.results.length);

          case 0x10: {
            // call
            if (inst.a >= funcs.length) {
              throw new WasmTrapError("invalid_func", `call function index ${inst.a} out of bounds`);
            }
            const callee = funcs[inst.a];
            const calleeSig = mod.types[callee.typeIdx];
            if (!calleeSig) {
              throw new WasmTrapError("invalid_type", `call type index ${callee.typeIdx} out of bounds`);
            }
            const nParams = calleeSig.params.length;
            const callArgs = nParams === 0 ? [] : stack.splice(stack.length - nParams, nParams);
            const res = invokeFunc(inst.a, callArgs);
            for (let i = 0; i < res.length; i++) stack.push(res[i]);
            break;
          }

          case 0x11: {
            // call_indirect
            const elemIdx = stack.pop() >>> 0;
            const table = tables[inst.b];
            if (!table || elemIdx >= table.elems.length) {
              throw new WasmTrapError("undefined_element", `call_indirect index ${elemIdx} out of bounds`);
            }
            const targetFuncIdx = table.elems[elemIdx];
            if (targetFuncIdx < 0) {
              throw new WasmTrapError("uninitialized_element", `call_indirect element ${elemIdx} is uninitialized`);
            }
            if (targetFuncIdx >= funcs.length) {
              throw new WasmTrapError("invalid_func", `call_indirect function index ${targetFuncIdx} out of bounds`);
            }
            const callee = funcs[targetFuncIdx];
            const expectedSig = mod.types[inst.a];
            if (!expectedSig) {
              throw new WasmTrapError("invalid_type", `call_indirect type index ${inst.a} out of bounds`);
            }
            const actualSig = mod.types[callee.typeIdx];
            if (!actualSig || !typesEqual(expectedSig, actualSig)) {
              throw new WasmTrapError("indirect_call_type_mismatch", "call_indirect signature mismatch");
            }
            const nParams = expectedSig.params.length;
            const callArgs = nParams === 0 ? [] : stack.splice(stack.length - nParams, nParams);
            const res = invokeFunc(targetFuncIdx, callArgs);
            for (let i = 0; i < res.length; i++) stack.push(res[i]);
            break;
          }

          // ---- Parametric ----
          case 0x1a: // drop
            stack.pop();
            break;

          case 0x1b: {
            // select
            const c = stack.pop() | 0;
            const v2 = stack.pop();
            const v1 = stack.pop();
            stack.push(c !== 0 ? v1 : v2);
            break;
          }

          // ---- Variables ----
          case 0x20: // local.get
            if (inst.a >= locals.length) {
              throw new WasmTrapError("invalid_local", `local.get index ${inst.a} out of bounds`);
            }
            stack.push(locals[inst.a]);
            break;
          case 0x21: // local.set
            if (inst.a >= locals.length) {
              throw new WasmTrapError("invalid_local", `local.set index ${inst.a} out of bounds`);
            }
            locals[inst.a] = stack.pop();
            break;
          case 0x22: // local.tee
            if (inst.a >= locals.length) {
              throw new WasmTrapError("invalid_local", `local.tee index ${inst.a} out of bounds`);
            }
            locals[inst.a] = stack[stack.length - 1];
            break;
          case 0x23: {
            // global.get
            if (inst.a >= globals.length) {
              throw new WasmTrapError("invalid_global", `global.get index ${inst.a} out of bounds`);
            }
            const g = globals[inst.a];
            stack.push(g.external ? coerceJsToWasm(g.external.value, g.valType) : g.value);
            break;
          }
          case 0x24: {
            // global.set
            if (inst.a >= globals.length) {
              throw new WasmTrapError("invalid_global", `global.set index ${inst.a} out of bounds`);
            }
            const g = globals[inst.a];
            if (!g.mutable) {
              throw new WasmTrapError("immutable_global", `cannot mutate immutable global ${inst.a}`);
            }
            const v = stack.pop();
            g.value = v;
            if (g.external) g.external.value = v;
            break;
          }

          // ---- Memory loads ----
          case 0x28: { // i32.load
            const ea = checkBounds(stack.pop(), inst.offset, 4);
            stack.push(memDV.getInt32(ea, true));
            break;
          }
          case 0x29: { // i64.load
            const ea = checkBounds(stack.pop(), inst.offset, 8);
            stack.push(memDV.getBigInt64(ea, true));
            break;
          }
          case 0x2a: { // f32.load
            const ea = checkBounds(stack.pop(), inst.offset, 4);
            stack.push(memDV.getFloat32(ea, true));
            break;
          }
          case 0x2b: { // f64.load
            const ea = checkBounds(stack.pop(), inst.offset, 8);
            stack.push(memDV.getFloat64(ea, true));
            break;
          }
          case 0x2c: { // i32.load8_s
            const ea = checkBounds(stack.pop(), inst.offset, 1);
            stack.push(memDV.getInt8(ea));
            break;
          }
          case 0x2d: { // i32.load8_u
            const ea = checkBounds(stack.pop(), inst.offset, 1);
            stack.push(memU8[ea]);
            break;
          }
          case 0x2e: { // i32.load16_s
            const ea = checkBounds(stack.pop(), inst.offset, 2);
            stack.push(memDV.getInt16(ea, true));
            break;
          }
          case 0x2f: { // i32.load16_u
            const ea = checkBounds(stack.pop(), inst.offset, 2);
            stack.push(memDV.getUint16(ea, true));
            break;
          }
          case 0x30: { // i64.load8_s
            const ea = checkBounds(stack.pop(), inst.offset, 1);
            stack.push(BigInt(memDV.getInt8(ea)));
            break;
          }
          case 0x31: { // i64.load8_u
            const ea = checkBounds(stack.pop(), inst.offset, 1);
            stack.push(BigInt(memU8[ea]));
            break;
          }
          case 0x32: { // i64.load16_s
            const ea = checkBounds(stack.pop(), inst.offset, 2);
            stack.push(BigInt(memDV.getInt16(ea, true)));
            break;
          }
          case 0x33: { // i64.load16_u
            const ea = checkBounds(stack.pop(), inst.offset, 2);
            stack.push(BigInt(memDV.getUint16(ea, true)));
            break;
          }
          case 0x34: { // i64.load32_s
            const ea = checkBounds(stack.pop(), inst.offset, 4);
            stack.push(BigInt(memDV.getInt32(ea, true)));
            break;
          }
          case 0x35: { // i64.load32_u
            const ea = checkBounds(stack.pop(), inst.offset, 4);
            stack.push(BigInt(memDV.getUint32(ea, true)));
            break;
          }

          // ---- Memory stores ----
          case 0x36: { // i32.store
            const v = stack.pop() | 0;
            const ea = checkBounds(stack.pop(), inst.offset, 4);
            memDV.setInt32(ea, v, true);
            break;
          }
          case 0x37: { // i64.store
            const v = stack.pop();
            const ea = checkBounds(stack.pop(), inst.offset, 8);
            memDV.setBigInt64(ea, v, true);
            break;
          }
          case 0x38: { // f32.store
            const v = stack.pop();
            const ea = checkBounds(stack.pop(), inst.offset, 4);
            memDV.setFloat32(ea, v, true);
            break;
          }
          case 0x39: { // f64.store
            const v = stack.pop();
            const ea = checkBounds(stack.pop(), inst.offset, 8);
            memDV.setFloat64(ea, v, true);
            break;
          }
          case 0x3a: { // i32.store8
            const v = stack.pop() & 0xff;
            const ea = checkBounds(stack.pop(), inst.offset, 1);
            memU8[ea] = v;
            break;
          }
          case 0x3b: { // i32.store16
            const v = stack.pop() & 0xffff;
            const ea = checkBounds(stack.pop(), inst.offset, 2);
            memDV.setUint16(ea, v, true);
            break;
          }
          case 0x3c: { // i64.store8
            const v = Number(BigInt.asUintN(8, stack.pop()));
            const ea = checkBounds(stack.pop(), inst.offset, 1);
            memU8[ea] = v;
            break;
          }
          case 0x3d: { // i64.store16
            const v = Number(BigInt.asUintN(16, stack.pop()));
            const ea = checkBounds(stack.pop(), inst.offset, 2);
            memDV.setUint16(ea, v, true);
            break;
          }
          case 0x3e: { // i64.store32
            const v = Number(BigInt.asUintN(32, stack.pop()));
            const ea = checkBounds(stack.pop(), inst.offset, 4);
            memDV.setUint32(ea, v, true);
            break;
          }

          case 0x3f: { // memory.size
            ensureMemoryViews();
            stack.push((memU8.length / WASM_PAGE_SIZE) | 0);
            break;
          }
          case 0x40: { // memory.grow
            ensureMemoryViews();
            const delta = stack.pop() >>> 0;
            const prevPages = Math.floor(primaryMemory.buffer.byteLength / WASM_PAGE_SIZE);
            let cumulativeAllocatedPages = 0;
            for (let i = 0; i < memories.length; i++) {
              cumulativeAllocatedPages += Math.floor(memories[i].buffer.byteLength / WASM_PAGE_SIZE);
            }
            const nextPages = prevPages + delta;
            const memMaxPages =
              typeof primaryMemory.maxPages === "number" && Number.isFinite(primaryMemory.maxPages)
                ? primaryMemory.maxPages
                : maxMemoryPages;
            if (
              delta > maxMemoryPages ||
              cumulativeAllocatedPages + delta > maxMemoryPages ||
              nextPages > memMaxPages ||
              typeof primaryMemory.grow !== "function"
            ) {
              stack.push(-1);
            } else {
              if (delta > 0) {
                const growCost = nextPages * 1024;
                fuelRemaining -= growCost;
                if (fuelRemaining <= 0) {
                  throw new WasmTrapError("fuel_exhausted", "WASM interpreter fuel budget exhausted");
                }
              }
              try {
                const prev = primaryMemory.grow(delta);
                cachedBuf = null; // force refresh on next memory access
                stack.push(prev | 0);
              } catch {
                stack.push(-1);
              }
            }
            break;
          }

          // ---- Constants ----
          case 0x41: // i32.const
          case 0x42: // i64.const
          case 0x43: // f32.const
          case 0x44: // f64.const
            stack.push(inst.v);
            break;

          // ---- i32 comparisons ----
          case 0x45: stack.push((stack.pop() | 0) === 0 ? 1 : 0); break;
          case 0x46: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a === b ? 1 : 0); break; }
          case 0x47: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a !== b ? 1 : 0); break; }
          case 0x48: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a < b ? 1 : 0); break; }
          case 0x49: { const b = stack.pop() >>> 0; const a = stack.pop() >>> 0; stack.push(a < b ? 1 : 0); break; }
          case 0x4a: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a > b ? 1 : 0); break; }
          case 0x4b: { const b = stack.pop() >>> 0; const a = stack.pop() >>> 0; stack.push(a > b ? 1 : 0); break; }
          case 0x4c: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a <= b ? 1 : 0); break; }
          case 0x4d: { const b = stack.pop() >>> 0; const a = stack.pop() >>> 0; stack.push(a <= b ? 1 : 0); break; }
          case 0x4e: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a >= b ? 1 : 0); break; }
          case 0x4f: { const b = stack.pop() >>> 0; const a = stack.pop() >>> 0; stack.push(a >= b ? 1 : 0); break; }

          // ---- i64 comparisons ----
          case 0x50: stack.push(stack.pop() === 0n ? 1 : 0); break;
          case 0x51: { const b = stack.pop(); const a = stack.pop(); stack.push(a === b ? 1 : 0); break; }
          case 0x52: { const b = stack.pop(); const a = stack.pop(); stack.push(a !== b ? 1 : 0); break; }
          case 0x53: { const b = stack.pop(); const a = stack.pop(); stack.push(a < b ? 1 : 0); break; }
          case 0x54: { const b = BigInt.asUintN(64, stack.pop()); const a = BigInt.asUintN(64, stack.pop()); stack.push(a < b ? 1 : 0); break; }
          case 0x55: { const b = stack.pop(); const a = stack.pop(); stack.push(a > b ? 1 : 0); break; }
          case 0x56: { const b = BigInt.asUintN(64, stack.pop()); const a = BigInt.asUintN(64, stack.pop()); stack.push(a > b ? 1 : 0); break; }
          case 0x57: { const b = stack.pop(); const a = stack.pop(); stack.push(a <= b ? 1 : 0); break; }
          case 0x58: { const b = BigInt.asUintN(64, stack.pop()); const a = BigInt.asUintN(64, stack.pop()); stack.push(a <= b ? 1 : 0); break; }
          case 0x59: { const b = stack.pop(); const a = stack.pop(); stack.push(a >= b ? 1 : 0); break; }
          case 0x5a: { const b = BigInt.asUintN(64, stack.pop()); const a = BigInt.asUintN(64, stack.pop()); stack.push(a >= b ? 1 : 0); break; }

          // ---- f32 / f64 comparisons ----
          case 0x5b: case 0x61: { const b = stack.pop(); const a = stack.pop(); stack.push(a === b ? 1 : 0); break; }
          case 0x5c: case 0x62: { const b = stack.pop(); const a = stack.pop(); stack.push(a !== b ? 1 : 0); break; }
          case 0x5d: case 0x63: { const b = stack.pop(); const a = stack.pop(); stack.push(a < b ? 1 : 0); break; }
          case 0x5e: case 0x64: { const b = stack.pop(); const a = stack.pop(); stack.push(a > b ? 1 : 0); break; }
          case 0x5f: case 0x65: { const b = stack.pop(); const a = stack.pop(); stack.push(a <= b ? 1 : 0); break; }
          case 0x60: case 0x66: { const b = stack.pop(); const a = stack.pop(); stack.push(a >= b ? 1 : 0); break; }

          // ---- i32 arithmetic & bitwise ----
          case 0x67: stack.push(Math.clz32(stack.pop())); break;
          case 0x68: { const a = stack.pop() | 0; stack.push(a === 0 ? 32 : 31 - Math.clz32(a & -a)); break; }
          case 0x69: stack.push(popcnt32(stack.pop())); break;
          case 0x6a: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push((a + b) | 0); break; }
          case 0x6b: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push((a - b) | 0); break; }
          case 0x6c: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(Math.imul(a, b)); break; }
          case 0x6d: {
            const b = stack.pop() | 0;
            const a = stack.pop() | 0;
            if (b === 0) throw new WasmTrapError("divide_by_zero", "i32.div_s by zero");
            if (a === I32_MIN && b === -1) throw new WasmTrapError("integer_overflow", "i32.div_s overflow");
            stack.push(Math.trunc(a / b) | 0);
            break;
          }
          case 0x6e: {
            const b = stack.pop() >>> 0;
            const a = stack.pop() >>> 0;
            if (b === 0) throw new WasmTrapError("divide_by_zero", "i32.div_u by zero");
            stack.push(Math.trunc(a / b) | 0);
            break;
          }
          case 0x6f: {
            const b = stack.pop() | 0;
            const a = stack.pop() | 0;
            if (b === 0) throw new WasmTrapError("divide_by_zero", "i32.rem_s by zero");
            stack.push(a === I32_MIN && b === -1 ? 0 : (a % b) | 0);
            break;
          }
          case 0x70: {
            const b = stack.pop() >>> 0;
            const a = stack.pop() >>> 0;
            if (b === 0) throw new WasmTrapError("divide_by_zero", "i32.rem_u by zero");
            stack.push((a % b) | 0);
            break;
          }
          case 0x71: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a & b); break; }
          case 0x72: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a | b); break; }
          case 0x73: { const b = stack.pop() | 0; const a = stack.pop() | 0; stack.push(a ^ b); break; }
          case 0x74: { const b = stack.pop() & 31; const a = stack.pop() | 0; stack.push(a << b); break; }
          case 0x75: { const b = stack.pop() & 31; const a = stack.pop() | 0; stack.push(a >> b); break; }
          case 0x76: { const b = stack.pop() & 31; const a = stack.pop() | 0; stack.push((a >>> b) | 0); break; }
          case 0x77: {
            const k = stack.pop() & 31;
            const a = stack.pop() | 0;
            stack.push(k === 0 ? a : ((a << k) | (a >>> (32 - k))) | 0);
            break;
          }
          case 0x78: {
            const k = stack.pop() & 31;
            const a = stack.pop() | 0;
            stack.push(k === 0 ? a : ((a >>> k) | (a << (32 - k))) | 0);
            break;
          }

          // ---- i64 arithmetic & bitwise ----
          case 0x79: stack.push(clz64(stack.pop())); break;
          case 0x7a: stack.push(ctz64(stack.pop())); break;
          case 0x7b: stack.push(popcnt64(stack.pop())); break;
          case 0x7c: { const b = stack.pop(); const a = stack.pop(); stack.push(BigInt.asIntN(64, a + b)); break; }
          case 0x7d: { const b = stack.pop(); const a = stack.pop(); stack.push(BigInt.asIntN(64, a - b)); break; }
          case 0x7e: { const b = stack.pop(); const a = stack.pop(); stack.push(BigInt.asIntN(64, a * b)); break; }
          case 0x7f: {
            const b = stack.pop();
            const a = stack.pop();
            if (b === 0n) throw new WasmTrapError("divide_by_zero", "i64.div_s by zero");
            if (a === I64_MIN && b === -1n) throw new WasmTrapError("integer_overflow", "i64.div_s overflow");
            stack.push(BigInt.asIntN(64, a / b));
            break;
          }
          case 0x80: {
            const b = BigInt.asUintN(64, stack.pop());
            const a = BigInt.asUintN(64, stack.pop());
            if (b === 0n) throw new WasmTrapError("divide_by_zero", "i64.div_u by zero");
            stack.push(BigInt.asIntN(64, a / b));
            break;
          }
          case 0x81: {
            const b = stack.pop();
            const a = stack.pop();
            if (b === 0n) throw new WasmTrapError("divide_by_zero", "i64.rem_s by zero");
            stack.push(a === I64_MIN && b === -1n ? 0n : BigInt.asIntN(64, a % b));
            break;
          }
          case 0x82: {
            const b = BigInt.asUintN(64, stack.pop());
            const a = BigInt.asUintN(64, stack.pop());
            if (b === 0n) throw new WasmTrapError("divide_by_zero", "i64.rem_u by zero");
            stack.push(BigInt.asIntN(64, a % b));
            break;
          }
          case 0x83: { const b = stack.pop(); const a = stack.pop(); stack.push(BigInt.asIntN(64, a & b)); break; }
          case 0x84: { const b = stack.pop(); const a = stack.pop(); stack.push(BigInt.asIntN(64, a | b)); break; }
          case 0x85: { const b = stack.pop(); const a = stack.pop(); stack.push(BigInt.asIntN(64, a ^ b)); break; }
          case 0x86: { const b = stack.pop() & 63n; const a = stack.pop(); stack.push(BigInt.asIntN(64, a << b)); break; }
          case 0x87: { const b = stack.pop() & 63n; const a = stack.pop(); stack.push(BigInt.asIntN(64, a >> b)); break; }
          case 0x88: {
            const b = stack.pop() & 63n;
            const a = BigInt.asUintN(64, stack.pop());
            stack.push(BigInt.asIntN(64, a >> b));
            break;
          }
          case 0x89: {
            const k = stack.pop() & 63n;
            const a = stack.pop();
            if (k === 0n) {
              stack.push(a);
            } else {
              const u = BigInt.asUintN(64, a);
              stack.push(BigInt.asIntN(64, (u << k) | (u >> (64n - k))));
            }
            break;
          }
          case 0x8a: {
            const k = stack.pop() & 63n;
            const a = stack.pop();
            if (k === 0n) {
              stack.push(a);
            } else {
              const u = BigInt.asUintN(64, a);
              stack.push(BigInt.asIntN(64, (u >> k) | (u << (64n - k))));
            }
            break;
          }

          // ---- f32 numeric ----
          case 0x8b: stack.push(f32Abs(stack.pop())); break;
          case 0x8c: stack.push(f32Neg(stack.pop())); break;
          case 0x8d: stack.push(Math.fround(Math.ceil(stack.pop()))); break;
          case 0x8e: stack.push(Math.fround(Math.floor(stack.pop()))); break;
          case 0x8f: stack.push(Math.fround(Math.trunc(stack.pop()))); break;
          case 0x90: stack.push(Math.fround(nearestFloat(stack.pop()))); break;
          case 0x91: stack.push(Math.fround(Math.sqrt(stack.pop()))); break;
          case 0x92: { const b = stack.pop(); const a = stack.pop(); stack.push(Math.fround(a + b)); break; }
          case 0x93: { const b = stack.pop(); const a = stack.pop(); stack.push(Math.fround(a - b)); break; }
          case 0x94: { const b = stack.pop(); const a = stack.pop(); stack.push(Math.fround(a * b)); break; }
          case 0x95: { const b = stack.pop(); const a = stack.pop(); stack.push(Math.fround(a / b)); break; }
          case 0x96: { const b = stack.pop(); const a = stack.pop(); stack.push(Math.fround(wasmMin(a, b))); break; }
          case 0x97: { const b = stack.pop(); const a = stack.pop(); stack.push(Math.fround(wasmMax(a, b))); break; }
          case 0x98: { const b = stack.pop(); const a = stack.pop(); stack.push(f32Copysign(a, b)); break; }

          // ---- f64 numeric ----
          case 0x99: stack.push(f64Abs(stack.pop())); break;
          case 0x9a: stack.push(f64Neg(stack.pop())); break;
          case 0x9b: stack.push(Math.ceil(stack.pop())); break;
          case 0x9c: stack.push(Math.floor(stack.pop())); break;
          case 0x9d: stack.push(Math.trunc(stack.pop())); break;
          case 0x9e: stack.push(nearestFloat(stack.pop())); break;
          case 0x9f: stack.push(Math.sqrt(stack.pop())); break;
          case 0xa0: { const b = stack.pop(); const a = stack.pop(); stack.push(a + b); break; }
          case 0xa1: { const b = stack.pop(); const a = stack.pop(); stack.push(a - b); break; }
          case 0xa2: { const b = stack.pop(); const a = stack.pop(); stack.push(a * b); break; }
          case 0xa3: { const b = stack.pop(); const a = stack.pop(); stack.push(a / b); break; }
          case 0xa4: { const b = stack.pop(); const a = stack.pop(); stack.push(wasmMin(a, b)); break; }
          case 0xa5: { const b = stack.pop(); const a = stack.pop(); stack.push(wasmMax(a, b)); break; }
          case 0xa6: { const b = stack.pop(); const a = stack.pop(); stack.push(f64Copysign(a, b)); break; }

          // ---- Conversions & reinterprets ----
          case 0xa7: stack.push(Number(BigInt.asIntN(32, stack.pop()))); break;
          case 0xa8: stack.push(truncFtoI32S(stack.pop())); break;
          case 0xa9: stack.push(truncFtoI32U(stack.pop())); break;
          case 0xaa: stack.push(truncFtoI32S(stack.pop())); break;
          case 0xab: stack.push(truncFtoI32U(stack.pop())); break;
          case 0xac: stack.push(BigInt(stack.pop() | 0)); break;
          case 0xad: stack.push(BigInt(stack.pop() >>> 0)); break;
          case 0xae: stack.push(truncFtoI64S(stack.pop())); break;
          case 0xaf: stack.push(truncFtoI64U(stack.pop())); break;
          case 0xb0: stack.push(truncFtoI64S(stack.pop())); break;
          case 0xb1: stack.push(truncFtoI64U(stack.pop())); break;
          case 0xb2: stack.push(Math.fround(stack.pop() | 0)); break;
          case 0xb3: stack.push(Math.fround(stack.pop() >>> 0)); break;
          case 0xb4: stack.push(bigIntToF32(stack.pop())); break;
          case 0xb5: stack.push(bigIntToF32(BigInt.asUintN(64, stack.pop()))); break;
          case 0xb6: stack.push(Math.fround(stack.pop())); break;
          case 0xb7: stack.push(stack.pop() | 0); break;
          case 0xb8: stack.push(stack.pop() >>> 0); break;
          case 0xb9: stack.push(Number(stack.pop())); break;
          case 0xba: stack.push(Number(BigInt.asUintN(64, stack.pop()))); break;
          case 0xbb: /* f64.promote_f32: already a JS Number */ break;
          case 0xbc: stack.push(i32ReinterpretF32(stack.pop())); break;
          case 0xbd: stack.push(i64ReinterpretF64(stack.pop())); break;
          case 0xbe: stack.push(f32ReinterpretI32(stack.pop())); break;
          case 0xbf: stack.push(f64ReinterpretI64(stack.pop())); break;

          // ---- Sign-extension ops (0xC0-0xC4) ----
          case 0xc0: stack.push((stack.pop() << 24) >> 24); break;
          case 0xc1: stack.push((stack.pop() << 16) >> 16); break;
          case 0xc2: stack.push(BigInt.asIntN(8, stack.pop())); break;
          case 0xc3: stack.push(BigInt.asIntN(16, stack.pop())); break;
          case 0xc4: stack.push(BigInt.asIntN(32, stack.pop())); break;

          // ---- 0xFC prefixed ops (saturating trunc + bulk memory) ----
          case 0xfc: {
            const sub = inst.sub;
            if (sub === 0x00) stack.push(truncSatFtoI32S(stack.pop()));
            else if (sub === 0x01) stack.push(truncSatFtoI32U(stack.pop()));
            else if (sub === 0x02) stack.push(truncSatFtoI32S(stack.pop()));
            else if (sub === 0x03) stack.push(truncSatFtoI32U(stack.pop()));
            else if (sub === 0x04) stack.push(truncSatFtoI64S(stack.pop()));
            else if (sub === 0x05) stack.push(truncSatFtoI64U(stack.pop()));
            else if (sub === 0x06) stack.push(truncSatFtoI64S(stack.pop()));
            else if (sub === 0x07) stack.push(truncSatFtoI64U(stack.pop()));
            else if (sub === 0x08) {
              // memory.init
              ensureMemoryViews();
              const n = stack.pop() >>> 0;
              const src = stack.pop() >>> 0;
              const dst = stack.pop() >>> 0;
              const seg = runtimeDataSegments[inst.a];
              const segBytes = seg && !seg.dropped ? seg.bytes : new Uint8Array(0);
              if (src + n > segBytes.length || dst + n > memU8.length) {
                throw new WasmTrapError("memory_oob", "memory.init out of bounds");
              }
              const bulkCost = Math.ceil(n / 64);
              if (bulkCost > 0) {
                fuelRemaining -= bulkCost;
                if (fuelRemaining <= 0) {
                  throw new WasmTrapError("fuel_exhausted", "WASM interpreter fuel budget exhausted");
                }
              }
              if (n > 0) {
                memU8.set(segBytes.subarray(src, src + n), dst);
              }
            } else if (sub === 0x09) {
              // data.drop
              const seg = runtimeDataSegments[inst.a];
              if (seg) seg.dropped = true;
            } else if (sub === 0x0a) {
              // memory.copy
              ensureMemoryViews();
              const n = stack.pop() >>> 0;
              const src = stack.pop() >>> 0;
              const dst = stack.pop() >>> 0;
              if (src + n > memU8.length || dst + n > memU8.length) {
                throw new WasmTrapError("memory_oob", "memory.copy out of bounds");
              }
              const bulkCost = Math.ceil(n / 64);
              if (bulkCost > 0) {
                fuelRemaining -= bulkCost;
                if (fuelRemaining <= 0) {
                  throw new WasmTrapError("fuel_exhausted", "WASM interpreter fuel budget exhausted");
                }
              }
              if (n > 0) {
                memU8.copyWithin(dst, src, src + n);
              }
            } else if (sub === 0x0b) {
              // memory.fill
              ensureMemoryViews();
              const n = stack.pop() >>> 0;
              const val = stack.pop() & 0xff;
              const dst = stack.pop() >>> 0;
              if (dst + n > memU8.length) {
                throw new WasmTrapError("memory_oob", "memory.fill out of bounds");
              }
              const bulkCost = Math.ceil(n / 64);
              if (bulkCost > 0) {
                fuelRemaining -= bulkCost;
                if (fuelRemaining <= 0) {
                  throw new WasmTrapError("fuel_exhausted", "WASM interpreter fuel budget exhausted");
                }
              }
              if (n > 0) {
                memU8.fill(val, dst, dst + n);
              }
            } else {
              throw new WasmTrapError("unsupported_opcode", `unsupported 0xFC sub-opcode ${sub}`);
            }
            break;
          }

          default:
            throw new WasmTrapError("unsupported_opcode", `unsupported opcode 0x${op.toString(16)}`);
        }
      }

      if (sig.results.length === 0) return [];
      if (sig.results.length === 1) return [stack.pop()];
      return stack.slice(stack.length - sig.results.length);
    } finally {
      callDepth -= 1;
      activeLocalSlots -= frameLocalCount;
    }
  }

  function makeExportedFunc(funcIdx) {
    const fnEntry = funcs[funcIdx];
    const sig = mod.types[fnEntry.typeIdx];
    return function wasmExportedFunction(...rawArgs) {
      const isTopLevel = callDepth === 0;
      if (isTopLevel && resetFuelPerCall) {
        currentFuelBudget = fuelPerCall;
        fuelRemaining = fuelPerCall;
      } else if (!resetFuelPerCall && fuelRemaining <= 0) {
        throw new WasmTrapError("fuel_exhausted", "WASM interpreter fuel budget exhausted");
      }
      const coerced = new Array(sig.params.length);
      for (let i = 0; i < sig.params.length; i++) {
        coerced[i] = coerceJsToWasm(rawArgs[i] ?? 0, sig.params[i]);
      }
      const res = invokeFunc(funcIdx, coerced);
      if (res.length === 0) return undefined;
      if (res.length === 1) return res[0];
      return res;
    };
  }

  // 6. Build exports object
  const exportsObj = Object.create(null);
  for (const exp of mod.exports) {
    if (exp.kind === "function") {
      if (exp.index >= funcs.length) {
        throw new WasmLinkError(`export function index ${exp.index} out of bounds`);
      }
      exportsObj[exp.name] = makeExportedFunc(exp.index);
    } else if (exp.kind === "memory") {
      if (exp.index >= memories.length) {
        throw new WasmLinkError(`export memory index ${exp.index} out of bounds`);
      }
      exportsObj[exp.name] = memories[exp.index];
    } else if (exp.kind === "table") {
      if (exp.index >= tables.length) {
        throw new WasmLinkError(`export table index ${exp.index} out of bounds`);
      }
      const tbl = tables[exp.index];
      exportsObj[exp.name] = {
        get length() {
          return tbl.elems.length;
        },
        get(idx) {
          const i = idx >>> 0;
          if (i >= tbl.elems.length) throw new RangeError("table index out of bounds");
          const fIdx = tbl.elems[i];
          return fIdx >= 0 ? makeExportedFunc(fIdx) : null;
        },
      };
    } else if (exp.kind === "global") {
      if (exp.index >= globals.length) {
        throw new WasmLinkError(`export global index ${exp.index} out of bounds`);
      }
      const g = globals[exp.index];
      exportsObj[exp.name] = {
        get value() {
          return g.external ? coerceJsToWasm(g.external.value, g.valType) : g.value;
        },
        set value(v) {
          if (!g.mutable) {
            throw new TypeError("cannot mutate immutable WASM global");
          }
          const coerced = coerceJsToWasm(v, g.valType);
          g.value = coerced;
          if (g.external) g.external.value = coerced;
        },
      };
    }
  }

  // 7. Run Start function if declared
  if (mod.startFuncIdx !== null) {
    if (mod.startFuncIdx >= funcs.length) {
      throw new WasmLinkError(`start function index ${mod.startFuncIdx} out of bounds`);
    }
    currentFuelBudget = fuelPerCall;
    fuelRemaining = fuelPerCall;
    invokeFunc(mod.startFuncIdx, []);
  }

  return {
    instance: { exports: exportsObj },
    getFuelUsed: () => Number.isFinite(currentFuelBudget) ? currentFuelBudget - fuelRemaining : null,
    getFuelRemaining: () => fuelRemaining,
    resetFuel: (amount) => {
      const next = amount ?? fuelPerCall;
      currentFuelBudget = next;
      fuelRemaining = next;
    },
    memory: primaryMemory,
  };
}
