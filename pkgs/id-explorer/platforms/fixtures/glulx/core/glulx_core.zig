// Clean-room Glulx (v2/v3) & Blorb WASM core (Zig 0.16.0 -> wasm32-freestanding).
// Implemented strictly from the public Glulx specification with mediated default-deny Glk subset.
// Zero imports, zero heap allocator, bounded static linear-memory buffers (fits in 20 MiB).

const std = @import("std");

const MAX_ROM_BYTES: usize = 2_097_152;
const MAX_MEM_BYTES: usize = 4_194_304;
const MAX_STACK_BYTES: usize = 4_194_304;
const MAX_OUTPUT_BYTES: usize = 262_144;
const MAX_OUTPUT_CHARS: usize = 65_536;
const MAX_INPUT_LINE_CHARS: usize = 1024;
const MAX_CALL_DEPTH: u32 = 64;
const MAX_ARGC: u32 = 256;
const MAX_WINDOWS: usize = 64;
const MAX_GLK_DENIALS: usize = 64;
const PREVIEW_WIDTH: usize = 320;
const PREVIEW_HEIGHT: usize = 200;
const FB_BYTES: usize = PREVIEW_WIDTH * PREVIEW_HEIGHT * 4;
const STATE_CAP: usize = 8_781_824;
const STATE_HEADER_LEN: usize = 128;
const STATE_VERSION: u32 = 1;

// Error codes (returned negated by API functions, stored positive in last_error)
const ERR_NONE: u32 = 0;
const ERR_TRUNCATED_HEADER: u32 = 1;
const ERR_ROM_TOO_LARGE: u32 = 2;
const ERR_BAD_MAGIC: u32 = 3;
const ERR_UNSUPPORTED_VERSION: u32 = 4;
const ERR_INVALID_BOUNDS: u32 = 5;
const ERR_INVALID_BLORB: u32 = 6;
const ERR_MISSING_GLUL_CHUNK: u32 = 7;
const ERR_BAD_STATE: u32 = 8;
const ERR_BAD_STATE_SIZE: u32 = 9;
const ERR_FUEL_EXHAUSTED: u32 = 10;
const ERR_STACK_OVERFLOW: u32 = 11;
const ERR_STACK_UNDERFLOW: u32 = 12;
const ERR_CALL_STACK_OVERFLOW: u32 = 13;
const ERR_INVALID_FUNC_ADDR: u32 = 14;
const ERR_INVALID_FUNC_TYPE: u32 = 15;
const ERR_UNSUPPORTED_LOCAL_TYPE: u32 = 16;
const ERR_UNTERMINATED_LOCALS: u32 = 17;
const ERR_INVALID_ADDR_MODE: u32 = 18;
const ERR_INVALID_STORE_MODE: u32 = 19;
const ERR_INVALID_ARGC: u32 = 20;
const ERR_UNIMPLEMENTED_OPCODE: u32 = 21;
const ERR_NOT_WAITING: u32 = 22;
const ERR_NOT_LOADED: u32 = 23;

const DenialEntry = extern struct {
    selector: u32,
    count: u32,
};

// Static linear-memory buffers (~18.9 MiB total, fits in 20 MiB linear memory)
var rom_buf: [MAX_ROM_BYTES]u8 = undefined;
var mem_buf: [MAX_MEM_BYTES]u8 = undefined;
var stack_buf: [MAX_STACK_BYTES]u8 = undefined;
var text_out_buf: [MAX_OUTPUT_BYTES]u8 = undefined;
var text_in_buf: [MAX_INPUT_LINE_CHARS]u8 = undefined;
var fb_buf: [FB_BYTES]u8 = undefined;
var windows_buf: [MAX_WINDOWS]u32 = undefined;
var glk_denials_buf: [MAX_GLK_DENIALS]DenialEntry = undefined;
var state_buf: [STATE_CAP]u8 = undefined;
var call_args_scratch: [MAX_ARGC]u32 = undefined;

// VM scalar state
var loaded: u32 = 0;
var raw_rom_len: u32 = 0;
var story_offset: u32 = 0;
var story_len: u32 = 0;
var is_blorb: u32 = 0;
var glulx_version: u32 = 0;
var ram_start: u32 = 0;
var ext_start: u32 = 0;
var init_end_mem: u32 = 0;
var start_func: u32 = 0;
var mem_len: u32 = 0;
var stack_len: u32 = 0;
var sp: u32 = 0;
var fp: u32 = 0;
var locals_pos: u32 = 0;
var va: u32 = 0;
var pc: u32 = 0;
var call_depth: u32 = 0;
var iosys_mode: u32 = 2;
var iosys_rock: u32 = 0;
var next_win_id: u32 = 1;
var windows_len: u32 = 0;
var active_win: u32 = 0;
var active_stream: u32 = 0;
var has_line_request: u32 = 0;
var line_req_win: u32 = 0;
var line_req_buf_addr: u32 = 0;
var line_req_max_len: u32 = 0;
var pending_select_addr: u32 = 0;
var waiting_for_input: u32 = 0;
var halted: u32 = 0;
var text_out_len: u32 = 0;
var glk_denials_total: u32 = 0;
var glk_denials_unique: u32 = 0;
var frame_count: u32 = 0;
var cycles: u64 = 0;
var fuel_used: u32 = 0;
var frame_dirty: u32 = 0;
var preview_dirty: u32 = 1;
var last_error: u32 = ERR_NONE;
var trap_code: u32 = ERR_NONE;

// ---------------- Memory & Endianness Helpers ----------------

inline fn readU32BEBuf(buf: []const u8, off: usize) u32 {
    return (@as(u32, buf[off]) << 24) |
        (@as(u32, buf[off + 1]) << 16) |
        (@as(u32, buf[off + 2]) << 8) |
        @as(u32, buf[off + 3]);
}

inline fn writeU32BEBuf(buf: []u8, off: usize, val: u32) void {
    buf[off] = @truncate(val >> 24);
    buf[off + 1] = @truncate(val >> 16);
    buf[off + 2] = @truncate(val >> 8);
    buf[off + 3] = @truncate(val);
}

