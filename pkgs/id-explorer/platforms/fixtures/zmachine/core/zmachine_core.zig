// Clean-room Z-Machine (v3/v5/v8) WASM core (Zig 0.16.0 -> wasm32-freestanding).
// Implemented strictly from the public Z-Machine Standards Document 1.1.
// Zero imports, zero heap allocator, bounded static linear-memory buffers.

const std = @import("std");

const MAX_ROM_BYTES: usize = 524_288;
const MAX_EVAL_STACK: usize = 1024;
const MAX_CALL_DEPTH: usize = 64;
const MAX_OUTPUT_CHARS: usize = 65_536;
const MAX_INPUT_LINE_CHARS: usize = 1024;
const PREVIEW_WIDTH: usize = 320;
const PREVIEW_HEIGHT: usize = 200;
const FB_BYTES: usize = PREVIEW_WIDTH * PREVIEW_HEIGHT * 4;
const STATE_CAP: usize = 622_592;
const STATE_HEADER_LEN: usize = 64;
const STATE_FRAME_LEN: usize = 40;
const STATE_VERSION: u32 = 1;

// Error codes (returned negated by API functions, stored positive in last_error)
const ERR_NONE: u32 = 0;
const ERR_TRUNCATED_HEADER: u32 = 1;
const ERR_ROM_TOO_LARGE: u32 = 2;
const ERR_UNSUPPORTED_VERSION: u32 = 3;
const ERR_INVALID_BOUNDS: u32 = 4;
const ERR_BAD_STATE: u32 = 5;
const ERR_FUEL_EXHAUSTED: u32 = 6;
const ERR_EVAL_STACK_OVERFLOW: u32 = 7;
const ERR_CALL_STACK_OVERFLOW: u32 = 8;
const ERR_INVALID_CALL_ADDRESS: u32 = 9;
const ERR_NOT_WAITING: u32 = 10;
const ERR_NOT_LOADED: u32 = 11;

const CallFrame = struct {
    return_pc: u32,
    store_var: i16, // -1 if none, else 0..255
    stack_base: u16,
    arg_count: u8,
    num_locals: u8,
    locals: [15]u16,
};

const A0: *const [26]u8 = "abcdefghijklmnopqrstuvwxyz";
const A1: *const [26]u8 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const A2: *const [26]u8 = " \n0123456789.,!?_#'\"/\\-:()";

// Static linear-memory buffers (total ~2.08 MiB, fits in 4 MiB linear memory)
var rom_buf: [MAX_ROM_BYTES]u8 = undefined;
var mem_buf: [MAX_ROM_BYTES]u8 = undefined;
var eval_stack: [MAX_EVAL_STACK]u16 = undefined;
var frames: [MAX_CALL_DEPTH]CallFrame = undefined;
var text_out_buf: [MAX_OUTPUT_CHARS]u8 = undefined;
var text_in_buf: [MAX_INPUT_LINE_CHARS]u8 = undefined;
var fb_buf: [FB_BYTES]u8 = undefined;
var state_buf: [STATE_CAP]u8 = undefined;
var zchar_scratch: [5][3072]u8 = undefined;

// VM scalar state
var loaded: u32 = 0;
var story_len: u32 = 0;
var version: u8 = 0;
var static_mem_base: u32 = 0;
var dict_addr: u32 = 0;
var obj_table_addr: u32 = 0;
var globals_addr: u32 = 0;
var abbrev_addr: u32 = 0;
var pc: u32 = 0;
var eval_stack_len: u32 = 0;
var frames_len: u32 = 0;
var rng_state: u32 = 0x12345678;
var text_out_len: u32 = 0;
var waiting_for_input: u32 = 0;
var has_read_state: u32 = 0;
var read_text_buf: u16 = 0;
var read_parse_buf: u16 = 0;
var read_store_var: i16 = -1;
var halted: u32 = 0;
var frame_count: u32 = 0;
var cycles: u64 = 0;
var fuel_used: u32 = 0;
var frame_dirty: u32 = 0;
var preview_dirty: u32 = 1;
var last_error: u32 = ERR_NONE;
var trap_code: u32 = ERR_NONE;

// ---------------- Memory & Endianness Helpers ----------------

inline fn readU16BEBuf(buf: []const u8, addr: usize) u16 {
    return (@as(u16, buf[addr]) << 8) | @as(u16, buf[addr + 1]);
}

inline fn readByte(addr: u32) u8 {
    if (addr >= story_len) return 0;
    return mem_buf[addr];
}

inline fn readWord(addr: u32) u16 {
    if (addr + 1 >= story_len) return 0;
    return (@as(u16, mem_buf[addr]) << 8) | @as(u16, mem_buf[addr + 1]);
}

inline fn writeByte(addr: u32, val: u8) void {
    if (addr >= static_mem_base or addr >= story_len) return;
    mem_buf[addr] = val;
}

inline fn writeWord(addr: u32, val: u16) void {
    if (addr + 1 >= static_mem_base or addr + 1 >= story_len) return;
    mem_buf[addr] = @truncate(val >> 8);
    mem_buf[addr + 1] = @truncate(val);
}

inline fn toI16(v: u16) i16 {
    return @bitCast(v);
}

inline fn packedMult() u32 {
    return switch (version) {
        3 => 2,
        5 => 4,
        else => 8,
    };
}

// ---------------- Text Output Buffer ----------------

fn appendChar(ch: u8) void {
    if (text_out_len < MAX_OUTPUT_CHARS) {
        text_out_buf[text_out_len] = ch;
        text_out_len += 1;
    } else {
        // Shift left by 1
        var i: usize = 0;
        while (i + 1 < MAX_OUTPUT_CHARS) : (i += 1) {
            text_out_buf[i] = text_out_buf[i + 1];
        }
        text_out_buf[MAX_OUTPUT_CHARS - 1] = ch;
    }
    frame_dirty = 1;
    preview_dirty = 1;
}

fn appendSlice(s: []const u8) void {
    if (s.len == 0) return;
    if (s.len >= MAX_OUTPUT_CHARS) {
        const start = s.len - MAX_OUTPUT_CHARS;
        @memcpy(text_out_buf[0..MAX_OUTPUT_CHARS], s[start..s.len]);
        text_out_len = MAX_OUTPUT_CHARS;
    } else if (text_out_len + s.len <= MAX_OUTPUT_CHARS) {
        @memcpy(text_out_buf[text_out_len .. text_out_len + s.len], s);
        text_out_len += @intCast(s.len);
    } else {
        const drop = (text_out_len + s.len) - MAX_OUTPUT_CHARS;
        const keep = text_out_len - drop;
        var i: usize = 0;
        while (i < keep) : (i += 1) {
            text_out_buf[i] = text_out_buf[drop + i];
        }
        @memcpy(text_out_buf[keep .. keep + s.len], s);
        text_out_len = MAX_OUTPUT_CHARS;
    }
    frame_dirty = 1;
    preview_dirty = 1;
}

fn appendSignedI16(val: i16) void {
    var tmp: [8]u8 = undefined;
    var n: usize = 0;
    var v: i32 = val;
    if (v < 0) {
        appendChar('-');
        v = -v;
    }
    if (v == 0) {
        appendChar('0');
        return;
    }
    while (v > 0) {
        tmp[n] = @intCast('0' + @as(u32, @intCast(@rem(v, 10))));
        n += 1;
        v = @divTrunc(v, 10);
    }
    while (n > 0) {
        n -= 1;
        appendChar(tmp[n]);
    }
}

// ---------------- Eval Stack, Variables & Call Frames ----------------

inline fn currentFrameBase() u32 {
    return if (frames_len > 0) frames[frames_len - 1].stack_base else 0;
}

fn pushEval(val: u16) void {
    if (eval_stack_len >= MAX_EVAL_STACK) {
        trap_code = ERR_EVAL_STACK_OVERFLOW;
        return;
    }
    eval_stack[eval_stack_len] = val;
    eval_stack_len += 1;
}

fn popEval() u16 {
    const base = currentFrameBase();
    if (eval_stack_len <= base) return 0;
    eval_stack_len -= 1;
    return eval_stack[eval_stack_len];
}

