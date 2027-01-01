// Pure-JS WebAssembly binary builder producing an import-free wasm32 module
// implementing the complete roc-web-wasm ABI v1 (web_* exports, linear memory,
// deterministic u64 seed init, UTF-8 input accumulation, snapshot/restore, JSON view/records).

function uleb(n) {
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

function sleb(n) {
  const out = [];
  let v = n | 0;
  let more = true;
  while (more) {
    let b = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) more = false;
    else b |= 0x80;
    out.push(b);
  }
  return out;
}

const strBytes = (s) => Array.from(new TextEncoder().encode(s));
const withLen = (bytes) => [...uleb(bytes.length), ...bytes];
const locals = (count) => (count === 0 ? [0] : [1, ...uleb(count), T.i32]);
const section = (id, payload) => [id, ...withLen(payload)];

const OP = {
  unreachable: 0x00,
  block: 0x02,
  loop: 0x03,
  end: 0x0b,
  br: 0x0c,
  br_if: 0x0d,
  ret: 0x0f,
  call: 0x10,
  local_get: 0x20,
  local_set: 0x21,
  local_tee: 0x22,
  i32_load: 0x28,
  i32_load8_u: 0x2d,
  i32_store: 0x36,
  i32_store8: 0x3a,
  i32_const: 0x41,
  i32_eqz: 0x45,
  i32_eq: 0x46,
  i32_ne: 0x47,
  i32_lt_u: 0x49,
  i32_gt_u: 0x4b,
  i32_ge_u: 0x4f,
  i64_const: 0x42,
  i64_shr_u: 0x88,
  i32_wrap_i64: 0xa7,
  i32_add: 0x6a,
  i32_sub: 0x6b,
  i32_mul: 0x6c,
  i32_div_u: 0x6e,
  i32_rem_u: 0x70,
  i32_and: 0x71,
  i32_or: 0x72,
  i32_xor: 0x73,
};
const T = { i32: 0x7f, i64: 0x7e, void: 0x40 };

const i32c = (v) => [OP.i32_const, ...sleb(v)];
const localGet = (i) => [OP.local_get, ...uleb(i)];
const localSet = (i) => [OP.local_set, ...uleb(i)];
const localTee = (i) => [OP.local_tee, ...uleb(i)];
const load32 = (addr) => [...i32c(addr), OP.i32_load, 0x02, 0x00];
const store32 = (addr, valOps) => [...i32c(addr), ...valOps, OP.i32_store, 0x02, 0x00];
const store8At = (ptrOps, valOps) => [...ptrOps, ...valOps, OP.i32_store8, 0x00, 0x00];