inline fn readU32LE(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

inline fn writeU32LE(buf: []u8, off: usize, val: u32) void {
    buf[off] = @truncate(val);
    buf[off + 1] = @truncate(val >> 8);
    buf[off + 2] = @truncate(val >> 16);
    buf[off + 3] = @truncate(val >> 24);
}

inline fn readMem8(addr: u32) u8 {
    return if (addr < mem_len) mem_buf[addr] else 0;
}

inline fn readMem16(addr: u32) u16 {
    if (addr + 1 >= mem_len) return 0;
    return (@as(u16, mem_buf[addr]) << 8) | @as(u16, mem_buf[addr + 1]);
}

inline fn readMem32(addr: u32) u32 {
    if (addr + 3 >= mem_len) return 0;
    return readU32BEBuf(&mem_buf, addr);
}

inline fn writeMem8(addr: u32, val: u8) void {
    if (addr < ram_start or addr >= mem_len) return;
    mem_buf[addr] = val;
}

inline fn writeMem16(addr: u32, val: u16) void {
    if (addr < ram_start or addr + 1 >= mem_len) return;
    mem_buf[addr] = @truncate(val >> 8);
    mem_buf[addr + 1] = @truncate(val);
}

inline fn writeMem32(addr: u32, val: u32) void {
    if (addr < ram_start or addr + 3 >= mem_len) return;
    writeU32BEBuf(&mem_buf, addr, val);
}

// ---------------- Text Output Buffer ----------------

fn appendBytes(s: []const u8) void {
    if (s.len == 0) return;
    if (s.len >= MAX_OUTPUT_BYTES) {
        const start = s.len - MAX_OUTPUT_BYTES;
        @memcpy(text_out_buf[0..MAX_OUTPUT_BYTES], s[start..s.len]);
        text_out_len = MAX_OUTPUT_BYTES;
    } else if (text_out_len + s.len <= MAX_OUTPUT_BYTES) {
        @memcpy(text_out_buf[text_out_len .. text_out_len + s.len], s);
        text_out_len += @intCast(s.len);
    } else {
        const drop = (text_out_len + s.len) - MAX_OUTPUT_BYTES;
        const keep = text_out_len - drop;
        var i: usize = 0;
        while (i < keep) : (i += 1) {
            text_out_buf[i] = text_out_buf[drop + i];
        }
        @memcpy(text_out_buf[keep .. keep + s.len], s);
        text_out_len = MAX_OUTPUT_BYTES;
    }
    // Enforce MAX_OUTPUT_CHARS cap on ASCII/UTF-8 tail when text_out_len > MAX_OUTPUT_CHARS
    if (text_out_len > MAX_OUTPUT_CHARS) {
        // Count UTF-8 codepoints (non-continuation bytes) from end
        var cp_count: usize = 0;
        var cut: usize = text_out_len;
        while (cut > 0 and cp_count < MAX_OUTPUT_CHARS) {
            cut -= 1;
            if ((text_out_buf[cut] & 0xc0) != 0x80) {
                cp_count += 1;
            }
        }
        if (cut > 0) {
            const keep = text_out_len - cut;
            var i: usize = 0;
            while (i < keep) : (i += 1) {
                text_out_buf[i] = text_out_buf[cut + i];
            }
            text_out_len = @intCast(keep);
        }
    }
    frame_dirty = 1;
    preview_dirty = 1;
}

fn appendByte(ch: u8) void {
    const b = [_]u8{ch};
    appendBytes(&b);
}

fn appendCodePoint(cp: u32) void {
    if (cp < 0x80) {
        appendByte(@truncate(cp));
    } else if (cp < 0x800) {
        const b = [_]u8{
            @truncate(0xc0 | (cp >> 6)),
            @truncate(0x80 | (cp & 0x3f)),
        };
        appendBytes(&b);
    } else if (cp < 0x10000) {
        const b = [_]u8{
            @truncate(0xe0 | (cp >> 12)),
            @truncate(0x80 | ((cp >> 6) & 0x3f)),
            @truncate(0x80 | (cp & 0x3f)),
        };
        appendBytes(&b);
    } else if (cp <= 0x10ffff) {
        const b = [_]u8{
            @truncate(0xf0 | (cp >> 18)),
            @truncate(0x80 | ((cp >> 12) & 0x3f)),
            @truncate(0x80 | ((cp >> 6) & 0x3f)),
            @truncate(0x80 | (cp & 0x3f)),
        };
        appendBytes(&b);
    }
}

fn appendSignedI32(val: i32) void {
    var tmp: [16]u8 = undefined;
    var n: usize = 0;
    var v: i64 = val;
    if (v < 0) {
        appendByte('-');
        v = -v;
    }
    if (v == 0) {
        appendByte('0');
        return;
    }
    while (v > 0) {
        tmp[n] = @intCast('0' + @as(u32, @intCast(@rem(v, 10))));
        n += 1;
        v = @divTrunc(v, 10);
    }
    while (n > 0) {
        n -= 1;
        appendByte(tmp[n]);
    }
}

fn appendCString(addr: u32) void {
    var a = addr;
    var guard: usize = 0;
    while (a < mem_len and guard < 4096) : (guard += 1) {
        const b = mem_buf[a];
        a += 1;
        if (b == 0) break;
        appendCodePoint(b);
    }
}

fn streamStringAt(addr: u32) void {
    const tag = readMem8(addr);
    if (tag == 0xe0) {
        appendCString(addr + 1);
    } else if (tag == 0xe2) {
        var a = addr +% 4;
        var guard: usize = 0;
        while (a + 3 < mem_len and guard < 4096) : (guard += 1) {
            const cp = readMem32(a);
            a += 4;
            if (cp == 0) break;
            if (cp <= 0x10ffff) appendCodePoint(cp);
        }
    }
}

// ---------------- Stack & Call Frames ----------------

fn pushStk32(val: u32) void {
    if (sp + 4 > stack_len) {
        trap_code = ERR_STACK_OVERFLOW;
        return;
    }
    writeU32BEBuf(&stack_buf, sp, val);
    sp += 4;
}

fn popStk32() u32 {
    if (sp < va + 4) return 0;
    sp -= 4;
    return readU32BEBuf(&stack_buf, sp);
}

fn readLocal32(off: u32) u32 {
    const pos = locals_pos +% off;
    if (pos + 4 > va or pos < locals_pos) return 0;
    return readU32BEBuf(&stack_buf, pos);
}

fn writeLocal32(off: u32, val: u32) void {
    const pos = locals_pos +% off;
    if (pos + 4 > va or pos < locals_pos) return;
    writeU32BEBuf(&stack_buf, pos, val);
}

fn storeValue(dest_type: u32, dest_addr: u32, val: u32) void {
    if (dest_type == 0) return;
    if (dest_type == 1) {
        writeMem32(dest_addr, val);
    } else if (dest_type == 2) {
        writeLocal32(dest_addr, val);
    } else if (dest_type == 3) {
        pushStk32(val);
    }
}

fn pushCallStub(dest_type: u32, dest_addr: u32, ret_pc: u32, frame_ptr: u32) void {
    pushStk32(dest_type);
    pushStk32(dest_addr);
    pushStk32(ret_pc);
    pushStk32(frame_ptr);
}

fn enterFunction(func_addr: u32, args: []const u32) void {
    if (call_depth >= MAX_CALL_DEPTH) {
        trap_code = ERR_CALL_STACK_OVERFLOW;
        return;
    }
    if (func_addr >= mem_len) {
        trap_code = ERR_INVALID_FUNC_ADDR;
        return;
    }
    const func_type = readMem8(func_addr);
    if (func_type != 0xc0 and func_type != 0xc1) {
        trap_code = ERR_INVALID_FUNC_TYPE;
        return;
    }

    var cursor: u32 = func_addr + 1;
    var spec_types: [256]u8 = undefined;
    var spec_counts: [256]u8 = undefined;
    var spec_len: usize = 0;
    var locals_bytes: u32 = 0;
    var terminated = false;

    while (cursor + 1 < mem_len) {
        const l_type = readMem8(cursor);
        const l_count = readMem8(cursor + 1);
        cursor += 2;
        if (l_type == 0 and l_count == 0) {
            terminated = true;
            break;
        }
        if (l_type != 4) {
            trap_code = ERR_UNSUPPORTED_LOCAL_TYPE;
            return;
        }
        if (spec_len < 256) {
            spec_types[spec_len] = l_type;
            spec_counts[spec_len] = l_count;
            spec_len += 1;
        }
        locals_bytes += @as(u32, l_count) * 4;
    }
    if (!terminated) {
        trap_code = ERR_UNTERMINATED_LOCALS;
        return;
    }

    const frame_start = sp;
    const format_bytes: u32 = @intCast(spec_len * 2 + 2);
    const pad_bytes: u32 = (4 - (format_bytes % 4)) % 4;
    const next_locals_pos: u32 = frame_start + 8 + format_bytes + pad_bytes;
    const next_va: u32 = next_locals_pos + locals_bytes;
    if (next_va > stack_len) {
        trap_code = ERR_STACK_OVERFLOW;
        return;
    }

    writeU32BEBuf(&stack_buf, frame_start, next_va - frame_start);
    writeU32BEBuf(&stack_buf, frame_start + 4, next_locals_pos - frame_start);
    var p: usize = frame_start + 8;
    var si: usize = 0;
    while (si < spec_len) : (si += 1) {
        stack_buf[p] = spec_types[si];
        stack_buf[p + 1] = spec_counts[si];
        p += 2;
    }
    stack_buf[p] = 0;
    stack_buf[p + 1] = 0;
    if (locals_bytes > 0) {
        @memset(stack_buf[next_locals_pos..next_va], 0);
    }

    fp = frame_start;
    locals_pos = next_locals_pos;
    va = next_va;
    sp = next_va;
    pc = cursor;
    call_depth += 1;

    if (func_type == 0xc1) {
        var i: usize = 0;
        while (i < args.len and @as(u32, @intCast(i)) * 4 < locals_bytes) : (i += 1) {
            writeU32BEBuf(&stack_buf, next_locals_pos + i * 4, args[i]);
        }
    } else {
        var i: usize = args.len;
        while (i > 0) {
            i -= 1;
            pushStk32(args[i]);
            if (trap_code != ERR_NONE) return;
        }
        pushStk32(@intCast(args.len));
    }
}

fn doCall(func_addr: u32, args: []const u32, dest_type: u32, dest_addr: u32) void {
    if (func_addr == 0) {
        storeValue(dest_type, dest_addr, 0);
        return;
    }
    pushCallStub(dest_type, dest_addr, pc, fp);
    if (trap_code != ERR_NONE) return;
    enterFunction(func_addr, args);
}

fn doReturn(ret_val: u32) void {
    if (call_depth <= 1) {
        halted = 1;
        return;
    }
    if (fp < 16 or fp > stack_len or (fp & 3) != 0) {
        trap_code = ERR_STACK_UNDERFLOW;
        return;
    }
    const stub_pos = fp - 16;
    const dest_type = readU32BEBuf(&stack_buf, stub_pos);
    const dest_addr = readU32BEBuf(&stack_buf, stub_pos + 4);
    const old_pc = readU32BEBuf(&stack_buf, stub_pos + 8);
    const old_fp = readU32BEBuf(&stack_buf, stub_pos + 12);
    if ((old_fp & 3) != 0 or old_fp + 8 > stub_pos) {
        trap_code = ERR_STACK_UNDERFLOW;
        return;
    }
    const old_frame_len = readU32BEBuf(&stack_buf, old_fp);
    const old_locals_rel = readU32BEBuf(&stack_buf, old_fp + 4);
    if ((old_frame_len & 3) != 0 or
        (old_locals_rel & 3) != 0 or
        old_locals_rel < 8 or
        old_frame_len < old_locals_rel or
        old_fp + old_frame_len > stub_pos)
    {
        trap_code = ERR_STACK_UNDERFLOW;
        return;
    }

    sp = stub_pos;
    fp = old_fp;
    locals_pos = old_fp + old_locals_rel;
    va = old_fp + old_frame_len;
    pc = old_pc;
    call_depth -= 1;

    storeValue(dest_type, dest_addr, ret_val);
}

// ---------------- Operand Modes & Branching ----------------

const StoreTarget = struct {
    dest_type: u32,
    dest_addr: u32,
};

fn readModes(count: usize, out: *[6]u8) void {
    const num_bytes = (count + 1) / 2;
    var i: usize = 0;
    var idx: usize = 0;
    while (i < num_bytes) : (i += 1) {
        const b = readMem8(pc);
        pc += 1;
        out[idx] = b & 0x0f;
        idx += 1;
        if (idx < count) {
            out[idx] = (b >> 4) & 0x0f;
            idx += 1;
        }
    }
}

fn loadOperand(mode: u8) u32 {
    switch (mode) {
        0 => return 0,
        1 => {
            const b = readMem8(pc);
            pc += 1;
            const s: i8 = @bitCast(b);
            return @bitCast(@as(i32, s));
        },
        2 => {
            const w = readMem16(pc);
            pc += 2;
            const s: i16 = @bitCast(w);
            return @bitCast(@as(i32, s));
        },
        3 => {
            const v = readMem32(pc);
            pc += 4;
            return v;
        },
        5 => {
            const a = readMem8(pc);
            pc += 1;
            return readMem32(a);
        },
        6 => {
            const a = readMem16(pc);
            pc += 2;
            return readMem32(a);
        },
        7 => {
            const a = readMem32(pc);
            pc += 4;
            return readMem32(a);
        },
        8 => return popStk32(),
        9 => {
            const o = readMem8(pc);
            pc += 1;
            return readLocal32(o);
        },
        10 => {
            const o = readMem16(pc);
            pc += 2;
            return readLocal32(o);
        },
        11 => {
            const o = readMem32(pc);
            pc += 4;
            return readLocal32(o);
        },
        13 => {
            const o = readMem8(pc);
            pc += 1;
            return readMem32(ram_start +% o);
        },
        14 => {
            const o = readMem16(pc);
            pc += 2;
            return readMem32(ram_start +% o);
        },
        15 => {
            const o = readMem32(pc);
            pc += 4;
            return readMem32(ram_start +% o);
        },
        else => {
            trap_code = ERR_INVALID_ADDR_MODE;
            return 0;
        },
    }
}

fn decodeStoreOperand(mode: u8) StoreTarget {
    switch (mode) {
        0 => return .{ .dest_type = 0, .dest_addr = 0 },
        5 => {
            const a = readMem8(pc);
            pc += 1;
            return .{ .dest_type = 1, .dest_addr = a };
        },
        6 => {
            const a = readMem16(pc);
            pc += 2;
            return .{ .dest_type = 1, .dest_addr = a };
        },
        7 => {
            const a = readMem32(pc);
            pc += 4;
            return .{ .dest_type = 1, .dest_addr = a };
        },
        8 => return .{ .dest_type = 3, .dest_addr = 0 },
        9 => {
            const o = readMem8(pc);
            pc += 1;
            return .{ .dest_type = 2, .dest_addr = o };
        },
        10 => {
            const o = readMem16(pc);
            pc += 2;
            return .{ .dest_type = 2, .dest_addr = o };
        },
        11 => {
            const o = readMem32(pc);
            pc += 4;
            return .{ .dest_type = 2, .dest_addr = o };
        },
        13 => {
            const o = readMem8(pc);
            pc += 1;
            return .{ .dest_type = 1, .dest_addr = ram_start +% o };
        },
        14 => {
            const o = readMem16(pc);
            pc += 2;
            return .{ .dest_type = 1, .dest_addr = ram_start +% o };
        },
        15 => {
            const o = readMem32(pc);
            pc += 4;
            return .{ .dest_type = 1, .dest_addr = ram_start +% o };
        },
        else => {
            trap_code = ERR_INVALID_STORE_MODE;
            return .{ .dest_type = 0, .dest_addr = 0 };
        },
    }
}

fn doBranch(offset: u32) void {
    const off: i32 = @bitCast(offset);
    if (off == 0) {
        doReturn(0);
    } else if (off == 1) {
        doReturn(1);
    } else {
        const next_pc: i32 = @as(i32, @bitCast(pc)) +% off -% 2;
        pc = @bitCast(next_pc);
    }
}

// ---------------- Mediated Glk Subset & Default-Deny ----------------

fn recordGlkDenial(selector: u32) void {
    glk_denials_total += 1;
    var i: usize = 0;
    while (i < glk_denials_unique) : (i += 1) {
        if (glk_denials_buf[i].selector == selector) {
            glk_denials_buf[i].count += 1;
            return;
        }
    }
    if (glk_denials_unique < MAX_GLK_DENIALS) {
        glk_denials_buf[glk_denials_unique] = .{ .selector = selector, .count = 1 };
        glk_denials_unique += 1;
    }
}

fn handleGlk(selector: u32, args: []const u32) u32 {
    switch (selector) {
        0x0001 => { // glk_exit
            halted = 1;
            return 0;
        },
        0x0004 => return 0, // glk_gestalt
        0x0023 => { // glk_window_open
            if (windows_len >= MAX_WINDOWS) return 0;
            const wid = next_win_id;
            next_win_id += 1;
            windows_buf[windows_len] = wid;
            windows_len += 1;
            return wid;
        },
        0x002f => { // glk_set_window
            active_win = if (args.len > 0) args[0] else 0;
            return 0;
        },
        0x002c => return if (args.len > 0) args[0] else 0, // glk_window_get_stream
        0x0047 => { // glk_stream_set_current
            active_stream = if (args.len > 0) args[0] else 0;
            return 0;
        },
        0x0048 => return active_stream, // glk_stream_get_current
        0x0080, 0x0081 => { // glk_put_char / glk_put_char_stream
            const raw = if (selector == 0x0080)
                (if (args.len > 0) args[0] else 0)
            else
                (if (args.len > 1) args[1] else 0);
            const ch: u8 = @truncate(raw);
            if (ch == 10 or ch == 13) appendByte('\n') else if (ch >= 32 and ch <= 126) appendByte(ch);
            return 0;
        },
        0x0082, 0x0083 => { // glk_put_string / glk_put_string_stream
            const addr = if (selector == 0x0082)
                (if (args.len > 0) args[0] else 0)
            else
                (if (args.len > 1) args[1] else 0);
            const tag = readMem8(addr);
            if (tag == 0xe0) appendCString(addr +% 1) else appendCString(addr);
            return 0;
        },
        0x0084, 0x0085 => { // glk_put_buffer / glk_put_buffer_stream
            const addr = if (selector == 0x0084)
                (if (args.len > 0) args[0] else 0)
            else
                (if (args.len > 1) args[1] else 0);
            const raw_len = if (selector == 0x0084)
                (if (args.len > 1) args[1] else 0)
            else
                (if (args.len > 2) args[2] else 0);
            const n = @min(4096, raw_len);
            var i: u32 = 0;
            while (i < n and addr +% i < mem_len) : (i += 1) {
                const b = mem_buf[addr +% i];
                if (b == 10 or b == 13) appendByte('\n') else if (b >= 32 and b <= 126) appendByte(b);
            }
            return 0;
        },
        0x00d0 => { // glk_request_line_event(win, buf, maxlen, initlen)
            has_line_request = 1;
            line_req_win = if (args.len > 0) args[0] else 0;
            line_req_buf_addr = if (args.len > 1) args[1] else 0;
            line_req_max_len = if (args.len > 2) args[2] else 0;
            return 0;
        },
        0x00c0 => { // glk_select(eventStructAddr)
            waiting_for_input = 1;
            pending_select_addr = if (args.len > 0) args[0] else 0;
            return 0;
        },
        else => {
            recordGlkDenial(selector);
            return 0;
        },
    }
}

// ---------------- Instruction Decoding & Execution ----------------

fn decodeOpcode() u32 {
    const b0: u32 = readMem8(pc);
    pc += 1;
    if (b0 < 0x80) return b0;
    if (b0 < 0xc0) {
        const b1: u32 = readMem8(pc);
        pc += 1;
        return ((b0 & 0x3f) << 8) | b1;
    }
    const b1: u32 = readMem8(pc);
    const b2: u32 = readMem8(pc + 1);
    const b3: u32 = readMem8(pc + 2);
    pc += 3;
    return ((b0 & 0x3f) << 24) | (b1 << 16) | (b2 << 8) | b3;
}

fn executeOneInstruction() bool {
    if (halted != 0 or waiting_for_input != 0) return false;
    const op = decodeOpcode();
    cycles += 1;
    fuel_used += 1;

    var m: [6]u8 = undefined;

    switch (op) {
        0x00 => {}, // nop
        0x10, 0x11, 0x12, 0x13, 0x14, 0x18, 0x19, 0x1a, 0x1c, 0x1d, 0x1e => {
            readModes(3, &m);
            const a = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const b = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const dst = decodeStoreOperand(m[2]);
            if (trap_code != ERR_NONE) return true;
            const sa: i32 = @bitCast(a);
            const sb: i32 = @bitCast(b);
            var r: u32 = 0;
            switch (op) {
                0x10 => r = a +% b,
                0x11 => r = a -% b,
                0x12 => r = @bitCast(sa *% sb),
                0x13 => {
                    if (sb == 0) {
                        r = 0;
                    } else {
                        const q: i64 = @divTrunc(@as(i64, sa), @as(i64, sb));
                        r = @truncate(@as(u64, @bitCast(q)));
                    }
                },
                0x14 => {
                    if (sb == 0) {
                        r = 0;
                    } else {
                        const rem_v: i64 = @rem(@as(i64, sa), @as(i64, sb));
                        r = @truncate(@as(u64, @bitCast(rem_v)));
                    }
                },
                0x18 => r = a & b,
                0x19 => r = a | b,
                0x1a => r = a ^ b,
                0x1c => r = if (b >= 32) 0 else (a << @as(u5, @truncate(b))),
                0x1d => r = if (b >= 32) (if (sa < 0) 0xffffffff else 0) else @bitCast(sa >> @as(u5, @truncate(b))),
                0x1e => r = if (b >= 32) 0 else (a >> @as(u5, @truncate(b))),
                else => {},
            }
            storeValue(dst.dest_type, dst.dest_addr, r);
        },
        0x15, 0x1b => { // neg, bitnot
            readModes(2, &m);
            const a = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const dst = decodeStoreOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const r: u32 = if (op == 0x15) (0 -% a) else (~a);
            storeValue(dst.dest_type, dst.dest_addr, r);
        },
        0x20 => { // jump
            readModes(1, &m);
            const off = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            doBranch(off);
        },
        0x22, 0x23 => { // jz, jnz
            readModes(2, &m);
            const a = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const off = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            if ((op == 0x22 and a == 0) or (op == 0x23 and a != 0)) {
                doBranch(off);
            }
        },
        0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d => {
            readModes(3, &m);
            const a = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const b = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const off = loadOperand(m[2]);
            if (trap_code != ERR_NONE) return true;
            const sa: i32 = @bitCast(a);
            const sb: i32 = @bitCast(b);
            const cond = switch (op) {
                0x24 => a == b,
                0x25 => a != b,
                0x26 => sa < sb,
                0x27 => sa >= sb,
                0x28 => sa > sb,
                0x29 => sa <= sb,
                0x2a => a < b,
                0x2b => a >= b,
                0x2c => a > b,
                0x2d => a <= b,
                else => false,
            };
            if (cond) doBranch(off);
        },
        0x30 => { // call L1 L2 S1
            readModes(3, &m);
            const addr = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const argc = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const dst = decodeStoreOperand(m[2]);
            if (trap_code != ERR_NONE) return true;
            if (argc > MAX_ARGC) {
                trap_code = ERR_INVALID_ARGC;
                return true;
            }
            if (sp < va + argc * 4) {
                trap_code = ERR_STACK_UNDERFLOW;
                return true;
            }
            var i: usize = 0;
            while (i < argc) : (i += 1) {
                call_args_scratch[i] = popStk32();
            }
            doCall(addr, call_args_scratch[0..argc], dst.dest_type, dst.dest_addr);
        },
        0x31 => { // return L1
            readModes(1, &m);
            const rv = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            doReturn(rv);
        },
        0x40, 0x41, 0x42, 0x44, 0x45 => { // copy, copys, copyb, sexs, sexb
            readModes(2, &m);
            const a = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const dst = decodeStoreOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const r: u32 = switch (op) {
                0x40 => a,
                0x41 => a & 0xffff,
                0x42 => a & 0xff,
                0x44 => @bitCast(@as(i32, @as(i16, @bitCast(@as(u16, @truncate(a)))))),
                0x45 => @bitCast(@as(i32, @as(i8, @bitCast(@as(u8, @truncate(a)))))),
                else => a,
            };
            storeValue(dst.dest_type, dst.dest_addr, r);
        },
        0x48, 0x49, 0x4a, 0x4b => { // aload, aloads, aloadb, aloadbit
            readModes(3, &m);
            const base = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const idx_raw = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const dst = decodeStoreOperand(m[2]);
            if (trap_code != ERR_NONE) return true;
            const idx: i32 = @bitCast(idx_raw);
            var r: u32 = 0;
            switch (op) {
                0x48 => r = readMem32(base +% (idx_raw *% 4)),
                0x49 => r = readMem16(base +% (idx_raw *% 2)),
                0x4a => r = readMem8(base +% idx_raw),
                0x4b => {
                    const byte_off: i32 = @divFloor(idx, 8);
                    const bit: u3 = @intCast(@mod(idx, 8));
                    const byte_addr: u32 = base +% @as(u32, @bitCast(byte_off));
                    r = (readMem8(byte_addr) >> bit) & 1;
                },
                else => {},
            }
            storeValue(dst.dest_type, dst.dest_addr, r);
        },
        0x4c, 0x4d, 0x4e, 0x4f => { // astore, astores, astoreb, astorebit
            readModes(3, &m);
            const base = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const idx_raw = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const val = loadOperand(m[2]);
            if (trap_code != ERR_NONE) return true;
            const idx: i32 = @bitCast(idx_raw);
            switch (op) {
                0x4c => writeMem32(base +% (idx_raw *% 4), val),
                0x4d => writeMem16(base +% (idx_raw *% 2), @truncate(val)),
                0x4e => writeMem8(base +% idx_raw, @truncate(val)),
                0x4f => {
                    const byte_off: i32 = @divFloor(idx, 8);
                    const bit: u3 = @intCast(@mod(idx, 8));
                    const byte_addr: u32 = base +% @as(u32, @bitCast(byte_off));
                    const cur = readMem8(byte_addr);
                    const mask: u8 = @as(u8, 1) << bit;
                    writeMem8(byte_addr, if (val != 0) (cur | mask) else (cur & ~mask));
                },
                else => {},
            }
        },
        0x50 => { // stkcount S1
            readModes(1, &m);
            const dst = decodeStoreOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            storeValue(dst.dest_type, dst.dest_addr, (sp - va) / 4);
        },
        0x70 => { // streamchar L1
            readModes(1, &m);
            const ch: u8 = @truncate(loadOperand(m[0]));
            if (trap_code != ERR_NONE) return true;
            if (ch == 10 or ch == 13) appendByte('\n') else if (ch >= 32 and ch <= 126) appendByte(ch);
        },
        0x71 => { // streamnum L1
            readModes(1, &m);
            const v = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            appendSignedI32(@bitCast(v));
        },
        0x72 => { // streamstr L1
            readModes(1, &m);
            const addr = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            streamStringAt(addr);
        },
        0x73 => { // streamunichar L1
            readModes(1, &m);
            const cp = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            if (cp == 10 or cp == 13) appendByte('\n') else if (cp >= 32 and cp <= 0x10ffff) appendCodePoint(cp);
        },
        0x100 => { // gestalt L1 L2 S1
            readModes(3, &m);
            const sel = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            _ = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const dst = decodeStoreOperand(m[2]);
            if (trap_code != ERR_NONE) return true;
            const r: u32 = switch (sel) {
                0 => 0x00030103,
                1 => 0x00010000,
                2 => 1,
                5 => 1,
                else => 0,
            };
            storeValue(dst.dest_type, dst.dest_addr, r);
        },
        0x102 => { // getmemsize S1
            readModes(1, &m);
            const dst = decodeStoreOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            storeValue(dst.dest_type, dst.dest_addr, mem_len);
        },
        0x103 => { // setmemsize L1 S1
            readModes(2, &m);
            const next_size = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const dst = decodeStoreOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            if (next_size >= ext_start and next_size <= MAX_MEM_BYTES and (next_size & 0xff) == 0) {
                if (next_size > mem_len) {
                    @memset(mem_buf[mem_len..next_size], 0);
                }
                mem_len = next_size;
                storeValue(dst.dest_type, dst.dest_addr, 0);
            } else {
                storeValue(dst.dest_type, dst.dest_addr, 1);
            }
        },
        0x104 => { // jumpabs L1
            readModes(1, &m);
            const next_pc = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            pc = next_pc;
        },
        0x120 => halted = 1, // quit
        0x130 => { // glk L1 L2 S1
            readModes(3, &m);
            const selector = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const argc = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            const dst = decodeStoreOperand(m[2]);
            if (trap_code != ERR_NONE) return true;
            if (argc > MAX_ARGC) {
                trap_code = ERR_INVALID_ARGC;
                return true;
            }
            if (sp < va + argc * 4) {
                trap_code = ERR_STACK_UNDERFLOW;
                return true;
            }
            var i: usize = 0;
            while (i < argc) : (i += 1) {
                call_args_scratch[i] = popStk32();
            }
            const r = handleGlk(selector, call_args_scratch[0..argc]);
            storeValue(dst.dest_type, dst.dest_addr, r);
        },
        0x148 => { // getiosys S1 S2
            readModes(2, &m);
            const d1 = decodeStoreOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const d2 = decodeStoreOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            storeValue(d1.dest_type, d1.dest_addr, iosys_mode);
            if (trap_code != ERR_NONE) return true;
            storeValue(d2.dest_type, d2.dest_addr, iosys_rock);
        },
        0x149 => { // setiosys L1 L2
            readModes(2, &m);
            const mode_v = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            const rock_v = loadOperand(m[1]);
            if (trap_code != ERR_NONE) return true;
            iosys_mode = mode_v;
            iosys_rock = rock_v;
        },
        0x160, 0x161, 0x162, 0x163 => { // callf / callfi / callfii / callfiii
            const argc: usize = op - 0x160;
            readModes(argc + 2, &m);
            const addr = loadOperand(m[0]);
            if (trap_code != ERR_NONE) return true;
            var args_arr: [3]u32 = undefined;
            var i: usize = 0;
            while (i < argc) : (i += 1) {
                args_arr[i] = loadOperand(m[1 + i]);
                if (trap_code != ERR_NONE) return true;
            }
            const dst = decodeStoreOperand(m[1 + argc]);
            if (trap_code != ERR_NONE) return true;
            doCall(addr, args_arr[0..argc], dst.dest_type, dst.dest_addr);
        },
        else => {
            trap_code = ERR_UNIMPLEMENTED_OPCODE;
        },
    }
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

// ---------------- 5x7 Text Preview Renderer (44 glyphs, #111827 / #d1fae5) ----------------

fn glyphForChar(ch_in: u8) ?[7]u8 {
    const ch: u8 = if (ch_in >= 'a' and ch_in <= 'z') ch_in - 32 else ch_in;
    return switch (ch) {
        ' ' => .{ 0, 0, 0, 0, 0, 0, 0 },
        '!' => .{ 4, 4, 4, 4, 4, 0, 4 },
        ',' => .{ 0, 0, 0, 0, 4, 4, 8 },
        '-' => .{ 0, 0, 0, 31, 0, 0, 0 },
        '.' => .{ 0, 0, 0, 0, 0, 12, 12 },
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
    var p: usize = 0;
    while (p < FB_BYTES) : (p += 4) {
        fb_buf[p] = 0x11;
        fb_buf[p + 1] = 0x18;
        fb_buf[p + 2] = 0x27;
        fb_buf[p + 3] = 0xff;
    }

    const cols: usize = (PREVIEW_WIDTH - 8) / 6; // 52
    const rows: usize = (PREVIEW_HEIGHT - 8) / 9; // 21
    var ring: [21]LineSlice = undefined;
    var total_lines: usize = 0;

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
                const py = y0 + gy;
                if (py >= PREVIEW_HEIGHT) break;
                const row_bits = glyph[gy];
                var gx: usize = 0;
                while (gx < 5) : (gx += 1) {
                    const shift: u3 = @intCast(4 - gx);
                    if (((row_bits >> shift) & 1) != 0) {
                        const px = x0 + gx;
                        if (px >= PREVIEW_WIDTH) continue;
                        const idx = (py * PREVIEW_WIDTH + px) * 4;
                        fb_buf[idx] = 0xd1;
                        fb_buf[idx + 1] = 0xfa;
                        fb_buf[idx + 2] = 0xe5;
                        fb_buf[idx + 3] = 0xff;
                    }
                }
            }
        }
    }
    preview_dirty = 0;
}