fn getVar(num: u8, peek: bool) u16 {
    if (num == 0) {
        if (peek) {
            const base = currentFrameBase();
            return if (eval_stack_len > base) eval_stack[eval_stack_len - 1] else 0;
        }
        return popEval();
    }
    if (num <= 0x0f) {
        if (frames_len == 0) return 0;
        const f = &frames[frames_len - 1];
        const idx = num - 1;
        return if (idx < f.num_locals) f.locals[idx] else 0;
    }
    return readWord(globals_addr + (@as(u32, num) - 0x10) * 2);
}

fn setVar(num: u8, val: u16, replace_top: bool) void {
    if (num == 0) {
        if (replace_top) {
            const base = currentFrameBase();
            if (eval_stack_len > base) {
                eval_stack[eval_stack_len - 1] = val;
            } else {
                pushEval(val);
            }
        } else {
            pushEval(val);
        }
        return;
    }
    if (num <= 0x0f) {
        if (frames_len == 0) return;
        const f = &frames[frames_len - 1];
        const idx = num - 1;
        if (idx < f.num_locals) f.locals[idx] = val;
        return;
    }
    writeWord(globals_addr + (@as(u32, num) - 0x10) * 2, val);
}

fn storeResult(val: u16) void {
    const target = readByte(pc);
    pc += 1;
    setVar(target, val, false);
}

fn doReturn(val: u16) void {
    if (frames_len == 0) {
        halted = 1;
        return;
    }
    frames_len -= 1;
    const f = frames[frames_len];
    eval_stack_len = f.stack_base;
    pc = f.return_pc;
    if (f.store_var >= 0) {
        setVar(@intCast(f.store_var), val, false);
    }
}

fn doBranch(cond: bool) void {
    const b1 = readByte(pc);
    pc += 1;
    const branch_on_true = (b1 & 0x80) != 0;
    var offset: i32 = 0;
    if ((b1 & 0x40) != 0) {
        offset = @intCast(b1 & 0x3f);
    } else {
        const b2 = readByte(pc);
        pc += 1;
        var raw: i32 = (@as(i32, b1 & 0x3f) << 8) | @as(i32, b2);
        if ((raw & 0x2000) != 0) raw -= 0x4000;
        offset = raw;
    }
    if (cond == branch_on_true) {
        if (offset == 0) {
            doReturn(0);
        } else if (offset == 1) {
            doReturn(1);
        } else {
            const next_pc: i32 = @as(i32, @bitCast(pc)) + offset - 2;
            pc = @bitCast(next_pc);
        }
    }
}

fn doCall(packed_addr: u16, args: []const u16, store_var: i16) void {
    if (packed_addr == 0) {
        if (store_var >= 0) setVar(@intCast(store_var), 0, false);
        return;
    }
    if (frames_len >= MAX_CALL_DEPTH) {
        trap_code = ERR_CALL_STACK_OVERFLOW;
        return;
    }
    const addr = @as(u32, packed_addr) * packedMult();
    if (addr >= story_len) {
        trap_code = ERR_INVALID_CALL_ADDRESS;
        return;
    }
    const raw_locals = readByte(addr);
    const num_locals: u8 = if (raw_locals > 15) 15 else raw_locals;
    var cursor: u32 = addr + 1;
    var locals: [15]u16 = [_]u16{0} ** 15;
    var i: usize = 0;
    while (i < num_locals) : (i += 1) {
        if (version == 3) {
            locals[i] = readWord(cursor);
            cursor += 2;
        } else {
            locals[i] = 0;
        }
    }
    const copy_n = @min(args.len, num_locals);
    i = 0;
    while (i < copy_n) : (i += 1) {
        locals[i] = args[i];
    }
    frames[frames_len] = CallFrame{
        .return_pc = pc,
        .store_var = store_var,
        .stack_base = @intCast(eval_stack_len),
        .arg_count = @intCast(@min(args.len, 15)),
        .num_locals = num_locals,
        .locals = locals,
    };
    frames_len += 1;
    pc = cursor;
}

// ---------------- ZSCII Decoding ----------------

fn decodeZString(start_addr: u32, depth: usize, budget: *i32, emitted: *usize) u32 {
    if (depth > 4 or budget.* <= 0) return start_addr;
    var addr = start_addr;
    var zlen: usize = 0;
    var guard: usize = 0;
    while (addr + 1 < story_len and guard < 1024 and budget.* > 0) {
        const w = readWord(addr);
        addr += 2;
        budget.* -= 1;
        zchar_scratch[depth][zlen] = @truncate((w >> 10) & 0x1f);
        zchar_scratch[depth][zlen + 1] = @truncate((w >> 5) & 0x1f);
        zchar_scratch[depth][zlen + 2] = @truncate(w & 0x1f);
        zlen += 3;
        if ((w & 0x8000) != 0) break;
        guard += 1;
    }
    var alpha: u8 = 0;
    var i: usize = 0;
    while (i < zlen and emitted.* < MAX_OUTPUT_CHARS) {
        const c = zchar_scratch[depth][i];
        i += 1;
        if (c == 0) {
            appendChar(' ');
            emitted.* += 1;
            alpha = 0;
        } else if (c >= 1 and c <= 3) {
            if (i >= zlen) break;
            const next_c = zchar_scratch[depth][i];
            i += 1;
            const idx: u32 = 32 * (@as(u32, c) - 1) + @as(u32, next_c);
            if (abbrev_addr != 0 and budget.* > 0) {
                budget.* -= 1;
                const ab_addr: u32 = @as(u32, readWord(abbrev_addr + idx * 2)) * 2;
                _ = decodeZString(ab_addr, depth + 1, budget, emitted);
            }
            alpha = 0;
        } else if (c == 4) {
            alpha = 1;
        } else if (c == 5) {
            alpha = 2;
        } else if (c == 6 and alpha == 2) {
            if (i + 1 >= zlen) break;
            const code: u16 = (@as(u16, zchar_scratch[depth][i]) << 5) | @as(u16, zchar_scratch[depth][i + 1]);
            i += 2;
            if (code == 13) {
                appendChar('\n');
                emitted.* += 1;
            } else if (code >= 32 and code <= 126) {
                appendChar(@truncate(code));
                emitted.* += 1;
            }
            alpha = 0;
        } else if (c >= 6 and c <= 31) {
            const idx: usize = c - 6;
            const ch = switch (alpha) {
                0 => A0[idx],
                1 => A1[idx],
                else => A2[idx],
            };
            appendChar(ch);
            emitted.* += 1;
            alpha = 0;
        }
    }
    return addr;
}

fn printZString(start_addr: u32) u32 {
    var budget: i32 = 4096;
    var emitted: usize = 0;
    return decodeZString(start_addr, 0, &budget, &emitted);
}

// ---------------- Object Tree & Properties ----------------

fn objAddr(obj: u16) u32 {
    if (obj == 0 or obj_table_addr == 0) return 0;
    if (version == 3) {
        return obj_table_addr + 62 + (@as(u32, obj) - 1) * 9;
    }
    return obj_table_addr + 126 + (@as(u32, obj) - 1) * 14;
}

fn objGetParent(obj: u16) u16 {
    const a = objAddr(obj);
    if (a == 0) return 0;
    return if (version == 3) readByte(a + 4) else readWord(a + 6);
}

fn objSetParent(obj: u16, val: u16) void {
    const a = objAddr(obj);
    if (a == 0) return;
    if (version == 3) writeByte(a + 4, @truncate(val)) else writeWord(a + 6, val);
}

fn objGetSibling(obj: u16) u16 {
    const a = objAddr(obj);
    if (a == 0) return 0;
    return if (version == 3) readByte(a + 5) else readWord(a + 8);
}

fn objSetSibling(obj: u16, val: u16) void {
    const a = objAddr(obj);
    if (a == 0) return;
    if (version == 3) writeByte(a + 5, @truncate(val)) else writeWord(a + 8, val);
}

fn objGetChild(obj: u16) u16 {
    const a = objAddr(obj);
    if (a == 0) return 0;
    return if (version == 3) readByte(a + 6) else readWord(a + 10);
}

fn objSetChild(obj: u16, val: u16) void {
    const a = objAddr(obj);
    if (a == 0) return;
    if (version == 3) writeByte(a + 6, @truncate(val)) else writeWord(a + 10, val);
}