// Memory layout:
// 0: seedLo, 4: seedHi, 8: acc, 12: steps, 16: lastSeat, 20: outLen, 24: heapPtr
// 64..192: static string wants ("{\"subscribe\":[\"time.tick:50\"]}")
// 256..512: error diag
// 1024..2047: dynamic output buffer
// 4096..: bump allocator
export function buildSyntheticRocWasmBytes(extraRecords = {}, fixture = {}) {
  const wantsStr = fixture.wants ?? '{"subscribe":["time.tick:50"]}';
  const viewPrefix = '{"kind":"text","text":"acc=';
  const viewMid = ' steps=';
  const viewSuffix = '"}';
  const recPrefix = '{"acc":';
  const recMid1 = ',"steps":';
  const recMid2 = ',"seat":';
  const recEnd = Object.keys(extraRecords).length ? "," + JSON.stringify(extraRecords).slice(1) : "}";
  const snapPrefix = "IDW1:";

  const segs = [];
  let addr = 64;
  const place = (str) => {
    const b = strBytes(str);
    const start = addr;
    segs.push({ start, bytes: b });
    addr += b.length;
    return { start, len: b.length };
  };
  const sWants = place(wantsStr);
  const afterUpdate = fixture.afterUpdateWants && place(fixture.afterUpdateWants);
  const afterPermission = fixture.afterPermissionWants && place(fixture.afterPermissionWants);
  const sView1 = place(viewPrefix);
  const sView2 = place(viewMid);
  const sView3 = place(viewSuffix);
  const sRec1 = place(recPrefix);
  const sRec2 = place(recMid1);
  const sRec3 = place(recMid2);
  const sRec4 = place(recEnd);
  const sSnap = place(snapPrefix);
  const sLayout = place("roc-layout");

  const types = [
    [[], [T.i32]], // 0: () -> i32
    [[T.i32], [T.i32]], // 1: (i32) -> i32
    [[T.i32, T.i32], []], // 2: (i32, i32) -> ()
    [[T.i64], [T.i32]], // 3: (i64) -> i32
    [[T.i32, T.i32, T.i32, T.i32], [T.i32]], // 4: (i32,i32,i32,i32) -> i32
    [[T.i32, T.i64, T.i64], [T.i32]], // 5: (i32,i64,i64) -> i32
    [[T.i32, T.i32], [T.i32]], // 6: (i32, i32) -> i32
    [[T.i32, T.i32, T.i32], [T.i32]], // 7: (dst, src, len) -> dst+len
  ];

  // Helper indices:
  // 0: fn write_bytes(dst, src, len) -> new_dst (type 7)
  // 1: fn write_u32(dst, val) -> new_dst (type 6)
  // 2..15: exported web_* fns
  const FN_WRITE_BYTES = 0;
  const FN_WRITE_U32 = 1;

  // fn 0: write_bytes(dst=0, src=1, len=2) -> new_dst; local i=3
  const fnWriteBytes = [
    ...locals(1),
    ...i32c(0),
    ...localSet(3),
    OP.block, T.void,
    OP.loop, T.void,
    ...localGet(3), ...localGet(2), OP.i32_ge_u, OP.br_if, 1,
    ...store8At(
      [...localGet(0), ...localGet(3), OP.i32_add],
      [...localGet(1), ...localGet(3), OP.i32_add, OP.i32_load8_u, 0x00, 0x00],
    ),
    ...localGet(3), ...i32c(1), OP.i32_add, ...localSet(3),
    OP.br, 0,
    OP.end,
    OP.end,
    ...localGet(0), ...localGet(2), OP.i32_add,
    OP.end,
  ];

  // fn 1: write_u32(dst=0, val=1) -> new_dst; locals: tmp=2, count=3, rev=4 (store reversed digits at 2048+count)
  const fnWriteU32 = [
    ...withLen([3, T.i32]),
    // if val === 0: write '0', return dst + 1
    ...localGet(1), OP.i32_eqz,
    OP.block, T.void,
    ...localGet(1), OP.i32_ne ? [] : [], // skip
    OP.end,
  ];
  // Clean unpadded decimal writer using scratch [2048..2063]
  const fnWriteU32Clean = [
    ...locals(3),
    // local 2 = n, local 3 = len, local 4 = i
    ...localGet(1), ...localSet(2),
    ...i32c(0), ...localSet(3),
    OP.block, T.void,
    OP.loop, T.void,
    // scratch[len] = '0' + (n % 10)
    ...store8At(
      [...i32c(2048), ...localGet(3), OP.i32_add],
      [...localGet(2), ...i32c(10), OP.i32_rem_u, ...i32c(48), OP.i32_add],
    ),
    ...localGet(3), ...i32c(1), OP.i32_add, ...localSet(3),
    ...localGet(2), ...i32c(10), OP.i32_div_u, ...localTee(2),
    OP.i32_eqz, OP.br_if, 1,
    OP.br, 0,
    OP.end,
    OP.end,
    // copy reversed into dst
    ...i32c(0), ...localSet(4),
    OP.block, T.void,
    OP.loop, T.void,
    ...localGet(4), ...localGet(3), OP.i32_ge_u, OP.br_if, 1,
    ...store8At(
      [...localGet(0), ...localGet(4), OP.i32_add],
      [...i32c(2048), ...localGet(3), ...localGet(4), OP.i32_sub, ...i32c(1), OP.i32_sub, OP.i32_add, OP.i32_load8_u, 0x00, 0x00],
    ),
    ...localGet(4), ...i32c(1), OP.i32_add, ...localSet(4),
    OP.br, 0,
    OP.end,
    OP.end,
    ...localGet(0), ...localGet(3), OP.i32_add,
    OP.end,
  ];
  void fnWriteU32;

  // 2: web_abi_version() -> 1
  const fnAbiVersion = [...locals(0), ...i32c(fixture.version ?? 1), OP.end];

  // 3: web_alloc(len=0) -> ptr
  const fnAlloc = [
    ...locals(1), // local 1 = ptr
    ...load32(24), ...localSet(1),
    OP.block, T.void,
    ...localGet(1), ...i32c(4096), OP.i32_ge_u, OP.br_if, 0,
    ...i32c(4096), ...localSet(1),
    OP.end,
    ...store32(24, [...localGet(1), ...localGet(0), OP.i32_add, ...i32c(7), OP.i32_add, ...i32c(-8), OP.i32_and]),
    ...localGet(1),
    OP.end,
  ];

  // 4: web_free(ptr, len) -> ()
  // Sequential host events may reuse their input allocation after web_update.
  const fnFree = [...locals(0), ...(fixture.reuseInput ? store32(24, localGet(0)) : []), OP.end];

  // 5: web_init(seed: i64 = 0) -> model (1)
  const fnInit = [
    ...locals(0),
    ...store32(0, [...localGet(0), OP.i32_wrap_i64]),
    ...store32(4, [...localGet(0), OP.i64_const, ...sleb(32), OP.i64_shr_u, OP.i32_wrap_i64]),
    ...store32(8, [...load32(0), ...load32(4), OP.i32_xor, ...i32c(0x0fffffff), OP.i32_and]),
    ...store32(12, i32c(0)),
    ...store32(16, i32c(0)),
    ...store32(24, i32c(4096)),
    ...i32c(1),
    OP.end,
  ];

  // 6: web_update(model=0, seat=1, ptr=2, len=3) -> model (1)
  // locals: i=4, acc=5
  const fnUpdate = [
    ...locals(2),
    ...load32(8), ...localSet(5),
    ...i32c(0), ...localSet(4),
    OP.block, T.void,
    OP.loop, T.void,
    ...localGet(4), ...localGet(3), OP.i32_ge_u, OP.br_if, 1,
    // acc = ((acc * 31) ^ byte ^ seat) & 0x0fffffff
    ...localGet(5), ...i32c(31), OP.i32_mul,
    ...localGet(2), ...localGet(4), OP.i32_add, OP.i32_load8_u, 0x00, 0x00,
    OP.i32_xor,
    ...localGet(1), OP.i32_xor,
    ...i32c(0x0fffffff), OP.i32_and,
    ...localSet(5),
    ...localGet(4), ...i32c(1), OP.i32_add, ...localSet(4),
    OP.br, 0,
    OP.end,
    OP.end,
    ...store32(8, localGet(5)),
    ...store32(12, [...load32(12), ...i32c(1), OP.i32_add]),
    ...store32(16, localGet(1)),
    ...localGet(0),
    OP.end,
  ];

  // 7: web_view(model=0) -> 1024; sets outLen
  const fnView = [
    ...locals(1), // p=1
    ...i32c(1024), ...i32c(sView1.start), ...i32c(sView1.len), OP.call, FN_WRITE_BYTES,
    ...load32(8), OP.call, FN_WRITE_U32,
    ...i32c(sView2.start), ...i32c(sView2.len), OP.call, FN_WRITE_BYTES,
    ...load32(12), OP.call, FN_WRITE_U32,
    ...i32c(sView3.start), ...i32c(sView3.len), OP.call, FN_WRITE_BYTES,
    ...localSet(1),
    ...store32(20, [...localGet(1), ...i32c(1024), OP.i32_sub]),
    ...i32c(1024),
    OP.end,
  ];

  // 8: web_layout(model=0, w=1, h=2) -> sLayout.start
  const fnLayout = [
    ...locals(0),
    ...store32(20, i32c(sLayout.len)),
    ...i32c(sLayout.start),
    OP.end,
  ];

  // 9: web_records(model=0) -> 1024
  const fnRecords = [
    ...locals(1),
    ...i32c(1024), ...i32c(sRec1.start), ...i32c(sRec1.len), OP.call, FN_WRITE_BYTES,
    ...load32(8), OP.call, FN_WRITE_U32,
    ...i32c(sRec2.start), ...i32c(sRec2.len), OP.call, FN_WRITE_BYTES,
    ...load32(12), OP.call, FN_WRITE_U32,
    ...i32c(sRec3.start), ...i32c(sRec3.len), OP.call, FN_WRITE_BYTES,
    ...load32(16), OP.call, FN_WRITE_U32,
    ...i32c(sRec4.start), ...i32c(sRec4.len), OP.call, FN_WRITE_BYTES,
    ...localSet(1),
    ...store32(20, [...localGet(1), ...i32c(1024), OP.i32_sub]),
    ...i32c(1024),
    OP.end,
  ];

  // 10: web_wants(model=0) -> sWants.start
  const fnWants = [
    ...locals(0),
    // An optional second transition lets an app first play its unprivileged
    // demo, then ask for permission and act only after the host callback.
    ...(afterPermission ? [
      OP.block, T.void,
      ...load32(12), ...i32c((fixture.wantsAfterSteps ?? 1) + 1), OP.i32_lt_u,
      OP.br_if, 0,
      ...store32(20, i32c(afterPermission.len)),
      ...i32c(afterPermission.start), OP.ret,
      OP.end,
    ] : []),
    ...(afterUpdate ? [
      OP.block, T.void,
      ...load32(12), ...(fixture.wantsAfterSteps ? [...i32c(fixture.wantsAfterSteps), OP.i32_lt_u] : [OP.i32_eqz]),
      OP.br_if, 0,
      ...store32(20, i32c(afterUpdate.len)),
      ...i32c(afterUpdate.start), OP.ret,
      OP.end,
    ] : []),
    ...store32(20, i32c(sWants.len)),
    ...i32c(sWants.start),
    OP.end,
  ];

  // 11: web_snapshot(model=0) -> 1024 ("IDW1:<seedLo>:<acc>:<steps>:<seat>")
  const fnSnapshot = [
    ...locals(1),
    ...i32c(1024), ...i32c(sSnap.start), ...i32c(sSnap.len), OP.call, FN_WRITE_BYTES,
    ...load32(0), OP.call, FN_WRITE_U32,
    ...localTee(1), ...i32c(58), OP.i32_store8, 0x00, 0x00,
    ...localGet(1), ...i32c(1), OP.i32_add, ...load32(8), OP.call, FN_WRITE_U32,
    ...localTee(1), ...i32c(58), OP.i32_store8, 0x00, 0x00,
    ...localGet(1), ...i32c(1), OP.i32_add, ...load32(12), OP.call, FN_WRITE_U32,
    ...localTee(1), ...i32c(58), OP.i32_store8, 0x00, 0x00,
    ...localGet(1), ...i32c(1), OP.i32_add, ...load32(16), OP.call, FN_WRITE_U32,
    ...localSet(1),
    ...store32(20, [...localGet(1), ...i32c(1024), OP.i32_sub]),
    ...i32c(1024),
    OP.end,
  ];

  // 12: web_restore(ptr=0, len=1) -> model (validates "IDW1:" prefix and restores seedLo:acc:steps:seat, or traps)
  // locals: idx=2, field=3, val=4, ch=5
  const fnRestore = [
    ...locals(4),
    // require len >= 12 and prefix "IDW1:"
    ...localGet(1), ...i32c(12), OP.i32_lt_u,
    OP.block, T.void,
    ...localGet(1), ...i32c(12), OP.i32_ge_u, OP.br_if, 0,
    OP.unreachable,
    OP.end,
    ...[0, 1, 2, 3, 4].flatMap((idx) => [
      OP.block, T.void,
      ...localGet(0), ...i32c(idx), OP.i32_add, OP.i32_load8_u, 0x00, 0x00,
      ...i32c("IDW1:".charCodeAt(idx)), OP.i32_eq, OP.br_if, 0,
      OP.unreachable,
      OP.end,
    ]),
    ...i32c(5), ...localSet(2),
    ...i32c(0), ...localSet(3),
    ...i32c(0), ...localSet(4),
    OP.block, T.void,
    OP.loop, T.void,
    ...localGet(2), ...localGet(1), OP.i32_ge_u, OP.br_if, 1,
    ...localGet(0), ...localGet(2), OP.i32_add, OP.i32_load8_u, 0x00, 0x00, ...localTee(5),
    ...i32c(58), OP.i32_eq, // ':'
    OP.block, T.void,
    ...localGet(5), ...i32c(58), OP.i32_ne, OP.br_if, 0,
    // store val in field * 4
    ...localGet(3), ...i32c(0), OP.i32_eq,
    OP.block, T.void,
    ...localGet(3), ...i32c(0), OP.i32_ne, OP.br_if, 0,
    ...store32(0, localGet(4)),
    OP.end,
    ...localGet(3), ...i32c(1), OP.i32_eq,
    OP.block, T.void,
    ...localGet(3), ...i32c(1), OP.i32_ne, OP.br_if, 0,
    ...store32(8, localGet(4)),
    OP.end,
    ...localGet(3), ...i32c(2), OP.i32_eq,
    OP.block, T.void,
    ...localGet(3), ...i32c(2), OP.i32_ne, OP.br_if, 0,
    ...store32(12, localGet(4)),
    OP.end,
    ...localGet(3), ...i32c(1), OP.i32_add, ...localSet(3),
    ...i32c(0), ...localSet(4),
    ...localGet(2), ...i32c(1), OP.i32_add, ...localSet(2),
    OP.br, 2,
    OP.end,
    // digit check
    OP.block, T.void,
    ...localGet(5), ...i32c(48), OP.i32_ge_u, OP.br_if, 0,
    OP.unreachable,
    OP.end,
    OP.block, T.void,
    ...localGet(5), ...i32c(57), ...i32c(1), OP.i32_add, OP.i32_lt_u, OP.br_if, 0,
    OP.unreachable,
    OP.end,
    ...localGet(4), ...i32c(10), OP.i32_mul, ...localGet(5), ...i32c(48), OP.i32_sub, OP.i32_add, ...localSet(4),
    ...localGet(2), ...i32c(1), OP.i32_add, ...localSet(2),
    OP.br, 0,
    OP.end,
    OP.end,
    ...store32(16, localGet(4)),
    ...i32c(1),
    OP.end,
  ];
  // Wait: check branches in fnRestore carefully - let's avoid nested branch bugs by keeping fnRestore super simple:
  // If we store seat directly at the end (field 3), let's verify branch depth:
  // `OP.block` around `ch === ':'`:
  // inside loop -> block(outer ':' skip): if ch != ':' br 0 -> lands after block!
  // inside that block, we had `br 2` -> 0 = `block(ch!==':')`, 1 = `loop`, 2 = `block(loop exit)`. Wait: `br 2` exits the LOOP instead of continuing! `br 1` continues the `loop`!
  // Good catch reviewing opcodes by hand! Let's replace fnRestore's branching with `OP.br 1` (continues the loop) AND drop unused `i32_eq` dead expressions!
  const fnRestoreFixed = [
    ...locals(4),
    OP.block, T.void,
    ...localGet(1), ...i32c(12), OP.i32_ge_u, OP.br_if, 0,
    OP.unreachable,
    OP.end,
    ...[0, 1, 2, 3, 4].flatMap((idx) => [
      OP.block, T.void,
      ...localGet(0), ...i32c(idx), OP.i32_add, OP.i32_load8_u, 0x00, 0x00,
      ...i32c("IDW1:".charCodeAt(idx)), OP.i32_eq, OP.br_if, 0,
      OP.unreachable,
      OP.end,
    ]),
    ...i32c(5), ...localSet(2),
    ...i32c(0), ...localSet(3),
    ...i32c(0), ...localSet(4),
    OP.block, T.void,
    OP.loop, T.void,
    ...localGet(2), ...localGet(1), OP.i32_ge_u, OP.br_if, 1,
    ...localGet(0), ...localGet(2), OP.i32_add, OP.i32_load8_u, 0x00, 0x00, ...localSet(5),
    OP.block, T.void, // block depth 0
    ...localGet(5), ...i32c(58), OP.i32_ne, OP.br_if, 0,
    OP.block, T.void,
    ...localGet(3), ...i32c(0), OP.i32_ne, OP.br_if, 0,
    ...store32(0, localGet(4)),
    OP.end,
    OP.block, T.void,
    ...localGet(3), ...i32c(1), OP.i32_ne, OP.br_if, 0,
    ...store32(8, localGet(4)),
    OP.end,
    OP.block, T.void,
    ...localGet(3), ...i32c(2), OP.i32_ne, OP.br_if, 0,
    ...store32(12, localGet(4)),
    OP.end,
    ...localGet(3), ...i32c(1), OP.i32_add, ...localSet(3),
    ...i32c(0), ...localSet(4),
    ...localGet(2), ...i32c(1), OP.i32_add, ...localSet(2),
    OP.br, 1, // continue loop (0 = this block, 1 = loop)
    OP.end,
    // digit >= '0' && digit <= '9'
    OP.block, T.void,
    ...localGet(5), ...i32c(48), OP.i32_ge_u, OP.br_if, 0,
    OP.unreachable,
    OP.end,
    OP.block, T.void,
    ...localGet(5), ...i32c(58), OP.i32_lt_u, OP.br_if, 0,
    OP.unreachable,
    OP.end,
    ...localGet(4), ...i32c(10), OP.i32_mul, ...localGet(5), ...i32c(48), OP.i32_sub, OP.i32_add, ...localSet(4),
    ...localGet(2), ...i32c(1), OP.i32_add, ...localSet(2),
    OP.br, 0,
    OP.end,
    OP.end,
    ...store32(16, localGet(4)),
    ...i32c(1),
    OP.end,
  ];
  void fnRestore;

  // 13: web_out_len() -> load32(20)
  const fnOutLen = [...locals(0), ...load32(20), OP.end];
  // 14: web_error_ptr() -> 256
  const fnErrPtr = [...locals(0), ...i32c(256), OP.end];
  // 15: web_error_len() -> 0
  const fnErrLen = [...locals(0), ...i32c(0), OP.end];

  const fnTypeIndices = [
    7, // 0: write_bytes
    6, // 1: write_u32
    0, // 2: web_abi_version
    1, // 3: web_alloc
    2, // 4: web_free
    3, // 5: web_init
    4, // 6: web_update
    1, // 7: web_view
    5, // 8: web_layout
    1, // 9: web_records
    1, // 10: web_wants
    1, // 11: web_snapshot
    6, // 12: web_restore
    0, // 13: web_out_len
    0, // 14: web_error_ptr
    0, // 15: web_error_len
  ];

  const bodies = [
    fnWriteBytes,
    fnWriteU32Clean,
    fnAbiVersion,
    fnAlloc,
    fnFree,
    fixture.initBody ?? fnInit,
    fnUpdate,
    fnView,
    fnLayout,
    fnRecords,
    fnWants,
    fnSnapshot,
    fnRestoreFixed,
    fnOutLen,
    fnErrPtr,
    fnErrLen,
  ];

  const exportList = [
    ["memory", 0x02, 0],
    ["web_abi_version", 0x00, 2],
    ["web_alloc", 0x00, 3],
    ["web_free", 0x00, 4],
    ["web_init", 0x00, 5],
    ["web_update", 0x00, 6],
    ["web_view", 0x00, 7],
    ["web_layout", 0x00, 8],
    ["web_records", 0x00, 9],
    ["web_wants", 0x00, 10],
    ["web_snapshot", 0x00, 11],
    ["web_restore", 0x00, 12],
    ["web_out_len", 0x00, 13],
    ["web_error_ptr", 0x00, 14],
    ["web_error_len", 0x00, 15],
    ...(fixture.stackExports ?? []),
  ];

  const typeSec = section(1, [
    ...uleb(types.length),
    ...types.flatMap(([params, results]) => [0x60, ...withLen(params), ...withLen(results)]),
  ]);
  const funcSec = section(3, [...uleb(fnTypeIndices.length), ...fnTypeIndices.flatMap(uleb)]);
  const memSec = section(5, [1, 0x00, ...uleb(1)]); // 1 memory, min 1 page
  const exportSec = section(7, [
    ...uleb(exportList.length),
    ...exportList.flatMap(([name, kind, idx]) => [...withLen(strBytes(name)), kind, ...uleb(idx)]),
  ]);
  const codeSec = section(10, [...uleb(bodies.length), ...bodies.flatMap(withLen)]);
  const dataSec = section(11, [
    ...uleb(segs.length),
    ...segs.flatMap((s) => [0x00, ...i32c(s.start), OP.end, ...withLen(s.bytes)]),
  ]);

  return new Uint8Array([
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
    ...typeSec,
    ...(fixture.importTable ? section(2, [1, 1, 97, 1, 98, 1, 0x70, 0, 1]) : []),
    ...funcSec,
    ...memSec,
    ...(fixture.stackExports ? section(6, [
      4, 0x7f, 1, ...i32c(65536), OP.end,
      0x7f, 1, ...i32c(42), OP.end, // app-specific global
      0x7f, 0, ...i32c(0), OP.end, 0x7f, 0, ...i32c(65536), OP.end,
    ]) : []),
    ...exportSec,
    ...codeSec,
    ...dataSec,
  ]);
}