// ---------------- Initialization from Pinned ROM ----------------

fn initLiveFromPinned() i32 {
    mem_len = init_end_mem;
    const copy_len = @min(story_len, init_end_mem);
    @memcpy(mem_buf[0..copy_len], rom_buf[story_offset .. story_offset + copy_len]);
    if (copy_len < init_end_mem) {
        @memset(mem_buf[copy_len..init_end_mem], 0);
    }
    @memset(stack_buf[0..stack_len], 0);

    sp = 0;
    fp = 0;
    locals_pos = 0;
    va = 0;
    pc = start_func;
    call_depth = 0;
    iosys_mode = 2;
    iosys_rock = 0;
    next_win_id = 1;
    windows_len = 0;
    active_win = 0;
    active_stream = 0;
    has_line_request = 0;
    line_req_win = 0;
    line_req_buf_addr = 0;
    line_req_max_len = 0;
    pending_select_addr = 0;
    waiting_for_input = 0;
    halted = 0;
    text_out_len = 0;
    glk_denials_total = 0;
    glk_denials_unique = 0;
    frame_count = 0;
    cycles = 0;
    fuel_used = 0;
    frame_dirty = 1;
    preview_dirty = 1;
    last_error = ERR_NONE;
    trap_code = ERR_NONE;

    enterFunction(start_func, &[_]u32{});
    if (trap_code != ERR_NONE) {
        last_error = trap_code;
        return -@as(i32, @intCast(trap_code));
    }
    return 0;
}