fn objPropTable(obj: u16) u32 {
    const a = objAddr(obj);
    if (a == 0) return 0;
    return if (version == 3) readWord(a + 7) else readWord(a + 12);
}

fn objTestAttr(obj: u16, attr: u16) bool {
    const a = objAddr(obj);
    const max_attr: u16 = if (version == 3) 32 else 48;
    if (a == 0 or attr >= max_attr) return false;
    const mask: u8 = @as(u8, 0x80) >> @as(u3, @truncate(attr & 7));
    return (readByte(a + (attr >> 3)) & mask) != 0;
}

fn objSetAttr(obj: u16, attr: u16, on: bool) void {
    const a = objAddr(obj);
    const max_attr: u16 = if (version == 3) 32 else 48;
    if (a == 0 or attr >= max_attr) return;
    const byte_addr = a + (attr >> 3);
    const mask: u8 = @as(u8, 0x80) >> @as(u3, @truncate(attr & 7));
    const cur = readByte(byte_addr);
    writeByte(byte_addr, if (on) (cur | mask) else (cur & ~mask));
}

fn objRemove(obj: u16) void {
    const parent = objGetParent(obj);
    if (parent == 0) return;
    const first = objGetChild(parent);
    if (first == obj) {
        objSetChild(parent, objGetSibling(obj));
    } else {
        var cur = first;
        var guard: usize = 0;
        while (cur != 0 and guard < 1024) : (guard += 1) {
            const next = objGetSibling(cur);
            if (next == obj) {
                objSetSibling(cur, objGetSibling(obj));
                break;
            }
            cur = next;
        }
    }
    objSetParent(obj, 0);
    objSetSibling(obj, 0);
}

const PropEntry = struct {
    prop_num: u16,
    len: u16,
    data_addr: u32,
    next_addr: u32,
};

fn readPropEntry(addr: u32) PropEntry {
    const size_byte = readByte(addr);
    if (size_byte == 0) {
        return .{ .prop_num = 0, .len = 0, .data_addr = addr, .next_addr = addr };
    }
    if (version == 3) {
        const prop_num: u16 = size_byte & 0x1f;
        const len: u16 = @as(u16, size_byte >> 5) + 1;
        return .{ .prop_num = prop_num, .len = len, .data_addr = addr + 1, .next_addr = addr + 1 + len };
    }
    const prop_num: u16 = size_byte & 0x3f;
    if ((size_byte & 0x80) != 0) {
        const b2 = readByte(addr + 1);
        const raw = b2 & 0x3f;
        const len: u16 = if (raw == 0) 64 else raw;
        return .{ .prop_num = prop_num, .len = len, .data_addr = addr + 2, .next_addr = addr + 2 + len };
    }
    const len: u16 = if ((size_byte & 0x40) != 0) 2 else 1;
    return .{ .prop_num = prop_num, .len = len, .data_addr = addr + 1, .next_addr = addr + 1 + len };
}

fn objFirstProp(obj: u16) u32 {
    const pt = objPropTable(obj);
    if (pt == 0) return 0;
    return pt + 1 + @as(u32, readByte(pt)) * 2;
}

fn findProp(obj: u16, prop_num: u16) ?PropEntry {
    var addr = objFirstProp(obj);
    if (addr == 0) return null;
    var i: usize = 0;
    while (i < 64) : (i += 1) {
        const e = readPropEntry(addr);
        if (e.prop_num == 0) return null;
        if (e.prop_num == prop_num) return e;
        if (e.prop_num < prop_num) return null;
        addr = e.next_addr;
    }
    return null;
}

fn getPropValue(obj: u16, prop_num: u16) u16 {
    if (findProp(obj, prop_num)) |e| {
        return if (e.len == 1) readByte(e.data_addr) else readWord(e.data_addr);
    }
    if (prop_num == 0) return 0;
    return readWord(obj_table_addr + (@as(u32, prop_num) - 1) * 2);
}

fn getPropLen(data_addr: u32) u16 {
    if (data_addr == 0) return 0;
    const prev = readByte(data_addr - 1);
    if (version == 3) return @as(u16, prev >> 5) + 1;
    if ((prev & 0x80) != 0) {
        const raw = prev & 0x3f;
        return if (raw == 0) 64 else raw;
    }
    return if ((prev & 0x40) != 0) 2 else 1;
}

// ---------------- Dictionary & Tokenization ----------------

fn encodeZword(word: []const u8, out: *[3]u16) usize {
    const max_chars: usize = if (version == 3) 6 else 9;
    const word_count: usize = if (version == 3) 2 else 3;
    var zchars: [9]u8 = [_]u8{5} ** 9;
    var zlen: usize = 0;

    for (word) |raw_ch| {
        if (zlen >= max_chars) break;
        const ch: u8 = if (raw_ch >= 'A' and raw_ch <= 'Z') raw_ch + 32 else raw_ch;
        if (ch >= 'a' and ch <= 'z') {
            zchars[zlen] = (ch - 'a') + 6;
            zlen += 1;
            continue;
        }
        var found_a2: ?usize = null;
        var k: usize = 2;
        while (k < 26) : (k += 1) {
            if (A2[k] == ch) {
                found_a2 = k;
                break;
            }
        }
        if (found_a2) |a2_idx| {
            if (zlen + 2 > max_chars) break;
            zchars[zlen] = 5;
            zchars[zlen + 1] = @intCast(a2_idx + 6);
            zlen += 2;
            continue;
        }
        if (zlen + 4 > max_chars) break;
        const code: u16 = ch;
        zchars[zlen] = 5;
        zchars[zlen + 1] = 6;
        zchars[zlen + 2] = @truncate((code >> 5) & 0x1f);
        zchars[zlen + 3] = @truncate(code & 0x1f);
        zlen += 4;
    }
    while (zlen < max_chars) : (zlen += 1) {
        zchars[zlen] = 5;
    }
    var w: usize = 0;
    while (w < word_count) : (w += 1) {
        const c0: u16 = zchars[w * 3] & 0x1f;
        const c1: u16 = zchars[w * 3 + 1] & 0x1f;
        const c2: u16 = zchars[w * 3 + 2] & 0x1f;
        const end_bit: u16 = if (w == word_count - 1) 0x8000 else 0;
        out[w] = end_bit | (c0 << 10) | (c1 << 5) | c2;
    }
    return word_count;
}

fn dictLookup(word: []const u8, d_arg: u32) u16 {
    const d = if (d_arg != 0) d_arg else dict_addr;
    if (d == 0) return 0;
    const num_sep: u32 = readByte(d);
    const entry_len: u32 = readByte(d + 1 + num_sep);
    const num_entries_raw: i32 = toI16(readWord(d + 2 + num_sep));
    const num_entries: u32 = @intCast(if (num_entries_raw < 0) -num_entries_raw else num_entries_raw);
    const first_entry: u32 = d + 4 + num_sep;
    var encoded: [3]u16 = undefined;
    const enc_len = encodeZword(word, &encoded);
    var i: u32 = 0;
    while (i < num_entries) : (i += 1) {
        const ea = first_entry + i * entry_len;
        var match = true;
        var w: usize = 0;
        while (w < enc_len) : (w += 1) {
            if (readWord(ea + @as(u32, @intCast(w)) * 2) != encoded[w]) {
                match = false;
                break;
            }
        }
        if (match) return @truncate(ea);
    }
    return 0;
}

fn isSep(ch: u8, seps: []const u8) bool {
    for (seps) |s| {
        if (s == ch) return true;
    }
    return false;
}

