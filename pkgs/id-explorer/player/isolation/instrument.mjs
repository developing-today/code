// Restricted importless roc-web-wasm/v1 profile. Validate the *original*
// before adding private globals. No previously valid guest instruction or
// export can then refer to the counter or its scratch slots.
const i = 0x7f, j = 0x7e;
const required = new Map(Object.entries({
  web_abi_version: [[], [i]], web_alloc: [[i], [i]], web_free: [[i,i], []],
  web_init: [[j], [i]], web_update: [[i,i,i,i], [i]], web_view: [[i], [i]],
  web_layout: [[i,j,j], [i]], web_records: [[i], [i]], web_wants: [[i], [i]],
  web_snapshot: [[i], [i]], web_restore: [[i,i], [i]], web_out_len: [[], [i]],
}));
const diagnostics = new Set(["web_error_ptr", "web_error_len"]);
const utf8 = new TextEncoder();
const names = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

export class Refusal extends Error {
  constructor(code) { super(code); this.code = code; }
}
export function check(ok, code = "profile") {
  if (!ok) throw new Refusal(code);
}

function u32(n) {
  const result = [];
  while (n >= 128) { result.push(128 | (n & 127)); n >>>= 7; }
  result.push(n);
  return result;
}

class Reader {
  at = 0;
  constructor(bytes) { this.bytes = bytes; }
  get left() { return this.bytes.length - this.at; }
  byte() { check(this.left > 0); return this.bytes[this.at++]; }
  take(n) {
    check(n <= this.left);
    const start = this.at;
    this.at += n;
    return this.bytes.subarray(start, this.at);
  }
  uint() {
    let value = 0;
    for (let shift = 0; shift <= 28; shift += 7) {
      const byte = this.byte();
      if (shift === 28) check(byte <= 15);
      value += (byte & 127) * 2 ** shift;
      if (byte < 128) return value;
    }
    throw new Refusal("profile");
  }
  skipSigned(max) {
    for (let n = 0; n < max; n++) if (this.byte() < 128) return;
    throw new Refusal("profile");
  }
  vector() { return this.take(this.uint()); }
}

// Avoid per-instruction arrays of chunks and limit expansion on dense code.
class Writer {
  length = 0;
  constructor(cap) { this.cap = cap; this.bytes = new Uint8Array(Math.min(cap, 4096)); }
  put(...parts) {
    for (const part of parts) {
      const end = this.length + part.length;
      check(end <= this.cap, "size");
      if (end > this.bytes.length) {
        const next = new Uint8Array(Math.min(this.cap, Math.max(end, this.bytes.length * 2)));
        next.set(this.bytes);
        this.bytes = next;
      }
      this.bytes.set(part, this.length);
      this.length = end;
    }
  }
  vector(bytes) { this.put(u32(bytes.length), bytes); }
  view() { return this.bytes.subarray(0, this.length); }
}

function limits(r, ceiling, reason) {
  const flags = r.uint();
  check(flags === 0 || flags === 1); // no shared memory or memory64
  const min = r.uint();
  const max = flags ? Math.min(ceiling, r.uint()) : ceiling;
  check(min <= max, reason);
  return [1, ...u32(min), ...u32(max)];
}

function signatures(r) {
  const count = r.uint();
  check(count <= 65536);
  const result = [];
  for (let n = 0; n < count; ++n) {
    check(r.byte() === 0x60);
    const params = r.vector(), results = r.vector();
    check(params.length <= 128 && results.length <= 16);
    result.push([params, results]);
  }
  return result;
}

function abi(r, types, functions, out, fuel) {
  const count = r.uint(), missing = new Set(required.keys());
  // Current Roc/LLD emits these three globals around any app-specific
  // globals. Verify the complete layout in the original index space, then
  // keep all three private. They are not part of the guest web ABI.
  const stack = new Map([
    ["__stack_pointer", 0], ["__stack_low", fuel - 2], ["__stack_high", fuel - 1],
  ]);
  const kept = [];
  missing.add("memory");
  check(count <= required.size + diagnostics.size + 1 + stack.size, "abi");
  for (let n = 0; n < count; ++n) {
    const start = r.at;
    const name = names.decode(r.vector()), kind = r.byte(), index = r.uint();
    if (stack.has(name)) {
      check(kind === 3 && fuel >= 3 && index === stack.get(name), "abi");
      stack.delete(name);
      continue;
    }
    if (name === "memory") check(kind === 2 && index === 0, "abi");
    else {
      const expected = diagnostics.has(name) ? [[],[i]] : required.get(name);
      const actual = types[functions[index]];
      check(kind === 0 && expected && actual && expected.every((list, k) =>
        list.length === actual[k].length && list.every((t, l) => t === actual[k][l])), "abi");
    }
    missing.delete(name);
    kept.push(r.bytes.subarray(start, r.at));
  }
  check(!missing.size && (stack.size === 0 || stack.size === 3), "abi");
  out.put(u32(kept.length + 2), ...kept);
  for (const [name, index] of [["_id_fuel", fuel], ["_id_oom", fuel + 1]]) {
    out.vector(utf8.encode(name));
    out.put([3], u32(index));
  }
}