// ---------------- Exported Canonical ABI ----------------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn glulx_reset() void {
    if (loaded != 0 and raw_rom_len >= 36) {
        _ = initLiveFromPinned();
    } else {
        loaded = 0;
        mem_len = 0;
        stack_len = 0;
        pc = 0;
        sp = 0;
        fp = 0;
        locals_pos = 0;
        va = 0;
        call_depth = 0;
        text_out_len = 0;
        windows_len = 0;
        glk_denials_total = 0;
        glk_denials_unique = 0;
        waiting_for_input = 0;
        halted = 0;
        frame_count = 0;
        cycles = 0;
        fuel_used = 0;
        frame_dirty = 0;
        preview_dirty = 1;
        last_error = ERR_NONE;
    }
}

export fn glulx_load_rom(len: u32) i32 {
    if (len > MAX_ROM_BYTES) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, @intCast(ERR_ROM_TOO_LARGE));
    }
    if (len < 12) {
        last_error = ERR_TRUNCATED_HEADER;
        return -@as(i32, @intCast(ERR_TRUNCATED_HEADER));
    }

    var s_off: u32 = 0;
    var s_len: u32 = len;
    var blorb_flag: u32 = 0;

    // Check Blorb FORM...IFRS container
    if (rom_buf[0] == 'F' and rom_buf[1] == 'O' and rom_buf[2] == 'R' and rom_buf[3] == 'M') {
        const declared_size = readU32BEBuf(&rom_buf, 4);
        if (declared_size < 4 or declared_size + 8 > len) {
            last_error = ERR_INVALID_BLORB;
            return -@as(i32, @intCast(ERR_INVALID_BLORB));
        }
        if (rom_buf[8] != 'I' or rom_buf[9] != 'F' or rom_buf[10] != 'R' or rom_buf[11] != 'S') {
            last_error = ERR_INVALID_BLORB;
            return -@as(i32, @intCast(ERR_INVALID_BLORB));
        }
        const end = declared_size + 8;
        var pos: u32 = 12;
        var chunks_seen: usize = 0;
        var found = false;
        while (pos + 8 <= end and chunks_seen < 1024) : (chunks_seen += 1) {
            const c_len = readU32BEBuf(&rom_buf, pos + 4);
            const data_start = pos + 8;
            const data_end: u64 = @as(u64, data_start) + @as(u64, c_len);
            if (data_end > end) {
                last_error = ERR_INVALID_BLORB;
                return -@as(i32, @intCast(ERR_INVALID_BLORB));
            }
            if (rom_buf[pos] == 'G' and rom_buf[pos + 1] == 'L' and rom_buf[pos + 2] == 'U' and rom_buf[pos + 3] == 'L') {
                if (c_len > MAX_ROM_BYTES) {
                    last_error = ERR_ROM_TOO_LARGE;
                    return -@as(i32, @intCast(ERR_ROM_TOO_LARGE));
                }
                s_off = data_start;
                s_len = c_len;
                blorb_flag = 1;
                found = true;
                break;
            }
            pos = @intCast(data_end + (c_len & 1));
        }
        if (!found) {
            last_error = ERR_MISSING_GLUL_CHUNK;
            return -@as(i32, @intCast(ERR_MISSING_GLUL_CHUNK));
        }
    }

    if (s_len < 36) {
        last_error = ERR_TRUNCATED_HEADER;
        return -@as(i32, @intCast(ERR_TRUNCATED_HEADER));
    }
    if (rom_buf[s_off] != 'G' or rom_buf[s_off + 1] != 'l' or rom_buf[s_off + 2] != 'u' or rom_buf[s_off + 3] != 'l') {
        last_error = ERR_BAD_MAGIC;
        return -@as(i32, @intCast(ERR_BAD_MAGIC));
    }
    const ver = readU32BEBuf(&rom_buf, s_off + 4);
    const major = ver >> 16;
    if (major != 2 and major != 3) {
        last_error = ERR_UNSUPPORTED_VERSION;
        return -@as(i32, @intCast(ERR_UNSUPPORTED_VERSION));
    }

    const r_start = readU32BEBuf(&rom_buf, s_off + 8);
    const e_start = readU32BEBuf(&rom_buf, s_off + 12);
    const e_mem = readU32BEBuf(&rom_buf, s_off + 16);
    const s_size = readU32BEBuf(&rom_buf, s_off + 20);
    const s_func = readU32BEBuf(&rom_buf, s_off + 24);

    if (r_start < 256 or (r_start & 0xff) != 0 or
        e_start < r_start or (e_start & 0xff) != 0 or e_start > s_len or
        e_mem < e_start or (e_mem & 0xff) != 0 or e_mem > MAX_MEM_BYTES or
        s_size < 256 or (s_size & 0xff) != 0 or s_size > MAX_STACK_BYTES or
        s_func < 36 or s_func >= s_len)
    {
        last_error = ERR_INVALID_BOUNDS;
        return -@as(i32, @intCast(ERR_INVALID_BOUNDS));
    }

    raw_rom_len = len;
    story_offset = s_off;
    story_len = s_len;
    is_blorb = blorb_flag;
    glulx_version = ver;
    ram_start = r_start;
    ext_start = e_start;
    init_end_mem = e_mem;
    stack_len = s_size;
    start_func = s_func;

    const rc = initLiveFromPinned();
    if (rc != 0) {
        loaded = 0;
        return rc;
    }
    loaded = 1;
    return 0;
}