fn tokenise(text_buf: u32, parse_buf: u32, d_arg: u32, flag: bool) void {
    if (parse_buf == 0) return;
    const d = if (d_arg != 0) d_arg else dict_addr;
    var seps_buf: [256]u8 = undefined;
    const num_sep: usize = if (d != 0) readByte(d) else 0;
    var si: usize = 0;
    while (si < num_sep) : (si += 1) {
        seps_buf[si] = readByte(d + 1 + @as(u32, @intCast(si)));
    }
    const seps = seps_buf[0..num_sep];

    const max_tokens: usize = readByte(parse_buf);
    const start_offset: u32 = if (version == 3) 1 else 2;
    var text_len: usize = 0;
    if (version == 3) {
        while (text_buf + 1 + @as(u32, @intCast(text_len)) < static_mem_base and
            readByte(text_buf + 1 + @as(u32, @intCast(text_len))) != 0 and
            text_len < 255)
        {
            text_len += 1;
        }
    } else {
        text_len = readByte(text_buf + 1);
    }

    var line_buf: [256]u8 = undefined;
    const capped_len = @min(text_len, 255);
    var li: usize = 0;
    while (li < capped_len) : (li += 1) {
        line_buf[li] = readByte(text_buf + start_offset + @as(u32, @intCast(li)));
    }
    const line = line_buf[0..capped_len];

    var tok_count: usize = 0;
    var i: usize = 0;
    while (i < line.len and tok_count < max_tokens) {
        while (i < line.len and line[i] == ' ') : (i += 1) {}
        if (i >= line.len) break;
        var begin = i;
        var end = i;
        if (isSep(line[i], seps)) {
            end = i + 1;
            i += 1;
        } else {
            begin = i;
            while (i < line.len and line[i] != ' ' and !isSep(line[i], seps)) : (i += 1) {}
            end = i;
        }
        const word = line[begin..end];
        const ea = dictLookup(word, d);
        const slot = parse_buf + 2 + @as(u32, @intCast(tok_count)) * 4;
        if (!flag or ea != 0) {
            writeWord(slot, ea);
        }
        writeByte(slot + 2, @truncate(word.len));
        writeByte(slot + 3, @truncate(start_offset + @as(u32, @intCast(begin))));
        tok_count += 1;
    }
    writeByte(parse_buf + 1, @truncate(tok_count));
}

// ---------------- Deterministic PRNG ----------------

fn nextRandom(range: i16) u16 {
    if (range <= 0) {
        if (range == 0) {
            rng_state = 0x12345678;
        } else {
            const abs_r: u32 = @intCast(-@as(i32, range));
            rng_state = if (abs_r == 0) 1 else abs_r;
        }
        return 0;
    }
    var x: u32 = rng_state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    rng_state = x;
    const r: u32 = @intCast(range);
    return @truncate((rng_state % r) + 1);
}

// ---------------- Instruction Decoding & Execution ----------------

fn readOperandsFromTypes(type_byte: u8, args: *[8]u16, argc: *usize) void {
    var shift: i32 = 6;
    while (shift >= 0) : (shift -= 2) {
        const t: u8 = (type_byte >> @as(u3, @intCast(shift))) & 0x03;
        if (t == 3) break;
        if (t == 0) {
            args[argc.*] = readWord(pc);
            pc += 2;
        } else if (t == 1) {
            args[argc.*] = readByte(pc);
            pc += 1;
        } else {
            const vn = readByte(pc);
            pc += 1;
            args[argc.*] = getVar(vn, false);
        }
        argc.* += 1;
    }
}

fn exec2OP(num: u8, args: []const u16) void {
    const a: u16 = if (args.len > 0) args[0] else 0;
    const b: u16 = if (args.len > 1) args[1] else 0;
    switch (num) {
        1 => { // je
            var matched = false;
            var i: usize = 1;
            while (i < args.len) : (i += 1) {
                if (args[i] == a) {
                    matched = true;
                    break;
                }
            }
            doBranch(matched);
        },
        2 => doBranch(toI16(a) < toI16(b)), // jl
        3 => doBranch(toI16(a) > toI16(b)), // jg
        4 => { // dec_chk
            const next: u16 = @bitCast(toI16(getVar(@truncate(a), true)) -% 1);
            setVar(@truncate(a), next, a == 0);
            if (trap_code != ERR_NONE) return;
            doBranch(toI16(next) < toI16(b));
        },
        5 => { // inc_chk
            const next: u16 = @bitCast(toI16(getVar(@truncate(a), true)) +% 1);
            setVar(@truncate(a), next, a == 0);
            if (trap_code != ERR_NONE) return;
            doBranch(toI16(next) > toI16(b));
        },
        6 => doBranch(objGetParent(a) == b), // jin
        7 => doBranch((a & b) == b), // test
        8 => storeResult(a | b), // or
        9 => storeResult(a & b), // and
        10 => doBranch(objTestAttr(a, b)), // test_attr
        11 => objSetAttr(a, b, true), // set_attr
        12 => objSetAttr(a, b, false), // clear_attr
        13 => setVar(@truncate(a), b, a == 0), // store
        14 => { // insert_obj
            objRemove(a);
            objSetParent(a, b);
            objSetSibling(a, objGetChild(b));
            objSetChild(b, a);
        },
        15 => storeResult(readWord(@as(u32, (a +% (b *% 2))))), // loadw
        16 => storeResult(readByte(@as(u32, (a +% b)))), // loadb
        17 => storeResult(getPropValue(a, b)), // get_prop
        18 => { // get_prop_addr
            if (findProp(a, b)) |e| {
                storeResult(@truncate(e.data_addr));
            } else {
                storeResult(0);
            }
        },
        19 => { // get_next_prop
            if (b == 0) {
                const first = objFirstProp(a);
                storeResult(if (first != 0) readPropEntry(first).prop_num else 0);
            } else if (findProp(a, b)) |e| {
                storeResult(readPropEntry(e.next_addr).prop_num);
            } else {
                storeResult(0);
            }
        },
        20 => storeResult(@bitCast(toI16(a) +% toI16(b))), // add
        21 => storeResult(@bitCast(toI16(a) -% toI16(b))), // sub
        22 => storeResult(@bitCast(toI16(a) *% toI16(b))), // mul
        23 => { // div
            const sa: i32 = toI16(a);
            const sb: i32 = toI16(b);
            const res: i32 = if (sb == 0) 0 else @divTrunc(sa, sb);
            storeResult(@truncate(@as(u32, @bitCast(res))));
        },
        24 => { // mod
            const sa: i32 = toI16(a);
            const sb: i32 = toI16(b);
            const res: i32 = if (sb == 0) 0 else @rem(sa, sb);
            storeResult(@truncate(@as(u32, @bitCast(res))));
        },
        25 => { // call_2s
            const target = readByte(pc);
            pc += 1;
            const call_args = [_]u16{b};
            doCall(a, &call_args, @intCast(target));
        },
        26 => { // call_2n
            const call_args = [_]u16{b};
            doCall(a, &call_args, -1);
        },
        else => {},
    }
}

fn exec1OP(num: u8, a: u16) void {
    switch (num) {
        0 => doBranch(a == 0), // jz
        1 => { // get_sibling
            const s = objGetSibling(a);
            storeResult(s);
            if (trap_code != ERR_NONE) return;
            doBranch(s != 0);
        },
        2 => { // get_child
            const c = objGetChild(a);
            storeResult(c);
            if (trap_code != ERR_NONE) return;
            doBranch(c != 0);
        },
        3 => storeResult(objGetParent(a)), // get_parent
        4 => storeResult(getPropLen(a)), // get_prop_len
        5 => { // inc
            const next: u16 = @bitCast(toI16(getVar(@truncate(a), true)) +% 1);
            setVar(@truncate(a), next, a == 0);
        },
        6 => { // dec
            const next: u16 = @bitCast(toI16(getVar(@truncate(a), true)) -% 1);
            setVar(@truncate(a), next, a == 0);
        },
        7 => _ = printZString(a), // print_addr
        8 => { // call_1s
            const target = readByte(pc);
            pc += 1;
            doCall(a, &[_]u16{}, @intCast(target));
        },
        9 => objRemove(a), // remove_obj
        10 => { // print_obj
            const pt = objPropTable(a);
            if (pt != 0) _ = printZString(pt + 1);
        },
        11 => doReturn(a), // ret
        12 => { // jump
            const next_pc: i32 = @as(i32, @bitCast(pc)) + @as(i32, toI16(a)) - 2;
            pc = @bitCast(next_pc);
        },
        13 => _ = printZString(@as(u32, a) * packedMult()), // print_paddr
        14 => storeResult(getVar(@truncate(a), true)), // load
        15 => { // v3: not, v5+: call_1n
            if (version == 3) {
                storeResult(~a);
            } else {
                doCall(a, &[_]u16{}, -1);
            }
        },
        else => {},
    }
}