// The Roc compiler vectorizes fixed-size copies and integer operations in
// owned browser builds. Only accept the observed encodings. The engine
// checks lane bounds, alignments and types. Never scan literal or shuffle
// bytes as instructions, even when they resemble a branch or a loop.
const vectorOps = new Set([
  // No immediates. Each operation consumes one instruction of fuel.
  0x0e, // i8x16.swizzle, distinct from shuffle with 16 immediate bytes
  0x0f, 0x10, 0x11, 0x12, // integer splats
  0x23, 0x24, 0x25, 0x26, 0x28, 0x2c, 0x37, 0x38, 0x39, 0x3a, 0x3b, // byte and word comparisons
  0x4d, 0x4e, 0x4f, 0x50, 0x51, 0x52, 0x53, // vector logic and any_true
  0x63, 0x64, 0x66, 0x6b, 0x6c, 0x6d, 0x6e, 0x71, 0x73, 0x77, 0x79, // byte operations
  0x83, 0x84, 0x86, 0x87, 0x89, 0x8b, 0x8c, 0x8d, 0x8e, 0x97, // i16x8
  0xa3, 0xa4, 0xa7, 0xa9, 0xab, 0xac, 0xad, 0xae, 0xb1, 0xb5, // i32x4 including Launchpad subtraction
  0xc0, 0xc1, 0xc4, // i64x2 abs, neg, bitmask
  0xc7, 0xc9, 0xcb, 0xcc, 0xcd, 0xce, 0xd1, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, // i64x2
]);
const memoryLane = new Set([0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x5b]);
function vectorInstruction(r) {
  const sub = r.uint();
  if (sub === 0x0c || sub === 0x0d) r.take(16);
  else if ([0x16, 0x17, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e].includes(sub)) r.byte();
  else if (memoryLane.has(sub) || [0, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x5c, 0x5d].includes(sub)) {
    check(r.uint() < 64);
    r.uint();
    if (memoryLane.has(sub)) r.byte();
  } else check(vectorOps.has(sub));
}

// Consume exactly one instruction, or reject features outside our decoder.
// No exceptions, tail calls, relaxed SIMD, threads or table mutation.
function instruction(r, op) {
  if (op >= 2 && op <= 4) r.skipSigned(5);
  else if (op === 0x0c || op === 0x0d || op === 0x10 || (op >= 0x20 && op <= 0x24)) r.uint();
  else if (op === 0x0e) {
    const count = r.uint();
    check(count <= 65536);
    for (let n = 0; n <= count; ++n) r.uint();
  } else if (op === 0x11) { r.uint(); r.uint(); }
  else if (op === 0x1c) check(r.vector().length === 1);
  else if (op >= 0x28 && op <= 0x3e) { check(r.uint() < 64); r.uint(); }
  else if (op === 0x3f || op === 0x40) check(r.byte() === 0);
  else if (op === 0x41 || op === 0x42) r.skipSigned(op === 0x41 ? 5 : 10);
  else if (op === 0x43 || op === 0x44) r.take(op === 0x43 ? 4 : 8);
  else if (op === 0xfd) vectorInstruction(r);
  else if (op === 0xfc) {
    const sub = r.uint();
    check(sub <= 11);
    if (sub === 8 || sub === 9) r.uint();
    if (sub === 10) check(r.byte() === 0);
    if (sub === 8 || sub === 10 || sub === 11) {
      check(r.byte() === 0);
      return true;
    }
  } else check(op === 0 || op === 1 || op === 5 || op === 0x0b || op === 0x0f ||
    op === 0x1a || op === 0x1b || (op >= 0x45 && op <= 0xc4));
  return false;
}