export fn glulx_step_instruction() i32 {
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

export fn glulx_run_frame(max_fuel: u32) i32 {
    return runUntilPauseInternal(max_fuel);
}

export fn glulx_set_input(_: u32) void {}

export fn glulx_send_text(len: u32, max_fuel: u32) i32 {
    if (loaded == 0) return -@as(i32, @intCast(ERR_NOT_LOADED));
    if (waiting_for_input == 0) return -@as(i32, @intCast(ERR_NOT_WAITING));

    const capped: u32 = @min(len, MAX_INPUT_LINE_CHARS);
    if (has_line_request != 0) {
        var written: u32 = 0;
        if (line_req_buf_addr < mem_len) {
            const avail = mem_len - line_req_buf_addr;
            written = @min(capped, @min(line_req_max_len, avail));
            var i: u32 = 0;
            while (i < written) : (i += 1) {
                writeMem8(line_req_buf_addr + i, text_in_buf[i]);
            }
        }
        if (pending_select_addr != 0) {
            writeMem32(pending_select_addr, 3); // evtype_LineInput
            writeMem32(pending_select_addr + 4, line_req_win);
            writeMem32(pending_select_addr + 8, written);
            writeMem32(pending_select_addr + 12, 0);
        }
        has_line_request = 0;
    }
    appendBytes(text_in_buf[0..capped]);
    appendByte('\n');
    pending_select_addr = 0;
    waiting_for_input = 0;
    return runUntilPauseInternal(max_fuel);
}

export fn glulx_render_preview() void {
    if (preview_dirty != 0) {
        renderTextPreviewInternal();
    }
}

export fn glulx_get_fb_ptr() u32 {
    if (preview_dirty != 0) {
        renderTextPreviewInternal();
    }
    return @intFromPtr(&fb_buf);
}

export fn glulx_get_fb_len() u32 {
    return FB_BYTES;
}

export fn glulx_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}