fn initLiveFromRom() void {
    @memcpy(mem_buf[0..story_len], rom_buf[0..story_len]);
    version = mem_buf[0];
    static_mem_base = readU16BEBuf(&mem_buf, 0x0e);
    dict_addr = readU16BEBuf(&mem_buf, 0x08);
    obj_table_addr = readU16BEBuf(&mem_buf, 0x0a);
    globals_addr = readU16BEBuf(&mem_buf, 0x0c);
    abbrev_addr = readU16BEBuf(&mem_buf, 0x18);
    pc = readU16BEBuf(&mem_buf, 0x06);

    if (version == 3) {
        mem_buf[0x01] = (mem_buf[0x01] | 0x20) & ~@as(u8, 0x40);
    } else {
        mem_buf[0x01] = mem_buf[0x01] & ~@as(u8, 0x10);
    }
    mem_buf[0x1e] = 6;
    mem_buf[0x1f] = 0x41;

    eval_stack_len = 0;
    frames_len = 0;
    rng_state = 0x12345678;
    text_out_len = 0;
    waiting_for_input = 0;
    has_read_state = 0;
    read_text_buf = 0;
    read_parse_buf = 0;
    read_store_var = -1;
    halted = 0;
    frame_count = 0;
    cycles = 0;
    fuel_used = 0;
    frame_dirty = 1;
    preview_dirty = 1;
    last_error = ERR_NONE;
    trap_code = ERR_NONE;
}

fn exec0OP(num: u8) void {
    switch (num) {
        0 => doReturn(1), // rtrue
        1 => doReturn(0), // rfalse
        2 => pc = printZString(pc), // print
        3 => { // print_ret
            pc = printZString(pc);
            appendChar('\n');
            doReturn(1);
        },
        4 => {}, // nop
        5, 6 => { // save / restore
            if (version == 3) doBranch(false) else storeResult(0);
        },
        7 => { // restart
            if (story_len >= 64) {
                initLiveFromRom();
            }
        },
        8 => doReturn(popEval()), // ret_popped
        9 => { // pop (v3) / catch (v5+)
            if (version == 3) {
                _ = popEval();
            } else {
                storeResult(@truncate(frames_len));
            }
        },
        10 => halted = 1, // quit
        11 => appendChar('\n'), // new_line
        12 => {}, // show_status
        13 => { // verify
            const declared_len: u32 = @as(u32, readU16BEBuf(&mem_buf, 0x1a)) * packedMult();
            const declared_sum: u16 = readU16BEBuf(&mem_buf, 0x1c);
            const end_pos: u32 = if (declared_len != 0 and declared_len < story_len) declared_len else story_len;
            var sum: u16 = 0;
            var i: u32 = 0x40;
            while (i < end_pos) : (i += 1) {
                sum +%= mem_buf[i];
            }
            doBranch(sum == declared_sum);
        },
        15 => doBranch(true), // piracy
        else => {},
    }
}

fn execVAR(num: u8, args: []const u16) void {
    const a: u16 = if (args.len > 0) args[0] else 0;
    const b: u16 = if (args.len > 1) args[1] else 0;
    const c: u16 = if (args.len > 2) args[2] else 0;
    switch (num) {
        0, 12 => { // call / call_vs / call_vs2
            const target = readByte(pc);
            pc += 1;
            const call_args = if (args.len > 1) args[1..args.len] else &[_]u16{};
            doCall(a, call_args, @intCast(target));
        },
        1 => writeWord(@as(u32, a +% (b *% 2)), c), // storew
        2 => writeByte(@as(u32, a +% b), @truncate(c)), // storeb
        3 => { // put_prop
            if (findProp(a, b)) |e| {
                if (e.len == 1) writeByte(e.data_addr, @truncate(c)) else writeWord(e.data_addr, c);
            }
        },
        4 => { // sread / read
            const sv: i16 = if (version >= 5) blk: {
                const v = readByte(pc);
                pc += 1;
                break :blk @intCast(v);
            } else -1;
            waiting_for_input = 1;
            has_read_state = 1;
            read_text_buf = a;
            read_parse_buf = b;
            read_store_var = sv;
        },
        5 => { // print_char
            if (a == 13) appendChar('\n') else if (a >= 32 and a <= 126) appendChar(@truncate(a));
        },
        6 => appendSignedI16(toI16(a)), // print_num
        7 => storeResult(nextRandom(toI16(a))), // random
        8 => pushEval(a), // push
        9 => setVar(@truncate(a), popEval(), a == 0), // pull
        25, 26 => { // call_vn / call_vn2
            const call_args = if (args.len > 1) args[1..args.len] else &[_]u16{};
            doCall(a, call_args, -1);
        },
        27 => { // tokenise
            const flag = args.len > 3 and args[3] != 0;
            tokenise(a, b, c, flag);
        },
        29 => { // copy_table
            const size: i32 = toI16(c);
            if (b == 0) {
                const n: u32 = @intCast(if (size < 0) -size else size);
                var i: u32 = 0;
                while (i < n) : (i += 1) {
                    writeByte(@as(u32, a) + i, 0);
                }
            } else if (size >= 0) {
                const n: u32 = @intCast(size);
                const src: u32 = a;
                const dst: u32 = b;
                if (dst > src and dst < src + n) {
                    var i: u32 = n;
                    while (i > 0) {
                        i -= 1;
                        writeByte(dst + i, readByte(src + i));
                    }
                } else {
                    var i: u32 = 0;
                    while (i < n) : (i += 1) {
                        writeByte(dst + i, readByte(src + i));
                    }
                }
            } else {
                // Spec 1.1 §15: when size < 0, copying MUST always proceed forwards.
                const n: u32 = @intCast(-size);
                var i: u32 = 0;
                while (i < n) : (i += 1) {
                    writeByte(@as(u32, b) + i, readByte(@as(u32, a) + i));
                }
            }
        },
        31 => doBranch(frames_len > 0 and frames[frames_len - 1].arg_count >= a), // check_arg_count
        else => {},
    }
}

fn executeOneInstruction() bool {
    if (halted != 0 or waiting_for_input != 0) return false;
    const op = readByte(pc);
    pc += 1;
    cycles += 1;
    fuel_used += 1;

    // Extended (v5+): 0xbe
    if (op == 0xbe and version >= 5) {
        const ext_op = readByte(pc);
        pc += 1;
        const types = readByte(pc);
        pc += 1;
        var args: [8]u16 = undefined;
        var argc: usize = 0;
        readOperandsFromTypes(types, &args, &argc);
        const a: u16 = if (argc > 0) args[0] else 0;
        const b: u16 = if (argc > 1) args[1] else 0;
        switch (ext_op) {
            0, 1 => storeResult(0), // save, restore
            2 => { // log_shift
                const places: i32 = toI16(b);
                var res: u16 = 0;
                if (places >= 16 or places <= -16) {
                    res = 0;
                } else if (places >= 0) {
                    res = a << @as(u4, @intCast(places));
                } else {
                    res = a >> @as(u4, @intCast(-places));
                }
                storeResult(res);
            },
            3 => { // art_shift
                const places: i32 = toI16(b);
                var res: u16 = 0;
                if (places >= 16) {
                    res = 0;
                } else if (places <= -16) {
                    res = if (toI16(a) < 0) 0xffff else 0;
                } else if (places >= 0) {
                    res = a << @as(u4, @intCast(places));
                } else {
                    const shifted: i16 = toI16(a) >> @as(u4, @intCast(-places));
                    res = @bitCast(shifted);
                }
                storeResult(res);
            },
            4 => storeResult(0), // set_font
            9, 10 => storeResult(0xffff), // save_undo, restore_undo
            else => {},
        }
        return true;
    }

    // Variable form: 0xc0..0xff
    if (op >= 0xc0) {
        const is_var = (op & 0x20) != 0;
        const num = op & 0x1f;
        const double_types = is_var and (num == 12 or num == 26);
        const t1 = readByte(pc);
        pc += 1;
        const t2: u8 = if (double_types) blk: {
            const v = readByte(pc);
            pc += 1;
            break :blk v;
        } else 0xff;
        var args: [8]u16 = undefined;
        var argc: usize = 0;
        readOperandsFromTypes(t1, &args, &argc);
        if (double_types) readOperandsFromTypes(t2, &args, &argc);
        if (!is_var) {
            exec2OP(num, args[0..argc]);
        } else {
            execVAR(num, args[0..argc]);
        }
        return true;
    }

    // Short form: 0x80..0xbf
    if (op >= 0x80) {
        const op_type = (op >> 4) & 0x03;
        const num = op & 0x0f;
        if (op_type == 3) {
            exec0OP(num);
        } else {
            var arg: u16 = 0;
            if (op_type == 0) {
                arg = readWord(pc);
                pc += 2;
            } else if (op_type == 1) {
                arg = readByte(pc);
                pc += 1;
            } else {
                const vn = readByte(pc);
                pc += 1;
                arg = getVar(vn, false);
            }
            exec1OP(num, arg);
        }
        return true;
    }

    // Long form (2OP): 0x00..0x7f
    const num = op & 0x1f;
    const raw_a = readByte(pc);
    pc += 1;
    const a: u16 = if ((op & 0x40) == 0) raw_a else getVar(raw_a, false);
    const raw_b = readByte(pc);
    pc += 1;
    const b: u16 = if ((op & 0x20) == 0) raw_b else getVar(raw_b, false);
    const args = [_]u16{ a, b };
    exec2OP(num, &args);
    return true;
}