function instrumentBody(r, fuel, cap) {
  const out = new Writer(cap);
  let locals = 0, controls = 0;
  for (let n = r.uint(); n > 0; --n) {
    locals += r.uint();
    check(locals <= 50000 && [0x7f,0x7e,0x7d,0x7c,0x7b].includes(r.byte()));
  }
  out.put(r.bytes.subarray(0, r.at));
  // Count every block in the function that the browser will compile,
  // including the failure check we insert after each memory.grow.
  function countBlocks(n) {
    controls += n;
    check(controls * (locals + 1) <= 12_000_000, "size");
  }
  const get = [0x23, ...u32(fuel)], set = [0x24, ...u32(fuel)];
  const save = [0x24, ...u32(fuel + 2)], load = [0x23, ...u32(fuel + 2)];
  // Record the new balance before testing it so a trap reports fuel.
  // i32.div_u(1, balance >= 0) traps exactly on overdraft. Dropping the
  // quotient leaves the guest stack unchanged. This avoids introducing
  // thousands of extra structured control blocks into large functions.
  const debit = [
    0x7d, ...set,                         // i64.sub, global.set
    0x41,1, ...get, 0x42,0,0x59,          // 1, balance, 0, i64.ge_s
    0x6e,0x1a,                            // i32.div_u, drop
  ];
  let start = r.at, cost = 0;
  while (r.left) {
    const at = r.at, op = r.byte(), bulk = instruction(r, op);
    if (op >= 2 && op <= 4) countBlocks(1);
    ++cost;
    // Split at control flow, including ELSE/END and loop headers. Branches
    // always land at the next debit. A single cost fits signed LEB in one byte.
    if (op <= 0x11 || bulk || op === 0x40 || cost === 63) {
      if (op === 0x40) countBlocks(1);
      out.put(get, [0x42, cost], debit, r.bytes.subarray(start, at));
      if (bulk || op === 0x40) {
        // Charge memory.copy/fill/init by bytes, grow by pages × 65536.
        out.put(save, get, load, [0xad]); // i64.extend_i32_u
        if (op === 0x40) out.put([0x42,16,0x86]); // i64.shl
        out.put(debit, load);
      }
      out.put(r.bytes.subarray(at, r.at));
      if (op === 0x40) {
        // Convert a failed grow into an immediate terminal refusal.
        out.put(save, load, [0x41,0x7f,0x46,0x04,0x40,0x41,1,0x24],
          u32(fuel + 1), [0x00,0x0b], load);
      }
      cost = 0;
      start = r.at;
    }
  }
  check(cost === 0);
  return out.view();
}

export function instrument(bytes, pages) {
  check(Number.isSafeInteger(pages) && pages > 0 && pages <= 65536, "memory");
  check(WebAssembly.validate(bytes), "invalid_wasm");
  const r = new Reader(bytes);
  const cap = Math.min(96 << 20, 4096 + 24 * bytes.length);
  const result = new Writer(cap);
  result.put(r.take(8));
  let types = [], functions = [], fuel = 0, globals = false, exports = false;
  function addGlobals(existing, count) {
    fuel = count;
    const out = new Writer(cap);
    out.put(u32(count + 3), existing,
      [j,1,0x42,0,0x0b, i,1,0x41,0,0x0b, i,1,0x41,0,0x0b]);
    result.put([6]);
    result.vector(out.view());
    globals = true;
  }
  while (r.left) {
    const id = r.byte(), section = new Reader(r.vector()), out = new Writer(cap);
    if (id === 0) continue;
    if (id === 1) types = signatures(section);
    else if (id === 2) check(section.uint() === 0, "imports");
    else if (id === 3) {
      const count = section.uint();
      check(count <= 100000, "size");
      functions = Array.from({ length: count }, () => section.uint());
    } else if (id === 4) {
      check(section.uint() === 1 && section.byte() === 0x70);
      out.put([1,0x70], limits(section, 65536, "memory"));
    } else if (id === 5) {
      check(section.uint() === 1, "memory");
      out.put([1], limits(section, pages, "memory"));
    } else if (id === 6) {
      const count = section.uint();
      check(count <= 65536, "size");
      addGlobals(section.take(section.left), count);
      continue;
    } else if (id === 7) {
      if (!globals) addGlobals([], 0);
      abi(section, types, functions, out, fuel);
      exports = true;
    } else if (id === 8) throw new Refusal("start");
    else if (id === 10) {
      const count = section.uint();
      out.put(u32(count));
      for (let n = 0; n < count; ++n)
        out.vector(instrumentBody(new Reader(section.vector()), fuel, cap - out.length));
    } else {
      check(id === 9 || id === 11 || id === 12);
      section.take(section.left);
    }
    check(!section.left);
    result.put([id]);
    result.vector(out.length ? out.view() : section.bytes);
  }
  check(exports, "abi");
  check(WebAssembly.validate(result.view()), "instrumentation");
  return result.view();
}