export fn glulx_get_rom_cap() u32 {
    return MAX_ROM_BYTES;
}

export fn glulx_get_mem_ptr() u32 {
    return @intFromPtr(&mem_buf);
}

export fn glulx_get_mem_len() u32 {
    return mem_len;
}

export fn glulx_get_stack_ptr() u32 {
    return @intFromPtr(&stack_buf);
}

export fn glulx_get_stack_len() u32 {
    return stack_len;
}

export fn glulx_get_text_out_ptr() u32 {
    return @intFromPtr(&text_out_buf);
}

export fn glulx_get_text_out_len() u32 {
    return text_out_len;
}

export fn glulx_get_text_in_ptr() u32 {
    return @intFromPtr(&text_in_buf);
}

export fn glulx_get_text_in_cap() u32 {
    return MAX_INPUT_LINE_CHARS;
}

export fn glulx_get_glk_denials_ptr() u32 {
    return @intFromPtr(&glk_denials_buf);
}

export fn glulx_get_glk_denials_count() u32 {
    return glk_denials_unique;
}

export fn glulx_get_glk_denials_total() u32 {
    return glk_denials_total;
}

export fn glulx_get_windows_count() u32 {
    return windows_len;
}

export fn glulx_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}

export fn glulx_get_state_len() u32 {
    if (loaded == 0) return 0;
    return STATE_HEADER_LEN + windows_len * 4 + mem_len + stack_len + text_out_len;
}