fn runUntilPauseInternal(max_fuel: u32) i32 {
    if (loaded == 0) return -@as(i32, @intCast(ERR_NOT_LOADED));
    if (halted != 0) return 1;
    if (waiting_for_input != 0) return 2;

    fuel_used = 0;
    frame_dirty = 0;
    trap_code = ERR_NONE;

    while (halted == 0 and waiting_for_input == 0) {
        if (fuel_used >= max_fuel) {
            halted = 1;
            last_error = ERR_FUEL_EXHAUSTED;
            return -@as(i32, @intCast(ERR_FUEL_EXHAUSTED));
        }
        _ = executeOneInstruction();
        if (trap_code != ERR_NONE) {
            halted = 1;
            last_error = trap_code;
            return -@as(i32, @intCast(trap_code));
        }
    }

    frame_count += 1;
    last_error = ERR_NONE;
    return 0;
}

// ---------------- 5x7 Text Preview Renderer ----------------

fn glyphForChar(ch_in: u8) ?[7]u8 {
    const ch: u8 = if (ch_in >= 'a' and ch_in <= 'z') ch_in - 32 else ch_in;
    return switch (ch) {
        ' ' => .{ 0, 0, 0, 0, 0, 0, 0 },
        '!' => .{ 4, 4, 4, 4, 4, 0, 4 },
        ',' => .{ 0, 0, 0, 0, 4, 4, 8 },
        '-' => .{ 0, 0, 0, 31, 0, 0, 0 },
        '.' => .{ 0, 0, 0, 0, 0, 12, 12 },
        '/' => .{ 1, 2, 4, 8, 16, 0, 0 },
        ':' => .{ 0, 12, 12, 0, 12, 12, 0 },
        '?' => .{ 14, 17, 1, 2, 4, 0, 4 },
        '>' => .{ 8, 4, 2, 1, 2, 4, 8 },
        '0' => .{ 14, 17, 19, 21, 25, 17, 14 },
        '1' => .{ 4, 12, 4, 4, 4, 4, 14 },
        '2' => .{ 14, 17, 1, 2, 4, 8, 31 },
        '3' => .{ 31, 2, 4, 2, 1, 17, 14 },
        '4' => .{ 2, 6, 10, 18, 31, 2, 2 },
        '5' => .{ 31, 16, 30, 1, 1, 17, 14 },
        '6' => .{ 6, 8, 16, 30, 17, 17, 14 },
        '7' => .{ 31, 1, 2, 4, 8, 8, 8 },
        '8' => .{ 14, 17, 17, 14, 17, 17, 14 },
        '9' => .{ 14, 17, 17, 15, 1, 2, 12 },
        'A' => .{ 14, 17, 17, 31, 17, 17, 17 },
        'B' => .{ 30, 17, 17, 30, 17, 17, 30 },
        'C' => .{ 14, 17, 16, 16, 16, 17, 14 },
        'D' => .{ 28, 18, 17, 17, 17, 18, 28 },
        'E' => .{ 31, 16, 16, 30, 16, 16, 31 },
        'F' => .{ 31, 16, 16, 30, 16, 16, 16 },
        'G' => .{ 14, 17, 16, 23, 17, 17, 15 },
        'H' => .{ 17, 17, 17, 31, 17, 17, 17 },
        'I' => .{ 14, 4, 4, 4, 4, 4, 14 },
        'J' => .{ 7, 2, 2, 2, 2, 18, 12 },
        'K' => .{ 17, 18, 20, 24, 20, 18, 17 },
        'L' => .{ 16, 16, 16, 16, 16, 16, 31 },
        'M' => .{ 17, 27, 21, 21, 17, 17, 17 },
        'N' => .{ 17, 25, 21, 19, 17, 17, 17 },
        'O' => .{ 14, 17, 17, 17, 17, 17, 14 },
        'P' => .{ 30, 17, 17, 30, 16, 16, 16 },
        'Q' => .{ 14, 17, 17, 17, 21, 18, 13 },
        'R' => .{ 30, 17, 17, 30, 20, 18, 17 },
        'S' => .{ 15, 16, 16, 14, 1, 1, 30 },
        'T' => .{ 31, 4, 4, 4, 4, 4, 4 },
        'U' => .{ 17, 17, 17, 17, 17, 17, 14 },
        'V' => .{ 17, 17, 17, 17, 17, 10, 4 },
        'W' => .{ 17, 17, 17, 21, 21, 27, 17 },
        'X' => .{ 17, 17, 10, 4, 10, 17, 17 },
        'Y' => .{ 17, 17, 10, 4, 4, 4, 4 },
        'Z' => .{ 31, 1, 2, 4, 8, 16, 31 },
        else => null,
    };
}

const LineSlice = struct {
    start: usize,
    len: usize,
};

fn renderTextPreviewInternal() void {
    // Background #0f172a
    var p: usize = 0;
    while (p < FB_BYTES) : (p += 4) {
        fb_buf[p] = 0x0f;
        fb_buf[p + 1] = 0x17;
        fb_buf[p + 2] = 0x2a;
        fb_buf[p + 3] = 0xff;
    }

    const cols: usize = (PREVIEW_WIDTH - 8) / 6; // 52
    const rows: usize = (PREVIEW_HEIGHT - 8) / 9; // 21
    var ring: [21]LineSlice = undefined;
    var total_lines: usize = 0;

    // Split text_out_buf[0..text_out_len] by '\n' and wrap each rawLine into chunks of `cols`.
    var pos: usize = 0;
    const n: usize = text_out_len;
    while (true) {
        var line_end = pos;
        while (line_end < n and text_out_buf[line_end] != '\n') : (line_end += 1) {}
        const raw_len = line_end - pos;
        if (raw_len == 0) {
            ring[total_lines % rows] = .{ .start = pos, .len = 0 };
            total_lines += 1;
        } else {
            var off: usize = 0;
            while (off < raw_len) : (off += cols) {
                const chunk = @min(cols, raw_len - off);
                ring[total_lines % rows] = .{ .start = pos + off, .len = chunk };
                total_lines += 1;
            }
        }
        if (line_end >= n) break;
        pos = line_end + 1;
    }

    const visible_count = @min(total_lines, rows);
    const first_idx = total_lines - visible_count;
    var r: usize = 0;
    while (r < visible_count) : (r += 1) {
        const sl = ring[(first_idx + r) % rows];
        const y0 = 4 + r * 9;
        var c: usize = 0;
        while (c < sl.len) : (c += 1) {
            const ch = text_out_buf[sl.start + c];
            const glyph = glyphForChar(ch) orelse continue;
            const x0 = 4 + c * 6;
            var gy: usize = 0;
            while (gy < 7) : (gy += 1) {
                const row_bits = glyph[gy];
                const py = y0 + gy;
                if (py >= PREVIEW_HEIGHT) break;
                var gx: usize = 0;
                while (gx < 5) : (gx += 1) {
                    const shift: u3 = @intCast(4 - gx);
                    if (((row_bits >> shift) & 1) != 0) {
                        const px = x0 + gx;
                        if (px >= PREVIEW_WIDTH) continue;
                        const idx = (py * PREVIEW_WIDTH + px) * 4;
                        fb_buf[idx] = 0xe2;
                        fb_buf[idx + 1] = 0xe8;
                        fb_buf[idx + 2] = 0xf0;
                        fb_buf[idx + 3] = 0xff;
                    }
                }
            }
        }
    }
    preview_dirty = 0;
}

