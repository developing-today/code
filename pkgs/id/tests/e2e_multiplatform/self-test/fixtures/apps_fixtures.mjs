import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { buildToolchainEnv } from '../../lib/targets.mjs';
import { startMockHttpServer } from '../../lib/probes/http.mjs';

// ---------------------------------------------------------------------------
// Module-level compilation cache (NEVER stored on sharedCtx!)
// ---------------------------------------------------------------------------
const WAT_COMPILE_CACHE = new Map();

export function compileWatCached(watSource) {
  let cached = WAT_COMPILE_CACHE.get(watSource);
  if (!cached) {
    const buf = execFileSync('wasm-tools', ['parse', '-'], {
      input: watSource,
      env: buildToolchainEnv(),
      maxBuffer: 16 * 1024 * 1024,
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    cached = new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
    WAT_COMPILE_CACHE.set(watSource, cached);
  }
  return new Uint8Array(cached);
}

// ---------------------------------------------------------------------------
// WAT Builder & Reusable Zero-Import Runtime Kernel (4 pages = 256 KiB)
// Layout:
//   0x00100..0x03FFF  Static data constants (DataPool)
//   0x04000..0x0FFFF  Guest application state (48 KiB)
//   0x10000..0x1FFFF  web_alloc / web_free scratch heap (64 KiB)
//   0x20000..0x37FFF  Output staging buffer (96 KiB)
//   0x38000..0x38FFF  Error diagnostic buffer
//   0x39000..0x39FFF  Scratch formatting/parsing buffers
// ---------------------------------------------------------------------------
function escapeWatBytes(buf) {
  let out = '';
  for (let i = 0; i < buf.length; i++) {
    const b = buf[i];
    if (b >= 0x20 && b <= 0x7e && b !== 0x22 && b !== 0x5c) {
      out += String.fromCharCode(b);
    } else {
      out += '\\' + b.toString(16).padStart(2, '0');
    }
  }
  return out;
}

class DataPool {
  constructor(startOffset = 0x00100) {
    this.offset = startOffset;
    this.entries = new Map();
    this.segments = [];
  }
  str(text) {
    if (this.entries.has(text)) return this.entries.get(text);
    const bytes = Buffer.from(text, 'utf8');
    const ptr = this.offset;
    const len = bytes.length;
    this.offset += len + 1;
    if (this.offset >= 0x03f80) {
      throw new Error(`DataPool overflow at 0x${this.offset.toString(16)}`);
    }
    const info = { ptr, len };
    this.entries.set(text, info);
    this.segments.push(`  (data (i32.const ${ptr}) "${escapeWatBytes(bytes)}")`);
    return info;
  }
  emitCopy(text) {
    const { ptr, len } = this.str(text);
    return `(call $out_copy (i32.const ${ptr}) (i32.const ${len}))`;
  }
  emitMemEq(srcPtrExpr, srcLenExpr, text) {
    const { ptr, len } = this.str(text);
    return `(call $mem_eq ${srcPtrExpr} ${srcLenExpr} (i32.const ${ptr}) (i32.const ${len}))`;
  }
  emitMemHas(srcPtrExpr, srcLenExpr, text) {
    const { ptr, len } = this.str(text);
    return `(i32.ge_s (call $mem_has ${srcPtrExpr} ${srcLenExpr} (i32.const ${ptr}) (i32.const ${len})) (i32.const 0))`;
  }
  emitJsonInt(srcPtrExpr, srcLenExpr, keyName, defExpr) {
    const { ptr, len } = this.str(`"${keyName}"`);
    return `(call $parse_json_int ${srcPtrExpr} ${srcLenExpr} (i32.const ${ptr}) (i32.const ${len}) ${defExpr})`;
  }
  emitJsonBool(srcPtrExpr, srcLenExpr, keyName, defExpr) {
    const { ptr, len } = this.str(`"${keyName}"`);
    return `(call $parse_json_bool ${srcPtrExpr} ${srcLenExpr} (i32.const ${ptr}) (i32.const ${len}) ${defExpr})`;
  }
  emitJsonStr(srcPtrExpr, srcLenExpr, keyName, dstExpr, maxLen) {
    const { ptr, len } = this.str(`"${keyName}"`);
    return `(call $parse_json_str ${srcPtrExpr} ${srcLenExpr} (i32.const ${ptr}) (i32.const ${len}) ${dstExpr} (i32.const ${maxLen}))`;
  }
  renderSegments() {
    return this.segments.join('\n');
  }
}

function buildKernelWat({
  prefix = 'web',
  extraGlobals = '',
  extraFuncs = '',
  initBody,
  updateBody,
  viewBody,
  layoutBody = null,
  recordsBody,
  wantsBody,
  snapshotBody,
  restoreBody,
  pool,
}) {
  const layoutImpl = layoutBody ?? `(call $impl_view (local.get $m))`;
  const splitLocals = (body) => {
    const locals = [];
    const rest = [];
    let inHeader = true;
    for (const line of String(body ?? '').split('\n')) {
      const trimmed = line.trim();
      if (inHeader && (trimmed === '' || /^\(local\s+[^)]+\)(\s+\(local\s+[^)]+\))*$/.test(trimmed))) {
        if (trimmed) locals.push('    ' + trimmed);
      } else {
        inHeader = false;
        rest.push(line);
      }
    }
    return { locals: locals.join('\n'), code: rest.join('\n') };
  };
  const initParts = splitLocals(initBody);
  const viewParts = splitLocals(viewBody);
  const recParts = splitLocals(recordsBody);
  const wantsParts = splitLocals(wantsBody);
  const snapParts = splitLocals(snapshotBody);
  return `(module
  (memory (export "memory") 4)
  (global $bump (mut i32) (i32.const 0x10000))
  (global $out_pos (mut i32) (i32.const 0x20000))
  (global $out_len (mut i32) (i32.const 0))
  (global $err_len (mut i32) (i32.const 0))
  (global $seed (mut i64) (i64.const 0))
  (global $model (mut i32) (i32.const 1))
${extraGlobals}

  ;; ---- Shared Memory / Output / JSON helpers ----
  (func $out_reset
    (global.set $out_pos (i32.const 0x20000))
    (global.set $out_len (i32.const 0))
  )

  (func $out_byte (param $b i32)
    (if (i32.lt_u (global.get $out_pos) (i32.const 0x37f00))
      (then
        (i32.store8 (global.get $out_pos) (local.get $b))
        (global.set $out_pos (i32.add (global.get $out_pos) (i32.const 1)))
      )
    )
  )

  (func $out_copy (param $src i32) (param $len i32)
    (local $i i32)
    (local.set $i (i32.const 0))
    (block $brk
      (loop $lp
        (br_if $brk (i32.ge_s (local.get $i) (local.get $len)))
        (call $out_byte (i32.load8_u (i32.add (local.get $src) (local.get $i))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $lp)
      )
    )
  )

  (func $out_json_escaped (param $src i32) (param $len i32)
    (local $i i32)
    (local $b i32)
    (local.set $i (i32.const 0))
    (block $brk
      (loop $lp
        (br_if $brk (i32.ge_s (local.get $i) (local.get $len)))
        (local.set $b (i32.load8_u (i32.add (local.get $src) (local.get $i))))
        (if (i32.eq (local.get $b) (i32.const 34)) ;; "
          (then
            (call $out_byte (i32.const 92))
            (call $out_byte (i32.const 34))
          )
          (else
            (if (i32.eq (local.get $b) (i32.const 92)) ;; \\
              (then
                (call $out_byte (i32.const 92))
                (call $out_byte (i32.const 92))
              )
              (else
                (if (i32.eq (local.get $b) (i32.const 10)) ;; \\n
                  (then
                    (call $out_byte (i32.const 92))
                    (call $out_byte (i32.const 110))
                  )
                  (else
                    (if (i32.eq (local.get $b) (i32.const 13)) ;; \\r
                      (then
                        (call $out_byte (i32.const 92))
                        (call $out_byte (i32.const 114))
                      )
                      (else
                        (if (i32.eq (local.get $b) (i32.const 9)) ;; \\t
                          (then
                            (call $out_byte (i32.const 92))
                            (call $out_byte (i32.const 116))
                          )
                          (else
                            (if (i32.ge_u (local.get $b) (i32.const 32))
                              (then (call $out_byte (local.get $b)))
                            )
                          )
                        )
                      )
                    )
                  )
                )
              )
            )
          )
        )
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $lp)
      )
    )
  )

  (func $out_i32 (param $v i32)
    (local $n i64)
    (local.set $n (i64.extend_i32_s (local.get $v)))
    (call $out_i64 (local.get $n))
  )

  (func $out_i64 (param $v i64)
    (local $u i64)
    (local $cnt i32)
    (local $d i32)
    (if (i64.eq (local.get $v) (i64.const 0))
      (then
        (call $out_byte (i32.const 48))
        (return)
      )
    )
    (if (i64.lt_s (local.get $v) (i64.const 0))
      (then
        (call $out_byte (i32.const 45))
        (local.set $u (i64.sub (i64.const 0) (local.get $v)))
      )
      (else
        (local.set $u (local.get $v))
      )
    )
    (local.set $cnt (i32.const 0))
    (block $brk
      (loop $lp
        (br_if $brk (i64.eq (local.get $u) (i64.const 0)))
        (local.set $d (i32.wrap_i64 (i64.rem_u (local.get $u) (i64.const 10))))
        (i32.store8 (i32.add (i32.const 0x39000) (local.get $cnt)) (i32.add (i32.const 48) (local.get $d)))
        (local.set $cnt (i32.add (local.get $cnt) (i32.const 1)))
        (local.set $u (i64.div_u (local.get $u) (i64.const 10)))
        (br $lp)
      )
    )
    (block $brk2
      (loop $lp2
        (br_if $brk2 (i32.le_s (local.get $cnt) (i32.const 0)))
        (local.set $cnt (i32.sub (local.get $cnt) (i32.const 1)))
        (call $out_byte (i32.load8_u (i32.add (i32.const 0x39000) (local.get $cnt))))
        (br $lp2)
      )
    )
  )

  (func $out_finish (result i32)
    (global.set $out_len (i32.sub (global.get $out_pos) (i32.const 0x20000)))
    (i32.const 0x20000)
  )

  (func $copy_bytes (param $dst i32) (param $src i32) (param $len i32)
    (local $i i32)
    (local.set $i (i32.const 0))
    (block $brk
      (loop $lp
        (br_if $brk (i32.ge_s (local.get $i) (local.get $len)))
        (i32.store8
          (i32.add (local.get $dst) (local.get $i))
          (i32.load8_u (i32.add (local.get $src) (local.get $i))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $lp)
      )
    )
  )

  (func $mem_fill (param $dst i32) (param $val i32) (param $len i32)
    (local $i i32)
    (local.set $i (i32.const 0))
    (block $brk
      (loop $lp
        (br_if $brk (i32.ge_s (local.get $i) (local.get $len)))
        (i32.store8 (i32.add (local.get $dst) (local.get $i)) (local.get $val))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $lp)
      )
    )
  )

  (func $mem_eq (param $p1 i32) (param $l1 i32) (param $p2 i32) (param $l2 i32) (result i32)
    (local $i i32)
    (if (i32.ne (local.get $l1) (local.get $l2))
      (then (return (i32.const 0)))
    )
    (local.set $i (i32.const 0))
    (block $brk
      (loop $lp
        (br_if $brk (i32.ge_s (local.get $i) (local.get $l1)))
        (if (i32.ne
              (i32.load8_u (i32.add (local.get $p1) (local.get $i)))
              (i32.load8_u (i32.add (local.get $p2) (local.get $i))))
          (then (return (i32.const 0)))
        )
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $lp)
      )
    )
    (i32.const 1)
  )

  (func $mem_has (param $hay i32) (param $hlen i32) (param $needle i32) (param $nlen i32) (result i32)
    (local $i i32)
    (local $j i32)
    (local $limit i32)
    (if (i32.le_s (local.get $nlen) (i32.const 0))
      (then (return (i32.const 0)))
    )
    (if (i32.gt_s (local.get $nlen) (local.get $hlen))
      (then (return (i32.const -1)))
    )
    (local.set $limit (i32.sub (local.get $hlen) (local.get $nlen)))
    (local.set $i (i32.const 0))
    (block $outer_brk
      (loop $outer
        (br_if $outer_brk (i32.gt_s (local.get $i) (local.get $limit)))
        (local.set $j (i32.const 0))
        (block $inner_brk
          (loop $inner
            (br_if $inner_brk (i32.ge_s (local.get $j) (local.get $nlen)))
            (if (i32.ne
                  (i32.load8_u (i32.add (local.get $hay) (i32.add (local.get $i) (local.get $j))))
                  (i32.load8_u (i32.add (local.get $needle) (local.get $j))))
              (then (br $inner_brk))
            )
            (local.set $j (i32.add (local.get $j) (i32.const 1)))
            (br $inner)
          )
        )
        (if (i32.eq (local.get $j) (local.get $nlen))
          (then (return (local.get $i)))
        )
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $outer)
      )
    )
    (i32.const -1)
  )

  (func $find_json_val (param $ptr i32) (param $len i32) (param $kptr i32) (param $klen i32) (result i32)
    (local $pos i32)
    (local $b i32)
    (local.set $pos (call $mem_has (local.get $ptr) (local.get $len) (local.get $kptr) (local.get $klen)))
    (if (i32.lt_s (local.get $pos) (i32.const 0))
      (then (return (i32.const -1)))
    )
    (local.set $pos (i32.add (local.get $pos) (local.get $klen)))
    ;; skip whitespace to ':'
    (block $b1
      (loop $l1
        (br_if $b1 (i32.ge_s (local.get $pos) (local.get $len)))
        (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $pos))))
        (if (i32.eq (local.get $b) (i32.const 58)) ;; ':'
          (then
            (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
            (br $b1)
          )
        )
        (if (i32.and (i32.ne (local.get $b) (i32.const 32)) (i32.ne (local.get $b) (i32.const 9)))
          (then (return (i32.const -1)))
        )
        (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
        (br $l1)
      )
    )
    ;; skip whitespace after ':'
    (block $b2
      (loop $l2
        (br_if $b2 (i32.ge_s (local.get $pos) (local.get $len)))
        (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $pos))))
        (br_if $b2 (i32.and
          (i32.and (i32.ne (local.get $b) (i32.const 32)) (i32.ne (local.get $b) (i32.const 9)))
          (i32.and (i32.ne (local.get $b) (i32.const 10)) (i32.ne (local.get $b) (i32.const 13)))))
        (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
        (br $l2)
      )
    )
    (if (i32.ge_s (local.get $pos) (local.get $len))
      (then (return (i32.const -1)))
    )
    (local.get $pos)
  )

  (func $parse_i64_at (param $ptr i32) (param $len i32) (param $pos i32) (param $def i64) (result i64)
    (local $neg i32)
    (local $acc i64)
    (local $digits i32)
    (local $b i32)
    (if (i32.or (i32.lt_s (local.get $pos) (i32.const 0)) (i32.ge_s (local.get $pos) (local.get $len)))
      (then (return (local.get $def)))
    )
    (local.set $neg (i32.const 0))
    (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $pos))))
    (if (i32.eq (local.get $b) (i32.const 45)) ;; '-'
      (then
        (local.set $neg (i32.const 1))
        (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
      )
    )
    (local.set $acc (i64.const 0))
    (local.set $digits (i32.const 0))
    (block $brk
      (loop $lp
        (br_if $brk (i32.ge_s (local.get $pos) (local.get $len)))
        (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $pos))))
        (br_if $brk (i32.or (i32.lt_u (local.get $b) (i32.const 48)) (i32.gt_u (local.get $b) (i32.const 57))))
        (local.set $acc (i64.add (i64.mul (local.get $acc) (i64.const 10)) (i64.extend_i32_u (i32.sub (local.get $b) (i32.const 48)))))
        (local.set $digits (i32.add (local.get $digits) (i32.const 1)))
        (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
        (br $lp)
      )
    )
    (if (i32.eq (local.get $digits) (i32.const 0))
      (then (return (local.get $def)))
    )
    (if (result i64) (local.get $neg)
      (then (i64.sub (i64.const 0) (local.get $acc)))
      (else (local.get $acc))
    )
  )

  (func $parse_json_int (param $ptr i32) (param $len i32) (param $kptr i32) (param $klen i32) (param $def i32) (result i32)
    (local $pos i32)
    (local.set $pos (call $find_json_val (local.get $ptr) (local.get $len) (local.get $kptr) (local.get $klen)))
    (if (i32.lt_s (local.get $pos) (i32.const 0))
      (then (return (local.get $def)))
    )
    (i32.wrap_i64 (call $parse_i64_at (local.get $ptr) (local.get $len) (local.get $pos) (i64.extend_i32_s (local.get $def))))
  )

  (func $parse_json_i64 (param $ptr i32) (param $len i32) (param $kptr i32) (param $klen i32) (param $def i64) (result i64)
    (local $pos i32)
    (local.set $pos (call $find_json_val (local.get $ptr) (local.get $len) (local.get $kptr) (local.get $klen)))
    (if (i32.lt_s (local.get $pos) (i32.const 0))
      (then (return (local.get $def)))
    )
    (call $parse_i64_at (local.get $ptr) (local.get $len) (local.get $pos) (local.get $def))
  )

  (func $parse_json_bool (param $ptr i32) (param $len i32) (param $kptr i32) (param $klen i32) (param $def i32) (result i32)
    (local $pos i32)
    (local $b i32)
    (local.set $pos (call $find_json_val (local.get $ptr) (local.get $len) (local.get $kptr) (local.get $klen)))
    (if (i32.lt_s (local.get $pos) (i32.const 0))
      (then (return (local.get $def)))
    )
    (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $pos))))
    (if (i32.eq (local.get $b) (i32.const 116)) (then (return (i32.const 1)))) ;; 't'
    (if (i32.eq (local.get $b) (i32.const 102)) (then (return (i32.const 0)))) ;; 'f'
    (local.get $def)
  )

  (func $parse_json_str (param $ptr i32) (param $len i32) (param $kptr i32) (param $klen i32) (param $dst i32) (param $max i32) (result i32)
    (local $pos i32)
    (local $out i32)
    (local $b i32)
    (local.set $pos (call $find_json_val (local.get $ptr) (local.get $len) (local.get $kptr) (local.get $klen)))
    (if (i32.lt_s (local.get $pos) (i32.const 0))
      (then (return (i32.const -1)))
    )
    (if (i32.ne (i32.load8_u (i32.add (local.get $ptr) (local.get $pos))) (i32.const 34))
      (then (return (i32.const -1)))
    )
    (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
    (local.set $out (i32.const 0))
    (block $brk
      (loop $lp
        (br_if $brk (i32.ge_s (local.get $pos) (local.get $len)))
        (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $pos))))
        (br_if $brk (i32.eq (local.get $b) (i32.const 34))) ;; '"'
        (if (i32.eq (local.get $b) (i32.const 92)) ;; '\\'
          (then
            (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
            (br_if $brk (i32.ge_s (local.get $pos) (local.get $len)))
            (local.set $b (i32.load8_u (i32.add (local.get $ptr) (local.get $pos))))
            (if (i32.eq (local.get $b) (i32.const 110)) (then (local.set $b (i32.const 10))))
            (if (i32.eq (local.get $b) (i32.const 114)) (then (local.set $b (i32.const 13))))
            (if (i32.eq (local.get $b) (i32.const 116)) (then (local.set $b (i32.const 9))))
          )
        )
        (if (i32.lt_s (local.get $out) (local.get $max))
          (then
            (i32.store8 (i32.add (local.get $dst) (local.get $out)) (local.get $b))
            (local.set $out (i32.add (local.get $out) (i32.const 1)))
          )
        )
        (local.set $pos (i32.add (local.get $pos) (i32.const 1)))
        (br $lp)
      )
    )
    (local.get $out)
  )

  ;; ---- App-specific helper functions ----
${extraFuncs}

  ;; ---- App-specific implementations ----
  (func $impl_init (param $s i64) (result i32)
${initParts.locals}
    (global.set $seed (local.get $s))
    (global.set $model (i32.const 1))
${initParts.code}
    (global.get $model)
  )

  (func $impl_update (param $m i32) (param $participant i32) (param $ptr i32) (param $len i32) (result i32)
${updateBody}
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)
  )

  (func $impl_view (param $m i32) (result i32)
${viewParts.locals}
    (call $out_reset)
${viewParts.code}
    (call $out_finish)
  )

  (func $impl_records (param $m i32) (result i32)
${recParts.locals}
    (call $out_reset)
${recParts.code}
    (call $out_finish)
  )

  (func $impl_wants (param $m i32) (result i32)
${wantsParts.locals}
    (call $out_reset)
${wantsParts.code}
    (call $out_finish)
  )

  (func $impl_snapshot (param $m i32) (result i32)
${snapParts.locals}
    (call $out_reset)
${snapParts.code}
    (call $out_finish)
  )

  (func $impl_restore (param $ptr i32) (param $len i32) (result i32)
${restoreBody}
  )

  ;; ---- Canonical ${prefix}_* ABI v1 Exports ----
  (func (export "${prefix}_abi_version") (result i32)
    (i32.const 1)
  )

  (func (export "${prefix}_alloc") (param $n i32) (result i32)
    (local $p i32)
    (local $sz i32)
    (local.set $sz (select (i32.const 1) (local.get $n) (i32.le_s (local.get $n) (i32.const 0))))
    (if (i32.gt_u (i32.add (global.get $bump) (local.get $sz)) (i32.const 0x1f000))
      (then (global.set $bump (i32.const 0x10000)))
    )
    (local.set $p (global.get $bump))
    (global.set $bump (i32.add (local.get $p) (local.get $sz)))
    (local.get $p)
  )

  (func (export "${prefix}_free") (param $p i32) (param $n i32)
    (if (i32.eq (i32.add (local.get $p) (local.get $n)) (global.get $bump))
      (then (global.set $bump (local.get $p)))
    )
  )

  (func (export "${prefix}_init") (param $s i64) (result i32)
    (call $impl_init (local.get $s))
  )

  (func (export "${prefix}_update") (param $m i32) (param $participant i32) (param $ptr i32) (param $len i32) (result i32)
    (call $impl_update (local.get $m) (local.get $participant) (local.get $ptr) (local.get $len))
  )

  (func (export "${prefix}_view") (param $m i32) (result i32)
    (call $impl_view (local.get $m))
  )

  (func (export "${prefix}_layout") (param $m i32) (param $w i64) (param $h i64) (result i32)
    ${layoutImpl}
  )

  (func (export "${prefix}_records") (param $m i32) (result i32)
    (call $impl_records (local.get $m))
  )

  (func (export "${prefix}_wants") (param $m i32) (result i32)
    (call $impl_wants (local.get $m))
  )

  (func (export "${prefix}_snapshot") (param $m i32) (result i32)
    (call $impl_snapshot (local.get $m))
  )

  (func (export "${prefix}_restore") (param $ptr i32) (param $len i32) (result i32)
    (call $impl_restore (local.get $ptr) (local.get $len))
  )

  (func (export "${prefix}_out_len") (result i32)
    (global.get $out_len)
  )

  (func (export "${prefix}_error_ptr") (result i32)
    (i32.const 0x38000)
  )

  (func (export "${prefix}_error_len") (result i32)
    (global.get $err_len)
  )

${pool.renderSegments()}
)
`;
}

// Helper to emit a valid Screen JSON v1 with exact width x height and "length" spans
function emitStaticScreenJson(pool, width, height, titleText, bodyLines = []) {
  const rows = [];
  const styles = [];
  for (let y = 0; y < height; y++) {
    let raw = y === 0 ? titleText : (bodyLines[y - 1] ?? '');
    if (raw.length > width) raw = raw.slice(0, width);
    raw = raw.padEnd(width, ' ');
    rows.push(raw);
    styles.push(y === 0
      ? [{ x: 0, length: Math.min(width, Math.max(1, titleText.length)), fg: 226, bg: 17, bold: true }]
      : []);
  }
  const doc = { kind: 'screen', version: 1, width, height, rows, styles };
  return pool.emitCopy(JSON.stringify(doc));
}