export fn glulx_save_state() u32 {
    if (loaded == 0) return 0;
    const total_len = glulx_get_state_len();
    if (total_len > STATE_CAP) return 0;

    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    state_buf[0] = 'G';
    state_buf[1] = 'L';
    state_buf[2] = 'X';
    state_buf[3] = '1';
    writeU32LE(&state_buf, 4, STATE_VERSION);
    writeU32LE(&state_buf, 8, mem_len);
    writeU32LE(&state_buf, 12, stack_len);
    writeU32LE(&state_buf, 16, sp);
    writeU32LE(&state_buf, 20, fp);
    writeU32LE(&state_buf, 24, locals_pos);
    writeU32LE(&state_buf, 28, va);
    writeU32LE(&state_buf, 32, pc);
    writeU32LE(&state_buf, 36, call_depth);
    writeU32LE(&state_buf, 40, iosys_mode);
    writeU32LE(&state_buf, 44, iosys_rock);
    writeU32LE(&state_buf, 48, next_win_id);
    writeU32LE(&state_buf, 52, windows_len);
    writeU32LE(&state_buf, 56, active_win);
    writeU32LE(&state_buf, 60, active_stream);
    writeU32LE(&state_buf, 64, pending_select_addr);
    const flags: u32 = (waiting_for_input & 1) | ((halted & 1) << 1) | ((has_line_request & 1) << 2);
    writeU32LE(&state_buf, 68, flags);
    writeU32LE(&state_buf, 72, line_req_win);
    writeU32LE(&state_buf, 76, line_req_buf_addr);
    writeU32LE(&state_buf, 80, line_req_max_len);
    writeU32LE(&state_buf, 84, frame_count);
    writeU32LE(&state_buf, 88, @truncate(cycles));
    writeU32LE(&state_buf, 92, @truncate(cycles >> 32));
    writeU32LE(&state_buf, 96, fuel_used);
    writeU32LE(&state_buf, 100, text_out_len);

    var off: usize = STATE_HEADER_LEN;
    var i: usize = 0;
    while (i < windows_len) : (i += 1) {
        writeU32LE(&state_buf, off, windows_buf[i]);
        off += 4;
    }
    @memcpy(state_buf[off .. off + mem_len], mem_buf[0..mem_len]);
    off += mem_len;
    @memcpy(state_buf[off .. off + stack_len], stack_buf[0..stack_len]);
    off += stack_len;
    if (text_out_len > 0) {
        @memcpy(state_buf[off .. off + text_out_len], text_out_buf[0..text_out_len]);
        off += text_out_len;
    }
    return @intCast(off);
}