// ---------------- Binary Snapshot Serialization ----------------

fn writeU32LE(buf: []u8, off: usize, v: u32) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
    buf[off + 2] = @truncate(v >> 16);
    buf[off + 3] = @truncate(v >> 24);
}

fn readU32LE(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

fn writeU16LE(buf: []u8, off: usize, v: u16) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
}

fn readU16LE(buf: []const u8, off: usize) u16 {
    return @as(u16, buf[off]) | (@as(u16, buf[off + 1]) << 8);
}

// ---------------- Exported Canonical ABI ----------------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn zmachine_reset() void {
    if (loaded != 0 and story_len >= 64) {
        initLiveFromRom();
    } else {
        loaded = 0;
        story_len = 0;
        version = 0;
        pc = 0;
        eval_stack_len = 0;
        frames_len = 0;
        text_out_len = 0;
        waiting_for_input = 0;
        has_read_state = 0;
        halted = 0;
        frame_count = 0;
        cycles = 0;
        fuel_used = 0;
        frame_dirty = 0;
        preview_dirty = 1;
        last_error = ERR_NONE;
    }
}

export fn zmachine_load_rom(len: u32) i32 {
    if (len < 64) {
        last_error = ERR_TRUNCATED_HEADER;
        return -@as(i32, @intCast(ERR_TRUNCATED_HEADER));
    }
    if (len > MAX_ROM_BYTES) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, @intCast(ERR_ROM_TOO_LARGE));
    }
    const ver = rom_buf[0];
    if (ver != 3 and ver != 5 and ver != 8) {
        last_error = ERR_UNSUPPORTED_VERSION;
        return -@as(i32, @intCast(ERR_UNSUPPORTED_VERSION));
    }
    const high_base: u32 = readU16BEBuf(&rom_buf, 0x04);
    const init_pc: u32 = readU16BEBuf(&rom_buf, 0x06);
    const d_addr: u32 = readU16BEBuf(&rom_buf, 0x08);
    const o_addr: u32 = readU16BEBuf(&rom_buf, 0x0a);
    const g_addr: u32 = readU16BEBuf(&rom_buf, 0x0c);
    const s_base: u32 = readU16BEBuf(&rom_buf, 0x0e);
    const ab_addr: u32 = readU16BEBuf(&rom_buf, 0x18);

    const min_obj: u32 = if (ver == 3) 62 else 126;
    if (s_base < 64 or s_base > len or
        high_base < s_base or high_base > len or
        init_pc < 64 or init_pc >= len or
        (d_addr != 0 and (d_addr < 64 or d_addr + 4 > len)) or
        (o_addr != 0 and (o_addr < 64 or o_addr + min_obj > len)) or
        (g_addr != 0 and (g_addr < 64 or g_addr + 480 > s_base)) or
        (ab_addr != 0 and (ab_addr < 64 or ab_addr + 64 > len)))
    {
        last_error = ERR_INVALID_BOUNDS;
        return -@as(i32, @intCast(ERR_INVALID_BOUNDS));
    }

    story_len = len;
    loaded = 1;
    initLiveFromRom();
    return 0;
}

export fn zmachine_step_instruction() i32 {
    if (loaded == 0) return -@as(i32, @intCast(ERR_NOT_LOADED));
    if (halted != 0) return 1;
    if (waiting_for_input != 0) return 2;
    trap_code = ERR_NONE;
    _ = executeOneInstruction();
    if (trap_code != ERR_NONE) {
        halted = 1;
        last_error = trap_code;
        return -@as(i32, @intCast(trap_code));
    }
    return 0;
}

export fn zmachine_run_frame(max_fuel: u32) i32 {
    return runUntilPauseInternal(max_fuel);
}

export fn zmachine_set_input(_: u32) void {
    // Text-stream VM; gamepad mask is a deliberate no-op.
}

export fn zmachine_send_text(len: u32, max_fuel: u32) i32 {
    if (loaded == 0) return -@as(i32, @intCast(ERR_NOT_LOADED));
    if (waiting_for_input == 0 or has_read_state == 0) {
        return -@as(i32, @intCast(ERR_NOT_WAITING));
    }
    const capped_in: usize = @min(len, MAX_INPUT_LINE_CHARS);
    const max_len: usize = readByte(read_text_buf);
    const trimmed_len: usize = @min(capped_in, max_len);

    if (version == 3) {
        var i: usize = 0;
        while (i < trimmed_len) : (i += 1) {
            writeByte(@as(u32, read_text_buf) + 1 + @as(u32, @intCast(i)), text_in_buf[i] & 0x7f);
        }
        writeByte(@as(u32, read_text_buf) + 1 + @as(u32, @intCast(trimmed_len)), 0);
    } else {
        var i: usize = 0;
        while (i < trimmed_len) : (i += 1) {
            writeByte(@as(u32, read_text_buf) + 2 + @as(u32, @intCast(i)), text_in_buf[i] & 0x7f);
        }
        writeByte(@as(u32, read_text_buf) + 1, @truncate(trimmed_len));
    }
    if (read_parse_buf != 0) {
        tokenise(read_text_buf, read_parse_buf, 0, false);
    }
    if (read_store_var >= 0) {
        setVar(@intCast(read_store_var), 13, false);
    }
    appendSlice(text_in_buf[0..trimmed_len]);
    appendChar('\n');
    waiting_for_input = 0;
    has_read_state = 0;
    read_text_buf = 0;
    read_parse_buf = 0;
    read_store_var = -1;
    return runUntilPauseInternal(max_fuel);
}

export fn zmachine_render_preview() void {
    if (preview_dirty != 0) {
        renderTextPreviewInternal();
    }
}

export fn zmachine_get_fb_ptr() u32 {
    if (preview_dirty != 0) {
        renderTextPreviewInternal();
    }
    return @intFromPtr(&fb_buf);
}

export fn zmachine_get_fb_len() u32 {
    return FB_BYTES;
}

export fn zmachine_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}

export fn zmachine_get_rom_cap() u32 {
    return MAX_ROM_BYTES;
}

export fn zmachine_get_mem_ptr() u32 {
    return @intFromPtr(&mem_buf);
}

export fn zmachine_get_mem_len() u32 {
    return story_len;
}

export fn zmachine_get_text_out_ptr() u32 {
    return @intFromPtr(&text_out_buf);
}

export fn zmachine_get_text_out_len() u32 {
    return text_out_len;
}

export fn zmachine_get_text_in_ptr() u32 {
    return @intFromPtr(&text_in_buf);
}

export fn zmachine_get_text_in_cap() u32 {
    return MAX_INPUT_LINE_CHARS;
}

export fn zmachine_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}

export fn zmachine_get_state_len() u32 {
    if (loaded == 0) return 0;
    return STATE_HEADER_LEN + story_len + eval_stack_len * 2 + frames_len * STATE_FRAME_LEN + text_out_len;
}