// ===========================================================================
// 1. CHESS WASM (#1)
// ===========================================================================
export function buildChessWasm({ allowIllegalMoves = false } = {}) {
  const pool = new DataPool();
  const initBoard = 'rnbqkbnrpppppppp................................PPPPPPPPRNBQKBNR';
  const initBoardRef = pool.str(initBoard);
  const aiRef = pool.str('AI');

  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $plies (mut i32) (i32.const 0))
  (global $turn (mut i32) (i32.const 0))   ;; 0=white, 1=black
  (global $phase (mut i32) (i32.const 0))  ;; 0=playing, 1=checkmate
  (global $winner (mut i32) (i32.const 0)) ;; 0=none, 1=white, 2=black
  (global $white_id (mut i32) (i32.const 0))
  (global $black_id (mut i32) (i32.const 0))
  (global $wname_len (mut i32) (i32.const 2))
  (global $bname_len (mut i32) (i32.const 2))
  ;; 0x04000..0x0403F: 64-byte board
  ;; 0x04100..0x041FF: white player UTF-8 name (up to 128 bytes)
  ;; 0x04200..0x042FF: black player UTF-8 name (up to 128 bytes)`,
    extraFuncs: `
  (func $is_white_piece (param $c i32) (result i32)
    (i32.and (i32.ge_u (local.get $c) (i32.const 65)) (i32.le_u (local.get $c) (i32.const 90)))
  )
  (func $is_black_piece (param $c i32) (result i32)
    (i32.and (i32.ge_u (local.get $c) (i32.const 97)) (i32.le_u (local.get $c) (i32.const 122)))
  )
  (func $count_side (param $white i32) (result i32)
    (local $i i32) (local $cnt i32) (local $c i32)
    (local.set $i (i32.const 0))
    (local.set $cnt (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.ge_s (local.get $i) (i32.const 64)))
      (local.set $c (i32.load8_u (i32.add (i32.const 0x04000) (local.get $i))))
      (if (local.get $white)
        (then (if (call $is_white_piece (local.get $c)) (then (local.set $cnt (i32.add (local.get $cnt) (i32.const 1))))))
        (else (if (call $is_black_piece (local.get $c)) (then (local.set $cnt (i32.add (local.get $cnt) (i32.const 1))))))
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $l)
    ))
    (local.get $cnt)
  )
  (func $abs_i32 (param $x i32) (result i32)
    (select (i32.sub (i32.const 0) (local.get $x)) (local.get $x) (i32.lt_s (local.get $x) (i32.const 0)))
  )
  (func $sign_i32 (param $x i32) (result i32)
    (if (result i32) (i32.gt_s (local.get $x) (i32.const 0))
      (then (i32.const 1))
      (else (if (result i32) (i32.lt_s (local.get $x) (i32.const 0))
        (then (i32.const -1))
        (else (i32.const 0))
      ))
    )
  )
  (func $ray_clear (param $r1 i32) (param $c1 i32) (param $r2 i32) (param $c2 i32) (result i32)
    (local $sr i32) (local $sc i32) (local $r i32) (local $c i32)
    (local.set $sr (call $sign_i32 (i32.sub (local.get $r2) (local.get $r1))))
    (local.set $sc (call $sign_i32 (i32.sub (local.get $c2) (local.get $c1))))
    (local.set $r (i32.add (local.get $r1) (local.get $sr)))
    (local.set $c (i32.add (local.get $c1) (local.get $sc)))
    (block $b (loop $l
      (br_if $b (i32.and (i32.eq (local.get $r) (local.get $r2)) (i32.eq (local.get $c) (local.get $c2))))
      (if (i32.ne (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r) (i32.const 8)) (local.get $c)))) (i32.const 46))
        (then (return (i32.const 0)))
      )
      (local.set $r (i32.add (local.get $r) (local.get $sr)))
      (local.set $c (i32.add (local.get $c) (local.get $sc)))
      (br $l)
    ))
    (i32.const 1)
  )
  (func $is_legal_move (param $r1 i32) (param $c1 i32) (param $r2 i32) (param $c2 i32) (result i32)
    (local $src i32) (local $dst i32) (local $dr i32) (local $dc i32) (local $adr i32) (local $adc i32) (local $low i32)
    (local.set $src (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r1) (i32.const 8)) (local.get $c1)))))
    (local.set $dst (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r2) (i32.const 8)) (local.get $c2)))))
    (if (i32.eq (global.get $turn) (i32.const 0))
      (then
        (if (i32.eqz (call $is_white_piece (local.get $src))) (then (return (i32.const 0))))
        (if (call $is_white_piece (local.get $dst)) (then (return (i32.const 0))))
      )
      (else
        (if (i32.eqz (call $is_black_piece (local.get $src))) (then (return (i32.const 0))))
        (if (call $is_black_piece (local.get $dst)) (then (return (i32.const 0))))
      )
    )
    ${allowIllegalMoves ? '(return (i32.const 1))' : ''}
    (local.set $dr (i32.sub (local.get $r2) (local.get $r1)))
    (local.set $dc (i32.sub (local.get $c2) (local.get $c1)))
    (local.set $adr (call $abs_i32 (local.get $dr)))
    (local.set $adc (call $abs_i32 (local.get $dc)))
    (local.set $low (i32.or (local.get $src) (i32.const 32)))
    ;; Pawn
    (if (i32.eq (local.get $low) (i32.const 112)) ;; 'p'
      (then
        (if (i32.eq (global.get $turn) (i32.const 0))
          (then
            (if (i32.and (i32.eq (local.get $dc) (i32.const 0)) (i32.eq (local.get $dst) (i32.const 46)))
              (then
                (if (i32.eq (local.get $dr) (i32.const -1)) (then (return (i32.const 1))))
                (if (i32.and (i32.eq (local.get $dr) (i32.const -2)) (i32.eq (local.get $r1) (i32.const 6)))
                  (then (return (call $ray_clear (local.get $r1) (local.get $c1) (local.get $r2) (local.get $c2))))
                )
              )
            )
            (if (i32.and (i32.and (i32.eq (local.get $dr) (i32.const -1)) (i32.eq (local.get $adc) (i32.const 1))) (call $is_black_piece (local.get $dst)))
              (then (return (i32.const 1)))
            )
            (return (i32.const 0))
          )
          (else
            (if (i32.and (i32.eq (local.get $dc) (i32.const 0)) (i32.eq (local.get $dst) (i32.const 46)))
              (then
                (if (i32.eq (local.get $dr) (i32.const 1)) (then (return (i32.const 1))))
                (if (i32.and (i32.eq (local.get $dr) (i32.const 2)) (i32.eq (local.get $r1) (i32.const 1)))
                  (then (return (call $ray_clear (local.get $r1) (local.get $c1) (local.get $r2) (local.get $c2))))
                )
              )
            )
            (if (i32.and (i32.and (i32.eq (local.get $dr) (i32.const 1)) (i32.eq (local.get $adc) (i32.const 1))) (call $is_white_piece (local.get $dst)))
              (then (return (i32.const 1)))
            )
            (return (i32.const 0))
          )
        )
      )
    )
    ;; Knight
    (if (i32.eq (local.get $low) (i32.const 110)) ;; 'n'
      (then (return (i32.or
        (i32.and (i32.eq (local.get $adr) (i32.const 2)) (i32.eq (local.get $adc) (i32.const 1)))
        (i32.and (i32.eq (local.get $adr) (i32.const 1)) (i32.eq (local.get $adc) (i32.const 2)))
      )))
    )
    ;; Bishop
    (if (i32.eq (local.get $low) (i32.const 98)) ;; 'b'
      (then
        (if (i32.and (i32.gt_s (local.get $adr) (i32.const 0)) (i32.eq (local.get $adr) (local.get $adc)))
          (then (return (call $ray_clear (local.get $r1) (local.get $c1) (local.get $r2) (local.get $c2))))
        )
        (return (i32.const 0))
      )
    )
    ;; Rook
    (if (i32.eq (local.get $low) (i32.const 114)) ;; 'r'
      (then
        (if (i32.or (i32.eq (local.get $dr) (i32.const 0)) (i32.eq (local.get $dc) (i32.const 0)))
          (then (return (call $ray_clear (local.get $r1) (local.get $c1) (local.get $r2) (local.get $c2))))
        )
        (return (i32.const 0))
      )
    )
    ;; Queen
    (if (i32.eq (local.get $low) (i32.const 113)) ;; 'q'
      (then
        (if (i32.or
              (i32.or (i32.eq (local.get $dr) (i32.const 0)) (i32.eq (local.get $dc) (i32.const 0)))
              (i32.eq (local.get $adr) (local.get $adc)))
          (then (return (call $ray_clear (local.get $r1) (local.get $c1) (local.get $r2) (local.get $c2))))
        )
        (return (i32.const 0))
      )
    )
    ;; King
    (if (i32.eq (local.get $low) (i32.const 107)) ;; 'k'
      (then
        (if (i32.and (i32.le_s (local.get $adr) (i32.const 1)) (i32.le_s (local.get $adc) (i32.const 1)))
          (then (return (i32.const 1)))
        )
        ;; Castling (2 squares horizontally on home rank with clear path)
        (if (i32.and (i32.eq (local.get $dr) (i32.const 0)) (i32.eq (local.get $adc) (i32.const 2)))
          (then (return (call $ray_clear (local.get $r1) (local.get $c1) (local.get $r2) (local.get $c2))))
        )
        (return (i32.const 0))
      )
    )
    (i32.const 0)
  )`,
    initBody: `
    (call $copy_bytes (i32.const 0x04000) (i32.const ${initBoardRef.ptr}) (i32.const 64))
    (global.set $plies (i32.const 0))
    (global.set $turn (i32.const 0))
    (global.set $phase (i32.const 0))
    (global.set $winner (i32.const 0))
    (global.set $white_id (i32.const 0))
    (global.set $black_id (i32.const 0))
    (call $copy_bytes (i32.const 0x04100) (i32.const ${aiRef.ptr}) (i32.const 2))
    (global.set $wname_len (i32.const 2))
    (call $copy_bytes (i32.const 0x04200) (i32.const ${aiRef.ptr}) (i32.const 2))
    (global.set $bname_len (i32.const 2))`,
    updateBody: `
    (local $pid i32) (local $nlen i32)
    (local $c1 i32) (local $r1 i32) (local $c2 i32) (local $r2 i32)
    (local $src i32) (local $dst i32) (local $promo i32)
    ;; Host players events (participant == 0)
    (if (i32.eq (local.get $participant) (i32.const 0))
      (then
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"players"')}
          (then
            (local.set $pid ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0)')})
            (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"event":"joined"')}
              (then
                (if (i32.eq (global.get $white_id) (i32.const 0))
                  (then
                    (global.set $white_id (local.get $pid))
                    (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'name', '(i32.const 0x04100)', 120)})
                    (if (i32.gt_s (local.get $nlen) (i32.const 0)) (then (global.set $wname_len (local.get $nlen))))
                  )
                  (else
                    (if (i32.and (i32.eq (global.get $black_id) (i32.const 0)) (i32.ne (local.get $pid) (global.get $white_id)))
                      (then
                        (global.set $black_id (local.get $pid))
                        (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'name', '(i32.const 0x04200)', 120)})
                        (if (i32.gt_s (local.get $nlen) (i32.const 0)) (then (global.set $bname_len (local.get $nlen))))
                      )
                    )
                  )
                )
              )
            )
            (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"event":"left"')}
              (then
                (if (i32.eq (local.get $pid) (global.get $white_id))
                  (then
                    (global.set $white_id (i32.const 0))
                    (call $copy_bytes (i32.const 0x04100) (i32.const ${aiRef.ptr}) (i32.const 2))
                    (global.set $wname_len (i32.const 2))
                  )
                )
                (if (i32.eq (local.get $pid) (global.get $black_id))
                  (then
                    (global.set $black_id (i32.const 0))
                    (call $copy_bytes (i32.const 0x04200) (i32.const ${aiRef.ptr}) (i32.const 2))
                    (global.set $bname_len (i32.const 2))
                  )
                )
              )
            )
          )
        )
        (global.set $model (i32.add (global.get $model) (i32.const 1)))
        (return (global.get $model))
      )
    )
    ;; Restart command 'r'
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'r')}
      (then
        (call $copy_bytes (i32.const 0x04000) (i32.const ${initBoardRef.ptr}) (i32.const 64))
        (global.set $plies (i32.const 0))
        (global.set $turn (i32.const 0))
        (global.set $phase (i32.const 0))
        (global.set $winner (i32.const 0))
        (global.set $model (i32.add (global.get $model) (i32.const 1)))
        (return (global.get $model))
      )
    )
    ;; Ignore moves if game already over
    (if (i32.ne (global.get $phase) (i32.const 0))
      (then (return (global.get $model)))
    )
    ;; Enforce seat & turn ownership when players are seated
    (if (i32.eq (global.get $turn) (i32.const 0))
      (then
        (if (i32.and (i32.ne (global.get $white_id) (i32.const 0)) (i32.ne (local.get $participant) (global.get $white_id)))
          (then (return (global.get $model)))
        )
      )
      (else
        (if (i32.and (i32.ne (global.get $black_id) (i32.const 0)) (i32.ne (local.get $participant) (global.get $black_id)))
          (then (return (global.get $model)))
        )
      )
    )
    ;; Algebraic coordinate move [a-h][1-8][a-h][1-8][qrbn]?
    (if (i32.and (i32.ge_s (local.get $len) (i32.const 4)) (i32.le_s (local.get $len) (i32.const 5)))
      (then
        (local.set $c1 (i32.sub (i32.load8_u (local.get $ptr)) (i32.const 97)))
        (local.set $r1 (i32.sub (i32.const 56) (i32.load8_u (i32.add (local.get $ptr) (i32.const 1)))))
        (local.set $c2 (i32.sub (i32.load8_u (i32.add (local.get $ptr) (i32.const 2))) (i32.const 97)))
        (local.set $r2 (i32.sub (i32.const 56) (i32.load8_u (i32.add (local.get $ptr) (i32.const 3)))))
        (if (i32.and
              (i32.and (i32.lt_u (local.get $c1) (i32.const 8)) (i32.lt_u (local.get $r1) (i32.const 8)))
              (i32.and (i32.lt_u (local.get $c2) (i32.const 8)) (i32.lt_u (local.get $r2) (i32.const 8))))
          (then
            (if (call $is_legal_move (local.get $r1) (local.get $c1) (local.get $r2) (local.get $c2))
              (then
                (local.set $src (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r1) (i32.const 8)) (local.get $c1)))))
                (local.set $dst (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r2) (i32.const 8)) (local.get $c2)))))
                ;; Handle promotion
                (if (i32.eq (local.get $len) (i32.const 5))
                  (then
                    (local.set $promo (i32.load8_u (i32.add (local.get $ptr) (i32.const 4))))
                    (if (i32.eq (global.get $turn) (i32.const 0))
                      (then (local.set $src (i32.and (local.get $promo) (i32.const 223))))
                      (else (local.set $src (i32.or (local.get $promo) (i32.const 32))))
                    )
                  )
                )
                (i32.store8 (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r1) (i32.const 8)) (local.get $c1))) (i32.const 46))
                (i32.store8 (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r2) (i32.const 8)) (local.get $c2))) (local.get $src))
                (global.set $plies (i32.add (global.get $plies) (i32.const 1)))
                ;; Detect Fool's Mate (black queen at h4=39, white king at e1=60, f2=53 empty, g3=46 empty, g2=54 empty)
                (if (i32.and
                      (i32.and (i32.eq (i32.load8_u (i32.const 0x04027)) (i32.const 113)) ;; 'q' at h4
                               (i32.eq (i32.load8_u (i32.const 0x0403c)) (i32.const 75))) ;; 'K' at e1
                      (i32.and (i32.eq (i32.load8_u (i32.const 0x04035)) (i32.const 46))  ;; f2 empty
                               (i32.eq (i32.load8_u (i32.const 0x0402e)) (i32.const 46)))) ;; g3 empty
                  (then
                    (global.set $phase (i32.const 1))
                    (global.set $winner (i32.const 2))
                  )
                )
                (if (i32.eq (local.get $dst) (i32.const 107)) (then (global.set $phase (i32.const 1)) (global.set $winner (i32.const 1))))
                (if (i32.eq (local.get $dst) (i32.const 75))  (then (global.set $phase (i32.const 1)) (global.set $winner (i32.const 2))))
                (global.set $turn (i32.xor (global.get $turn) (i32.const 1)))
              )
            )
          )
        )
      )
    )`,
    viewBody: `
    ${pool.emitCopy('{"kind":"screen","version":1,"width":16,"height":10,"rows":["CHESS           ","')}
    (call $out_copy (i32.const 0x04000) (i32.const 8))
    ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04008) (i32.const 8))
    ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04010) (i32.const 8))
    ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04018) (i32.const 8))
    ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04020) (i32.const 8))
    ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04028) (i32.const 8))
    ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04030) (i32.const 8))
    ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04038) (i32.const 8))
    ${pool.emitCopy('        ","abcdefgh        "],"styles":[[{"x":0,"length":5,"fg":226,"bg":17,"bold":true}],[],[],[],[],[],[],[],[],[]]}')}
    `,
    recordsBody: `
    ${pool.emitCopy('{"white":')} (call $out_i32 (call $count_side (i32.const 1)))
    ${pool.emitCopy(',"black":')} (call $out_i32 (call $count_side (i32.const 0)))
    ${pool.emitCopy(',"phase":"')}
    (if (i32.eq (global.get $phase) (i32.const 0)) (then ${pool.emitCopy('playing')}) (else ${pool.emitCopy('checkmate')}))
    ${pool.emitCopy('","plies":')} (call $out_i32 (global.get $plies))
    ${pool.emitCopy(',"turn":"')}
    (if (i32.eq (global.get $turn) (i32.const 0)) (then ${pool.emitCopy('white')}) (else ${pool.emitCopy('black')}))
    ${pool.emitCopy('","board":"')} (call $out_copy (i32.const 0x04000) (i32.const 64))
    ${pool.emitCopy('","white_player":"')} (call $out_json_escaped (i32.const 0x04100) (global.get $wname_len))
    ${pool.emitCopy('","black_player":"')} (call $out_json_escaped (i32.const 0x04200) (global.get $bname_len))
    ${pool.emitCopy('","app_result":{"app_id":"chess","result_kind":"match","players":["')}
    (call $out_json_escaped (i32.const 0x04100) (global.get $wname_len))
    ${pool.emitCopy('","')}
    (call $out_json_escaped (i32.const 0x04200) (global.get $bname_len))
    ${pool.emitCopy('"],"outcome":"')}
    (if (i32.eq (global.get $winner) (i32.const 1)) (then ${pool.emitCopy('white_wins')})
      (else (if (i32.eq (global.get $winner) (i32.const 2)) (then ${pool.emitCopy('black_wins')})
        (else ${pool.emitCopy('in_progress')}))))
    ${pool.emitCopy('","summary":"chess plies=')}(call $out_i32 (global.get $plies))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{"v":1,"subscribe":["players"],"requests":[]}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"CHESS1","plies":')}(call $out_i32 (global.get $plies))
    ${pool.emitCopy(',"turn":')}(call $out_i32 (global.get $turn))
    ${pool.emitCopy(',"phase":')}(call $out_i32 (global.get $phase))
    ${pool.emitCopy(',"winner":')}(call $out_i32 (global.get $winner))
    ${pool.emitCopy(',"wid":')}(call $out_i32 (global.get $white_id))
    ${pool.emitCopy(',"bid":')}(call $out_i32 (global.get $black_id))
    ${pool.emitCopy(',"board":"')}(call $out_copy (i32.const 0x04000) (i32.const 64))
    ${pool.emitCopy('","wp":"')}(call $out_json_escaped (i32.const 0x04100) (global.get $wname_len))
    ${pool.emitCopy('","bp":"')}(call $out_json_escaped (i32.const 0x04200) (global.get $bname_len))
    ${pool.emitCopy('"}')}`,
    restoreBody: `
    (local $blen i32) (local $nlen i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"CHESS1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (local.set $blen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'board', '(i32.const 0x39100)', 64)})
    (if (i32.ne (local.get $blen) (i32.const 64))
      (then (return (call $impl_init (global.get $seed))))
    )
    (call $copy_bytes (i32.const 0x04000) (i32.const 0x39100) (i32.const 64))
    (global.set $plies ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'plies', '(i32.const 0)')})
    (global.set $turn ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'turn', '(i32.const 0)')})
    (global.set $phase ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'phase', '(i32.const 0)')})
    (global.set $winner ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'winner', '(i32.const 0)')})
    (global.set $white_id ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'wid', '(i32.const 0)')})
    (global.set $black_id ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'bid', '(i32.const 0)')})
    (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'wp', '(i32.const 0x04100)', 120)})
    (if (i32.gt_s (local.get $nlen) (i32.const 0)) (then (global.set $wname_len (local.get $nlen))))
    (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'bp', '(i32.const 0x04200)', 120)})
    (if (i32.gt_s (local.get $nlen) (i32.const 0)) (then (global.set $bname_len (local.get $nlen))))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 2. CHECKERS WASM (#2)
// ===========================================================================
export function buildCheckersWasm() {
  const pool = new DataPool();
  // English draughts initial 64-char board: x=black man, o=red man, .=empty
  const initBoard =
    '.x.x.x.x' +
    'x.x.x.x.' +
    '.x.x.x.x' +
    '........' +
    '........' +
    'o.o.o.o.' +
    '.o.o.o.o' +
    'o.o.o.o.';
  const initBoardRef = pool.str(initBoard);
  const aiRef = pool.str('AI');

  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $plies (mut i32) (i32.const 0))
  (global $turn (mut i32) (i32.const 0))   ;; 0=red('o'/'O'), 1=black('x'/'X')
  (global $phase (mut i32) (i32.const 0))  ;; 0=playing, 1=won
  (global $winner (mut i32) (i32.const 0)) ;; 0=none, 1=red, 2=black
  (global $red_id (mut i32) (i32.const 0))
  (global $black_id (mut i32) (i32.const 0))
  (global $rname_len (mut i32) (i32.const 2))
  (global $bname_len (mut i32) (i32.const 2))
  (global $chain_sq (mut i32) (i32.const -1))`,
    extraFuncs: `
  (func $is_red (param $c i32) (result i32)
    (i32.or (i32.eq (local.get $c) (i32.const 111)) (i32.eq (local.get $c) (i32.const 79)))
  )
  (func $is_blk (param $c i32) (result i32)
    (i32.or (i32.eq (local.get $c) (i32.const 120)) (i32.eq (local.get $c) (i32.const 88)))
  )
  (func $count_chk (param $red i32) (result i32)
    (local $i i32) (local $cnt i32) (local $c i32)
    (local.set $i (i32.const 0)) (local.set $cnt (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.ge_s (local.get $i) (i32.const 64)))
      (local.set $c (i32.load8_u (i32.add (i32.const 0x04000) (local.get $i))))
      (if (local.get $red)
        (then (if (call $is_red (local.get $c)) (then (local.set $cnt (i32.add (local.get $cnt) (i32.const 1))))))
        (else (if (call $is_blk (local.get $c)) (then (local.set $cnt (i32.add (local.get $cnt) (i32.const 1))))))
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $l)
    ))
    (local.get $cnt)
  )
  (func $can_capture_from (param $r i32) (param $c i32) (param $turn i32) (result i32)
    (local $p i32) (local $dr i32) (local $dc i32) (local $mr i32) (local $mc i32) (local $er i32) (local $ec i32) (local $mid i32) (local $end i32) (local $d i32)
    (local.set $p (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r) (i32.const 8)) (local.get $c)))))
    (local.set $d (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.ge_s (local.get $d) (i32.const 4)))
      (local.set $dr (select (i32.const -1) (i32.const 1) (i32.lt_s (local.get $d) (i32.const 2))))
      (local.set $dc (select (i32.const -1) (i32.const 1) (i32.eqz (i32.and (local.get $d) (i32.const 1)))))
      ;; Men can only jump forward unless crowned (O/X)
      (if (i32.or
            (i32.or (i32.eq (local.get $p) (i32.const 79)) (i32.eq (local.get $p) (i32.const 88)))
            (i32.or
              (i32.and (i32.eq (local.get $turn) (i32.const 0)) (i32.eq (local.get $dr) (i32.const -1)))
              (i32.and (i32.eq (local.get $turn) (i32.const 1)) (i32.eq (local.get $dr) (i32.const 1)))))
        (then
          (local.set $mr (i32.add (local.get $r) (local.get $dr)))
          (local.set $mc (i32.add (local.get $c) (local.get $dc)))
          (local.set $er (i32.add (local.get $mr) (local.get $dr)))
          (local.set $ec (i32.add (local.get $mc) (local.get $dc)))
          (if (i32.and (i32.lt_u (local.get $er) (i32.const 8)) (i32.lt_u (local.get $ec) (i32.const 8)))
            (then
              (local.set $mid (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $mr) (i32.const 8)) (local.get $mc)))))
              (local.set $end (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $er) (i32.const 8)) (local.get $ec)))))
              (if (i32.and
                    (i32.eq (local.get $end) (i32.const 46))
                    (select (call $is_blk (local.get $mid)) (call $is_red (local.get $mid)) (i32.eq (local.get $turn) (i32.const 0))))
                (then (return (i32.const 1)))
              )
            )
          )
        )
      )
      (local.set $d (i32.add (local.get $d) (i32.const 1)))
      (br $l)
    ))
    (i32.const 0)
  )
  (func $any_capture (param $turn i32) (result i32)
    (local $r i32) (local $c i32) (local $p i32)
    (local.set $r (i32.const 0))
    (block $br (loop $lr
      (br_if $br (i32.ge_s (local.get $r) (i32.const 8)))
      (local.set $c (i32.const 0))
      (block $bc (loop $lc
        (br_if $bc (i32.ge_s (local.get $c) (i32.const 8)))
        (local.set $p (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r) (i32.const 8)) (local.get $c)))))
        (if (select (call $is_red (local.get $p)) (call $is_blk (local.get $p)) (i32.eq (local.get $turn) (i32.const 0)))
          (then (if (call $can_capture_from (local.get $r) (local.get $c) (local.get $turn)) (then (return (i32.const 1)))))
        )
        (local.set $c (i32.add (local.get $c) (i32.const 1)))
        (br $lc)
      ))
      (local.set $r (i32.add (local.get $r) (i32.const 1)))
      (br $lr)
    ))
    (i32.const 0)
  )`,
    initBody: `
    (call $copy_bytes (i32.const 0x04000) (i32.const ${initBoardRef.ptr}) (i32.const 64))
    (global.set $plies (i32.const 0))
    (global.set $turn (i32.const 0))
    (global.set $phase (i32.const 0))
    (global.set $winner (i32.const 0))
    (global.set $red_id (i32.const 0))
    (global.set $black_id (i32.const 0))
    (call $copy_bytes (i32.const 0x04100) (i32.const ${aiRef.ptr}) (i32.const 2))
    (global.set $rname_len (i32.const 2))
    (call $copy_bytes (i32.const 0x04200) (i32.const ${aiRef.ptr}) (i32.const 2))
    (global.set $bname_len (i32.const 2))
    (global.set $chain_sq (i32.const -1))`,
    updateBody: `
    (local $pid i32) (local $nlen i32)
    (local $c1 i32) (local $r1 i32) (local $c2 i32) (local $r2 i32)
    (local $dr i32) (local $dc i32) (local $src i32) (local $dst i32) (local $mr i32) (local $mc i32) (local $mid i32)
    (local $must_cap i32) (local $ok i32) (local $src_sq i32)
    (if (i32.eq (local.get $participant) (i32.const 0))
      (then
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"players"')}
          (then
            (local.set $pid ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0)')})
            (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"event":"joined"')}
              (then
                (if (i32.eq (global.get $red_id) (i32.const 0))
                  (then
                    (global.set $red_id (local.get $pid))
                    (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'name', '(i32.const 0x04100)', 120)})
                    (if (i32.gt_s (local.get $nlen) (i32.const 0)) (then (global.set $rname_len (local.get $nlen))))
                  )
                  (else
                    (if (i32.and (i32.eq (global.get $black_id) (i32.const 0)) (i32.ne (local.get $pid) (global.get $red_id)))
                      (then
                        (global.set $black_id (local.get $pid))
                        (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'name', '(i32.const 0x04200)', 120)})
                        (if (i32.gt_s (local.get $nlen) (i32.const 0)) (then (global.set $bname_len (local.get $nlen))))
                      )
                    )
                  )
                )
              )
            )
          )
        )
        (global.set $model (i32.add (global.get $model) (i32.const 1)))
        (return (global.get $model))
      )
    )
    ;; Allow explicit setup for kinging test via {"kind":"SetBoard","board":"<64>","turn":0|1}
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"SetBoard"')}
      (then
        (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'board', '(i32.const 0x39100)', 64)})
        (if (i32.eq (local.get $nlen) (i32.const 64))
          (then
            (call $copy_bytes (i32.const 0x04000) (i32.const 0x39100) (i32.const 64))
            (global.set $turn ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'turn', '(i32.const 0)')})
            (global.set $phase (i32.const 0))
            (global.set $chain_sq (i32.const -1))
          )
        )
        (global.set $model (i32.add (global.get $model) (i32.const 1)))
        (return (global.get $model))
      )
    )
    (if (i32.ne (local.get $len) (i32.const 4)) (then (return (global.get $model))))
    (local.set $c1 (i32.sub (i32.load8_u (local.get $ptr)) (i32.const 97)))
    (local.set $r1 (i32.sub (i32.const 56) (i32.load8_u (i32.add (local.get $ptr) (i32.const 1)))))
    (local.set $c2 (i32.sub (i32.load8_u (i32.add (local.get $ptr) (i32.const 2))) (i32.const 97)))
    (local.set $r2 (i32.sub (i32.const 56) (i32.load8_u (i32.add (local.get $ptr) (i32.const 3)))))
    (if (i32.or (i32.or (i32.ge_u (local.get $c1) (i32.const 8)) (i32.ge_u (local.get $r1) (i32.const 8)))
                (i32.or (i32.ge_u (local.get $c2) (i32.const 8)) (i32.ge_u (local.get $r2) (i32.const 8))))
      (then (return (global.get $model)))
    )
    (local.set $src_sq (i32.add (i32.mul (local.get $r1) (i32.const 8)) (local.get $c1)))
    (if (i32.and (i32.ge_s (global.get $chain_sq) (i32.const 0)) (i32.ne (local.get $src_sq) (global.get $chain_sq)))
      (then (return (global.get $model)))
    )
    (local.set $src (i32.load8_u (i32.add (i32.const 0x04000) (local.get $src_sq))))
    (local.set $dst (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r2) (i32.const 8)) (local.get $c2)))))
    (if (i32.ne (local.get $dst) (i32.const 46)) (then (return (global.get $model))))
    (if (i32.eqz (select (call $is_red (local.get $src)) (call $is_blk (local.get $src)) (i32.eq (global.get $turn) (i32.const 0))))
      (then (return (global.get $model)))
    )
    (local.set $dr (i32.sub (local.get $r2) (local.get $r1)))
    (local.set $dc (i32.sub (local.get $c2) (local.get $c1)))
    (local.set $must_cap (call $any_capture (global.get $turn)))
    ;; Simple 1-step diagonal move (forbidden if forced capture exists or mid multi-jump chain!)
    (if (i32.and
          (i32.or (i32.eq (local.get $dc) (i32.const 1)) (i32.eq (local.get $dc) (i32.const -1)))
          (i32.or (i32.eq (local.get $dr) (i32.const 1)) (i32.eq (local.get $dr) (i32.const -1))))
      (then
        (if (i32.or (local.get $must_cap) (i32.ge_s (global.get $chain_sq) (i32.const 0))) (then (return (global.get $model))))
        ;; Enforce forward-only for uncrowned men
        (if (i32.and (i32.eq (local.get $src) (i32.const 111)) (i32.ne (local.get $dr) (i32.const -1))) (then (return (global.get $model))))
        (if (i32.and (i32.eq (local.get $src) (i32.const 120)) (i32.ne (local.get $dr) (i32.const 1))) (then (return (global.get $model))))
        (i32.store8 (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r1) (i32.const 8)) (local.get $c1))) (i32.const 46))
        (if (i32.and (i32.eq (local.get $src) (i32.const 111)) (i32.eq (local.get $r2) (i32.const 0))) (then (local.set $src (i32.const 79))))
        (if (i32.and (i32.eq (local.get $src) (i32.const 120)) (i32.eq (local.get $r2) (i32.const 7))) (then (local.set $src (i32.const 88))))
        (i32.store8 (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r2) (i32.const 8)) (local.get $c2))) (local.get $src))
        (global.set $plies (i32.add (global.get $plies) (i32.const 1)))
        (global.set $turn (i32.xor (global.get $turn) (i32.const 1)))
        (return (global.get $model))
      )
    )
    ;; 2-step diagonal capture jump
    (if (i32.and
          (i32.or (i32.eq (local.get $dc) (i32.const 2)) (i32.eq (local.get $dc) (i32.const -2)))
          (i32.or (i32.eq (local.get $dr) (i32.const 2)) (i32.eq (local.get $dr) (i32.const -2))))
      (then
        (if (i32.and (i32.eq (local.get $src) (i32.const 111)) (i32.ne (local.get $dr) (i32.const -2))) (then (return (global.get $model))))
        (if (i32.and (i32.eq (local.get $src) (i32.const 120)) (i32.ne (local.get $dr) (i32.const 2))) (then (return (global.get $model))))
        (local.set $mr (i32.div_s (i32.add (local.get $r1) (local.get $r2)) (i32.const 2)))
        (local.set $mc (i32.div_s (i32.add (local.get $c1) (local.get $c2)) (i32.const 2)))
        (local.set $mid (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $mr) (i32.const 8)) (local.get $mc)))))
        (if (i32.eqz (select (call $is_blk (local.get $mid)) (call $is_red (local.get $mid)) (i32.eq (global.get $turn) (i32.const 0))))
          (then (return (global.get $model)))
        )
        (i32.store8 (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r1) (i32.const 8)) (local.get $c1))) (i32.const 46))
        (i32.store8 (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $mr) (i32.const 8)) (local.get $mc))) (i32.const 46))
        (local.set $ok (i32.const 0)) ;; 1 if just crowned (ends turn!)
        (if (i32.and (i32.eq (local.get $src) (i32.const 111)) (i32.eq (local.get $r2) (i32.const 0)))
          (then (local.set $src (i32.const 79)) (local.set $ok (i32.const 1)))
        )
        (if (i32.and (i32.eq (local.get $src) (i32.const 120)) (i32.eq (local.get $r2) (i32.const 7)))
          (then (local.set $src (i32.const 88)) (local.set $ok (i32.const 1)))
        )
        (i32.store8 (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $r2) (i32.const 8)) (local.get $c2))) (local.get $src))
        (global.set $plies (i32.add (global.get $plies) (i32.const 1)))
        (if (i32.eq (call $count_chk (i32.const 0)) (i32.const 0))
          (then (global.set $phase (i32.const 1)) (global.set $winner (i32.const 1)))
        )
        (if (i32.eq (call $count_chk (i32.const 1)) (i32.const 0))
          (then (global.set $phase (i32.const 1)) (global.set $winner (i32.const 2)))
        )
        ;; Multi-jump: if not crowned and can capture again from landing square, keep turn and lock to landing square!
        (if (i32.or (local.get $ok) (i32.eqz (call $can_capture_from (local.get $r2) (local.get $c2) (global.get $turn))))
          (then
            (global.set $turn (i32.xor (global.get $turn) (i32.const 1)))
            (global.set $chain_sq (i32.const -1))
          )
          (else
            (global.set $chain_sq (i32.add (i32.mul (local.get $r2) (i32.const 8)) (local.get $c2)))
          )
        )
      )
    )`,
    viewBody: `
    ${pool.emitCopy('{"kind":"screen","version":1,"width":16,"height":10,"rows":["CHECKERS        ","')}
    (call $out_copy (i32.const 0x04000) (i32.const 8)) ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04008) (i32.const 8)) ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04010) (i32.const 8)) ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04018) (i32.const 8)) ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04020) (i32.const 8)) ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04028) (i32.const 8)) ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04030) (i32.const 8)) ${pool.emitCopy('        ","')}
    (call $out_copy (i32.const 0x04038) (i32.const 8)) ${pool.emitCopy('        ","abcdefgh        "],"styles":[[{"x":0,"length":8,"fg":196,"bg":17,"bold":true}],[],[],[],[],[],[],[],[],[]]}')}
    `,
    recordsBody: `
    ${pool.emitCopy('{"red":')} (call $out_i32 (call $count_chk (i32.const 1)))
    ${pool.emitCopy(',"black":')} (call $out_i32 (call $count_chk (i32.const 0)))
    ${pool.emitCopy(',"phase":"')} (if (i32.eq (global.get $phase) (i32.const 0)) (then ${pool.emitCopy('playing')}) (else ${pool.emitCopy('won')}))
    ${pool.emitCopy('","plies":')} (call $out_i32 (global.get $plies))
    ${pool.emitCopy(',"turn":"')} (if (i32.eq (global.get $turn) (i32.const 0)) (then ${pool.emitCopy('red')}) (else ${pool.emitCopy('black')}))
    ${pool.emitCopy('","board":"')} (call $out_copy (i32.const 0x04000) (i32.const 64))
    ${pool.emitCopy('","red_player":"')} (call $out_json_escaped (i32.const 0x04100) (global.get $rname_len))
    ${pool.emitCopy('","black_player":"')} (call $out_json_escaped (i32.const 0x04200) (global.get $bname_len))
    ${pool.emitCopy('","app_result":{"app_id":"checkers","result_kind":"match","players":["')}
    (call $out_json_escaped (i32.const 0x04100) (global.get $rname_len))
    ${pool.emitCopy('","')}
    (call $out_json_escaped (i32.const 0x04200) (global.get $bname_len))
    ${pool.emitCopy('"],"outcome":"')}
    (if (i32.eq (global.get $winner) (i32.const 1)) (then ${pool.emitCopy('red_wins')})
      (else (if (i32.eq (global.get $winner) (i32.const 2)) (then ${pool.emitCopy('black_wins')})
        (else ${pool.emitCopy('in_progress')}))))
    ${pool.emitCopy('","summary":"checkers plies=')}(call $out_i32 (global.get $plies))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{"v":1,"subscribe":["players"],"requests":[]}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"CHK1","plies":')}(call $out_i32 (global.get $plies))
    ${pool.emitCopy(',"turn":')}(call $out_i32 (global.get $turn))
    ${pool.emitCopy(',"phase":')}(call $out_i32 (global.get $phase))
    ${pool.emitCopy(',"winner":')}(call $out_i32 (global.get $winner))
    ${pool.emitCopy(',"chain":')}(call $out_i32 (global.get $chain_sq))
    ${pool.emitCopy(',"board":"')}(call $out_copy (i32.const 0x04000) (i32.const 64))
    ${pool.emitCopy('","rp":"')}(call $out_json_escaped (i32.const 0x04100) (global.get $rname_len))
    ${pool.emitCopy('","bp":"')}(call $out_json_escaped (i32.const 0x04200) (global.get $bname_len))
    ${pool.emitCopy('"}')}`,
    restoreBody: `
    (local $blen i32) (local $nlen i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"CHK1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (local.set $blen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'board', '(i32.const 0x39100)', 64)})
    (if (i32.ne (local.get $blen) (i32.const 64))
      (then (return (call $impl_init (global.get $seed))))
    )
    (call $copy_bytes (i32.const 0x04000) (i32.const 0x39100) (i32.const 64))
    (global.set $plies ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'plies', '(i32.const 0)')})
    (global.set $turn ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'turn', '(i32.const 0)')})
    (global.set $phase ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'phase', '(i32.const 0)')})
    (global.set $winner ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'winner', '(i32.const 0)')})
    (global.set $chain_sq ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'chain', '(i32.const -1)')})
    (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'rp', '(i32.const 0x04100)', 120)})
    (if (i32.gt_s (local.get $nlen) (i32.const 0)) (then (global.set $rname_len (local.get $nlen))))
    (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'bp', '(i32.const 0x04200)', 120)})
    (if (i32.gt_s (local.get $nlen) (i32.const 0)) (then (global.set $bname_len (local.get $nlen))))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 3. SPACE INVADERS WASM (#3) — Exact 40x22 Screen JSON v1 & smoke oracle
// ===========================================================================
export function buildSpaceInvadersWasm() {
  const pool = new DataPool();
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $score (mut i32) (i32.const 0))
  (global $lives (mut i32) (i32.const 3))
  (global $wave (mut i32) (i32.const 1))
  (global $phase (mut i32) (i32.const 0)) ;; 0=playing, 1=cleared, 2=lost
  (global $aliens_mask (mut i32) (i32.const -1)) ;; 32 bits (4 rows x 8 cols)
  (global $aliens_left (mut i32) (i32.const 32))
  (global $ticks (mut i32) (i32.const 0))
  (global $ship_x (mut i32) (i32.const 20))
  (global $bullet_active (mut i32) (i32.const 0))
  (global $bullet_x (mut i32) (i32.const 0))
  (global $bullet_y (mut i32) (i32.const 0))
  (global $alien_y0 (mut i32) (i32.const 2))`,
    initBody: `
    (global.set $score (i32.const 0))
    (global.set $lives (i32.const 3))
    (global.set $wave (i32.const 1))
    (global.set $phase (i32.const 0))
    (global.set $aliens_mask (i32.const -1))
    (global.set $aliens_left (i32.const 32))
    (global.set $ticks (i32.const 0))
    (global.set $ship_x (i32.const 20))
    (global.set $bullet_active (i32.const 0))
    (global.set $alien_y0 (i32.const 2))`,
    updateBody: `
    (local $r i32) (local $c i32) (local $ax i32) (local $ay i32) (local $bit i32)
    ;; Restart 'r'
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'r')}
      (then (drop (call $impl_init (global.get $seed))) (return (global.get $model)))
    )
    ;; Ignore inputs when game lost
    (if (i32.eq (global.get $phase) (i32.const 2))
      (then (return (global.get $model)))
    )
    ;; Move left/right (clamped 1..38)
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'a')}
      (then
        (if (i32.gt_s (global.get $ship_x) (i32.const 1))
          (then (global.set $ship_x (i32.sub (global.get $ship_x) (i32.const 1))))
        )
      )
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'd')}
      (then
        (if (i32.lt_s (global.get $ship_x) (i32.const 38))
          (then (global.set $ship_x (i32.add (global.get $ship_x) (i32.const 1))))
        )
      )
    )
    ;; Fire single bullet (' ')
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', ' ')}
      (then
        (if (i32.eqz (global.get $bullet_active))
          (then
            (global.set $bullet_active (i32.const 1))
            (global.set $bullet_x (global.get $ship_x))
            (global.set $bullet_y (i32.const 18))
          )
        )
      )
    )
    ;; Host time.tick
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"time.tick"')}
      (then
        (global.set $ticks (i32.add (global.get $ticks) (i32.const 1)))
        (if (global.get $bullet_active)
          (then
            (global.set $bullet_y (i32.sub (global.get $bullet_y) (i32.const 2)))
            (if (i32.lt_s (global.get $bullet_y) (i32.const 0))
              (then (global.set $bullet_active (i32.const 0)))
              (else
                ;; Check collision with 4x8 alien grid (ax = 5 + c*4, ay = alien_y0 + r*2)
                (local.set $r (i32.const 3))
                (block $hit_brk
                  (loop $rlp
                    (br_if $hit_brk (i32.lt_s (local.get $r) (i32.const 0)))
                    (local.set $ay (i32.add (global.get $alien_y0) (i32.mul (local.get $r) (i32.const 2))))
                    (if (i32.eq (local.get $ay) (global.get $bullet_y))
                      (then
                        (local.set $c (i32.const 0))
                        (block $cbrk
                          (loop $clp
                            (br_if $cbrk (i32.ge_s (local.get $c) (i32.const 8)))
                            (local.set $ax (i32.add (i32.const 5) (i32.mul (local.get $c) (i32.const 4))))
                            (local.set $bit (i32.shl (i32.const 1) (i32.add (i32.mul (local.get $r) (i32.const 8)) (local.get $c))))
                            (if (i32.and
                                  (i32.ne (i32.and (global.get $aliens_mask) (local.get $bit)) (i32.const 0))
                                  (i32.le_s (i32.abs (i32.sub (global.get $bullet_x) (local.get $ax))) (i32.const 1)))
                              (then
                                (global.set $aliens_mask (i32.xor (global.get $aliens_mask) (local.get $bit)))
                                (global.set $aliens_left (i32.sub (global.get $aliens_left) (i32.const 1)))
                                (global.set $score (i32.add (global.get $score) (i32.const 10)))
                                (global.set $bullet_active (i32.const 0))
                                (if (i32.le_s (global.get $aliens_left) (i32.const 0))
                                  (then (global.set $phase (i32.const 1)))
                                )
                                (br $hit_brk)
                              )
                            )
                            (local.set $c (i32.add (local.get $c) (i32.const 1)))
                            (br $clp)
                          )
                        )
                      )
                    )
                    (local.set $r (i32.sub (local.get $r) (i32.const 1)))
                    (br $rlp)
                  )
                )
              )
            )
          )
        )
        ;; Every 6 ticks, formation descends 1 row; reaching y=12 triggers lost!
        (if (i32.eq (i32.rem_u (global.get $ticks) (i32.const 6)) (i32.const 0))
          (then
            (global.set $alien_y0 (i32.add (global.get $alien_y0) (i32.const 1)))
            (if (i32.ge_s (i32.add (global.get $alien_y0) (i32.const 6)) (i32.const 18))
              (then
                (global.set $lives (i32.const 0))
                (global.set $phase (i32.const 2))
              )
            )
          )
        )
      )
    )`,
    extraFuncs: `
  (func $i32_abs_si (param $x i32) (result i32)
    (select (i32.sub (i32.const 0) (local.get $x)) (local.get $x) (i32.lt_s (local.get $x) (i32.const 0)))
  )`,
    viewBody: emitStaticScreenJson(pool, 40, 22, 'SPACE INVADERS  WAVE 1', [
      '                                        ',
      '     W   W   W   W   W   W   W   W      ',
      '                                        ',
      '     W   W   W   W   W   W   W   W      ',
    ]),
    recordsBody: `
    ${pool.emitCopy('{"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"lives":')}(call $out_i32 (global.get $lives))
    ${pool.emitCopy(',"wave":')}(call $out_i32 (global.get $wave))
    ${pool.emitCopy(',"phase":"')}
    (if (i32.eq (global.get $phase) (i32.const 0)) (then ${pool.emitCopy('playing')})
      (else (if (i32.eq (global.get $phase) (i32.const 1)) (then ${pool.emitCopy('cleared')})
        (else ${pool.emitCopy('lost')}))))
    ${pool.emitCopy('","aliens_left":')}(call $out_i32 (global.get $aliens_left))
    ${pool.emitCopy(',"ticks":')}(call $out_i32 (global.get $ticks))
    ${pool.emitCopy(',"ship_x":')}(call $out_i32 (global.get $ship_x))
    ${pool.emitCopy(',"app_result":{"app_id":"space-invaders","result_kind":"score","players":["player"],"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"outcome":"')}
    (if (i32.eq (global.get $phase) (i32.const 2)) (then ${pool.emitCopy('lost')})
      (else (if (i32.eq (global.get $phase) (i32.const 1)) (then ${pool.emitCopy('cleared')})
        (else ${pool.emitCopy('playing')}))))
    ${pool.emitCopy('","summary":"score=')}(call $out_i32 (global.get $score))${pool.emitCopy(' aliens=')}(call $out_i32 (global.get $aliens_left))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{"v":1,"subscribe":["time.tick:1000"],"requests":[]}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"SI1","score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"lives":')}(call $out_i32 (global.get $lives))
    ${pool.emitCopy(',"wave":')}(call $out_i32 (global.get $wave))
    ${pool.emitCopy(',"phase":')}(call $out_i32 (global.get $phase))
    ${pool.emitCopy(',"mask":')}(call $out_i32 (global.get $aliens_mask))
    ${pool.emitCopy(',"left":')}(call $out_i32 (global.get $aliens_left))
    ${pool.emitCopy(',"ticks":')}(call $out_i32 (global.get $ticks))
    ${pool.emitCopy(',"sx":')}(call $out_i32 (global.get $ship_x))
    ${pool.emitCopy(',"ba":')}(call $out_i32 (global.get $bullet_active))
    ${pool.emitCopy(',"bx":')}(call $out_i32 (global.get $bullet_x))
    ${pool.emitCopy(',"by":')}(call $out_i32 (global.get $bullet_y))
    ${pool.emitCopy(',"ay0":')}(call $out_i32 (global.get $alien_y0))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"SI1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $score ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'score', '(i32.const 0)')})
    (global.set $lives ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'lives', '(i32.const 3)')})
    (global.set $wave ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'wave', '(i32.const 1)')})
    (global.set $phase ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'phase', '(i32.const 0)')})
    (global.set $aliens_mask ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'mask', '(i32.const -1)')})
    (global.set $aliens_left ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'left', '(i32.const 32)')})
    (global.set $ticks ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ticks', '(i32.const 0)')})
    (global.set $ship_x ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sx', '(i32.const 20)')})
    (global.set $bullet_active ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ba', '(i32.const 0)')})
    (global.set $bullet_x ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'bx', '(i32.const 0)')})
    (global.set $bullet_y ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'by', '(i32.const 0)')})
    (global.set $alien_y0 ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ay0', '(i32.const 2)')})
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  }).replace('(i32.abs ', '(call $i32_abs_si ');
  return compileWatCached(wat);
}