export fn glulx_load_state(len: u32) i32 {
    if (loaded == 0) return -@as(i32, @intCast(ERR_NOT_LOADED));
    if (len < STATE_HEADER_LEN or len > STATE_CAP) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    if (state_buf[0] != 'G' or state_buf[1] != 'L' or state_buf[2] != 'X' or state_buf[3] != '1') {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    const sv = readU32LE(&state_buf, 4);
    const next_mem_len = readU32LE(&state_buf, 8);
    const next_stack_len = readU32LE(&state_buf, 12);
    const next_sp = readU32LE(&state_buf, 16);
    const next_fp = readU32LE(&state_buf, 20);
    const next_lp = readU32LE(&state_buf, 24);
    const next_va = readU32LE(&state_buf, 28);
    const next_pc = readU32LE(&state_buf, 32);
    const next_cd = readU32LE(&state_buf, 36);
    const next_im = readU32LE(&state_buf, 40);
    const next_ir = readU32LE(&state_buf, 44);
    const next_nwid = readU32LE(&state_buf, 48);
    const next_wlen = readU32LE(&state_buf, 52);
    const next_awin = readU32LE(&state_buf, 56);
    const next_astr = readU32LE(&state_buf, 60);
    const next_psa = readU32LE(&state_buf, 64);
    const flags = readU32LE(&state_buf, 68);
    const next_lrw = readU32LE(&state_buf, 72);
    const next_lrb = readU32LE(&state_buf, 76);
    const next_lrm = readU32LE(&state_buf, 80);
    const next_fc = readU32LE(&state_buf, 84);
    const cyc_lo = readU32LE(&state_buf, 88);
    const cyc_hi = readU32LE(&state_buf, 92);
    const next_fuel = readU32LE(&state_buf, 96);
    const next_tol = readU32LE(&state_buf, 100);

    if (sv != STATE_VERSION) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    if (next_mem_len < ext_start or next_mem_len > MAX_MEM_BYTES or (next_mem_len & 0xff) != 0 or next_stack_len != stack_len) {
        return -@as(i32, @intCast(ERR_BAD_STATE_SIZE));
    }
    if (next_wlen > MAX_WINDOWS or next_tol > MAX_OUTPUT_BYTES or (flags & ~@as(u32, 7)) != 0) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }
    const expected_len: u64 = @as(u64, STATE_HEADER_LEN) + @as(u64, next_wlen) * 4 +
        @as(u64, next_mem_len) + @as(u64, next_stack_len) + @as(u64, next_tol);
    if (expected_len != len) {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }

    const next_hlr = (flags >> 2) & 1;
    if (next_pc >= next_mem_len or
        next_fp > next_stack_len or (next_fp & 3) != 0 or
        (next_cd >= 2 and next_fp < 16) or
        next_lp < next_fp or next_lp > next_stack_len or (next_lp & 3) != 0 or
        next_va < next_lp or next_va > next_sp or (next_va & 3) != 0 or
        next_sp > next_stack_len or (next_sp & 3) != 0 or
        next_cd > MAX_CALL_DEPTH or
        next_nwid < 1 or
        next_psa > next_mem_len or
        (next_hlr != 0 and next_lrb > next_mem_len))
    {
        return -@as(i32, @intCast(ERR_BAD_STATE));
    }

    // All checks passed — commit atomically.
    var off: usize = STATE_HEADER_LEN;
    var i: usize = 0;
    while (i < next_wlen) : (i += 1) {
        windows_buf[i] = readU32LE(&state_buf, off);
        off += 4;
    }
    @memcpy(mem_buf[0..next_mem_len], state_buf[off .. off + next_mem_len]);
    off += next_mem_len;
    @memcpy(stack_buf[0..next_stack_len], state_buf[off .. off + next_stack_len]);
    off += next_stack_len;
    if (next_tol > 0) {
        @memcpy(text_out_buf[0..next_tol], state_buf[off .. off + next_tol]);
    }

    mem_len = next_mem_len;
    sp = next_sp;
    fp = next_fp;
    locals_pos = next_lp;
    va = next_va;
    pc = next_pc;
    call_depth = next_cd;
    iosys_mode = next_im;
    iosys_rock = next_ir;
    next_win_id = next_nwid;
    windows_len = next_wlen;
    active_win = next_awin;
    active_stream = next_astr;
    pending_select_addr = next_psa;
    waiting_for_input = flags & 1;
    halted = (flags >> 1) & 1;
    has_line_request = next_hlr;
    line_req_win = next_lrw;
    line_req_buf_addr = next_lrb;
    line_req_max_len = next_lrm;
    frame_count = next_fc;
    cycles = @as(u64, cyc_lo) | (@as(u64, cyc_hi) << 32);
    fuel_used = next_fuel;
    text_out_len = next_tol;
    frame_dirty = 1;
    preview_dirty = 1;
    last_error = ERR_NONE;
    return 0;
}

// ---------------- Diagnostics & Contract #4 Debugger Getters ----------------

export fn glulx_get_pc() u32 {
    return pc;
}

export fn glulx_get_sp() u32 {
    return sp;
}

export fn glulx_get_fp() u32 {
    return fp;
}

export fn glulx_get_va() u32 {
    return va;
}

export fn glulx_get_locals_pos() u32 {
    return locals_pos;
}

export fn glulx_get_call_depth() u32 {
    return call_depth;
}

export fn glulx_get_ram_start() u32 {
    return ram_start;
}

export fn glulx_get_iosys_mode() u32 {
    return iosys_mode;
}

export fn glulx_get_active_win() u32 {
    return active_win;
}

export fn glulx_read_byte(addr: u32) u32 {
    return readMem8(addr);
}

export fn glulx_get_cycles() u32 {
    return @truncate(cycles);
}

export fn glulx_get_cycles_hi() u32 {
    return @truncate(cycles >> 32);
}

export fn glulx_get_frame_count() u32 {
    return frame_count;
}

export fn glulx_get_fuel_used() u32 {
    return fuel_used;
}

export fn glulx_get_waiting_for_input() u32 {
    return waiting_for_input;
}

export fn glulx_get_halted() u32 {
    return halted;
}

export fn glulx_get_last_error() u32 {
    return last_error;
}

export fn glulx_get_frame_dirty() u32 {
    return frame_dirty;
}