export fn zmachine_save_state() u32 {
    if (loaded == 0) return 0;
    const total_len = zmachine_get_state_len();
    if (total_len > STATE_CAP) return 0;

    state_buf[0] = 'Z';
    state_buf[1] = 'M';
    state_buf[2] = 'S';
    state_buf[3] = '1';
    writeU32LE(&state_buf, 4, STATE_VERSION);
    writeU32LE(&state_buf, 8, version);
    writeU32LE(&state_buf, 12, story_len);
    writeU32LE(&state_buf, 16, pc);
    writeU32LE(&state_buf, 20, rng_state);
    writeU32LE(&state_buf, 24, frame_count);
    writeU32LE(&state_buf, 28, @truncate(cycles));
    writeU32LE(&state_buf, 32, @truncate(cycles >> 32));
    writeU32LE(&state_buf, 36, eval_stack_len);
    writeU32LE(&state_buf, 40, frames_len);
    writeU32LE(&state_buf, 44, text_out_len);
    const flags: u32 = (waiting_for_input & 1) | ((halted & 1) << 1) | ((has_read_state & 1) << 2);
    writeU32LE(&state_buf, 48, flags);
    writeU16LE(&state_buf, 52, read_text_buf);
    writeU16LE(&state_buf, 54, read_parse_buf);
    writeU16LE(&state_buf, 56, @bitCast(read_store_var));
    writeU16LE(&state_buf, 58, 0);
    writeU32LE(&state_buf, 60, fuel_used);

    var off: usize = STATE_HEADER_LEN;
    @memcpy(state_buf[off .. off + story_len], mem_buf[0..story_len]);
    off += story_len;

    var i: usize = 0;
    while (i < eval_stack_len) : (i += 1) {
        writeU16LE(&state_buf, off, eval_stack[i]);
        off += 2;
    }

    i = 0;
    while (i < frames_len) : (i += 1) {
        const f = frames[i];
        writeU32LE(&state_buf, off, f.return_pc);
        writeU16LE(&state_buf, off + 4, @bitCast(f.store_var));
        writeU16LE(&state_buf, off + 6, f.stack_base);
        state_buf[off + 8] = f.arg_count;
        state_buf[off + 9] = f.num_locals;
        var l: usize = 0;
        while (l < 15) : (l += 1) {
            writeU16LE(&state_buf, off + 10 + l * 2, f.locals[l]);
        }
        off += STATE_FRAME_LEN;
    }

    if (text_out_len > 0) {
        @memcpy(state_buf[off .. off + text_out_len], text_out_buf[0..text_out_len]);
        off += text_out_len;
    }

    return @intCast(off);
}

export fn zmachine_load_state(len: u32) i32 {
    if (loaded == 0) return -@as(i32, @intCast(ERR_NOT_LOADED));
    if (len < STATE_HEADER_LEN or len > STATE_CAP) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    if (state_buf[0] != 'Z' or state_buf[1] != 'M' or state_buf[2] != 'S' or state_buf[3] != '1') {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    const sv = readU32LE(&state_buf, 4);
    const ver = readU32LE(&state_buf, 8);
    const slen = readU32LE(&state_buf, 12);
    const next_pc = readU32LE(&state_buf, 16);
    const next_rng = readU32LE(&state_buf, 20);
    const next_fc = readU32LE(&state_buf, 24);
    const cyc_lo = readU32LE(&state_buf, 28);
    const cyc_hi = readU32LE(&state_buf, 32);
    const next_sp = readU32LE(&state_buf, 36);
    const next_fl = readU32LE(&state_buf, 40);
    const next_tol = readU32LE(&state_buf, 44);
    const flags = readU32LE(&state_buf, 48);
    const next_rtb = readU16LE(&state_buf, 52);
    const next_rpb = readU16LE(&state_buf, 54);
    const next_rsv: i16 = @bitCast(readU16LE(&state_buf, 56));
    const next_fuel = readU32LE(&state_buf, 60);

    if (sv != STATE_VERSION or ver != version or slen != story_len) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    if (next_pc >= slen or next_sp > MAX_EVAL_STACK or next_fl > MAX_CALL_DEPTH or next_tol > MAX_OUTPUT_CHARS) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    if ((flags & ~@as(u32, 7)) != 0) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    const expected_len: u64 = @as(u64, STATE_HEADER_LEN) + @as(u64, slen) + @as(u64, next_sp) * 2 +
        @as(u64, next_fl) * STATE_FRAME_LEN + @as(u64, next_tol);
    if (expected_len != len) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }

    const next_hrs = (flags >> 2) & 1;
    if (next_hrs != 0) {
        if (next_rtb >= slen or next_rpb > slen or (next_rsv != -1 and (next_rsv < 0 or next_rsv > 255))) {
            return -@as(i32, @intCast(ERR_BAD_STATE));
        }
    }

    // Validate all call frames BEFORE mutating any live state (atomic restore).
    const frames_off: usize = STATE_HEADER_LEN + slen + next_sp * 2;
    var prev_base: u32 = 0;
    var fi: usize = 0;
    while (fi < next_fl) : (fi += 1) {
        const foff = frames_off + fi * STATE_FRAME_LEN;
        const rpc = readU32LE(&state_buf, foff);
        const fsv: i16 = @bitCast(readU16LE(&state_buf, foff + 4));
        const sb: u32 = readU16LE(&state_buf, foff + 6);
        const ac = state_buf[foff + 8];
        const nl = state_buf[foff + 9];
        if (rpc > slen or (fsv != -1 and (fsv < 0 or fsv > 255)) or sb < prev_base or sb > next_sp or ac > 15 or nl > 15) {
            return -@as(i32, @intCast(ERR_BAD_STATE));
        }
        prev_base = sb;
    }

    // All checks passed — commit atomically.
    var off: usize = STATE_HEADER_LEN;
    @memcpy(mem_buf[0..slen], state_buf[off .. off + slen]);
    off += slen;

    var i: usize = 0;
    while (i < next_sp) : (i += 1) {
        eval_stack[i] = readU16LE(&state_buf, off);
        off += 2;
    }

    i = 0;
    while (i < next_fl) : (i += 1) {
        var f: CallFrame = undefined;
        f.return_pc = readU32LE(&state_buf, off);
        f.store_var = @bitCast(readU16LE(&state_buf, off + 4));
        f.stack_base = readU16LE(&state_buf, off + 6);
        f.arg_count = state_buf[off + 8];
        f.num_locals = state_buf[off + 9];
        var l: usize = 0;
        while (l < 15) : (l += 1) {
            f.locals[l] = readU16LE(&state_buf, off + 10 + l * 2);
        }
        frames[i] = f;
        off += STATE_FRAME_LEN;
    }

    if (next_tol > 0) {
        @memcpy(text_out_buf[0..next_tol], state_buf[off .. off + next_tol]);
    }

    pc = next_pc;
    rng_state = if (next_rng == 0) 1 else next_rng;
    frame_count = next_fc;
    cycles = @as(u64, cyc_lo) | (@as(u64, cyc_hi) << 32);
    eval_stack_len = next_sp;
    frames_len = next_fl;
    text_out_len = next_tol;
    waiting_for_input = flags & 1;
    halted = (flags >> 1) & 1;
    has_read_state = next_hrs;
    read_text_buf = next_rtb;
    read_parse_buf = next_rpb;
    read_store_var = next_rsv;
    fuel_used = next_fuel;
    frame_dirty = 1;
    preview_dirty = 1;
    last_error = ERR_NONE;
    return 0;
}

// ---------------- Diagnostics & Contract #4 Debugger Getters ----------------

export fn zmachine_get_pc() u32 {
    return pc;
}

export fn zmachine_get_sp() u32 {
    return eval_stack_len;
}

export fn zmachine_get_version() u32 {
    return version;
}

export fn zmachine_get_call_depth() u32 {
    return frames_len;
}

export fn zmachine_get_static_mem_base() u32 {
    return static_mem_base;
}

export fn zmachine_get_globals_addr() u32 {
    return globals_addr;
}

export fn zmachine_get_obj_table_addr() u32 {
    return obj_table_addr;
}

export fn zmachine_get_dict_addr() u32 {
    return dict_addr;
}

export fn zmachine_get_rng_state() u32 {
    return rng_state;
}

export fn zmachine_read_byte(addr: u32) u32 {
    return readByte(addr);
}

export fn zmachine_get_cycles() u32 {
    return @truncate(cycles);
}

export fn zmachine_get_cycles_hi() u32 {
    return @truncate(cycles >> 32);
}

export fn zmachine_get_frame_count() u32 {
    return frame_count;
}

export fn zmachine_get_fuel_used() u32 {
    return fuel_used;
}

export fn zmachine_get_waiting_for_input() u32 {
    return waiting_for_input;
}

export fn zmachine_get_halted() u32 {
    return halted;
}

export fn zmachine_get_last_error() u32 {
    return last_error;
}

export fn zmachine_get_frame_dirty() u32 {
    return frame_dirty;
}