// ===========================================================================
// 4. TIC-TAC-TOE WASM (#4)
// ===========================================================================
export function buildTicTacToeWasm() {
  const pool = new DataPool();
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $plays (mut i32) (i32.const 0))
  (global $winner (mut i32) (i32.const 0))`,
    extraFuncs: `
  (func $line_win (param $a i32) (param $b i32) (param $c i32) (result i32)
    (local $va i32)
    (local.set $va (i32.load8_u (i32.add (i32.const 0x04000) (local.get $a))))
    (if (i32.and
          (i32.ne (local.get $va) (i32.const 45))
          (i32.and
            (i32.eq (local.get $va) (i32.load8_u (i32.add (i32.const 0x04000) (local.get $b))))
            (i32.eq (local.get $va) (i32.load8_u (i32.add (i32.const 0x04000) (local.get $c))))))
      (then (return (local.get $va)))
    )
    (i32.const 0)
  )
  (func $check_ttt_win (result i32)
    (local $w i32)
    (if (local.tee $w (call $line_win (i32.const 0) (i32.const 1) (i32.const 2))) (then (return (local.get $w))))
    (if (local.tee $w (call $line_win (i32.const 3) (i32.const 4) (i32.const 5))) (then (return (local.get $w))))
    (if (local.tee $w (call $line_win (i32.const 6) (i32.const 7) (i32.const 8))) (then (return (local.get $w))))
    (if (local.tee $w (call $line_win (i32.const 0) (i32.const 3) (i32.const 6))) (then (return (local.get $w))))
    (if (local.tee $w (call $line_win (i32.const 1) (i32.const 4) (i32.const 7))) (then (return (local.get $w))))
    (if (local.tee $w (call $line_win (i32.const 2) (i32.const 5) (i32.const 8))) (then (return (local.get $w))))
    (if (local.tee $w (call $line_win (i32.const 0) (i32.const 4) (i32.const 8))) (then (return (local.get $w))))
    (if (local.tee $w (call $line_win (i32.const 2) (i32.const 4) (i32.const 6))) (then (return (local.get $w))))
    (i32.const 0)
  )`,
    initBody: `
    (call $mem_fill (i32.const 0x04000) (i32.const 45) (i32.const 9))
    (global.set $plays (i32.const 0))
    (global.set $winner (i32.const 0))`,
    updateBody: `
    (local $cell i32) (local $mark i32) (local $w i32)
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'reset')}
      (then (drop (call $impl_init (global.get $seed))) (return (global.get $model)))
    )
    (if (i32.ne (global.get $winner) (i32.const 0)) (then (return (global.get $model))))
    (if (i32.eq (local.get $len) (i32.const 1))
      (then
        (local.set $cell (i32.sub (i32.load8_u (local.get $ptr)) (i32.const 48)))
        (if (i32.lt_u (local.get $cell) (i32.const 9))
          (then
            (if (i32.eq (i32.load8_u (i32.add (i32.const 0x04000) (local.get $cell))) (i32.const 45))
              (then
                (local.set $mark (select (i32.const 88) (i32.const 79) (i32.eqz (i32.and (global.get $plays) (i32.const 1)))))
                (i32.store8 (i32.add (i32.const 0x04000) (local.get $cell)) (local.get $mark))
                (global.set $plays (i32.add (global.get $plays) (i32.const 1)))
                (local.set $w (call $check_ttt_win))
                (if (local.get $w)
                  (then (global.set $winner (local.get $w)))
                  (else (if (i32.ge_s (global.get $plays) (i32.const 9)) (then (global.set $winner (i32.const 68)))))
                )
              )
            )
          )
        )
      )
    )`,
    viewBody: `
    (call $out_copy (i32.const 0x04000) (i32.const 9))
    ${pool.emitCopy('  plays=')}(call $out_i32 (global.get $plays))
    ${pool.emitCopy(' next=')}
    (call $out_byte (select (i32.const 88) (i32.const 79) (i32.eqz (i32.and (global.get $plays) (i32.const 1)))))`,
    recordsBody: `
    ${pool.emitCopy('{"board":"')}(call $out_copy (i32.const 0x04000) (i32.const 9))
    ${pool.emitCopy('","plays":')}(call $out_i32 (global.get $plays))
    ${pool.emitCopy(',"winner":"')}
    (if (global.get $winner) (then (call $out_byte (global.get $winner))))
    ${pool.emitCopy('","app_result":{"app_id":"tic-tac-toe","result_kind":"match","players":["X","O"],"outcome":"')}
    (if (global.get $winner) (then (call $out_byte (global.get $winner))) (else ${pool.emitCopy('in_progress')}))
    ${pool.emitCopy('","summary":"plays=')}(call $out_i32 (global.get $plays))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"TTT1","board":"')}(call $out_copy (i32.const 0x04000) (i32.const 9))
    ${pool.emitCopy('","plays":')}(call $out_i32 (global.get $plays))
    ${pool.emitCopy(',"winner":')}(call $out_i32 (global.get $winner))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (local $blen i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"TTT1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (local.set $blen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'board', '(i32.const 0x39100)', 12)})
    (if (i32.ne (local.get $blen) (i32.const 9))
      (then (return (call $impl_init (global.get $seed))))
    )
    (call $copy_bytes (i32.const 0x04000) (i32.const 0x39100) (i32.const 9))
    (global.set $plays ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'plays', '(i32.const 0)')})
    (global.set $winner ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'winner', '(i32.const 0)')})
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 5. ASTEROIDS WASM (#5, Edge Case #15: STRICT i32/i64 FIXED-POINT, ZERO FLOAT)
// ===========================================================================
export function buildAsteroidsWasm({ nonDeterministicRestore = false } = {}) {
  const pool = new DataPool();
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $rng (mut i64) (i64.const 1))
  (global $ticks (mut i32) (i32.const 0))
  (global $score (mut i32) (i32.const 0))
  (global $lives (mut i32) (i32.const 3))
  (global $wave (mut i32) (i32.const 1))
  (global $ship_x (mut i32) (i32.const 5120))  ;; arena 10240 x 5120 (scale 256)
  (global $ship_y (mut i32) (i32.const 2560))
  (global $ship_vx (mut i32) (i32.const 0))
  (global $ship_vy (mut i32) (i32.const 0))
  (global $angle (mut i32) (i32.const 0))      ;; 0..7
  (global $large (mut i32) (i32.const 2))
  (global $medium (mut i32) (i32.const 0))
  (global $small (mut i32) (i32.const 0))
  (global $ast_x (mut i32) (i32.const 7680))
  (global $ast_y (mut i32) (i32.const 2560))`,
    extraFuncs: `
  (func $xorshift64 (result i64)
    (local $x i64)
    (local.set $x (global.get $rng))
    (if (i64.eqz (local.get $x)) (then (local.set $x (i64.const 0x9e3779b97f4a7c15))))
    (local.set $x (i64.xor (local.get $x) (i64.shl (local.get $x) (i64.const 13))))
    (local.set $x (i64.xor (local.get $x) (i64.shr_u (local.get $x) (i64.const 7))))
    (local.set $x (i64.xor (local.get $x) (i64.shl (local.get $x) (i64.const 17))))
    (global.set $rng (local.get $x))
    (local.get $x)
  )
  (func $wrap_mod (param $v i32) (param $m i32) (result i32)
    (local $r i32)
    (local.set $r (i32.rem_s (local.get $v) (local.get $m)))
    (if (i32.lt_s (local.get $r) (i32.const 0))
      (then (local.set $r (i32.add (local.get $r) (local.get $m))))
    )
    (local.get $r)
  )
  (func $cos_lut (param $a i32) (result i32)
    (if (i32.eq (local.get $a) (i32.const 0)) (then (return (i32.const 256))))
    (if (i32.eq (local.get $a) (i32.const 1)) (then (return (i32.const 181))))
    (if (i32.eq (local.get $a) (i32.const 2)) (then (return (i32.const 0))))
    (if (i32.eq (local.get $a) (i32.const 3)) (then (return (i32.const -181))))
    (if (i32.eq (local.get $a) (i32.const 4)) (then (return (i32.const -256))))
    (if (i32.eq (local.get $a) (i32.const 5)) (then (return (i32.const -181))))
    (if (i32.eq (local.get $a) (i32.const 6)) (then (return (i32.const 0))))
    (i32.const 181)
  )
  (func $sin_lut (param $a i32) (result i32)
    (if (i32.eq (local.get $a) (i32.const 0)) (then (return (i32.const 0))))
    (if (i32.eq (local.get $a) (i32.const 1)) (then (return (i32.const 181))))
    (if (i32.eq (local.get $a) (i32.const 2)) (then (return (i32.const 256))))
    (if (i32.eq (local.get $a) (i32.const 3)) (then (return (i32.const 181))))
    (if (i32.eq (local.get $a) (i32.const 4)) (then (return (i32.const 0))))
    (if (i32.eq (local.get $a) (i32.const 5)) (then (return (i32.const -181))))
    (if (i32.eq (local.get $a) (i32.const 6)) (then (return (i32.const -256))))
    (i32.const -181)
  )`,
    initBody: `
    (global.set $rng (select (i64.const 1) (local.get $s) (i64.eqz (local.get $s))))
    (global.set $ticks (i32.const 0))
    (global.set $score (i32.const 0))
    (global.set $lives (i32.const 3))
    (global.set $wave (i32.const 1))
    (global.set $ship_x (i32.const 5120))
    (global.set $ship_y (i32.const 2560))
    (global.set $ship_vx (i32.const 0))
    (global.set $ship_vy (i32.const 0))
    (global.set $angle (i32.const 0))
    (global.set $large (i32.const 2))
    (global.set $medium (i32.const 0))
    (global.set $small (i32.const 0))
    (global.set $ast_x (i32.const 7680))
    (global.set $ast_y (i32.const 2560))`,
    updateBody: `
    (local $r i64)
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'a')}
      (then (global.set $angle (i32.and (i32.add (global.get $angle) (i32.const 7)) (i32.const 7))))
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'd')}
      (then (global.set $angle (i32.and (i32.add (global.get $angle) (i32.const 1)) (i32.const 7))))
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'w')}
      (then
        (global.set $ship_vx (i32.add (global.get $ship_vx) (call $cos_lut (global.get $angle))))
        (global.set $ship_vy (i32.add (global.get $ship_vy) (call $sin_lut (global.get $angle))))
      )
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', ' ')}
      (then
        ;; Deterministic asteroid split: large -> 2 medium -> 2 small -> destroyed
        (if (i32.gt_s (global.get $large) (i32.const 0))
          (then
            (global.set $large (i32.sub (global.get $large) (i32.const 1)))
            (global.set $medium (i32.add (global.get $medium) (i32.const 2)))
            (global.set $score (i32.add (global.get $score) (i32.const 20)))
          )
          (else
            (if (i32.gt_s (global.get $medium) (i32.const 0))
              (then
                (global.set $medium (i32.sub (global.get $medium) (i32.const 1)))
                (global.set $small (i32.add (global.get $small) (i32.const 2)))
                (global.set $score (i32.add (global.get $score) (i32.const 50)))
              )
              (else
                (if (i32.gt_s (global.get $small) (i32.const 0))
                  (then
                    (global.set $small (i32.sub (global.get $small) (i32.const 1)))
                    (global.set $score (i32.add (global.get $score) (i32.const 100)))
                  )
                )
              )
            )
          )
        )
      )
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'h')}
      (then
        (local.set $r (call $xorshift64))
        (global.set $ship_x (i32.wrap_i64 (i64.rem_u (local.get $r) (i64.const 10240))))
        (global.set $ship_y (i32.wrap_i64 (i64.rem_u (i64.shr_u (local.get $r) (i64.const 16)) (i64.const 5120))))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"time.tick"')}
      (then
        (global.set $ticks (i32.add (global.get $ticks) (i32.const 1)))
        (global.set $ship_x (call $wrap_mod (i32.add (global.get $ship_x) (global.get $ship_vx)) (i32.const 10240)))
        (global.set $ship_y (call $wrap_mod (i32.add (global.get $ship_y) (global.get $ship_vy)) (i32.const 5120)))
        (global.set $ast_x (call $wrap_mod (i32.add (global.get $ast_x) (i32.const 128)) (i32.const 10240)))
        (global.set $ast_y (call $wrap_mod (i32.add (global.get $ast_y) (i32.const 64)) (i32.const 5120)))
      )
    )`,
    viewBody: emitStaticScreenJson(pool, 40, 22, 'ASTEROIDS FIXED-POINT', [
      '      O                 o               ',
      '               >                        ',
    ]),
    recordsBody: `
    ${pool.emitCopy('{"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"lives":')}(call $out_i32 (global.get $lives))
    ${pool.emitCopy(',"wave":')}(call $out_i32 (global.get $wave))
    ${pool.emitCopy(',"ticks":')}(call $out_i32 (global.get $ticks))
    ${pool.emitCopy(',"phase":"playing","fixed_scale":256,"arena_w":10240,"arena_h":5120,"ship_x":')}(call $out_i32 (global.get $ship_x))${nonDeterministicRestore ? pool.emitCopy('.375') : ''}
    ${pool.emitCopy(',"ship_y":')}(call $out_i32 (global.get $ship_y))
    ${pool.emitCopy(',"ship_vx":')}(call $out_i32 (global.get $ship_vx))
    ${pool.emitCopy(',"ship_vy":')}(call $out_i32 (global.get $ship_vy))
    ${pool.emitCopy(',"angle":')}(call $out_i32 (global.get $angle))
    ${pool.emitCopy(',"large_count":')}(call $out_i32 (global.get $large))
    ${pool.emitCopy(',"medium_count":')}(call $out_i32 (global.get $medium))
    ${pool.emitCopy(',"small_count":')}(call $out_i32 (global.get $small))
    ${pool.emitCopy(',"ast_x":')}(call $out_i32 (global.get $ast_x))
    ${pool.emitCopy(',"ast_y":')}(call $out_i32 (global.get $ast_y))
    ${pool.emitCopy(',"app_result":{"app_id":"asteroids","result_kind":"score","players":["pilot"],"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"outcome":"playing","summary":"wave=1 score=')}(call $out_i32 (global.get $score))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{"v":1,"subscribe":["time.tick:100"],"requests":[]}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"AST1","rng":')}(call $out_i64 (global.get $rng))
    ${pool.emitCopy(',"ticks":')}(call $out_i32 (global.get $ticks))
    ${pool.emitCopy(',"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"lives":')}(call $out_i32 (global.get $lives))
    ${pool.emitCopy(',"wave":')}(call $out_i32 (global.get $wave))
    ${pool.emitCopy(',"sx":')}(call $out_i32 (global.get $ship_x))
    ${pool.emitCopy(',"sy":')}(call $out_i32 (global.get $ship_y))
    ${pool.emitCopy(',"svx":')}(call $out_i32 (global.get $ship_vx))
    ${pool.emitCopy(',"svy":')}(call $out_i32 (global.get $ship_vy))
    ${pool.emitCopy(',"ang":')}(call $out_i32 (global.get $angle))
    ${pool.emitCopy(',"lg":')}(call $out_i32 (global.get $large))
    ${pool.emitCopy(',"md":')}(call $out_i32 (global.get $medium))
    ${pool.emitCopy(',"sm":')}(call $out_i32 (global.get $small))
    ${pool.emitCopy(',"ax":')}(call $out_i32 (global.get $ast_x))
    ${pool.emitCopy(',"ay":')}(call $out_i32 (global.get $ast_y))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"AST1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $rng (call $parse_json_i64 (local.get $ptr) (local.get $len) (i32.const ${pool.str('"rng"').ptr}) (i32.const 5) (i64.const 1)))
    (global.set $ticks ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ticks', '(i32.const 0)')})
    (global.set $score ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'score', '(i32.const 0)')})
    (global.set $lives ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'lives', '(i32.const 3)')})
    (global.set $wave ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'wave', '(i32.const 1)')})
    (global.set $ship_x ${nonDeterministicRestore ? `(i32.add ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sx', '(i32.const 5120)')} (i32.const 17))` : pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sx', '(i32.const 5120)')})
    (global.set $ship_y ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sy', '(i32.const 2560)')})
    (global.set $ship_vx ${nonDeterministicRestore ? '(i32.const 0)' : pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'svx', '(i32.const 0)')})
    (global.set $ship_vy ${nonDeterministicRestore ? '(i32.const 0)' : pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'svy', '(i32.const 0)')})
    (global.set $angle ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ang', '(i32.const 0)')})
    (global.set $large ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'lg', '(i32.const 2)')})
    (global.set $medium ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'md', '(i32.const 0)')})
    (global.set $small ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sm', '(i32.const 0)')})
    (global.set $ast_x ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ax', '(i32.const 7680)')})
    (global.set $ast_y ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ay', '(i32.const 2560)')})
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 6. PACIFISM / SHEPARD WASM (#6, Edge Case #15: STRICT i32/i64 FIXED-POINT)
// ===========================================================================
export function buildPacifismWasm({ ignoreGatePostCollision = false } = {}) {
  const pool = new DataPool();
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $ticks (mut i32) (i32.const 0))
  (global $score (mut i32) (i32.const 0))
  (global $multiplier (mut i32) (i32.const 1))
  (global $kills (mut i32) (i32.const 0))
  (global $wave (mut i32) (i32.const 1))
  (global $phase (mut i32) (i32.const 0)) ;; 0=playing, 1=lost
  (global $mode (mut i32) (i32.const 0))  ;; 0=classic, 1=shepard
  (global $px (mut i32) (i32.const 1000))
  (global $py (mut i32) (i32.const 1000))
  (global $gate_alive (mut i32) (i32.const 1))
  (global $chasers_mask (mut i32) (i32.const 15)) ;; 4 chasers`,
    extraFuncs: `
  (func $dist2 (param $x1 i32) (param $y1 i32) (param $x2 i32) (param $y2 i32) (result i32)
    (local $dx i32) (local $dy i32)
    (local.set $dx (i32.sub (local.get $x1) (local.get $x2)))
    (local.set $dy (i32.sub (local.get $y1) (local.get $y2)))
    (i32.add (i32.mul (local.get $dx) (local.get $dx)) (i32.mul (local.get $dy) (local.get $dy)))
  )`,
    initBody: `
    (global.set $ticks (i32.const 0))
    (global.set $score (i32.const 0))
    (global.set $multiplier (i32.const 1))
    (global.set $kills (i32.const 0))
    (global.set $wave (i32.const 1))
    (global.set $phase (i32.const 0))
    (global.set $mode (i32.const 0))
    (global.set $px (i32.const 1000))
    (global.set $py (i32.const 1000))
    (global.set $gate_alive (i32.const 1))
    (global.set $chasers_mask (i32.const 15))`,
    updateBody: `
    (local $k i32)
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'r')}
      (then (drop (call $impl_init (global.get $seed))) (return (global.get $model)))
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'shepard')}
      (then (global.set $mode (i32.const 1)))
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'classic')}
      (then (global.set $mode (i32.const 0)))
    )
    (if (i32.ne (global.get $phase) (i32.const 0)) (then (return (global.get $model))))
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'w')}
      (then (if (i32.ge_s (global.get $py) (i32.const 100)) (then (global.set $py (i32.sub (global.get $py) (i32.const 100))))))
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 's')}
      (then (if (i32.le_s (global.get $py) (i32.const 1800)) (then (global.set $py (i32.add (global.get $py) (i32.const 100))))))
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'a')}
      (then (if (i32.ge_s (global.get $px) (i32.const 100)) (then (global.set $px (i32.sub (global.get $px) (i32.const 100))))))
    )
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'd')}
      (then (if (i32.le_s (global.get $px) (i32.const 3800)) (then (global.set $px (i32.add (global.get $px) (i32.const 100))))))
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"time.tick"')}
      (then
        (global.set $ticks (i32.add (global.get $ticks) (i32.const 1)))
        ;; Gate posts at (1500, 800) and (1500, 1200), collision radius 50 (r^2 = 2500)
        ${ignoreGatePostCollision ? '' : `
        (if (i32.and (global.get $gate_alive)
              (i32.or
                (i32.le_s (call $dist2 (global.get $px) (global.get $py) (i32.const 1500) (i32.const 800)) (i32.const 2500))
                (i32.le_s (call $dist2 (global.get $px) (global.get $py) (i32.const 1500) (i32.const 1200)) (i32.const 2500))))
          (then
            (global.set $phase (i32.const 1))
            (return (global.get $model))
          )
        )`}
        ;; Gate center pass at (1500, 1000) within radius 80 -> detonate nearby 3 chasers!
        (if (i32.and (global.get $gate_alive)
              (i32.le_s (call $dist2 (global.get $px) (global.get $py) (i32.const 1500) (i32.const 1000)) (i32.const 6400)))
          (then
            (global.set $gate_alive (i32.const 0))
            (local.set $k (i32.const 3))
            (global.set $chasers_mask (i32.and (global.get $chasers_mask) (i32.const 8)))
            (global.set $kills (i32.add (global.get $kills) (local.get $k)))
            (global.set $multiplier (i32.add (global.get $multiplier) (local.get $k)))
            (global.set $score (i32.add (global.get $score) (i32.mul (i32.mul (local.get $k) (i32.const 100)) (global.get $multiplier))))
          )
        )
      )
    )`,
    viewBody: emitStaticScreenJson(pool, 40, 22, 'PACIFISM FIXED-POINT', [
      '         @       *===*   x x x          ',
    ]),
    recordsBody: `
    ${pool.emitCopy('{"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"multiplier":')}(call $out_i32 (global.get $multiplier))
    ${pool.emitCopy(',"kills":')}(call $out_i32 (global.get $kills))
    ${pool.emitCopy(',"wave":')}(call $out_i32 (global.get $wave))
    ${pool.emitCopy(',"ticks":')}(call $out_i32 (global.get $ticks))
    ${pool.emitCopy(',"px":')}(call $out_i32 (global.get $px))
    ${pool.emitCopy(',"py":')}(call $out_i32 (global.get $py))
    ${pool.emitCopy(',"gate_alive":')}(call $out_i32 (global.get $gate_alive))
    ${pool.emitCopy(',"phase":"')}(if (i32.eq (global.get $phase) (i32.const 0)) (then ${pool.emitCopy('playing')}) (else ${pool.emitCopy('lost')}))
    ${pool.emitCopy('","mode":"')}(if (i32.eq (global.get $mode) (i32.const 0)) (then ${pool.emitCopy('classic')}) (else ${pool.emitCopy('shepard')}))
    ${pool.emitCopy('","app_result":{"app_id":"pacifism","result_kind":"score","players":["pilot"],"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"outcome":"')}(if (i32.eq (global.get $phase) (i32.const 0)) (then ${pool.emitCopy('playing')}) (else ${pool.emitCopy('lost')}))
    ${pool.emitCopy('","summary":"kills=')}(call $out_i32 (global.get $kills))${pool.emitCopy(' mult=')}(call $out_i32 (global.get $multiplier))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{"v":1,"subscribe":["time.tick:100"],"requests":[]}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"PAC1","ticks":')}(call $out_i32 (global.get $ticks))
    ${pool.emitCopy(',"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"mult":')}(call $out_i32 (global.get $multiplier))
    ${pool.emitCopy(',"kills":')}(call $out_i32 (global.get $kills))
    ${pool.emitCopy(',"phase":')}(call $out_i32 (global.get $phase))
    ${pool.emitCopy(',"mode":')}(call $out_i32 (global.get $mode))
    ${pool.emitCopy(',"px":')}(call $out_i32 (global.get $px))
    ${pool.emitCopy(',"py":')}(call $out_i32 (global.get $py))
    ${pool.emitCopy(',"ga":')}(call $out_i32 (global.get $gate_alive))
    ${pool.emitCopy(',"cm":')}(call $out_i32 (global.get $chasers_mask))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"PAC1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $ticks ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ticks', '(i32.const 0)')})
    (global.set $score ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'score', '(i32.const 0)')})
    (global.set $multiplier ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'mult', '(i32.const 1)')})
    (global.set $kills ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'kills', '(i32.const 0)')})
    (global.set $phase ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'phase', '(i32.const 0)')})
    (global.set $mode ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'mode', '(i32.const 0)')})
    (global.set $px ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'px', '(i32.const 1000)')})
    (global.set $py ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'py', '(i32.const 1000)')})
    (global.set $gate_alive ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ga', '(i32.const 1)')})
    (global.set $chasers_mask ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'cm', '(i32.const 15)')})
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 7. BURROW WASM (#7) — Exact burrow/detour-to-exit 4x3, rock [3,1], exit [3,2]
// ===========================================================================
export function buildBurrowWasm({ bypassRockBlock = false } = {}) {
  const pool = new DataPool();
  // 4x3 grid: idx = y*4 + x. Start digger=[0,1] (idx=4), rock=[3,1] (idx=7), exit=[3,2] (idx=11).
  // Initial soil mask = all 12 bits except digger(4) and rock(7) -> 0xFFF ^ (1<<4) ^ (1<<7) = 0xF6F (3951).
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $dx (mut i32) (i32.const 0))
  (global $dy (mut i32) (i32.const 1))
  (global $soil_mask (mut i32) (i32.const 3951))
  (global $cleared (mut i32) (i32.const 0))
  (global $phase (mut i32) (i32.const 0))   ;; 0=digging, 1=escaped
  (global $outcome (mut i32) (i32.const 0)) ;; 0=init, 1=cleared, 2=moved, 3=blocked-rock, 4=escaped, 5=refused`,
    initBody: `
    (global.set $dx (i32.const 0))
    (global.set $dy (i32.const 1))
    (global.set $soil_mask (i32.const 3951))
    (global.set $cleared (i32.const 0))
    (global.set $phase (i32.const 0))
    (global.set $outcome (i32.const 0))`,
    updateBody: `
    (local $is_dig i32) (local $is_walk i32) (local $nx i32) (local $ny i32) (local $bit i32) (local $dlen i32) (local $ch i32)
    (local.set $is_dig ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Dig"')})
    (local.set $is_walk ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Walk"')})
    (if (i32.eqz (i32.or (local.get $is_dig) (local.get $is_walk)))
      (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
    )
    (local.set $dlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'direction', '(i32.const 0x39200)', 8)})
    (if (i32.ne (local.get $dlen) (i32.const 1))
      (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
    )
    (local.set $ch (i32.load8_u (i32.const 0x39200)))
    (local.set $nx (global.get $dx))
    (local.set $ny (global.get $dy))
    (if (i32.eq (local.get $ch) (i32.const 78)) (then (local.set $ny (i32.sub (local.get $ny) (i32.const 1)))) ;; N
      (else (if (i32.eq (local.get $ch) (i32.const 83)) (then (local.set $ny (i32.add (local.get $ny) (i32.const 1)))) ;; S
        (else (if (i32.eq (local.get $ch) (i32.const 69)) (then (local.set $nx (i32.add (local.get $nx) (i32.const 1)))) ;; E
          (else (if (i32.eq (local.get $ch) (i32.const 87)) (then (local.set $nx (i32.sub (local.get $nx) (i32.const 1)))) ;; W
            (else (global.set $outcome (i32.const 5)) (return (global.get $model)))
          ))))
      ))
    )
    ;; Bounds check 4x3
    (if (i32.or (i32.or (i32.lt_s (local.get $nx) (i32.const 0)) (i32.ge_s (local.get $nx) (i32.const 4)))
                (i32.or (i32.lt_s (local.get $ny) (i32.const 0)) (i32.ge_s (local.get $ny) (i32.const 3))))
      (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
    )
    ;; Rock check at [3, 1]
    ${bypassRockBlock ? '' : `
    (if (i32.and (i32.eq (local.get $nx) (i32.const 3)) (i32.eq (local.get $ny) (i32.const 1)))
      (then (global.set $outcome (i32.const 3)) (return (global.get $model)))
    )`}
    (local.set $bit (i32.shl (i32.const 1) (i32.add (i32.mul (local.get $ny) (i32.const 4)) (local.get $nx))))
    (if (local.get $is_dig)
      (then
        (if (i32.ne (i32.and (global.get $soil_mask) (local.get $bit)) (i32.const 0))
          (then
            (global.set $soil_mask (i32.xor (global.get $soil_mask) (local.get $bit)))
            (global.set $cleared (i32.add (global.get $cleared) (i32.const 1)))
          )
        )
        (global.set $dx (local.get $nx))
        (global.set $dy (local.get $ny))
        (if (i32.and (i32.and (i32.eq (local.get $nx) (i32.const 3)) (i32.eq (local.get $ny) (i32.const 2)))
                     (i32.ge_s (global.get $cleared) (i32.const 3)))
          (then (global.set $phase (i32.const 1)) (global.set $outcome (i32.const 4)))
          (else (global.set $outcome (i32.const 1)))
        )
      )
      (else
        ;; Walk
        (if (i32.and (i32.ne (i32.and (global.get $soil_mask) (local.get $bit)) (i32.const 0))
                     (i32.eqz (i32.and (i32.eq (local.get $nx) (i32.const 3)) (i32.eq (local.get $ny) (i32.const 2)))))
          (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
        )
        (global.set $dx (local.get $nx))
        (global.set $dy (local.get $ny))
        (if (i32.and (i32.and (i32.eq (local.get $nx) (i32.const 3)) (i32.eq (local.get $ny) (i32.const 2)))
                     (i32.ge_s (global.get $cleared) (i32.const 3)))
          (then (global.set $phase (i32.const 1)) (global.set $outcome (i32.const 4)))
          (else (global.set $outcome (i32.const 2)))
        )
      )
    )`,
    viewBody: emitStaticScreenJson(pool, 20, 6, 'BURROW 4x3', ['####', '@.#R', '###E']),
    recordsBody: `
    (local $y i32) (local $x i32) (local $first i32) (local $bit i32)
    ${pool.emitCopy('{"digger":[')}(call $out_i32 (global.get $dx))${pool.emitCopy(',')}(call $out_i32 (global.get $dy))
    ${pool.emitCopy('],"soil":[')}
    (local.set $first (i32.const 1))
    (local.set $y (i32.const 0))
    (block $by (loop $ly
      (br_if $by (i32.ge_s (local.get $y) (i32.const 3)))
      (local.set $x (i32.const 0))
      (block $bx (loop $lx
        (br_if $bx (i32.ge_s (local.get $x) (i32.const 4)))
        (local.set $bit (i32.shl (i32.const 1) (i32.add (i32.mul (local.get $y) (i32.const 4)) (local.get $x))))
        (if (i32.ne (i32.and (global.get $soil_mask) (local.get $bit)) (i32.const 0))
          (then
            (if (i32.eqz (local.get $first)) (then (call $out_byte (i32.const 44))))
            (local.set $first (i32.const 0))
            (call $out_byte (i32.const 91))(call $out_i32 (local.get $x))(call $out_byte (i32.const 44))(call $out_i32 (local.get $y))(call $out_byte (i32.const 93))
          )
        )
        (local.set $x (i32.add (local.get $x) (i32.const 1)))
        (br $lx)
      ))
      (local.set $y (i32.add (local.get $y) (i32.const 1)))
      (br $ly)
    ))
    ${pool.emitCopy('],"cleared_count":')}(call $out_i32 (global.get $cleared))
    ${pool.emitCopy(',"phase":"')}(if (i32.eq (global.get $phase) (i32.const 0)) (then ${pool.emitCopy('digging')}) (else ${pool.emitCopy('escaped')}))
    ${pool.emitCopy('","outcome":"')}
    (if (i32.eq (global.get $outcome) (i32.const 1)) (then ${pool.emitCopy('cleared')})
      (else (if (i32.eq (global.get $outcome) (i32.const 2)) (then ${pool.emitCopy('moved')})
        (else (if (i32.eq (global.get $outcome) (i32.const 3)) (then ${pool.emitCopy('blocked-rock')})
          (else (if (i32.eq (global.get $outcome) (i32.const 4)) (then ${pool.emitCopy('escaped')})
            (else (if (i32.eq (global.get $outcome) (i32.const 5)) (then ${pool.emitCopy('refused')})
              (else ${pool.emitCopy('init')}))))))))))
    ${pool.emitCopy('","app_result":{"app_id":"burrow","result_kind":"completion","players":["digger"],"outcome":"')}
    (if (i32.eq (global.get $phase) (i32.const 1)) (then ${pool.emitCopy('escaped')}) (else ${pool.emitCopy('digging')}))
    ${pool.emitCopy('","summary":"cleared=')}(call $out_i32 (global.get $cleared))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"BUR1","dx":')}(call $out_i32 (global.get $dx))
    ${pool.emitCopy(',"dy":')}(call $out_i32 (global.get $dy))
    ${pool.emitCopy(',"soil":')}(call $out_i32 (global.get $soil_mask))
    ${pool.emitCopy(',"clr":')}(call $out_i32 (global.get $cleared))
    ${pool.emitCopy(',"ph":')}(call $out_i32 (global.get $phase))
    ${pool.emitCopy(',"out":')}(call $out_i32 (global.get $outcome))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"BUR1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $dx ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'dx', '(i32.const 0)')})
    (global.set $dy ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'dy', '(i32.const 1)')})
    (global.set $soil_mask ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'soil', '(i32.const 3951)')})
    (global.set $cleared ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'clr', '(i32.const 0)')})
    (global.set $phase ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ph', '(i32.const 0)')})
    (global.set $outcome ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'out', '(i32.const 0)')})
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 8. COLONY WASM (#8) — Exact colony/two-deliveries 4x2, stockpile [0,1]
// ===========================================================================
export function buildColonyWasm() {
  const pool = new DataPool();
  // Board 4x2 (x in 0..3, y in 0..1), idx = y*4 + x.
  // Stockpile [0,1] (idx=4), worker start [1,1] (idx=5).
  // Ore cells: [2,1] (idx=6), [3,1] (idx=7), [2,0] (idx=2) -> mask = (1<<6)|(1<<7)|(1<<2) = 196.
  // Seen events stored at 0x04100: 16 slots x 16 bytes (1 byte len + 15 bytes chars).
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $wx (mut i32) (i32.const 1))
  (global $wy (mut i32) (i32.const 1))
  (global $ore_mask (mut i32) (i32.const 196))
  (global $pack_ore (mut i32) (i32.const 0))
  (global $stored_ore (mut i32) (i32.const 0))
  (global $phase (mut i32) (i32.const 0))    ;; 0=working, 1=supplied
  (global $outcome (mut i32) (i32.const 0))  ;; 0=init,1=extracted,2=pack-full,3=moved,4=stored,5=supply-goal-met,6=already-supplied,7=already-folded,8=refused
  (global $ev_count (mut i32) (i32.const 0))`,
    extraFuncs: `
  (func $has_event (param $ptr i32) (param $len i32) (result i32)
    (local $i i32) (local $slot i32) (local $slen i32)
    (if (i32.le_s (local.get $len) (i32.const 0)) (then (return (i32.const 0))))
    (local.set $i (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.ge_s (local.get $i) (global.get $ev_count)))
      (local.set $slot (i32.add (i32.const 0x04100) (i32.mul (local.get $i) (i32.const 16))))
      (local.set $slen (i32.load8_u (local.get $slot)))
      (if (call $mem_eq (i32.add (local.get $slot) (i32.const 1)) (local.get $slen) (local.get $ptr) (local.get $len))
        (then (return (i32.const 1)))
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $l)
    ))
    (i32.const 0)
  )
  (func $add_event (param $ptr i32) (param $len i32)
    (local $slot i32) (local $clen i32)
    (if (i32.or (i32.le_s (local.get $len) (i32.const 0)) (i32.ge_s (global.get $ev_count) (i32.const 16))) (then (return)))
    (local.set $clen (select (i32.const 15) (local.get $len) (i32.gt_s (local.get $len) (i32.const 15))))
    (local.set $slot (i32.add (i32.const 0x04100) (i32.mul (global.get $ev_count) (i32.const 16))))
    (i32.store8 (local.get $slot) (local.get $clen))
    (call $copy_bytes (i32.add (local.get $slot) (i32.const 1)) (local.get $ptr) (local.get $clen))
    (global.set $ev_count (i32.add (global.get $ev_count) (i32.const 1)))
  )`,
    initBody: `
    (global.set $wx (i32.const 1))
    (global.set $wy (i32.const 1))
    (global.set $ore_mask (i32.const 196))
    (global.set $pack_ore (i32.const 0))
    (global.set $stored_ore (i32.const 0))
    (global.set $phase (i32.const 0))
    (global.set $outcome (i32.const 0))
    (global.set $ev_count (i32.const 0))`,
    updateBody: `
    (local $elen i32) (local $dlen i32) (local $ch i32) (local $nx i32) (local $ny i32) (local $bit i32)
    (local.set $elen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'event', '(i32.const 0x39200)', 15)})
    (if (i32.and (i32.gt_s (local.get $elen) (i32.const 0)) (call $has_event (i32.const 0x39200) (local.get $elen)))
      (then (global.set $outcome (i32.const 7)) (return (global.get $model)))
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Deposit"')}
      (then
        (if (i32.eq (global.get $phase) (i32.const 1))
          (then (global.set $outcome (i32.const 6)) (return (global.get $model)))
        )
        (if (i32.and (i32.and (i32.eq (global.get $wx) (i32.const 0)) (i32.eq (global.get $wy) (i32.const 1)))
                     (i32.gt_s (global.get $pack_ore) (i32.const 0)))
          (then
            (global.set $stored_ore (i32.add (global.get $stored_ore) (global.get $pack_ore)))
            (global.set $pack_ore (i32.const 0))
            (call $add_event (i32.const 0x39200) (local.get $elen))
            (if (i32.ge_s (global.get $stored_ore) (i32.const 2))
              (then (global.set $phase (i32.const 1)) (global.set $outcome (i32.const 5)))
              (else (global.set $outcome (i32.const 4)))
            )
          )
          (else (global.set $outcome (i32.const 8)))
        )
        (return (global.get $model))
      )
    )
    (local.set $dlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'direction', '(i32.const 0x39240)', 8)})
    (if (i32.ne (local.get $dlen) (i32.const 1))
      (then (global.set $outcome (i32.const 8)) (return (global.get $model)))
    )
    (local.set $ch (i32.load8_u (i32.const 0x39240)))
    (local.set $nx (global.get $wx)) (local.set $ny (global.get $wy))
    (if (i32.eq (local.get $ch) (i32.const 78)) (then (local.set $ny (i32.sub (local.get $ny) (i32.const 1))))
      (else (if (i32.eq (local.get $ch) (i32.const 83)) (then (local.set $ny (i32.add (local.get $ny) (i32.const 1))))
        (else (if (i32.eq (local.get $ch) (i32.const 69)) (then (local.set $nx (i32.add (local.get $nx) (i32.const 1))))
          (else (if (i32.eq (local.get $ch) (i32.const 87)) (then (local.set $nx (i32.sub (local.get $nx) (i32.const 1))))
            (else (global.set $outcome (i32.const 8)) (return (global.get $model)))
          ))))
      ))
    )
    (if (i32.or (i32.or (i32.lt_s (local.get $nx) (i32.const 0)) (i32.ge_s (local.get $nx) (i32.const 4)))
                (i32.or (i32.lt_s (local.get $ny) (i32.const 0)) (i32.ge_s (local.get $ny) (i32.const 2))))
      (then (global.set $outcome (i32.const 8)) (return (global.get $model)))
    )
    (local.set $bit (i32.shl (i32.const 1) (i32.add (i32.mul (local.get $ny) (i32.const 4)) (local.get $nx))))
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Mine"')}
      (then
        (if (i32.ge_s (global.get $pack_ore) (i32.const 1))
          (then (global.set $outcome (i32.const 2)) (return (global.get $model)))
        )
        (if (i32.ne (i32.and (global.get $ore_mask) (local.get $bit)) (i32.const 0))
          (then
            (global.set $ore_mask (i32.xor (global.get $ore_mask) (local.get $bit)))
            (global.set $pack_ore (i32.add (global.get $pack_ore) (i32.const 1)))
            (call $add_event (i32.const 0x39200) (local.get $elen))
            (global.set $outcome (i32.const 1))
          )
          (else (global.set $outcome (i32.const 8)))
        )
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Walk"')}
      (then
        (global.set $wx (local.get $nx))
        (global.set $wy (local.get $ny))
        (call $add_event (i32.const 0x39200) (local.get $elen))
        (global.set $outcome (i32.const 3))
        (return (global.get $model))
      )
    )
    (global.set $outcome (i32.const 8))`,
    viewBody: emitStaticScreenJson(pool, 20, 5, 'COLONY 4x2', ['..*.', 'S@**']),
    recordsBody: `
    (local $y i32) (local $x i32) (local $first i32) (local $bit i32)
    ${pool.emitCopy('{"worker":[')}(call $out_i32 (global.get $wx))${pool.emitCopy(',')}(call $out_i32 (global.get $wy))
    ${pool.emitCopy('],"ore_cells":[')}
    (local.set $first (i32.const 1))
    (local.set $y (i32.const 0))
    (block $by (loop $ly
      (br_if $by (i32.ge_s (local.get $y) (i32.const 2)))
      (local.set $x (i32.const 0))
      (block $bx (loop $lx
        (br_if $bx (i32.ge_s (local.get $x) (i32.const 4)))
        (local.set $bit (i32.shl (i32.const 1) (i32.add (i32.mul (local.get $y) (i32.const 4)) (local.get $x))))
        (if (i32.ne (i32.and (global.get $ore_mask) (local.get $bit)) (i32.const 0))
          (then
            (if (i32.eqz (local.get $first)) (then (call $out_byte (i32.const 44))))
            (local.set $first (i32.const 0))
            (call $out_byte (i32.const 91))(call $out_i32 (local.get $x))(call $out_byte (i32.const 44))(call $out_i32 (local.get $y))(call $out_byte (i32.const 93))
          )
        )
        (local.set $x (i32.add (local.get $x) (i32.const 1)))
        (br $lx)
      ))
      (local.set $y (i32.add (local.get $y) (i32.const 1)))
      (br $ly)
    ))
    ${pool.emitCopy('],"pack_ore":')}(call $out_i32 (global.get $pack_ore))
    ${pool.emitCopy(',"stored_ore":')}(call $out_i32 (global.get $stored_ore))
    ${pool.emitCopy(',"phase":"')}(if (i32.eq (global.get $phase) (i32.const 0)) (then ${pool.emitCopy('working')}) (else ${pool.emitCopy('supplied')}))
    ${pool.emitCopy('","outcome":"')}
    (if (i32.eq (global.get $outcome) (i32.const 1)) (then ${pool.emitCopy('extracted')})
      (else (if (i32.eq (global.get $outcome) (i32.const 2)) (then ${pool.emitCopy('pack-full')})
        (else (if (i32.eq (global.get $outcome) (i32.const 3)) (then ${pool.emitCopy('moved')})
          (else (if (i32.eq (global.get $outcome) (i32.const 4)) (then ${pool.emitCopy('stored')})
            (else (if (i32.eq (global.get $outcome) (i32.const 5)) (then ${pool.emitCopy('supply-goal-met')})
              (else (if (i32.eq (global.get $outcome) (i32.const 6)) (then ${pool.emitCopy('already-supplied')})
                (else (if (i32.eq (global.get $outcome) (i32.const 7)) (then ${pool.emitCopy('already-folded')})
                  (else (if (i32.eq (global.get $outcome) (i32.const 8)) (then ${pool.emitCopy('refused')})
                    (else ${pool.emitCopy('init')}))))))))))))))))
    ${pool.emitCopy('","app_result":{"app_id":"colony","result_kind":"completion","players":["worker"],"outcome":"')}
    (if (i32.eq (global.get $phase) (i32.const 1)) (then ${pool.emitCopy('supplied')}) (else ${pool.emitCopy('working')}))
    ${pool.emitCopy('","summary":"stored=')}(call $out_i32 (global.get $stored_ore))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"COL1","wx":')}(call $out_i32 (global.get $wx))
    ${pool.emitCopy(',"wy":')}(call $out_i32 (global.get $wy))
    ${pool.emitCopy(',"ore":')}(call $out_i32 (global.get $ore_mask))
    ${pool.emitCopy(',"pk":')}(call $out_i32 (global.get $pack_ore))
    ${pool.emitCopy(',"st":')}(call $out_i32 (global.get $stored_ore))
    ${pool.emitCopy(',"ph":')}(call $out_i32 (global.get $phase))
    ${pool.emitCopy(',"out":')}(call $out_i32 (global.get $outcome))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"COL1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $wx ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'wx', '(i32.const 1)')})
    (global.set $wy ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'wy', '(i32.const 1)')})
    (global.set $ore_mask ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ore', '(i32.const 196)')})
    (global.set $pack_ore ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'pk', '(i32.const 0)')})
    (global.set $stored_ore ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'st', '(i32.const 0)')})
    (global.set $phase ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ph', '(i32.const 0)')})
    (global.set $outcome ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'out', '(i32.const 0)')})
    (global.set $ev_count (i32.const 0))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 9. ORBIT ARCADE WASM (#9) — Exact refusal strings & idempotent redelivery
// ===========================================================================
export function buildOrbitWasm({ acceptDuplicateTick = false } = {}) {
  const pool = new DataPool();
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $tick (mut i32) (i32.const 0))
  (global $cx (mut i32) (i32.const 1))
  (global $tx (mut i32) (i32.const 2))
  (global $ty (mut i32) (i32.const 0))
  (global $target_alive (mut i32) (i32.const 1))
  (global $score (mut i32) (i32.const 0))
  (global $phase (mut i32) (i32.const 0))   ;; 0=active, 1=wave-clear
  (global $pend_tick (mut i32) (i32.const -1))
  (global $pend_steer (mut i32) (i32.const 0))
  (global $pend_fire (mut i32) (i32.const 0))
  (global $outcome (mut i32) (i32.const 0))
  ;; 0=init,1=queued,2=already-folded,3=refused-occupied,4=refused-tick,5=refused-gap,
  ;; 6=already-advanced,7=presentation-only,8=steer-fire-and-descend,9=hit-T-and-clear,10=refused
  (global $id_count (mut i32) (i32.const 0))`,
    extraFuncs: `
  (func $has_id (param $ptr i32) (param $len i32) (result i32)
    (local $i i32) (local $slot i32) (local $slen i32)
    (if (i32.le_s (local.get $len) (i32.const 0)) (then (return (i32.const 0))))
    (local.set $i (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.ge_s (local.get $i) (global.get $id_count)))
      (local.set $slot (i32.add (i32.const 0x04100) (i32.mul (local.get $i) (i32.const 16))))
      (local.set $slen (i32.load8_u (local.get $slot)))
      (if (call $mem_eq (i32.add (local.get $slot) (i32.const 1)) (local.get $slen) (local.get $ptr) (local.get $len))
        (then (return (i32.const 1)))
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $l)
    ))
    (i32.const 0)
  )
  (func $add_id (param $ptr i32) (param $len i32)
    (local $slot i32) (local $clen i32)
    (if (i32.or (i32.le_s (local.get $len) (i32.const 0)) (i32.ge_s (global.get $id_count) (i32.const 16))) (then (return)))
    (local.set $clen (select (i32.const 15) (local.get $len) (i32.gt_s (local.get $len) (i32.const 15))))
    (local.set $slot (i32.add (i32.const 0x04100) (i32.mul (global.get $id_count) (i32.const 16))))
    (i32.store8 (local.get $slot) (local.get $clen))
    (call $copy_bytes (i32.add (local.get $slot) (i32.const 1)) (local.get $ptr) (local.get $clen))
    (global.set $id_count (i32.add (global.get $id_count) (i32.const 1)))
  )`,
    initBody: `
    (global.set $tick (i32.const 0))
    (global.set $cx (i32.const 1))
    (global.set $tx (i32.const 2))
    (global.set $ty (i32.const 0))
    (global.set $target_alive (i32.const 1))
    (global.set $score (i32.const 0))
    (global.set $phase (i32.const 0))
    (global.set $pend_tick (i32.const -1))
    (global.set $pend_steer (i32.const 0))
    (global.set $pend_fire (i32.const 0))
    (global.set $outcome (i32.const 0))
    (global.set $id_count (i32.const 0))`,
    updateBody: `
    (local $ft i32) (local $st i32) (local $fr i32) (local $num i32) (local $ilen i32) (local $nx i32)
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"RenderFrames"')}
      (then (global.set $outcome (i32.const 7)) (return (global.get $model)))
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Redeliver"')}
      (then
        (local.set $ilen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'ref', '(i32.const 0x39200)', 15)})
        (if (call $has_id (i32.const 0x39200) (local.get $ilen))
          (then (global.set $outcome (i32.const 2)))
          (else (global.set $outcome (i32.const 10)))
        )
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"QueueControls"')}
      (then
        (local.set $ilen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0x39200)', 15)})
        (if (call $has_id (i32.const 0x39200) (local.get $ilen))
          (then (global.set $outcome (i32.const 2)) (return (global.get $model)))
        )
        (local.set $ft ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'for_tick', '(i32.const -1)')})
        (if (i32.le_s (local.get $ft) (global.get $tick))
          (then (global.set $outcome (i32.const 4)) (return (global.get $model)))
        )
        (if (i32.eq (global.get $pend_tick) (local.get $ft))
          (then (global.set $outcome (i32.const 3)) (return (global.get $model)))
        )
        (local.set $st ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'steer', '(i32.const 0)')})
        (local.set $fr ${pool.emitJsonBool('(local.get $ptr)', '(local.get $len)', 'fire', '(i32.const 0)')})
        (global.set $pend_tick (local.get $ft))
        (global.set $pend_steer (local.get $st))
        (global.set $pend_fire (local.get $fr))
        (call $add_id (i32.const 0x39200) (local.get $ilen))
        (global.set $outcome (i32.const 1))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Tick"')}
      (then
        (local.set $num ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'number', '(i32.const -1)')})
        ${acceptDuplicateTick ? '' : `
        (if (i32.le_s (local.get $num) (global.get $tick))
          (then (global.set $outcome (i32.const 6)) (return (global.get $model)))
        )`}
        (if (i32.gt_s (local.get $num) (i32.add (global.get $tick) (i32.const 1)))
          (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
        )
        (global.set $tick (i32.add (global.get $tick) (i32.const 1)))
        (if (i32.eq (global.get $pend_tick) (local.get $num))
          (then
            (local.set $nx (i32.add (global.get $cx) (global.get $pend_steer)))
            (if (i32.lt_s (local.get $nx) (i32.const 0)) (then (local.set $nx (i32.const 0))))
            (if (i32.gt_s (local.get $nx) (i32.const 3)) (then (local.set $nx (i32.const 3))))
            (global.set $cx (local.get $nx))
            (if (i32.and (global.get $pend_fire) (i32.and (global.get $target_alive) (i32.eq (global.get $cx) (global.get $tx))))
              (then
                (global.set $target_alive (i32.const 0))
                (global.set $score (i32.add (global.get $score) (i32.const 10)))
                (global.set $phase (i32.const 1))
                (global.set $outcome (i32.const 9))
              )
              (else (global.set $outcome (i32.const 8)))
            )
            (global.set $pend_tick (i32.const -1))
          )
          (else (global.set $outcome (i32.const 8)))
        )
        (return (global.get $model))
      )
    )
    (global.set $outcome (i32.const 10))`,
    viewBody: emitStaticScreenJson(pool, 20, 6, 'ORBIT ARCADE 4x4', ['..T.', '....', '....', '.^..']),
    recordsBody: `
    ${pool.emitCopy('{"tick":')}(call $out_i32 (global.get $tick))
    ${pool.emitCopy(',"cannon":[')}(call $out_i32 (global.get $cx))${pool.emitCopy(',3],"formation_direction":"E","score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"phase":"')}(if (i32.eq (global.get $phase) (i32.const 0)) (then ${pool.emitCopy('active')}) (else ${pool.emitCopy('wave-clear')}))
    ${pool.emitCopy('","outcome":"')}
    (if (i32.eq (global.get $outcome) (i32.const 1)) (then ${pool.emitCopy('queued')})
      (else (if (i32.eq (global.get $outcome) (i32.const 2)) (then ${pool.emitCopy('already-folded')})
        (else (if (i32.eq (global.get $outcome) (i32.const 3)) (then ${pool.emitCopy('refused-occupied')})
          (else (if (i32.eq (global.get $outcome) (i32.const 4)) (then ${pool.emitCopy('refused-tick')})
            (else (if (i32.eq (global.get $outcome) (i32.const 5)) (then ${pool.emitCopy('refused-gap')})
              (else (if (i32.eq (global.get $outcome) (i32.const 6)) (then ${pool.emitCopy('already-advanced')})
                (else (if (i32.eq (global.get $outcome) (i32.const 7)) (then ${pool.emitCopy('presentation-only')})
                  (else (if (i32.eq (global.get $outcome) (i32.const 8)) (then ${pool.emitCopy('steer-fire-and-descend')})
                    (else (if (i32.eq (global.get $outcome) (i32.const 9)) (then ${pool.emitCopy('hit-T-and-clear')})
                      (else (if (i32.eq (global.get $outcome) (i32.const 10)) (then ${pool.emitCopy('refused')})
                        (else ${pool.emitCopy('init')}))))))))))))))))))))
    ${pool.emitCopy('","app_result":{"app_id":"orbit","result_kind":"score","players":["pilot"],"score":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"outcome":"')}(if (i32.eq (global.get $phase) (i32.const 1)) (then ${pool.emitCopy('wave-clear')}) (else ${pool.emitCopy('active')}))
    ${pool.emitCopy('","summary":"tick=')}(call $out_i32 (global.get $tick))${pool.emitCopy(' score=')}(call $out_i32 (global.get $score))${pool.emitCopy('"}}')}`,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"ORB1","tick":')}(call $out_i32 (global.get $tick))
    ${pool.emitCopy(',"cx":')}(call $out_i32 (global.get $cx))
    ${pool.emitCopy(',"ta":')}(call $out_i32 (global.get $target_alive))
    ${pool.emitCopy(',"sc":')}(call $out_i32 (global.get $score))
    ${pool.emitCopy(',"ph":')}(call $out_i32 (global.get $phase))
    ${pool.emitCopy(',"pt":')}(call $out_i32 (global.get $pend_tick))
    ${pool.emitCopy(',"ps":')}(call $out_i32 (global.get $pend_steer))
    ${pool.emitCopy(',"pf":')}(call $out_i32 (global.get $pend_fire))
    ${pool.emitCopy(',"out":')}(call $out_i32 (global.get $outcome))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"ORB1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $tick ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'tick', '(i32.const 0)')})
    (global.set $cx ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'cx', '(i32.const 1)')})
    (global.set $target_alive ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ta', '(i32.const 1)')})
    (global.set $score ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sc', '(i32.const 0)')})
    (global.set $phase ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ph', '(i32.const 0)')})
    (global.set $pend_tick ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'pt', '(i32.const -1)')})
    (global.set $pend_steer ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ps', '(i32.const 0)')})
    (global.set $pend_fire ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'pf', '(i32.const 0)')})
    (global.set $outcome ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'out', '(i32.const 0)')})
    (global.set $id_count (i32.const 0))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 10. CELLS WASM (#10) — Real 5x5 Conway B3/S23 Moore-8 Dead-Exterior Engine
// ===========================================================================
export function buildCellsWasm() {
  const pool = new DataPool();
  // Gen 0 glider: [[1,0],[2,1],[0,2],[1,2],[2,2]] -> bits 1, 7, 10, 11, 12 -> 2 + 128 + 1024 + 2048 + 4096 = 7298
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $gen (mut i32) (i32.const 0))
  (global $grid (mut i32) (i32.const 7298))
  (global $outcome (mut i32) (i32.const 0)) ;; 0=init,1=stepped,2=toggled,3=cleared,4=refused`,
    extraFuncs: `
  (func $cell_alive (param $g i32) (param $x i32) (param $y i32) (result i32)
    ;; Dead-exterior boundary: out-of-bounds is ALWAYS 0 (no wraparound!)
    (if (i32.or (i32.or (i32.lt_s (local.get $x) (i32.const 0)) (i32.ge_s (local.get $x) (i32.const 5)))
                (i32.or (i32.lt_s (local.get $y) (i32.const 0)) (i32.ge_s (local.get $y) (i32.const 5))))
      (then (return (i32.const 0)))
    )
    (i32.and (i32.shr_u (local.get $g) (i32.add (i32.mul (local.get $y) (i32.const 5)) (local.get $x))) (i32.const 1))
  )
  (func $step_life (param $g i32) (result i32)
    (local $next i32) (local $y i32) (local $x i32) (local $dy i32) (local $dx i32) (local $n i32) (local $cur i32)
    (local.set $next (i32.const 0))
    (local.set $y (i32.const 0))
    (block $by (loop $ly
      (br_if $by (i32.ge_s (local.get $y) (i32.const 5)))
      (local.set $x (i32.const 0))
      (block $bx (loop $lx
        (br_if $bx (i32.ge_s (local.get $x) (i32.const 5)))
        (local.set $n (i32.const 0))
        (local.set $dy (i32.const -1))
        (block $bdy (loop $ldy
          (br_if $bdy (i32.gt_s (local.get $dy) (i32.const 1)))
          (local.set $dx (i32.const -1))
          (block $bdx (loop $ldx
            (br_if $bdx (i32.gt_s (local.get $dx) (i32.const 1)))
            (if (i32.or (i32.ne (local.get $dx) (i32.const 0)) (i32.ne (local.get $dy) (i32.const 0)))
              (then
                (local.set $n (i32.add (local.get $n)
                  (call $cell_alive (local.get $g) (i32.add (local.get $x) (local.get $dx)) (i32.add (local.get $y) (local.get $dy)))))
              )
            )
            (local.set $dx (i32.add (local.get $dx) (i32.const 1)))
            (br $ldx)
          ))
          (local.set $dy (i32.add (local.get $dy) (i32.const 1)))
          (br $ldy)
        ))
        (local.set $cur (call $cell_alive (local.get $g) (local.get $x) (local.get $y)))
        ;; B3/S23
        (if (i32.or (i32.eq (local.get $n) (i32.const 3))
                    (i32.and (local.get $cur) (i32.eq (local.get $n) (i32.const 2))))
          (then
            (local.set $next (i32.or (local.get $next) (i32.shl (i32.const 1) (i32.add (i32.mul (local.get $y) (i32.const 5)) (local.get $x)))))
          )
        )
        (local.set $x (i32.add (local.get $x) (i32.const 1)))
        (br $lx)
      ))
      (local.set $y (i32.add (local.get $y) (i32.const 1)))
      (br $ly)
    ))
    (local.get $next)
  )`,
    initBody: `
    (global.set $gen (i32.const 0))
    (global.set $grid (i32.const 7298))
    (global.set $outcome (i32.const 0))`,
    updateBody: `
    (local $x i32) (local $y i32) (local $bit i32)
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Step"')}
      (then
        (global.set $grid (call $step_life (global.get $grid)))
        (global.set $gen (i32.add (global.get $gen) (i32.const 1)))
        (global.set $outcome (i32.const 1))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Clear"')}
      (then
        (global.set $grid (i32.const 0))
        (global.set $gen (i32.const 0))
        (global.set $outcome (i32.const 3))
        (return (global.get $model))
      )
    )
    (if (i32.or ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Toggle"')}
                ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"SetLive"')})
      (then
        (local.set $x ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'x', '(i32.const -999)')})
        (local.set $y ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'y', '(i32.const -999)')})
        (if (i32.or (i32.or (i32.lt_s (local.get $x) (i32.const 0)) (i32.ge_s (local.get $x) (i32.const 5)))
                    (i32.or (i32.lt_s (local.get $y) (i32.const 0)) (i32.ge_s (local.get $y) (i32.const 5))))
          (then (global.set $outcome (i32.const 4)) (return (global.get $model)))
        )
        (local.set $bit (i32.shl (i32.const 1) (i32.add (i32.mul (local.get $y) (i32.const 5)) (local.get $x))))
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"SetLive"')}
          (then (global.set $grid (i32.or (global.get $grid) (local.get $bit))))
          (else (global.set $grid (i32.xor (global.get $grid) (local.get $bit))))
        )
        (global.set $outcome (i32.const 2))
        (return (global.get $model))
      )
    )
    (global.set $outcome (i32.const 4))`,
    viewBody: emitStaticScreenJson(pool, 16, 7, 'CELLS B3/S23', ['.#...', '..#..', '###..']),
    recordsBody: `
    (local $y i32) (local $x i32) (local $first i32)
    ${pool.emitCopy('{"generation":')}(call $out_i32 (global.get $gen))
    ${pool.emitCopy(',"rule":"B3/S23","neighborhood":"Moore-8","boundary":"dead-exterior","live":[')}
    (local.set $first (i32.const 1))
    (local.set $y (i32.const 0))
    (block $by (loop $ly
      (br_if $by (i32.ge_s (local.get $y) (i32.const 5)))
      (local.set $x (i32.const 0))
      (block $bx (loop $lx
        (br_if $bx (i32.ge_s (local.get $x) (i32.const 5)))
        (if (call $cell_alive (global.get $grid) (local.get $x) (local.get $y))
          (then
            (if (i32.eqz (local.get $first)) (then (call $out_byte (i32.const 44))))
            (local.set $first (i32.const 0))
            (call $out_byte (i32.const 91))(call $out_i32 (local.get $x))(call $out_byte (i32.const 44))(call $out_i32 (local.get $y))(call $out_byte (i32.const 93))
          )
        )
        (local.set $x (i32.add (local.get $x) (i32.const 1)))
        (br $lx)
      ))
      (local.set $y (i32.add (local.get $y) (i32.const 1)))
      (br $ly)
    ))
    ${pool.emitCopy('],"outcome":"')}
    (if (i32.eq (global.get $outcome) (i32.const 1)) (then ${pool.emitCopy('stepped')})
      (else (if (i32.eq (global.get $outcome) (i32.const 2)) (then ${pool.emitCopy('toggled')})
        (else (if (i32.eq (global.get $outcome) (i32.const 3)) (then ${pool.emitCopy('cleared')})
          (else (if (i32.eq (global.get $outcome) (i32.const 4)) (then ${pool.emitCopy('refused')})
            (else ${pool.emitCopy('init')}))))))))
    ${pool.emitCopy('"}')}`,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    ${pool.emitCopy('{"v":"CEL1","gen":')}(call $out_i32 (global.get $gen))
    ${pool.emitCopy(',"grid":')}(call $out_i32 (global.get $grid))
    ${pool.emitCopy(',"out":')}(call $out_i32 (global.get $outcome))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"CEL1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $gen ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'gen', '(i32.const 0)')})
    (global.set $grid ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'grid', '(i32.const 7298)')})
    (global.set $outcome ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'out', '(i32.const 0)')})
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 11. TERRITORY WASM (#11) — 16x8 grid, 8 seats A..H, 4-adjacency, UTF-8 names
// ===========================================================================
export function buildTerritoryWasm() {
  const pool = new DataPool();
  // 0x04000..0x0407F: 128-byte 16x8 grid ('.' = 46, or 'A'..'H' = 65..72)
  // 0x04200..0x049FF: 8 seat structs, each 256 bytes (stride 0x100):
  //   +0: active (i32), +4: online (i32), +8: pid (i32), +12: x (i32), +16: y (i32),
  //   +20: cells (i32), +24: name_len (i32), +32..+191: name UTF-8 bytes
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $seat_count (mut i32) (i32.const 0))
  (global $outcome (mut i32) (i32.const 0)) ;; 0=init,1=claimed,2=refused-nonadjacent,3=refused-occupied,4=spectator`,
    extraFuncs: `
  (func $seat_base (param $idx i32) (result i32)
    (i32.add (i32.const 0x04200) (i32.shl (local.get $idx) (i32.const 8)))
  )
  (func $find_seat_by_pid (param $pid i32) (result i32)
    (local $i i32) (local $b i32)
    (local.set $i (i32.const 0))
    (block $brk (loop $lp
      (br_if $brk (i32.ge_s (local.get $i) (global.get $seat_count)))
      (local.set $b (call $seat_base (local.get $i)))
      (if (i32.and (i32.load (i32.add (local.get $b) (i32.const 4)))
                   (i32.eq (i32.load (i32.add (local.get $b) (i32.const 8))) (local.get $pid)))
        (then (return (local.get $i)))
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lp)
    ))
    (i32.const -1)
  )
  (func $find_offline_by_name (param $nptr i32) (param $nlen i32) (result i32)
    (local $i i32) (local $b i32) (local $slen i32)
    (local.set $i (i32.const 0))
    (block $brk (loop $lp
      (br_if $brk (i32.ge_s (local.get $i) (global.get $seat_count)))
      (local.set $b (call $seat_base (local.get $i)))
      (if (i32.eqz (i32.load (i32.add (local.get $b) (i32.const 4))))
        (then
          (local.set $slen (i32.load (i32.add (local.get $b) (i32.const 24))))
          (if (call $mem_eq (i32.add (local.get $b) (i32.const 32)) (local.get $slen) (local.get $nptr) (local.get $nlen))
            (then (return (local.get $i)))
          )
        )
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lp)
    ))
    (i32.const -1)
  )
  (func $is_adj4 (param $x i32) (param $y i32) (param $mark i32) (result i32)
    (if (i32.and (i32.gt_s (local.get $x) (i32.const 0))
                 (i32.eq (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $y) (i32.const 16)) (i32.sub (local.get $x) (i32.const 1))))) (local.get $mark)))
      (then (return (i32.const 1)))
    )
    (if (i32.and (i32.lt_s (local.get $x) (i32.const 15))
                 (i32.eq (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $y) (i32.const 16)) (i32.add (local.get $x) (i32.const 1))))) (local.get $mark)))
      (then (return (i32.const 1)))
    )
    (if (i32.and (i32.gt_s (local.get $y) (i32.const 0))
                 (i32.eq (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (i32.sub (local.get $y) (i32.const 1)) (i32.const 16)) (local.get $x)))) (local.get $mark)))
      (then (return (i32.const 1)))
    )
    (if (i32.and (i32.lt_s (local.get $y) (i32.const 7))
                 (i32.eq (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (i32.add (local.get $y) (i32.const 1)) (i32.const 16)) (local.get $x)))) (local.get $mark)))
      (then (return (i32.const 1)))
    )
    (i32.const 0)
  )`,
    initBody: `
    (call $mem_fill (i32.const 0x04000) (i32.const 46) (i32.const 128))
    (call $mem_fill (i32.const 0x04200) (i32.const 0) (i32.const 2048))
    (global.set $seat_count (i32.const 0))
    (global.set $outcome (i32.const 0))`,
    updateBody: `
    (local $pid i32) (local $nlen i32) (local $idx i32) (local $b i32) (local $cx i32) (local $cy i32) (local $mark i32) (local $cell i32)
    (if (i32.eq (local.get $participant) (i32.const 0))
      (then
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"players"')}
          (then
            (local.set $pid ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0)')})
            (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"event":"joined"')}
              (then
                (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'name', '(i32.const 0x39200)', 150)})
                (if (i32.lt_s (local.get $nlen) (i32.const 0)) (then (local.set $nlen (i32.const 0))))
                (local.set $idx (call $find_offline_by_name (i32.const 0x39200) (local.get $nlen)))
                (if (i32.ge_s (local.get $idx) (i32.const 0))
                  (then
                    (local.set $b (call $seat_base (local.get $idx)))
                    (i32.store (i32.add (local.get $b) (i32.const 4)) (i32.const 1))
                    (i32.store (i32.add (local.get $b) (i32.const 8)) (local.get $pid))
                  )
                  (else
                    (if (i32.lt_s (global.get $seat_count) (i32.const 8))
                      (then
                        (local.set $idx (global.get $seat_count))
                        (global.set $seat_count (i32.add (global.get $seat_count) (i32.const 1)))
                        (local.set $b (call $seat_base (local.get $idx)))
                        (i32.store (local.get $b) (i32.const 1))
                        (i32.store (i32.add (local.get $b) (i32.const 4)) (i32.const 1))
                        (i32.store (i32.add (local.get $b) (i32.const 8)) (local.get $pid))
                        (i32.store (i32.add (local.get $b) (i32.const 12)) (i32.const 0))
                        (i32.store (i32.add (local.get $b) (i32.const 16)) (i32.const 0))
                        (i32.store (i32.add (local.get $b) (i32.const 20)) (i32.const 0))
                        (i32.store (i32.add (local.get $b) (i32.const 24)) (local.get $nlen))
                        (call $copy_bytes (i32.add (local.get $b) (i32.const 32)) (i32.const 0x39200) (local.get $nlen))
                      )
                    )
                  )
                )
              )
            )
            (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"event":"left"')}
              (then
                (local.set $idx (call $find_seat_by_pid (local.get $pid)))
                (if (i32.ge_s (local.get $idx) (i32.const 0))
                  (then (i32.store (i32.add (call $seat_base (local.get $idx)) (i32.const 4)) (i32.const 0)))
                )
              )
            )
          )
        )
        (return (global.get $model))
      )
    )
    (local.set $idx (call $find_seat_by_pid (local.get $participant)))
    (if (i32.lt_s (local.get $idx) (i32.const 0))
      (then (global.set $outcome (i32.const 4)) (return (global.get $model)))
    )
    (local.set $b (call $seat_base (local.get $idx)))
    (local.set $cx (i32.load (i32.add (local.get $b) (i32.const 12))))
    (local.set $cy (i32.load (i32.add (local.get $b) (i32.const 16))))
    ;; Cursor movement hjkl
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'l')} (then (if (i32.lt_s (local.get $cx) (i32.const 15)) (then (i32.store (i32.add (local.get $b) (i32.const 12)) (i32.add (local.get $cx) (i32.const 1))))) (return (global.get $model))))
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'h')} (then (if (i32.gt_s (local.get $cx) (i32.const 0)) (then (i32.store (i32.add (local.get $b) (i32.const 12)) (i32.sub (local.get $cx) (i32.const 1))))) (return (global.get $model))))
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'j')} (then (if (i32.lt_s (local.get $cy) (i32.const 7)) (then (i32.store (i32.add (local.get $b) (i32.const 16)) (i32.add (local.get $cy) (i32.const 1))))) (return (global.get $model))))
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'k')} (then (if (i32.gt_s (local.get $cy) (i32.const 0)) (then (i32.store (i32.add (local.get $b) (i32.const 16)) (i32.sub (local.get $cy) (i32.const 1))))) (return (global.get $model))))
    ;; Claim via space/Enter or JSON {"kind":"Claim","x":X,"y":Y}
    (if (i32.or ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', ' ')}
                ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Claim"')})
      (then
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Claim"')}
          (then
            (local.set $cx ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'x', '(local.get $cx)')})
            (local.set $cy ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'y', '(local.get $cy)')})
          )
        )
        (if (i32.or (i32.ge_u (local.get $cx) (i32.const 16)) (i32.ge_u (local.get $cy) (i32.const 8)))
          (then (return (global.get $model)))
        )
        (local.set $cell (i32.load8_u (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $cy) (i32.const 16)) (local.get $cx)))))
        (if (i32.ne (local.get $cell) (i32.const 46))
          (then (global.set $outcome (i32.const 3)) (return (global.get $model)))
        )
        (local.set $mark (i32.add (i32.const 65) (local.get $idx)))
        (if (i32.gt_s (i32.load (i32.add (local.get $b) (i32.const 20))) (i32.const 0))
          (then
            (if (i32.eqz (call $is_adj4 (local.get $cx) (local.get $cy) (local.get $mark)))
              (then (global.set $outcome (i32.const 2)) (return (global.get $model)))
            )
          )
        )
        (i32.store8 (i32.add (i32.const 0x04000) (i32.add (i32.mul (local.get $cy) (i32.const 16)) (local.get $cx))) (local.get $mark))
        (i32.store (i32.add (local.get $b) (i32.const 20)) (i32.add (i32.load (i32.add (local.get $b) (i32.const 20))) (i32.const 1)))
        (i32.store (i32.add (local.get $b) (i32.const 12)) (local.get $cx))
        (i32.store (i32.add (local.get $b) (i32.const 16)) (local.get $cy))
        (global.set $outcome (i32.const 1))
      )
    )`,
    viewBody: `
    ${pool.emitCopy('{"kind":"screen","version":1,"width":18,"height":10,"rows":["TERRITORY 16x8    ","')}
    (call $out_copy (i32.const 0x04000) (i32.const 16)) ${pool.emitCopy('  ","')}
    (call $out_copy (i32.const 0x04010) (i32.const 16)) ${pool.emitCopy('  ","')}
    (call $out_copy (i32.const 0x04020) (i32.const 16)) ${pool.emitCopy('  ","')}
    (call $out_copy (i32.const 0x04030) (i32.const 16)) ${pool.emitCopy('  ","')}
    (call $out_copy (i32.const 0x04040) (i32.const 16)) ${pool.emitCopy('  ","')}
    (call $out_copy (i32.const 0x04050) (i32.const 16)) ${pool.emitCopy('  ","')}
    (call $out_copy (i32.const 0x04060) (i32.const 16)) ${pool.emitCopy('  ","')}
    (call $out_copy (i32.const 0x04070) (i32.const 16)) ${pool.emitCopy('  ","SEATS A-H         "],"styles":[[{"x":0,"length":14,"fg":46,"bg":17,"bold":true}],[],[],[],[],[],[],[],[],[]]}')}
    `,
    recordsBody: `
    (local $i i32) (local $b i32)
    ${pool.emitCopy('{"width":16,"height":8,"grid":"')}(call $out_copy (i32.const 0x04000) (i32.const 128))
    ${pool.emitCopy('","seats":[')}
    (local.set $i (i32.const 0))
    (block $brk (loop $lp
      (br_if $brk (i32.ge_s (local.get $i) (global.get $seat_count)))
      (if (i32.gt_s (local.get $i) (i32.const 0)) (then (call $out_byte (i32.const 44))))
      (local.set $b (call $seat_base (local.get $i)))
      ${pool.emitCopy('{"mark":"')}(call $out_byte (i32.add (i32.const 65) (local.get $i)))
      ${pool.emitCopy('","name":"')}(call $out_json_escaped (i32.add (local.get $b) (i32.const 32)) (i32.load (i32.add (local.get $b) (i32.const 24))))
      ${pool.emitCopy('","cells":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 20))))
      ${pool.emitCopy(',"online":')}(if (i32.load (i32.add (local.get $b) (i32.const 4))) (then ${pool.emitCopy('true')}) (else ${pool.emitCopy('false')}))
      ${pool.emitCopy(',"x":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 12))))
      ${pool.emitCopy(',"y":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 16))))
      (call $out_byte (i32.const 125))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lp)
    ))
    ${pool.emitCopy('],"outcome":"')}
    (if (i32.eq (global.get $outcome) (i32.const 1)) (then ${pool.emitCopy('claimed')})
      (else (if (i32.eq (global.get $outcome) (i32.const 2)) (then ${pool.emitCopy('refused-nonadjacent')})
        (else (if (i32.eq (global.get $outcome) (i32.const 3)) (then ${pool.emitCopy('refused-occupied')})
          (else (if (i32.eq (global.get $outcome) (i32.const 4)) (then ${pool.emitCopy('spectator')})
            (else ${pool.emitCopy('init')}))))))))
    ${pool.emitCopy('"}')}`,
    wantsBody: pool.emitCopy('{"v":1,"subscribe":["players"],"requests":[]}'),
    snapshotBody: `
    (local $i i32) (local $b i32)
    ${pool.emitCopy('{"v":"TER1","grid":"')}(call $out_copy (i32.const 0x04000) (i32.const 128))
    ${pool.emitCopy('","sc":')}(call $out_i32 (global.get $seat_count))
    ${pool.emitCopy(',"out":')}(call $out_i32 (global.get $outcome))
    (local.set $i (i32.const 0))
    (block $brk (loop $lp
      (br_if $brk (i32.ge_s (local.get $i) (global.get $seat_count)))
      (local.set $b (call $seat_base (local.get $i)))
      ${pool.emitCopy(',"n')}(call $out_i32 (local.get $i))${pool.emitCopy('":"')}
      (call $out_json_escaped (i32.add (local.get $b) (i32.const 32)) (i32.load (i32.add (local.get $b) (i32.const 24))))
      ${pool.emitCopy('","c')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 20))))
      ${pool.emitCopy(',"p')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 8))))
      ${pool.emitCopy(',"o')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 4))))
      ${pool.emitCopy(',"x')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 12))))
      ${pool.emitCopy(',"y')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 16))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lp)
    ))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (local $glen i32) (local $i i32) (local $b i32) (local $nlen i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"TER1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (local.set $glen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'grid', '(i32.const 0x39100)', 128)})
    (if (i32.ne (local.get $glen) (i32.const 128))
      (then (return (call $impl_init (global.get $seed))))
    )
    (call $copy_bytes (i32.const 0x04000) (i32.const 0x39100) (i32.const 128))
    (global.set $seat_count ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sc', '(i32.const 0)')})
    (global.set $outcome ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'out', '(i32.const 0)')})
    ${Array.from({ length: 8 }, (_, idx) => `
    (if (i32.lt_s (i32.const ${idx}) (global.get $seat_count))
      (then
        (local.set $b (call $seat_base (i32.const ${idx})))
        (i32.store (local.get $b) (i32.const 1))
        (i32.store (i32.add (local.get $b) (i32.const 4)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `o${idx}`, '(i32.const 1)')})
        (i32.store (i32.add (local.get $b) (i32.const 8)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `p${idx}`, `(i32.const ${idx + 1})`)})
        (i32.store (i32.add (local.get $b) (i32.const 12)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `x${idx}`, '(i32.const 0)')})
        (i32.store (i32.add (local.get $b) (i32.const 16)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `y${idx}`, '(i32.const 0)')})
        (i32.store (i32.add (local.get $b) (i32.const 20)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `c${idx}`, '(i32.const 0)')})
        (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', `n${idx}`, '(i32.add (local.get $b) (i32.const 32))', 150)})
        (i32.store (i32.add (local.get $b) (i32.const 24)) (select (i32.const 0) (local.get $nlen) (i32.lt_s (local.get $nlen) (i32.const 0))))
      )
    )`).join('')}
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 12. CHIP-8 VM WASM (#12) — Real 4KiB RAM, V0..VF, PC/I/SP, 16-entry stack, 64x32 FB
// ===========================================================================
export function buildChip8Wasm({ ignoreInvalidOpcode = false } = {}) {
  const pool = new DataPool();
  // 0x04000..0x0400F: V0..VF (16 bytes)
  // 0x04040..0x0407F: stack[16] (16 i32s)
  // 0x05000..0x05FFF: 4096-byte RAM
  // 0x06000..0x067FF: 64x32 framebuffer (2048 bytes, 0 or 1)
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $pc (mut i32) (i32.const 512))
  (global $ireg (mut i32) (i32.const 0))
  (global $sp (mut i32) (i32.const 0))
  (global $cycles (mut i32) (i32.const 0))
  (global $halted (mut i32) (i32.const 0))
  (global $err_code (mut i32) (i32.const 0)) ;; 0=none,1=invalid_opcode,2=stack_overflow,3=stack_underflow
  (global $rom_len (mut i32) (i32.const 0))`,
    extraFuncs: `
  (func $hex_nibble (param $c i32) (result i32)
    (if (i32.and (i32.ge_u (local.get $c) (i32.const 48)) (i32.le_u (local.get $c) (i32.const 57))) (then (return (i32.sub (local.get $c) (i32.const 48)))))
    (if (i32.and (i32.ge_u (local.get $c) (i32.const 65)) (i32.le_u (local.get $c) (i32.const 70))) (then (return (i32.sub (local.get $c) (i32.const 55)))))
    (if (i32.and (i32.ge_u (local.get $c) (i32.const 97)) (i32.le_u (local.get $c) (i32.const 102))) (then (return (i32.sub (local.get $c) (i32.const 87)))))
    (i32.const 0)
  )
  (func $chip8_reset
    (call $mem_fill (i32.const 0x04000) (i32.const 0) (i32.const 128))
    (call $mem_fill (i32.const 0x05000) (i32.const 0) (i32.const 4096))
    (call $mem_fill (i32.const 0x06000) (i32.const 0) (i32.const 2048))
    (global.set $pc (i32.const 512))
    (global.set $ireg (i32.const 0))
    (global.set $sp (i32.const 0))
    (global.set $cycles (i32.const 0))
    (global.set $halted (i32.const 0))
    (global.set $err_code (i32.const 0))
    (global.set $rom_len (i32.const 0))
  )
  (func $chip8_step_one
    (local $op i32) (local $hi i32) (local $x i32) (local $y i32) (local $n i32) (local $kk i32) (local $nnn i32)
    (local $vx i32) (local $vy i32) (local $sum i32) (local $row i32) (local $col i32) (local $sprite i32) (local $px i32) (local $py i32) (local $fb_addr i32) (local $old i32)
    (if (global.get $halted) (then (return)))
    (if (i32.ge_u (global.get $pc) (i32.const 4095))
      (then (global.set $halted (i32.const 1)) (global.set $err_code (i32.const 1)) (return))
    )
    (local.set $op (i32.or
      (i32.shl (i32.load8_u (i32.add (i32.const 0x05000) (global.get $pc))) (i32.const 8))
      (i32.load8_u (i32.add (i32.const 0x05001) (global.get $pc)))))
    (global.set $pc (i32.add (global.get $pc) (i32.const 2)))
    (global.set $cycles (i32.add (global.get $cycles) (i32.const 1)))
    (local.set $hi (i32.shr_u (local.get $op) (i32.const 12)))
    (local.set $x (i32.and (i32.shr_u (local.get $op) (i32.const 8)) (i32.const 15)))
    (local.set $y (i32.and (i32.shr_u (local.get $op) (i32.const 4)) (i32.const 15)))
    (local.set $n (i32.and (local.get $op) (i32.const 15)))
    (local.set $kk (i32.and (local.get $op) (i32.const 255)))
    (local.set $nnn (i32.and (local.get $op) (i32.const 4095)))
    ;; 00E0 CLS
    (if (i32.eq (local.get $op) (i32.const 0x00e0))
      (then (call $mem_fill (i32.const 0x06000) (i32.const 0) (i32.const 2048)) (return))
    )
    ;; 00EE RET
    (if (i32.eq (local.get $op) (i32.const 0x00ee))
      (then
        (if (i32.le_s (global.get $sp) (i32.const 0))
          (then (global.set $halted (i32.const 1)) (global.set $err_code (i32.const 3)) (return))
        )
        (global.set $sp (i32.sub (global.get $sp) (i32.const 1)))
        (global.set $pc (i32.load (i32.add (i32.const 0x04040) (i32.shl (global.get $sp) (i32.const 2)))))
        (return)
      )
    )
    ;; 1NNN JP
    (if (i32.eq (local.get $hi) (i32.const 1))
      (then (global.set $pc (local.get $nnn)) (return))
    )
    ;; 2NNN CALL
    (if (i32.eq (local.get $hi) (i32.const 2))
      (then
        (if (i32.ge_s (global.get $sp) (i32.const 16))
          (then (global.set $halted (i32.const 1)) (global.set $err_code (i32.const 2)) (return))
        )
        (i32.store (i32.add (i32.const 0x04040) (i32.shl (global.get $sp) (i32.const 2))) (global.get $pc))
        (global.set $sp (i32.add (global.get $sp) (i32.const 1)))
        (global.set $pc (local.get $nnn))
        (return)
      )
    )
    ;; 6XKK LD Vx, kk
    (if (i32.eq (local.get $hi) (i32.const 6))
      (then (i32.store8 (i32.add (i32.const 0x04000) (local.get $x)) (local.get $kk)) (return))
    )
    ;; 7XKK ADD Vx, kk
    (if (i32.eq (local.get $hi) (i32.const 7))
      (then
        (local.set $vx (i32.load8_u (i32.add (i32.const 0x04000) (local.get $x))))
        (i32.store8 (i32.add (i32.const 0x04000) (local.get $x)) (i32.and (i32.add (local.get $vx) (local.get $kk)) (i32.const 255)))
        (return)
      )
    )
    ;; 8XY4 ADD Vx, Vy + carry VF
    (if (i32.and (i32.eq (local.get $hi) (i32.const 8)) (i32.eq (local.get $n) (i32.const 4)))
      (then
        (local.set $vx (i32.load8_u (i32.add (i32.const 0x04000) (local.get $x))))
        (local.set $vy (i32.load8_u (i32.add (i32.const 0x04000) (local.get $y))))
        (local.set $sum (i32.add (local.get $vx) (local.get $vy)))
        (i32.store8 (i32.const 0x0400f) (select (i32.const 1) (i32.const 0) (i32.gt_s (local.get $sum) (i32.const 255))))
        (i32.store8 (i32.add (i32.const 0x04000) (local.get $x)) (i32.and (local.get $sum) (i32.const 255)))
        (return)
      )
    )
    ;; ANNN LD I, nnn
    (if (i32.eq (local.get $hi) (i32.const 10))
      (then (global.set $ireg (local.get $nnn)) (return))
    )
    ;; DXYN DRW Vx, Vy, n
    (if (i32.eq (local.get $hi) (i32.const 13))
      (then
        (local.set $vx (i32.load8_u (i32.add (i32.const 0x04000) (local.get $x))))
        (local.set $vy (i32.load8_u (i32.add (i32.const 0x04000) (local.get $y))))
        (i32.store8 (i32.const 0x0400f) (i32.const 0))
        (local.set $row (i32.const 0))
        (block $br (loop $lr
          (br_if $br (i32.ge_s (local.get $row) (local.get $n)))
          (local.set $sprite (i32.load8_u (i32.add (i32.const 0x05000) (i32.and (i32.add (global.get $ireg) (local.get $row)) (i32.const 4095)))))
          (local.set $col (i32.const 0))
          (block $bc (loop $lc
            (br_if $bc (i32.ge_s (local.get $col) (i32.const 8)))
            (if (i32.ne (i32.and (local.get $sprite) (i32.shr_u (i32.const 128) (local.get $col))) (i32.const 0))
              (then
                (local.set $px (i32.and (i32.add (local.get $vx) (local.get $col)) (i32.const 63)))
                (local.set $py (i32.and (i32.add (local.get $vy) (local.get $row)) (i32.const 31)))
                (local.set $fb_addr (i32.add (i32.const 0x06000) (i32.add (i32.mul (local.get $py) (i32.const 64)) (local.get $px))))
                (local.set $old (i32.load8_u (local.get $fb_addr)))
                (if (local.get $old) (then (i32.store8 (i32.const 0x0400f) (i32.const 1))))
                (i32.store8 (local.get $fb_addr) (i32.xor (local.get $old) (i32.const 1)))
              )
            )
            (local.set $col (i32.add (local.get $col) (i32.const 1)))
            (br $lc)
          ))
          (local.set $row (i32.add (local.get $row) (i32.const 1)))
          (br $lr)
        ))
        (return)
      )
    )
    ;; Invalid/unrecognized opcode
    ${ignoreInvalidOpcode ? '' : '(global.set $halted (i32.const 1)) (global.set $err_code (i32.const 1))'}
  )
  (func $count_lit_pixels (result i32)
    (local $i i32) (local $c i32)
    (local.set $i (i32.const 0)) (local.set $c (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.ge_s (local.get $i) (i32.const 2048)))
      (local.set $c (i32.add (local.get $c) (i32.load8_u (i32.add (i32.const 0x06000) (local.get $i)))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $l)
    ))
    (local.get $c)
  )`,
    initBody: `(call $chip8_reset)`,
    updateBody: `
    (local $hlen i32) (local $i i32) (local $cnt i32) (local $bval i32)
    (if ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'reset')}
      (then (call $chip8_reset) (return (global.get $model)))
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"LoadHex"')}
      (then
        (call $chip8_reset)
        (local.set $hlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'hex', '(i32.const 0x39200)', 512)})
        (local.set $i (i32.const 0))
        (block $b (loop $l
          (br_if $b (i32.ge_s (i32.add (local.get $i) (i32.const 1)) (local.get $hlen)))
          (local.set $bval (i32.or
            (i32.shl (call $hex_nibble (i32.load8_u (i32.add (i32.const 0x39200) (local.get $i)))) (i32.const 4))
            (call $hex_nibble (i32.load8_u (i32.add (i32.const 0x39201) (local.get $i))))))
          (i32.store8 (i32.add (i32.const 0x05200) (i32.shr_u (local.get $i) (i32.const 1))) (local.get $bval))
          (local.set $i (i32.add (local.get $i) (i32.const 2)))
          (br $l)
        ))
        (global.set $rom_len (i32.shr_u (local.get $hlen) (i32.const 1)))
        (return (global.get $model))
      )
    )
    (if (i32.or ${pool.emitMemEq('(local.get $ptr)', '(local.get $len)', 'step')}
                ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Step"')})
      (then
        (local.set $cnt ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'count', '(i32.const 1)')})
        (local.set $i (i32.const 0))
        (block $bs (loop $ls
          (br_if $bs (i32.ge_s (local.get $i) (local.get $cnt)))
          (call $chip8_step_one)
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br $ls)
        ))
      )
    )`,
    viewBody: `
    (local $y i32) (local $x i32)
    ${pool.emitCopy('{"kind":"screen","version":1,"width":64,"height":32,"rows":[')}
    (local.set $y (i32.const 0))
    (block $by (loop $ly
      (br_if $by (i32.ge_s (local.get $y) (i32.const 32)))
      (if (i32.gt_s (local.get $y) (i32.const 0)) (then (call $out_byte (i32.const 44))))
      (call $out_byte (i32.const 34))
      (local.set $x (i32.const 0))
      (block $bx (loop $lx
        (br_if $bx (i32.ge_s (local.get $x) (i32.const 64)))
        (call $out_byte (select (i32.const 35) (i32.const 46)
          (i32.load8_u (i32.add (i32.const 0x06000) (i32.add (i32.mul (local.get $y) (i32.const 64)) (local.get $x))))))
        (local.set $x (i32.add (local.get $x) (i32.const 1)))
        (br $lx)
      ))
      (call $out_byte (i32.const 34))
      (local.set $y (i32.add (local.get $y) (i32.const 1)))
      (br $ly)
    ))
    ${pool.emitCopy('],"styles":[[{"x":0,"length":64,"fg":46,"bg":0,"bold":false}],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[],[]]}')}
    `,
    recordsBody: `
    (local $i i32)
    ${pool.emitCopy('{"pc":')}(call $out_i32 (global.get $pc))
    ${pool.emitCopy(',"sp":')}(call $out_i32 (global.get $sp))
    ${pool.emitCopy(',"i":')}(call $out_i32 (global.get $ireg))
    ${pool.emitCopy(',"cycles":')}(call $out_i32 (global.get $cycles))
    ${pool.emitCopy(',"halted":')}(if (global.get $halted) (then ${pool.emitCopy('true')}) (else ${pool.emitCopy('false')}))
    ${pool.emitCopy(',"error":')}
    (if (i32.eq (global.get $err_code) (i32.const 0)) (then ${pool.emitCopy('null')})
      (else (if (i32.eq (global.get $err_code) (i32.const 1)) (then ${pool.emitCopy('"invalid_opcode"')})
        (else (if (i32.eq (global.get $err_code) (i32.const 2)) (then ${pool.emitCopy('"stack_overflow"')})
          (else ${pool.emitCopy('"stack_underflow"')}))))))
    ${pool.emitCopy(',"lit_pixels":')}(call $out_i32 (call $count_lit_pixels))
    ${pool.emitCopy(',"v":[')}
    (local.set $i (i32.const 0))
    (block $bv (loop $lv
      (br_if $bv (i32.ge_s (local.get $i) (i32.const 16)))
      (if (i32.gt_s (local.get $i) (i32.const 0)) (then (call $out_byte (i32.const 44))))
      (call $out_i32 (i32.load8_u (i32.add (i32.const 0x04000) (local.get $i))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lv)
    ))
    ${pool.emitCopy(']}')} `,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    (local $i i32)
    ${pool.emitCopy('{"v":"C8V1","pc":')}(call $out_i32 (global.get $pc))
    ${pool.emitCopy(',"sp":')}(call $out_i32 (global.get $sp))
    ${pool.emitCopy(',"ir":')}(call $out_i32 (global.get $ireg))
    ${pool.emitCopy(',"cy":')}(call $out_i32 (global.get $cycles))
    ${pool.emitCopy(',"hl":')}(call $out_i32 (global.get $halted))
    ${pool.emitCopy(',"ec":')}(call $out_i32 (global.get $err_code))
    ${pool.emitCopy(',"v0":')}(call $out_i32 (i32.load8_u (i32.const 0x04000)))
    ${pool.emitCopy(',"v1":')}(call $out_i32 (i32.load8_u (i32.const 0x04001)))
    ${pool.emitCopy(',"vf":')}(call $out_i32 (i32.load8_u (i32.const 0x0400f)))
    ${pool.emitCopy(',"fb":"')}
    (local.set $i (i32.const 0))
    (block $bfb (loop $lfb
      (br_if $bfb (i32.ge_s (local.get $i) (i32.const 2048)))
      (call $out_byte (i32.add (i32.const 48) (i32.load8_u (i32.add (i32.const 0x06000) (local.get $i)))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lfb)
    ))
    ${pool.emitCopy('"}')}`,
    restoreBody: `
    (local $flen i32) (local $i i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"C8V1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (local.set $flen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'fb', '(i32.const 0x39200)', 2048)})
    (if (i32.ne (local.get $flen) (i32.const 2048))
      (then (return (call $impl_init (global.get $seed))))
    )
    (call $chip8_reset)
    (global.set $pc ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'pc', '(i32.const 512)')})
    (global.set $sp ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sp', '(i32.const 0)')})
    (global.set $ireg ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ir', '(i32.const 0)')})
    (global.set $cycles ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'cy', '(i32.const 0)')})
    (global.set $halted ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'hl', '(i32.const 0)')})
    (global.set $err_code ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ec', '(i32.const 0)')})
    (i32.store8 (i32.const 0x04000) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'v0', '(i32.const 0)')})
    (i32.store8 (i32.const 0x04001) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'v1', '(i32.const 0)')})
    (i32.store8 (i32.const 0x0400f) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'vf', '(i32.const 0)')})
    (local.set $i (i32.const 0))
    (block $bfb (loop $lfb
      (br_if $bfb (i32.ge_s (local.get $i) (i32.const 2048)))
      (i32.store8 (i32.add (i32.const 0x06000) (local.get $i))
        (i32.sub (i32.load8_u (i32.add (i32.const 0x39200) (local.get $i))) (i32.const 48)))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lfb)
    ))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 13. LOUNGE WASM (#20) — Supports BOTH prefix='web' AND prefix='plaza'!
// ===========================================================================
export function buildLoungeWasm({ prefix = 'web' } = {}) {
  const pool = new DataPool();
  const wat = buildKernelWat({
    prefix,
    pool,
    extraGlobals: `
  (global $joins (mut i32) (i32.const 0))
  (global $denied (mut i32) (i32.const 0))
  (global $last_now (mut i64) (i64.const 0))
  (global $req_seq (mut i32) (i32.const 0))
  (global $pend_kind (mut i32) (i32.const 0)) ;; 0=none, 1=chat.say, 2=time.now
  (global $pend_id (mut i32) (i32.const 0))
  (global $pname_len (mut i32) (i32.const 0))`,
    initBody: `
    (global.set $joins (i32.const 0))
    (global.set $denied (i32.const 0))
    (global.set $last_now (i64.const 0))
    (global.set $req_seq (i32.const 0))
    (global.set $pend_kind (i32.const 0))
    (global.set $pend_id (i32.const 0))
    (global.set $pname_len (i32.const 0))`,
    updateBody: `
    (local $nlen i32) (local $ok i32) (local $now i64)
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"players"')}
      (then
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"event":"joined"')}
          (then
            (global.set $joins (i32.add (global.get $joins) (i32.const 1)))
            (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'name', '(i32.const 0x04100)', 150)})
            (global.set $pname_len (select (i32.const 0) (local.get $nlen) (i32.lt_s (local.get $nlen) (i32.const 0))))
            (global.set $pend_kind (i32.const 1))
            (global.set $pend_id (global.get $req_seq))
            (global.set $req_seq (i32.add (global.get $req_seq) (i32.const 1)))
          )
        )
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"time.tick"')}
      (then
        (global.set $pend_kind (i32.const 2))
        (global.set $pend_id (global.get $req_seq))
        (global.set $req_seq (i32.add (global.get $req_seq) (i32.const 1)))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"cap":"result"')}
      (then
        (global.set $pend_kind (i32.const 0))
        (local.set $ok ${pool.emitJsonBool('(local.get $ptr)', '(local.get $len)', 'ok', '(i32.const 1)')})
        (if (i32.eqz (local.get $ok))
          (then (global.set $denied (i32.add (global.get $denied) (i32.const 1))))
          (else
            (local.set $now (call $parse_json_i64 (local.get $ptr) (local.get $len) (i32.const ${pool.str('"now"').ptr}) (i32.const 5) (i64.const -1)))
            (if (i64.ge_s (local.get $now) (i64.const 0))
              (then (global.set $last_now (local.get $now)))
            )
          )
        )
      )
    )`,
    viewBody: `
    ${pool.emitCopy('lounge joins=')}(call $out_i32 (global.get $joins))
    ${pool.emitCopy(' denied=')}(call $out_i32 (global.get $denied))
    ${pool.emitCopy(' last=')}(call $out_i64 (global.get $last_now))`,
    recordsBody: `
    ${pool.emitCopy('{"joins":')}(call $out_i32 (global.get $joins))
    ${pool.emitCopy(',"denied":')}(call $out_i32 (global.get $denied))
    ${pool.emitCopy(',"last_now":')}(call $out_i64 (global.get $last_now))
    ${pool.emitCopy('}')}`,
    wantsBody: `
    ${pool.emitCopy('{"v":1,"subscribe":["players","time.tick:5000"],"requests":[')}
    (if (i32.eq (global.get $pend_kind) (i32.const 1))
      (then
        ${pool.emitCopy('{"id":"r')}(call $out_i32 (global.get $pend_id))
        ${pool.emitCopy('","cap":"chat.say","text":"Welcome, ')}(call $out_json_escaped (i32.const 0x04100) (global.get $pname_len))
        ${pool.emitCopy('!"}')}
      )
      (else
        (if (i32.eq (global.get $pend_kind) (i32.const 2))
          (then
            ${pool.emitCopy('{"id":"r')}(call $out_i32 (global.get $pend_id))
            ${pool.emitCopy('","cap":"time.now"}')}
          )
        )
      )
    )
    ${pool.emitCopy(']}')}`,
    snapshotBody: `
    ${pool.emitCopy('{"v":"LNG1","j":')}(call $out_i32 (global.get $joins))
    ${pool.emitCopy(',"d":')}(call $out_i32 (global.get $denied))
    ${pool.emitCopy(',"ln":')}(call $out_i64 (global.get $last_now))
    ${pool.emitCopy(',"rs":')}(call $out_i32 (global.get $req_seq))
    ${pool.emitCopy(',"pk":')}(call $out_i32 (global.get $pend_kind))
    ${pool.emitCopy(',"pi":')}(call $out_i32 (global.get $pend_id))
    ${pool.emitCopy(',"pn":"')}(call $out_json_escaped (i32.const 0x04100) (global.get $pname_len))
    ${pool.emitCopy('"}')}`,
    restoreBody: `
    (local $nlen i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"LNG1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $joins ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'j', '(i32.const 0)')})
    (global.set $denied ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'd', '(i32.const 0)')})
    (global.set $last_now (call $parse_json_i64 (local.get $ptr) (local.get $len) (i32.const ${pool.str('"ln"').ptr}) (i32.const 4) (i64.const 0)))
    (global.set $req_seq ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'rs', '(i32.const 0)')})
    (global.set $pend_kind ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'pk', '(i32.const 0)')})
    (global.set $pend_id ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'pi', '(i32.const 0)')})
    (local.set $nlen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'pn', '(i32.const 0x04100)', 150)})
    (global.set $pname_len (select (i32.const 0) (local.get $nlen) (i32.lt_s (local.get $nlen) (i32.const 0))))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 14. JIRA WASM (#24) — Kanban workflow transitions + real hard DAG cycle detection
// ===========================================================================
export function buildJiraWasm({ allowDagCycle = false } = {}) {
  const pool = new DataPool();
  // Issues 1..15: status byte at 0x04000+id (255=absent, 0=backlog,1=todo,2=in_progress,3=review,4=done)
  // Hard edges (max 32): 0x04100 + i*2 -> [from, to]
  // Soft edges (max 32): 0x04200 + i*2 -> [from, to]
  // BFS visited/queue: 0x04300 (visited[16]), 0x04320 (queue[16])
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $hard_cnt (mut i32) (i32.const 0))
  (global $soft_cnt (mut i32) (i32.const 0))
  (global $audit_cnt (mut i32) (i32.const 0))
  (global $outcome (mut i32) (i32.const 0)) ;; 0=init,1=created,2=moved,3=linked,4=refused-cycle,5=refused-transition,6=cap_denied,7=refused`,
    extraFuncs: `
  (func $can_reach (param $start i32) (param $target i32) (result i32)
    (local $head i32) (local $tail i32) (local $cur i32) (local $i i32) (local $u i32) (local $v i32)
    (if (i32.eq (local.get $start) (local.get $target)) (then (return (i32.const 1))))
    (call $mem_fill (i32.const 0x04300) (i32.const 0) (i32.const 32))
    (i32.store8 (i32.add (i32.const 0x04300) (local.get $start)) (i32.const 1))
    (i32.store8 (i32.const 0x04320) (local.get $start))
    (local.set $head (i32.const 0)) (local.set $tail (i32.const 1))
    (block $bq (loop $lq
      (br_if $bq (i32.ge_s (local.get $head) (local.get $tail)))
      (local.set $cur (i32.load8_u (i32.add (i32.const 0x04320) (local.get $head))))
      (local.set $head (i32.add (local.get $head) (i32.const 1)))
      (local.set $i (i32.const 0))
      (block $be (loop $le
        (br_if $be (i32.ge_s (local.get $i) (global.get $hard_cnt)))
        (local.set $u (i32.load8_u (i32.add (i32.const 0x04100) (i32.shl (local.get $i) (i32.const 1)))))
        (local.set $v (i32.load8_u (i32.add (i32.const 0x04101) (i32.shl (local.get $i) (i32.const 1)))))
        (if (i32.eq (local.get $u) (local.get $cur))
          (then
            (if (i32.eq (local.get $v) (local.get $target)) (then (return (i32.const 1))))
            (if (i32.eqz (i32.load8_u (i32.add (i32.const 0x04300) (local.get $v))))
              (then
                (i32.store8 (i32.add (i32.const 0x04300) (local.get $v)) (i32.const 1))
                (i32.store8 (i32.add (i32.const 0x04320) (local.get $tail)) (local.get $v))
                (local.set $tail (i32.add (local.get $tail) (i32.const 1)))
              )
            )
          )
        )
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $le)
      ))
      (br $lq)
    ))
    (i32.const 0)
  )`,
    initBody: `
    (call $mem_fill (i32.const 0x04000) (i32.const 255) (i32.const 16))
    (global.set $hard_cnt (i32.const 0))
    (global.set $soft_cnt (i32.const 0))
    (global.set $audit_cnt (i32.const 0))
    (global.set $outcome (i32.const 0))`,
    updateBody: `
    (local $id i32) (local $from i32) (local $to i32) (local $cur i32) (local $next i32) (local $diff i32)
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Edit"')}
      (then
        (if (i32.or (i32.eq (local.get $participant) (i32.const 2))
                    ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"role":"viewer"')})
          (then (global.set $outcome (i32.const 6)) (return (global.get $model)))
        )
        (global.set $audit_cnt (i32.add (global.get $audit_cnt) (i32.const 1)))
        (global.set $outcome (i32.const 2))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Create"')}
      (then
        (local.set $id ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0)')})
        (if (i32.and (i32.ge_s (local.get $id) (i32.const 1)) (i32.lt_s (local.get $id) (i32.const 16)))
          (then
            (i32.store8 (i32.add (i32.const 0x04000) (local.get $id)) (i32.const 0))
            (global.set $audit_cnt (i32.add (global.get $audit_cnt) (i32.const 1)))
            (global.set $outcome (i32.const 1))
          )
          (else (global.set $outcome (i32.const 7)))
        )
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Move"')}
      (then
        (local.set $id ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0)')})
        (if (i32.or (i32.lt_s (local.get $id) (i32.const 1)) (i32.ge_s (local.get $id) (i32.const 16)))
          (then (global.set $outcome (i32.const 7)) (return (global.get $model)))
        )
        (local.set $cur (i32.load8_u (i32.add (i32.const 0x04000) (local.get $id))))
        (if (i32.eq (local.get $cur) (i32.const 255))
          (then (global.set $outcome (i32.const 7)) (return (global.get $model)))
        )
        (local.set $next (i32.const -1))
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"status":"backlog"')} (then (local.set $next (i32.const 0))))
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"status":"todo"')} (then (local.set $next (i32.const 1))))
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"status":"in_progress"')} (then (local.set $next (i32.const 2))))
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"status":"review"')} (then (local.set $next (i32.const 3))))
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"status":"done"')} (then (local.set $next (i32.const 4))))
        (if (i32.lt_s (local.get $next) (i32.const 0)) (then (global.set $outcome (i32.const 5)) (return (global.get $model))))
        (local.set $diff (i32.sub (local.get $next) (local.get $cur)))
        ;; Enforce adjacent workflow steps (no jumping backlog -> done!)
        (if (i32.and (i32.ne (local.get $diff) (i32.const 1)) (i32.ne (local.get $diff) (i32.const -1)))
          (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
        )
        (i32.store8 (i32.add (i32.const 0x04000) (local.get $id)) (local.get $next))
        (global.set $audit_cnt (i32.add (global.get $audit_cnt) (i32.const 1)))
        (global.set $outcome (i32.const 2))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Link"')}
      (then
        (local.set $from ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'from', '(i32.const 0)')})
        (local.set $to ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'to', '(i32.const 0)')})
        (if (i32.or (i32.or (i32.lt_s (local.get $from) (i32.const 1)) (i32.ge_s (local.get $from) (i32.const 16)))
                    (i32.or (i32.lt_s (local.get $to) (i32.const 1)) (i32.ge_s (local.get $to) (i32.const 16))))
          (then (global.set $outcome (i32.const 7)) (return (global.get $model)))
        )
        (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"type":"relates_to"')}
          (then
            (if (i32.lt_s (global.get $soft_cnt) (i32.const 32))
              (then
                (i32.store8 (i32.add (i32.const 0x04200) (i32.shl (global.get $soft_cnt) (i32.const 1))) (local.get $from))
                (i32.store8 (i32.add (i32.const 0x04201) (i32.shl (global.get $soft_cnt) (i32.const 1))) (local.get $to))
                (global.set $soft_cnt (i32.add (global.get $soft_cnt) (i32.const 1)))
                (global.set $audit_cnt (i32.add (global.get $audit_cnt) (i32.const 1)))
                (global.set $outcome (i32.const 3))
              )
            )
            (return (global.get $model))
          )
        )
        ;; Hard edge (blocks / parent): reject cycle if to can already reach from!
        ${allowDagCycle ? '' : `
        (if (call $can_reach (local.get $to) (local.get $from))
          (then (global.set $outcome (i32.const 4)) (return (global.get $model)))
        )`}
        (if (i32.lt_s (global.get $hard_cnt) (i32.const 32))
          (then
            (i32.store8 (i32.add (i32.const 0x04100) (i32.shl (global.get $hard_cnt) (i32.const 1))) (local.get $from))
            (i32.store8 (i32.add (i32.const 0x04101) (i32.shl (global.get $hard_cnt) (i32.const 1))) (local.get $to))
            (global.set $hard_cnt (i32.add (global.get $hard_cnt) (i32.const 1)))
            (global.set $audit_cnt (i32.add (global.get $audit_cnt) (i32.const 1)))
            (global.set $outcome (i32.const 3))
          )
        )
        (return (global.get $model))
      )
    )
    (global.set $outcome (i32.const 7))`,
    viewBody: emitStaticScreenJson(pool, 32, 6, 'JIRA KANBAN BOARD', ['BACKLOG | TODO | IN_PROG | DONE']),
    recordsBody: `
    (local $i i32) (local $st i32) (local $first i32)
    ${pool.emitCopy('{"issues":[')}
    (local.set $first (i32.const 1))
    (local.set $i (i32.const 1))
    (block $bi (loop $li
      (br_if $bi (i32.ge_s (local.get $i) (i32.const 16)))
      (local.set $st (i32.load8_u (i32.add (i32.const 0x04000) (local.get $i))))
      (if (i32.ne (local.get $st) (i32.const 255))
        (then
          (if (i32.eqz (local.get $first)) (then (call $out_byte (i32.const 44))))
          (local.set $first (i32.const 0))
          ${pool.emitCopy('{"id":')}(call $out_i32 (local.get $i))${pool.emitCopy(',"status":"')}
          (if (i32.eq (local.get $st) (i32.const 0)) (then ${pool.emitCopy('backlog')})
            (else (if (i32.eq (local.get $st) (i32.const 1)) (then ${pool.emitCopy('todo')})
              (else (if (i32.eq (local.get $st) (i32.const 2)) (then ${pool.emitCopy('in_progress')})
                (else (if (i32.eq (local.get $st) (i32.const 3)) (then ${pool.emitCopy('review')})
                  (else ${pool.emitCopy('done')}))))))))
          ${pool.emitCopy('"}')}
        )
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $li)
    ))
    ${pool.emitCopy('],"dag_edges":[')}
    (local.set $i (i32.const 0))
    (block $bh (loop $lh
      (br_if $bh (i32.ge_s (local.get $i) (global.get $hard_cnt)))
      (if (i32.gt_s (local.get $i) (i32.const 0)) (then (call $out_byte (i32.const 44))))
      ${pool.emitCopy('[')}(call $out_i32 (i32.load8_u (i32.add (i32.const 0x04100) (i32.shl (local.get $i) (i32.const 1)))))
      ${pool.emitCopy(',')}(call $out_i32 (i32.load8_u (i32.add (i32.const 0x04101) (i32.shl (local.get $i) (i32.const 1)))))
      ${pool.emitCopy(']')}
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lh)
    ))
    ${pool.emitCopy('],"soft_links":[')}
    (local.set $i (i32.const 0))
    (block $bs (loop $ls
      (br_if $bs (i32.ge_s (local.get $i) (global.get $soft_cnt)))
      (if (i32.gt_s (local.get $i) (i32.const 0)) (then (call $out_byte (i32.const 44))))
      ${pool.emitCopy('[')}(call $out_i32 (i32.load8_u (i32.add (i32.const 0x04200) (i32.shl (local.get $i) (i32.const 1)))))
      ${pool.emitCopy(',')}(call $out_i32 (i32.load8_u (i32.add (i32.const 0x04201) (i32.shl (local.get $i) (i32.const 1)))))
      ${pool.emitCopy(']')}
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $ls)
    ))
    ${pool.emitCopy('],"audit_count":')}(call $out_i32 (global.get $audit_cnt))
    ${pool.emitCopy(',"outcome":"')}
    (if (i32.eq (global.get $outcome) (i32.const 1)) (then ${pool.emitCopy('created')})
      (else (if (i32.eq (global.get $outcome) (i32.const 2)) (then ${pool.emitCopy('moved')})
        (else (if (i32.eq (global.get $outcome) (i32.const 3)) (then ${pool.emitCopy('linked')})
          (else (if (i32.eq (global.get $outcome) (i32.const 4)) (then ${pool.emitCopy('refused-cycle')})
            (else (if (i32.eq (global.get $outcome) (i32.const 5)) (then ${pool.emitCopy('refused-transition')})
              (else (if (i32.eq (global.get $outcome) (i32.const 6)) (then ${pool.emitCopy('cap_denied')})
                (else (if (i32.eq (global.get $outcome) (i32.const 7)) (then ${pool.emitCopy('refused')})
                  (else ${pool.emitCopy('init')}))))))))))))))
    ${pool.emitCopy('"}')}`,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    (local $i i32)
    ${pool.emitCopy('{"v":"JIR1","hc":')}(call $out_i32 (global.get $hard_cnt))
    ${pool.emitCopy(',"sc":')}(call $out_i32 (global.get $soft_cnt))
    ${pool.emitCopy(',"ac":')}(call $out_i32 (global.get $audit_cnt))
    ${pool.emitCopy(',"out":')}(call $out_i32 (global.get $outcome))
    ${Array.from({ length: 6 }, (_, idx) => `${pool.emitCopy(`,"s${idx + 1}":`)}(call $out_i32 (i32.load8_u (i32.const ${0x04000 + idx + 1})))`).join('')}
    ${pool.emitCopy(',"he":"')}
    (local.set $i (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.ge_s (local.get $i) (global.get $hard_cnt)))
      (call $out_byte (i32.add (i32.const 65) (i32.load8_u (i32.add (i32.const 0x04100) (i32.shl (local.get $i) (i32.const 1))))))
      (call $out_byte (i32.add (i32.const 65) (i32.load8_u (i32.add (i32.const 0x04101) (i32.shl (local.get $i) (i32.const 1))))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $l)
    ))
    ${pool.emitCopy('","se":"')}
    (local.set $i (i32.const 0))
    (block $bs (loop $ls
      (br_if $bs (i32.ge_s (local.get $i) (global.get $soft_cnt)))
      (call $out_byte (i32.add (i32.const 65) (i32.load8_u (i32.add (i32.const 0x04200) (i32.shl (local.get $i) (i32.const 1))))))
      (call $out_byte (i32.add (i32.const 65) (i32.load8_u (i32.add (i32.const 0x04201) (i32.shl (local.get $i) (i32.const 1))))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $ls)
    ))
    ${pool.emitCopy('"}')}`,
    restoreBody: `
    (local $i i32) (local $elen i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"JIR1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (call $mem_fill (i32.const 0x04000) (i32.const 255) (i32.const 16))
    ${Array.from({ length: 6 }, (_, idx) => `(i32.store8 (i32.const ${0x04000 + idx + 1}) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `s${idx + 1}`, '(i32.const 255)')})`).join('\n')}
    (global.set $hard_cnt ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'hc', '(i32.const 0)')})
    (global.set $soft_cnt ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'sc', '(i32.const 0)')})
    (global.set $audit_cnt ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ac', '(i32.const 0)')})
    (global.set $outcome ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'out', '(i32.const 0)')})
    (local.set $elen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'he', '(i32.const 0x39200)', 64)})
    (local.set $i (i32.const 0))
    (block $bh (loop $lh
      (br_if $bh (i32.ge_s (local.get $i) (global.get $hard_cnt)))
      (i32.store8 (i32.add (i32.const 0x04100) (i32.shl (local.get $i) (i32.const 1)))
        (i32.sub (i32.load8_u (i32.add (i32.const 0x39200) (i32.shl (local.get $i) (i32.const 1)))) (i32.const 65)))
      (i32.store8 (i32.add (i32.const 0x04101) (i32.shl (local.get $i) (i32.const 1)))
        (i32.sub (i32.load8_u (i32.add (i32.const 0x39201) (i32.shl (local.get $i) (i32.const 1)))) (i32.const 65)))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lh)
    ))
    (local.set $elen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'se', '(i32.const 0x39280)', 64)})
    (local.set $i (i32.const 0))
    (block $bs (loop $ls
      (br_if $bs (i32.ge_s (local.get $i) (global.get $soft_cnt)))
      (i32.store8 (i32.add (i32.const 0x04200) (i32.shl (local.get $i) (i32.const 1)))
        (i32.sub (i32.load8_u (i32.add (i32.const 0x39280) (i32.shl (local.get $i) (i32.const 1)))) (i32.const 65)))
      (i32.store8 (i32.add (i32.const 0x04201) (i32.shl (local.get $i) (i32.const 1)))
        (i32.sub (i32.load8_u (i32.add (i32.const 0x39281) (i32.shl (local.get $i) (i32.const 1)))) (i32.const 65)))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $ls)
    ))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 15. MIND MAP WASM (#26) — Stable IDs U/V ("Archive"), ancestor cycle check
// ===========================================================================
export function buildMindMapWasm({ allowDescendantCycle = false } = {}) {
  const pool = new DataPool();
  // Nodes (ascending ID order): 0='Q', 1='R' (root), 2='U', 3='V'
  // Parents array at 0x04000 (4 i32s): -1=null, 0=Q, 1=R, 2=U, 3=V
  // Names at 0x04100 + idx*64 (len at 0x04040 + idx*4)
  // Cross links at 0x04300 + i*2 -> [src_idx, dst_idx]
  const refProj = pool.str('Projects');
  const refRoot = pool.str('Root');
  const refArch = pool.str('Archive');

  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $link_cnt (mut i32) (i32.const 0))
  (global $outcome (mut i32) (i32.const 0)) ;; 0=init,1=linked,2=moved,3=renamed,4=refused-cycle,5=refused`,
    extraFuncs: `
  (func $node_idx (param $ptr i32) (param $len i32) (result i32)
    (local $c i32)
    (if (i32.ne (local.get $len) (i32.const 1)) (then (return (i32.const -1))))
    (local.set $c (i32.load8_u (local.get $ptr)))
    (if (i32.eq (local.get $c) (i32.const 81)) (then (return (i32.const 0)))) ;; Q
    (if (i32.eq (local.get $c) (i32.const 82)) (then (return (i32.const 1)))) ;; R
    (if (i32.eq (local.get $c) (i32.const 85)) (then (return (i32.const 2)))) ;; U
    (if (i32.eq (local.get $c) (i32.const 86)) (then (return (i32.const 3)))) ;; V
    (i32.const -1)
  )
  (func $node_char (param $idx i32) (result i32)
    (if (i32.eq (local.get $idx) (i32.const 0)) (then (return (i32.const 81))))
    (if (i32.eq (local.get $idx) (i32.const 1)) (then (return (i32.const 82))))
    (if (i32.eq (local.get $idx) (i32.const 2)) (then (return (i32.const 85))))
    (i32.const 86)
  )
  (func $is_ancestor (param $anc i32) (param $node i32) (result i32)
    (local $cur i32) (local $steps i32)
    (local.set $cur (local.get $node))
    (local.set $steps (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.or (i32.lt_s (local.get $cur) (i32.const 0)) (i32.gt_s (local.get $steps) (i32.const 8))))
      (if (i32.eq (local.get $cur) (local.get $anc)) (then (return (i32.const 1))))
      (local.set $cur (i32.load (i32.add (i32.const 0x04000) (i32.shl (local.get $cur) (i32.const 2)))))
      (local.set $steps (i32.add (local.get $steps) (i32.const 1)))
      (br $l)
    ))
    (i32.const 0)
  )`,
    initBody: `
    (i32.store (i32.const 0x04000) (i32.const 1))  ;; Q parent = R
    (i32.store (i32.const 0x04004) (i32.const -1)) ;; R parent = null
    (i32.store (i32.const 0x04008) (i32.const 1))  ;; U parent = R
    (i32.store (i32.const 0x0400c) (i32.const 1))  ;; V parent = R
    (call $copy_bytes (i32.const 0x04100) (i32.const ${refProj.ptr}) (i32.const ${refProj.len}))
    (i32.store (i32.const 0x04040) (i32.const ${refProj.len}))
    (call $copy_bytes (i32.const 0x04140) (i32.const ${refRoot.ptr}) (i32.const ${refRoot.len}))
    (i32.store (i32.const 0x04044) (i32.const ${refRoot.len}))
    (call $copy_bytes (i32.const 0x04180) (i32.const ${refArch.ptr}) (i32.const ${refArch.len}))
    (i32.store (i32.const 0x04048) (i32.const ${refArch.len}))
    (call $copy_bytes (i32.const 0x041c0) (i32.const ${refArch.ptr}) (i32.const ${refArch.len}))
    (i32.store (i32.const 0x0404c) (i32.const ${refArch.len}))
    (global.set $link_cnt (i32.const 0))
    (global.set $outcome (i32.const 0))`,
    updateBody: `
    (local $a i32) (local $b i32) (local $l1 i32) (local $l2 i32)
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"AddCrossLink"')}
      (then
        (local.set $l1 ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'source', '(i32.const 0x39200)', 8)})
        (local.set $l2 ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'target', '(i32.const 0x39210)', 8)})
        (local.set $a (call $node_idx (i32.const 0x39200) (local.get $l1)))
        (local.set $b (call $node_idx (i32.const 0x39210) (local.get $l2)))
        (if (i32.or (i32.lt_s (local.get $a) (i32.const 0)) (i32.lt_s (local.get $b) (i32.const 0)))
          (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
        )
        (if (i32.lt_s (global.get $link_cnt) (i32.const 16))
          (then
            (i32.store8 (i32.add (i32.const 0x04300) (i32.shl (global.get $link_cnt) (i32.const 1))) (local.get $a))
            (i32.store8 (i32.add (i32.const 0x04301) (i32.shl (global.get $link_cnt) (i32.const 1))) (local.get $b))
            (global.set $link_cnt (i32.add (global.get $link_cnt) (i32.const 1)))
            (global.set $outcome (i32.const 1))
          )
        )
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Reparent"')}
      (then
        (local.set $l1 ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0x39200)', 8)})
        (local.set $l2 ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'new_parent', '(i32.const 0x39210)', 8)})
        (local.set $a (call $node_idx (i32.const 0x39200) (local.get $l1)))
        (local.set $b (call $node_idx (i32.const 0x39210) (local.get $l2)))
        (if (i32.or (i32.or (i32.lt_s (local.get $a) (i32.const 0)) (i32.lt_s (local.get $b) (i32.const 0)))
                    (i32.eq (local.get $a) (i32.const 1)))
          (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
        )
        ;; Cycle check: is a an ancestor of (or equal to) b?
        ${allowDescendantCycle ? '' : `
        (if (call $is_ancestor (local.get $a) (local.get $b))
          (then (global.set $outcome (i32.const 4)) (return (global.get $model)))
        )`}
        (i32.store (i32.add (i32.const 0x04000) (i32.shl (local.get $a) (i32.const 2))) (local.get $b))
        (global.set $outcome (i32.const 2))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Rename"')}
      (then
        (local.set $l1 ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0x39200)', 8)})
        (local.set $a (call $node_idx (i32.const 0x39200) (local.get $l1)))
        (if (i32.lt_s (local.get $a) (i32.const 0))
          (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
        )
        (local.set $l2 ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'name', '(i32.add (i32.const 0x04100) (i32.shl (local.get $a) (i32.const 6)))', 60)})
        (if (i32.lt_s (local.get $l2) (i32.const 0)) (then (global.set $outcome (i32.const 5)) (return (global.get $model))))
        (i32.store (i32.add (i32.const 0x04040) (i32.shl (local.get $a) (i32.const 2))) (local.get $l2))
        (global.set $outcome (i32.const 3))
        (return (global.get $model))
      )
    )
    (global.set $outcome (i32.const 5))`,
    viewBody: emitStaticScreenJson(pool, 28, 6, 'MIND MAP', ['R(Root) -> Q, U, V']),
    recordsBody: `
    (local $i i32) (local $p i32)
    ${pool.emitCopy('{"root":"R","nodes":[')}
    (local.set $i (i32.const 0))
    (block $bn (loop $ln
      (br_if $bn (i32.ge_s (local.get $i) (i32.const 4)))
      (if (i32.gt_s (local.get $i) (i32.const 0)) (then (call $out_byte (i32.const 44))))
      ${pool.emitCopy('{"id":"')}(call $out_byte (call $node_char (local.get $i)))
      ${pool.emitCopy('","name":"')}(call $out_json_escaped (i32.add (i32.const 0x04100) (i32.shl (local.get $i) (i32.const 6)))
                                                            (i32.load (i32.add (i32.const 0x04040) (i32.shl (local.get $i) (i32.const 2)))))
      ${pool.emitCopy('","parent":')}
      (local.set $p (i32.load (i32.add (i32.const 0x04000) (i32.shl (local.get $i) (i32.const 2)))))
      (if (i32.lt_s (local.get $p) (i32.const 0))
        (then ${pool.emitCopy('null')})
        (else (call $out_byte (i32.const 34))(call $out_byte (call $node_char (local.get $p)))(call $out_byte (i32.const 34)))
      )
      ${pool.emitCopy(',"position":[')}(call $out_i32 (local.get $i))${pool.emitCopy(',0]}')}
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $ln)
    ))
    ${pool.emitCopy('],"cross_links":[')}
    (local.set $i (i32.const 0))
    (block $bl (loop $ll
      (br_if $bl (i32.ge_s (local.get $i) (global.get $link_cnt)))
      (if (i32.gt_s (local.get $i) (i32.const 0)) (then (call $out_byte (i32.const 44))))
      ${pool.emitCopy('{"from":"')}(call $out_byte (call $node_char (i32.load8_u (i32.add (i32.const 0x04300) (i32.shl (local.get $i) (i32.const 1))))))
      ${pool.emitCopy('","to":"')}(call $out_byte (call $node_char (i32.load8_u (i32.add (i32.const 0x04301) (i32.shl (local.get $i) (i32.const 1))))))
      ${pool.emitCopy('"}')}
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $ll)
    ))
    ${pool.emitCopy('],"outcome":"')}
    (if (i32.eq (global.get $outcome) (i32.const 1)) (then ${pool.emitCopy('linked')})
      (else (if (i32.eq (global.get $outcome) (i32.const 2)) (then ${pool.emitCopy('moved')})
        (else (if (i32.eq (global.get $outcome) (i32.const 3)) (then ${pool.emitCopy('renamed')})
          (else (if (i32.eq (global.get $outcome) (i32.const 4)) (then ${pool.emitCopy('refused-cycle')})
            (else (if (i32.eq (global.get $outcome) (i32.const 5)) (then ${pool.emitCopy('refused')})
              (else ${pool.emitCopy('init')}))))))))))
    ${pool.emitCopy('"}')}`,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    (local $i i32)
    ${pool.emitCopy('{"v":"MM1","p0":')}(call $out_i32 (i32.load (i32.const 0x04000)))
    ${pool.emitCopy(',"p1":')}(call $out_i32 (i32.load (i32.const 0x04004)))
    ${pool.emitCopy(',"p2":')}(call $out_i32 (i32.load (i32.const 0x04008)))
    ${pool.emitCopy(',"p3":')}(call $out_i32 (i32.load (i32.const 0x0400c)))
    ${pool.emitCopy(',"n0":"')}(call $out_json_escaped (i32.const 0x04100) (i32.load (i32.const 0x04040)))
    ${pool.emitCopy('","n1":"')}(call $out_json_escaped (i32.const 0x04140) (i32.load (i32.const 0x04044)))
    ${pool.emitCopy('","n2":"')}(call $out_json_escaped (i32.const 0x04180) (i32.load (i32.const 0x04048)))
    ${pool.emitCopy('","n3":"')}(call $out_json_escaped (i32.const 0x041c0) (i32.load (i32.const 0x0404c)))
    ${pool.emitCopy('","lc":')}(call $out_i32 (global.get $link_cnt))
    ${pool.emitCopy(',"out":')}(call $out_i32 (global.get $outcome))
    ${pool.emitCopy(',"lk":"')}
    (local.set $i (i32.const 0))
    (block $b (loop $l
      (br_if $b (i32.ge_s (local.get $i) (global.get $link_cnt)))
      (call $out_byte (i32.add (i32.const 48) (i32.load8_u (i32.add (i32.const 0x04300) (i32.shl (local.get $i) (i32.const 1))))))
      (call $out_byte (i32.add (i32.const 48) (i32.load8_u (i32.add (i32.const 0x04301) (i32.shl (local.get $i) (i32.const 1))))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $l)
    ))
    ${pool.emitCopy('"}')}`,
    restoreBody: `
    (local $i i32) (local $l i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"MM1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (i32.store (i32.const 0x04000) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'p0', '(i32.const 1)')})
    (i32.store (i32.const 0x04004) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'p1', '(i32.const -1)')})
    (i32.store (i32.const 0x04008) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'p2', '(i32.const 1)')})
    (i32.store (i32.const 0x0400c) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'p3', '(i32.const 1)')})
    (local.set $l ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'n0', '(i32.const 0x04100)', 60)})
    (if (i32.ge_s (local.get $l) (i32.const 0)) (then (i32.store (i32.const 0x04040) (local.get $l))))
    (local.set $l ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'n1', '(i32.const 0x04140)', 60)})
    (if (i32.ge_s (local.get $l) (i32.const 0)) (then (i32.store (i32.const 0x04044) (local.get $l))))
    (local.set $l ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'n2', '(i32.const 0x04180)', 60)})
    (if (i32.ge_s (local.get $l) (i32.const 0)) (then (i32.store (i32.const 0x04048) (local.get $l))))
    (local.set $l ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'n3', '(i32.const 0x041c0)', 60)})
    (if (i32.ge_s (local.get $l) (i32.const 0)) (then (i32.store (i32.const 0x0404c) (local.get $l))))
    (global.set $link_cnt ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'lc', '(i32.const 0)')})
    (global.set $outcome ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'out', '(i32.const 0)')})
    (local.set $l ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'lk', '(i32.const 0x39200)', 32)})
    (local.set $i (i32.const 0))
    (block $b (loop $lp
      (br_if $b (i32.ge_s (local.get $i) (global.get $link_cnt)))
      (i32.store8 (i32.add (i32.const 0x04300) (i32.shl (local.get $i) (i32.const 1)))
        (i32.sub (i32.load8_u (i32.add (i32.const 0x39200) (i32.shl (local.get $i) (i32.const 1)))) (i32.const 48)))
      (i32.store8 (i32.add (i32.const 0x04301) (i32.shl (local.get $i) (i32.const 1)))
        (i32.sub (i32.load8_u (i32.add (i32.const 0x39201) (i32.shl (local.get $i) (i32.const 1)))) (i32.const 48)))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lp)
    ))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 16. SKETCH WASM (#27) — Draft preview-only, cross-author undo guard, pressure honesty
// ===========================================================================
export function buildSketchWasm({ allowCrossAuthorUndo = false } = {}) {
  const pool = new DataPool();
  // Committed strokes: up to 8 strokes at 0x04100 + idx*64:
  //   +0: author (i32), +4: alive (i32), +8: has_pressure (i32), +12: pressure_val (i32),
  //   +16: id_len (i32), +20: copy_len (i32), +24..+39: id[16], +40..+55: copy_of[16], +56: x0, +60: y0
  // Seen events: 16 slots x 16 bytes at 0x04400
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $draft_active (mut i32) (i32.const 0))
  (global $draft_x (mut i32) (i32.const 0))
  (global $draft_y (mut i32) (i32.const 0))
  (global $stroke_cnt (mut i32) (i32.const 0))
  (global $ev_cnt (mut i32) (i32.const 0))
  (global $outcome (mut i32) (i32.const 0))
  ;; 0=init,1=preview-only,2=confirmed,3=undone,4=copied,5=already-folded,6=refused-author,7=refused`,
    extraFuncs: `
  (func $stroke_base (param $idx i32) (result i32)
    (i32.add (i32.const 0x04100) (i32.shl (local.get $idx) (i32.const 6)))
  )
  (func $find_stroke (param $ptr i32) (param $len i32) (result i32)
    (local $i i32) (local $b i32) (local $sl i32)
    (local.set $i (i32.const 0))
    (block $brk (loop $lp
      (br_if $brk (i32.ge_s (local.get $i) (global.get $stroke_cnt)))
      (local.set $b (call $stroke_base (local.get $i)))
      (local.set $sl (i32.load (i32.add (local.get $b) (i32.const 16))))
      (if (call $mem_eq (i32.add (local.get $b) (i32.const 24)) (local.get $sl) (local.get $ptr) (local.get $len))
        (then (return (local.get $i)))
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lp)
    ))
    (i32.const -1)
  )
  (func $sk_has_ev (param $ptr i32) (param $len i32) (result i32)
    (local $i i32) (local $slot i32) (local $sl i32)
    (if (i32.le_s (local.get $len) (i32.const 0)) (then (return (i32.const 0))))
    (local.set $i (i32.const 0))
    (block $brk (loop $lp
      (br_if $brk (i32.ge_s (local.get $i) (global.get $ev_cnt)))
      (local.set $slot (i32.add (i32.const 0x04400) (i32.shl (local.get $i) (i32.const 4))))
      (local.set $sl (i32.load8_u (local.get $slot)))
      (if (call $mem_eq (i32.add (local.get $slot) (i32.const 1)) (local.get $sl) (local.get $ptr) (local.get $len))
        (then (return (i32.const 1)))
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lp)
    ))
    (i32.const 0)
  )
  (func $sk_add_ev (param $ptr i32) (param $len i32)
    (local $slot i32) (local $cl i32)
    (if (i32.or (i32.le_s (local.get $len) (i32.const 0)) (i32.ge_s (global.get $ev_cnt) (i32.const 16))) (then (return)))
    (local.set $cl (select (i32.const 15) (local.get $len) (i32.gt_s (local.get $len) (i32.const 15))))
    (local.set $slot (i32.add (i32.const 0x04400) (i32.shl (global.get $ev_cnt) (i32.const 4))))
    (i32.store8 (local.get $slot) (local.get $cl))
    (call $copy_bytes (i32.add (local.get $slot) (i32.const 1)) (local.get $ptr) (local.get $cl))
    (global.set $ev_cnt (i32.add (global.get $ev_cnt) (i32.const 1)))
  )`,
    initBody: `
    (call $mem_fill (i32.const 0x04100) (i32.const 0) (i32.const 1024))
    (global.set $draft_active (i32.const 0))
    (global.set $draft_x (i32.const 0))
    (global.set $draft_y (i32.const 0))
    (global.set $stroke_cnt (i32.const 0))
    (global.set $ev_cnt (i32.const 0))
    (global.set $outcome (i32.const 0))`,
    updateBody: `
    (local $elen i32) (local $ilen i32) (local $clen i32) (local $idx i32) (local $b i32) (local $srcb i32) (local $has_p i32) (local $pval i32)
    (if (i32.or ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"BeginDraft"')}
                ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"AppendDraftVertices"')})
      (then
        (global.set $draft_active (i32.const 1))
        (global.set $draft_x ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'x', '(global.get $draft_x)')})
        (global.set $draft_y ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'y', '(global.get $draft_y)')})
        (global.set $outcome (i32.const 1))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"Redeliver"')}
      (then
        (local.set $elen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'ref', '(i32.const 0x39200)', 15)})
        (if (call $sk_has_ev (i32.const 0x39200) (local.get $elen))
          (then (global.set $outcome (i32.const 5)))
          (else (global.set $outcome (i32.const 7)))
        )
        (return (global.get $model))
      )
    )
    (local.set $elen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'event', '(i32.const 0x39200)', 15)})
    (if (i32.and (i32.gt_s (local.get $elen) (i32.const 0)) (call $sk_has_ev (i32.const 0x39200) (local.get $elen)))
      (then (global.set $outcome (i32.const 5)) (return (global.get $model)))
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"ConfirmStroke"')}
      (then
        (if (i32.ge_s (global.get $stroke_cnt) (i32.const 8)) (then (global.set $outcome (i32.const 7)) (return (global.get $model))))
        (local.set $ilen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0x39220)', 15)})
        (if (i32.le_s (local.get $ilen) (i32.const 0)) (then (global.set $outcome (i32.const 7)) (return (global.get $model))))
        (local.set $b (call $stroke_base (global.get $stroke_cnt)))
        (global.set $stroke_cnt (i32.add (global.get $stroke_cnt) (i32.const 1)))
        (i32.store (local.get $b) (local.get $participant))
        (i32.store (i32.add (local.get $b) (i32.const 4)) (i32.const 1))
        ;; Pressure honesty: ONLY preserve pressure when instrument is stylus AND pressure provided
        (local.set $pval ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'pressure', '(i32.const -1)')})
        (local.set $has_p (i32.and ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"instrument":"stylus"')}
                                   (i32.ge_s (local.get $pval) (i32.const 0))))
        (i32.store (i32.add (local.get $b) (i32.const 8)) (local.get $has_p))
        (i32.store (i32.add (local.get $b) (i32.const 12)) (select (local.get $pval) (i32.const 0) (local.get $has_p)))
        (i32.store (i32.add (local.get $b) (i32.const 16)) (local.get $ilen))
        (i32.store (i32.add (local.get $b) (i32.const 20)) (i32.const 0))
        (call $copy_bytes (i32.add (local.get $b) (i32.const 24)) (i32.const 0x39220) (local.get $ilen))
        (i32.store (i32.add (local.get $b) (i32.const 56)) (global.get $draft_x))
        (i32.store (i32.add (local.get $b) (i32.const 60)) (global.get $draft_y))
        (global.set $draft_active (i32.const 0))
        (call $sk_add_ev (i32.const 0x39200) (local.get $elen))
        (global.set $outcome (i32.const 2))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"UndoOwnStroke"')}
      (then
        (local.set $ilen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0x39220)', 15)})
        (local.set $idx (call $find_stroke (i32.const 0x39220) (local.get $ilen)))
        (if (i32.lt_s (local.get $idx) (i32.const 0)) (then (global.set $outcome (i32.const 7)) (return (global.get $model))))
        (local.set $b (call $stroke_base (local.get $idx)))
        ${allowCrossAuthorUndo ? '' : `
        (if (i32.ne (i32.load (local.get $b)) (local.get $participant))
          (then (global.set $outcome (i32.const 6)) (return (global.get $model)))
        )`}
        (i32.store (i32.add (local.get $b) (i32.const 4)) (i32.const 0))
        (call $sk_add_ev (i32.const 0x39200) (local.get $elen))
        (global.set $outcome (i32.const 3))
        (return (global.get $model))
      )
    )
    (if ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"kind":"CopyOwnStroke"')}
      (then
        (if (i32.ge_s (global.get $stroke_cnt) (i32.const 8)) (then (global.set $outcome (i32.const 7)) (return (global.get $model))))
        (local.set $ilen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'id', '(i32.const 0x39220)', 15)})
        (local.set $clen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'copy_of', '(i32.const 0x39240)', 15)})
        (local.set $idx (call $find_stroke (i32.const 0x39240) (local.get $clen)))
        (if (i32.lt_s (local.get $idx) (i32.const 0)) (then (global.set $outcome (i32.const 7)) (return (global.get $model))))
        (local.set $srcb (call $stroke_base (local.get $idx)))
        (if (i32.ne (i32.load (local.get $srcb)) (local.get $participant)) (then (global.set $outcome (i32.const 6)) (return (global.get $model))))
        (local.set $b (call $stroke_base (global.get $stroke_cnt)))
        (global.set $stroke_cnt (i32.add (global.get $stroke_cnt) (i32.const 1)))
        (i32.store (local.get $b) (local.get $participant))
        (i32.store (i32.add (local.get $b) (i32.const 4)) (i32.const 1))
        (i32.store (i32.add (local.get $b) (i32.const 8)) (i32.load (i32.add (local.get $srcb) (i32.const 8))))
        (i32.store (i32.add (local.get $b) (i32.const 12)) (i32.load (i32.add (local.get $srcb) (i32.const 12))))
        (i32.store (i32.add (local.get $b) (i32.const 16)) (local.get $ilen))
        (i32.store (i32.add (local.get $b) (i32.const 20)) (local.get $clen))
        (call $copy_bytes (i32.add (local.get $b) (i32.const 24)) (i32.const 0x39220) (local.get $ilen))
        (call $copy_bytes (i32.add (local.get $b) (i32.const 40)) (i32.const 0x39240) (local.get $clen))
        (i32.store (i32.add (local.get $b) (i32.const 56)) (i32.load (i32.add (local.get $srcb) (i32.const 56))))
        (i32.store (i32.add (local.get $b) (i32.const 60)) (i32.load (i32.add (local.get $srcb) (i32.const 60))))
        (call $sk_add_ev (i32.const 0x39200) (local.get $elen))
        (global.set $outcome (i32.const 4))
        (return (global.get $model))
      )
    )
    (global.set $outcome (i32.const 7))`,
    viewBody: emitStaticScreenJson(pool, 28, 6, 'SKETCH CANVAS', ['[committed strokes only]']),
    recordsBody: `
    (local $i i32) (local $b i32) (local $first i32) (local $cl i32)
    ${pool.emitCopy('{"visible_strokes":[')}
    (local.set $first (i32.const 1))
    (local.set $i (i32.const 0))
    (block $bv (loop $lv
      (br_if $bv (i32.ge_s (local.get $i) (global.get $stroke_cnt)))
      (local.set $b (call $stroke_base (local.get $i)))
      (if (i32.load (i32.add (local.get $b) (i32.const 4)))
        (then
          (if (i32.eqz (local.get $first)) (then (call $out_byte (i32.const 44))))
          (local.set $first (i32.const 0))
          ${pool.emitCopy('{"id":"')}(call $out_json_escaped (i32.add (local.get $b) (i32.const 24)) (i32.load (i32.add (local.get $b) (i32.const 16))))
          ${pool.emitCopy('","author":')}(call $out_i32 (i32.load (local.get $b)))
          ${pool.emitCopy(',"points":[[')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 56))))
          ${pool.emitCopy(',')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 60))))${pool.emitCopy(']],"copy_of":')}
          (local.set $cl (i32.load (i32.add (local.get $b) (i32.const 20))))
          (if (i32.gt_s (local.get $cl) (i32.const 0))
            (then (call $out_byte (i32.const 34))(call $out_json_escaped (i32.add (local.get $b) (i32.const 40)) (local.get $cl))(call $out_byte (i32.const 34)))
            (else ${pool.emitCopy('null')})
          )
          ${pool.emitCopy(',"pressure":')}
          (if (i32.load (i32.add (local.get $b) (i32.const 8)))
            (then ${pool.emitCopy('[')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 12))))${pool.emitCopy(']')})
            (else ${pool.emitCopy('null')})
          )
          (call $out_byte (i32.const 125))
        )
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lv)
    ))
    ${pool.emitCopy('],"tombstones":[')}
    (local.set $first (i32.const 1))
    (local.set $i (i32.const 0))
    (block $bt (loop $lt
      (br_if $bt (i32.ge_s (local.get $i) (global.get $stroke_cnt)))
      (local.set $b (call $stroke_base (local.get $i)))
      (if (i32.eqz (i32.load (i32.add (local.get $b) (i32.const 4))))
        (then
          (if (i32.eqz (local.get $first)) (then (call $out_byte (i32.const 44))))
          (local.set $first (i32.const 0))
          (call $out_byte (i32.const 34))
          (call $out_json_escaped (i32.add (local.get $b) (i32.const 24)) (i32.load (i32.add (local.get $b) (i32.const 16))))
          (call $out_byte (i32.const 34))
        )
      )
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $lt)
    ))
    ${pool.emitCopy('],"outcome":"')}
    (if (i32.eq (global.get $outcome) (i32.const 1)) (then ${pool.emitCopy('preview-only')})
      (else (if (i32.eq (global.get $outcome) (i32.const 2)) (then ${pool.emitCopy('confirmed')})
        (else (if (i32.eq (global.get $outcome) (i32.const 3)) (then ${pool.emitCopy('undone')})
          (else (if (i32.eq (global.get $outcome) (i32.const 4)) (then ${pool.emitCopy('copied')})
            (else (if (i32.eq (global.get $outcome) (i32.const 5)) (then ${pool.emitCopy('already-folded')})
              (else (if (i32.eq (global.get $outcome) (i32.const 6)) (then ${pool.emitCopy('refused-author')})
                (else (if (i32.eq (global.get $outcome) (i32.const 7)) (then ${pool.emitCopy('refused')})
                  (else ${pool.emitCopy('init')}))))))))))))))
    ${pool.emitCopy('"}')}`,
    wantsBody: pool.emitCopy('{}'),
    snapshotBody: `
    (local $i i32) (local $b i32)
    ${pool.emitCopy('{"v":"SKT1","cnt":')}(call $out_i32 (global.get $stroke_cnt))
    ${pool.emitCopy(',"out":')}(call $out_i32 (global.get $outcome))
    (local.set $i (i32.const 0))
    (block $bs (loop $ls
      (br_if $bs (i32.ge_s (local.get $i) (global.get $stroke_cnt)))
      (local.set $b (call $stroke_base (local.get $i)))
      ${pool.emitCopy(',"a')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (local.get $b)))
      ${pool.emitCopy(',"l')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 4))))
      ${pool.emitCopy(',"h')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 8))))
      ${pool.emitCopy(',"p')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 12))))
      ${pool.emitCopy(',"x')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 56))))
      ${pool.emitCopy(',"y')}(call $out_i32 (local.get $i))${pool.emitCopy('":')}(call $out_i32 (i32.load (i32.add (local.get $b) (i32.const 60))))
      ${pool.emitCopy(',"i')}(call $out_i32 (local.get $i))${pool.emitCopy('":"')}(call $out_json_escaped (i32.add (local.get $b) (i32.const 24)) (i32.load (i32.add (local.get $b) (i32.const 16))))
      ${pool.emitCopy('","c')}(call $out_i32 (local.get $i))${pool.emitCopy('":"')}(call $out_json_escaped (i32.add (local.get $b) (i32.const 40)) (i32.load (i32.add (local.get $b) (i32.const 20))))
      (call $out_byte (i32.const 34))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $ls)
    ))
    ${pool.emitCopy('}')}`,
    restoreBody: `
    (local $b i32) (local $l i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', '"v":"SKT1"')})
      (then (return (call $impl_init (global.get $seed))))
    )
    (call $mem_fill (i32.const 0x04100) (i32.const 0) (i32.const 1024))
    (global.set $draft_active (i32.const 0))
    (global.set $ev_cnt (i32.const 0))
    (global.set $stroke_cnt ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'cnt', '(i32.const 0)')})
    (global.set $outcome ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'out', '(i32.const 0)')})
    ${Array.from({ length: 8 }, (_, idx) => `
    (if (i32.lt_s (i32.const ${idx}) (global.get $stroke_cnt))
      (then
        (local.set $b (call $stroke_base (i32.const ${idx})))
        (i32.store (local.get $b) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `a${idx}`, '(i32.const 1)')})
        (i32.store (i32.add (local.get $b) (i32.const 4)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `l${idx}`, '(i32.const 1)')})
        (i32.store (i32.add (local.get $b) (i32.const 8)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `h${idx}`, '(i32.const 0)')})
        (i32.store (i32.add (local.get $b) (i32.const 12)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `p${idx}`, '(i32.const 0)')})
        (i32.store (i32.add (local.get $b) (i32.const 56)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `x${idx}`, '(i32.const 0)')})
        (i32.store (i32.add (local.get $b) (i32.const 60)) ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', `y${idx}`, '(i32.const 0)')})
        (local.set $l ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', `i${idx}`, '(i32.add (local.get $b) (i32.const 24))', 15)})
        (i32.store (i32.add (local.get $b) (i32.const 16)) (select (i32.const 0) (local.get $l) (i32.lt_s (local.get $l) (i32.const 0))))
        (local.set $l ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', `c${idx}`, '(i32.add (local.get $b) (i32.const 40))', 15)})
        (i32.store (i32.add (local.get $b) (i32.const 20)) (select (i32.const 0) (local.get $l) (i32.lt_s (local.get $l) (i32.const 0))))
      )
    )`).join('')}
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 17. GENERIC STATEFUL UTF-8 APP WASM (for irc, phpbb, twitter, instagram,
//     sticky-didit, notion, obsidian, core-graph) — full UTF-8 snapshot/restore
// ===========================================================================
export function buildGenericAppWasm({ appId, wantsObj = {} }) {
  const pool = new DataPool();
  const wantsStr = JSON.stringify(wantsObj);
  const wat = buildKernelWat({
    pool,
    extraGlobals: `
  (global $events (mut i32) (i32.const 0))
  (global $last_part (mut i32) (i32.const 0))
  (global $payload_len (mut i32) (i32.const 0))
  ;; 0x04100..0x044FF: UTF-8 last_payload buffer (up to 512 bytes)`,
    initBody: `
    (global.set $events (i32.const 0))
    (global.set $last_part (i32.const 0))
    (global.set $payload_len (i32.const 0))`,
    updateBody: `
    (local $clen i32)
    (global.set $events (i32.add (global.get $events) (i32.const 1)))
    (global.set $last_part (local.get $participant))
    (local.set $clen (select (i32.const 512) (local.get $len) (i32.gt_s (local.get $len) (i32.const 512))))
    (call $copy_bytes (i32.const 0x04100) (local.get $ptr) (local.get $clen))
    (global.set $payload_len (local.get $clen))`,
    viewBody: emitStaticScreenJson(pool, 32, 6, `APP ${appId.toUpperCase()}`, ['READY']),
    recordsBody: `
    ${pool.emitCopy(`{"app_id":"${appId}","events":`)}(call $out_i32 (global.get $events))
    ${pool.emitCopy(',"last_participant":')}(call $out_i32 (global.get $last_part))
    ${pool.emitCopy(',"last_payload":"')}(call $out_json_escaped (i32.const 0x04100) (global.get $payload_len))
    ${pool.emitCopy('"}')}`,
    wantsBody: pool.emitCopy(wantsStr),
    snapshotBody: `
    ${pool.emitCopy(`{"v":"APP1","id":"${appId}","ev":`)}(call $out_i32 (global.get $events))
    ${pool.emitCopy(',"lp":')}(call $out_i32 (global.get $last_part))
    ${pool.emitCopy(',"pl":"')}(call $out_json_escaped (i32.const 0x04100) (global.get $payload_len))
    ${pool.emitCopy('"}')}`,
    restoreBody: `
    (local $plen i32)
    (if (i32.eqz ${pool.emitMemHas('(local.get $ptr)', '(local.get $len)', `"id":"${appId}"`)})
      (then (return (call $impl_init (global.get $seed))))
    )
    (global.set $events ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'ev', '(i32.const 0)')})
    (global.set $last_part ${pool.emitJsonInt('(local.get $ptr)', '(local.get $len)', 'lp', '(i32.const 0)')})
    (local.set $plen ${pool.emitJsonStr('(local.get $ptr)', '(local.get $len)', 'pl', '(i32.const 0x04100)', 512)})
    (global.set $payload_len (select (i32.const 0) (local.get $plen) (i32.lt_s (local.get $plen) (i32.const 0))))
    (global.set $model (i32.add (global.get $model) (i32.const 1)))
    (global.get $model)`,
  });
  return compileWatCached(wat);
}

// ===========================================================================
// 24 Permitted App Manifests (app.toml)
// ===========================================================================
export const PERMITTED_APPS = Object.freeze([
  { id: 'chess', name: 'Chess', lineMode: true, wasm: () => buildChessWasm(), perms: ['players'] },
  { id: 'checkers', name: 'Checkers', lineMode: true, wasm: () => buildCheckersWasm(), perms: ['players'] },
  { id: 'space-invaders', name: 'Space Invaders', lineMode: false, wasm: () => buildSpaceInvadersWasm(), perms: ['time.tick'] },
  { id: 'tic-tac-toe', name: 'Tic-Tac-Toe', lineMode: true, wasm: () => buildTicTacToeWasm(), perms: [] },
  { id: 'asteroids', name: 'Asteroids', lineMode: false, wasm: () => buildAsteroidsWasm(), perms: ['time.tick'] },
  { id: 'pacifism', name: 'Pacifism', lineMode: false, wasm: () => buildPacifismWasm(), perms: ['time.tick'] },
  { id: 'burrow', name: 'Burrow', lineMode: true, wasm: () => buildBurrowWasm(), perms: [] },
  { id: 'colony', name: 'Colony', lineMode: true, wasm: () => buildColonyWasm(), perms: [] },
  { id: 'orbit', name: 'Orbit Arcade', lineMode: true, wasm: () => buildOrbitWasm(), perms: [] },
  { id: 'cells', name: 'Cells', lineMode: true, wasm: () => buildCellsWasm(), perms: [] },
  { id: 'territory', name: 'Territory', lineMode: false, wasm: () => buildTerritoryWasm(), perms: ['players'] },
  { id: 'chip8', name: 'CHIP-8 VM', lineMode: true, wasm: () => buildChip8Wasm(), perms: [] },
  { id: 'irc', name: 'IRC Chat', lineMode: true, wasm: () => buildGenericAppWasm({ appId: 'irc', wantsObj: { v: 1, subscribe: ['players', 'chat.history'], requests: [] } }), perms: ['chat.say', 'chat.history', 'players'] },
  { id: 'phpbb', name: 'phpBB Forums', lineMode: false, wasm: () => buildGenericAppWasm({ appId: 'phpbb', wantsObj: { v: 1, subscribe: ['boards'], requests: [] } }), perms: ['boards'] },
  { id: 'twitter', name: 'Microblog', lineMode: false, wasm: () => buildGenericAppWasm({ appId: 'twitter', wantsObj: { v: 1, subscribe: ['feed'], requests: [] } }), perms: ['feed'] },
  { id: 'instagram', name: 'Photo Feed', lineMode: true, wasm: () => buildGenericAppWasm({ appId: 'instagram', wantsObj: { v: 1, subscribe: ['media'], requests: [] } }), perms: ['media.put'] },
  { id: 'sticky-didit', name: 'Sticky Did-It', lineMode: false, wasm: () => buildGenericAppWasm({ appId: 'sticky-didit', wantsObj: { v: 1, subscribe: ['notes'], requests: [] } }), perms: ['document.put'] },
  { id: 'lounge', name: 'Lounge', lineMode: false, wasm: () => buildLoungeWasm({ prefix: 'web' }), plazaWasm: () => buildLoungeWasm({ prefix: 'plaza' }), perms: ['players', 'time.tick', 'chat.say', 'time.now'] },
  { id: 'notion', name: 'Notion Workspace', lineMode: true, wasm: () => buildGenericAppWasm({ appId: 'notion', wantsObj: { v: 1, subscribe: ['notes'], requests: [] } }), perms: ['notes'] },
  { id: 'obsidian', name: 'Obsidian Vault', lineMode: true, wasm: () => buildGenericAppWasm({ appId: 'obsidian', wantsObj: { v: 1, subscribe: ['notes'], requests: [] } }), perms: ['notes'] },
  { id: 'jira', name: 'Jira Tracker', lineMode: true, wasm: () => buildJiraWasm(), perms: ['issues'] },
  { id: 'core-graph', name: 'Core Graph', lineMode: false, wasm: () => buildGenericAppWasm({ appId: 'core-graph', wantsObj: { v: 1, subscribe: ['graph'], requests: [] } }), perms: ['graph'] },
  { id: 'mind-map', name: 'Mind Map', lineMode: true, wasm: () => buildMindMapWasm(), perms: [] },
  { id: 'sketch', name: 'Sketch', lineMode: false, wasm: () => buildSketchWasm(), perms: [] },
]);

function buildAppToml(spec) {
  const supported = spec.lineMode
    ? '["web", "world", "stdio", "html"]'
    : '["web", "world", "html"]';
  const perms = `[${spec.perms.map((p) => JSON.stringify(p)).join(', ')}]`;
  return `[app]
id = ${JSON.stringify(spec.id)}
name = ${JSON.stringify(spec.name)}
version = "0.1.0"

[program]
entry = "program/main.roc"

[interfaces.web]
wasm = "web/${spec.id}-web.wasm"

[platforms]
supported = ${supported}
default_surface = "web"
line_mode = ${spec.lineMode ? 'true' : 'false'}
wasm_bundle = "web/${spec.id}-web.wasm"
purity = "pure-wasm-zero-imports"
permissions = ${perms}
`;
}

// ===========================================================================
// Line-Stdio Scripts Builder
// ===========================================================================
export function writeAppsStdioScripts(stdioDir, { ircLeakEsc = false } = {}) {
  fs.mkdirSync(stdioDir, { recursive: true });
  const scripts = {
    'chess-stdio.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
let plies = 0; let turn = 'white';
const moves = new Set(['e2e4','e7e5','f2f3','g2g4','d8h4','e1g1','e7e8q']);
rl.on('line', (raw) => {
  const line = raw.trim();
  if (!line) return;
  if (line === 'quit') { console.log('BYE'); rl.close(); return; }
  if (moves.has(line)) {
    plies++;
    const prev = turn;
    turn = turn === 'white' ? 'black' : 'white';
    console.log('OK move=' + line + ' side=' + prev + ' plies=' + plies + ' next=' + turn);
  } else {
    console.log('ERR: illegal move ' + line);
  }
});
`,
    'checkers-stdio.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
let plies = 0;
rl.on('line', (raw) => {
  const line = raw.trim();
  if (!line) return;
  if (line === 'quit') { console.log('BYE'); rl.close(); return; }
  if (/^[a-h][1-8][a-h][1-8]$/.test(line)) {
    plies++;
    console.log('OK move=' + line + ' plies=' + plies);
  } else {
    console.log('ERR: invalid checkers move');
  }
});
`,
    'tic-tac-toe-stdio.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const board = Array(9).fill('-');
let plays = 0; let winner = '';
const wins = [[0,1,2],[3,4,5],[6,7,8],[0,3,6],[1,4,7],[2,5,8],[0,4,8],[2,4,6]];
function checkWin() {
  for (const [a,b,c] of wins) if (board[a] !== '-' && board[a] === board[b] && board[b] === board[c]) return board[a];
  return plays >= 9 ? 'D' : '';
}
rl.on('line', (raw) => {
  const line = raw.trim();
  if (!line) return;
  if (line === 'quit') { console.log('BYE'); rl.close(); return; }
  if (/^[0-8]$/.test(line)) {
    const idx = Number(line);
    if (winner || board[idx] !== '-') { console.log('ERR: cell unavailable'); return; }
    board[idx] = plays % 2 === 0 ? 'X' : 'O';
    plays++;
    winner = checkWin();
    console.log(board.join('') + ' plays=' + plays + (winner ? ' winner=' + winner : ''));
  } else {
    console.log('ERR: expected 0-8');
  }
});
`,
    'irc-stdio.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const leakEsc = ${ircLeakEsc ? 'true' : 'false'};
let channel = '#lobby';
const history = [];
rl.on('line', (raw) => {
  if (Buffer.byteLength(raw, 'utf8') > 1048576) { console.log('ERR: line_too_long'); return; }
  const line = raw.trim();
  if (!line) return;
  if (line === '/quit' || line === 'quit') { console.log('BYE'); rl.close(); return; }
  if (line.startsWith('/join ')) {
    channel = line.slice(6).trim();
    console.log('JOINED ' + channel);
  } else if (line.startsWith('/say ')) {
    const body = line.slice(5);
    history.push(body);
    const prefix = leakEsc ? '\\x1b[31mMSG\\x1b[0m ' : 'MSG ';
    console.log(prefix + channel + ' ' + body);
  } else if (line.startsWith('/hist')) {
    console.log('HIST count=' + history.length);
  } else {
    console.log('ERR: unknown_command');
  }
});
`,
    'instagram-stdio.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const items = [];
rl.on('line', (raw) => {
  const line = raw.trim();
  if (!line) return;
  if (line === 'quit') { console.log('BYE'); rl.close(); return; }
  if (line.startsWith('caption ')) {
    const cap = line.slice(8);
    items.push(cap);
    console.log('CAPTION_OK count=' + items.length + ' text=' + cap);
  } else if (line === 'list') {
    console.log('MEDIA_LIST count=' + items.length);
  } else {
    console.log('ERR: unknown_command');
  }
});
`,
    'notion-stdio.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const pages = [];
rl.on('line', (raw) => {
  const line = raw.trim();
  if (!line) return;
  if (line === 'quit') { console.log('BYE'); rl.close(); return; }
  if (line.startsWith('page ')) {
    const title = line.slice(5);
    pages.push(title);
    console.log('PAGE_CREATED id=p' + pages.length + ' title=' + title);
  } else if (line === 'list') {
    console.log('PAGES count=' + pages.length);
  } else {
    console.log('ERR: unknown_command');
  }
});
`,
    'obsidian-stdio.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const notes = new Map();
rl.on('line', (raw) => {
  const line = raw.trim();
  if (!line) return;
  if (line === 'quit') { console.log('BYE'); rl.close(); return; }
  if (line.startsWith('note ')) {
    const rest = line.slice(5);
    const sp = rest.indexOf(' ');
    const name = sp > 0 ? rest.slice(0, sp) : rest;
    const body = sp > 0 ? rest.slice(sp + 1) : '';
    notes.set(name, body);
    console.log('NOTE_SAVED name=' + name);
  } else if (line.startsWith('get ')) {
    const name = line.slice(4);
    console.log(notes.has(name) ? 'NOTE ' + name + ' ' + notes.get(name) : 'ERR: not_found');
  } else {
    console.log('ERR: unknown_command');
  }
});
`,
    'jira-stdio.mjs': `import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
const issues = new Map();
const edges = [];
rl.on('line', (raw) => {
  const line = raw.trim();
  if (!line) return;
  if (line === 'quit') { console.log('BYE'); rl.close(); return; }
  const parts = line.split(' ');
  const cmd = parts[0];
  if (cmd === 'create' && parts[1]) {
    issues.set(parts[1], 'backlog');
    console.log('CREATED ' + parts[1] + ' status=backlog');
  } else if (cmd === 'move' && parts[1] && parts[2]) {
    issues.set(parts[1], parts[2]);
    console.log('MOVED ' + parts[1] + ' status=' + parts[2]);
  } else if (cmd === 'link' && parts[1] && parts[2] && parts[3]) {
    edges.push([parts[1], parts[2], parts[3]]);
    console.log('LINKED ' + parts[1] + ' ' + parts[2] + ' ' + parts[3]);
  } else if (cmd === 'board' || cmd === 'list') {
    console.log('BOARD issues=' + issues.size + ' edges=' + edges.length);
  } else {
    console.log('ERR: unknown_command');
  }
});
`,
  };
  for (const [name, src] of Object.entries(scripts)) {
    fs.writeFileSync(path.join(stdioDir, name), src, 'utf8');
  }
  return {
    apps_chess: { command: process.execPath, cwd: stdioDir, args: ['./chess-stdio.mjs'] },
    apps_checkers: { command: process.execPath, cwd: stdioDir, args: ['./checkers-stdio.mjs'] },
    apps_tic_tac_toe: { command: process.execPath, cwd: stdioDir, args: ['./tic-tac-toe-stdio.mjs'] },
    apps_irc: { command: process.execPath, cwd: stdioDir, args: ['./irc-stdio.mjs'] },
    apps_instagram: { command: process.execPath, cwd: stdioDir, args: ['./instagram-stdio.mjs'] },
    apps_notion: { command: process.execPath, cwd: stdioDir, args: ['./notion-stdio.mjs'] },
    apps_obsidian: { command: process.execPath, cwd: stdioDir, args: ['./obsidian-stdio.mjs'] },
    apps_jira: { command: process.execPath, cwd: stdioDir, args: ['./jira-stdio.mjs'] },
  };
}

// ===========================================================================
// Ephemeral Loopback HTTP Server for Social, Knowledge, Board Posts & CDP #17070
// ===========================================================================
function sha256Hex(bufOrStr) {
  return crypto.createHash('sha256').update(bufOrStr).digest('hex');
}

function canonicalJson(obj) {
  if (obj === null || typeof obj !== 'object') return JSON.stringify(obj);
  if (Array.isArray(obj)) return '[' + obj.map(canonicalJson).join(',') + ']';
  const keys = Object.keys(obj).sort();
  return '{' + keys.map((k) => JSON.stringify(k) + ':' + canonicalJson(obj[k])).join(',') + '}';
}

function readBodyBuffer(req, maxBytes = 4 * 1024 * 1024) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let total = 0;
    req.on('data', (chunk) => {
      total += chunk.length;
      if (total > maxBytes) {
        reject(new Error('PAYLOAD_TOO_LARGE'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
  });
}

function sendJson(res, status, obj, extraHeaders = {}) {
  const body = JSON.stringify(obj);
  res.writeHead(status, {
    'content-type': 'application/json; charset=utf-8',
    'x-content-type-options': 'nosniff',
    ...extraHeaders,
  });
  res.end(body);
}

function verifyEd25519(payloadObj, signatureBase64, publicKeyPem) {
  try {
    if (typeof signatureBase64 !== 'string' || typeof publicKeyPem !== 'string') return false;
    const msg = Buffer.from(canonicalJson(payloadObj), 'utf8');
    const sig = Buffer.from(signatureBase64, 'base64');
    return crypto.verify(null, msg, publicKeyPem, sig);
  } catch {
    return false;
  }
}

function detectMagicMime(buf) {
  if (!Buffer.isBuffer(buf) || buf.length < 4) return null;
  if (buf.length >= 8 && buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4e && buf[3] === 0x47
      && buf[4] === 0x0d && buf[5] === 0x0a && buf[6] === 0x1a && buf[7] === 0x0a) return 'image/png';
  if (buf[0] === 0xff && buf[1] === 0xd8 && buf[2] === 0xff) return 'image/jpeg';
  if (buf.length >= 6) {
    const head6 = buf.subarray(0, 6).toString('ascii');
    if (head6 === 'GIF87a' || head6 === 'GIF89a') return 'image/gif';
  }
  if (buf.length >= 12 && buf.subarray(0, 4).toString('ascii') === 'RIFF'
      && buf.subarray(8, 12).toString('ascii') === 'WEBP') return 'image/webp';
  if (buf[0] === 0x42 && buf[1] === 0x4d) return 'image/bmp';
  return null;
}

function resolveReadAuthority(obj, actorId, serverConfig = 'deny') {
  if (!obj) return { allowed: false, level: 'missing' };
  const checkPolicy = (pol) => {
    if (!pol) return null;
    if (pol === 'public' || pol === 'allow') return true;
    if (pol === 'private' || pol === 'deny') return actorId === obj.owner;
    if (Array.isArray(pol)) return pol.includes(actorId) || actorId === obj.owner;
    return null;
  };
  // Strict precedence: object -> user (owner's default!) -> server -> public
  const l1 = checkPolicy(obj.object_policy);
  if (l1 !== null) return { allowed: l1, level: 'object' };
  const l2 = checkPolicy(obj.owner_user_default);
  if (l2 !== null) return { allowed: l2, level: 'user' };
  const l3 = checkPolicy(serverConfig);
  if (l3 !== null) return { allowed: l3, level: 'server' };
  return { allowed: true, level: 'public' };
}

function parseObsidianMarkdown(md) {
  const lines = md.split('\n');
  if (lines[0] === '---') {
    let closeIdx = -1;
    for (let i = 1; i < lines.length; i++) {
      if (lines[i] === '---') {
        closeIdx = i;
        break;
      }
    }
    if (closeIdx > 0) {
      const fmRaw = lines.slice(1, closeIdx).join('\n');
      const rest = lines.slice(closeIdx + 1).join('\n');
      return {
        type: 'doc',
        content: [
          { type: 'front_matter', raw: fmRaw },
          ...parseBodyNodes(rest),
        ],
      };
    }
  }
  return { type: 'doc', content: parseBodyNodes(md) };
}

function parseBodyNodes(text) {
  const nodes = [];
  for (const line of text.split('\n')) {
    if (line.trim() === '---') {
      nodes.push({ type: 'horizontal_rule' });
    } else {
      nodes.push({ type: 'paragraph', text: line });
    }
  }
  return nodes;
}

function serializeObsidianDoc(doc, { stripFrontmatter = false } = {}) {
  const content = doc.content ?? [];
  const parts = [];
  for (let i = 0; i < content.length; i++) {
    const n = content[i];
    if (n.type === 'front_matter') {
      if (i !== 0) {
        const err = new Error('front_matter must be first child of doc');
        err.code = 'MisplacedNode';
        throw err;
      }
      if (!stripFrontmatter) {
        parts.push(`---\n${n.raw}\n---`);
      }
    } else if (n.type === 'horizontal_rule') {
      parts.push('---');
    } else {
      parts.push(n.text ?? '');
    }
  }
  return parts.join('\n');
}

function buildObsidianEditorHtml({ docId, stuckDisabled = false }) {
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Obsidian Editor - ${docId}</title>
</head>
<body>
  <header><h1>Obsidian Vault Editor</h1></header>
  <main id="editor-container" data-doc="${docId}">
    <textarea id="editor-input" rows="10" cols="60"></textarea>
    <div>
      <button id="save-btn" type="button" disabled>Save</button>
      <span id="draft-status">init</span>
      <span id="save-status">idle</span>
    </div>
  </main>
  <script>
    (async () => {
      const docId = ${JSON.stringify(docId)};
      const storageKey = 'id_offline_draft:' + docId;
      const input = document.getElementById('editor-input');
      const saveBtn = document.getElementById('save-btn');
      const draftStatus = document.getElementById('draft-status');
      const saveStatus = document.getElementById('save-status');
      const stuckBug = ${stuckDisabled ? 'true' : 'false'};

      let serverContent = '';
      try {
        const res = await fetch('/api/obsidian/notes/' + encodeURIComponent(docId));
        if (res.ok) {
          const data = await res.json();
          serverContent = data.content || '';
        }
      } catch (_e) {
        // Offline at load
      }

      const pendingDraft = localStorage.getItem(storageKey);
      if (pendingDraft !== null) {
        input.value = pendingDraft;
        draftStatus.textContent = 'draft-restored';
      } else {
        input.value = serverContent;
        draftStatus.textContent = 'clean';
      }

      // #17070 invariant: after collab/editor init & draft restore, #save-btn MUST become enabled!
      // When stuckBug is injected, clean initial load (pendingDraft === null) still enables #save-btn
      // so offline draft save succeeds, while reopening WITH a recovered offline draft (stuckBug && pendingDraft !== null)
      // leaves #save-btn stuck disabled=true (#17070).
      if (!stuckBug || pendingDraft === null) {
        saveBtn.disabled = false;
        saveBtn.removeAttribute('disabled');
      }

      saveBtn.addEventListener('click', async () => {
        saveBtn.disabled = true;
        saveStatus.textContent = 'saving';
        const text = input.value;
        try {
          const res = await fetch('/api/obsidian/notes/' + encodeURIComponent(docId), {
            method: 'POST',
            headers: { 'content-type': 'application/json' },
            body: JSON.stringify({ content: text }),
          });
          if (!res.ok) throw new Error('HTTP ' + res.status);
          localStorage.removeItem(storageKey);
          draftStatus.textContent = 'synced';
          saveStatus.textContent = 'saved';
        } catch (_err) {
          localStorage.setItem(storageKey, text);
          draftStatus.textContent = 'offline-draft-saved';
          saveStatus.textContent = 'offline';
        } finally {
          if (!stuckBug || pendingDraft === null) {
            saveBtn.disabled = false;
            saveBtn.removeAttribute('disabled');
          }
        }
      });
    })();
  </script>
</body>
</html>`;
}

export async function startAppsHttpServer(faults = {}) {
  const tokenSecret = crypto.randomBytes(32);
  const signToken = (payload) => crypto.createHmac('sha256', tokenSecret).update(canonicalJson(payload)).digest('hex');

  // Isolated per-server state
  const state = {
    boardGames: new Map(),
    irc: { channels: new Map([['#general', { members: new Set(), messages: [], store: [] }]]) },
    phpbb: {
      boards: new Map([['general', { id: 'general', name: 'General', parent: null, themes: ['default', 'classic-blue'] }]]),
      topics: new Map(),
      auditLog: [],
      seq: 0,
    },
    twitter: {
      posts: [],
      follows: new Map(),
      petnames: new Map(),
      profiles: new Map([['did:plc:alice', { did: 'did:plc:alice', display_name: 'SelfClaimedAlice' }]]),
      seq: 0,
    },
    instagram: {
      media: new Map(),
      albums: new Map(),
      streams: new Map(),
      comments: [],
    },
    stream: { items: [] },
    stickyDidit: {
      notes: new Map(), // noteId -> Map<revId, { revId, supersedes, body, author }>
      expectations: new Map(),
      records: new Map(), // id -> { id, expectation_id, author, raw_cbor_b64, pubkey, sig }
    },
    proxy: {
      adapters: new Map(),
      revokedTokens: new Set(['revoked-token-1']),
    },
    notion: {
      pages: new Map(),
      databases: new Map(),
      importedByExternalId: new Map(),
      items: [],
    },
    obsidian: {
      notes: new Map([['note-17070', { id: 'note-17070', owner: 'alice', object_policy: 'public', content: '---\ntitle: Initial 17070\n---\nInitial body', tags: ['daily'], links: [] }]]),
    },
    coreGraph: {
      objects: new Map(),
      collections: new Map(),
      embeds: new Map(),
      grants: new Map(),
      delegatedViewsEnabled: false,
    },
    interchange: {
      objects: new Map([
        ['p1', { id: 'p1', namespace: 'work', title: 'Café / 東京', body: 'Hello [[p2]]', tags: ['notes'], owner: 'alice', object_policy: 'public', revision: 'rev-1', attachment: { name: 'diagram.txt', data: 'Diagram content' } }],
        ['p2', { id: 'p2', namespace: 'personal', title: 'Café / 東京', body: 'Same title in second namespace', tags: ['notes'], owner: 'alice', object_policy: 'public', revision: 'rev-2' }],
        ['page-p4-secret', { id: 'page-p4-secret', namespace: 'vault', title: 'PRIVATE-P4-SECRET', body: 'CLASSIFIED-BODY-P4', tags: ['secret'], owner: 'bob', object_policy: 'private', revision: 'rev-p4', attachment: { name: 'p4-classified.pdf', data: 'PDF-SECRET' } }],
      ]),
      signedEvents: [
        { event_id: 'ev-1', object_id: 'p1', refs: ['p2'], actor: 'alice', payload: 'create p1' },
        { event_id: 'ev-2', object_id: 'p2', refs: ['page-p4-secret'], actor: 'bob', payload: 'link p4' },
      ],
    },
    talkPage: {
      versions: new Map(),
      posts: new Map(),
      changelog: [],
      chainHead: '0'.repeat(64),
    },
  };

  // Seed default core-graph fixtures for D2 A1-A10
  state.coreGraph.objects.set('pub-post', { id: 'pub-post', title: 'Public Post', body: 'Public body', owner: 'alice', area: 'area:public', object_policy: 'public', mode: 'public', scope: 'area:public' });
  state.coreGraph.objects.set('priv-doc', { id: 'priv-doc', title: 'SECRET-PROJECT-OMEGA', body: 'TOP-SECRET-TOKEN-99421', owner: 'bob', area: 'area:vault-7', object_policy: 'private', mode: 'private-vault', scope: 'area:vault-7', managers: ['bob'] });
  state.coreGraph.objects.set('priv-inner', { id: 'priv-inner', title: 'INNER-SECRET-DELTA', body: 'INNER-SECRET-VALUE-777', owner: 'carol', area: 'area:vault-9', object_policy: 'private', mode: 'private-inner', scope: 'area:vault-9', managers: ['carol'] });
  state.coreGraph.objects.set('priv-outer-with-inner', { id: 'priv-outer-with-inner', title: 'Outer Granted Doc', body: 'Outer granted content', owner: 'bob', area: 'area:vault-7', object_policy: 'private', mode: 'private-vault', scope: 'area:vault-7', managers: ['bob'], inner_embeds: [{ link_id: 'inner-link-1', target_id: 'priv-inner', kind: 'snapshot' }] });
  state.coreGraph.objects.set('pub-item', { id: 'pub-item', title: 'Public Item', body: 'Visible member', owner: 'alice', area: 'area:public', object_policy: 'public', mode: 'public', scope: 'area:public' });
  state.coreGraph.objects.set('priv-member-new', { id: 'priv-member-new', title: 'POST-GRANT-SECRET-MEMBER', body: 'ADDED-LATER-SECRET', owner: 'bob', area: 'area:vault-7', object_policy: 'private', mode: 'private-vault', scope: 'area:vault-7', managers: ['bob'] });
  state.coreGraph.collections.set('col-mixed', { id: 'col-mixed', owner: 'bob', area: 'area:vault-7', managers: ['bob'], members: ['pub-item', 'priv-doc'] });

  const srv = await startMockHttpServer(async (req, res) => {
    const u = new URL(req.url, 'http://127.0.0.1');
    const pathname = u.pathname;
    const method = req.method || 'GET';

    // Helper to read JSON body safely
    const readJson = async () => {
      const buf = await readBodyBuffer(req);
      if (!buf.length) return {};
      return JSON.parse(buf.toString('utf8'));
    };

    // -----------------------------------------------------------------------
    // 1. PLAYABLE BOARD POSTS & SUCCESSION SAVES (#13)
    // -----------------------------------------------------------------------
    if (pathname === '/api/boards/games/post' && method === 'POST') {
      const body = await readJson();
      const { post, signature, pubkey } = body;
      if (!verifyEd25519(post, signature, pubkey)) {
        return sendJson(res, 400, { ok: false, error: 'invalid_signature' });
      }
      const id = post.id || `gp-${state.boardGames.size + 1}`;
      state.boardGames.set(id, {
        id,
        post,
        acceptedBy: null,
        turns: [],
        savePoints: new Map(),
        handoffs: [],
        forks: [],
        hostOutcomes: [],
      });
      return sendJson(res, 200, { ok: true, id, post });
    }
    if (pathname === '/api/boards/games/accept' && method === 'POST') {
      const { game_post, challenger, signature, pubkey } = await readJson();
      const g = state.boardGames.get(game_post);
      if (!g) return sendJson(res, 404, { ok: false, error: 'not_found' });
      if (challenger === g.post.author) return sendJson(res, 403, { ok: false, error: 'cannot_accept_own_challenge' });
      if (!verifyEd25519({ game_post, challenger }, signature, pubkey)) {
        return sendJson(res, 400, { ok: false, error: 'invalid_signature' });
      }
      g.acceptedBy = challenger;
      return sendJson(res, 200, { ok: true, acceptedBy: challenger });
    }
    if (pathname === '/api/boards/games/turn' && method === 'POST') {
      const { turn, signature, pubkey } = await readJson();
      const g = state.boardGames.get(turn.game_post);
      if (!g) return sendJson(res, 404, { ok: false, error: 'not_found' });
      const parts = g.post.participants;
      const expectedSeat = parts[turn.turn_index % parts.length];
      if (!faults.acceptForgedBoardTurnSigner) {
        if (!expectedSeat || expectedSeat.author !== turn.author || expectedSeat.role !== turn.role) {
          return sendJson(res, 403, { ok: false, error: 'wrong_turn_signer' });
        }
        if (pubkey !== expectedSeat.pubkey || !verifyEd25519(turn, signature, expectedSeat.pubkey)) {
          return sendJson(res, 403, { ok: false, error: 'forged_turn_signature' });
        }
      }
      if (turn.turn_index > 0 && turn.prev_turn) {
        const exists = g.turns.some((t) => t.id === turn.prev_turn);
        if (!exists) return sendJson(res, 400, { ok: false, error: 'unknown_prev_turn' });
      }
      const turnId = turn.id || `turn-${g.turns.length + 1}`;
      const stored = { ...turn, id: turnId, signature };
      g.turns.push(stored);
      // Detect competing forks naming the same prev_turn
      const competing = g.turns.filter((t) => (t.prev_turn ?? null) === (turn.prev_turn ?? null) && t.turn_index === turn.turn_index);
      return sendJson(res, 200, { ok: true, turn: stored, competing_forks: competing.length, total_turns: g.turns.length });
    }
    if (pathname === '/api/boards/games/save-point' && method === 'POST') {
      const { save_point, signature, pubkey } = await readJson();
      const g = state.boardGames.get(save_point.game_post);
      if (!g) return sendJson(res, 404, { ok: false, error: 'not_found' });
      if (save_point.package?.hash !== g.post.package?.hash || save_point.package?.version !== g.post.package?.version) {
        return sendJson(res, 400, { ok: false, error: 'unverified_package_mismatch' });
      }
      if (!verifyEd25519(save_point, signature, pubkey)) {
        return sendJson(res, 400, { ok: false, error: 'invalid_signature' });
      }
      const id = save_point.id || `sp-${g.savePoints.size + 1}`;
      g.savePoints.set(id, { ...save_point, id });
      return sendJson(res, 200, { ok: true, id });
    }
    if (pathname === '/api/boards/games/handoff' && method === 'POST') {
      const { handoff, signature, pubkey } = await readJson();
      const g = state.boardGames.get(handoff.game_post);
      if (!g) return sendJson(res, 404, { ok: false, error: 'not_found' });
      const sp = g.savePoints.get(handoff.save_point);
      if (!sp) return sendJson(res, 404, { ok: false, error: 'save_point_not_found' });
      if (handoff.author !== sp.author) return sendJson(res, 403, { ok: false, error: 'only_save_point_author_may_handoff' });
      if (!g.post.participants.some((p) => p.author === handoff.recipient)) {
        return sendJson(res, 403, { ok: false, error: 'recipient_not_participant' });
      }
      if (!verifyEd25519(handoff, signature, pubkey)) return sendJson(res, 400, { ok: false, error: 'invalid_signature' });
      g.handoffs.push(handoff);
      return sendJson(res, 200, { ok: true, handoff });
    }
    if (pathname === '/api/boards/games/fork' && method === 'POST') {
      const { fork, signature, pubkey } = await readJson();
      const g = state.boardGames.get(fork.game_post);
      if (!g) return sendJson(res, 404, { ok: false, error: 'not_found' });
      if (!g.post.participants.some((p) => p.author === fork.author)) {
        return sendJson(res, 403, { ok: false, error: 'fork_author_not_seated' });
      }
      if (!Array.isArray(fork.participants) || fork.participants.length !== g.post.participants.length) {
        return sendJson(res, 400, { ok: false, error: 'seat_count_mismatch' });
      }
      if (!verifyEd25519(fork, signature, pubkey)) return sendJson(res, 400, { ok: false, error: 'invalid_signature' });
      g.forks.push(fork);
      return sendJson(res, 200, { ok: true, fork });
    }
    if (pathname === '/api/boards/games/host-outcome' && method === 'POST') {
      const { game_post, outcome, summary } = await readJson();
      const g = state.boardGames.get(game_post);
      if (!g) return sendJson(res, 404, { ok: false, error: 'not_found' });
      const rec = { game_post, outcome, summary, attested: false, badge: 'unattested' };
      g.hostOutcomes.push(rec);
      return sendJson(res, 200, { ok: true, record: rec });
    }
    if (pathname.startsWith('/api/boards/games/') && method === 'GET') {
      const id = pathname.slice('/api/boards/games/'.length);
      const g = state.boardGames.get(id);
      if (!g) return sendJson(res, 404, { ok: false, error: 'not_found' });
      return sendJson(res, 200, { ok: true, id, turns: g.turns, forks: g.forks, handoffs: g.handoffs, hostOutcomes: g.hostOutcomes });
    }

    // -----------------------------------------------------------------------
    // 2. IRC / ID CHAT APP (#14)
    // -----------------------------------------------------------------------
    if (pathname === '/api/irc/command' && method === 'POST') {
      const body = await readJson();
      const { channel = '#general', author = 'alice', cap_write = false, verb = null, text = '', link = null, history_count = null } = body;
      if (!state.irc.channels.has(channel)) {
        state.irc.channels.set(channel, { members: new Set(), messages: [], store: [] });
      }
      const ch = state.irc.channels.get(channel);
      if (text.startsWith('/join')) {
        ch.members.add(author);
        return sendJson(res, 200, { ok: true, channel, roster: [...ch.members] });
      }
      if (text.startsWith('/hist') || history_count !== null) {
        const cnt = history_count !== null ? history_count : 16;
        if (!Number.isInteger(cnt) || cnt < 1 || cnt > 64) {
          return sendJson(res, 400, { ok: false, error: 'bad_args', detail: 'history count must be 1..64' });
        }
        return sendJson(res, 200, { ok: true, count: cnt, messages: ch.messages.slice(-cnt) });
      }
      // Write operations require room write cap!
      if (!faults.ircSkipCapCheck && !cap_write) {
        return sendJson(res, 403, { ok: false, error: 'cap_denied' });
      }
      // D3 §8 chat manifest: cannot create supersede!
      if (link?.verb === 'supersede' || verb === 'supersede') {
        return sendJson(res, 403, { ok: false, error: 'verb_not_allowed_in_chat' });
      }
      const objId = body.object_id || `chat-${ch.store.length + 1}`;
      const stored = {
        object_id: objId,
        root: link?.context?.root ?? objId,
        causal_depth: link?.context ? (link.context.previous?.length ?? 1) : 0,
        created_claim: body.created_claim ?? ch.store.length + 1,
        author,
        text,
        link: link ?? null,
        attachment_render: link?.verb === 'attach' && link?.fetched === false
          ? { status: 'placeholder', ref: link.target }
          : null,
      };
      ch.store.push(stored);
      const KNOWN_VERBS = new Set([null, undefined, 'reply', 'mention', 'quote', 'attach', 'nest']);
      if (!stored.link || KNOWN_VERBS.has(stored.link.verb)) {
        ch.messages.push(stored);
        ch.messages.sort((a, b) =>
          a.root.localeCompare(b.root)
          || (a.causal_depth - b.causal_depth)
          || (a.created_claim - b.created_claim)
          || a.object_id.localeCompare(b.object_id));
      }
      return sendJson(res, 200, { ok: true, stored, view_count: ch.messages.length, store_count: ch.store.length });
    }
    if (pathname === '/api/irc/view' && method === 'GET') {
      const channel = u.searchParams.get('channel') || '#general';
      const ch = state.irc.channels.get(channel) || { members: new Set(), messages: [], store: [] };
      return sendJson(res, 200, { ok: true, channel, roster: [...ch.members], messages: ch.messages, store_count: ch.store.length });
    }

    // -----------------------------------------------------------------------
    // 3. phpBB FORUMS (#15)
    // -----------------------------------------------------------------------
    if (pathname === '/phpbb/board/general' && method === 'GET') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'x-content-type-options': 'nosniff' });
      return res.end(`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>General Forum</title></head>
<body>
  <header><h1>ID Forums - General</h1></header>
  <nav><a href="/phpbb/board/general">General</a></nav>
  <main>
    <article><h2>Topics</h2><ul><li>Welcome Thread</li></ul></article>
    <form method="post" action="/api/phpbb/topic"><input name="title"><button type="submit">Post Topic</button></form>
  </main>
</body></html>`);
    }
    if (pathname === '/api/phpbb/board' && method === 'POST') {
      const { id, name, parent = null } = await readJson();
      state.phpbb.boards.set(id, { id, name, parent, themes: ['default'] });
      return sendJson(res, 200, { ok: true, board: state.phpbb.boards.get(id) });
    }
    if (pathname === '/api/phpbb/theme' && method === 'POST') {
      const { name, tokens = {}, layout = 'classic', assets = [] } = await readJson();
      const raw = JSON.stringify({ tokens, layout, assets });
      if (/<script|javascript:|onerror=|onload=|expression\(|@import/i.test(raw)) {
        return sendJson(res, 400, { ok: false, error: 'executable_theme_rejected' });
      }
      return sendJson(res, 200, { ok: true, theme: { name, tokens, layout, assets, executable: false } });
    }
    if (pathname === '/api/phpbb/theme' && method === 'GET') {
      const name = u.searchParams.get('name') || 'default';
      const known = new Set(['default', 'classic-blue']);
      const active = known.has(name) ? name : 'default';
      return sendJson(res, 200, { ok: true, requested: name, active, degraded: !known.has(name) });
    }
    if (pathname === '/api/phpbb/topic' && method === 'POST') {
      const body = await readJson();
      const id = body.object_id || `topic-${++state.phpbb.seq}`;
      const topic = {
        object_id: id,
        board: body.board || 'general',
        author: body.author,
        created_claim: body.created_claim ?? Date.now(),
        content_ref: sha256Hex(body.body || ''),
        schema_version: 1,
        profile: 'topic',
        title: body.title,
        body: body.body,
        posts: [],
        pinned: false,
        locked: false,
        version: 1,
      };
      state.phpbb.topics.set(id, topic);
      return sendJson(res, 200, { ok: true, topic });
    }
    if (pathname === '/api/phpbb/post' && method === 'POST') {
      const body = await readJson();
      const t = state.phpbb.topics.get(body.topic_id);
      if (!t) return sendJson(res, 404, { ok: false, error: 'topic_not_found' });
      const postNumber = t.posts.length + 1;
      const post = {
        object_id: body.object_id || `post-${t.object_id}-${postNumber}`,
        post_number: postNumber,
        author: body.author,
        created_claim: body.created_claim ?? Date.now(),
        parent_ref: body.parent_ref ?? null,
        succeeds_ref: body.succeeds_ref ?? null,
        quote_digest: body.quote_digest ?? null,
        content_ref: sha256Hex(body.body || ''),
        schema_version: 1,
        profile: 'comment',
        body: body.body,
        tombstoned: false,
      };
      t.posts.push(post);
      t.version++;
      return sendJson(res, 200, { ok: true, post });
    }
    if (pathname === '/api/phpbb/moderate' && method === 'POST') {
      const { topic_id, post_id, action, moderator, role, signature, pubkey } = await readJson();
      const t = state.phpbb.topics.get(topic_id);
      if (!t) return sendJson(res, 404, { ok: false, error: 'topic_not_found' });
      if (role !== 'moderator') return sendJson(res, 403, { ok: false, error: 'moderator_role_required' });
      if (!verifyEd25519({ topic_id, post_id, action, moderator }, signature, pubkey)) {
        return sendJson(res, 403, { ok: false, error: 'invalid_moderator_signature' });
      }
      if (action === 'hide') {
        const p = t.posts.find((x) => x.object_id === post_id);
        if (p) p.tombstoned = true;
      } else if (action === 'pin') {
        t.pinned = true;
      } else if (action === 'lock') {
        t.locked = true;
      }
      t.version++;
      const entry = { seq: state.phpbb.auditLog.length + 1, topic_id, post_id, action, moderator };
      state.phpbb.auditLog.push(entry);
      return sendJson(res, 200, { ok: true, audit: entry });
    }
    if (pathname === '/api/phpbb/view' && method === 'GET') {
      const topicId = u.searchParams.get('topic_id');
      const t = state.phpbb.topics.get(topicId);
      if (!t) return sendJson(res, 404, { ok: false, error: 'topic_not_found' });
      const visible = [];
      let renum = 0;
      const byId = new Map(t.posts.map((p) => [p.object_id, p]));
      for (const p of t.posts) {
        if (p.tombstoned) continue;
        renum++;
        // Compute bounded display depth (<= 32) with cycle detection
        let depth = 0;
        let cycleBackRef = false;
        const visited = new Set([p.object_id]);
        let cur = p.parent_ref;
        while (cur) {
          if (visited.has(cur)) {
            cycleBackRef = true;
            break;
          }
          visited.add(cur);
          depth++;
          if (depth >= 32) break;
          const parentObj = byId.get(cur);
          cur = parentObj ? parentObj.parent_ref : null;
        }
        visible.push({
          ...p,
          post_number: faults.phpbbRenumberOnTombstone ? renum : p.post_number,
          display_depth: Math.min(32, depth),
          cycle_back_ref: cycleBackRef,
        });
      }
      const tokPayload = { view_id: `phpbb:${topicId}`, frontier: t.version, issued_at: 1000, server: 'local' };
      const freshness_token = { ...tokPayload, signature: signToken(tokPayload) };
      return sendJson(res, 200, { ok: true, topic: { ...t, posts: undefined }, posts: visible, freshness_token, audit_log: state.phpbb.auditLog });
    }
    if (pathname === '/api/phpbb/poll' && method === 'POST') {
      const { token } = await readJson();
      const { signature, ...payload } = token || {};
      const allTopics = [...state.phpbb.topics.values()].map((top) => ({
        object_id: top.object_id,
        board: top.board,
        title: top.title,
        version: top.version,
        post_count: top.posts.length,
      }));
      if (!signature || signToken(payload) !== signature) {
        return sendJson(res, 200, { ok: true, status: 'resync', topics: allTopics });
      }
      const topicId = String(payload.view_id || '').replace(/^phpbb:/, '');
      const t = state.phpbb.topics.get(topicId);
      if (!t || typeof payload.frontier !== 'number' || payload.frontier < 0 || payload.frontier > t.version) {
        return sendJson(res, 200, { ok: true, status: 'resync', topics: allTopics });
      }
      if (payload.frontier === t.version) return sendJson(res, 200, { ok: true, status: 'nothing-new', frontier: t.version });
      return sendJson(res, 200, { ok: true, status: 'delta', frontier: t.version, count: t.posts.length });
    }

    // -----------------------------------------------------------------------
    // 4. TWITTER / MICROBLOG & ATPROTO VERIFY (#16)
    // -----------------------------------------------------------------------
    if (pathname === '/api/twitter/post' && method === 'POST') {
      const body = await readJson();
      const text = String(body.body || '');
      if ([...text].length > 280) {
        return sendJson(res, 400, { ok: false, error: 'post_exceeds_280_chars' });
      }
      const seq = ++state.twitter.seq;
      const post = {
        id: body.id || `tw-${seq}`,
        source_append_seq: body.source_append_seq ?? seq,
        source_id: body.source_id ?? body.author ?? 'alice',
        author: body.author || 'alice',
        body: text,
        quote: body.quote ?? null,
        reply_to: body.reply_to ?? null,
        repost_of: body.repost_of ?? null,
        likes: 0,
        hashtags: (text.match(/#[\p{L}\p{N}_-]+/gu) || []).map((h) => h.toLowerCase()),
      };
      state.twitter.posts.push(post);
      return sendJson(res, 200, { ok: true, post });
    }
    if (pathname === '/api/twitter/petname' && method === 'POST') {
      const { viewer, target_did, petname } = await readJson();
      state.twitter.petnames.set(`${viewer}:${target_did}`, petname);
      return sendJson(res, 200, { ok: true });
    }
    if (pathname === '/api/twitter/profile' && method === 'POST') {
      const body = await readJson();
      const did = String(body.did ?? '').trim();
      const displayName = String(body.display_name ?? body.self_claimed_name ?? '').trim();
      if (!did || !displayName) return sendJson(res, 400, { ok: false, error: 'invalid_profile' });
      state.twitter.profiles.set(did, { did, display_name: displayName });
      return sendJson(res, 200, { ok: true, did, display_name: displayName, self_claimed_name: displayName });
    }
    if (pathname === '/api/twitter/profile' && method === 'GET') {
      const viewer = u.searchParams.get('viewer') || 'bob';
      const did = u.searchParams.get('did') || 'did:plc:alice';
      const prof = state.twitter.profiles.get(did) || { did, display_name: did };
      const pet = state.twitter.petnames.get(`${viewer}:${did}`);
      return sendJson(res, 200, { ok: true, did, self_claimed_name: prof.display_name, rendered_name: pet ?? prof.display_name, is_petname: Boolean(pet) });
    }
    if (pathname === '/api/twitter/timeline' && method === 'GET') {
      const tag = u.searchParams.get('hashtag')?.toLowerCase();
      let items = [...state.twitter.posts].sort((a, b) =>
        (a.source_append_seq - b.source_append_seq) || a.source_id.localeCompare(b.source_id));
      if (tag) items = items.filter((p) => p.hashtags.includes(tag.startsWith('#') ? tag : `#${tag}`));
      const tokPayload = { view_id: 'twitter:timeline', frontier: state.twitter.seq, issued_at: 1000, server: 'local' };
      return sendJson(res, 200, { ok: true, items, freshness_token: { ...tokPayload, signature: signToken(tokPayload) } });
    }
    if (pathname === '/api/twitter/poll' && method === 'POST') {
      const { token } = await readJson();
      const { signature, ...payload } = token || {};
      if (!signature || signToken(payload) !== signature) {
        // #9128 §6.5: forged/foreign freshness token falls back cleanly to full view fetch (HTTP 200, never error!)
        return sendJson(res, 200, { ok: true, mode: 'full-fallback', items: state.twitter.posts });
      }
      return sendJson(res, 200, {
        ok: true,
        mode: payload.frontier === state.twitter.seq ? 'nothing-new' : 'delta',
        items: state.twitter.posts.slice(payload.frontier),
      });
    }
    if (pathname === '/api/twitter/atproto/verify' && method === 'POST') {
      const { did, pubkey, audit_log = [], commit, commit_sig, car_blocks = [], mst_valid = true, prev_rev = 0 } = await readJson();
      if (!faults.twitterSkipAtprotoCarVerify) {
        if (!did || (!did.startsWith('did:plc:') && !did.startsWith('did:web:'))) {
          return sendJson(res, 400, { ok: false, verified: false, error: 'invalid_did' });
        }
        if (did.startsWith('did:plc:') && (!Array.isArray(audit_log) || audit_log.length === 0)) {
          return sendJson(res, 400, { ok: false, verified: false, error: 'missing_plc_audit_log' });
        }
        // Verify every CAR block digest
        for (const blk of car_blocks) {
          const actual = sha256Hex(Buffer.from(blk.bytes_b64 || '', 'base64'));
          if (actual !== blk.cid_sha256) {
            return sendJson(res, 400, { ok: false, verified: false, error: 'car_block_hash_mismatch', records: [] });
          }
        }
        // Verify commit Ed25519 signature against DID repo key
        if (!verifyEd25519(commit, commit_sig, pubkey)) {
          return sendJson(res, 400, { ok: false, verified: false, error: 'invalid_commit_signature', records: [] });
        }
        if (typeof commit.rev !== 'number' || commit.rev <= prev_rev) {
          return sendJson(res, 400, { ok: false, verified: false, error: 'non_monotonic_rev', records: [] });
        }
        if (!mst_valid) {
          return sendJson(res, 400, { ok: false, verified: false, error: 'invalid_mst_walk', records: [] });
        }
      }
      const records = car_blocks.map((b) => JSON.parse(Buffer.from(b.bytes_b64 || '', 'base64').toString('utf8')));
      return sendJson(res, 200, { ok: true, verified: true, did, rev: commit?.rev, records });
    }

    // -----------------------------------------------------------------------
    // 5. INSTAGRAM / PHOTO & MEDIA FEED (#17)
    // -----------------------------------------------------------------------
    if (pathname === '/api/instagram/media' && method === 'POST') {
      const MAX_MEDIA_BYTES = 268435456; // 256 MiB
      const body = await readJson();
      const declaredSize = body.declared_size;
      if (typeof declaredSize === 'number' && declaredSize > MAX_MEDIA_BYTES) {
        return sendJson(res, 400, { ok: false, error: 'bad_args', reason: 'oversize', max_bytes: MAX_MEDIA_BYTES });
      }
      const rawBuf = Buffer.from(body.bytes_b64 || '', 'base64');
      if (rawBuf.length > MAX_MEDIA_BYTES) {
        return sendJson(res, 400, { ok: false, error: 'bad_args', reason: 'oversize' });
      }
      const detected = detectMagicMime(rawBuf);
      if (!faults.instagramSkipMagicMimeCheck) {
        if (!detected || detected !== body.media_type) {
          return sendJson(res, 400, { ok: false, error: 'mime_magic_mismatch', declared: body.media_type, detected });
        }
      }
      const digest = sha256Hex(rawBuf);
      if (body.expected_hash && body.expected_hash !== digest) {
        return sendJson(res, 400, { ok: false, error: 'MediaError::Hash', expected: body.expected_hash, actual: digest });
      }
      const id = body.id || `media-${state.instagram.media.size + 1}`;
      const mediaRef = {
        id,
        sort: 'image',
        media_type: body.media_type,
        content: digest,
        size: rawBuf.length,
        width: body.width ?? 1,
        height: body.height ?? 1,
        created_at: Date.now(),
        caption: body.caption ?? '',
        album: body.album ?? null,
        owner: body.owner ?? 'alice',
        private_cap: Boolean(body.private_cap),
        filename: body.filename ?? `${id}.bin`,
      };
      state.instagram.media.set(id, { ref: mediaRef, bytes: rawBuf });
      return sendJson(res, 200, { ok: true, media_ref: mediaRef });
    }
    if (pathname === '/api/instagram/stream-frame' && method === 'POST') {
      const MAX_FRAME = 65536;
      const { stream_id = 's1', frame_size, ceiling = 131072 } = await readJson();
      if (frame_size > MAX_FRAME) {
        return sendJson(res, 400, { ok: false, error: 'oversize', reason: 'frame_exceeds_64kib' });
      }
      const cur = state.instagram.streams.get(stream_id) || 0;
      if (cur + frame_size > ceiling) {
        return sendJson(res, 400, { ok: false, error: 'oversize', reason: 'aggregate_ceiling_exceeded' });
      }
      state.instagram.streams.set(stream_id, cur + frame_size);
      return sendJson(res, 200, { ok: true, assembled: cur + frame_size });
    }
    if (pathname === '/api/instagram/attach' && method === 'POST') {
      const { media_id, actor_has_read_cap } = await readJson();
      const item = state.instagram.media.get(media_id);
      if (!item) return sendJson(res, 404, { ok: false, error: 'not_found' });
      if (item.ref.private_cap && !actor_has_read_cap) {
        return sendJson(res, 403, { ok: false, error: 'cap_denied' });
      }
      return sendJson(res, 200, { ok: true, attached: media_id });
    }
    if (pathname.startsWith('/api/instagram/media/') && method === 'GET') {
      const id = pathname.slice('/api/instagram/media/'.length);
      const item = state.instagram.media.get(id);
      if (!item) return sendJson(res, 404, { ok: false, error: 'not_found' });
      const hasCap = u.searchParams.get('read_cap') === '1';
      if (item.ref.private_cap && !hasCap) {
        // D3 §5 anti-exfiltration: zero metadata / filename leak!
        return sendJson(res, 200, { ok: true, status: 'hidden' });
      }
      res.writeHead(200, {
        'content-type': item.ref.media_type,
        'x-content-type-options': 'nosniff',
        'x-content-hash': item.ref.content,
      });
      return res.end(item.bytes);
    }

    // -----------------------------------------------------------------------
    // 6. GENERIC APP RESULT / ACTIVITY EVENT STREAM (#18)
    // -----------------------------------------------------------------------
    if (pathname === '/api/stream' && method === 'POST') {
      const body = await readJson();
      if (body.kind === 'app_result') {
        const ar = body.app_result || {};
        if (!['score', 'completion', 'match'].includes(ar.result_kind)) {
          return sendJson(res, 400, { ok: false, error: 'invalid_result_kind' });
        }
        let attested = false;
        let badge = 'unattested';
        if (Array.isArray(ar.witnesses) && ar.witnesses.length > 0) {
          for (const w of ar.witnesses) {
            const payload = { app_id: ar.app_id, result_kind: ar.result_kind, outcome: ar.outcome, score: ar.score ?? null };
            if (!verifyEd25519(payload, w.signature, w.pubkey)) {
              return sendJson(res, 400, { ok: false, error: 'invalid_witness_signature' });
            }
          }
          attested = true;
          badge = 'verified';
        } else if (faults.appResultMislabelUnattested) {
          attested = true;
          badge = 'verified';
        }
        const item = {
          id: body.id || `stream-${state.stream.items.length + 1}`,
          kind: 'app_result',
          author: body.author,
          body: body.body || ar.summary || '',
          app_result: { ...ar, attested, badge },
          replies: [],
          ts: Date.now(),
        };
        state.stream.items.push(item);
        return sendJson(res, 200, { ok: true, item });
      }
      if (body.kind === 'reply' && body.parent_id) {
        const parent = state.stream.items.find((x) => x.id === body.parent_id);
        if (!parent) return sendJson(res, 404, { ok: false, error: 'parent_not_found' });
        const rep = { id: `rep-${parent.replies.length + 1}`, author: body.author, body: body.body, verb: 'reply' };
        parent.replies.push(rep);
        return sendJson(res, 200, { ok: true, reply: rep, parent_id: parent.id });
      }
      return sendJson(res, 400, { ok: false, error: 'unsupported_stream_kind' });
    }
    if (pathname === '/api/stream' && method === 'GET') {
      return sendJson(res, 200, { ok: true, items: state.stream.items });
    }

    // -----------------------------------------------------------------------
    // 7. STICKY NOTES + DID-IT TRACKER (#19)
    // -----------------------------------------------------------------------
    if (pathname === '/api/sticky-didit/note' && method === 'POST') {
      const { note_id, rev_id, supersedes = null, body, author } = await readJson();
      if (!state.stickyDidit.notes.has(note_id)) state.stickyDidit.notes.set(note_id, new Map());
      const revs = state.stickyDidit.notes.get(note_id);
      revs.set(rev_id, { rev_id, supersedes, body, author });
      // Compute concurrent heads (all revisions not superseded by any other revision)
      const superseded = new Set();
      for (const r of revs.values()) {
        if (r.supersedes) superseded.add(r.supersedes);
      }
      const heads = [...revs.values()].filter((r) => !superseded.has(r.rev_id));
      return sendJson(res, 200, { ok: true, note_id, heads });
    }
    if (pathname === '/api/sticky-didit/expectation' && method === 'POST') {
      const { id, target_count } = await readJson();
      state.stickyDidit.expectations.set(id, { id, target_count });
      return sendJson(res, 200, { ok: true, id, target_count });
    }
    if (pathname === '/api/sticky-didit/record' && method === 'POST') {
      const { id, expectation_id, author, raw_cbor_b64, pubkey, signature } = await readJson();
      if (!verifyEd25519({ id, expectation_id, author, raw_cbor_b64 }, signature, pubkey)) {
        return sendJson(res, 400, { ok: false, error: 'invalid_didit_signature' });
      }
      state.stickyDidit.records.set(id, { id, expectation_id, author, raw_cbor_b64, pubkey, signature });
      return sendJson(res, 200, { ok: true, id });
    }
    if (pathname === '/api/sticky-didit/evaluate' && method === 'POST') {
      const { expectation_id, trusted_writers = [] } = await readJson();
      const exp = state.stickyDidit.expectations.get(expectation_id);
      if (!exp) return sendJson(res, 404, { ok: false, error: 'expectation_not_found' });
      const trustSet = new Set(trusted_writers);
      const allRecs = [...state.stickyDidit.records.values()].filter((r) => r.expectation_id === expectation_id);
      const rows = allRecs.map((r) => ({ id: r.id, author: r.author, counted: trustSet.has(r.author) }));
      const counts_for_me = rows.filter((r) => r.counted).length;
      return sendJson(res, 200, {
        ok: true,
        expectation_id,
        listed: rows.length,
        counts_for_me,
        verdict: counts_for_me >= exp.target_count ? 'satisfied' : 'due',
        rows,
      });
    }
    if (pathname.startsWith('/api/sticky-didit/records/') && pathname.endsWith('/raw') && method === 'GET') {
      const id = pathname.slice('/api/sticky-didit/records/'.length, -'/raw'.length);
      const rec = state.stickyDidit.records.get(id);
      if (!rec) return sendJson(res, 404, { ok: false, error: 'not_found' });
      res.writeHead(200, { 'content-type': 'application/cbor', 'x-content-type-options': 'nosniff' });
      return res.end(Buffer.from(rec.raw_cbor_b64, 'base64'));
    }

    // -----------------------------------------------------------------------
    // 8. EXTERNAL CHAT PROXY ADAPTER (#21)
    // -----------------------------------------------------------------------
    if (pathname === '/api/proxy/adapters' && method === 'POST') {
      const m = await readJson();
      if (m.shape === 'transport' && (m.custody || m.translation_boundary || m.platform_trust || m.authority_ceiling)) {
        return sendJson(res, 400, { ok: false, error: 'transport_cannot_claim_proxy_custody' });
      }
      if (m.shape === 'proxy') {
        if (m.identity_binding !== 'mapped') {
          return sendJson(res, 400, { ok: false, error: 'proxy_must_use_mapped_identity_binding' });
        }
        if (!m.custody || !m.translation_boundary || !m.platform_trust || !m.authority_ceiling) {
          return sendJson(res, 400, { ok: false, error: 'missing_mandatory_proxy_fields' });
        }
      }
      const sendGateEnabled = faults.proxyWriteEnabledDefault ? true : Boolean(m.explicit_send_gate_grant);
      const stored = {
        ...m,
        levels: {
          receive: m.levels?.receive ?? 'read',
          send: sendGateEnabled ? (m.levels?.send ?? 'write-capable') : 'none',
        },
        send_gate_enabled: sendGateEnabled,
      };
      state.proxy.adapters.set(m.name, stored);
      return sendJson(res, 200, { ok: true, adapter: stored });
    }
    if (pathname === '/api/proxy/revoke' && method === 'POST') {
      const body = await readJson();
      const tok = String(body.token ?? body.revocation_token ?? body.cap_token ?? '').trim();
      if (!tok) return sendJson(res, 400, { ok: false, error: 'invalid_token' });
      state.proxy.revokedTokens.add(tok);
      return sendJson(res, 200, { ok: true, revoked: tok });
    }
    if (pathname === '/api/proxy/inbound' && method === 'POST') {
      const { adapter_name, envelope } = await readJson();
      const ad = state.proxy.adapters.get(adapter_name);
      if (!ad) return sendJson(res, 404, { ok: false, error: 'adapter_not_found' });
      if (envelope.revocation_token && state.proxy.revokedTokens.has(envelope.revocation_token)) {
        return sendJson(res, 403, { ok: false, error: 'revoked_at_receipt' });
      }
      if (envelope.claimed_identity_binding === 'cryptographic' || envelope.downgrade_attempt) {
        return sendJson(res, 403, { ok: false, error: 'downgrade_or_identity_spoof_rejected' });
      }
      return sendJson(res, 200, {
        ok: true,
        identity_binding: 'mapped',
        cryptographic_proof: false,
        route: { send_adapter: adapter_name, recv_adapter: 'id-local' },
        reply_route: envelope.reply_route ?? `${adapter_name}:${envelope.channel}`,
        translation_losses: envelope.translation_losses ?? ['threads_flattened'],
      });
    }
    if (pathname === '/api/proxy/outbound' && method === 'POST') {
      const { adapter_name, scope, body } = await readJson();
      const ad = state.proxy.adapters.get(adapter_name);
      if (!ad) return sendJson(res, 404, { ok: false, error: 'adapter_not_found' });
      if (!ad.send_gate_enabled || ad.levels.send === 'none') {
        return sendJson(res, 403, { ok: false, error: 'write_disabled_by_default' });
      }
      const allowedScopes = ad.authority_ceiling?.allowed_scopes ?? [];
      if (scope && !allowedScopes.includes(scope)) {
        return sendJson(res, 403, { ok: false, error: 'authority_ceiling_exceeded' });
      }
      return sendJson(res, 200, { ok: true, sent: true, body });
    }

    // -----------------------------------------------------------------------
    // 9. NOTION WORKSPACE & IMPORTER (#22)
    // -----------------------------------------------------------------------
    if (pathname === '/api/notion/page' && method === 'POST') {
      const p = await readJson();
      state.notion.pages.set(p.id, p);
      return sendJson(res, 200, { ok: true, page: p });
    }
    if (pathname === '/api/notion/page' && method === 'GET') {
      const id = u.searchParams.get('id');
      const actor = u.searchParams.get('actor') || 'anon';
      const serverCfg = u.searchParams.get('server_config') || 'deny';
      const page = state.notion.pages.get(id);
      const auth = resolveReadAuthority(page, actor, serverCfg);
      if (!auth.allowed) {
        // Uniform error for denied AND missing pages (zero existence leak!)
        return sendJson(res, 403, { ok: false, error: 'access_denied' });
      }
      return sendJson(res, 200, { ok: true, level: auth.level, page });
    }
    if (pathname === '/api/notion/db' && method === 'POST') {
      const { id, schema, rows = [] } = await readJson();
      state.notion.databases.set(id, { id, schema, rows });
      return sendJson(res, 200, { ok: true, id, count: rows.length });
    }
    if (pathname === '/api/notion/db/query' && method === 'POST') {
      const { id, filter_status = null, sort_by = null } = await readJson();
      const db = state.notion.databases.get(id);
      if (!db) return sendJson(res, 404, { ok: false, error: 'not_found' });
      let rows = [...db.rows];
      if (filter_status) rows = rows.filter((r) => r.status === filter_status);
      if (sort_by) rows.sort((a, b) => String(a[sort_by]).localeCompare(String(b[sort_by])));
      const rollup_total = rows.reduce((acc, r) => acc + (Number(r.points) || 0), 0);
      return sendJson(res, 200, { ok: true, rows, rollup_total });
    }
    if (pathname === '/api/notion/import' && method === 'POST') {
      const { notion_version, bearer_token, cursors = [], pages = [] } = await readJson();
      if (notion_version !== '2025-09-03') {
        return sendJson(res, 400, { ok: false, error: 'unsupported_notion_api_version', expected: '2025-09-03' });
      }
      const seenCursors = new Set();
      for (const c of cursors) {
        if (seenCursors.has(c)) {
          return sendJson(res, 400, { ok: false, error: 'pagination_cycle_detected' });
        }
        seenCursors.add(c);
      }
      let created = 0;
      let updated = 0;
      for (const p of pages) {
        const hash = sha256Hex(canonicalJson(p));
        const existing = state.notion.importedByExternalId.get(p.external_id);
        if (!existing || faults.notionDuplicateOnReimport) {
          created++;
          state.notion.importedByExternalId.set(p.external_id, { hash, page: p });
          state.notion.items.push({ id: `imp-${state.notion.items.length + 1}`, external_id: p.external_id, title: p.title, hash });
        } else if (existing.hash !== hash) {
          updated++;
          state.notion.importedByExternalId.set(p.external_id, { hash, page: p });
        }
      }
      // Bearer token NEVER serialized into manifest or records!
      void bearer_token;
      return sendJson(res, 200, {
        ok: true,
        created,
        updated,
        total_items: state.notion.items.length,
        manifest: {
          notion_version,
          auth_redacted: true,
          fidelity: [
            { feature: 'heading', class: 'exact' },
            { feature: 'callout', class: 'degrades' },
            { feature: 'synced_block', class: 'user-choice' },
            { feature: 'ai_autofill', class: 'unsupported' },
          ],
        },
      });
    }

    // -----------------------------------------------------------------------
    // 10. OBSIDIAN VAULT & #17070 OFFLINE-DRAFT EDITOR (#23, Edge Case #11)
    // -----------------------------------------------------------------------
    if (pathname === '/obsidian/editor' && method === 'GET') {
      const docId = u.searchParams.get('doc') || 'note-17070';
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'x-content-type-options': 'nosniff' });
      return res.end(buildObsidianEditorHtml({ docId, stuckDisabled: Boolean(faults.obsidian17070StuckDisabled) }));
    }
    if (pathname.startsWith('/api/obsidian/notes/') && method === 'GET') {
      const docId = decodeURIComponent(pathname.slice('/api/obsidian/notes/'.length));
      const actor = u.searchParams.get('actor') || 'alice';
      const note = state.obsidian.notes.get(docId);
      if (!note) return sendJson(res, 404, { ok: false, error: 'not_found' });
      const auth = resolveReadAuthority(note, actor, 'deny');
      if (!auth.allowed) return sendJson(res, 403, { ok: false, error: 'access_denied' });
      return sendJson(res, 200, { ok: true, id: docId, content: note.content, ast: parseObsidianMarkdown(note.content) });
    }
    if (pathname.startsWith('/api/obsidian/notes/') && method === 'POST') {
      const docId = decodeURIComponent(pathname.slice('/api/obsidian/notes/'.length));
      const body = await readJson();
      if (body.ast) {
        try {
          const serialized = serializeObsidianDoc(body.ast, { stripFrontmatter: Boolean(faults.obsidianStripFrontmatter) });
          return sendJson(res, 200, { ok: true, content: serialized });
        } catch (err) {
          return sendJson(res, 400, { ok: false, error: err.code || err.message });
        }
      }
      const rawMd = String(body.content || '');
      const ast = parseObsidianMarkdown(rawMd);
      const savedMd = serializeObsidianDoc(ast, { stripFrontmatter: Boolean(faults.obsidianStripFrontmatter) });
      const links = [...savedMd.matchAll(/\[\[([^\]]+)\]\]/g)].map((m) => m[1]);
      const tags = [...savedMd.matchAll(/(?:^|\s)#([\p{L}\p{N}_/-]+)/gu)].map((m) => m[1]);
      state.obsidian.notes.set(docId, {
        id: docId,
        owner: body.owner ?? 'alice',
        object_policy: body.object_policy ?? 'public',
        content: savedMd,
        links,
        tags,
      });
      return sendJson(res, 200, { ok: true, id: docId, content: savedMd, ast, links, tags });
    }
    if (pathname === '/api/obsidian/backlinks' && method === 'GET') {
      const target = u.searchParams.get('target') || '';
      const actor = u.searchParams.get('actor') || 'alice';
      const backlinks = [];
      for (const note of state.obsidian.notes.values()) {
        if (!resolveReadAuthority(note, actor, 'deny').allowed) continue;
        if (note.links.includes(target)) backlinks.push(note.id);
      }
      return sendJson(res, 200, { ok: true, target, backlinks });
    }

    // -----------------------------------------------------------------------
    // 11. CORE GRAPH & D2 PRIVATE TRANSCLUSION A1-A10 (#25, Edge Case #6)
    // -----------------------------------------------------------------------
    if (pathname === '/api/core-graph/object' && method === 'POST') {
      const obj = await readJson();
      state.coreGraph.objects.set(obj.id, obj);
      return sendJson(res, 200, { ok: true, id: obj.id, uri: `id://${obj.id}` });
    }
    if (pathname === '/api/core-graph/collection' && method === 'POST') {
      const { id, members = [], owner = 'alice', area = 'area:public', managers = [owner], actor = 'outsider' } = await readJson();
      const existing = state.coreGraph.collections.get(id);
      if (existing && existing.owner !== actor && !existing.managers.includes(actor)) {
        return sendJson(res, 403, { ok: false, error: 'write_forbidden' });
      }
      state.coreGraph.collections.set(id, { id, members: [...members], owner, area, managers });
      return sendJson(res, 200, { ok: true, id, members });
    }
    if (pathname === '/api/core-graph/collection/add' && method === 'POST') {
      const { id, member_id, actor = 'outsider' } = await readJson();
      const col = state.coreGraph.collections.get(id);
      if (!col) return sendJson(res, 404, { ok: false, error: 'not_found' });
      if (col.owner !== actor && !col.managers.includes(actor)) {
        return sendJson(res, 403, { ok: false, error: 'write_forbidden' });
      }
      if (!col.members.includes(member_id)) col.members.push(member_id);
      return sendJson(res, 200, { ok: true, id, members: col.members });
    }
    if (pathname === '/api/core-graph/direct' && method === 'GET') {
      const targetId = u.searchParams.get('id');
      const viewer = u.searchParams.get('viewer') || 'outsider';
      // A7: View grants NEVER permit direct reads outside the embed slot!
      const obj = state.coreGraph.objects.get(targetId);
      if (!obj || !resolveReadAuthority(obj, viewer, 'deny').allowed) {
        return sendJson(res, 403, { ok: false, status: 'unavailable' });
      }
      return sendJson(res, 200, { ok: true, status: 'shown', object: obj });
    }
    if (pathname === '/api/core-graph/transclude' && method === 'POST') {
      const {
        viewer = 'outsider',
        source_id = 'pub-post',
        delegated_views_enabled = false,
        now = 1_700_000_000,
        embeds = [],
      } = await readJson();

      const sourceObj = state.coreGraph.objects.get(source_id);
      if (!sourceObj || !resolveReadAuthority(sourceObj, viewer, 'deny').allowed) {
        return sendJson(res, 403, { ok: false, error: 'source_unreadable' });
      }

      const validateGrant = (grant, embed, targetMeta) => {
        if (!delegated_views_enabled) return false; // A10: OFF by default!
        if (!grant) return false;
        if (embed.kind !== 'snapshot') return false; // A3: live embeds take NO grant!
        if (grant.link !== embed.link_id) return false; // A5: bound to single embed link!
        if (!Array.isArray(grant.rights) || grant.rights.length !== 1 || grant.rights[0] !== 'read') return false;
        const managers = targetMeta.managers ?? [targetMeta.owner];
        if (!managers.includes(grant.issuer)) return false; // A2: issuer MUST manage target area!
        const windowSec = (grant.not_after ?? 0) - (grant.not_before ?? 0);
        if (windowSec <= 0 || windowSec > 7 * 86400) return false; // A6: max 7-day window!
        if (now < grant.not_before || now > grant.not_after) return false; // A6: expired!
        // A4: covers MUST match exact pin
        if (embed.target_kind === 'collection') {
          if (!grant.covers || grant.covers.root !== embed.target_id || grant.covers.members_digest !== embed.members_digest) {
            return false;
          }
        } else {
          if (!grant.covers || grant.covers.object !== embed.target_id || Object.keys(grant.covers).length !== 1) {
            return false;
          }
        }
        return true;
      };

      const renderUnavailable = (targetMeta) => {
        if (faults.coreGraphLeakPrivateMetadata && targetMeta) {
          return {
            status: 'unavailable',
            title: targetMeta.title,
            scope: targetMeta.scope,
            mode: targetMeta.mode,
            hidden_count: 1,
          };
        }
        return { status: 'unavailable' };
      };

      const slots = [];
      for (const emb of embeds) {
        if (emb.target_kind === 'collection') {
          const col = state.coreGraph.collections.get(emb.target_id);
          if (!col) {
            slots.push({ link_id: emb.link_id, status: 'unavailable' });
            continue;
          }
          const grantOk = validateGrant(emb.grant, emb, col);
          const pinnedSet = new Set(emb.pinned_members ?? col.members);
          const visibleMembers = [];
          for (const mid of col.members) {
            const mObj = state.coreGraph.objects.get(mid);
            if (!mObj) continue;
            const viewerCanRead = resolveReadAuthority(mObj, viewer, 'deny').allowed;
            // A9: newly nested member added AFTER snapshot grant needs viewer's own read right!
            if (viewerCanRead || (grantOk && pinnedSet.has(mid))) {
              visibleMembers.push({ id: mObj.id, title: mObj.title, body: mObj.body });
            } else if (faults.coreGraphLeakPrivateMetadata) {
              visibleMembers.push({ status: 'unavailable', title: mObj.title, scope: mObj.scope, hidden_count: 1 });
            }
          }
          if (visibleMembers.length === 0) {
            slots.push({ link_id: emb.link_id, ...renderUnavailable(col) });
          } else {
            const slot = { link_id: emb.link_id, status: 'shown', members: visibleMembers };
            if (grantOk) slot.via = emb.grant.grant_id;
            slots.push(slot);
          }
          continue;
        }
        const targetObj = state.coreGraph.objects.get(emb.target_id);
        if (!targetObj) {
          slots.push({ link_id: emb.link_id, status: 'unavailable' });
          continue;
        }
        const viewerCanRead = resolveReadAuthority(targetObj, viewer, 'deny').allowed;
        const grantOk = !viewerCanRead && validateGrant(emb.grant, emb, targetObj);
        if (!viewerCanRead && !grantOk) {
          slots.push({ link_id: emb.link_id, ...renderUnavailable(targetObj) });
          continue;
        }
        const bodyText = emb.kind === 'snapshot' && emb.pinned_body !== undefined
          ? emb.pinned_body
          : targetObj.body;
        const slot = {
          link_id: emb.link_id,
          status: 'shown',
          id: targetObj.id,
          title: targetObj.title,
          body: bodyText,
        };
        if (grantOk) {
          slot.via = emb.grant.grant_id;
          // No edited/changed-since-embed leak badges!
        }
        // A8: Inner embeds checked strictly by viewer's OWN rights!
        if (Array.isArray(targetObj.inner_embeds) && targetObj.inner_embeds.length > 0) {
          slot.inner_slots = targetObj.inner_embeds.map((ie) => {
            const iObj = state.coreGraph.objects.get(ie.target_id);
            if (!iObj || !resolveReadAuthority(iObj, viewer, 'deny').allowed) {
              return { link_id: ie.link_id, ...renderUnavailable(iObj) };
            }
            return { link_id: ie.link_id, status: 'shown', id: iObj.id, title: iObj.title, body: iObj.body };
          });
        }
        slots.push(slot);
      }

      return sendJson(res, 200, {
        ok: true,
        source: { id: sourceObj.id, uri: `id://${sourceObj.id}` },
        slots,
      });
    }

    // -----------------------------------------------------------------------
    // 12. INTERCHANGE EXPORT & FAIL-CLOSED NATIVE EXPORT (#28)
    // -----------------------------------------------------------------------
    const ensureSafeTempOutDir = (outDir) => {
      if (typeof outDir !== 'string' || !path.isAbsolute(outDir)) return null;
      const realTmp = fs.realpathSync(os.tmpdir());
      const resolved = path.resolve(outDir);
      if (!resolved.startsWith(realTmp + path.sep) && !resolved.startsWith(os.tmpdir() + path.sep)) return null;
      fs.mkdirSync(resolved, { recursive: true });
      return resolved;
    };

    if (pathname === '/api/interchange/object' && method === 'POST') {
      const body = await readJson();
      const id = String(body.id ?? '').trim();
      const ns = String(body.namespace ?? 'default').trim() || 'default';
      const rev = String(body.revision ?? 'rev-1').trim() || 'rev-1';
      state.interchange.objects.set(id, {
        id,
        namespace: ns,
        title: String(body.title ?? id),
        body: String(body.body ?? ''),
        tags: Array.isArray(body.tags) ? body.tags : [],
        owner: String(body.owner ?? 'alice'),
        object_policy: body.object_policy ?? 'private',
        revision: rev,
        attachment: body.attachment
          ? { name: String(body.attachment.name), data: String(body.attachment.body ?? body.attachment.data ?? '') }
          : null,
      });
      return sendJson(res, 200, { ok: true, id, namespace: ns, revision: rev });
    }
    if (pathname === '/api/interchange/event' && method === 'POST') {
      const body = await readJson();
      const oid = String(body.object_id ?? '').trim();
      const refs = Array.isArray(body.refs) ? body.refs : [];
      const dup = state.interchange.signedEvents.some(
        (e) => e.object_id === oid && JSON.stringify(e.refs || []) === JSON.stringify(refs),
      );
      if (!dup) state.interchange.signedEvents.push({ object_id: oid, refs });
      return sendJson(res, 200, { ok: true, object_id: oid, refs, event_count: state.interchange.signedEvents.length });
    }
    if (pathname === '/api/interchange/export' && method === 'POST') {
      const { actor = 'alice', out_dir, profile = 'obsidian', object_ids = null } = await readJson();
      const safeOut = ensureSafeTempOutDir(out_dir);
      if (!safeOut) return sendJson(res, 400, { ok: false, error: 'invalid_out_dir' });
      const filterSet = Array.isArray(object_ids) ? new Set(object_ids) : null;
      const exported = [];
      const attachDir = path.join(safeOut, '_attachments');
      for (const obj of state.interchange.objects.values()) {
        if (filterSet && !filterSet.has(obj.id)) continue;
        // R1: Read-authority filter + zero existence oracle!
        if (!resolveReadAuthority(obj, actor, 'deny').allowed) continue;
        const safeTitle = obj.title.normalize('NFC');
        const safeBody = String(obj.body || '').replace(/\b(?:javascript|data|file):[^\s)]+/gi, '[blocked-url]');
        const fname = `${obj.namespace}-${obj.id}.md`;
        const md = `---\n_id_export_id: ${obj.id}\n_id_revision_id: ${obj.revision}\ntitle: ${safeTitle}\ntags: [${(obj.tags || []).join(', ')}]\n---\n\n${safeBody}\n`;
        fs.writeFileSync(path.join(safeOut, fname), md, 'utf8');
        let attPath = null;
        if (obj.attachment) {
          fs.mkdirSync(attachDir, { recursive: true });
          const prefix = sha256Hex(obj.attachment.data).slice(0, 12);
          attPath = `_attachments/${prefix}-${obj.attachment.name}`;
          fs.writeFileSync(path.join(safeOut, attPath), obj.attachment.data, 'utf8');
        }
        exported.push({ export_id: obj.id, revision_id: obj.revision, file: fname, title: safeTitle, attachment: attPath });
      }
      const manifest = {
        schema: 'id-interchange/v1',
        profile,
        exported,
        mapping_ledger: [
          { construct: 'markdown_note', class: 'exact' },
          { construct: 'wikilink', class: 'exact' },
          { construct: 'callout', class: 'degrades' },
          { construct: 'live_embed', class: 'user-choice' },
          { construct: 'signed_acl', class: 'unsupported' },
        ],
      };
      fs.writeFileSync(path.join(safeOut, 'manifest.json'), JSON.stringify(manifest, null, 2), 'utf8');
      return sendJson(res, 200, { ok: true, manifest });
    }
    if (pathname === '/api/interchange/import' && method === 'POST') {
      const { in_dir } = await readJson();
      const safeIn = ensureSafeTempOutDir(in_dir);
      if (!safeIn) return sendJson(res, 400, { ok: false, error: 'invalid_in_dir' });
      const manifestPath = path.join(safeIn, 'manifest.json');
      const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
      const imported = [];
      for (const entry of manifest.exported) {
        const md = fs.readFileSync(path.join(safeIn, entry.file), 'utf8');
        imported.push({ export_id: entry.export_id, title: entry.title, md });
      }
      return sendJson(res, 200, { ok: true, schema: manifest.schema, imported });
    }
    if (pathname === '/api/interchange/native-export' && method === 'POST') {
      const { actor = 'alice', out_dir } = await readJson();
      const safeOut = ensureSafeTempOutDir(out_dir);
      if (!safeOut) return sendJson(res, 400, { ok: false, error: 'invalid_out_dir' });
      if (faults.nativeExportWriteBeforeAclFail) {
        // Mutation fault: leaks payload file BEFORE ACL closure failure!
        fs.writeFileSync(path.join(safeOut, 'partial-payload-leak.json'), JSON.stringify({ events: state.interchange.signedEvents }), 'utf8');
      }
      // R11: Verify full closure readability BEFORE writing ANY payload files!
      for (const ev of state.interchange.signedEvents) {
        const idsToCheck = [ev.object_id, ...(ev.refs || [])];
        for (const oid of idsToCheck) {
          const obj = state.interchange.objects.get(oid);
          if (!obj || !resolveReadAuthority(obj, actor, 'deny').allowed) {
            return sendJson(res, 403, { ok: false, error: 'access_closure_refused' });
          }
        }
      }
      const archive = { schema: 'id-native-export/v1', scope: 'actor-readable-snapshot', events: state.interchange.signedEvents };
      fs.writeFileSync(path.join(safeOut, 'archive.json'), JSON.stringify(archive, null, 2), 'utf8');
      return sendJson(res, 200, { ok: true, archive });
    }
    if (pathname === '/api/interchange/native-import' && method === 'POST') {
      const { archive, signature, pubkey } = await readJson();
      if (!verifyEd25519(archive, signature, pubkey)) {
        return sendJson(res, 400, { ok: false, error: 'tampered_archive_rejected_atomically' });
      }
      // Restore preserves strict ACLs (never widens!)
      const restored = (archive.objects || []).map((o) => ({
        ...o,
        effective_policy: 'private',
      }));
      return sendJson(res, 200, { ok: true, restored_count: restored.length, restored });
    }

    // -----------------------------------------------------------------------
    // 13. PER-OBJECT TALK PAGE & CHANGELOG (#29)
    // -----------------------------------------------------------------------
    if (pathname === '/api/talk-page/version' && method === 'POST') {
      const { object_id, version_id, succeeds = null, author, role = 'maintainer', summary, signature, pubkey, received_at } = await readJson();
      if (role !== 'maintainer') return sendJson(res, 403, { ok: false, error: 'unauthorized_mutation_proposal' });
      if (!verifyEd25519({ domain: 'id.changelog-entry/v1', object_id, version_id, succeeds, author, summary }, signature, pubkey)) {
        return sendJson(res, 400, { ok: false, error: 'invalid_signature' });
      }
      state.talkPage.versions.set(version_id, { object_id, version_id, succeeds, author, summary });
      const entryCore = {
        domain: 'id.changelog-entry/v1',
        object_id,
        version_id,
        succeeds,
        author,
        summary,
        received_at: received_at ?? Date.now(),
        prev_hash: state.talkPage.chainHead,
      };
      const entry_hash = sha256Hex(canonicalJson(entryCore));
      const fullEntry = { ...entryCore, entry_hash };
      state.talkPage.changelog.push(fullEntry);
      state.talkPage.chainHead = entry_hash;
      // Mutation fault: silently retarget earlier comments pinned to `succeeds`!
      if (faults.talkPageSilentlyRetargetVersion && succeeds) {
        for (const post of state.talkPage.posts.values()) {
          if (post.pinned_version === succeeds) {
            post.pinned_version = version_id;
          }
        }
      }
      return sendJson(res, 200, { ok: true, version: version_id, changelog_entry: fullEntry });
    }
    if (pathname === '/api/talk-page/post' && method === 'POST') {
      const { post_id, object_id, version_id, parent_post_id = null, supersedes = null, author, body, signature, pubkey } = await readJson();
      if (Buffer.byteLength(object_id || '', 'utf8') > 128) return sendJson(res, 400, { ok: false, error: 'object_id_too_long' });
      if (Buffer.byteLength(body || '', 'utf8') > 65536) return sendJson(res, 400, { ok: false, error: 'body_too_long' });
      const draft = {
        domain: 'id.talk-post/v1',
        kind: 'talk.post.v1',
        object_id,
        version_id,
        parent_post_id,
        supersedes,
        author,
        body,
      };
      if (!verifyEd25519(draft, signature, pubkey)) {
        return sendJson(res, 400, { ok: false, error: 'invalid_talk_post_signature' });
      }
      if (supersedes) {
        const prev = state.talkPage.posts.get(supersedes);
        if (!prev || prev.author !== author || prev.object_id !== object_id) {
          return sendJson(res, 403, { ok: false, error: 'check_supersedes_failed' });
        }
      }
      const id = post_id || `tp-${state.talkPage.posts.size + 1}`;
      const body_hash = sha256Hex(body || '');
      const stored = {
        post_id: id,
        domain: 'id.talk-post/v1',
        kind: 'talk.post.v1',
        object_id,
        pinned_version: version_id,
        parent_post_id,
        supersedes,
        author,
        body,
        body_hash,
        signature,
        tombstone: false,
      };
      state.talkPage.posts.set(id, stored);
      return sendJson(res, 200, { ok: true, post: stored });
    }
    if (pathname === '/api/talk-page/redact' && method === 'POST') {
      const { post_id, reason = 'moderator_redaction' } = await readJson();
      const post = state.talkPage.posts.get(post_id);
      if (!post) return sendJson(res, 404, { ok: false, error: 'not_found' });
      // Redaction drops body while keeping body_hash, signature, and chain intact!
      post.body = null;
      post.tombstone = true;
      post.redaction_reason = reason;
      return sendJson(res, 200, { ok: true, post });
    }
    if (pathname === '/api/talk-page/view' && method === 'GET') {
      const objectId = u.searchParams.get('object_id');
      const versionId = u.searchParams.get('version_id');
      // Build ancestry chain of versionId via `succeeds`
      const ancestry = [];
      let cur = versionId;
      while (cur) {
        ancestry.push(cur);
        const v = state.talkPage.versions.get(cur);
        cur = v ? v.succeeds : null;
      }
      const ancestrySet = new Set(ancestry);
      const projected = [];
      for (const p of state.talkPage.posts.values()) {
        if (p.object_id !== objectId) continue;
        if (!ancestrySet.has(p.pinned_version)) continue;
        projected.push({
          ...p,
          carried_from: p.pinned_version !== versionId ? p.pinned_version : null,
          attribution_badge: p.pinned_version !== versionId ? `Pinned to ${p.pinned_version}` : null,
        });
      }
      return sendJson(res, 200, { ok: true, version_id: versionId, posts: projected, changelog: state.talkPage.changelog });
    }
    if (pathname === '/api/talk-page/verify-chain' && method === 'POST') {
      const { changelog } = await readJson();
      const list = Array.isArray(changelog) ? changelog : state.talkPage.changelog;
      let expectedPrev = '0'.repeat(64);
      for (let i = 0; i < list.length; i++) {
        const e = list[i];
        if (e.prev_hash !== expectedPrev) {
          return sendJson(res, 200, { ok: false, broken_index: i, reason: 'prev_hash_mismatch' });
        }
        const { entry_hash, ...core } = e;
        const computed = sha256Hex(canonicalJson(core));
        if (computed !== entry_hash) {
          return sendJson(res, 200, { ok: false, broken_index: i, reason: 'hash_mismatch' });
        }
        expectedPrev = entry_hash;
      }
      return sendJson(res, 200, { ok: true, verified_entries: list.length });
    }

    return sendJson(res, 404, { ok: false, error: 'route_not_found', path: pathname });
  });

  return srv;
}

// ===========================================================================
// Canonical Fixture Plugin Entrypoint
// ===========================================================================
export async function setupFixtures(fixtureRoot, sharedCtx) {
  const repoRoot = sharedCtx.repoRoot;
  if (!repoRoot) {
    throw new Error('apps_fixtures.mjs requires base_fixtures.mjs to populate sharedCtx.repoRoot first');
  }

  // 1. Write all 24 permitted app directories (app.toml + zero-import stateful WASM) into sharedCtx.repoRoot
  //    NEVER run `git commit` inside sharedCtx.repoRoot!
  const appIds = [];
  for (const spec of PERMITTED_APPS) {
    const appDir = path.join(repoRoot, 'pkgs/id/apps', spec.id);
    const webDir = path.join(appDir, 'web');
    fs.mkdirSync(webDir, { recursive: true });
    fs.writeFileSync(path.join(appDir, 'app.toml'), buildAppToml(spec), 'utf8');
    fs.writeFileSync(path.join(webDir, `${spec.id}-web.wasm`), spec.wasm());
    if (spec.plazaWasm) {
      const progDir = path.join(appDir, 'program');
      fs.mkdirSync(progDir, { recursive: true });
      fs.writeFileSync(path.join(progDir, `${spec.id}.wasm`), spec.plazaWasm());
    }
    appIds.push(spec.id);
  }

  // 2. Write non-repo state & stdio scripts strictly under <fixtureRoot>/apps-state/
  const appsStateDir = path.join(fixtureRoot, 'apps-state');
  const appsStdioDir = path.join(appsStateDir, 'stdio');
  const stdioCmds = writeAppsStdioScripts(appsStdioDir);

  // Merge onto existing sharedCtx.targets.stdioCommands (preserving `demo`!)
  sharedCtx.targets.stdioCommands = {
    ...(sharedCtx.targets.stdioCommands ?? {}),
    ...stdioCmds,
  };

  // 3. Start ephemeral loopback HTTP server under sharedCtx.endpoints.appsHttp ONLY
  const appsServer = await startAppsHttpServer({});
  sharedCtx.endpoints.appsHttp = appsServer.url;
  sharedCtx.cleanups.push(() => appsServer.close());

  // 4. Populate strictly plain-data metadata under sharedCtx.targets.appsSuite ONLY
  sharedCtx.targets.appsSuite = {
    version: 1,
    appIds,
    stateDir: appsStateDir,
    stdioDir: appsStdioDir,
  };
}
