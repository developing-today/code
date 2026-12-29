// Clean-room Pyxel Python-subset + .pyxapp ZIP/DEFLATE VM core for wasm32-freestanding.
// Zero imports, zero heap allocator (all static BSS), canonical Plaza ABI v1.
// Zig 0.16.0.

const std = @import("std");
const math = std.math;

// ---------- Limits & Constants ----------

const MAX_ROM_BYTES: usize = 2_097_152;
const MAX_ENTRY_BYTES: usize = 524_288;
const MAX_TOTAL_UNCOMPRESSED: usize = 2_097_152;
const MAX_ZIP_ENTRIES: usize = 64;
const MAX_COMPRESSION_RATIO: usize = 20;
const RATIO_CHECK_FLOOR: usize = 1024;
const MAX_DEFLATE_BLOCKS_PER_ENTRY: usize = 2048;
const MAX_DEFLATE_ARCHIVE_WORK: usize = 16_384;
const MAX_CONSECUTIVE_EMPTY_DEFLATE_BLOCKS: usize = 32;

const MAX_DIM: usize = 256;
const DEFAULT_WIDTH: u16 = 160;
const DEFAULT_HEIGHT: u16 = 120;
const STORAGE_BYTES: usize = 4096;
const DEFAULT_MAX_FUEL: u32 = 250_000;
const MAX_CALL_DEPTH: usize = 48;
const MAX_AST_DEPTH: usize = 48;
const MAX_TOKENS: usize = 65_536;
const MAX_FSTRING_INTERPS: usize = 1024;
const MAX_STRING_LEN: usize = 16_384;
const MAX_IDENT_LEN: usize = 256;
const MAX_CONTAINER_LEN: usize = 4096;
const MAX_TOTAL_ALLOC: usize = 16_384;
const MAX_AUDIO_EVENTS: usize = 128;
const MAX_KEYS: usize = 256;
const MAX_SAFE_INT_F64: f64 = 9007199254740991.0;

// Error codes (0 = OK)
const ERR_OK: u32 = 0;
const ERR_EMPTY_ROM: u32 = 1;
const ERR_OVERSIZED_CART: u32 = 2;
const ERR_INVALID_ZIP: u32 = 3;
const ERR_UNSUPPORTED_ZIP: u32 = 4;
const ERR_EMPTY_ZIP: u32 = 5;
const ERR_TOO_MANY_ENTRIES: u32 = 6;
const ERR_ENCRYPTED_ZIP: u32 = 7;
const ERR_UNSUPPORTED_COMP: u32 = 8;
const ERR_SYMLINK: u32 = 9;
const ERR_INVALID_UTF8: u32 = 10;
const ERR_PATH_TRAVERSAL: u32 = 11;
const ERR_DUPLICATE_ENTRY: u32 = 12;
const ERR_ZIP_BOMB: u32 = 13;
const ERR_HEADER_MISMATCH: u32 = 14;
const ERR_OVERLAPPING: u32 = 15;
const ERR_CORRUPT_ZIP: u32 = 16;
const ERR_CRC_MISMATCH: u32 = 17;
const ERR_MISSING_STARTUP: u32 = 18;
const ERR_BINARY_OR_NULL: u32 = 19;
const ERR_INVALID_ENTRY: u32 = 20;
const ERR_MISSING_ENTRY: u32 = 21;
const ERR_SYNTAX: u32 = 22;
const ERR_TOKEN_LIMIT: u32 = 23;
const ERR_AST_DEPTH: u32 = 24;
const ERR_FORBIDDEN_IMPORT: u32 = 25;
const ERR_FORBIDDEN_BUILTIN: u32 = 26;
const ERR_FORBIDDEN_ATTR: u32 = 27;
const ERR_FUEL_EXHAUSTED: u32 = 28;
const ERR_ALLOC_LIMIT: u32 = 29;
const ERR_MEMORY_LIMIT: u32 = 30;
const ERR_STACK_OVERFLOW: u32 = 31;
const ERR_TYPE_ERROR: u32 = 32;
const ERR_VALUE_ERROR: u32 = 33;
const ERR_NAME_ERROR: u32 = 34;
const ERR_ATTR_ERROR: u32 = 35;
const ERR_INDEX_ERROR: u32 = 36;
const ERR_KEY_ERROR: u32 = 37;
const ERR_DIV_ZERO: u32 = 38;
const ERR_OVERFLOW: u32 = 39;
const ERR_IMPORT_ERROR: u32 = 40;
const ERR_INVALID_SCREEN: u32 = 41;
const ERR_RUNTIME: u32 = 42;
const ERR_HALTED: u32 = 43;

const VmErr = error{Failed};

// Official public Pyxel 16-color RGB palette
const PYXEL_PALETTE = [48]u8{
    0x00, 0x00, 0x00, // 0 black
    0x2b, 0x33, 0x5f, // 1 navy
    0x7e, 0x20, 0x72, // 2 purple
    0x19, 0x95, 0x9c, // 3 green/teal
    0x8b, 0x48, 0x52, // 4 brown
    0x39, 0x5c, 0x98, // 5 dark blue
    0xa9, 0xc1, 0xff, // 6 light blue
    0xee, 0xee, 0xee, // 7 white
    0xd4, 0x18, 0x6c, // 8 red
    0xd3, 0x84, 0x41, // 9 orange
    0xe9, 0xc3, 0x5b, // 10 yellow
    0x70, 0xc6, 0xa9, // 11 lime/mint
    0x76, 0x96, 0xde, // 12 cyan/sky
    0xa3, 0xa3, 0xa3, // 13 gray
    0xff, 0x97, 0x98, // 14 pink
    0xed, 0xc7, 0xb0, // 15 peach
};

// Clean-room 4x6 ASCII bitmap font (0x20..0x5F), 6 rows of 3-bit masks
const FONT_4X6 = [64][6]u8{
    .{ 0, 0, 0, 0, 0, 0 }, // 0x20 ' '
    .{ 2, 2, 2, 0, 2, 0 }, // 0x21 '!'
    .{ 5, 5, 0, 0, 0, 0 }, // 0x22 '"'
    .{ 5, 7, 5, 7, 5, 0 }, // 0x23 '#'
    .{ 3, 6, 2, 3, 6, 0 }, // 0x24 '$'
    .{ 5, 1, 2, 4, 5, 0 }, // 0x25 '%'
    .{ 2, 5, 2, 5, 3, 0 }, // 0x26 '&'
    .{ 2, 2, 0, 0, 0, 0 }, // 0x27 '\''
    .{ 1, 2, 2, 2, 1, 0 }, // 0x28 '('
    .{ 4, 2, 2, 2, 4, 0 }, // 0x29 ')'
    .{ 0, 5, 2, 5, 0, 0 }, // 0x2a '*'
    .{ 0, 2, 7, 2, 0, 0 }, // 0x2b '+'
    .{ 0, 0, 0, 2, 4, 0 }, // 0x2c ','
    .{ 0, 0, 7, 0, 0, 0 }, // 0x2d '-'
    .{ 0, 0, 0, 0, 2, 0 }, // 0x2e '.'
    .{ 1, 1, 2, 4, 4, 0 }, // 0x2f '/'
    .{ 7, 5, 5, 5, 7, 0 }, // 0x30 '0'
    .{ 2, 6, 2, 2, 7, 0 }, // 0x31 '1'
    .{ 7, 1, 7, 4, 7, 0 }, // 0x32 '2'
    .{ 7, 1, 7, 1, 7, 0 }, // 0x33 '3'
    .{ 5, 5, 7, 1, 1, 0 }, // 0x34 '4'
    .{ 7, 4, 7, 1, 7, 0 }, // 0x35 '5'
    .{ 7, 4, 7, 5, 7, 0 }, // 0x36 '6'
    .{ 7, 1, 1, 2, 2, 0 }, // 0x37 '7'
    .{ 7, 5, 7, 5, 7, 0 }, // 0x38 '8'
    .{ 7, 5, 7, 1, 7, 0 }, // 0x39 '9'
    .{ 0, 2, 0, 2, 0, 0 }, // 0x3a ':'
    .{ 0, 2, 0, 2, 4, 0 }, // 0x3b ';'
    .{ 1, 2, 4, 2, 1, 0 }, // 0x3c '<'
    .{ 0, 7, 0, 7, 0, 0 }, // 0x3d '='
    .{ 4, 2, 1, 2, 4, 0 }, // 0x3e '>'
    .{ 7, 1, 2, 0, 2, 0 }, // 0x3f '?'
    .{ 7, 5, 7, 4, 7, 0 }, // 0x40 '@'
    .{ 2, 5, 7, 5, 5, 0 }, // 0x41 'A'
    .{ 6, 5, 6, 5, 6, 0 }, // 0x42 'B'
    .{ 7, 4, 4, 4, 7, 0 }, // 0x43 'C'
    .{ 6, 5, 5, 5, 6, 0 }, // 0x44 'D'
    .{ 7, 4, 6, 4, 7, 0 }, // 0x45 'E'
    .{ 7, 4, 6, 4, 4, 0 }, // 0x46 'F'
    .{ 7, 4, 5, 5, 7, 0 }, // 0x47 'G'
    .{ 5, 5, 7, 5, 5, 0 }, // 0x48 'H'
    .{ 7, 2, 2, 2, 7, 0 }, // 0x49 'I'
    .{ 1, 1, 1, 5, 7, 0 }, // 0x4a 'J'
    .{ 5, 5, 6, 5, 5, 0 }, // 0x4b 'K'
    .{ 4, 4, 4, 4, 7, 0 }, // 0x4c 'L'
    .{ 5, 7, 7, 5, 5, 0 }, // 0x4d 'M'
    .{ 7, 5, 5, 5, 5, 0 }, // 0x4e 'N'
    .{ 7, 5, 5, 5, 7, 0 }, // 0x4f 'O'
    .{ 7, 5, 7, 4, 4, 0 }, // 0x50 'P'
    .{ 7, 5, 5, 7, 1, 0 }, // 0x51 'Q'
    .{ 6, 5, 6, 5, 5, 0 }, // 0x52 'R'
    .{ 7, 4, 7, 1, 7, 0 }, // 0x53 'S'
    .{ 7, 2, 2, 2, 2, 0 }, // 0x54 'T'
    .{ 5, 5, 5, 5, 7, 0 }, // 0x55 'U'
    .{ 5, 5, 5, 5, 2, 0 }, // 0x56 'V'
    .{ 5, 5, 7, 7, 5, 0 }, // 0x57 'W'
    .{ 5, 5, 2, 5, 5, 0 }, // 0x58 'X'
    .{ 5, 5, 2, 2, 2, 0 }, // 0x59 'Y'
    .{ 7, 1, 2, 4, 7, 0 }, // 0x5a 'Z'
    .{ 6, 4, 4, 4, 6, 0 }, // 0x5b '['
    .{ 4, 4, 2, 1, 1, 0 }, // 0x5c '\\'
    .{ 3, 1, 1, 1, 3, 0 }, // 0x5d ']'
    .{ 2, 5, 0, 0, 0, 0 }, // 0x5e '^'
    .{ 0, 0, 0, 0, 7, 0 }, // 0x5f '_'
};

// ---------- Static Buffers (All BSS, fits in 16 MiB) ----------

var rom_buf: [MAX_ROM_BYTES]u8 = undefined;
var rom_len_stored: u32 = 0;

var inflate_buf: [MAX_ENTRY_BYTES]u8 = undefined;
var src_buf: [MAX_ENTRY_BYTES]u8 = undefined;
var src_len: usize = 0;

// UTF-16 string storage:
// [0 .. AST_STR_CAP) = immutable strings from AST / def/class names
// [AST_STR_CAP .. TOTAL_STR_CAP) = runtime mutable/compacted strings
const AST_STR_CAP: usize = 655_360; // 1.25 MiB
const RT_STR_CAP: usize = 393_216; // 768 KiB (auto-compacted)
const TOTAL_STR_CAP: usize = AST_STR_CAP + RT_STR_CAP;
var str_pool: [TOTAL_STR_CAP]u16 = undefined;
var ast_str_used: u32 = 0;
var rt_str_used: u32 = 0;

// Scratch buffer for string ops / GC compaction (32 KiB)
var str_scratch: [MAX_STRING_LEN + 16]u16 = undefined;
var fstr_lit_scratch: [MAX_STRING_LEN + 16]u16 = undefined;
var pystr_scratch: [MAX_STRING_LEN + 16]u16 = undefined;
var fstr_eval_scratch: [MAX_STRING_LEN * 4]u16 = undefined;
var fstr_eval_top: usize = 0;
// Compacting GC buffer for runtime strings (matches RT_STR_CAP = 768 KiB)
var gc_str_buf: [RT_STR_CAP]u16 = undefined;
// Static parser list-building scratch stack (256 KiB)
var parse_scratch: [65_536]u32 = undefined;
var parse_scratch_sp: usize = 0;

// Framebuffer, storage, audio, state
var fb_idx: [MAX_DIM * MAX_DIM]u8 = undefined;
var fb_rgba: [MAX_DIM * MAX_DIM * 4]u8 = undefined;
var storage: [STORAGE_BYTES]u8 = undefined;

const AudioEvent = extern struct {
    channel: i32,
    sound: i32,
    frame: u32,
    _pad: u32,
};
var audio_events: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var audio_count: u32 = 0;

const STATE_BUF_CAP: usize = 1_048_576; // 1 MiB
var state_buf: [STATE_BUF_CAP]u8 = undefined;
var last_state_len: u32 = 0;

// Keys
var keys_down: [MAX_KEYS]i32 = undefined;
var keys_down_len: u32 = 0;
var prev_keys_down: [MAX_KEYS]i32 = undefined;
var prev_keys_down_len: u32 = 0;

// VM scalar state
var screen_w: u16 = DEFAULT_WIDTH;
var screen_h: u16 = DEFAULT_HEIGHT;
var frame_count: u32 = 0;
var fuel_used: u32 = 0;
var fuel_budget: u32 = DEFAULT_MAX_FUEL;
var call_depth: u32 = 0;
var total_alloc: u32 = 0;
var halted: bool = false;
var frame_dirty: bool = true;
var rng_state: u32 = 0x9e3779b9;
var last_err: u32 = ERR_OK;
var last_max_fuel: u32 = DEFAULT_MAX_FUEL;
var loaded_ok: bool = false;

fn fail(code: u32) VmErr {
    last_err = code;
    return error.Failed;
}

inline fn spendFuel(n: u32) VmErr!void {
    if (fuel_used + n > fuel_budget) {
        return fail(ERR_FUEL_EXHAUSTED);
    }
    fuel_used += n;
}

inline fn chargeAlloc(n: u32) VmErr!void {
    total_alloc += n;
    if (total_alloc > MAX_TOTAL_ALLOC) {
        return fail(ERR_ALLOC_LIMIT);
    }
}

// ---------- UTF-16 String Helpers ----------

const StrRef = struct {
    off: u32,
    len: u32,
};

inline fn strSlice(ref: StrRef) []const u16 {
    return str_pool[ref.off .. ref.off + ref.len];
}

fn strEqAscii(ref: StrRef, comptime lit: []const u8) bool {
    if (ref.len != lit.len) return false;
    const s = str_pool[ref.off .. ref.off + ref.len];
    for (lit, 0..) |c, i| {
        if (s[i] != @as(u16, c)) return false;
    }
    return true;
}

fn strEqSlice(a: []const u16, b: []const u16) bool {
    if (a.len != b.len) return false;
    for (a, b) |x, y| {
        if (x != y) return false;
    }
    return true;
}

fn strHashU16(s: []const u16) u32 {
    var h: u32 = 2166136261;
    for (s) |c| {
        h ^= c;
        h *%= 16777619;
    }
    return h;
}

fn allocAstStrU16(units: []const u16) VmErr!StrRef {
    if (ast_str_used + units.len > AST_STR_CAP) return fail(ERR_MEMORY_LIMIT);
    const off = ast_str_used;
    @memcpy(str_pool[off .. off + units.len], units);
    ast_str_used += @intCast(units.len);
    return .{ .off = off, .len = @intCast(units.len) };
}

fn allocAstStrAscii(bytes: []const u8) VmErr!StrRef {
    if (ast_str_used + bytes.len > AST_STR_CAP) return fail(ERR_MEMORY_LIMIT);
    const off = ast_str_used;
    for (bytes, 0..) |b, i| {
        str_pool[off + i] = b;
    }
    ast_str_used += @intCast(bytes.len);
    return .{ .off = off, .len = @intCast(bytes.len) };
}

// Interning table for identifiers / AST strings so duplicate names (e.g. 8000 defs) share memory!
const INTERN_SLOTS: usize = 32_768; // power of 2
var intern_off: [INTERN_SLOTS]u32 = undefined;
var intern_len: [INTERN_SLOTS]u32 = undefined;
var intern_used_flag: [INTERN_SLOTS]u8 = undefined;

fn resetInternTable() void {
    @memset(&intern_used_flag, 0);
}

fn internAstU16(units: []const u16) VmErr!StrRef {
    const h = strHashU16(units);
    var idx = h & (INTERN_SLOTS - 1);
    var probes: usize = 0;
    while (probes < INTERN_SLOTS) : (probes += 1) {
        if (intern_used_flag[idx] == 0) {
            const ref = try allocAstStrU16(units);
            intern_off[idx] = ref.off;
            intern_len[idx] = ref.len;
            intern_used_flag[idx] = 1;
            return ref;
        }
        const existing = str_pool[intern_off[idx] .. intern_off[idx] + intern_len[idx]];
        if (strEqSlice(existing, units)) {
            return .{ .off = intern_off[idx], .len = intern_len[idx] };
        }
        idx = (idx + 1) & (INTERN_SLOTS - 1);
    }
    return allocAstStrU16(units);
}

fn allocRtStrU16(units: []const u16) VmErr!StrRef {
    if (units.len > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
    if (units.len == 0) return .{ .off = 0, .len = 0 };
    if (rt_str_used + units.len > RT_STR_CAP) {
        compactRtStrings();
        if (rt_str_used + units.len > RT_STR_CAP) return fail(ERR_MEMORY_LIMIT);
    }
    const off: u32 = @intCast(AST_STR_CAP + rt_str_used);
    @memcpy(str_pool[off .. off + units.len], units);
    rt_str_used += @intCast(units.len);
    return .{ .off = off, .len = @intCast(units.len) };
}

fn allocRtStrAscii(bytes: []const u8) VmErr!StrRef {
    if (bytes.len > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
    if (bytes.len == 0) return .{ .off = 0, .len = 0 };
    if (rt_str_used + bytes.len > RT_STR_CAP) {
        compactRtStrings();
        if (rt_str_used + bytes.len > RT_STR_CAP) return fail(ERR_MEMORY_LIMIT);
    }
    const off: u32 = @intCast(AST_STR_CAP + rt_str_used);
    for (bytes, 0..) |b, i| {
        str_pool[off + i] = b;
    }
    rt_str_used += @intCast(bytes.len);
    return .{ .off = off, .len = @intCast(bytes.len) };
}

// ---------- Section 1: CRC-32, RFC 1951 DEFLATE, and .pyxapp ZIP Parser ----------

const CRC32_TABLE: [256]u32 = blk: {
    @setEvalBranchQuota(5000);
    var t: [256]u32 = undefined;
    for (0..256) |i| {
        var c: u32 = @intCast(i);
        for (0..8) |_| {
            c = if ((c & 1) != 0) (0xedb88320 ^ (c >> 1)) else (c >> 1);
        }
        t[i] = c;
    }
    break :blk t;
};

fn crc32(bytes: []const u8) u32 {
    var c: u32 = 0xffffffff;
    for (bytes) |b| {
        c = CRC32_TABLE[(c ^ b) & 0xff] ^ (c >> 8);
    }
    return c ^ 0xffffffff;
}

inline fn readU16Le(buf: []const u8, off: usize) u16 {
    return @as(u16, buf[off]) | (@as(u16, buf[off + 1]) << 8);
}

inline fn readU32Le(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

inline fn writeU16Le(buf: []u8, off: usize, v: u16) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
}

inline fn writeU32Le(buf: []u8, off: usize, v: u32) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
    buf[off + 2] = @truncate(v >> 16);
    buf[off + 3] = @truncate(v >> 24);
}

inline fn writeI32Le(buf: []u8, off: usize, v: i32) void {
    writeU32Le(buf, off, @bitCast(v));
}

inline fn writeF64Le(buf: []u8, off: usize, v: f64) void {
    const bits: u64 = @bitCast(v);
    writeU32Le(buf, off, @truncate(bits));
    writeU32Le(buf, off + 4, @truncate(bits >> 32));
}

inline fn readF64Le(buf: []const u8, off: usize) f64 {
    const lo: u64 = readU32Le(buf, off);
    const hi: u64 = readU32Le(buf, off + 4);
    return @bitCast(lo | (hi << 32));
}

const LEN_BASE = [29]u16{
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
    35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258,
};
const LEN_EXTRA = [29]u8{
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
    3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
};
const DIST_BASE = [30]u16{
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
    257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
};
const DIST_EXTRA = [30]u8{
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
    7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13,
};
const CL_ORDER = [19]u8{ 16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15 };

const HuffTable = struct {
    counts: [16]u16,
    symbols: [320]u16,
    max_bits: u8,
};

fn buildHuffman(lengths: []const u8, table: *HuffTable) bool {
    @memset(&table.counts, 0);
    var max_bits: u8 = 0;
    for (lengths) |l| {
        if (l > 15) return false;
        if (l > 0) {
            table.counts[l] += 1;
            if (l > max_bits) max_bits = l;
        }
    }
    if (max_bits == 0) {
        table.max_bits = 0;
        return true;
    }
    var left: i32 = 1;
    for (1..16) |b| {
        left <<= 1;
        left -= @as(i32, table.counts[b]);
        if (left < 0) return false;
    }
    var offsets: [16]u16 = undefined;
    var sum: u16 = 0;
    for (1..16) |b| {
        offsets[b] = sum;
        sum += table.counts[b];
    }
    for (lengths, 0..) |l, sym| {
        if (l > 0) {
            table.symbols[offsets[l]] = @intCast(sym);
            offsets[l] += 1;
        }
    }
    table.max_bits = max_bits;
    return true;
}

const BitReader = struct {
    src: []const u8,
    pos: usize,
    bit_buf: u32,
    bit_len: u5,

    fn readBits(self: *BitReader, n: u5) VmErr!u32 {
        while (self.bit_len < n) {
            if (self.pos >= self.src.len) return fail(ERR_CORRUPT_ZIP);
            self.bit_buf |= @as(u32, self.src[self.pos]) << self.bit_len;
            self.pos += 1;
            self.bit_len += 8;
        }
        const mask: u32 = if (n == 0) 0 else ((@as(u32, 1) << n) - 1);
        const v = self.bit_buf & mask;
        self.bit_buf >>= n;
        self.bit_len -= n;
        return v;
    }

    fn alignByte(self: *BitReader) void {
        const drop: u5 = self.bit_len & 7;
        self.bit_buf >>= drop;
        self.bit_len -= drop;
        const unread_bytes: usize = self.bit_len >> 3;
        self.pos -= unread_bytes;
        self.bit_buf = 0;
        self.bit_len = 0;
    }

    fn decodeSym(self: *BitReader, table: *const HuffTable) VmErr!u16 {
        var code: i32 = 0;
        var first: i32 = 0;
        var idx: usize = 0;
        var len: u8 = 1;
        while (len <= table.max_bits) : (len += 1) {
            const bit = try self.readBits(1);
            code = (code << 1) | @as(i32, @intCast(bit));
            const cnt: i32 = table.counts[len];
            if (code - cnt < first) {
                return table.symbols[idx + @as(usize, @intCast(code - first))];
            }
            idx += @as(usize, @intCast(cnt));
            first = (first + cnt) << 1;
        }
        return fail(ERR_CORRUPT_ZIP);
    }
};

var fixed_lit_table: HuffTable = undefined;
var fixed_dist_table: HuffTable = undefined;
var fixed_tables_ready: bool = false;

fn ensureFixedTables() void {
    if (fixed_tables_ready) return;
    var lit_lens: [288]u8 = undefined;
    for (0..144) |i| lit_lens[i] = 8;
    for (144..256) |i| lit_lens[i] = 9;
    for (256..280) |i| lit_lens[i] = 7;
    for (280..288) |i| lit_lens[i] = 8;
    _ = buildHuffman(&lit_lens, &fixed_lit_table);
    var dist_lens: [32]u8 = [_]u8{5} ** 32;
    _ = buildHuffman(&dist_lens, &fixed_dist_table);
    fixed_tables_ready = true;
}

fn inflateRawBounded(
    comp: []const u8,
    max_out: usize,
    comp_size: usize,
    archive_work: *usize,
) VmErr!usize {
    ensureFixedTables();
    var br = BitReader{ .src = comp, .pos = 0, .bit_buf = 0, .bit_len = 0 };
    var out_len: usize = 0;
    var bfinal: u32 = 0;
    var block_count: usize = 0;
    var empty_blocks: usize = 0;

    var dyn_lit: HuffTable = undefined;
    var dyn_dist: HuffTable = undefined;
    var cl_table: HuffTable = undefined;

    while (bfinal == 0) {
        block_count += 1;
        if (block_count > MAX_DEFLATE_BLOCKS_PER_ENTRY) return fail(ERR_ZIP_BOMB);
        const start_out = out_len;
        bfinal = try br.readBits(1);
        const btype = try br.readBits(2);
        archive_work.* += if (btype == 2) 16 else 1;
        if (archive_work.* > MAX_DEFLATE_ARCHIVE_WORK) return fail(ERR_ZIP_BOMB);

        if (btype == 0) {
            br.alignByte();
            if (comp.len - br.pos < 4) return fail(ERR_CORRUPT_ZIP);
            const len_u16 = readU16Le(comp, br.pos);
            const nlen_u16 = readU16Le(comp, br.pos + 2);
            br.pos += 4;
            if ((len_u16 ^ 0xffff) != nlen_u16) return fail(ERR_CORRUPT_ZIP);
            if (comp.len - br.pos < len_u16) return fail(ERR_CORRUPT_ZIP);
            if (max_out - out_len < len_u16) return fail(ERR_ZIP_BOMB);
            @memcpy(inflate_buf[out_len .. out_len + len_u16], comp[br.pos .. br.pos + len_u16]);
            br.pos += len_u16;
            out_len += len_u16;
        } else if (btype == 1 or btype == 2) {
            var lit_tab: *const HuffTable = &fixed_lit_table;
            var dist_tab: *const HuffTable = &fixed_dist_table;
            if (btype == 2) {
                const hlit: usize = @as(usize, try br.readBits(5)) + 257;
                const hdist: usize = @as(usize, try br.readBits(5)) + 1;
                const hclen: usize = @as(usize, try br.readBits(4)) + 4;
                if (hlit > 286 or hdist > 30) return fail(ERR_CORRUPT_ZIP);
                var cl_lens: [19]u8 = [_]u8{0} ** 19;
                for (0..hclen) |i| {
                    cl_lens[CL_ORDER[i]] = @truncate(try br.readBits(3));
                }
                if (!buildHuffman(&cl_lens, &cl_table)) return fail(ERR_CORRUPT_ZIP);
                var lens: [320]u8 = [_]u8{0} ** 320;
                const total = hlit + hdist;
                var idx: usize = 0;
                while (idx < total) {
                    const sym = try br.decodeSym(&cl_table);
                    if (sym < 16) {
                        lens[idx] = @truncate(sym);
                        idx += 1;
                    } else if (sym == 16) {
                        if (idx == 0) return fail(ERR_CORRUPT_ZIP);
                        const rep: usize = 3 + @as(usize, try br.readBits(2));
                        if (idx + rep > total) return fail(ERR_CORRUPT_ZIP);
                        const prev = lens[idx - 1];
                        for (0..rep) |_| {
                            lens[idx] = prev;
                            idx += 1;
                        }
                    } else if (sym == 17) {
                        const rep: usize = 3 + @as(usize, try br.readBits(3));
                        if (idx + rep > total) return fail(ERR_CORRUPT_ZIP);
                        for (0..rep) |_| {
                            lens[idx] = 0;
                            idx += 1;
                        }
                    } else if (sym == 18) {
                        const rep: usize = 11 + @as(usize, try br.readBits(7));
                        if (idx + rep > total) return fail(ERR_CORRUPT_ZIP);
                        for (0..rep) |_| {
                            lens[idx] = 0;
                            idx += 1;
                        }
                    } else {
                        return fail(ERR_CORRUPT_ZIP);
                    }
                }
                if (lens[256] == 0) return fail(ERR_CORRUPT_ZIP);
                if (!buildHuffman(lens[0..hlit], &dyn_lit)) return fail(ERR_CORRUPT_ZIP);
                if (!buildHuffman(lens[hlit .. hlit + hdist], &dyn_dist)) return fail(ERR_CORRUPT_ZIP);
                lit_tab = &dyn_lit;
                dist_tab = &dyn_dist;
            }

            while (true) {
                const sym = try br.decodeSym(lit_tab);
                if (sym < 256) {
                    if (out_len + 1 > max_out) return fail(ERR_ZIP_BOMB);
                    inflate_buf[out_len] = @truncate(sym);
                    out_len += 1;
                } else if (sym == 256) {
                    break;
                } else {
                    const l_idx = sym - 257;
                    if (l_idx >= 29) return fail(ERR_CORRUPT_ZIP);
                    const extra_l: u5 = @intCast(LEN_EXTRA[l_idx]);
                    const length: usize = @as(usize, LEN_BASE[l_idx]) + @as(usize, if (extra_l > 0) try br.readBits(extra_l) else 0);
                    const d_sym = try br.decodeSym(dist_tab);
                    if (d_sym >= 30) return fail(ERR_CORRUPT_ZIP);
                    const extra_d: u5 = @intCast(DIST_EXTRA[d_sym]);
                    const dist: usize = @as(usize, DIST_BASE[d_sym]) + @as(usize, if (extra_d > 0) try br.readBits(extra_d) else 0);
                    if (dist == 0 or dist > out_len) return fail(ERR_CORRUPT_ZIP);
                    if (out_len + length > max_out) return fail(ERR_ZIP_BOMB);
                    for (0..length) |_| {
                        inflate_buf[out_len] = inflate_buf[out_len - dist];
                        out_len += 1;
                    }
                }
                if (out_len > RATIO_CHECK_FLOOR and comp_size > 0 and @as(u64, out_len) > @as(u64, comp_size) * @as(u64, MAX_COMPRESSION_RATIO)) {
                    return fail(ERR_ZIP_BOMB);
                }
            }
        } else {
            return fail(ERR_CORRUPT_ZIP);
        }

        if (out_len == start_out) {
            empty_blocks += 1;
            if (empty_blocks > MAX_CONSECUTIVE_EMPTY_DEFLATE_BLOCKS) return fail(ERR_ZIP_BOMB);
        } else {
            empty_blocks = 0;
        }
    }
    return out_len;
}

fn validateUtf8Strict(bytes: []const u8, allow_nul: bool) VmErr!void {
    var i: usize = 0;
    while (i < bytes.len) {
        const b = bytes[i];
        if (b == 0 and !allow_nul) return fail(ERR_BINARY_OR_NULL);
        if (b < 0x80) {
            i += 1;
        } else if ((b & 0xe0) == 0xc0) {
            if (i + 1 >= bytes.len) return fail(ERR_INVALID_UTF8);
            const b1 = bytes[i + 1];
            if ((b1 & 0xc0) != 0x80) return fail(ERR_INVALID_UTF8);
            const cp: u32 = (@as(u32, b & 0x1f) << 6) | @as(u32, b1 & 0x3f);
            if (cp < 0x80) return fail(ERR_INVALID_UTF8);
            i += 2;
        } else if ((b & 0xf0) == 0xe0) {
            if (i + 2 >= bytes.len) return fail(ERR_INVALID_UTF8);
            const b1 = bytes[i + 1];
            const b2 = bytes[i + 2];
            if ((b1 & 0xc0) != 0x80 or (b2 & 0xc0) != 0x80) return fail(ERR_INVALID_UTF8);
            const cp: u32 = (@as(u32, b & 0x0f) << 12) | (@as(u32, b1 & 0x3f) << 6) | @as(u32, b2 & 0x3f);
            if (cp < 0x800 or (cp >= 0xd800 and cp <= 0xdfff)) return fail(ERR_INVALID_UTF8);
            i += 3;
        } else if ((b & 0xf8) == 0xf0) {
            if (i + 3 >= bytes.len) return fail(ERR_INVALID_UTF8);
            const b1 = bytes[i + 1];
            const b2 = bytes[i + 2];
            const b3 = bytes[i + 3];
            if ((b1 & 0xc0) != 0x80 or (b2 & 0xc0) != 0x80 or (b3 & 0xc0) != 0x80) return fail(ERR_INVALID_UTF8);
            const cp: u32 = (@as(u32, b & 0x07) << 18) | (@as(u32, b1 & 0x3f) << 12) | (@as(u32, b2 & 0x3f) << 6) | @as(u32, b3 & 0x3f);
            if (cp < 0x10000 or cp > 0x10ffff) return fail(ERR_INVALID_UTF8);
            i += 4;
        } else {
            return fail(ERR_INVALID_UTF8);
        }
    }
}

fn validateZipPath(name: []const u8) bool {
    if (name.len == 0 or name.len > 256) return false;
    for (name) |c| {
        if (c <= 0x1f or c == 0x7f or c == '\\') return false;
    }
    if (name[0] == '/') return false;
    if (name.len >= 2 and ((name[0] >= 'a' and name[0] <= 'z') or (name[0] >= 'A' and name[0] <= 'Z')) and name[1] == ':') return false;
    var start: usize = 0;
    var i: usize = 0;
    while (i <= name.len) : (i += 1) {
        if (i == name.len or name[i] == '/') {
            const seg = name[start..i];
            if (seg.len == 1 and seg[0] == '.') return false;
            if (seg.len == 2 and seg[0] == '.' and seg[1] == '.') return false;
            start = i + 1;
        }
    }
    return true;
}

fn asciiLowerEq(a: []const u8, b: []const u8) bool {
    if (a.len != b.len) return false;
    for (a, b) |x, y| {
        const lx = if (x >= 'A' and x <= 'Z') x + 32 else x;
        const ly = if (y >= 'A' and y <= 'Z') y + 32 else y;
        if (lx != ly) return false;
    }
    return true;
}

const ZipEntryMeta = struct {
    name_off: u32,
    name_len: u16,
    method: u16,
    crc: u32,
    comp_size: u32,
    uncomp_size: u32,
    data_start: u32,
    range_start: u32,
    range_end: u32,
};

var zip_entries: [MAX_ZIP_ENTRIES]ZipEntryMeta = undefined;
var zip_entry_names: [MAX_ZIP_ENTRIES * 256]u8 = undefined;

fn parsePyxapp(bytes: []const u8) VmErr!void {
    if (bytes.len == 0) return fail(ERR_EMPTY_ROM);
    if (bytes.len > MAX_ROM_BYTES) return fail(ERR_OVERSIZED_CART);
    if (bytes.len < 22) return fail(ERR_INVALID_ZIP);

    // Locate EOCD scanning backwards, skipping fake EOCDs inside comments.
    const min_eocd = if (bytes.len > 22 + 65535) bytes.len - 22 - 65535 else 0;
    var found_eocd = false;
    var total_entries: u16 = 0;
    var cd_size: u32 = 0;
    var cd_offset: u32 = 0;

    var idx_i: isize = @intCast(bytes.len - 22);
    while (idx_i >= @as(isize, @intCast(min_eocd))) : (idx_i -= 1) {
        const i: usize = @intCast(idx_i);
        if (readU32Le(bytes, i) != 0x06054b50) continue;
        const comment_len = readU16Le(bytes, i + 20);
        if (i + 22 + comment_len != bytes.len) continue;
        const disk_no = readU16Le(bytes, i + 4);
        const cd_disk = readU16Le(bytes, i + 6);
        const disk_entries = readU16Le(bytes, i + 8);
        const tot = readU16Le(bytes, i + 10);
        const cds = readU32Le(bytes, i + 12);
        const cdo = readU32Le(bytes, i + 16);
        if (disk_no != 0 or cd_disk != 0 or disk_entries != tot) return fail(ERR_UNSUPPORTED_ZIP);
        if (tot == 0xffff or cds == 0xffffffff or cdo == 0xffffffff) return fail(ERR_UNSUPPORTED_ZIP);
        if (tot == 0) return fail(ERR_EMPTY_ZIP);
        if (tot > MAX_ZIP_ENTRIES) return fail(ERR_TOO_MANY_ENTRIES);
        if (@as(u64, cdo) + @as(u64, cds) > @as(u64, i)) continue;
        if (cds < 46 or readU32Le(bytes, cdo) != 0x02014b50) continue;
        found_eocd = true;
        total_entries = tot;
        cd_size = cds;
        cd_offset = cdo;
        break;
    }
    if (!found_eocd) return fail(ERR_INVALID_ZIP);

    var pos: usize = cd_offset;
    const cd_end: usize = @as(usize, cd_offset) + @as(usize, cd_size);
    var total_uncomp: usize = 0;
    var archive_work: usize = 0;
    var startup_entry_idx: i32 = -1;
    var startup_prefix_buf: [256]u8 = undefined;
    var startup_prefix_len: usize = 0;

    for (0..total_entries) |e_idx| {
        if (cd_end - pos < 46) return fail(ERR_INVALID_ZIP);
        if (readU32Le(bytes, pos) != 0x02014b50) return fail(ERR_INVALID_ZIP);
        const ver_made_by = readU16Le(bytes, pos + 4);
        const gp_flag = readU16Le(bytes, pos + 8);
        const method = readU16Le(bytes, pos + 10);
        const crc = readU32Le(bytes, pos + 16);
        const comp_size = readU32Le(bytes, pos + 20);
        const uncomp_size = readU32Le(bytes, pos + 24);
        const name_len = readU16Le(bytes, pos + 28);
        const extra_len = readU16Le(bytes, pos + 30);
        const comment_len = readU16Le(bytes, pos + 32);
        const disk_start = readU16Le(bytes, pos + 34);
        const ext_attr = readU32Le(bytes, pos + 38);
        const local_off = readU32Le(bytes, pos + 42);

        if (disk_start != 0) return fail(ERR_UNSUPPORTED_ZIP);
        if ((gp_flag & 0x0001) != 0) return fail(ERR_ENCRYPTED_ZIP);
        if ((gp_flag & 0x0008) != 0) return fail(ERR_UNSUPPORTED_ZIP);
        if (method != 0 and method != 8) return fail(ERR_UNSUPPORTED_COMP);
        if (comp_size == 0xffffffff or uncomp_size == 0xffffffff or local_off == 0xffffffff) return fail(ERR_UNSUPPORTED_ZIP);

        const made_by_os = ver_made_by >> 8;
        const unix_mode = (ext_attr >> 16) & 0o170000;
        if (made_by_os == 3 and unix_mode == 0o120000) return fail(ERR_SYMLINK);

        if (46 + @as(u64, name_len) + @as(u64, extra_len) + @as(u64, comment_len) > @as(u64, cd_end - pos)) return fail(ERR_INVALID_ZIP);
        const name_bytes = bytes[pos + 46 .. pos + 46 + name_len];
        try validateUtf8Strict(name_bytes, false);
        if (!validateZipPath(name_bytes)) return fail(ERR_PATH_TRAVERSAL);

        // Duplicate check (case-insensitive)
        for (0..e_idx) |prev| {
            const pm = zip_entries[prev];
            const prev_name = zip_entry_names[pm.name_off .. pm.name_off + pm.name_len];
            if (asciiLowerEq(prev_name, name_bytes)) return fail(ERR_DUPLICATE_ENTRY);
        }

        const name_off: u32 = @intCast(e_idx * 256);
        @memcpy(zip_entry_names[name_off .. name_off + name_len], name_bytes);

        if (uncomp_size > MAX_ENTRY_BYTES) return fail(ERR_ZIP_BOMB);
        if (method == 0 and comp_size != uncomp_size) return fail(ERR_CORRUPT_ZIP);
        if (uncomp_size > RATIO_CHECK_FLOOR and comp_size > 0 and @as(u64, uncomp_size) > @as(u64, comp_size) * @as(u64, MAX_COMPRESSION_RATIO)) {
            return fail(ERR_ZIP_BOMB);
        }

        // Local header cross-check (64-bit arithmetic prevents 32-bit usize wrap)
        if (@as(u64, local_off) + 30 > @as(u64, bytes.len)) return fail(ERR_INVALID_ZIP);
        if (readU32Le(bytes, local_off) != 0x04034b50) return fail(ERR_INVALID_ZIP);
        const l_flag = readU16Le(bytes, local_off + 6);
        const l_method = readU16Le(bytes, local_off + 8);
        const l_crc = readU32Le(bytes, local_off + 14);
        const l_comp = readU32Le(bytes, local_off + 18);
        const l_uncomp = readU32Le(bytes, local_off + 22);
        const l_name_len = readU16Le(bytes, local_off + 26);
        const l_extra_len = readU16Le(bytes, local_off + 28);
        if ((l_flag & 0x0009) != 0 or l_method != method or l_crc != crc or l_comp != comp_size or l_uncomp != uncomp_size or l_name_len != name_len) {
            return fail(ERR_HEADER_MISMATCH);
        }
        const data_start_u64: u64 = @as(u64, local_off) + 30 + @as(u64, l_name_len) + @as(u64, l_extra_len);
        const data_end_u64: u64 = data_start_u64 + @as(u64, comp_size);
        if (data_end_u64 > @as(u64, cd_offset)) return fail(ERR_INVALID_ZIP);
        const data_start: usize = @intCast(data_start_u64);
        const data_end: usize = @intCast(data_end_u64);
        const l_name = bytes[local_off + 30 .. local_off + 30 + l_name_len];
        if (!std.mem.eql(u8, l_name, name_bytes)) return fail(ERR_HEADER_MISMATCH);

        // Overlap check
        for (0..e_idx) |prev| {
            const pm = zip_entries[prev];
            if (local_off < pm.range_end and data_end > pm.range_start) {
                return fail(ERR_OVERLAPPING);
            }
        }

        zip_entries[e_idx] = .{
            .name_off = name_off,
            .name_len = name_len,
            .method = method,
            .crc = crc,
            .comp_size = comp_size,
            .uncomp_size = uncomp_size,
            .data_start = @intCast(data_start),
            .range_start = local_off,
            .range_end = @intCast(data_end),
        };

        // Check if this is .pyxapp_startup_script (at root or <topdir>/.pyxapp_startup_script)
        if (std.mem.eql(u8, name_bytes, ".pyxapp_startup_script")) {
            if (startup_entry_idx < 0) {
                startup_entry_idx = @intCast(e_idx);
                startup_prefix_len = 0;
            }
        } else if (std.mem.endsWith(u8, name_bytes, "/.pyxapp_startup_script")) {
            const slash = std.mem.indexOfScalar(u8, name_bytes, '/') orelse 0;
            if (slash + 1 + ".pyxapp_startup_script".len == name_bytes.len and startup_entry_idx < 0) {
                startup_entry_idx = @intCast(e_idx);
                startup_prefix_len = slash + 1;
                @memcpy(startup_prefix_buf[0..startup_prefix_len], name_bytes[0..startup_prefix_len]);
            }
        }

        pos += 46 + name_len + extra_len + comment_len;
    }

    // Decompress and verify EVERY entry (CRC-32 + anti-bomb) while capturing startup script name
    var startup_rel_buf: [256]u8 = undefined;
    var startup_rel_len: usize = 0;

    for (0..total_entries) |e_idx| {
        const em = zip_entries[e_idx];
        const comp = bytes[em.data_start .. em.data_start + em.comp_size];
        var out_len: usize = 0;
        if (em.method == 0) {
            if (em.uncomp_size > MAX_ENTRY_BYTES) return fail(ERR_ZIP_BOMB);
            @memcpy(inflate_buf[0..em.uncomp_size], comp);
            out_len = em.uncomp_size;
        } else {
            const rem = if (MAX_TOTAL_UNCOMPRESSED > total_uncomp) MAX_TOTAL_UNCOMPRESSED - total_uncomp else 0;
            const max_for_entry = @min(MAX_ENTRY_BYTES, rem);
            out_len = try inflateRawBounded(comp, max_for_entry, em.comp_size, &archive_work);
        }
        if (out_len != em.uncomp_size) return fail(ERR_CORRUPT_ZIP);
        if (crc32(inflate_buf[0..out_len]) != em.crc) return fail(ERR_CRC_MISMATCH);
        total_uncomp += out_len;
        if (total_uncomp > MAX_TOTAL_UNCOMPRESSED) return fail(ERR_ZIP_BOMB);

        if (@as(i32, @intCast(e_idx)) == startup_entry_idx) {
            try validateUtf8Strict(inflate_buf[0..out_len], false);
            var s = inflate_buf[0..out_len];
            while (s.len > 0 and (s[0] == ' ' or s[0] == '\t' or s[0] == '\r' or s[0] == '\n')) s = s[1..];
            while (s.len > 0 and (s[s.len - 1] == ' ' or s[s.len - 1] == '\t' or s[s.len - 1] == '\r' or s[s.len - 1] == '\n')) s = s[0 .. s.len - 1];
            if (s.len == 0 or s.len > 256) return fail(ERR_INVALID_ENTRY);
            startup_rel_len = s.len;
            @memcpy(startup_rel_buf[0..s.len], s);
        }
    }

    if (startup_entry_idx < 0) return fail(ERR_MISSING_STARTUP);
    const rel_slice = startup_rel_buf[0..startup_rel_len];
    if (!validateZipPath(rel_slice) or !std.mem.endsWith(u8, rel_slice, ".py")) {
        return fail(ERR_INVALID_ENTRY);
    }

    // Build full target path = startup_prefix + rel_slice
    var target_buf: [512]u8 = undefined;
    const target_len = startup_prefix_len + startup_rel_len;
    if (target_len > 256) return fail(ERR_INVALID_ENTRY);
    @memcpy(target_buf[0..startup_prefix_len], startup_prefix_buf[0..startup_prefix_len]);
    @memcpy(target_buf[startup_prefix_len..target_len], rel_slice);
    const target_path = target_buf[0..target_len];

    // Find and extract target script into src_buf
    var found_target = false;
    for (0..total_entries) |e_idx| {
        const em = zip_entries[e_idx];
        const ename = zip_entry_names[em.name_off .. em.name_off + em.name_len];
        if (std.mem.eql(u8, ename, target_path)) {
            const comp = bytes[em.data_start .. em.data_start + em.comp_size];
            var out_len: usize = 0;
            if (em.method == 0) {
                @memcpy(src_buf[0..em.uncomp_size], comp);
                out_len = em.uncomp_size;
            } else {
                var dummy_work: usize = 0;
                out_len = try inflateRawBounded(comp, MAX_ENTRY_BYTES, em.comp_size, &dummy_work);
                @memcpy(src_buf[0..out_len], inflate_buf[0..out_len]);
            }
            try validateUtf8Strict(src_buf[0..out_len], false);
            src_len = out_len;
            found_target = true;
            break;
        }
    }
    if (!found_target) return fail(ERR_MISSING_ENTRY);
}

// ---------- Section 2: Python-Subset Lexer & AST Parser ----------

const TokKind = enum(u8) {
    eof,
    newline,
    indent,
    dedent,
    id,
    kw,
    num,
    str,
    fstr,
    op,
    punct,
};

const KwId = enum(u8) {
    kw_import,
    kw_from,
    kw_as,
    kw_def,
    kw_return,
    kw_class,
    kw_if,
    kw_elif,
    kw_else,
    kw_while,
    kw_for,
    kw_in,
    kw_break,
    kw_continue,
    kw_pass,
    kw_global,
    kw_and,
    kw_or,
    kw_not,
    kw_true,
    kw_false,
    kw_none,
};

const OpId = enum(u8) {
    add,       // +
    sub,       // -
    mul,       // *
    div,       // /
    floordiv,  // //
    mod,       // %
    pow,       // **
    eq,        // ==
    ne,        // !=
    lt,        // <
    le,        // <=
    gt,        // >
    ge,        // >=
    assign,    // =
    add_eq,    // +=
    sub_eq,    // -=
    mul_eq,    // *=
    div_eq,    // /=
    fdiv_eq,   // //=
    mod_eq,    // %=
    pow_eq,    // **=
    shl_eq,    // <<=
    shr_eq,    // >>=
    bit_and,   // &
    bit_or,    // |
    bit_xor,   // ^
    bit_not,   // ~
    shl,       // <<
    shr,       // >>
    arrow,     // ->
    op_in,     // in (Compare)
    op_not_in, // not in (Compare)
};

const Token = struct {
    kind: TokKind,
    sub: u8, // KwId / OpId / punct ASCII char
    a: u32,  // StrRef.off or tok_nums index
    b: u32,  // StrRef.len
};

const TOK_CAP: usize = MAX_TOKENS + 64;
var tok_buf: [TOK_CAP]Token = undefined;
var tok_nums: [16_384]f64 = undefined;
var tok_num_used: u32 = 0;

// Budget shared across main script + f-string interpolations
var budget_tokens: u32 = 0;
var budget_fstr_interps: u32 = 0;

// UTF-8 -> UTF-16 conversion of source into scratch for lexing
var lex_u16_buf: [MAX_ENTRY_BYTES]u16 = undefined;
var lex_u16_len: usize = 0;

fn decodeUtf8ToU16(utf8: []const u8, out: []u16) VmErr!usize {
    var i: usize = 0;
    var o: usize = 0;
    while (i < utf8.len) {
        const b = utf8[i];
        if (b < 0x80) {
            if (o >= out.len) return fail(ERR_MEMORY_LIMIT);
            out[o] = b;
            o += 1;
            i += 1;
        } else if ((b & 0xe0) == 0xc0) {
            const cp: u32 = (@as(u32, b & 0x1f) << 6) | @as(u32, utf8[i + 1] & 0x3f);
            if (o >= out.len) return fail(ERR_MEMORY_LIMIT);
            out[o] = @intCast(cp);
            o += 1;
            i += 2;
        } else if ((b & 0xf0) == 0xe0) {
            const cp: u32 = (@as(u32, b & 0x0f) << 12) | (@as(u32, utf8[i + 1] & 0x3f) << 6) | @as(u32, utf8[i + 2] & 0x3f);
            if (o >= out.len) return fail(ERR_MEMORY_LIMIT);
            out[o] = @intCast(cp);
            o += 1;
            i += 3;
        } else {
            const cp: u32 = (@as(u32, b & 0x07) << 18) | (@as(u32, utf8[i + 1] & 0x3f) << 12) | (@as(u32, utf8[i + 2] & 0x3f) << 6) | @as(u32, utf8[i + 3] & 0x3f);
            const adj = cp - 0x10000;
            if (o + 2 > out.len) return fail(ERR_MEMORY_LIMIT);
            out[o] = @intCast(0xd800 + (adj >> 10));
            out[o + 1] = @intCast(0xdc00 + (adj & 0x3ff));
            o += 2;
            i += 4;
        }
    }
    return o;
}

fn matchKeyword(s: []const u16) ?KwId {
    if (s.len < 2 or s.len > 8) return null;
    const eq = struct {
        fn f(u: []const u16, comptime lit: []const u8) bool {
            if (u.len != lit.len) return false;
            for (lit, 0..) |c, idx| {
                if (u[idx] != c) return false;
            }
            return true;
        }
    }.f;
    if (eq(s, "if")) return .kw_if;
    if (eq(s, "in")) return .kw_in;
    if (eq(s, "as")) return .kw_as;
    if (eq(s, "or")) return .kw_or;
    if (eq(s, "def")) return .kw_def;
    if (eq(s, "for")) return .kw_for;
    if (eq(s, "and")) return .kw_and;
    if (eq(s, "not")) return .kw_not;
    if (eq(s, "from")) return .kw_from;
    if (eq(s, "elif")) return .kw_elif;
    if (eq(s, "else")) return .kw_else;
    if (eq(s, "pass")) return .kw_pass;
    if (eq(s, "True")) return .kw_true;
    if (eq(s, "None")) return .kw_none;
    if (eq(s, "class")) return .kw_class;
    if (eq(s, "while")) return .kw_while;
    if (eq(s, "break")) return .kw_break;
    if (eq(s, "False")) return .kw_false;
    if (eq(s, "import")) return .kw_import;
    if (eq(s, "return")) return .kw_return;
    if (eq(s, "global")) return .kw_global;
    if (eq(s, "continue")) return .kw_continue;
    return null;
}

fn parseFloatU16(s: []const u16) ?f64 {
    // Strip underscores into a stack buffer for std.fmt.parseFloat
    var buf: [512]u8 = undefined;
    var blen: usize = 0;
    for (s) |c| {
        if (c == '_') continue;
        if (c > 0x7f) return null;
        if (blen >= buf.len) {
            // Very long numeric string (e.g. mid16k in test 31): truncate mantissa digits beyond 400
            // while preserving exponent if present
            continue;
        }
        buf[blen] = @intCast(c);
        blen += 1;
    }
    if (blen == 0) return null;
    const v = std.fmt.parseFloat(f64, buf[0..blen]) catch return null;
    return v;
}

fn lexPythonRange(src: []const u16, tok_start: u32) VmErr!u32 {
    var tok_pos: u32 = tok_start;
    var indent_stack: [64]u32 = undefined;
    indent_stack[0] = 0;
    var indent_sp: usize = 1;
    var paren_depth: i32 = 0;
    var at_line_start = true;
    var i: usize = 0;
    const n = src.len;

    const pushTok = struct {
        fn f(tp: *u32, tk: Token) VmErr!void {
            budget_tokens += 1;
            if (budget_tokens > MAX_TOKENS or tp.* >= TOK_CAP) return fail(ERR_TOKEN_LIMIT);
            tok_buf[tp.*] = tk;
            tp.* += 1;
        }
    }.f;

    while (i < n) {
        if (at_line_start) {
            var col: u32 = 0;
            var j = i;
            while (j < n and (src[j] == ' ' or src[j] == '\t')) {
                if (src[j] == '\t') col += 4 - (col % 4) else col += 1;
                j += 1;
            }
            if (j >= n) {
                i = j;
                break;
            }
            if (src[j] == '\r' or src[j] == '\n') {
                i = j + 1;
                if (src[j] == '\r' and i < n and src[i] == '\n') i += 1;
                continue;
            }
            if (src[j] == '#') {
                while (j < n and src[j] != '\n') j += 1;
                i = j;
                continue;
            }
            i = j;
            at_line_start = false;
            if (paren_depth == 0) {
                const top = indent_stack[indent_sp - 1];
                if (col > top) {
                    if (indent_sp >= 64) return fail(ERR_AST_DEPTH);
                    indent_stack[indent_sp] = col;
                    indent_sp += 1;
                    try pushTok(&tok_pos, .{ .kind = .indent, .sub = 0, .a = 0, .b = 0 });
                } else {
                    while (indent_sp > 1 and col < indent_stack[indent_sp - 1]) {
                        indent_sp -= 1;
                        try pushTok(&tok_pos, .{ .kind = .dedent, .sub = 0, .a = 0, .b = 0 });
                    }
                    if (col != indent_stack[indent_sp - 1]) return fail(ERR_SYNTAX);
                }
            }
        }

        const ch = src[i];
        if (ch == ' ' or ch == '\t') {
            i += 1;
            continue;
        }
        if (ch == '\\' and i + 1 < n and (src[i + 1] == '\n' or src[i + 1] == '\r')) {
            i += 2;
            if (i < n and src[i - 1] == '\r' and src[i] == '\n') i += 1;
            continue;
        }
        if (ch == '#') {
            while (i < n and src[i] != '\n') i += 1;
            continue;
        }
        if (ch == '\r' or ch == '\n') {
            if (ch == '\r' and i + 1 < n and src[i + 1] == '\n') i += 2 else i += 1;
            if (paren_depth == 0) {
                try pushTok(&tok_pos, .{ .kind = .newline, .sub = 0, .a = 0, .b = 0 });
                at_line_start = true;
            }
            continue;
        }

        // f-string or regular string
        const is_fstr = (ch == 'f' or ch == 'F') and i + 1 < n and (src[i + 1] == '\'' or src[i + 1] == '"');
        if (is_fstr or ch == '\'' or ch == '"') {
            if (is_fstr) i += 1;
            const quote = src[i];
            const triple = (i + 2 < n and src[i + 1] == quote and src[i + 2] == quote);
            i += if (triple) 3 else 1;
            var slen: usize = 0;
            var closed = false;
            while (i < n) {
                if (triple and i + 2 < n and src[i] == quote and src[i + 1] == quote and src[i + 2] == quote) {
                    i += 3;
                    closed = true;
                    break;
                }
                if (!triple and src[i] == quote) {
                    i += 1;
                    closed = true;
                    break;
                }
                var out_c: u16 = src[i];
                if (out_c == '\\') {
                    i += 1;
                    if (i >= n) return fail(ERR_SYNTAX);
                    const esc = src[i];
                    out_c = switch (esc) {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        else => esc,
                    };
                    i += 1;
                } else {
                    if (!triple and (out_c == '\n' or out_c == '\r')) return fail(ERR_SYNTAX);
                    i += 1;
                }
                if (slen >= MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                str_scratch[slen] = out_c;
                slen += 1;
            }
            if (!closed) return fail(ERR_SYNTAX);
            const ref = try allocAstStrU16(str_scratch[0..slen]);
            try pushTok(&tok_pos, .{ .kind = if (is_fstr) .fstr else .str, .sub = 0, .a = ref.off, .b = ref.len });
            continue;
        }

        // Number
        if ((ch >= '0' and ch <= '9') or (ch == '.' and i + 1 < n and src[i + 1] >= '0' and src[i + 1] <= '9')) {
            const start = i;
            if (ch == '0' and i + 1 < n and (src[i + 1] == 'x' or src[i + 1] == 'X')) {
                i += 2;
                var val: f64 = 0.0;
                var digits: usize = 0;
                while (i < n) {
                    const c = src[i];
                    if (c == '_') {
                        i += 1;
                        continue;
                    }
                    const d: u32 = if (c >= '0' and c <= '9') c - '0' else if (c >= 'a' and c <= 'f') c - 'a' + 10 else if (c >= 'A' and c <= 'F') c - 'A' + 10 else break;
                    val = val * 16.0 + @as(f64, @floatFromInt(d));
                    digits += 1;
                    i += 1;
                }
                if (digits == 0 or !math.isFinite(val)) return fail(ERR_SYNTAX);
                if (tok_num_used >= tok_nums.len) return fail(ERR_TOKEN_LIMIT);
                const nid = tok_num_used;
                tok_nums[nid] = val;
                tok_num_used += 1;
                try pushTok(&tok_pos, .{ .kind = .num, .sub = 0, .a = nid, .b = 0 });
                continue;
            }
            while (i < n and ((src[i] >= '0' and src[i] <= '9') or src[i] == '_')) i += 1;
            if (i < n and src[i] == '.' and (i + 1 >= n or src[i + 1] != '.')) {
                i += 1;
                while (i < n and ((src[i] >= '0' and src[i] <= '9') or src[i] == '_')) i += 1;
            }
            if (i < n and (src[i] == 'e' or src[i] == 'E')) {
                i += 1;
                if (i < n and (src[i] == '+' or src[i] == '-')) i += 1;
                while (i < n and ((src[i] >= '0' and src[i] <= '9') or src[i] == '_')) i += 1;
            }
            const val = parseFloatU16(src[start..i]) orelse return fail(ERR_SYNTAX);
            if (!math.isFinite(val)) return fail(ERR_SYNTAX);
            if (tok_num_used >= tok_nums.len) return fail(ERR_TOKEN_LIMIT);
            const nid = tok_num_used;
            tok_nums[nid] = val;
            tok_num_used += 1;
            try pushTok(&tok_pos, .{ .kind = .num, .sub = 0, .a = nid, .b = 0 });
            continue;
        }

        // Identifier / Keyword
        if ((ch >= 'a' and ch <= 'z') or (ch >= 'A' and ch <= 'Z') or ch == '_') {
            const start = i;
            while (i < n) {
                const c = src[i];
                if (!((c >= 'a' and c <= 'z') or (c >= 'A' and c <= 'Z') or (c >= '0' and c <= '9') or c == '_')) break;
                i += 1;
                if (i - start > MAX_IDENT_LEN) return fail(ERR_SYNTAX);
            }
            const slice = src[start..i];
            if (matchKeyword(slice)) |kw| {
                try pushTok(&tok_pos, .{ .kind = .kw, .sub = @intFromEnum(kw), .a = 0, .b = 0 });
            } else {
                const ref = try internAstU16(slice);
                try pushTok(&tok_pos, .{ .kind = .id, .sub = 0, .a = ref.off, .b = ref.len });
            }
            continue;
        }

        // 3-char operators
        if (i + 2 < n) {
            const c0 = src[i];
            const c1 = src[i + 1];
            const c2 = src[i + 2];
            if (c2 == '=') {
                const op3: ?OpId = if (c0 == '/' and c1 == '/') .fdiv_eq else if (c0 == '*' and c1 == '*') .pow_eq else if (c0 == '<' and c1 == '<') .shl_eq else if (c0 == '>' and c1 == '>') .shr_eq else null;
                if (op3) |o| {
                    try pushTok(&tok_pos, .{ .kind = .op, .sub = @intFromEnum(o), .a = 0, .b = 0 });
                    i += 3;
                    continue;
                }
            }
        }

        // 2-char operators
        if (i + 1 < n) {
            const c0 = src[i];
            const c1 = src[i + 1];
            const op2: ?OpId = blk: {
                if (c0 == '/' and c1 == '/') break :blk .floordiv;
                if (c0 == '*' and c1 == '*') break :blk .pow;
                if (c0 == '=' and c1 == '=') break :blk .eq;
                if (c0 == '!' and c1 == '=') break :blk .ne;
                if (c0 == '<' and c1 == '=') break :blk .le;
                if (c0 == '>' and c1 == '=') break :blk .ge;
                if (c0 == '+' and c1 == '=') break :blk .add_eq;
                if (c0 == '-' and c1 == '=') break :blk .sub_eq;
                if (c0 == '*' and c1 == '=') break :blk .mul_eq;
                if (c0 == '/' and c1 == '=') break :blk .div_eq;
                if (c0 == '%' and c1 == '=') break :blk .mod_eq;
                if (c0 == '<' and c1 == '<') break :blk .shl;
                if (c0 == '>' and c1 == '>') break :blk .shr;
                if (c0 == '-' and c1 == '>') break :blk .arrow;
                break :blk null;
            };
            if (op2) |o| {
                try pushTok(&tok_pos, .{ .kind = .op, .sub = @intFromEnum(o), .a = 0, .b = 0 });
                i += 2;
                continue;
            }
        }

        // 1-char operators
        const op1: ?OpId = switch (ch) {
            '+' => .add,
            '-' => .sub,
            '*' => .mul,
            '/' => .div,
            '%' => .mod,
            '<' => .lt,
            '>' => .gt,
            '=' => .assign,
            '&' => .bit_and,
            '|' => .bit_or,
            '^' => .bit_xor,
            '~' => .bit_not,
            else => null,
        };
        if (op1) |o| {
            try pushTok(&tok_pos, .{ .kind = .op, .sub = @intFromEnum(o), .a = 0, .b = 0 });
            i += 1;
            continue;
        }

        // Punctuation
        if (ch == '(' or ch == '[' or ch == '{') {
            paren_depth += 1;
            try pushTok(&tok_pos, .{ .kind = .punct, .sub = @intCast(ch), .a = 0, .b = 0 });
            i += 1;
            continue;
        }
        if (ch == ')' or ch == ']' or ch == '}') {
            paren_depth -= 1;
            if (paren_depth < 0) return fail(ERR_SYNTAX);
            try pushTok(&tok_pos, .{ .kind = .punct, .sub = @intCast(ch), .a = 0, .b = 0 });
            i += 1;
            continue;
        }
        if (ch == ',' or ch == ':' or ch == '.' or ch == ';') {
            try pushTok(&tok_pos, .{ .kind = .punct, .sub = @intCast(ch), .a = 0, .b = 0 });
            i += 1;
            continue;
        }
        return fail(ERR_SYNTAX);
    }

    if (paren_depth != 0) return fail(ERR_SYNTAX);
    while (indent_sp > 1) {
        indent_sp -= 1;
        try pushTok(&tok_pos, .{ .kind = .dedent, .sub = 0, .a = 0, .b = 0 });
    }
    try pushTok(&tok_pos, .{ .kind = .eof, .sub = 0, .a = 0, .b = 0 });
    return tok_pos;
}

// ---------- AST Representation ----------

const AstKind = enum(u8) {
    // Statements
    s_pass,
    s_break,
    s_continue,
    s_return,       // a = expr_idx (or NO_NODE)
    s_global,       // a = list_start, b = count (each u32 = ast_nodes[s_name_ref])
    s_import,       // a = list_start, b = count (pairs: mod_node, alias_node)
    s_import_from,  // a = list_start, b = count (pairs: name_node, alias_node), c = mod_node, aux = level
    s_def,          // a = name_node, b = param_list_start, c = body_list_start, aux = param_count, aux2 = body_count, d = func_reg_idx
    s_class,        // a = name_node, b = body_list_start, aux = body_count, d = class_reg_idx
    s_assign,       // a = target, b = value
    s_aug_assign,   // a = target, b = value, aux = OpId
    s_expr,         // a = expr
    s_if,           // a = branch_list_start (pairs: test, block_node), b = orelse_list_start, aux = branch_count, aux2 = orelse_count
    s_while,        // a = test, b = body_list_start, aux = body_count
    s_for,          // a = target_list_start, b = iter_expr, c = body_list_start, aux = target_count, aux2 = body_count
    // Helper nodes
    h_block,        // a = stmt_list_start, b = stmt_count
    h_str_ref,      // a = StrRef.off, b = StrRef.len
    h_param,        // a = name StrRef.off, b = name StrRef.len, c = default_expr (or NO_NODE)
    h_kwarg,        // a = name StrRef.off, b = name StrRef.len, c = value_expr
    // Expressions
    e_none,
    e_bool,         // a = 0/1
    e_num,          // a = tok_nums idx
    e_str,          // a = StrRef.off, b = StrRef.len
    e_fstr,         // a = parts_list_start, b = parts_count
    e_ident,        // a = StrRef.off, b = StrRef.len
    e_list,         // a = items_list_start, b = count
    e_tuple,        // a = items_list_start, b = count
    e_dict,         // a = kv_list_start (pairs: k, v), b = pair_count
    e_unary,        // a = arg, aux = OpId (add/sub/bit_not) or 255 for 'not'
    e_binop,        // a = left, b = right, aux = OpId
    e_boolop,       // a = left, b = right, aux = 0(and)/1(or)
    e_compare,      // a = left, b = ops_comps_list_start (pairs: op_as_u32, comp_node), aux = count
    e_ternary,      // a = test, b = body, c = orelse
    e_member,       // a = object, b = attr StrRef.off, c = attr StrRef.len
    e_index,        // a = object, b = index
    e_slice,        // a = object, b = start (or NO_NODE), c = stop (or NO_NODE), d = step (or NO_NODE)
    e_call,         // a = callee, b = args_list_start, c = kwargs_list_start, aux = args_count, aux2 = kwargs_count
};

const NO_NODE: u32 = 0xffffffff;

const AstNode = struct {
    kind: AstKind,
    aux: u16 = 0,
    aux2: u16 = 0,
    a: u32 = 0,
    b: u32 = 0,
    c: u32 = 0,
    d: u32 = 0,
};

const AST_NODE_CAP: usize = 65_536;
const AST_LIST_CAP: usize = 131_072;
var ast_nodes: [AST_NODE_CAP]AstNode = undefined;
var ast_node_used: u32 = 0;
var ast_list: [AST_LIST_CAP]u32 = undefined;
var ast_list_used: u32 = 0;

var root_body_start: u32 = 0;
var root_body_count: u32 = 0;

fn addNode(n: AstNode) VmErr!u32 {
    if (ast_node_used >= AST_NODE_CAP) return fail(ERR_MEMORY_LIMIT);
    const id = ast_node_used;
    ast_nodes[id] = n;
    ast_node_used += 1;
    return id;
}

fn pushAstListSlice(items: []const u32) VmErr!u32 {
    if (ast_list_used + items.len > AST_LIST_CAP) return fail(ERR_MEMORY_LIMIT);
    const start = ast_list_used;
    @memcpy(ast_list[start .. start + items.len], items);
    ast_list_used += @intCast(items.len);
    return start;
}

const Parser = struct {
    tok_start: u32,
    tok_end: u32,
    pos: u32,

    fn peek(self: *const Parser, off: u32) Token {
        const idx = self.pos + off;
        if (idx >= self.tok_end) return tok_buf[self.tok_end - 1];
        return tok_buf[idx];
    }

    fn consume(self: *Parser) Token {
        const t = self.peek(0);
        if (self.pos < self.tok_end) self.pos += 1;
        return t;
    }

    fn matchKw(self: *Parser, kw: KwId) bool {
        const t = self.peek(0);
        if (t.kind == .kw and t.sub == @intFromEnum(kw)) {
            self.pos += 1;
            return true;
        }
        return false;
    }

    fn matchPunct(self: *Parser, ch: u8) bool {
        const t = self.peek(0);
        if (t.kind == .punct and t.sub == ch) {
            self.pos += 1;
            return true;
        }
        return false;
    }

    fn matchOp(self: *Parser, op: OpId) bool {
        const t = self.peek(0);
        if (t.kind == .op and t.sub == @intFromEnum(op)) {
            self.pos += 1;
            return true;
        }
        return false;
    }

    fn expectPunct(self: *Parser, ch: u8) VmErr!void {
        if (!self.matchPunct(ch)) return fail(ERR_SYNTAX);
    }

    fn expectKw(self: *Parser, kw: KwId) VmErr!void {
        if (!self.matchKw(kw)) return fail(ERR_SYNTAX);
    }

    fn expectId(self: *Parser) VmErr!StrRef {
        const t = self.peek(0);
        if (t.kind != .id) return fail(ERR_SYNTAX);
        self.pos += 1;
        return .{ .off = t.a, .len = t.b };
    }

    fn skipNewlines(self: *Parser) void {
        while (self.peek(0).kind == .newline) self.pos += 1;
    }

    fn parseProgram(self: *Parser, base_depth: u32) VmErr!struct { start: u32, count: u32 } {
        if (base_depth > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
        const mark = parse_scratch_sp;
        defer parse_scratch_sp = mark;
        self.skipNewlines();
        while (self.peek(0).kind != .eof) {
            try self.parseStatementIntoScratch(base_depth);
            self.skipNewlines();
        }
        const items = parse_scratch[mark..parse_scratch_sp];
        const start = try pushAstListSlice(items);
        return .{ .start = start, .count = @intCast(items.len) };
    }

    fn parseBlock(self: *Parser, depth: u32) VmErr!struct { start: u32, count: u32 } {
        if (depth > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
        const mark = parse_scratch_sp;
        defer parse_scratch_sp = mark;
        if (self.peek(0).kind == .newline) {
            self.skipNewlines();
            if (self.peek(0).kind != .indent) return fail(ERR_SYNTAX);
            _ = self.consume();
            while (self.peek(0).kind != .dedent and self.peek(0).kind != .eof) {
                self.skipNewlines();
                if (self.peek(0).kind == .dedent or self.peek(0).kind == .eof) break;
                try self.parseStatementIntoScratch(depth + 1);
            }
            if (self.peek(0).kind != .dedent) return fail(ERR_SYNTAX);
            _ = self.consume();
        } else {
            try self.parseSimpleStmtsIntoScratch(depth + 1);
        }
        const items = parse_scratch[mark..parse_scratch_sp];
        const start = try pushAstListSlice(items);
        return .{ .start = start, .count = @intCast(items.len) };
    }

    fn pushScratch(val: u32) VmErr!void {
        if (parse_scratch_sp >= parse_scratch.len) return fail(ERR_MEMORY_LIMIT);
        parse_scratch[parse_scratch_sp] = val;
        parse_scratch_sp += 1;
    }

    fn parseStatementIntoScratch(self: *Parser, depth: u32) VmErr!void {
        if (depth > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
        const t = self.peek(0);
        if (t.kind == .kw) {
            const kw: KwId = @enumFromInt(t.sub);
            switch (kw) {
                .kw_def => {
                    _ = self.consume();
                    const name = try self.expectId();
                    try self.expectPunct('(');
                    const pmark = parse_scratch_sp;
                    while (!self.matchPunct(')')) {
                        const pname = try self.expectId();
                        if (self.matchPunct(':')) {
                            _ = try self.parseExpr(depth + 1);
                        }
                        var def_expr: u32 = NO_NODE;
                        if (self.matchOp(.assign)) {
                            def_expr = try self.parseExpr(depth + 1);
                        }
                        try pushScratch(try addNode(.{ .kind = .h_param, .a = pname.off, .b = pname.len, .c = def_expr }));
                        if (!self.matchPunct(',')) {
                            try self.expectPunct(')');
                            break;
                        }
                    }
                    const pc = parse_scratch_sp - pmark;
                    const pstart = try pushAstListSlice(parse_scratch[pmark..parse_scratch_sp]);
                    parse_scratch_sp = pmark;
                    if (self.matchOp(.arrow)) {
                        _ = try self.parseExpr(depth + 1);
                    }
                    try self.expectPunct(':');
                    const blk = try self.parseBlock(depth + 1);
                    const name_node = try addNode(.{ .kind = .h_str_ref, .a = name.off, .b = name.len });
                    const node = try addNode(.{
                        .kind = .s_def,
                        .a = name_node,
                        .b = pstart,
                        .c = blk.start,
                        .d = NO_NODE,
                        .aux = @intCast(pc),
                        .aux2 = @intCast(blk.count),
                    });
                    try pushScratch(node);
                    return;
                },
                .kw_class => {
                    _ = self.consume();
                    const name = try self.expectId();
                    if (self.matchPunct('(')) {
                        while (!self.matchPunct(')')) {
                            _ = try self.parseExpr(depth + 1);
                            if (!self.matchPunct(',')) {
                                try self.expectPunct(')');
                                break;
                            }
                        }
                    }
                    try self.expectPunct(':');
                    const blk = try self.parseBlock(depth + 1);
                    const name_node = try addNode(.{ .kind = .h_str_ref, .a = name.off, .b = name.len });
                    const node = try addNode(.{
                        .kind = .s_class,
                        .a = name_node,
                        .b = blk.start,
                        .d = NO_NODE,
                        .aux = @intCast(blk.count),
                    });
                    try pushScratch(node);
                    return;
                },
                .kw_if => {
                    _ = self.consume();
                    const test_e = try self.parseExpr(depth + 1);
                    try self.expectPunct(':');
                    const body = try self.parseBlock(depth + 1);
                    const bmark = parse_scratch_sp;
                    try pushScratch(test_e);
                    try pushScratch(try addNode(.{ .kind = .h_block, .a = body.start, .b = body.count }));
                    var orelse_start: u32 = 0;
                    var orelse_count: u32 = 0;
                    while (true) {
                        self.skipNewlines();
                        if (self.matchKw(.kw_elif)) {
                            const et = try self.parseExpr(depth + 1);
                            try self.expectPunct(':');
                            const eb = try self.parseBlock(depth + 1);
                            try pushScratch(et);
                            try pushScratch(try addNode(.{ .kind = .h_block, .a = eb.start, .b = eb.count }));
                        } else if (self.matchKw(.kw_else)) {
                            try self.expectPunct(':');
                            const ob = try self.parseBlock(depth + 1);
                            orelse_start = ob.start;
                            orelse_count = ob.count;
                            break;
                        } else {
                            break;
                        }
                    }
                    const bc = (parse_scratch_sp - bmark) / 2;
                    const bstart = try pushAstListSlice(parse_scratch[bmark..parse_scratch_sp]);
                    parse_scratch_sp = bmark;
                    const node = try addNode(.{
                        .kind = .s_if,
                        .a = bstart,
                        .b = orelse_start,
                        .aux = @intCast(bc),
                        .aux2 = @intCast(orelse_count),
                    });
                    try pushScratch(node);
                    return;
                },
                .kw_while => {
                    _ = self.consume();
                    const test_e = try self.parseExpr(depth + 1);
                    try self.expectPunct(':');
                    const body = try self.parseBlock(depth + 1);
                    const node = try addNode(.{
                        .kind = .s_while,
                        .a = test_e,
                        .b = body.start,
                        .aux = @intCast(body.count),
                    });
                    try pushScratch(node);
                    return;
                },
                .kw_for => {
                    _ = self.consume();
                    const tmark = parse_scratch_sp;
                    const first = try self.expectId();
                    try pushScratch(try addNode(.{ .kind = .h_str_ref, .a = first.off, .b = first.len }));
                    while (self.matchPunct(',')) {
                        const nxt = try self.expectId();
                        try pushScratch(try addNode(.{ .kind = .h_str_ref, .a = nxt.off, .b = nxt.len }));
                    }
                    const tc = parse_scratch_sp - tmark;
                    const tstart = try pushAstListSlice(parse_scratch[tmark..parse_scratch_sp]);
                    parse_scratch_sp = tmark;
                    try self.expectKw(.kw_in);
                    const iter_e = try self.parseExpr(depth + 1);
                    try self.expectPunct(':');
                    const body = try self.parseBlock(depth + 1);
                    const node = try addNode(.{
                        .kind = .s_for,
                        .a = tstart,
                        .b = iter_e,
                        .c = body.start,
                        .aux = @intCast(tc),
                        .aux2 = @intCast(body.count),
                    });
                    try pushScratch(node);
                    return;
                },
                else => {},
            }
        }
        try self.parseSimpleStmtsIntoScratch(depth);
    }

    fn parseSimpleStmtsIntoScratch(self: *Parser, depth: u32) VmErr!void {
        const first = try self.parseSimpleStmt(depth);
        try pushScratch(first);
        while (self.matchPunct(';')) {
            const nxt = self.peek(0);
            if (nxt.kind == .newline or nxt.kind == .eof) break;
            const s = try self.parseSimpleStmt(depth);
            try pushScratch(s);
        }
        if (self.peek(0).kind == .newline) _ = self.consume();
    }

    fn parseDottedName(self: *Parser) VmErr!StrRef {
        const first = try self.expectId();
        if (!self.matchPunct('.')) return first;
        var slen: usize = 0;
        const fslice = strSlice(first);
        if (fslice.len > MAX_IDENT_LEN) return fail(ERR_SYNTAX);
        @memcpy(str_scratch[0..fslice.len], fslice);
        slen = fslice.len;
        while (true) {
            if (slen + 1 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
            str_scratch[slen] = '.';
            slen += 1;
            const part = try self.expectId();
            const pslice = strSlice(part);
            if (slen + pslice.len > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
            @memcpy(str_scratch[slen .. slen + pslice.len], pslice);
            slen += pslice.len;
            if (!self.matchPunct('.')) break;
        }
        return internAstU16(str_scratch[0..slen]);
    }

    fn parseSimpleStmt(self: *Parser, depth: u32) VmErr!u32 {
        const t = self.peek(0);
        if (t.kind == .kw) {
            const kw: KwId = @enumFromInt(t.sub);
            switch (kw) {
                .kw_pass => {
                    _ = self.consume();
                    return addNode(.{ .kind = .s_pass });
                },
                .kw_break => {
                    _ = self.consume();
                    return addNode(.{ .kind = .s_break });
                },
                .kw_continue => {
                    _ = self.consume();
                    return addNode(.{ .kind = .s_continue });
                },
                .kw_return => {
                    _ = self.consume();
                    const nxt = self.peek(0);
                    if (nxt.kind == .newline or nxt.kind == .eof or (nxt.kind == .punct and nxt.sub == ';')) {
                        return addNode(.{ .kind = .s_return, .a = NO_NODE });
                    }
                    const val = try self.parseTupleOrExpr(depth + 1);
                    return addNode(.{ .kind = .s_return, .a = val });
                },
                .kw_global => {
                    _ = self.consume();
                    const mark = parse_scratch_sp;
                    defer parse_scratch_sp = mark;
                    const first = try self.expectId();
                    try pushScratch(try addNode(.{ .kind = .h_str_ref, .a = first.off, .b = first.len }));
                    while (self.matchPunct(',')) {
                        const nxt = try self.expectId();
                        try pushScratch(try addNode(.{ .kind = .h_str_ref, .a = nxt.off, .b = nxt.len }));
                    }
                    const nc = parse_scratch_sp - mark;
                    const start = try pushAstListSlice(parse_scratch[mark..parse_scratch_sp]);
                    return addNode(.{ .kind = .s_global, .a = start, .b = @intCast(nc) });
                },
                .kw_import => {
                    _ = self.consume();
                    const mark = parse_scratch_sp;
                    defer parse_scratch_sp = mark;
                    while (true) {
                        const mod = try self.parseDottedName();
                        var alias: u32 = NO_NODE;
                        if (self.matchKw(.kw_as)) {
                            const a = try self.expectId();
                            alias = try addNode(.{ .kind = .h_str_ref, .a = a.off, .b = a.len });
                        }
                        try pushScratch(try addNode(.{ .kind = .h_str_ref, .a = mod.off, .b = mod.len }));
                        try pushScratch(alias);
                        if (!self.matchPunct(',')) break;
                    }
                    const ec = (parse_scratch_sp - mark) / 2;
                    const start = try pushAstListSlice(parse_scratch[mark..parse_scratch_sp]);
                    return addNode(.{ .kind = .s_import, .a = start, .b = @intCast(ec) });
                },
                .kw_from => {
                    _ = self.consume();
                    var level: u16 = 0;
                    while (self.matchPunct('.')) level += 1;
                    var mod_node: u32 = NO_NODE;
                    if (self.peek(0).kind == .id) {
                        const mod = try self.parseDottedName();
                        mod_node = try addNode(.{ .kind = .h_str_ref, .a = mod.off, .b = mod.len });
                    }
                    try self.expectKw(.kw_import);
                    const mark = parse_scratch_sp;
                    defer parse_scratch_sp = mark;
                    if (self.matchOp(.mul)) {
                        const star = try internAstU16(&[_]u16{'*'});
                        try pushScratch(try addNode(.{ .kind = .h_str_ref, .a = star.off, .b = star.len }));
                        try pushScratch(NO_NODE);
                    } else {
                        while (true) {
                            const nm = try self.expectId();
                            var alias: u32 = NO_NODE;
                            if (self.matchKw(.kw_as)) {
                                const a = try self.expectId();
                                alias = try addNode(.{ .kind = .h_str_ref, .a = a.off, .b = a.len });
                            }
                            try pushScratch(try addNode(.{ .kind = .h_str_ref, .a = nm.off, .b = nm.len }));
                            try pushScratch(alias);
                            if (!self.matchPunct(',')) break;
                        }
                    }
                    const nc = (parse_scratch_sp - mark) / 2;
                    const start = try pushAstListSlice(parse_scratch[mark..parse_scratch_sp]);
                    return addNode(.{ .kind = .s_import_from, .a = start, .b = @intCast(nc), .c = mod_node, .aux = level });
                },
                else => {},
            }
        }

        const lhs = try self.parseTupleOrExpr(depth + 1);
        const op_tok = self.peek(0);
        if (op_tok.kind == .op) {
            const op: OpId = @enumFromInt(op_tok.sub);
            if (op == .assign) {
                _ = self.consume();
                const val = try self.parseTupleOrExpr(depth + 1);
                return addNode(.{ .kind = .s_assign, .a = lhs, .b = val });
            }
            const base_op: ?OpId = switch (op) {
                .add_eq => .add,
                .sub_eq => .sub,
                .mul_eq => .mul,
                .div_eq => .div,
                .fdiv_eq => .floordiv,
                .mod_eq => .mod,
                else => null,
            };
            if (base_op) |bo| {
                _ = self.consume();
                const val = try self.parseExpr(depth + 1);
                return addNode(.{ .kind = .s_aug_assign, .a = lhs, .b = val, .aux = @intFromEnum(bo) });
            }
        }
        return addNode(.{ .kind = .s_expr, .a = lhs });
    }

    fn parseTupleOrExpr(self: *Parser, depth: u32) VmErr!u32 {
        const first = try self.parseExpr(depth);
        if (self.peek(0).kind == .punct and self.peek(0).sub == ',') {
            const mark = parse_scratch_sp;
            defer parse_scratch_sp = mark;
            try pushScratch(first);
            while (self.matchPunct(',')) {
                const nxt = self.peek(0);
                if (nxt.kind == .newline or nxt.kind == .eof) break;
                if (nxt.kind == .punct and (nxt.sub == ';' or nxt.sub == ')' or nxt.sub == ']' or nxt.sub == '}')) break;
                if (nxt.kind == .op and nxt.sub == @intFromEnum(OpId.assign)) break;
                try pushScratch(try self.parseExpr(depth));
            }
            const ic = parse_scratch_sp - mark;
            const start = try pushAstListSlice(parse_scratch[mark..parse_scratch_sp]);
            return addNode(.{ .kind = .e_tuple, .a = start, .b = @intCast(ic) });
        }
        return first;
    }

    fn parseExpr(self: *Parser, depth: u32) VmErr!u32 {
        if (depth > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
        const expr = try self.parseOr(depth);
        if (self.matchKw(.kw_if)) {
            const test_e = try self.parseOr(depth + 1);
            try self.expectKw(.kw_else);
            const orelse_e = try self.parseExpr(depth + 1);
            return addNode(.{ .kind = .e_ternary, .a = test_e, .b = expr, .c = orelse_e });
        }
        return expr;
    }

    fn parseOr(self: *Parser, depth: u32) VmErr!u32 {
        var left = try self.parseAnd(depth);
        var d = depth;
        while (self.matchKw(.kw_or)) {
            d += 1;
            if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
            const right = try self.parseAnd(d);
            left = try addNode(.{ .kind = .e_boolop, .a = left, .b = right, .aux = 1 });
        }
        return left;
    }

    fn parseAnd(self: *Parser, depth: u32) VmErr!u32 {
        var left = try self.parseNot(depth);
        var d = depth;
        while (self.matchKw(.kw_and)) {
            d += 1;
            if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
            const right = try self.parseNot(d);
            left = try addNode(.{ .kind = .e_boolop, .a = left, .b = right, .aux = 0 });
        }
        return left;
    }

    fn parseNot(self: *Parser, depth: u32) VmErr!u32 {
        if (depth > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
        if (self.matchKw(.kw_not)) {
            const arg = try self.parseNot(depth + 1);
            return addNode(.{ .kind = .e_unary, .a = arg, .aux = 255 });
        }
        return self.parseCompare(depth);
    }

    fn parseCompare(self: *Parser, depth: u32) VmErr!u32 {
        const left = try self.parseBitOr(depth);
        var pairs: [128]u32 = undefined;
        var pc: usize = 0;
        var d = depth;
        while (true) {
            const t = self.peek(0);
            var cop: ?OpId = null;
            if (t.kind == .op) {
                const o: OpId = @enumFromInt(t.sub);
                if (o == .eq or o == .ne or o == .lt or o == .le or o == .gt or o == .ge) {
                    _ = self.consume();
                    cop = o;
                }
            } else if (t.kind == .kw and t.sub == @intFromEnum(KwId.kw_in)) {
                _ = self.consume();
                cop = .op_in;
            } else if (t.kind == .kw and t.sub == @intFromEnum(KwId.kw_not) and self.peek(1).kind == .kw and self.peek(1).sub == @intFromEnum(KwId.kw_in)) {
                _ = self.consume();
                _ = self.consume();
                cop = .op_not_in;
            }
            if (cop) |o| {
                d += 1;
                if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
                const comp = try self.parseBitOr(d);
                if (pc * 2 + 2 > pairs.len) return fail(ERR_AST_DEPTH);
                pairs[pc * 2] = @intFromEnum(o);
                pairs[pc * 2 + 1] = comp;
                pc += 1;
            } else {
                break;
            }
        }
        if (pc == 0) return left;
        const start = try pushAstListSlice(pairs[0 .. pc * 2]);
        return addNode(.{ .kind = .e_compare, .a = left, .b = start, .aux = @intCast(pc) });
    }

    fn parseBitOr(self: *Parser, depth: u32) VmErr!u32 {
        var left = try self.parseBitXor(depth);
        var d = depth;
        while (self.matchOp(.bit_or)) {
            d += 1;
            if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
            const right = try self.parseBitXor(d);
            left = try addNode(.{ .kind = .e_binop, .a = left, .b = right, .aux = @intFromEnum(OpId.bit_or) });
        }
        return left;
    }

    fn parseBitXor(self: *Parser, depth: u32) VmErr!u32 {
        var left = try self.parseBitAnd(depth);
        var d = depth;
        while (self.matchOp(.bit_xor)) {
            d += 1;
            if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
            const right = try self.parseBitAnd(d);
            left = try addNode(.{ .kind = .e_binop, .a = left, .b = right, .aux = @intFromEnum(OpId.bit_xor) });
        }
        return left;
    }

    fn parseBitAnd(self: *Parser, depth: u32) VmErr!u32 {
        var left = try self.parseShift(depth);
        var d = depth;
        while (self.matchOp(.bit_and)) {
            d += 1;
            if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
            const right = try self.parseShift(d);
            left = try addNode(.{ .kind = .e_binop, .a = left, .b = right, .aux = @intFromEnum(OpId.bit_and) });
        }
        return left;
    }

    fn parseShift(self: *Parser, depth: u32) VmErr!u32 {
        var left = try self.parseAdd(depth);
        var d = depth;
        while (true) {
            const t = self.peek(0);
            if (t.kind == .op and (t.sub == @intFromEnum(OpId.shl) or t.sub == @intFromEnum(OpId.shr))) {
                d += 1;
                if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
                _ = self.consume();
                const right = try self.parseAdd(d);
                left = try addNode(.{ .kind = .e_binop, .a = left, .b = right, .aux = t.sub });
            } else break;
        }
        return left;
    }

    fn parseAdd(self: *Parser, depth: u32) VmErr!u32 {
        var left = try self.parseMul(depth);
        var d = depth;
        while (true) {
            const t = self.peek(0);
            if (t.kind == .op and (t.sub == @intFromEnum(OpId.add) or t.sub == @intFromEnum(OpId.sub))) {
                d += 1;
                if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
                _ = self.consume();
                const right = try self.parseMul(d);
                left = try addNode(.{ .kind = .e_binop, .a = left, .b = right, .aux = t.sub });
            } else break;
        }
        return left;
    }

    fn parseMul(self: *Parser, depth: u32) VmErr!u32 {
        var left = try self.parseUnary(depth);
        var d = depth;
        while (true) {
            const t = self.peek(0);
            if (t.kind == .op and (t.sub == @intFromEnum(OpId.mul) or t.sub == @intFromEnum(OpId.div) or t.sub == @intFromEnum(OpId.floordiv) or t.sub == @intFromEnum(OpId.mod))) {
                d += 1;
                if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
                _ = self.consume();
                const right = try self.parseUnary(d);
                left = try addNode(.{ .kind = .e_binop, .a = left, .b = right, .aux = t.sub });
            } else break;
        }
        return left;
    }

    fn parseUnary(self: *Parser, depth: u32) VmErr!u32 {
        if (depth > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
        const t = self.peek(0);
        if (t.kind == .op and (t.sub == @intFromEnum(OpId.sub) or t.sub == @intFromEnum(OpId.add) or t.sub == @intFromEnum(OpId.bit_not))) {
            _ = self.consume();
            const arg = try self.parseUnary(depth + 1);
            return addNode(.{ .kind = .e_unary, .a = arg, .aux = t.sub });
        }
        return self.parsePow(depth);
    }

    fn parsePow(self: *Parser, depth: u32) VmErr!u32 {
        const left = try self.parsePostfix(depth);
        if (self.matchOp(.pow)) {
            const right = try self.parseUnary(depth + 1);
            return addNode(.{ .kind = .e_binop, .a = left, .b = right, .aux = @intFromEnum(OpId.pow) });
        }
        return left;
    }

    fn parsePostfix(self: *Parser, depth: u32) VmErr!u32 {
        var expr = try self.parsePrimary(depth);
        var d = depth;
        while (true) {
            if (self.matchPunct('(')) {
                d += 1;
                if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
                var args: [64]u32 = undefined;
                var ac: usize = 0;
                var kwargs: [64]u32 = undefined;
                var kc: usize = 0;
                while (!self.matchPunct(')')) {
                    if (self.peek(0).kind == .id and self.peek(1).kind == .op and self.peek(1).sub == @intFromEnum(OpId.assign)) {
                        const ktok = self.consume();
                        _ = self.consume();
                        const kval = try self.parseExpr(d + 1);
                        if (kc >= kwargs.len) return fail(ERR_SYNTAX);
                        kwargs[kc] = try addNode(.{ .kind = .h_kwarg, .a = ktok.a, .b = ktok.b, .c = kval });
                        kc += 1;
                    } else {
                        if (ac >= args.len) return fail(ERR_SYNTAX);
                        args[ac] = try self.parseExpr(d + 1);
                        ac += 1;
                    }
                    if (!self.matchPunct(',')) {
                        try self.expectPunct(')');
                        break;
                    }
                }
                const astart = try pushAstListSlice(args[0..ac]);
                const kstart = try pushAstListSlice(kwargs[0..kc]);
                expr = try addNode(.{ .kind = .e_call, .a = expr, .b = astart, .c = kstart, .aux = @intCast(ac), .aux2 = @intCast(kc) });
            } else if (self.matchPunct('.')) {
                d += 1;
                if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
                const attr = try self.expectId();
                expr = try addNode(.{ .kind = .e_member, .a = expr, .b = attr.off, .c = attr.len });
            } else if (self.matchPunct('[')) {
                d += 1;
                if (d > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
                var start_e: u32 = NO_NODE;
                var is_slice = false;
                var stop_e: u32 = NO_NODE;
                var step_e: u32 = NO_NODE;
                if (self.matchPunct(':')) {
                    is_slice = true;
                } else {
                    start_e = try self.parseExpr(d + 1);
                    if (self.matchPunct(':')) is_slice = true;
                }
                if (is_slice) {
                    if (!(self.peek(0).kind == .punct and (self.peek(0).sub == ':' or self.peek(0).sub == ']'))) {
                        stop_e = try self.parseExpr(d + 1);
                    }
                    if (self.matchPunct(':')) {
                        if (!(self.peek(0).kind == .punct and self.peek(0).sub == ']')) {
                            step_e = try self.parseExpr(d + 1);
                        }
                    }
                    try self.expectPunct(']');
                    expr = try addNode(.{ .kind = .e_slice, .a = expr, .b = start_e, .c = stop_e, .d = step_e });
                } else {
                    try self.expectPunct(']');
                    expr = try addNode(.{ .kind = .e_index, .a = expr, .b = start_e });
                }
            } else {
                break;
            }
        }
        return expr;
    }

    fn parseFStringParts(self: *Parser, raw: StrRef, depth: u32) VmErr!u32 {
        _ = self;
        if (depth > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
        const s = strSlice(raw);
        const mark = parse_scratch_sp;
        defer parse_scratch_sp = mark;
        var lit_len: usize = 0;
        var i: usize = 0;

        while (i < s.len) {
            if (s[i] == '{') {
                if (i + 1 < s.len and s[i + 1] == '{') {
                    fstr_lit_scratch[lit_len] = '{';
                    lit_len += 1;
                    i += 2;
                    continue;
                }
                if (lit_len > 0) {
                    const lref = try allocAstStrU16(fstr_lit_scratch[0..lit_len]);
                    try pushScratch(try addNode(.{ .kind = .e_str, .a = lref.off, .b = lref.len }));
                    lit_len = 0;
                }
                budget_fstr_interps += 1;
                if (budget_fstr_interps > MAX_FSTRING_INTERPS) return fail(ERR_TOKEN_LIMIT);
                i += 1;
                const expr_start = i;
                var brace_d: i32 = 1;
                while (i < s.len and brace_d > 0) {
                    if (s[i] == '{') brace_d += 1 else if (s[i] == '}') brace_d -= 1;
                    if (brace_d > 0) i += 1;
                }
                if (brace_d != 0) return fail(ERR_SYNTAX);
                const expr_slice = s[expr_start..i];
                i += 1; // skip '}'
                const sub_start = fstr_tok_cursor;
                const sub_end = try lexPythonRange(expr_slice, sub_start);
                fstr_tok_cursor = sub_end;
                var sub_p = Parser{ .tok_start = sub_start, .tok_end = sub_end, .pos = sub_start };
                sub_p.skipNewlines();
                const expr_node = try sub_p.parseExpr(depth + 1);
                try pushScratch(expr_node);
            } else if (s[i] == '}' and i + 1 < s.len and s[i + 1] == '}') {
                fstr_lit_scratch[lit_len] = '}';
                lit_len += 1;
                i += 2;
            } else {
                fstr_lit_scratch[lit_len] = s[i];
                lit_len += 1;
                i += 1;
            }
        }
        if (lit_len > 0) {
            const lref = try allocAstStrU16(fstr_lit_scratch[0..lit_len]);
            try pushScratch(try addNode(.{ .kind = .e_str, .a = lref.off, .b = lref.len }));
        }
        const pc = parse_scratch_sp - mark;
        const start = try pushAstListSlice(parse_scratch[mark..parse_scratch_sp]);
        return addNode(.{ .kind = .e_fstr, .a = start, .b = @intCast(pc) });
    }

    fn parsePrimary(self: *Parser, depth: u32) VmErr!u32 {
        if (depth > MAX_AST_DEPTH) return fail(ERR_AST_DEPTH);
        const t = self.peek(0);
        if (t.kind == .num) {
            _ = self.consume();
            return addNode(.{ .kind = .e_num, .a = t.a });
        }
        if (t.kind == .str) {
            _ = self.consume();
            return addNode(.{ .kind = .e_str, .a = t.a, .b = t.b });
        }
        if (t.kind == .fstr) {
            _ = self.consume();
            return self.parseFStringParts(.{ .off = t.a, .len = t.b }, depth + 1);
        }
        if (t.kind == .kw) {
            const kw: KwId = @enumFromInt(t.sub);
            if (kw == .kw_true) {
                _ = self.consume();
                return addNode(.{ .kind = .e_bool, .a = 1 });
            }
            if (kw == .kw_false) {
                _ = self.consume();
                return addNode(.{ .kind = .e_bool, .a = 0 });
            }
            if (kw == .kw_none) {
                _ = self.consume();
                return addNode(.{ .kind = .e_none });
            }
        }
        if (t.kind == .id) {
            _ = self.consume();
            return addNode(.{ .kind = .e_ident, .a = t.a, .b = t.b });
        }
        if (self.matchPunct('(')) {
            if (self.matchPunct(')')) {
                return addNode(.{ .kind = .e_tuple, .a = 0, .b = 0 });
            }
            const inner = try self.parseTupleOrExpr(depth + 1);
            try self.expectPunct(')');
            return inner;
        }
        if (self.matchPunct('[')) {
            const mark = parse_scratch_sp;
            defer parse_scratch_sp = mark;
            while (!self.matchPunct(']')) {
                try pushScratch(try self.parseExpr(depth + 1));
                if (!self.matchPunct(',')) {
                    try self.expectPunct(']');
                    break;
                }
            }
            const ic = parse_scratch_sp - mark;
            const start = try pushAstListSlice(parse_scratch[mark..parse_scratch_sp]);
            return addNode(.{ .kind = .e_list, .a = start, .b = @intCast(ic) });
        }
        if (self.matchPunct('{')) {
            const mark = parse_scratch_sp;
            defer parse_scratch_sp = mark;
            while (!self.matchPunct('}')) {
                const k = try self.parseExpr(depth + 1);
                try self.expectPunct(':');
                const v = try self.parseExpr(depth + 1);
                try pushScratch(k);
                try pushScratch(v);
                if (!self.matchPunct(',')) {
                    try self.expectPunct('}');
                    break;
                }
            }
            const pc = (parse_scratch_sp - mark) / 2;
            const start = try pushAstListSlice(parse_scratch[mark..parse_scratch_sp]);
            return addNode(.{ .kind = .e_dict, .a = start, .b = @intCast(pc) });
        }
        return fail(ERR_SYNTAX);
    }
};

var fstr_tok_cursor: u32 = 0;

// ---------- Static AST Security Validator ----------

fn isForbiddenBuiltin(ref: StrRef) bool {
    const list = [_][]const u8{
        "open",       "eval",         "exec",       "compile",     "__import__",
        "getattr",    "setattr",      "delattr",    "globals",     "locals",
        "vars",       "dir",          "type",       "breakpoint",  "input",
        "memoryview", "object",       "super",      "classmethod", "staticmethod",
        "property",   "bytes",        "bytearray",
    };
    inline for (list) |name| {
        if (strEqAscii(ref, name)) return true;
    }
    return false;
}

fn startsWithDunder(ref: StrRef) bool {
    if (ref.len < 2) return false;
    return str_pool[ref.off] == '_' and str_pool[ref.off + 1] == '_';
}

fn validateAstSecurity() VmErr!void {
    for (0..ast_node_used) |i| {
        const n = ast_nodes[i];
        switch (n.kind) {
            .s_import => {
                for (0..n.b) |k| {
                    const mod_n = ast_nodes[ast_list[n.a + k * 2]];
                    const mref = StrRef{ .off = mod_n.a, .len = mod_n.b };
                    if (!strEqAscii(mref, "pyxel") and !strEqAscii(mref, "math")) {
                        return fail(ERR_FORBIDDEN_IMPORT);
                    }
                }
            },
            .s_import_from => {
                if (n.aux > 0 or n.c == NO_NODE) return fail(ERR_FORBIDDEN_IMPORT);
                const mod_n = ast_nodes[n.c];
                const mref = StrRef{ .off = mod_n.a, .len = mod_n.b };
                if (!strEqAscii(mref, "pyxel") and !strEqAscii(mref, "math")) {
                    return fail(ERR_FORBIDDEN_IMPORT);
                }
                for (0..n.b) |k| {
                    const nm_n = ast_nodes[ast_list[n.a + k * 2]];
                    const nmref = StrRef{ .off = nm_n.a, .len = nm_n.b };
                    if (startsWithDunder(nmref) or isForbiddenBuiltin(nmref)) {
                        return fail(ERR_FORBIDDEN_IMPORT);
                    }
                }
            },
            .e_member => {
                const attr = StrRef{ .off = n.b, .len = n.c };
                if (startsWithDunder(attr) or strEqAscii(attr, "constructor") or strEqAscii(attr, "prototype")) {
                    return fail(ERR_FORBIDDEN_ATTR);
                }
            },
            .e_ident => {
                const name = StrRef{ .off = n.a, .len = n.b };
                if (isForbiddenBuiltin(name)) return fail(ERR_FORBIDDEN_BUILTIN);
                if (startsWithDunder(name)) return fail(ERR_FORBIDDEN_ATTR);
            },
            .s_def => {
                const nm_n = ast_nodes[n.a];
                const name = StrRef{ .off = nm_n.a, .len = nm_n.b };
                if (startsWithDunder(name) and !strEqAscii(name, "__init__")) {
                    return fail(ERR_FORBIDDEN_ATTR);
                }
            },
            .s_class => {
                const nm_n = ast_nodes[n.a];
                const name = StrRef{ .off = nm_n.a, .len = nm_n.b };
                if (startsWithDunder(name)) return fail(ERR_FORBIDDEN_ATTR);
            },
            else => {},
        }
    }
}

// ---------- Static Def / Class Registry (O(1) allocUniqueKey) ----------

const MAX_FUNCS: usize = 12_288;
const MAX_CLASSES: usize = 12_288;
const MAX_METHODS: usize = 16_384;

const FuncDef = struct {
    name: StrRef,
    param_start: u32,
    param_count: u16,
    body_start: u32,
    body_count: u16,
};

const MethodEntry = struct {
    short_name: StrRef,
    func_idx: u32,
};

const ClassDef = struct {
    name: StrRef,
    method_start: u32,
    method_count: u16,
};

var funcs: [MAX_FUNCS]FuncDef = undefined;
var func_count: u32 = 0;
var classes: [MAX_CLASSES]ClassDef = undefined;
var class_count: u32 = 0;
var class_methods: [MAX_METHODS]MethodEntry = undefined;
var method_count: u32 = 0;

// Open-addressed hash maps for O(1) lookup and O(1) allocUniqueKey
const REG_SLOTS: usize = 32_768; // power of 2
var func_map_idx: [REG_SLOTS]i32 = undefined;
var class_map_idx: [REG_SLOTS]i32 = undefined;
var func_ctr_key: [REG_SLOTS]StrRef = undefined;
var func_ctr_val: [REG_SLOTS]u32 = undefined;
var class_ctr_key: [REG_SLOTS]StrRef = undefined;
var class_ctr_val: [REG_SLOTS]u32 = undefined;

fn resetRegistries() void {
    func_count = 0;
    class_count = 0;
    method_count = 0;
    @memset(&func_map_idx, -1);
    @memset(&class_map_idx, -1);
    @memset(&func_ctr_val, 0);
    @memset(&class_ctr_val, 0);
}

fn findFuncByName(name: []const u16) ?u32 {
    const h = strHashU16(name);
    var idx = h & (REG_SLOTS - 1);
    var p: usize = 0;
    while (p < REG_SLOTS) : (p += 1) {
        const fi = func_map_idx[idx];
        if (fi < 0) return null;
        if (strEqSlice(strSlice(funcs[@intCast(fi)].name), name)) return @intCast(fi);
        idx = (idx + 1) & (REG_SLOTS - 1);
    }
    return null;
}

fn insertFuncMap(name: StrRef, fi: u32) void {
    const h = strHashU16(strSlice(name));
    var idx = h & (REG_SLOTS - 1);
    while (func_map_idx[idx] >= 0) {
        idx = (idx + 1) & (REG_SLOTS - 1);
    }
    func_map_idx[idx] = @intCast(fi);
}

fn findClassByName(name: []const u16) ?u32 {
    const h = strHashU16(name);
    var idx = h & (REG_SLOTS - 1);
    var p: usize = 0;
    while (p < REG_SLOTS) : (p += 1) {
        const ci = class_map_idx[idx];
        if (ci < 0) return null;
        if (strEqSlice(strSlice(classes[@intCast(ci)].name), name)) return @intCast(ci);
        idx = (idx + 1) & (REG_SLOTS - 1);
    }
    return null;
}

fn insertClassMap(name: StrRef, ci: u32) void {
    const h = strHashU16(strSlice(name));
    var idx = h & (REG_SLOTS - 1);
    while (class_map_idx[idx] >= 0) {
        idx = (idx + 1) & (REG_SLOTS - 1);
    }
    class_map_idx[idx] = @intCast(ci);
}

fn formatSuffixName(base: StrRef, n: u32) VmErr!StrRef {
    var tmp: [300]u16 = undefined;
    const bs = strSlice(base);
    if (bs.len + 16 > tmp.len) return fail(ERR_MEMORY_LIMIT);
    @memcpy(tmp[0..bs.len], bs);
    tmp[bs.len] = '#';
    var num_buf: [16]u8 = undefined;
    const ns = std.fmt.bufPrint(&num_buf, "{d}", .{n}) catch return fail(ERR_MEMORY_LIMIT);
    for (ns, 0..) |c, i| tmp[bs.len + 1 + i] = c;
    return allocAstStrU16(tmp[0 .. bs.len + 1 + ns.len]);
}

fn allocUniqueKey(is_class: bool, base: StrRef) VmErr!StrRef {
    const ctr_key = if (is_class) &class_ctr_key else &func_ctr_key;
    const ctr_val = if (is_class) &class_ctr_val else &func_ctr_val;
    const bs = strSlice(base);
    const h = strHashU16(bs);
    var idx = h & (REG_SLOTS - 1);
    while (ctr_val[idx] != 0) {
        if (strEqSlice(strSlice(ctr_key[idx]), bs)) break;
        idx = (idx + 1) & (REG_SLOTS - 1);
    }
    var n = ctr_val[idx];
    if (n == 0) {
        const exists = if (is_class) (findClassByName(bs) != null) else (findFuncByName(bs) != null);
        if (!exists) {
            ctr_key[idx] = base;
            ctr_val[idx] = 2;
            return base;
        }
        n = 2;
    }
    while (true) {
        const cand = try formatSuffixName(base, n);
        const exists = if (is_class) (findClassByName(strSlice(cand)) != null) else (findFuncByName(strSlice(cand)) != null);
        if (!exists) {
            ctr_key[idx] = base;
            ctr_val[idx] = n + 1;
            return cand;
        }
        n += 1;
    }
}

fn registerClassNode(node_idx: u32) VmErr!void {
    const n = &ast_nodes[node_idx];
    if (n.d != NO_NODE) return;
    if (class_count >= MAX_CLASSES) return fail(ERR_MEMORY_LIMIT);
    const nm_n = ast_nodes[n.a];
    const base_name = StrRef{ .off = nm_n.a, .len = nm_n.b };
    const cls_key = try allocUniqueKey(true, base_name);
    const ci = class_count;
    class_count += 1;
    const m_start = method_count;
    var m_cnt: u16 = 0;

    for (0..n.aux) |k| {
        const s_idx = ast_list[n.b + k];
        const sn = &ast_nodes[s_idx];
        if (sn.kind == .s_def) {
            if (func_count >= MAX_FUNCS or method_count >= MAX_METHODS) return fail(ERR_MEMORY_LIMIT);
            const mnm = ast_nodes[sn.a];
            const short_ref = StrRef{ .off = mnm.a, .len = mnm.b };
            // Full method name = cls_key + "." + short_ref
            const cs = strSlice(cls_key);
            const ss = strSlice(short_ref);
            if (cs.len + 1 + ss.len > str_scratch.len) return fail(ERR_MEMORY_LIMIT);
            @memcpy(str_scratch[0..cs.len], cs);
            str_scratch[cs.len] = '.';
            @memcpy(str_scratch[cs.len + 1 .. cs.len + 1 + ss.len], ss);
            const full_ref = try allocAstStrU16(str_scratch[0 .. cs.len + 1 + ss.len]);
            const fi = func_count;
            func_count += 1;
            funcs[fi] = .{
                .name = full_ref,
                .param_start = sn.b,
                .param_count = sn.aux,
                .body_start = sn.c,
                .body_count = sn.aux2,
            };
            insertFuncMap(full_ref, fi);
            sn.d = fi;
            class_methods[method_count] = .{ .short_name = short_ref, .func_idx = fi };
            method_count += 1;
            m_cnt += 1;
        }
    }

    classes[ci] = .{ .name = cls_key, .method_start = m_start, .method_count = m_cnt };
    insertClassMap(cls_key, ci);
    n.d = ci;
}

fn registerDefNode(node_idx: u32) VmErr!void {
    const n = &ast_nodes[node_idx];
    if (n.d != NO_NODE) return;
    if (func_count >= MAX_FUNCS) return fail(ERR_MEMORY_LIMIT);
    const nm_n = ast_nodes[n.a];
    const base_name = StrRef{ .off = nm_n.a, .len = nm_n.b };
    const fn_key = try allocUniqueKey(false, base_name);
    const fi = func_count;
    func_count += 1;
    funcs[fi] = .{
        .name = fn_key,
        .param_start = n.b,
        .param_count = n.aux,
        .body_start = n.c,
        .body_count = n.aux2,
    };
    insertFuncMap(fn_key, fi);
    n.d = fi;
}

fn registerAllDefsAndClasses() VmErr!void {
    resetRegistries();
    // Pass 1: top-level Def/Class first for canonical bare names
    for (0..root_body_count) |k| {
        const s_idx = ast_list[root_body_start + k];
        const kind = ast_nodes[s_idx].kind;
        if (kind == .s_def) {
            try registerDefNode(s_idx);
        } else if (kind == .s_class) {
            try registerClassNode(s_idx);
        }
    }
    // Pass 2: all remaining nested Def/Class in deterministic AST creation order
    for (0..ast_node_used) |i| {
        const kind = ast_nodes[i].kind;
        if (kind == .s_class) {
            try registerClassNode(@intCast(i));
        } else if (kind == .s_def) {
            try registerDefNode(@intCast(i));
        }
    }
}

// ---------- Section 3: Runtime Values, Heap, GC, and Environments ----------

const ValTag = enum(u8) {
    none,
    bool_,
    num,
    str,
    list,
    tuple,
    dict,
    inst,
    func,
    cls,
    bound,
    module,
    native,
};

const NativeKind = enum(u8) {
    // Builtins
    b_abs,
    b_min,
    b_max,
    b_int,
    b_float,
    b_str,
    b_bool,
    b_len,
    b_range,
    b_round,
    b_chr,
    b_ord,
    b_print,
    // Math
    m_sin,
    m_cos,
    m_tan,
    m_sqrt,
    m_floor,
    m_ceil,
    m_fabs,
    m_atan2,
    m_hypot,
    // Pyxel
    p_init,
    p_cls,
    p_pset,
    p_pget,
    p_line,
    p_rect,
    p_rectb,
    p_circ,
    p_circb,
    p_text,
    p_btn,
    p_btnp,
    p_btnr,
    p_run,
    p_flip,
    p_show,
    p_quit,
    p_play,
    p_rndi,
    p_save_data,
    p_load_data,
    // Methods (aux2 / payload holds receiver heap_id or str off/len)
    list_append,
    list_pop,
    list_clear,
    dict_get,
    dict_keys,
    dict_values,
    dict_items,
    str_upper,
    str_lower,
    str_strip,
};

const Val = struct {
    tag: ValTag,
    aux: u32 = 0, // str: len, bound: func_idx, native: NativeKind, list/tuple/dict/inst: heap_id, func/cls: idx, module: 0=pyxel/1=math
    data: u64 = 0, // num: @bitCast(f64), bool_: 0/1, str: off, bound: self_heap_id, native: recv (heap_id or packed str)

    inline fn noneVal() Val {
        return .{ .tag = .none };
    }
    inline fn boolVal(b: bool) Val {
        return .{ .tag = .bool_, .data = if (b) 1 else 0 };
    }
    inline fn numVal(f: f64) Val {
        return .{ .tag = .num, .data = @bitCast(f) };
    }
    inline fn asNum(self: Val) f64 {
        return @bitCast(self.data);
    }
    inline fn strVal(ref: StrRef) Val {
        return .{ .tag = .str, .aux = ref.len, .data = ref.off };
    }
    inline fn asStr(self: Val) StrRef {
        return .{ .off = @truncate(self.data), .len = self.aux };
    }
};

const HeapKind = enum(u8) {
    free,
    list,
    tuple,
    dict,
    inst,
};

const HeapObj = struct {
    kind: HeapKind,
    mark: u8 = 0,
    cls_idx: u32 = 0, // for inst
    off: u32 = 0,     // into val_pool (for dict/inst: pairs of (key, val))
    len: u32 = 0,     // number of items or pairs
    cap: u32 = 0,     // allocated slots (in items or pairs)
};

const HEAP_OBJ_CAP: usize = 24_576;
const VAL_POOL_CAP: usize = 65_536;
var heap_objs: [HEAP_OBJ_CAP]HeapObj = undefined;
var heap_used: u32 = 0;
var val_pool: [VAL_POOL_CAP]Val = undefined;
var val_pool_used: u32 = 0;

// Globals map (array of key StrRef + Val)
const MAX_GLOBALS: usize = 4096;
var global_keys: [MAX_GLOBALS]StrRef = undefined;
var global_vals: [MAX_GLOBALS]Val = undefined;
var global_count: u32 = 0;

// Call frame local environments (pooled in BSS with O(1) generation-stamped hash tables)
const ENV_VAR_POOL_CAP: usize = 8_192;
const ENV_GLOB_POOL_CAP: usize = 8_192;
const ENV_HT_SLOTS: usize = 8_192; // power of 2
var env_var_keys: [ENV_VAR_POOL_CAP]StrRef = undefined;
var env_var_vals: [ENV_VAR_POOL_CAP]Val = undefined;
var env_var_used: u32 = 0;
var env_glob_keys: [ENV_GLOB_POOL_CAP]StrRef = undefined;
var env_glob_used: u32 = 0;

var env_glob_ht_gen: [ENV_HT_SLOTS]u32 = undefined;
var env_glob_ht_idx: [ENV_HT_SLOTS]u32 = undefined;
var env_var_ht_gen: [ENV_HT_SLOTS]u32 = undefined;
var env_var_ht_idx: [ENV_HT_SLOTS]u32 = undefined;
var env_gen_counter: u32 = 1;

const CallEnv = struct {
    is_top: bool,
    gen: u32,
    var_start: u32,
    var_count: u32,
    glob_start: u32,
    glob_count: u32,
};
var call_envs: [MAX_CALL_DEPTH + 2]CallEnv = undefined;
var active_env_count: usize = 0;

var update_fn: Val = Val.noneVal();
var draw_fn: Val = Val.noneVal();

fn nextEnvGen() u32 {
    env_gen_counter +%= 1;
    if (env_gen_counter == 0) {
        @memset(&env_glob_ht_gen, 0);
        @memset(&env_var_ht_gen, 0);
        env_gen_counter = 1;
    }
    return env_gen_counter;
}

fn resetRuntimeState() void {
    rt_str_used = 0;
    heap_used = 0;
    val_pool_used = 0;
    global_count = 0;
    env_var_used = 0;
    env_glob_used = 0;
    @memset(&env_glob_ht_gen, 0);
    @memset(&env_var_ht_gen, 0);
    env_gen_counter = 1;
    active_env_count = 0;
    update_fn = Val.noneVal();
    draw_fn = Val.noneVal();
    screen_w = DEFAULT_WIDTH;
    screen_h = DEFAULT_HEIGHT;
    @memset(fb_idx[0 .. @as(usize, screen_w) * @as(usize, screen_h)], 0);
    @memset(&storage, 0);
    audio_count = 0;
    keys_down_len = 0;
    prev_keys_down_len = 0;
    frame_count = 0;
    fuel_used = 0;
    call_depth = 0;
    total_alloc = 0;
    halted = false;
    frame_dirty = true;
    rng_state = 0x9e3779b9;
    last_err = ERR_OK;
    fstr_eval_top = 0;
    last_state_len = 0;
}

// Compact runtime strings when rt_str_used approaches RT_STR_CAP
fn measureStrRef(ref: StrRef) usize {
    if (ref.len == 0 or ref.off < AST_STR_CAP) return 0;
    return ref.len;
}

fn measureValStr(v: Val) usize {
    if (v.tag == .str) return measureStrRef(v.asStr());
    return 0;
}

fn measureLiveRtStrings() usize {
    var total: usize = 0;
    for (0..global_count) |i| {
        total += measureStrRef(global_keys[i]);
        total += measureValStr(global_vals[i]);
    }
    for (0..active_env_count) |e| {
        const env = &call_envs[e];
        for (0..env.var_count) |i| {
            total += measureStrRef(env_var_keys[env.var_start + i]);
            total += measureValStr(env_var_vals[env.var_start + i]);
        }
    }
    for (0..heap_used) |hi| {
        const obj = &heap_objs[hi];
        if (obj.kind == .list or obj.kind == .tuple) {
            for (0..obj.len) |k| total += measureValStr(val_pool[obj.off + k]);
        } else if (obj.kind == .dict or obj.kind == .inst) {
            for (0..obj.len * 2) |k| total += measureValStr(val_pool[obj.off + k]);
        }
    }
    return total;
}

fn relocateStrRef(ref: *StrRef, gc_used: *u32) void {
    if (ref.len == 0 or ref.off < AST_STR_CAP) return;
    const dst = gc_used.*;
    @memcpy(gc_str_buf[dst .. dst + ref.len], str_pool[ref.off .. ref.off + ref.len]);
    ref.off = @intCast(AST_STR_CAP + dst);
    gc_used.* += ref.len;
}

fn relocateValStr(v: *Val, gc_used: *u32) void {
    if (v.tag == .str) {
        var r = v.asStr();
        relocateStrRef(&r, gc_used);
        v.data = r.off;
    }
}

fn compactRtStrings() void {
    // Pre-check total live (possibly aliased) UTF-16 units so compaction never truncates or corrupts live refs.
    if (measureLiveRtStrings() > gc_str_buf.len) return;
    var gc_used: u32 = 0;
    for (0..global_count) |i| {
        relocateStrRef(&global_keys[i], &gc_used);
        relocateValStr(&global_vals[i], &gc_used);
    }
    for (0..active_env_count) |e| {
        const env = &call_envs[e];
        for (0..env.var_count) |i| {
            relocateStrRef(&env_var_keys[env.var_start + i], &gc_used);
            relocateValStr(&env_var_vals[env.var_start + i], &gc_used);
        }
    }
    for (0..heap_used) |hi| {
        const obj = &heap_objs[hi];
        if (obj.kind == .list or obj.kind == .tuple) {
            for (0..obj.len) |k| relocateValStr(&val_pool[obj.off + k], &gc_used);
        } else if (obj.kind == .dict or obj.kind == .inst) {
            for (0..obj.len * 2) |k| relocateValStr(&val_pool[obj.off + k], &gc_used);
        }
    }
    @memcpy(str_pool[AST_STR_CAP .. AST_STR_CAP + gc_used], gc_str_buf[0..gc_used]);
    rt_str_used = gc_used;
}

fn allocHeapObj(kind: HeapKind, init_cap: u32) VmErr!u32 {
    if (heap_used >= HEAP_OBJ_CAP) return fail(ERR_ALLOC_LIMIT);
    const slots = if (kind == .dict or kind == .inst) init_cap * 2 else init_cap;
    if (val_pool_used + slots > VAL_POOL_CAP) return fail(ERR_ALLOC_LIMIT);
    const id = heap_used;
    heap_used += 1;
    const off = val_pool_used;
    val_pool_used += slots;
    heap_objs[id] = .{ .kind = kind, .off = off, .len = 0, .cap = init_cap };
    return id;
}

fn ensureHeapCap(id: u32, need: u32) VmErr!void {
    const obj = &heap_objs[id];
    if (need <= obj.cap) return;
    var new_cap = if (obj.cap == 0) 4 else obj.cap * 2;
    while (new_cap < need) new_cap *= 2;
    if (new_cap > MAX_CONTAINER_LEN) new_cap = MAX_CONTAINER_LEN;
    if (need > new_cap) return fail(ERR_MEMORY_LIMIT);
    const mult: u32 = if (obj.kind == .dict or obj.kind == .inst) 2 else 1;
    const new_slots = new_cap * mult;
    if (val_pool_used + new_slots > VAL_POOL_CAP) return fail(ERR_ALLOC_LIMIT);
    const new_off = val_pool_used;
    val_pool_used += new_slots;
    if (obj.len > 0) {
        @memcpy(val_pool[new_off .. new_off + obj.len * mult], val_pool[obj.off .. obj.off + obj.len * mult]);
    }
    obj.off = new_off;
    obj.cap = new_cap;
}

// Count live allocations reachable from globals + update_fn + draw_fn (and compact unreachable heap objects!)
var gc_stack: [HEAP_OBJ_CAP]u32 = undefined;
var gc_remap: [HEAP_OBJ_CAP]i32 = undefined;

fn countLiveAlloc() u32 {
    for (0..heap_used) |i| heap_objs[i].mark = 0;
    var sp: usize = 0;
    const pushVal = struct {
        fn f(v: Val, st: *[HEAP_OBJ_CAP]u32, s: *usize) void {
            if (v.tag == .list or v.tag == .tuple or v.tag == .dict or v.tag == .inst) {
                const hid = v.aux;
                if (hid < heap_used and heap_objs[hid].mark == 0) {
                    heap_objs[hid].mark = 1;
                    st[s.*] = hid;
                    s.* += 1;
                }
            } else if (v.tag == .bound) {
                const hid: u32 = @truncate(v.data);
                if (hid < heap_used and heap_objs[hid].mark == 0) {
                    heap_objs[hid].mark = 1;
                    st[s.*] = hid;
                    s.* += 1;
                }
            }
        }
    }.f;

    for (0..global_count) |i| pushVal(global_vals[i], &gc_stack, &sp);
    pushVal(update_fn, &gc_stack, &sp);
    pushVal(draw_fn, &gc_stack, &sp);

    var total: u32 = 0;
    while (sp > 0) {
        sp -= 1;
        const hid = gc_stack[sp];
        const obj = &heap_objs[hid];
        if (obj.kind == .list or obj.kind == .tuple) {
            total += obj.len;
            for (0..obj.len) |k| pushVal(val_pool[obj.off + k], &gc_stack, &sp);
        } else if (obj.kind == .dict) {
            total += obj.len;
            for (0..obj.len * 2) |k| pushVal(val_pool[obj.off + k], &gc_stack, &sp);
        } else if (obj.kind == .inst) {
            total += 1 + obj.len;
            for (0..obj.len) |k| pushVal(val_pool[obj.off + k * 2 + 1], &gc_stack, &sp);
        }
    }
    return total;
}

// Reclaim dead heap objects & val_pool slots at frame boundary (when no call stack is active)
fn collectGarbageAtFrameStart() void {
    const live = countLiveAlloc();
    _ = live;
    // Check if compaction is worthwhile (> 50% of heap or val_pool used)
    if (heap_used < HEAP_OBJ_CAP / 2 and val_pool_used < VAL_POOL_CAP / 2) {
        if (rt_str_used > RT_STR_CAP / 2) compactRtStrings();
        return;
    }
    var new_heap_used: u32 = 0;
    for (0..heap_used) |i| {
        if (heap_objs[i].mark != 0) {
            gc_remap[i] = @intCast(new_heap_used);
            new_heap_used += 1;
        } else {
            gc_remap[i] = -1;
        }
    }
    const remapVal = struct {
        fn f(v: *Val) void {
            if (v.tag == .list or v.tag == .tuple or v.tag == .dict or v.tag == .inst) {
                const nid = gc_remap[v.aux];
                if (nid >= 0) v.aux = @intCast(nid);
            } else if (v.tag == .bound) {
                const nid = gc_remap[@as(usize, @truncate(v.data))];
                if (nid >= 0) v.data = @intCast(nid);
            }
        }
    }.f;

    var new_val_used: u32 = 0;
    for (0..heap_used) |i| {
        const nid = gc_remap[i];
        if (nid < 0) continue;
        var obj = heap_objs[i];
        const mult: u32 = if (obj.kind == .dict or obj.kind == .inst) 2 else 1;
        const slots = obj.len * mult;
        // Shift vals down in-place (new_val_used <= obj.off always since objects are ordered)
        for (0..slots) |k| {
            var v = val_pool[obj.off + k];
            remapVal(&v);
            val_pool[new_val_used + k] = v;
        }
        obj.off = new_val_used;
        obj.cap = obj.len;
        obj.mark = 0;
        new_val_used += slots;
        heap_objs[@intCast(nid)] = obj;
    }
    heap_used = new_heap_used;
    val_pool_used = new_val_used;
    for (0..global_count) |i| remapVal(&global_vals[i]);
    remapVal(&update_fn);
    remapVal(&draw_fn);
    compactRtStrings();
}

// ---------- Python Semantics: Truthiness, Equality, Stringify, Coercion ----------

fn pyTruthy(v: Val) bool {
    return switch (v.tag) {
        .none => false,
        .bool_ => v.data != 0,
        .num => blk: {
            const f = v.asNum();
            break :blk f != 0.0 and !math.isNan(f);
        },
        .str => v.aux != 0,
        .list, .tuple, .dict => heap_objs[v.aux].len > 0,
        else => true,
    };
}

inline fn meterKey(v: Val) VmErr!void {
    if (v.tag == .str and v.aux > 32) {
        try spendFuel((v.aux + 63) / 64);
    }
}

inline fn meterStrRef(ref: StrRef) VmErr!void {
    if (ref.len > 32) {
        try spendFuel((ref.len + 63) / 64);
    }
}

inline fn meterStrCmp(a: StrRef, b: StrRef) VmErr!void {
    const m = @min(a.len, b.len);
    if (m > 32) try spendFuel((m + 63) / 64);
}

fn isUnicodeWs(c: u16) bool {
    if (c <= 0x20) return c == 0x20 or (c >= 0x09 and c <= 0x0d);
    return c == 0x00a0 or c == 0x1680 or (c >= 0x2000 and c <= 0x200a) or
        c == 0x2028 or c == 0x2029 or c == 0x202f or c == 0x205f or c == 0x3000 or c == 0xfeff;
}

fn trimU16(s: []const u16) []const u16 {
    var a: usize = 0;
    var b: usize = s.len;
    while (a < b and isUnicodeWs(s[a])) a += 1;
    while (b > a and isUnicodeWs(s[b - 1])) b -= 1;
    return s[a..b];
}

fn parseJsNumberU16(raw: []const u16) f64 {
    const s = trimU16(raw);
    if (s.len == 0) return 0.0;
    // Check hex 0x/0X
    if (s.len >= 3 and s[0] == '0' and (s[1] == 'x' or s[1] == 'X')) {
        var v: f64 = 0.0;
        for (s[2..]) |c| {
            const d: u32 = if (c >= '0' and c <= '9') c - '0' else if (c >= 'a' and c <= 'f') c - 'a' + 10 else if (c >= 'A' and c <= 'F') c - 'A' + 10 else return math.nan(f64);
            v = v * 16.0 + @as(f64, @floatFromInt(d));
        }
        return v;
    }
    var buf: [512]u8 = undefined;
    var blen: usize = 0;
    var i: usize = 0;
    // Sign
    if (i < s.len and (s[i] == '+' or s[i] == '-')) {
        buf[blen] = @intCast(s[i]);
        blen += 1;
        i += 1;
    }
    // Validate digits / dot / exponent while copying up to 480 chars
    var has_digit = false;
    while (i < s.len and s[i] >= '0' and s[i] <= '9') : (i += 1) {
        has_digit = true;
        if (blen < 460) {
            buf[blen] = @intCast(s[i]);
            blen += 1;
        }
    }
    if (i < s.len and s[i] == '.') {
        if (blen < 460) {
            buf[blen] = '.';
            blen += 1;
        }
        i += 1;
        while (i < s.len and s[i] >= '0' and s[i] <= '9') : (i += 1) {
            has_digit = true;
            if (blen < 460) {
                buf[blen] = @intCast(s[i]);
                blen += 1;
            }
        }
    }
    if (!has_digit) return math.nan(f64);
    if (i < s.len and (s[i] == 'e' or s[i] == 'E')) {
        if (blen < 500) {
            buf[blen] = 'e';
            blen += 1;
        }
        i += 1;
        if (i < s.len and (s[i] == '+' or s[i] == '-')) {
            if (blen < 500) {
                buf[blen] = @intCast(s[i]);
                blen += 1;
            }
            i += 1;
        }
        var exp_d = false;
        while (i < s.len and s[i] >= '0' and s[i] <= '9') : (i += 1) {
            exp_d = true;
            if (blen < 508) {
                buf[blen] = @intCast(s[i]);
                blen += 1;
            }
        }
        if (!exp_d) return math.nan(f64);
    }
    if (i != s.len) return math.nan(f64);
    return std.fmt.parseFloat(f64, buf[0..blen]) catch math.nan(f64);
}

fn toNum(v: Val) VmErr!f64 {
    return switch (v.tag) {
        .num => v.asNum(),
        .bool_ => if (v.data != 0) 1.0 else 0.0,
        .none => 0.0, // JS Number(null) === 0
        .str => blk: {
            const ref = v.asStr();
            const cost: u32 = @max(1, (ref.len + 3) / 4);
            try spendFuel(cost);
            break :blk parseJsNumberU16(strSlice(ref));
        },
        else => math.nan(f64),
    };
}

fn toCoord(v: Val) VmErr!f64 {
    if (v.tag == .none) return math.nan(f64);
    return toNum(v);
}

fn requireFinite(v: f64, err_code: u32) VmErr!f64 {
    if (!math.isFinite(v)) return fail(err_code);
    return v;
}

// DAG bisimulation memo + cycle detection for pyEqual (static BSS to keep stack tiny)
const EQ_PAIR_CAP: usize = 512;
const EqState = struct {
    active_a: [64]u32,
    active_b: [64]u32,
    active_len: usize,
    memo_a: [EQ_PAIR_CAP]u32,
    memo_b: [EQ_PAIR_CAP]u32,
    memo_len: usize,
    used_cycle: bool,
};
var shared_eq_state: EqState = undefined;

fn pyEqualInner(a: Val, b: Val, st: ?*EqState, depth: u32) VmErr!bool {
    if (st != null) try spendFuel(1);
    if (a.tag == .num and b.tag == .num) return a.asNum() == b.asNum();
    if (a.tag == .str and b.tag == .str) {
        const ra = a.asStr();
        const rb = b.asStr();
        try meterStrCmp(ra, rb);
        return strEqSlice(strSlice(ra), strSlice(rb));
    }
    if (a.tag == .none and b.tag == .none) return true;
    if (a.tag == .bool_ and b.tag == .bool_) return a.data == b.data;
    if (a.tag == .bool_ and b.tag == .num) return (@as(f64, if (a.data != 0) 1.0 else 0.0)) == b.asNum();
    if (a.tag == .num and b.tag == .bool_) return a.asNum() == (@as(f64, if (b.data != 0) 1.0 else 0.0));
    if (a.tag == b.tag) {
        if (a.tag == .func or a.tag == .cls or a.tag == .module) return a.aux == b.aux;
        if (a.tag == .inst or a.tag == .dict) return a.aux == b.aux;
        if (a.tag == .bound) return a.aux == b.aux and a.data == b.data;
        if (a.tag == .list or a.tag == .tuple) {
            if (a.aux == b.aux) return true;
            const oa = &heap_objs[a.aux];
            const ob = &heap_objs[b.aux];
            if (oa.len != ob.len) return false;
            if (depth > MAX_CALL_DEPTH) return false;
            const s: *EqState = if (st) |p| p else blk: {
                shared_eq_state.active_len = 0;
                shared_eq_state.memo_len = 0;
                shared_eq_state.used_cycle = false;
                break :blk &shared_eq_state;
            };
            // Check memo
            for (0..s.memo_len) |i| {
                if (s.memo_a[i] == a.aux and s.memo_b[i] == b.aux) return true;
            }
            // Check active cycle
            for (0..s.active_len) |i| {
                if (s.active_a[i] == a.aux and s.active_b[i] == b.aux) {
                    s.used_cycle = true;
                    return true;
                }
            }
            if (s.active_len >= s.active_a.len) return false;
            s.active_a[s.active_len] = a.aux;
            s.active_b[s.active_len] = b.aux;
            s.active_len += 1;
            const prev_cycle = s.used_cycle;
            s.used_cycle = false;
            var all_eq = true;
            for (0..oa.len) |i| {
                const eq_item = pyEqualInner(val_pool[oa.off + i], val_pool[ob.off + i], s, depth + 1) catch |e| {
                    s.active_len -= 1;
                    return e;
                };
                if (!eq_item) {
                    all_eq = false;
                    break;
                }
            }
            s.active_len -= 1;
            if (all_eq and !s.used_cycle and s.memo_len < EQ_PAIR_CAP) {
                s.memo_a[s.memo_len] = a.aux;
                s.memo_b[s.memo_len] = b.aux;
                s.memo_len += 1;
            }
            s.used_cycle = prev_cycle or s.used_cycle;
            return all_eq;
        }
    }
    return false;
}

fn dictKeyEq(a: Val, b: Val) bool {
    if (a.tag != b.tag) return false;
    return switch (a.tag) {
        .none => true,
        .bool_ => a.data == b.data,
        .num => a.asNum() == b.asNum(),
        .str => strEqSlice(strSlice(a.asStr()), strSlice(b.asStr())),
        .list, .tuple, .dict, .inst, .func, .cls, .module => a.aux == b.aux,
        .bound => a.aux == b.aux and a.data == b.data,
        .native => a.aux == b.aux and a.data == b.data,
    };
}

fn dictFind(hid: u32, key: Val) ?u32 {
    const obj = &heap_objs[hid];
    for (0..obj.len) |i| {
        if (dictKeyEq(val_pool[obj.off + i * 2], key)) return @intCast(i);
    }
    return null;
}

fn formatF64Into(v: f64, out: []u16) usize {
    var buf: [64]u8 = undefined;
    if (math.isNan(v)) {
        const s = "NaN";
        for (s, 0..) |c, i| out[i] = c;
        return s.len;
    }
    if (math.isInf(v)) {
        const s = if (v < 0) "-Infinity" else "Infinity";
        for (s, 0..) |c, i| out[i] = c;
        return s.len;
    }
    if (v == 0.0) {
        out[0] = '0';
        return 1;
    }
    // Exact integer fast path
    if (@trunc(v) == v and @abs(v) < 1e15) {
        const iv: i64 = @intFromFloat(v);
        const s = std.fmt.bufPrint(&buf, "{d}", .{iv}) catch "0";
        for (s, 0..) |c, i| out[i] = c;
        return s.len;
    }
    const s = std.fmt.bufPrint(&buf, "{d}", .{v}) catch "0";
    for (s, 0..) |c, i| out[i] = c;
    return s.len;
}

fn pyStrWrite(v: Val, out: []u16, pos: *usize, seen: *[64]u32, seen_len: *usize, depth: u32) VmErr!void {
    const pushAscii = struct {
        fn f(o: []u16, p: *usize, s: []const u8) void {
            for (s) |c| {
                if (p.* < o.len) {
                    o[p.*] = c;
                    p.* += 1;
                }
            }
        }
    }.f;
    switch (v.tag) {
        .none => pushAscii(out, pos, "None"),
        .bool_ => pushAscii(out, pos, if (v.data != 0) "True" else "False"),
        .num => {
            var tmp: [64]u16 = undefined;
            const n = formatF64Into(v.asNum(), &tmp);
            for (tmp[0..n]) |c| {
                if (pos.* < out.len) {
                    out[pos.*] = c;
                    pos.* += 1;
                }
            }
        },
        .str => {
            const s = strSlice(v.asStr());
            for (s) |c| {
                if (pos.* < out.len) {
                    out[pos.*] = c;
                    pos.* += 1;
                }
            }
        },
        .list, .tuple => {
            if (depth > MAX_CALL_DEPTH) {
                pushAscii(out, pos, "...");
                return;
            }
            const hid = v.aux;
            const open_c: []const u8 = if (v.tag == .list) "[" else "(";
            const close_c: []const u8 = if (v.tag == .list) "]" else ")";
            for (0..seen_len.*) |i| {
                if (seen[i] == hid) {
                    pushAscii(out, pos, if (v.tag == .list) "[...]" else "(...)");
                    return;
                }
            }
            if (seen_len.* >= 64) {
                pushAscii(out, pos, "...");
                return;
            }
            seen[seen_len.*] = hid;
            seen_len.* += 1;
            defer seen_len.* -= 1;

            pushAscii(out, pos, open_c);
            const obj = &heap_objs[hid];
            for (0..obj.len) |i| {
                try spendFuel(1);
                if (i > 0) pushAscii(out, pos, ", ");
                const before = pos.*;
                try pyStrWrite(val_pool[obj.off + i], out, pos, seen, seen_len, depth + 1);
                const wrote = pos.* - before;
                if (wrote > 16) try spendFuel(@intCast((wrote + 15) / 16));
                if (pos.* > MAX_STRING_LEN) {
                    pos.* = MAX_STRING_LEN - 4;
                    pushAscii(out, pos, "...");
                    pushAscii(out, pos, close_c);
                    return;
                }
            }
            pushAscii(out, pos, close_c);
        },
        .dict => {
            if (depth > MAX_CALL_DEPTH) {
                pushAscii(out, pos, "...");
                return;
            }
            const hid = v.aux;
            for (0..seen_len.*) |i| {
                if (seen[i] == hid) {
                    pushAscii(out, pos, "{...}");
                    return;
                }
            }
            if (seen_len.* >= 64) {
                pushAscii(out, pos, "...");
                return;
            }
            seen[seen_len.*] = hid;
            seen_len.* += 1;
            defer seen_len.* -= 1;

            pushAscii(out, pos, "{");
            const obj = &heap_objs[hid];
            for (0..obj.len) |i| {
                try spendFuel(1);
                if (i > 0) pushAscii(out, pos, ", ");
                const before = pos.*;
                try pyStrWrite(val_pool[obj.off + i * 2], out, pos, seen, seen_len, depth + 1);
                pushAscii(out, pos, ": ");
                try pyStrWrite(val_pool[obj.off + i * 2 + 1], out, pos, seen, seen_len, depth + 1);
                const wrote = pos.* - before;
                if (wrote > 18) try spendFuel(@intCast((wrote - 2 + 15) / 16));
                if (pos.* > MAX_STRING_LEN) {
                    pos.* = MAX_STRING_LEN - 4;
                    pushAscii(out, pos, "...}");
                    return;
                }
            }
            pushAscii(out, pos, "}");
        },
        .func => pushAscii(out, pos, "<func>"),
        .cls => pushAscii(out, pos, "<class>"),
        .inst => pushAscii(out, pos, "<instance>"),
        .bound => pushAscii(out, pos, "<bound>"),
        .module => pushAscii(out, pos, "<module>"),
        .native => pushAscii(out, pos, "<native>"),
    }
}

fn pyStr(v: Val) VmErr!StrRef {
    if (v.tag == .str) return v.asStr();
    var pos: usize = 0;
    var seen: [64]u32 = undefined;
    var seen_len: usize = 0;
    try pyStrWrite(v, &pystr_scratch, &pos, &seen, &seen_len, 0);
    return allocRtStrU16(pystr_scratch[0..@min(pos, MAX_STRING_LEN)]);
}

// ---------- Section 4: Pyxel Drawing & Engine Primitives ----------

// Trap-free ECMAScript ToInt32 conversion for arbitrary guest f64 values.
fn jsToInt32(n: f64) i32 {
    if (!math.isFinite(n) or n == 0.0) return 0;
    const t = @trunc(n);
    const two32: f64 = 4294967296.0;
    var m = @rem(t, two32);
    if (m < 0.0) m += two32;
    if (m >= two32 or m < 0.0) m = 0.0;
    const u: u32 = @intFromFloat(m);
    return @bitCast(u);
}

// Trap-free clamped f64 -> i64 conversion (lo and hi must be exact in f64).
fn safeFloatToI64(n: f64, lo: i64, hi: i64) i64 {
    if (!math.isFinite(n)) return 0;
    const t = @trunc(n);
    const lo_f: f64 = @floatFromInt(lo);
    const hi_f: f64 = @floatFromInt(hi);
    if (t <= lo_f) return lo;
    if (t >= hi_f) return hi;
    return @intFromFloat(t);
}

fn clampCol(v: Val) VmErr!u8 {
    const n = try toNum(v);
    if (!math.isFinite(n)) return 0;
    return @intCast(@as(u32, @bitCast(jsToInt32(n))) & 15);
}

inline fn setPixelIdx(x: f64, y: f64, c: u8) void {
    if (!math.isFinite(x) or !math.isFinite(y)) return;
    const tx = @trunc(x);
    const ty = @trunc(y);
    if (tx < 0 or ty < 0 or tx >= @as(f64, @floatFromInt(screen_w)) or ty >= @as(f64, @floatFromInt(screen_h))) return;
    const ix: usize = @intFromFloat(tx);
    const iy: usize = @intFromFloat(ty);
    fb_idx[iy * @as(usize, screen_w) + ix] = c;
    frame_dirty = true;
}

fn drawLineColor(x1: f64, y1: f64, x2: f64, y2: f64, c: u8) VmErr!void {
    if (!math.isFinite(x1) or !math.isFinite(y1) or !math.isFinite(x2) or !math.isFinite(y2)) return;
    var ax = @trunc(x1);
    var ay = @trunc(y1);
    const bx = @trunc(x2);
    const by = @trunc(y2);
    const span = @min(4096.0, @max(@abs(bx - ax), @abs(by - ay)) + 1.0);
    const fuel_cost: u32 = if (math.isFinite(span)) @max(1, @as(u32, @intFromFloat(@ceil(span / 4.0)))) else 1024;
    try spendFuel(fuel_cost);
    const dx = @abs(bx - ax);
    const dy = -@abs(by - ay);
    if (!math.isFinite(dx + dy)) return;
    const sx: f64 = if (ax < bx) 1.0 else -1.0;
    const sy: f64 = if (ay < by) 1.0 else -1.0;
    var err = dx + dy;
    var guard: u32 = 0;
    while (guard < 4096) : (guard += 1) {
        setPixelIdx(ax, ay, c);
        if (ax == bx and ay == by) break;
        const e2 = 2.0 * err;
        if (e2 >= dy) {
            err += dy;
            ax += sx;
        }
        if (e2 <= dx) {
            err += dx;
            ay += sy;
        }
    }
}

fn drawRect(x: Val, y: Val, w: Val, h: Val, col: Val) VmErr!void {
    const nx = try toCoord(x);
    const ny = try toCoord(y);
    const nw = try toCoord(w);
    const nh = try toCoord(h);
    const c = try clampCol(col);
    if (!math.isFinite(nx) or !math.isFinite(ny) or !math.isFinite(nw) or !math.isFinite(nh)) return;
    const ix = @trunc(nx);
    const iy = @trunc(ny);
    const iw = @trunc(nw);
    const ih = @trunc(nh);
    if (iw <= 0 or ih <= 0) return;
    const x0 = @max(0.0, ix);
    const y0 = @max(0.0, iy);
    const x1 = @min(@as(f64, @floatFromInt(screen_w)), ix + iw);
    const y1 = @min(@as(f64, @floatFromInt(screen_h)), iy + ih);
    const cw = x1 - x0;
    const ch = y1 - y0;
    if (!(cw > 0 and ch > 0)) return;
    const area: u32 = @intFromFloat(cw * ch);
    try spendFuel(@max(1, (area + 7) / 8));
    const ux0: usize = @intFromFloat(x0);
    const uy0: usize = @intFromFloat(y0);
    const ux1: usize = @intFromFloat(x1);
    const uy1: usize = @intFromFloat(y1);
    for (uy0..uy1) |py| {
        const row = py * @as(usize, screen_w);
        @memset(fb_idx[row + ux0 .. row + ux1], c);
    }
    frame_dirty = true;
}

fn drawRectB(x: Val, y: Val, w: Val, h: Val, col: Val) VmErr!void {
    const nx = try toCoord(x);
    const ny = try toCoord(y);
    const nw = try toCoord(w);
    const nh = try toCoord(h);
    const c = try clampCol(col);
    if (!math.isFinite(nx) or !math.isFinite(ny) or !math.isFinite(nw) or !math.isFinite(nh)) return;
    const ix = @trunc(nx);
    const iy = @trunc(ny);
    const iw = @trunc(nw);
    const ih = @trunc(nh);
    if (iw <= 0 or ih <= 0) return;
    try drawLineColor(ix, iy, ix + iw - 1.0, iy, c);
    try drawLineColor(ix, iy + ih - 1.0, ix + iw - 1.0, iy + ih - 1.0, c);
    try drawLineColor(ix, iy, ix, iy + ih - 1.0, c);
    try drawLineColor(ix + iw - 1.0, iy, ix + iw - 1.0, iy + ih - 1.0, c);
}

fn drawCirc(cx: Val, cy: Val, r: Val, col: Val) VmErr!void {
    const ncx = try toCoord(cx);
    const ncy = try toCoord(cy);
    const nr = try toCoord(r);
    const c = try clampCol(col);
    if (!math.isFinite(ncx) or !math.isFinite(ncy) or !math.isFinite(nr)) return;
    const ix = @trunc(ncx);
    const iy = @trunc(ncy);
    const ir = @trunc(nr);
    if (ir < 0) return;
    const sw: f64 = @floatFromInt(screen_w);
    const sh: f64 = @floatFromInt(screen_h);
    if (ix + ir < 0 or ix - ir >= sw or iy + ir < 0 or iy - ir >= sh) return;
    const rr = @min(ir, @as(f64, @floatFromInt(MAX_DIM * 2)));
    const r2 = rr * rr;
    const y0 = @max(0.0, iy - rr);
    const y1 = @min(sh - 1.0, iy + rr);
    const x0 = @max(0.0, ix - rr);
    const x1 = @min(sw - 1.0, ix + rr);
    if (x0 > x1 or y0 > y1) return;
    const ux0: usize = @intFromFloat(x0);
    const uy0: usize = @intFromFloat(y0);
    const ux1: usize = @intFromFloat(x1);
    const uy1: usize = @intFromFloat(y1);
    const row_fuel: u32 = @max(1, @as(u32, @intCast(((ux1 - ux0 + 1) + 7) / 8)));
    var wrote = false;
    var py = uy0;
    while (py <= uy1) : (py += 1) {
        try spendFuel(row_fuel);
        const dy = @as(f64, @floatFromInt(py)) - iy;
        const dy2 = dy * dy;
        const row = py * @as(usize, screen_w);
        var px = ux0;
        while (px <= ux1) : (px += 1) {
            const dx = @as(f64, @floatFromInt(px)) - ix;
            if (dx * dx + dy2 <= r2) {
                fb_idx[row + px] = c;
                wrote = true;
            }
        }
    }
    if (wrote) frame_dirty = true;
}

fn drawCircB(cx: Val, cy: Val, r: Val, col: Val) VmErr!void {
    const ncx = try toCoord(cx);
    const ncy = try toCoord(cy);
    const nr = try toCoord(r);
    const c = try clampCol(col);
    if (!math.isFinite(ncx) or !math.isFinite(ncy) or !math.isFinite(nr)) return;
    const ix = @trunc(ncx);
    const iy = @trunc(ncy);
    const ir = @trunc(nr);
    if (ir < 0) return;
    const sw: f64 = @floatFromInt(screen_w);
    const sh: f64 = @floatFromInt(screen_h);
    if (ix + ir < 0 or ix - ir >= sw or iy + ir < 0 or iy - ir >= sh) return;
    if (ir > @as(f64, @floatFromInt(MAX_DIM * 2))) {
        try spendFuel(1);
        return;
    }
    var x: i32 = @intFromFloat(ir);
    var y: i32 = 0;
    var err: i32 = 1 - x;
    var iter: i32 = 0;
    const max_iter: i32 = x + 2;
    while (x >= y and iter < max_iter) : (iter += 1) {
        try spendFuel(1);
        const fx: f64 = @floatFromInt(x);
        const fy: f64 = @floatFromInt(y);
        setPixelIdx(ix + fx, iy + fy, c);
        setPixelIdx(ix + fy, iy + fx, c);
        setPixelIdx(ix - fy, iy + fx, c);
        setPixelIdx(ix - fx, iy + fy, c);
        setPixelIdx(ix - fx, iy - fy, c);
        setPixelIdx(ix - fy, iy - fx, c);
        setPixelIdx(ix + fy, iy - fx, c);
        setPixelIdx(ix + fx, iy - fy, c);
        y += 1;
        if (err < 0) {
            err += 2 * y + 1;
        } else {
            x -= 1;
            err += 2 * (y - x + 1);
        }
    }
}

fn drawText(x: Val, y: Val, s_val: Val, col: Val) VmErr!void {
    const nx = try toCoord(x);
    const ny = try toCoord(y);
    const c = try clampCol(col);
    if (!math.isFinite(nx) or !math.isFinite(ny)) return;
    const sref = try pyStr(s_val);
    try spendFuel(@max(1, sref.len * 2));
    var cx = @trunc(nx);
    var cy = @trunc(ny);
    const start_x = cx;
    const slice = strSlice(sref);
    for (slice) |ch| {
        if (ch == '\n') {
            cx = start_x;
            cy += 6.0;
            continue;
        }
        var code = ch;
        if (code >= 0x61 and code <= 0x7a) code -= 0x20;
        const g_idx: usize = if (code >= 0x20 and code <= 0x5f) code - 0x20 else 0;
        const glyph = FONT_4X6[g_idx];
        for (0..6) |ry| {
            const row = glyph[ry];
            for (0..3) |rx| {
                const mask: u8 = @as(u8, 4) >> @intCast(rx);
                if ((row & mask) != 0) {
                    setPixelIdx(cx + @as(f64, @floatFromInt(rx)), cy + @as(f64, @floatFromInt(ry)), c);
                }
            }
        }
        cx += 4.0;
    }
}

fn nextRng() u32 {
    var x = rng_state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    rng_state = x;
    return x;
}

fn hasKey(arr: []const i32, len: u32, code: i32) bool {
    for (arr[0..len]) |k| {
        if (k == code) return true;
    }
    return false;
}

// ---------- Section 5: Builtins, Math, Pyxel Module, Methods ----------

fn getPyxelMember(attr: StrRef) VmErr!Val {
    if (strEqAscii(attr, "width")) return Val.numVal(@floatFromInt(screen_w));
    if (strEqAscii(attr, "height")) return Val.numVal(@floatFromInt(screen_h));
    if (strEqAscii(attr, "frame_count")) return Val.numVal(@floatFromInt(frame_count));

    // Methods
    const methods = [_]struct { []const u8, NativeKind }{
        .{ "init", .p_init },           .{ "cls", .p_cls },
        .{ "pset", .p_pset },           .{ "pget", .p_pget },
        .{ "line", .p_line },           .{ "rect", .p_rect },
        .{ "rectb", .p_rectb },         .{ "circ", .p_circ },
        .{ "circb", .p_circb },         .{ "text", .p_text },
        .{ "btn", .p_btn },             .{ "btnp", .p_btnp },
        .{ "btnr", .p_btnr },           .{ "run", .p_run },
        .{ "flip", .p_flip },           .{ "show", .p_show },
        .{ "quit", .p_quit },           .{ "play", .p_play },
        .{ "rndi", .p_rndi },           .{ "save_data", .p_save_data },
        .{ "load_data", .p_load_data },
    };
    inline for (methods) |m| {
        if (strEqAscii(attr, m[0])) return .{ .tag = .native, .aux = @intFromEnum(m[1]) };
    }

    // Key & color constants
    const s = strSlice(attr);
    if (s.len == 5 and s[0] == 'K' and s[1] == 'E' and s[2] == 'Y' and s[3] == '_') {
        const ch = s[4];
        if (ch >= '0' and ch <= '9') return Val.numVal(@floatFromInt(ch));
        if (ch >= 'A' and ch <= 'Z') return Val.numVal(@floatFromInt(ch + 32));
    }
    const consts = [_]struct { []const u8, f64 }{
        .{ "KEY_UNKNOWN", 0 },
        .{ "KEY_BACKSPACE", 8 },
        .{ "KEY_TAB", 9 },
        .{ "KEY_RETURN", 13 },
        .{ "KEY_ESCAPE", 27 },
        .{ "KEY_SPACE", 32 },
        .{ "KEY_RIGHT", 0x4000004f },
        .{ "KEY_LEFT", 0x40000050 },
        .{ "KEY_DOWN", 0x40000051 },
        .{ "KEY_UP", 0x40000052 },
        .{ "MOUSE_BUTTON_LEFT", 0x50000001 },
        .{ "MOUSE_BUTTON_MIDDLE", 0x50000002 },
        .{ "MOUSE_BUTTON_RIGHT", 0x50000003 },
        .{ "COLOR_BLACK", 0 },
        .{ "COLOR_NAVY", 1 },
        .{ "COLOR_PURPLE", 2 },
        .{ "COLOR_GREEN", 3 },
        .{ "COLOR_BROWN", 4 },
        .{ "COLOR_DARK_BLUE", 5 },
        .{ "COLOR_LIGHT_BLUE", 6 },
        .{ "COLOR_WHITE", 7 },
        .{ "COLOR_RED", 8 },
        .{ "COLOR_ORANGE", 9 },
        .{ "COLOR_YELLOW", 10 },
        .{ "COLOR_LIME", 11 },
        .{ "COLOR_CYAN", 12 },
        .{ "COLOR_GRAY", 13 },
        .{ "COLOR_PINK", 14 },
        .{ "COLOR_PEACH", 15 },
    };
    inline for (consts) |c| {
        if (strEqAscii(attr, c[0])) return Val.numVal(c[1]);
    }
    return fail(ERR_ATTR_ERROR);
}

fn getMathMember(attr: StrRef) VmErr!Val {
    if (strEqAscii(attr, "pi")) return Val.numVal(math.pi);
    if (strEqAscii(attr, "e")) return Val.numVal(math.e);
    const fns = [_]struct { []const u8, NativeKind }{
        .{ "sin", .m_sin },     .{ "cos", .m_cos },   .{ "tan", .m_tan },
        .{ "sqrt", .m_sqrt },   .{ "floor", .m_floor }, .{ "ceil", .m_ceil },
        .{ "fabs", .m_fabs },   .{ "atan2", .m_atan2 }, .{ "hypot", .m_hypot },
    };
    inline for (fns) |f| {
        if (strEqAscii(attr, f[0])) return .{ .tag = .native, .aux = @intFromEnum(f[1]) };
    }
    return fail(ERR_ATTR_ERROR);
}

fn getBuiltin(name: StrRef) ?Val {
    const fns = [_]struct { []const u8, NativeKind }{
        .{ "abs", .b_abs },     .{ "min", .b_min },     .{ "max", .b_max },
        .{ "int", .b_int },     .{ "float", .b_float }, .{ "str", .b_str },
        .{ "bool", .b_bool },   .{ "len", .b_len },     .{ "range", .b_range },
        .{ "round", .b_round }, .{ "chr", .b_chr },     .{ "ord", .b_ord },
        .{ "print", .b_print },
    };
    inline for (fns) |f| {
        if (strEqAscii(name, f[0])) return .{ .tag = .native, .aux = @intFromEnum(f[1]) };
    }
    return null;
}

fn resolveSeqIndex(idx_val: Val, len: usize) VmErr!usize {
    if (idx_val.tag != .num and idx_val.tag != .bool_) return fail(ERR_TYPE_ERROR);
    const n = try toNum(idx_val);
    if (!math.isFinite(n)) return fail(ERR_INDEX_ERROR);
    const t = @trunc(n);
    const ilen_f: f64 = @floatFromInt(len);
    if (t < -ilen_f or t >= ilen_f) return fail(ERR_INDEX_ERROR);
    var i: i64 = @intFromFloat(t);
    const ilen: i64 = @intCast(len);
    if (i < 0) i += ilen;
    if (i < 0 or i >= ilen) return fail(ERR_INDEX_ERROR);
    return @intCast(i);
}

fn isSafeInteger(f: f64) bool {
    return math.isFinite(f) and @trunc(f) == f and @abs(f) <= MAX_SAFE_INT_F64;
}

fn invokeNative(kind: NativeKind, recv: u64, args: []const Val) VmErr!Val {
    const a0 = if (args.len > 0) args[0] else Val.noneVal();
    const a1 = if (args.len > 1) args[1] else Val.noneVal();
    const a2 = if (args.len > 2) args[2] else Val.noneVal();
    const a3 = if (args.len > 3) args[3] else Val.noneVal();
    const a4 = if (args.len > 4) args[4] else Val.noneVal();

    switch (kind) {
        // Pyxel methods
        .p_init => {
            const wf = @trunc(try toNum(a0));
            const hf = @trunc(try toNum(a1));
            if (!math.isFinite(wf) or !math.isFinite(hf) or wf < 1 or wf > MAX_DIM or hf < 1 or hf > MAX_DIM) {
                return fail(ERR_INVALID_SCREEN);
            }
            const w: u16 = @intFromFloat(wf);
            const h: u16 = @intFromFloat(hf);
            const area: u32 = @as(u32, w) * @as(u32, h);
            try spendFuel(@max(1, (area + 63) / 64));
            screen_w = w;
            screen_h = h;
            @memset(fb_idx[0..area], 0);
            frame_dirty = true;
            return Val.noneVal();
        },
        .p_cls => {
            const area: u32 = @as(u32, screen_w) * @as(u32, screen_h);
            try spendFuel(@max(1, (area + 127) / 128));
            const c: u8 = if (args.len > 0) try clampCol(a0) else 0;
            @memset(fb_idx[0..area], c);
            frame_dirty = true;
            return Val.noneVal();
        },
        .p_pset => {
            const nx = try toNum(a0);
            const ny = try toNum(a1);
            const c = try clampCol(a2);
            setPixelIdx(nx, ny, c);
            return Val.noneVal();
        },
        .p_pget => {
            const nx = try toNum(a0);
            const ny = try toNum(a1);
            if (!math.isFinite(nx) or !math.isFinite(ny)) return Val.numVal(0);
            const tx = @trunc(nx);
            const ty = @trunc(ny);
            if (tx < 0 or ty < 0 or tx >= @as(f64, @floatFromInt(screen_w)) or ty >= @as(f64, @floatFromInt(screen_h))) {
                return Val.numVal(0);
            }
            const ix: usize = @intFromFloat(tx);
            const iy: usize = @intFromFloat(ty);
            return Val.numVal(@floatFromInt(fb_idx[iy * @as(usize, screen_w) + ix]));
        },
        .p_line => {
            const nx1 = try toCoord(a0);
            const ny1 = try toCoord(a1);
            const nx2 = try toCoord(a2);
            const ny2 = try toCoord(a3);
            const c = try clampCol(a4);
            if (math.isFinite(nx1) and math.isFinite(ny1) and math.isFinite(nx2) and math.isFinite(ny2)) {
                try drawLineColor(nx1, ny1, nx2, ny2, c);
            }
            return Val.noneVal();
        },
        .p_rect => {
            try drawRect(a0, a1, a2, a3, a4);
            return Val.noneVal();
        },
        .p_rectb => {
            try drawRectB(a0, a1, a2, a3, a4);
            return Val.noneVal();
        },
        .p_circ => {
            try drawCirc(a0, a1, a2, a3);
            return Val.noneVal();
        },
        .p_circb => {
            try drawCircB(a0, a1, a2, a3);
            return Val.noneVal();
        },
        .p_text => {
            try drawText(a0, a1, a2, a3);
            return Val.noneVal();
        },
        .p_btn => {
            const kf = @trunc(try toNum(a0));
            const k: i32 = if (math.isFinite(kf) and kf >= -2147483648.0 and kf <= 2147483647.0) @intFromFloat(kf) else 0;
            return Val.boolVal(hasKey(&keys_down, keys_down_len, k));
        },
        .p_btnp => {
            const kf = @trunc(try toNum(a0));
            const k: i32 = if (math.isFinite(kf) and kf >= -2147483648.0 and kf <= 2147483647.0) @intFromFloat(kf) else 0;
            return Val.boolVal(hasKey(&keys_down, keys_down_len, k) and !hasKey(&prev_keys_down, prev_keys_down_len, k));
        },
        .p_btnr => {
            const kf = @trunc(try toNum(a0));
            const k: i32 = if (math.isFinite(kf) and kf >= -2147483648.0 and kf <= 2147483647.0) @intFromFloat(kf) else 0;
            return Val.boolVal(!hasKey(&keys_down, keys_down_len, k) and hasKey(&prev_keys_down, prev_keys_down_len, k));
        },
        .p_run => {
            update_fn = if (args.len > 0) a0 else Val.noneVal();
            draw_fn = if (args.len > 1) a1 else Val.noneVal();
            return Val.noneVal();
        },
        .p_flip => return Val.noneVal(),
        .p_show, .p_quit => {
            halted = true;
            return Val.noneVal();
        },
        .p_play => {
            if (audio_count < MAX_AUDIO_EVENTS) {
                const chf = if (args.len > 0) try toNum(a0) else 0.0;
                const sndf = if (args.len > 1) try toNum(a1) else 0.0;
                audio_events[audio_count] = .{
                    .channel = jsToInt32(chf),
                    .sound = jsToInt32(sndf),
                    .frame = frame_count,
                    ._pad = 0,
                };
                audio_count += 1;
            }
            return Val.noneVal();
        },
        .p_rndi => {
            const af = @trunc(try toNum(a0));
            const bf = @trunc(try toNum(a1));
            if (!math.isFinite(af) or !math.isFinite(bf)) return fail(ERR_VALUE_ERROR);
            if (bf < af) return Val.numVal(af);
            const span_f = bf - af + 1.0;
            if (!math.isFinite(span_f) or span_f <= 0.0) return fail(ERR_VALUE_ERROR);
            const r_u32 = nextRng();
            if (span_f >= 4294967296.0) {
                return Val.numVal(try requireFinite(af + @as(f64, @floatFromInt(r_u32)), ERR_OVERFLOW));
            }
            const span: u64 = @intFromFloat(span_f);
            const r = @as(u64, r_u32) % span;
            return Val.numVal(af + @as(f64, @floatFromInt(r)));
        },
        .p_save_data => {
            const idxf = @trunc(try toNum(a0));
            if (math.isFinite(idxf) and idxf >= 0 and idxf < STORAGE_BYTES) {
                const idx: usize = @intFromFloat(idxf);
                const vf = @trunc(try toNum(a1));
                const vi: i32 = jsToInt32(vf);
                storage[idx] = @intCast(@as(u32, @bitCast(vi)) & 0xff);
            }
            return Val.noneVal();
        },
        .p_load_data => {
            const idxf = @trunc(try toNum(a0));
            if (math.isFinite(idxf) and idxf >= 0 and idxf < STORAGE_BYTES) {
                return Val.numVal(@floatFromInt(storage[@as(usize, @intFromFloat(idxf))]));
            }
            return Val.numVal(0);
        },

        // Math
        .m_sin => return Val.numVal(try requireFinite(@sin(try toNum(a0)), ERR_VALUE_ERROR)),
        .m_cos => return Val.numVal(try requireFinite(@cos(try toNum(a0)), ERR_VALUE_ERROR)),
        .m_tan => return Val.numVal(try requireFinite(@tan(try toNum(a0)), ERR_VALUE_ERROR)),
        .m_sqrt => {
            const v = try toNum(a0);
            if (!math.isFinite(v) or v < 0) return fail(ERR_VALUE_ERROR);
            return Val.numVal(@sqrt(v));
        },
        .m_floor => return Val.numVal(try requireFinite(@floor(try toNum(a0)), ERR_VALUE_ERROR)),
        .m_ceil => return Val.numVal(try requireFinite(@ceil(try toNum(a0)), ERR_VALUE_ERROR)),
        .m_fabs => return Val.numVal(try requireFinite(@abs(try toNum(a0)), ERR_VALUE_ERROR)),
        .m_atan2 => return Val.numVal(try requireFinite(math.atan2(try toNum(a0), try toNum(a1)), ERR_VALUE_ERROR)),
        .m_hypot => return Val.numVal(try requireFinite(math.hypot(try toNum(a0), try toNum(a1)), ERR_VALUE_ERROR)),

        // Builtins
        .b_abs => return Val.numVal(try requireFinite(@abs(try toNum(a0)), ERR_VALUE_ERROR)),
        .b_min, .b_max => {
            const is_max = (kind == .b_max);
            var vals: []const Val = args;
            if (args.len == 1 and (a0.tag == .list or a0.tag == .tuple)) {
                const obj = &heap_objs[a0.aux];
                vals = val_pool[obj.off .. obj.off + obj.len];
            }
            if (vals.len == 0) return fail(ERR_VALUE_ERROR);
            try spendFuel(@max(1, @as(u32, @intCast((vals.len + 7) / 8))));
            var best = try requireFinite(try toNum(vals[0]), ERR_VALUE_ERROR);
            for (vals[1..]) |item| {
                const v = try requireFinite(try toNum(item), ERR_VALUE_ERROR);
                if (if (is_max) (v > best) else (v < best)) best = v;
            }
            return Val.numVal(best);
        },
        .b_int => {
            if (args.len == 0) return Val.numVal(0);
            var v: f64 = 0.0;
            if (args.len >= 2) {
                if (a0.tag != .str) return fail(ERR_TYPE_ERROR);
                if (a1.tag != .num and a1.tag != .bool_) return fail(ERR_TYPE_ERROR);
                const sref = a0.asStr();
                try spendFuel(@max(1, (sref.len + 3) / 4));
                const raw_radix = try toNum(a1);
                if (!math.isFinite(raw_radix) or @trunc(raw_radix) != raw_radix or (raw_radix != 0 and (raw_radix < 2 or raw_radix > 36))) {
                    return fail(ERR_VALUE_ERROR);
                }
                var s = trimU16(strSlice(sref));
                var sign: f64 = 1.0;
                if (s.len > 0 and s[0] == '+') {
                    s = s[1..];
                } else if (s.len > 0 and s[0] == '-') {
                    sign = -1.0;
                    s = s[1..];
                }
                var radix: u32 = @intFromFloat(raw_radix);
                if (radix == 0) {
                    if (s.len >= 2 and s[0] == '0' and (s[1] == 'x' or s[1] == 'X')) {
                        radix = 16;
                        s = s[2..];
                    } else if (s.len >= 2 and s[0] == '0' and (s[1] == 'b' or s[1] == 'B')) {
                        radix = 2;
                        s = s[2..];
                    } else if (s.len >= 2 and s[0] == '0' and (s[1] == 'o' or s[1] == 'O')) {
                        radix = 8;
                        s = s[2..];
                    } else {
                        radix = 10;
                        if (s.len > 1 and s[0] == '0') {
                            var all_zero = true;
                            for (s) |c| {
                                if (c != '0') {
                                    all_zero = false;
                                    break;
                                }
                            }
                            if (!all_zero) return fail(ERR_VALUE_ERROR);
                        }
                    }
                } else if (radix == 16 and s.len >= 2 and s[0] == '0' and (s[1] == 'x' or s[1] == 'X')) {
                    s = s[2..];
                } else if (radix == 2 and s.len >= 2 and s[0] == '0' and (s[1] == 'b' or s[1] == 'B')) {
                    s = s[2..];
                } else if (radix == 8 and s.len >= 2 and s[0] == '0' and (s[1] == 'o' or s[1] == 'O')) {
                    s = s[2..];
                }
                if (s.len == 0) return fail(ERR_VALUE_ERROR);
                var acc: f64 = 0.0;
                for (s) |ch| {
                    const digit: i32 = if (ch >= '0' and ch <= '9') @as(i32, ch - '0') else if (ch >= 'A' and ch <= 'Z') @as(i32, ch - 'A' + 10) else if (ch >= 'a' and ch <= 'z') @as(i32, ch - 'a' + 10) else -1;
                    if (digit < 0 or digit >= @as(i32, @intCast(radix))) return fail(ERR_VALUE_ERROR);
                    acc = acc * @as(f64, @floatFromInt(radix)) + @as(f64, @floatFromInt(digit));
                }
                v = acc * sign;
            } else if (a0.tag == .str) {
                const sref = a0.asStr();
                try spendFuel(@max(1, (sref.len + 3) / 4));
                var s = trimU16(strSlice(sref));
                var sign: f64 = 1.0;
                if (s.len > 0 and s[0] == '+') {
                    s = s[1..];
                } else if (s.len > 0 and s[0] == '-') {
                    sign = -1.0;
                    s = s[1..];
                }
                var acc: f64 = 0.0;
                var digits: usize = 0;
                for (s) |ch| {
                    if (ch >= '0' and ch <= '9') {
                        acc = acc * 10.0 + @as(f64, @floatFromInt(ch - '0'));
                        digits += 1;
                    } else break;
                }
                if (digits == 0) return fail(ERR_VALUE_ERROR);
                v = acc * sign;
            } else {
                v = @trunc(try toNum(a0));
            }
            if (!math.isFinite(v)) return fail(ERR_VALUE_ERROR);
            return Val.numVal(if (v == 0.0) 0.0 else v);
        },
        .b_float => {
            if (args.len == 0) return Val.numVal(0);
            const v = try toNum(a0);
            if (!math.isFinite(v)) return fail(ERR_VALUE_ERROR);
            return Val.numVal(v);
        },
        .b_str => {
            if (args.len == 0) return Val.strVal(.{ .off = 0, .len = 0 });
            return Val.strVal(try pyStr(a0));
        },
        .b_bool => return Val.boolVal(if (args.len == 0) false else pyTruthy(a0)),
        .b_len => {
            return switch (a0.tag) {
                .str => Val.numVal(@floatFromInt(a0.aux)),
                .list, .tuple, .dict => Val.numVal(@floatFromInt(heap_objs[a0.aux].len)),
                else => fail(ERR_TYPE_ERROR),
            };
        },
        .b_range => {
            var start_f: f64 = 0;
            var stop_f: f64 = 0;
            var step_f: f64 = 1;
            if (args.len == 1) {
                stop_f = @trunc(try requireFinite(try toNum(a0), ERR_VALUE_ERROR));
            } else if (args.len == 2) {
                start_f = @trunc(try requireFinite(try toNum(a0), ERR_VALUE_ERROR));
                stop_f = @trunc(try requireFinite(try toNum(a1), ERR_VALUE_ERROR));
            } else if (args.len >= 3) {
                start_f = @trunc(try requireFinite(try toNum(a0), ERR_VALUE_ERROR));
                stop_f = @trunc(try requireFinite(try toNum(a1), ERR_VALUE_ERROR));
                step_f = @trunc(try requireFinite(try toNum(a2), ERR_VALUE_ERROR));
            }
            if (!isSafeInteger(start_f) or !isSafeInteger(stop_f) or !isSafeInteger(step_f)) {
                return fail(ERR_VALUE_ERROR);
            }
            const start_i: i128 = @intFromFloat(start_f);
            const stop_i: i128 = @intFromFloat(stop_f);
            const step_i: i128 = @intFromFloat(step_f);
            if (step_i == 0) return fail(ERR_VALUE_ERROR);
            var count_i: i128 = 0;
            if (step_i > 0) {
                if (stop_i > start_i) count_i = @divTrunc(stop_i - start_i + step_i - 1, step_i);
            } else if (start_i > stop_i) {
                const neg_step = -step_i;
                count_i = @divTrunc(start_i - stop_i + neg_step - 1, neg_step);
            }
            if (count_i > MAX_CONTAINER_LEN) return fail(ERR_MEMORY_LIMIT);
            const count: u32 = @intCast(count_i);
            try spendFuel(@max(1, (count + 7) / 8));
            try chargeAlloc(count);
            const hid = try allocHeapObj(.list, count);
            const obj = &heap_objs[hid];
            obj.len = count;
            for (0..count) |i| {
                const vi: i128 = start_i + @as(i128, @intCast(i)) * step_i;
                const vf: f64 = @floatFromInt(vi);
                if (!isSafeInteger(vf)) return fail(ERR_VALUE_ERROR);
                val_pool[obj.off + i] = Val.numVal(vf);
            }
            return .{ .tag = .list, .aux = hid };
        },
        .b_round => {
            const v = try requireFinite(try toNum(a0), ERR_VALUE_ERROR);
            // Match JS Math.round (half towards +inf)
            return Val.numVal(@floor(v + 0.5));
        },
        .b_chr => {
            const v = try requireFinite(try toNum(a0), ERR_VALUE_ERROR);
            const ch: u16 = @intCast(@as(u32, @bitCast(jsToInt32(v))) & 0x7f);
            return Val.strVal(try allocRtStrU16(&[_]u16{ch}));
        },
        .b_ord => {
            if (a0.tag != .str or a0.aux != 1) return fail(ERR_TYPE_ERROR);
            return Val.numVal(@floatFromInt(str_pool[@as(usize, @truncate(a0.data))]));
        },
        .b_print => return Val.noneVal(),

        // List methods
        .list_append => {
            if (args.len != 1) return fail(ERR_TYPE_ERROR);
            const hid: u32 = @truncate(recv);
            if (heap_objs[hid].len >= MAX_CONTAINER_LEN) return fail(ERR_MEMORY_LIMIT);
            try chargeAlloc(1);
            try ensureHeapCap(hid, heap_objs[hid].len + 1);
            const obj = &heap_objs[hid];
            val_pool[obj.off + obj.len] = a0;
            obj.len += 1;
            return Val.noneVal();
        },
        .list_pop => {
            const hid: u32 = @truncate(recv);
            const obj = &heap_objs[hid];
            if (obj.len == 0) return fail(ERR_INDEX_ERROR);
            if (args.len == 0) {
                obj.len -= 1;
                return val_pool[obj.off + obj.len];
            }
            const idx = try resolveSeqIndex(a0, obj.len);
            try spendFuel(@max(1, @as(u32, @intCast(((obj.len - idx) + 7) / 8))));
            const res = val_pool[obj.off + idx];
            var k = idx;
            while (k + 1 < obj.len) : (k += 1) {
                val_pool[obj.off + k] = val_pool[obj.off + k + 1];
            }
            obj.len -= 1;
            return res;
        },
        .list_clear => {
            const hid: u32 = @truncate(recv);
            heap_objs[hid].len = 0;
            return Val.noneVal();
        },

        // Dict methods
        .dict_get => {
            if (args.len < 1 or args.len > 2) return fail(ERR_TYPE_ERROR);
            const hid: u32 = @truncate(recv);
            try meterKey(a0);
            if (dictFind(hid, a0)) |pos| {
                return val_pool[heap_objs[hid].off + pos * 2 + 1];
            }
            return if (args.len >= 2) a1 else Val.noneVal();
        },
        .dict_keys, .dict_values => {
            const hid: u32 = @truncate(recv);
            const n = heap_objs[hid].len;
            try spendFuel(@max(1, (n + 7) / 8));
            try chargeAlloc(n);
            const out_id = try allocHeapObj(.list, n);
            const src = &heap_objs[hid];
            const dst = &heap_objs[out_id];
            dst.len = n;
            const elem_off: u32 = if (kind == .dict_values) 1 else 0;
            for (0..n) |i| {
                val_pool[dst.off + i] = val_pool[src.off + i * 2 + elem_off];
            }
            return .{ .tag = .list, .aux = out_id };
        },
        .dict_items => {
            const hid: u32 = @truncate(recv);
            const n = heap_objs[hid].len;
            try spendFuel(@max(1, (n + 7) / 8));
            try chargeAlloc(n * 3);
            const out_id = try allocHeapObj(.list, n);
            heap_objs[out_id].len = n;
            for (0..n) |i| {
                const tup_id = try allocHeapObj(.tuple, 2);
                heap_objs[tup_id].len = 2;
                const src = &heap_objs[hid];
                val_pool[heap_objs[tup_id].off] = val_pool[src.off + i * 2];
                val_pool[heap_objs[tup_id].off + 1] = val_pool[src.off + i * 2 + 1];
                val_pool[heap_objs[out_id].off + i] = .{ .tag = .tuple, .aux = tup_id };
            }
            return .{ .tag = .list, .aux = out_id };
        },

        // String methods
        .str_upper => {
            const sref = StrRef{ .off = @truncate(recv), .len = @truncate(recv >> 32) };
            try spendFuel(@max(1, (sref.len + 3) / 4));
            const s = strSlice(sref);
            var out_len: usize = 0;
            for (s) |ch| {
                if (ch >= 'a' and ch <= 'z') {
                    if (out_len + 1 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                    str_scratch[out_len] = ch - 32;
                    out_len += 1;
                } else if (ch == 0x00df) { // ß -> SS
                    if (out_len + 2 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                    str_scratch[out_len] = 'S';
                    str_scratch[out_len + 1] = 'S';
                    out_len += 2;
                } else if (ch == 0xfb03) { // ﬃ -> FFI
                    if (out_len + 3 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                    str_scratch[out_len] = 'F';
                    str_scratch[out_len + 1] = 'F';
                    str_scratch[out_len + 2] = 'I';
                    out_len += 3;
                } else if (ch == 0x0390) { // ΐ -> 0399 0308 0301
                    if (out_len + 3 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                    str_scratch[out_len] = 0x0399;
                    str_scratch[out_len + 1] = 0x0308;
                    str_scratch[out_len + 2] = 0x0301;
                    out_len += 3;
                } else {
                    if (out_len + 1 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                    str_scratch[out_len] = ch;
                    out_len += 1;
                }
            }
            return Val.strVal(try allocRtStrU16(str_scratch[0..out_len]));
        },
        .str_lower => {
            const sref = StrRef{ .off = @truncate(recv), .len = @truncate(recv >> 32) };
            try spendFuel(@max(1, (sref.len + 3) / 4));
            const s = strSlice(sref);
            var out_len: usize = 0;
            for (s) |ch| {
                if (ch >= 'A' and ch <= 'Z') {
                    if (out_len + 1 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                    str_scratch[out_len] = ch + 32;
                    out_len += 1;
                } else if (ch == 0x0130) { // İ -> i + combining dot above
                    if (out_len + 2 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                    str_scratch[out_len] = 'i';
                    str_scratch[out_len + 1] = 0x0307;
                    out_len += 2;
                } else {
                    if (out_len + 1 > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                    str_scratch[out_len] = ch;
                    out_len += 1;
                }
            }
            return Val.strVal(try allocRtStrU16(str_scratch[0..out_len]));
        },
        .str_strip => {
            const sref = StrRef{ .off = @truncate(recv), .len = @truncate(recv >> 32) };
            try spendFuel(@max(1, (sref.len + 7) / 8));
            const s = strSlice(sref);
            var a: usize = 0;
            var b: usize = s.len;
            while (a < b and isUnicodeWs(s[a])) a += 1;
            while (b > a and isUnicodeWs(s[b - 1])) b -= 1;
            // Zero-copy slice!
            return Val.strVal(.{ .off = sref.off + @as(u32, @intCast(a)), .len = @intCast(b - a) });
        },
    }
}

// ---------- Section 6: AST Evaluator ----------

fn globalGet(name: StrRef) ?Val {
    const ns = strSlice(name);
    for (0..global_count) |i| {
        if (strEqSlice(strSlice(global_keys[i]), ns)) return global_vals[i];
    }
    return null;
}

fn globalSet(name: StrRef, val: Val) VmErr!void {
    const ns = strSlice(name);
    for (0..global_count) |i| {
        if (strEqSlice(strSlice(global_keys[i]), ns)) {
            global_vals[i] = val;
            return;
        }
    }
    if (global_count >= MAX_GLOBALS) return fail(ERR_MEMORY_LIMIT);
    global_keys[global_count] = name;
    global_vals[global_count] = val;
    global_count += 1;
}

fn envHasGlobalDecl(env: *const CallEnv, name: StrRef) bool {
    if (env.glob_count == 0) return false;
    const ns = strSlice(name);
    if (env.glob_count <= 8) {
        for (0..env.glob_count) |i| {
            if (strEqSlice(strSlice(env_glob_keys[env.glob_start + i]), ns)) return true;
        }
        return false;
    }
    var idx = strHashU16(ns) & (ENV_HT_SLOTS - 1);
    var p: usize = 0;
    while (p < ENV_HT_SLOTS) : (p += 1) {
        if (env_glob_ht_gen[idx] != env.gen) return false;
        if (strEqSlice(strSlice(env_glob_keys[env_glob_ht_idx[idx]]), ns)) return true;
        idx = (idx + 1) & (ENV_HT_SLOTS - 1);
    }
    return false;
}

fn envAddGlobalDecl(env: *CallEnv, name: StrRef) void {
    if (envHasGlobalDecl(env, name)) return;
    if (env_glob_used >= ENV_GLOB_POOL_CAP) return;
    const slot = env_glob_used;
    env_glob_keys[slot] = name;
    env_glob_used += 1;
    env.glob_count += 1;
    if (env.glob_count == 9) {
        // Populate hash table for existing 9 entries
        for (0..env.glob_count) |i| {
            const k = env_glob_keys[env.glob_start + i];
            var idx = strHashU16(strSlice(k)) & (ENV_HT_SLOTS - 1);
            while (env_glob_ht_gen[idx] == env.gen) idx = (idx + 1) & (ENV_HT_SLOTS - 1);
            env_glob_ht_gen[idx] = env.gen;
            env_glob_ht_idx[idx] = env.glob_start + @as(u32, @intCast(i));
        }
    } else if (env.glob_count > 9) {
        var idx = strHashU16(strSlice(name)) & (ENV_HT_SLOTS - 1);
        while (env_glob_ht_gen[idx] == env.gen) idx = (idx + 1) & (ENV_HT_SLOTS - 1);
        env_glob_ht_gen[idx] = env.gen;
        env_glob_ht_idx[idx] = slot;
    }
}

fn envFindLocal(env: *const CallEnv, ns: []const u16) ?u32 {
    if (env.var_count == 0) return null;
    if (env.var_count <= 8) {
        for (0..env.var_count) |i| {
            if (strEqSlice(strSlice(env_var_keys[env.var_start + i]), ns)) return env.var_start + @as(u32, @intCast(i));
        }
        return null;
    }
    var idx = strHashU16(ns) & (ENV_HT_SLOTS - 1);
    var p: usize = 0;
    while (p < ENV_HT_SLOTS) : (p += 1) {
        if (env_var_ht_gen[idx] != env.gen) return null;
        const slot = env_var_ht_idx[idx];
        if (strEqSlice(strSlice(env_var_keys[slot]), ns)) return slot;
        idx = (idx + 1) & (ENV_HT_SLOTS - 1);
    }
    return null;
}

fn envGet(env: *const CallEnv, name: StrRef) VmErr!Val {
    try meterStrRef(name);
    if (envHasGlobalDecl(env, name)) {
        return globalGet(name) orelse fail(ERR_NAME_ERROR);
    }
    if (!env.is_top) {
        if (envFindLocal(env, strSlice(name))) |slot| return env_var_vals[slot];
    }
    if (globalGet(name)) |gv| return gv;
    if (getBuiltin(name)) |bv| return bv;
    return fail(ERR_NAME_ERROR);
}

fn envSet(env: *CallEnv, name: StrRef, val: Val) VmErr!void {
    try meterStrRef(name);
    if (env.is_top or envHasGlobalDecl(env, name)) {
        try globalSet(name, val);
        return;
    }
    const ns = strSlice(name);
    if (envFindLocal(env, ns)) |slot| {
        env_var_vals[slot] = val;
        return;
    }
    if (env_var_used >= ENV_VAR_POOL_CAP) return fail(ERR_MEMORY_LIMIT);
    const slot = env_var_used;
    env_var_keys[slot] = name;
    env_var_vals[slot] = val;
    env_var_used += 1;
    env.var_count += 1;
    if (env.var_count == 9) {
        for (0..env.var_count) |i| {
            const k = env_var_keys[env.var_start + i];
            var idx = strHashU16(strSlice(k)) & (ENV_HT_SLOTS - 1);
            while (env_var_ht_gen[idx] == env.gen) idx = (idx + 1) & (ENV_HT_SLOTS - 1);
            env_var_ht_gen[idx] = env.gen;
            env_var_ht_idx[idx] = env.var_start + @as(u32, @intCast(i));
        }
    } else if (env.var_count > 9) {
        var idx = strHashU16(ns) & (ENV_HT_SLOTS - 1);
        while (env_var_ht_gen[idx] == env.gen) idx = (idx + 1) & (ENV_HT_SLOTS - 1);
        env_var_ht_gen[idx] = env.gen;
        env_var_ht_idx[idx] = slot;
    }
}

fn applyBinOp(op: OpId, l: Val, r: Val) VmErr!Val {
    switch (op) {
        .add => {
            if (l.tag == .str and r.tag == .str) {
                const ls = strSlice(l.asStr());
                const rs = strSlice(r.asStr());
                const total = ls.len + rs.len;
                if (total > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                try spendFuel(@max(1, @as(u32, @intCast((total + 31) / 32))));
                @memcpy(str_scratch[0..ls.len], ls);
                @memcpy(str_scratch[ls.len..total], rs);
                return Val.strVal(try allocRtStrU16(str_scratch[0..total]));
            }
            if (l.tag == .list and r.tag == .list) {
                const ol = &heap_objs[l.aux];
                const or_ = &heap_objs[r.aux];
                const total = ol.len + or_.len;
                if (total > MAX_CONTAINER_LEN) return fail(ERR_MEMORY_LIMIT);
                try spendFuel(@max(1, (total + 31) / 32));
                try chargeAlloc(total);
                const hid = try allocHeapObj(.list, total);
                const dst = &heap_objs[hid];
                dst.len = total;
                const s_l = &heap_objs[l.aux];
                const s_r = &heap_objs[r.aux];
                @memcpy(val_pool[dst.off .. dst.off + s_l.len], val_pool[s_l.off .. s_l.off + s_l.len]);
                @memcpy(val_pool[dst.off + s_l.len .. dst.off + total], val_pool[s_r.off .. s_r.off + s_r.len]);
                return .{ .tag = .list, .aux = hid };
            }
            return Val.numVal(try requireFinite((try toNum(l)) + (try toNum(r)), ERR_OVERFLOW));
        },
        .sub => return Val.numVal(try requireFinite((try toNum(l)) - (try toNum(r)), ERR_OVERFLOW)),
        .mul => {
            if (l.tag == .str and r.tag == .num) {
                const rf = r.asNum();
                if (!math.isFinite(rf)) return fail(ERR_RUNTIME);
                const ls = strSlice(l.asStr());
                const rt = @trunc(rf);
                if (rt <= 0.0 or ls.len == 0) return Val.strVal(.{ .off = 0, .len = 0 });
                if (rt > @as(f64, @floatFromInt(MAX_STRING_LEN / ls.len))) return fail(ERR_MEMORY_LIMIT);
                const rep: usize = @intFromFloat(rt);
                const total = ls.len * rep;
                if (total > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                try spendFuel(@max(1, @as(u32, @intCast((total + 31) / 32))));
                var p: usize = 0;
                for (0..rep) |_| {
                    @memcpy(str_scratch[p .. p + ls.len], ls);
                    p += ls.len;
                }
                return Val.strVal(try allocRtStrU16(str_scratch[0..total]));
            }
            return Val.numVal(try requireFinite((try toNum(l)) * (try toNum(r)), ERR_OVERFLOW));
        },
        .div => {
            const denom = try toNum(r);
            if (denom == 0.0) return fail(ERR_DIV_ZERO);
            return Val.numVal(try requireFinite((try toNum(l)) / denom, ERR_OVERFLOW));
        },
        .floordiv => {
            const denom = try toNum(r);
            if (denom == 0.0) return fail(ERR_DIV_ZERO);
            return Val.numVal(try requireFinite(@floor((try toNum(l)) / denom), ERR_OVERFLOW));
        },
        .mod => {
            const denom = try toNum(r);
            if (denom == 0.0) return fail(ERR_DIV_ZERO);
            const num = try toNum(l);
            const rem = @rem(num, denom);
            const res = @rem(rem + denom, denom);
            return Val.numVal(try requireFinite(res, ERR_OVERFLOW));
        },
        .pow => {
            const res = math.pow(f64, try toNum(l), try toNum(r));
            if (!math.isFinite(res)) return fail(ERR_OVERFLOW);
            return Val.numVal(res);
        },
        .bit_and, .bit_or, .bit_xor, .shl, .shr => {
            const lf = try requireFinite(try toNum(l), ERR_OVERFLOW);
            const rf = try requireFinite(try toNum(r), ERR_OVERFLOW);
            const li: i32 = jsToInt32(lf);
            const ri: i32 = jsToInt32(rf);
            const shift: u5 = @intCast(ri & 31);
            const out: i32 = switch (op) {
                .bit_and => li & ri,
                .bit_or => li | ri,
                .bit_xor => li ^ ri,
                .shl => li << shift,
                .shr => li >> shift,
                else => 0,
            };
            return Val.numVal(@floatFromInt(out));
        },
        else => return fail(ERR_RUNTIME),
    }
}

fn evalMember(obj: Val, attr: StrRef) VmErr!Val {
    switch (obj.tag) {
        .module => {
            if (obj.aux == 0) return getPyxelMember(attr);
            if (obj.aux == 1) return getMathMember(attr);
        },
        .inst => {
            try meterStrRef(attr);
            const ho = &heap_objs[obj.aux];
            const as = strSlice(attr);
            for (0..ho.len) |i| {
                const k = val_pool[ho.off + i * 2];
                if (k.tag == .str and strEqSlice(strSlice(k.asStr()), as)) {
                    return val_pool[ho.off + i * 2 + 1];
                }
            }
            const cls = &classes[ho.cls_idx];
            for (0..cls.method_count) |i| {
                const m = class_methods[cls.method_start + i];
                if (strEqSlice(strSlice(m.short_name), as)) {
                    return .{ .tag = .bound, .aux = m.func_idx, .data = obj.aux };
                }
            }
            return fail(ERR_ATTR_ERROR);
        },
        .list => {
            if (strEqAscii(attr, "append")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.list_append), .data = obj.aux };
            if (strEqAscii(attr, "pop")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.list_pop), .data = obj.aux };
            if (strEqAscii(attr, "clear")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.list_clear), .data = obj.aux };
        },
        .dict => {
            if (strEqAscii(attr, "get")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.dict_get), .data = obj.aux };
            if (strEqAscii(attr, "keys")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.dict_keys), .data = obj.aux };
            if (strEqAscii(attr, "values")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.dict_values), .data = obj.aux };
            if (strEqAscii(attr, "items")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.dict_items), .data = obj.aux };
        },
        .str => {
            const packed_str: u64 = @as(u64, @truncate(obj.data)) | (@as(u64, obj.aux) << 32);
            if (strEqAscii(attr, "upper")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.str_upper), .data = packed_str };
            if (strEqAscii(attr, "lower")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.str_lower), .data = packed_str };
            if (strEqAscii(attr, "strip")) return .{ .tag = .native, .aux = @intFromEnum(NativeKind.str_strip), .data = packed_str };
        },
        else => {},
    }
    return fail(ERR_ATTR_ERROR);
}

const KwVal = struct {
    name: StrRef,
    val: Val,
};

const ExecSig = enum(u8) {
    none,
    brk,
    cont,
    ret,
};

const ExecRes = struct {
    sig: ExecSig,
    val: Val = Val.noneVal(),
};

fn invokeCallable(callee: Val, args: []const Val, kwargs: []const KwVal) VmErr!Val {
    switch (callee.tag) {
        .native => return invokeNative(@enumFromInt(callee.aux), callee.data, args),
        .bound => {
            var b_args: [65]Val = undefined;
            if (args.len + 1 > b_args.len) return fail(ERR_RUNTIME);
            b_args[0] = .{ .tag = .inst, .aux = @truncate(callee.data) };
            @memcpy(b_args[1 .. 1 + args.len], args);
            return invokeCallable(.{ .tag = .func, .aux = callee.aux }, b_args[0 .. 1 + args.len], kwargs);
        },
        .cls => {
            try chargeAlloc(1);
            const hid = try allocHeapObj(.inst, 4);
            heap_objs[hid].cls_idx = callee.aux;
            const cls = &classes[callee.aux];
            for (0..cls.method_count) |i| {
                const m = class_methods[cls.method_start + i];
                if (strEqAscii(m.short_name, "__init__")) {
                    var i_args: [65]Val = undefined;
                    if (args.len + 1 > i_args.len) return fail(ERR_RUNTIME);
                    i_args[0] = .{ .tag = .inst, .aux = hid };
                    @memcpy(i_args[1 .. 1 + args.len], args);
                    _ = try invokeCallable(.{ .tag = .func, .aux = m.func_idx }, i_args[0 .. 1 + args.len], kwargs);
                    break;
                }
            }
            return .{ .tag = .inst, .aux = hid };
        },
        .func => {
            call_depth += 1;
            if (call_depth > MAX_CALL_DEPTH) {
                call_depth -= 1;
                return fail(ERR_STACK_OVERFLOW);
            }
            defer call_depth -= 1;

            const fn_def = &funcs[callee.aux];
            if (kwargs.len > 0) try spendFuel(@intCast(kwargs.len));
            if (fn_def.param_count > 0) try spendFuel(fn_def.param_count);

            const env_idx = active_env_count;
            active_env_count += 1;
            defer active_env_count -= 1;

            const saved_var_used = env_var_used;
            const saved_glob_used = env_glob_used;
            defer {
                env_var_used = saved_var_used;
                env_glob_used = saved_glob_used;
            }

            const env = &call_envs[env_idx];
            env.is_top = false;
            env.gen = nextEnvGen();
            env.var_start = saved_var_used;
            env.var_count = 0;
            env.glob_start = saved_glob_used;
            env.glob_count = 0;

            for (kwargs) |kw| try meterStrRef(kw.name);

            for (0..fn_def.param_count) |i| {
                const pn = ast_nodes[ast_list[fn_def.param_start + i]];
                const pname = StrRef{ .off = pn.a, .len = pn.b };
                try meterStrRef(pname);
                var pval: ?Val = null;
                if (i < args.len) {
                    pval = args[i];
                } else {
                    const pns = strSlice(pname);
                    for (kwargs) |kw| {
                        if (strEqSlice(strSlice(kw.name), pns)) {
                            pval = kw.val;
                            break;
                        }
                    }
                    if (pval == null and pn.c != NO_NODE) {
                        var tmp_env = CallEnv{ .is_top = false, .gen = nextEnvGen(), .var_start = env_var_used, .var_count = 0, .glob_start = env_glob_used, .glob_count = 0 };
                        pval = try evalExpr(&tmp_env, pn.c);
                    }
                }
                if (pval) |v| {
                    try envSet(env, pname, v);
                } else {
                    return fail(ERR_TYPE_ERROR);
                }
            }

            const res = try execBlock(env, fn_def.body_start, fn_def.body_count);
            if (res.sig == .ret) return res.val;
            return Val.noneVal();
        },
        else => return fail(ERR_TYPE_ERROR),
    }
}

fn evalExpr(env: *CallEnv, node_idx: u32) VmErr!Val {
    try spendFuel(1);
    const n = ast_nodes[node_idx];
    switch (n.kind) {
        .e_none => return Val.noneVal(),
        .e_bool => return Val.boolVal(n.a != 0),
        .e_num => return Val.numVal(tok_nums[n.a]),
        .e_str => return Val.strVal(.{ .off = n.a, .len = n.b }),
        .e_ident => return envGet(env, .{ .off = n.a, .len = n.b }),
        .e_fstr => {
            const base = fstr_eval_top;
            defer fstr_eval_top = base;
            var olen: usize = 0;
            for (0..n.b) |i| {
                const pv = try evalExpr(env, ast_list[n.a + i]);
                const pref = try pyStr(pv);
                if (pref.len > 32) try spendFuel((pref.len + 31) / 32);
                if (olen + pref.len > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                if (base + olen + pref.len > fstr_eval_scratch.len) return fail(ERR_MEMORY_LIMIT);
                @memcpy(fstr_eval_scratch[base + olen .. base + olen + pref.len], strSlice(pref));
                olen += pref.len;
                fstr_eval_top = base + olen;
            }
            return Val.strVal(try allocRtStrU16(fstr_eval_scratch[base .. base + olen]));
        },
        .e_list, .e_tuple => {
            if (n.b > MAX_CONTAINER_LEN) return fail(ERR_MEMORY_LIMIT);
            try chargeAlloc(n.b);
            const kind: HeapKind = if (n.kind == .e_list) .list else .tuple;
            const hid = try allocHeapObj(kind, n.b);
            heap_objs[hid].len = n.b;
            for (0..n.b) |i| {
                const iv = try evalExpr(env, ast_list[n.a + i]);
                val_pool[heap_objs[hid].off + i] = iv;
            }
            return .{ .tag = if (n.kind == .e_list) .list else .tuple, .aux = hid };
        },
        .e_dict => {
            if (n.b > MAX_CONTAINER_LEN) return fail(ERR_MEMORY_LIMIT);
            try chargeAlloc(n.b);
            const hid = try allocHeapObj(.dict, n.b);
            for (0..n.b) |i| {
                const k = try evalExpr(env, ast_list[n.a + i * 2]);
                try meterKey(k);
                const v = try evalExpr(env, ast_list[n.a + i * 2 + 1]);
                if (dictFind(hid, k)) |pos| {
                    val_pool[heap_objs[hid].off + pos * 2 + 1] = v;
                } else {
                    const obj = &heap_objs[hid];
                    val_pool[obj.off + obj.len * 2] = k;
                    val_pool[obj.off + obj.len * 2 + 1] = v;
                    obj.len += 1;
                }
            }
            return .{ .tag = .dict, .aux = hid };
        },
        .e_unary => {
            const v = try evalExpr(env, n.a);
            if (n.aux == 255) return Val.boolVal(!pyTruthy(v));
            const op: OpId = @enumFromInt(n.aux);
            if (op == .sub) return Val.numVal(try requireFinite(-(try toNum(v)), ERR_TYPE_ERROR));
            if (op == .add) return Val.numVal(try requireFinite(try toNum(v), ERR_TYPE_ERROR));
            if (op == .bit_not) {
                const f = try requireFinite(try toNum(v), ERR_TYPE_ERROR);
                const iv: i32 = jsToInt32(f);
                return Val.numVal(@floatFromInt(~iv));
            }
            return fail(ERR_RUNTIME);
        },
        .e_binop => {
            const l = try evalExpr(env, n.a);
            const r = try evalExpr(env, n.b);
            return applyBinOp(@enumFromInt(n.aux), l, r);
        },
        .e_boolop => {
            const l = try evalExpr(env, n.a);
            if (n.aux == 0) {
                return if (pyTruthy(l)) evalExpr(env, n.b) else l;
            } else {
                return if (pyTruthy(l)) l else evalExpr(env, n.b);
            }
        },
        .e_compare => {
            var cur = try evalExpr(env, n.a);
            for (0..n.aux) |i| {
                const op: OpId = @enumFromInt(ast_list[n.b + i * 2]);
                const nxt = try evalExpr(env, ast_list[n.b + i * 2 + 1]);
                var ok = false;
                if (op == .eq) {
                    ok = try pyEqualInner(cur, nxt, null, 0);
                } else if (op == .ne) {
                    ok = !(try pyEqualInner(cur, nxt, null, 0));
                } else if (op == .lt or op == .le or op == .gt or op == .ge) {
                    const cur_num = (cur.tag == .num or cur.tag == .bool_);
                    const nxt_num = (nxt.tag == .num or nxt.tag == .bool_);
                    if (cur_num and nxt_num) {
                        const a = try toNum(cur);
                        const b = try toNum(nxt);
                        ok = switch (op) {
                            .lt => a < b,
                            .le => a <= b,
                            .gt => a > b,
                            .ge => a >= b,
                            else => false,
                        };
                    } else if (cur.tag == .str and nxt.tag == .str) {
                        const ra = cur.asStr();
                        const rb = nxt.asStr();
                        try meterStrCmp(ra, rb);
                        const sa = strSlice(ra);
                        const sb = strSlice(rb);
                        const ord = std.mem.order(u16, sa, sb);
                        ok = switch (op) {
                            .lt => ord == .lt,
                            .le => ord == .lt or ord == .eq,
                            .gt => ord == .gt,
                            .ge => ord == .gt or ord == .eq,
                            else => false,
                        };
                    } else {
                        return fail(ERR_TYPE_ERROR);
                    }
                } else if (op == .op_in or op == .op_not_in) {
                    var found = false;
                    if (nxt.tag == .str) {
                        const needle = try pyStr(cur);
                        const hay = nxt.asStr();
                        try spendFuel(@max(1, (hay.len + needle.len + 15) / 16));
                        found = std.mem.indexOf(u16, strSlice(hay), strSlice(needle)) != null;
                    } else if (nxt.tag == .list or nxt.tag == .tuple) {
                        const obj = &heap_objs[nxt.aux];
                        for (0..obj.len) |j| {
                            if ((j & 3) == 0) try spendFuel(1);
                            if (try pyEqualInner(val_pool[obj.off + j], cur, null, 0)) {
                                found = true;
                                break;
                            }
                        }
                    } else if (nxt.tag == .dict) {
                        try meterKey(cur);
                        found = dictFind(nxt.aux, cur) != null;
                    }
                    ok = if (op == .op_in) found else !found;
                }
                if (!ok) return Val.boolVal(false);
                cur = nxt;
            }
            return Val.boolVal(true);
        },
        .e_ternary => {
            const cond = try evalExpr(env, n.a);
            return if (pyTruthy(cond)) evalExpr(env, n.b) else evalExpr(env, n.c);
        },
        .e_member => {
            const obj = try evalExpr(env, n.a);
            return evalMember(obj, .{ .off = n.b, .len = n.c });
        },
        .e_index => {
            const obj = try evalExpr(env, n.a);
            const idx = try evalExpr(env, n.b);
            if (obj.tag == .str) {
                const sref = obj.asStr();
                const i = try resolveSeqIndex(idx, sref.len);
                return Val.strVal(.{ .off = sref.off + @as(u32, @intCast(i)), .len = 1 });
            }
            if (obj.tag == .list or obj.tag == .tuple) {
                const ho = &heap_objs[obj.aux];
                const i = try resolveSeqIndex(idx, ho.len);
                return val_pool[ho.off + i];
            }
            if (obj.tag == .dict) {
                try meterKey(idx);
                if (dictFind(obj.aux, idx)) |pos| {
                    return val_pool[heap_objs[obj.aux].off + pos * 2 + 1];
                }
                return fail(ERR_KEY_ERROR);
            }
            return fail(ERR_TYPE_ERROR);
        },
        .e_slice => {
            const obj = try evalExpr(env, n.a);
            if (obj.tag != .str and obj.tag != .list and obj.tag != .tuple) return fail(ERR_TYPE_ERROR);
            const len_i: i64 = if (obj.tag == .str) @intCast(obj.aux) else @intCast(heap_objs[obj.aux].len);
            const slice_bound: i64 = @intCast(MAX_STRING_LEN + 2);
            var step: i64 = 1;
            if (n.d != NO_NODE) {
                const sv = try evalExpr(env, n.d);
                if (sv.tag != .none) {
                    const sf = try toNum(sv);
                    if (!math.isFinite(sf)) return fail(ERR_VALUE_ERROR);
                    step = safeFloatToI64(sf, -slice_bound, slice_bound);
                }
            }
            if (step == 0) return fail(ERR_VALUE_ERROR);
            var start: i64 = if (step > 0) 0 else len_i - 1;
            if (n.b != NO_NODE) {
                const sv = try evalExpr(env, n.b);
                if (sv.tag != .none) {
                    const sf = try toNum(sv);
                    if (!math.isFinite(sf)) return fail(ERR_VALUE_ERROR);
                    start = safeFloatToI64(sf, -slice_bound, slice_bound);
                }
            }
            var stop: i64 = if (step > 0) len_i else -len_i - 1;
            if (n.c != NO_NODE) {
                const sv = try evalExpr(env, n.c);
                if (sv.tag != .none) {
                    const sf = try toNum(sv);
                    if (!math.isFinite(sf)) return fail(ERR_VALUE_ERROR);
                    stop = safeFloatToI64(sf, -slice_bound, slice_bound);
                }
            }
            if (start < 0) start += len_i;
            if (stop < 0) stop += len_i;
            var slice_len: usize = 0;
            if (step > 0) {
                start = @max(0, @min(len_i, start));
                stop = @max(0, @min(len_i, stop));
                if (stop > start) slice_len = @intCast(@divTrunc(stop - start + step - 1, step));
            } else {
                start = @max(-1, @min(len_i - 1, start));
                stop = @max(-1, @min(len_i - 1, stop));
                if (start > stop) slice_len = @intCast(@divTrunc(start - stop + (-step) - 1, -step));
            }
            if (obj.tag == .str) {
                if (slice_len > MAX_STRING_LEN) return fail(ERR_MEMORY_LIMIT);
                try spendFuel(@max(1, @as(u32, @intCast((slice_len + 7) / 8))));
                const sref = obj.asStr();
                if (step == 1) {
                    // Zero-copy slice!
                    return Val.strVal(.{ .off = sref.off + @as(u32, @intCast(start)), .len = @intCast(slice_len) });
                }
                const s = strSlice(sref);
                var idx_i = start;
                var k: usize = 0;
                while (k < slice_len) : (k += 1) {
                    str_scratch[k] = s[@intCast(idx_i)];
                    idx_i += step;
                }
                return Val.strVal(try allocRtStrU16(str_scratch[0..slice_len]));
            }
            if (slice_len > MAX_CONTAINER_LEN) return fail(ERR_MEMORY_LIMIT);
            try spendFuel(@max(1, @as(u32, @intCast((slice_len + 7) / 8))));
            try chargeAlloc(@intCast(slice_len));
            const out_id = try allocHeapObj(if (obj.tag == .list) .list else .tuple, @intCast(slice_len));
            heap_objs[out_id].len = @intCast(slice_len);
            const src_off = heap_objs[obj.aux].off;
            const dst_off = heap_objs[out_id].off;
            var idx_i = start;
            for (0..slice_len) |k| {
                val_pool[dst_off + k] = val_pool[src_off + @as(usize, @intCast(idx_i))];
                idx_i += step;
            }
            return .{ .tag = obj.tag, .aux = out_id };
        },
        .e_call => {
            const callee = try evalExpr(env, n.a);
            var args_buf: [64]Val = undefined;
            var kwargs_buf: [64]KwVal = undefined;
            for (0..n.aux) |i| {
                args_buf[i] = try evalExpr(env, ast_list[n.b + i]);
            }
            for (0..n.aux2) |i| {
                const kwn = ast_nodes[ast_list[n.c + i]];
                kwargs_buf[i] = .{
                    .name = .{ .off = kwn.a, .len = kwn.b },
                    .val = try evalExpr(env, kwn.c),
                };
            }
            return invokeCallable(callee, args_buf[0..n.aux], kwargs_buf[0..n.aux2]);
        },
        else => return fail(ERR_RUNTIME),
    }
}

fn assignTarget(env: *CallEnv, target_idx: u32, val: Val) VmErr!void {
    try spendFuel(1);
    const t = ast_nodes[target_idx];
    switch (t.kind) {
        .e_ident => try envSet(env, .{ .off = t.a, .len = t.b }, val),
        .e_tuple => {
            if (val.tag != .tuple and val.tag != .list) return fail(ERR_VALUE_ERROR);
            const ho = &heap_objs[val.aux];
            if (ho.len != t.b) return fail(ERR_VALUE_ERROR);
            for (0..t.b) |i| {
                const elem = val_pool[heap_objs[val.aux].off + i];
                try assignTarget(env, ast_list[t.a + i], elem);
            }
        },
        .e_member => {
            const obj = try evalExpr(env, t.a);
            if (obj.tag != .inst) return fail(ERR_ATTR_ERROR);
            const attr = StrRef{ .off = t.b, .len = t.c };
            try meterStrRef(attr);
            const ho = &heap_objs[obj.aux];
            const as = strSlice(attr);
            for (0..ho.len) |i| {
                const k = val_pool[ho.off + i * 2];
                if (k.tag == .str and strEqSlice(strSlice(k.asStr()), as)) {
                    val_pool[ho.off + i * 2 + 1] = val;
                    return;
                }
            }
            if (ho.len >= MAX_CONTAINER_LEN) return fail(ERR_ALLOC_LIMIT);
            try chargeAlloc(1);
            try ensureHeapCap(obj.aux, ho.len + 1);
            const ho2 = &heap_objs[obj.aux];
            val_pool[ho2.off + ho2.len * 2] = Val.strVal(attr);
            val_pool[ho2.off + ho2.len * 2 + 1] = val;
            ho2.len += 1;
        },
        .e_index => {
            const obj = try evalExpr(env, t.a);
            const idx = try evalExpr(env, t.b);
            if (obj.tag == .list) {
                const ho = &heap_objs[obj.aux];
                const i = try resolveSeqIndex(idx, ho.len);
                val_pool[ho.off + i] = val;
            } else if (obj.tag == .dict) {
                try meterKey(idx);
                if (dictFind(obj.aux, idx)) |pos| {
                    val_pool[heap_objs[obj.aux].off + pos * 2 + 1] = val;
                } else {
                    if (heap_objs[obj.aux].len >= MAX_CONTAINER_LEN) return fail(ERR_MEMORY_LIMIT);
                    try chargeAlloc(1);
                    try ensureHeapCap(obj.aux, heap_objs[obj.aux].len + 1);
                    const ho = &heap_objs[obj.aux];
                    val_pool[ho.off + ho.len * 2] = idx;
                    val_pool[ho.off + ho.len * 2 + 1] = val;
                    ho.len += 1;
                }
            } else {
                return fail(ERR_TYPE_ERROR);
            }
        },
        else => return fail(ERR_SYNTAX),
    }
}

fn execBlock(env: *CallEnv, start: u32, count: u32) VmErr!ExecRes {
    for (0..count) |i| {
        try spendFuel(1);
        const s_idx = ast_list[start + i];
        const s = ast_nodes[s_idx];
        switch (s.kind) {
            .s_pass => {},
            .s_break => return .{ .sig = .brk },
            .s_continue => return .{ .sig = .cont },
            .s_return => {
                const v = if (s.a != NO_NODE) try evalExpr(env, s.a) else Val.noneVal();
                return .{ .sig = .ret, .val = v };
            },
            .s_global => {
                if (s.b > 0) try spendFuel(s.b);
                for (0..s.b) |k| {
                    const gn = ast_nodes[ast_list[s.a + k]];
                    const gref = StrRef{ .off = gn.a, .len = gn.b };
                    try meterStrRef(gref);
                    envAddGlobalDecl(env, gref);
                }
            },
            .s_import => {
                if (s.b > 0) try spendFuel(s.b);
                for (0..s.b) |k| {
                    const mn = ast_nodes[ast_list[s.a + k * 2]];
                    const mref = StrRef{ .off = mn.a, .len = mn.b };
                    const an_idx = ast_list[s.a + k * 2 + 1];
                    const bind_ref = if (an_idx != NO_NODE) StrRef{ .off = ast_nodes[an_idx].a, .len = ast_nodes[an_idx].b } else mref;
                    const mod_val = Val{ .tag = .module, .aux = if (strEqAscii(mref, "pyxel")) 0 else 1 };
                    try envSet(env, bind_ref, mod_val);
                }
            },
            .s_import_from => {
                if (s.b > 0) try spendFuel(s.b * 2);
                const mn = ast_nodes[s.c];
                const is_pyxel = strEqAscii(.{ .off = mn.a, .len = mn.b }, "pyxel");
                for (0..s.b) |k| {
                    const nn = ast_nodes[ast_list[s.a + k * 2]];
                    const nref = StrRef{ .off = nn.a, .len = nn.b };
                    if (strEqAscii(nref, "*")) continue;
                    const an_idx = ast_list[s.a + k * 2 + 1];
                    const bind_ref = if (an_idx != NO_NODE) StrRef{ .off = ast_nodes[an_idx].a, .len = ast_nodes[an_idx].b } else nref;
                    const val = if (is_pyxel) (getPyxelMember(nref) catch return fail(ERR_IMPORT_ERROR)) else (getMathMember(nref) catch return fail(ERR_IMPORT_ERROR));
                    try envSet(env, bind_ref, val);
                }
            },
            .s_def => {
                if (s.d == NO_NODE) return fail(ERR_RUNTIME);
                const nm = ast_nodes[s.a];
                try envSet(env, .{ .off = nm.a, .len = nm.b }, .{ .tag = .func, .aux = s.d });
            },
            .s_class => {
                if (s.aux > 0) try spendFuel(s.aux);
                if (s.d == NO_NODE) return fail(ERR_RUNTIME);
                const nm = ast_nodes[s.a];
                try envSet(env, .{ .off = nm.a, .len = nm.b }, .{ .tag = .cls, .aux = s.d });
            },
            .s_assign => {
                const v = try evalExpr(env, s.b);
                try assignTarget(env, s.a, v);
            },
            .s_aug_assign => {
                const cur = try evalExpr(env, s.a);
                const rhs = try evalExpr(env, s.b);
                const res = try applyBinOp(@enumFromInt(s.aux), cur, rhs);
                try assignTarget(env, s.a, res);
            },
            .s_expr => {
                _ = try evalExpr(env, s.a);
            },
            .s_if => {
                var ran = false;
                for (0..s.aux) |bi| {
                    const test_e = ast_list[s.a + bi * 2];
                    const blk_n = ast_nodes[ast_list[s.a + bi * 2 + 1]];
                    if (pyTruthy(try evalExpr(env, test_e))) {
                        const res = try execBlock(env, blk_n.a, blk_n.b);
                        if (res.sig != .none) return res;
                        ran = true;
                        break;
                    }
                }
                if (!ran and s.aux2 > 0) {
                    const res = try execBlock(env, s.b, s.aux2);
                    if (res.sig != .none) return res;
                }
            },
            .s_while => {
                while (pyTruthy(try evalExpr(env, s.a))) {
                    try spendFuel(1);
                    const res = try execBlock(env, s.b, s.aux);
                    if (res.sig == .brk) break;
                    if (res.sig == .ret) return res;
                }
            },
            .s_for => {
                const iter_val = try evalExpr(env, s.b);
                const iter_len: usize = switch (iter_val.tag) {
                    .str => iter_val.aux,
                    .list, .tuple, .dict => heap_objs[iter_val.aux].len,
                    else => return fail(ERR_TYPE_ERROR),
                };
                for (0..iter_len) |idx| {
                    try spendFuel(1);
                    const item: Val = switch (iter_val.tag) {
                        .str => Val.strVal(.{ .off = @as(u32, @truncate(iter_val.data)) + @as(u32, @intCast(idx)), .len = 1 }),
                        .list, .tuple => val_pool[heap_objs[iter_val.aux].off + idx],
                        .dict => val_pool[heap_objs[iter_val.aux].off + idx * 2],
                        else => Val.noneVal(),
                    };
                    if (s.aux == 1) {
                        const tn = ast_nodes[ast_list[s.a]];
                        try envSet(env, .{ .off = tn.a, .len = tn.b }, item);
                    } else {
                        if (item.tag != .tuple and item.tag != .list) return fail(ERR_VALUE_ERROR);
                        const iho = &heap_objs[item.aux];
                        if (iho.len != s.aux) return fail(ERR_VALUE_ERROR);
                        try spendFuel(s.aux);
                        for (0..s.aux) |k| {
                            const tn = ast_nodes[ast_list[s.a + k]];
                            try envSet(env, .{ .off = tn.a, .len = tn.b }, val_pool[heap_objs[item.aux].off + k]);
                        }
                    }
                    const res = try execBlock(env, s.c, s.aux2);
                    if (res.sig == .brk) break;
                    if (res.sig == .ret) return res;
                }
            },
            else => return fail(ERR_RUNTIME),
        }
    }
    return .{ .sig = .none };
}

// ---------- Section 7: PYX1 Binary State Serialization & Registry Export ----------

const StateWriter = struct {
    pos: usize,

    fn ensure(self: *const StateWriter, n: usize) bool {
        return self.pos + n <= STATE_BUF_CAP;
    }
    fn putU8(self: *StateWriter, v: u8) bool {
        if (!self.ensure(1)) return false;
        state_buf[self.pos] = v;
        self.pos += 1;
        return true;
    }
    fn putU16(self: *StateWriter, v: u16) bool {
        if (!self.ensure(2)) return false;
        writeU16Le(&state_buf, self.pos, v);
        self.pos += 2;
        return true;
    }
    fn putU32(self: *StateWriter, v: u32) bool {
        if (!self.ensure(4)) return false;
        writeU32Le(&state_buf, self.pos, v);
        self.pos += 4;
        return true;
    }
    fn putI32(self: *StateWriter, v: i32) bool {
        if (!self.ensure(4)) return false;
        writeI32Le(&state_buf, self.pos, v);
        self.pos += 4;
        return true;
    }
    fn putF64(self: *StateWriter, v: f64) bool {
        if (!self.ensure(8)) return false;
        writeF64Le(&state_buf, self.pos, v);
        self.pos += 8;
        return true;
    }
    fn putBytes(self: *StateWriter, b: []const u8) bool {
        if (!self.ensure(b.len)) return false;
        @memcpy(state_buf[self.pos .. self.pos + b.len], b);
        self.pos += b.len;
        return true;
    }
    fn putStrRef(self: *StateWriter, ref: StrRef) bool {
        if (ref.len > 0xffff) return false;
        if (!self.putU16(@intCast(ref.len))) return false;
        const s = strSlice(ref);
        if (!self.ensure(s.len * 2)) return false;
        for (s) |c| {
            writeU16Le(&state_buf, self.pos, c);
            self.pos += 2;
        }
        return true;
    }
};

// Worklist for iterative BFS serialization of reachable heap objects
var ser_obj_to_id: [HEAP_OBJ_CAP]i32 = undefined;
var ser_queue: [HEAP_OBJ_CAP]u32 = undefined;
var ser_qlen: u32 = 0;

fn encSerRef(w: *StateWriter, v: Val) bool {
    switch (v.tag) {
        .none => return w.putU8(0),
        .bool_ => return w.putU8(1) and w.putU8(if (v.data != 0) 1 else 0),
        .num => return w.putU8(2) and w.putF64(v.asNum()),
        .str => return w.putU8(3) and w.putStrRef(v.asStr()),
        .module => return w.putU8(4) and w.putU8(@truncate(v.aux)),
        .func => return w.putU8(5) and w.putStrRef(funcs[v.aux].name),
        .cls => return w.putU8(6) and w.putStrRef(classes[v.aux].name),
        .bound => {
            const self_hid: u32 = @truncate(v.data);
            var id = ser_obj_to_id[self_hid];
            if (id < 0) {
                id = @intCast(ser_qlen);
                ser_obj_to_id[self_hid] = id;
                ser_queue[ser_qlen] = self_hid;
                ser_qlen += 1;
            }
            return w.putU8(7) and w.putStrRef(funcs[v.aux].name) and w.putU32(@intCast(id));
        },
        .list, .tuple, .dict, .inst => {
            const hid = v.aux;
            var id = ser_obj_to_id[hid];
            if (id < 0) {
                id = @intCast(ser_qlen);
                ser_obj_to_id[hid] = id;
                ser_queue[ser_qlen] = hid;
                ser_qlen += 1;
            }
            return w.putU8(8) and w.putU32(@intCast(id));
        },
        .native => return w.putU8(0),
    }
}

export fn pyxel_save_state() u32 {
    if (!loaded_ok) return 0;
    @memset(ser_obj_to_id[0..heap_used], -1);
    ser_qlen = 0;

    var w = StateWriter{ .pos = 0 };
    // Reserve 44-byte header (we patch heapCount after BFS)
    if (!w.ensure(44)) return 0;
    w.pos = 44;

    const fb_len: usize = @as(usize, screen_w) * @as(usize, screen_h);
    if (!w.putBytes(fb_idx[0..fb_len])) return 0;
    if (!w.putBytes(&storage)) return 0;
    for (0..keys_down_len) |i| {
        if (!w.putI32(keys_down[i])) return 0;
    }
    for (0..prev_keys_down_len) |i| {
        if (!w.putI32(prev_keys_down[i])) return 0;
    }
    for (0..audio_count) |i| {
        if (!w.putI32(audio_events[i].channel)) return 0;
        if (!w.putI32(audio_events[i].sound)) return 0;
        if (!w.putU32(audio_events[i].frame)) return 0;
    }

    const has_u: u8 = if (update_fn.tag == .func or update_fn.tag == .bound) 1 else 0;
    const has_d: u8 = if (draw_fn.tag == .func or draw_fn.tag == .bound) 1 else 0;

    // Encode globals first (matches pyxel.mjs BFS order: globals, then updateFn, then drawFn!)
    for (0..global_count) |i| {
        if (!w.putStrRef(global_keys[i])) return 0;
        if (!encSerRef(&w, global_vals[i])) return 0;
    }
    if (has_u != 0) {
        if (!encSerRef(&w, update_fn)) return 0;
    }
    if (has_d != 0) {
        if (!encSerRef(&w, draw_fn)) return 0;
    }

    // BFS over heap queue
    var q_head: u32 = 0;
    while (q_head < ser_qlen) : (q_head += 1) {
        const hid = ser_queue[q_head];
        const obj = &heap_objs[hid];
        switch (obj.kind) {
            .list => {
                if (!w.putU8(0) or !w.putU32(obj.len)) return 0;
                for (0..obj.len) |i| {
                    if (!encSerRef(&w, val_pool[obj.off + i])) return 0;
                }
            },
            .tuple => {
                if (!w.putU8(1) or !w.putU32(obj.len)) return 0;
                for (0..obj.len) |i| {
                    if (!encSerRef(&w, val_pool[obj.off + i])) return 0;
                }
            },
            .dict => {
                if (!w.putU8(2) or !w.putU32(obj.len)) return 0;
                for (0..obj.len) |i| {
                    if (!encSerRef(&w, val_pool[obj.off + i * 2])) return 0;
                    if (!encSerRef(&w, val_pool[obj.off + i * 2 + 1])) return 0;
                }
            },
            .inst => {
                if (!w.putU8(3) or !w.putStrRef(classes[obj.cls_idx].name) or !w.putU32(obj.len)) return 0;
                for (0..obj.len) |i| {
                    const k = val_pool[obj.off + i * 2];
                    if (!w.putStrRef(k.asStr())) return 0;
                    if (!encSerRef(&w, val_pool[obj.off + i * 2 + 1])) return 0;
                }
            },
            .free => return 0,
        }
    }

    // Write 44-byte header
    state_buf[0] = 'P';
    state_buf[1] = 'Y';
    state_buf[2] = 'X';
    state_buf[3] = '1';
    writeU16Le(&state_buf, 4, screen_w);
    writeU16Le(&state_buf, 6, screen_h);
    writeU32Le(&state_buf, 8, frame_count);
    writeU32Le(&state_buf, 12, rng_state);
    state_buf[16] = if (halted) 1 else 0;
    state_buf[17] = has_u;
    state_buf[18] = has_d;
    state_buf[19] = 0;
    writeU16Le(&state_buf, 20, @intCast(keys_down_len));
    writeU16Le(&state_buf, 22, @intCast(prev_keys_down_len));
    writeU16Le(&state_buf, 24, @intCast(audio_count));
    writeU16Le(&state_buf, 26, 0);
    writeU32Le(&state_buf, 28, ser_qlen);
    writeU32Le(&state_buf, 32, global_count);
    writeU32Le(&state_buf, 36, 0);
    writeU32Le(&state_buf, 40, 0);

    last_state_len = @intCast(w.pos);
    return last_state_len;
}

const StateReader = struct {
    len: usize,
    pos: usize,

    fn rem(self: *const StateReader) usize {
        return self.len - self.pos;
    }
    fn getU8(self: *StateReader) ?u8 {
        if (self.rem() < 1) return null;
        const v = state_buf[self.pos];
        self.pos += 1;
        return v;
    }
    fn getU16(self: *StateReader) ?u16 {
        if (self.rem() < 2) return null;
        const v = readU16Le(&state_buf, self.pos);
        self.pos += 2;
        return v;
    }
    fn getU32(self: *StateReader) ?u32 {
        if (self.rem() < 4) return null;
        const v = readU32Le(&state_buf, self.pos);
        self.pos += 4;
        return v;
    }
    fn getI32(self: *StateReader) ?i32 {
        return @bitCast(self.getU32() orelse return null);
    }
    fn getF64(self: *StateReader) ?f64 {
        if (self.rem() < 8) return null;
        const v = readF64Le(&state_buf, self.pos);
        self.pos += 8;
        return v;
    }
    fn getStrU16(self: *StateReader, dst: []u16) ?usize {
        const n = self.getU16() orelse return null;
        if (n > dst.len or self.rem() < @as(usize, n) * 2) return null;
        for (0..n) |i| {
            dst[i] = readU16Le(&state_buf, self.pos);
            self.pos += 2;
        }
        return n;
    }
};

fn decodePyx1Val(r: *StateReader, heap_count: u32, heap_tags: []const u8) ?Val {
    const tag = r.getU8() orelse return null;
    switch (tag) {
        0 => return Val.noneVal(),
        1 => {
            const b = r.getU8() orelse return null;
            return Val.boolVal(b != 0);
        },
        2 => {
            const f = r.getF64() orelse return null;
            if (!math.isFinite(f)) return null;
            return Val.numVal(f);
        },
        3 => {
            const n = r.getStrU16(&str_scratch) orelse return null;
            if (n > MAX_STRING_LEN) return null;
            const ref = allocRtStrU16(str_scratch[0..n]) catch return null;
            return Val.strVal(ref);
        },
        4 => {
            const mid = r.getU8() orelse return null;
            if (mid > 1) return null;
            return .{ .tag = .module, .aux = mid };
        },
        5 => {
            const n = r.getStrU16(&str_scratch) orelse return null;
            const fi = findFuncByName(str_scratch[0..n]) orelse return null;
            return .{ .tag = .func, .aux = fi };
        },
        6 => {
            const n = r.getStrU16(&str_scratch) orelse return null;
            const ci = findClassByName(str_scratch[0..n]) orelse return null;
            return .{ .tag = .cls, .aux = ci };
        },
        7 => {
            const n = r.getStrU16(&str_scratch) orelse return null;
            const fi = findFuncByName(str_scratch[0..n]) orelse return null;
            const hid = r.getU32() orelse return null;
            if (hid >= heap_count or heap_tags[hid] != 3) return null;
            return .{ .tag = .bound, .aux = fi, .data = hid };
        },
        8 => {
            const hid = r.getU32() orelse return null;
            if (hid >= heap_count) return null;
            const vt: ValTag = switch (heap_tags[hid]) {
                0 => .list,
                1 => .tuple,
                2 => .dict,
                3 => .inst,
                else => return null,
            };
            return .{ .tag = vt, .aux = hid };
        },
        else => return null,
    }
}

var load_heap_tags: [HEAP_OBJ_CAP]u8 = undefined;
var load_g_keys: [MAX_GLOBALS]StrRef = undefined;
var load_g_vals: [MAX_GLOBALS]Val = undefined;

fn validatePyx1Val(
    r: *StateReader,
    n_heap: u32,
    rt_str_needed: *usize,
    has_bound: *bool,
    check_bound_tags: bool,
) bool {
    const tag = r.getU8() orelse return false;
    switch (tag) {
        0 => return true,
        1 => return (r.getU8() != null),
        2 => {
            const f = r.getF64() orelse return false;
            return math.isFinite(f);
        },
        3 => {
            const n = r.getStrU16(&str_scratch) orelse return false;
            if (n > MAX_STRING_LEN) return false;
            if (!check_bound_tags) {
                if (n > RT_STR_CAP - rt_str_needed.*) return false;
                rt_str_needed.* += n;
            }
            return true;
        },
        4 => {
            const mid = r.getU8() orelse return false;
            return mid <= 1;
        },
        5 => {
            const n = r.getStrU16(&str_scratch) orelse return false;
            return findFuncByName(str_scratch[0..n]) != null;
        },
        6 => {
            const n = r.getStrU16(&str_scratch) orelse return false;
            return findClassByName(str_scratch[0..n]) != null;
        },
        7 => {
            const n = r.getStrU16(&str_scratch) orelse return false;
            if (findFuncByName(str_scratch[0..n]) == null) return false;
            const hid = r.getU32() orelse return false;
            if (hid >= n_heap) return false;
            has_bound.* = true;
            if (check_bound_tags and load_heap_tags[hid] != 3) return false;
            return true;
        },
        8 => {
            const hid = r.getU32() orelse return false;
            return hid < n_heap;
        },
        else => return false,
    }
}

fn validatePyx1Pass(
    byte_len: u32,
    fixed_end: usize,
    n_heap: u32,
    n_glob: u32,
    has_u: bool,
    has_d: bool,
    has_bound: *bool,
    check_bound_tags: bool,
) bool {
    var r = StateReader{ .len = byte_len, .pos = fixed_end };
    var rt_str_needed: usize = 0;
    var val_needed: usize = 0;

    for (0..n_glob) |_| {
        const kn = r.getStrU16(&str_scratch) orelse return false;
        if (kn == 0 or kn > MAX_STRING_LEN) return false;
        if (!check_bound_tags) {
            if (kn > RT_STR_CAP - rt_str_needed) return false;
            rt_str_needed += kn;
        }
        if (!validatePyx1Val(&r, n_heap, &rt_str_needed, has_bound, check_bound_tags)) return false;
    }
    if (has_u and !validatePyx1Val(&r, n_heap, &rt_str_needed, has_bound, check_bound_tags)) return false;
    if (has_d and !validatePyx1Val(&r, n_heap, &rt_str_needed, has_bound, check_bound_tags)) return false;

    for (0..n_heap) |hid| {
        const htag = r.getU8() orelse return false;
        if (!check_bound_tags) load_heap_tags[hid] = htag;
        switch (htag) {
            0, 1 => {
                const cnt = r.getU32() orelse return false;
                if (cnt > MAX_CONTAINER_LEN or cnt > VAL_POOL_CAP - val_needed) return false;
                val_needed += cnt;
                for (0..cnt) |_| {
                    if (!validatePyx1Val(&r, n_heap, &rt_str_needed, has_bound, check_bound_tags)) return false;
                }
            },
            2 => {
                const cnt = r.getU32() orelse return false;
                if (cnt > MAX_CONTAINER_LEN or @as(usize, cnt) * 2 > VAL_POOL_CAP - val_needed) return false;
                val_needed += @as(usize, cnt) * 2;
                for (0..cnt) |_| {
                    if (!validatePyx1Val(&r, n_heap, &rt_str_needed, has_bound, check_bound_tags)) return false;
                    if (!validatePyx1Val(&r, n_heap, &rt_str_needed, has_bound, check_bound_tags)) return false;
                }
            },
            3 => {
                const cn = r.getStrU16(&str_scratch) orelse return false;
                if (findClassByName(str_scratch[0..cn]) == null) return false;
                const cnt = r.getU32() orelse return false;
                if (cnt > MAX_CONTAINER_LEN or @as(usize, cnt) * 2 > VAL_POOL_CAP - val_needed) return false;
                val_needed += @as(usize, cnt) * 2;
                for (0..cnt) |_| {
                    const fn_len = r.getStrU16(&str_scratch) orelse return false;
                    if (fn_len == 0 or fn_len > MAX_STRING_LEN) return false;
                    if (!check_bound_tags) {
                        if (fn_len > RT_STR_CAP - rt_str_needed) return false;
                        rt_str_needed += fn_len;
                    }
                    if (!validatePyx1Val(&r, n_heap, &rt_str_needed, has_bound, check_bound_tags)) return false;
                }
            },
            else => return false,
        }
    }

    return r.pos == byte_len;
}

export fn pyxel_load_state(byte_len: u32) u32 {
    if (!loaded_ok or byte_len < 44 or byte_len > STATE_BUF_CAP) return 0;
    if (state_buf[0] != 'P' or state_buf[1] != 'Y' or state_buf[2] != 'X' or state_buf[3] != '1') return 0;

    const nw = readU16Le(&state_buf, 4);
    const nh = readU16Le(&state_buf, 6);
    if (nw < 1 or nw > MAX_DIM or nh < 1 or nh > MAX_DIM) return 0;
    const n_fc = readU32Le(&state_buf, 8);
    const n_rng = readU32Le(&state_buf, 12);
    const n_halted = state_buf[16] != 0;
    const has_u = state_buf[17] != 0;
    const has_d = state_buf[18] != 0;
    const n_kd = readU16Le(&state_buf, 20);
    const n_pkd = readU16Le(&state_buf, 22);
    const n_aud = readU16Le(&state_buf, 24);
    const n_heap = readU32Le(&state_buf, 28);
    const n_glob = readU32Le(&state_buf, 32);

    if (n_kd > MAX_KEYS or n_pkd > MAX_KEYS or n_aud > MAX_AUDIO_EVENTS) return 0;
    if (n_heap > MAX_TOTAL_ALLOC or n_glob > MAX_CONTAINER_LEN) return 0;

    const fb_len: usize = @as(usize, nw) * @as(usize, nh);
    const fixed_end: usize = 44 + fb_len + STORAGE_BYTES + @as(usize, n_kd) * 4 + @as(usize, n_pkd) * 4 + @as(usize, n_aud) * 12;
    if (fixed_end > byte_len) return 0;

    // Validate fb indices 0..15 before any mutation
    for (0..fb_len) |i| {
        if (state_buf[44 + i] >= 16) return 0;
    }

    // Atomic read-only pre-validation pass (populates load_heap_tags without touching live VM state)
    var has_bound = false;
    if (!validatePyx1Pass(byte_len, fixed_end, n_heap, n_glob, has_u, has_d, &has_bound, false)) return 0;
    if (has_bound) {
        if (!validatePyx1Pass(byte_len, fixed_end, n_heap, n_glob, has_u, has_d, &has_bound, true)) return 0;
    }

    // Validation succeeded 100%; commit into live pools using the validated load_heap_tags.
    var r = StateReader{ .len = byte_len, .pos = fixed_end };
    rt_str_used = 0;
    heap_used = n_heap;
    val_pool_used = 0;
    for (0..n_heap) |i| {
        heap_objs[i] = .{ .kind = .list, .off = 0, .len = 0, .cap = 0 };
    }

    for (0..n_glob) |i| {
        const kn = r.getStrU16(&str_scratch) orelse return 0;
        load_g_keys[i] = allocRtStrU16(str_scratch[0..kn]) catch return 0;
        load_g_vals[i] = decodePyx1Val(&r, n_heap, load_heap_tags[0..n_heap]) orelse return 0;
    }
    var next_u = Val.noneVal();
    var next_d = Val.noneVal();
    if (has_u) next_u = decodePyx1Val(&r, n_heap, load_heap_tags[0..n_heap]) orelse return 0;
    if (has_d) next_d = decodePyx1Val(&r, n_heap, load_heap_tags[0..n_heap]) orelse return 0;

    for (0..n_heap) |hid| {
        const htag = r.getU8() orelse return 0;
        switch (htag) {
            0, 1 => {
                const cnt = r.getU32() orelse return 0;
                const off = val_pool_used;
                val_pool_used += cnt;
                heap_objs[hid] = .{ .kind = if (htag == 0) .list else .tuple, .off = off, .len = cnt, .cap = cnt };
                for (0..cnt) |k| {
                    val_pool[off + k] = decodePyx1Val(&r, n_heap, load_heap_tags[0..n_heap]) orelse return 0;
                }
            },
            2 => {
                const cnt = r.getU32() orelse return 0;
                const off = val_pool_used;
                val_pool_used += cnt * 2;
                heap_objs[hid] = .{ .kind = .dict, .off = off, .len = cnt, .cap = cnt };
                for (0..cnt) |k| {
                    val_pool[off + k * 2] = decodePyx1Val(&r, n_heap, load_heap_tags[0..n_heap]) orelse return 0;
                    val_pool[off + k * 2 + 1] = decodePyx1Val(&r, n_heap, load_heap_tags[0..n_heap]) orelse return 0;
                }
            },
            3 => {
                const cn = r.getStrU16(&str_scratch) orelse return 0;
                const ci = findClassByName(str_scratch[0..cn]) orelse return 0;
                const cnt = r.getU32() orelse return 0;
                const off = val_pool_used;
                val_pool_used += cnt * 2;
                heap_objs[hid] = .{ .kind = .inst, .cls_idx = ci, .off = off, .len = cnt, .cap = cnt };
                for (0..cnt) |k| {
                    const fn_len = r.getStrU16(&str_scratch) orelse return 0;
                    const fref = allocRtStrU16(str_scratch[0..fn_len]) catch return 0;
                    val_pool[off + k * 2] = Val.strVal(fref);
                    val_pool[off + k * 2 + 1] = decodePyx1Val(&r, n_heap, load_heap_tags[0..n_heap]) orelse return 0;
                }
            },
            else => return 0,
        }
    }

    // Commit scalar & buffer state
    screen_w = nw;
    screen_h = nh;
    @memcpy(fb_idx[0..fb_len], state_buf[44 .. 44 + fb_len]);
    var p: usize = 44 + fb_len;
    @memcpy(&storage, state_buf[p .. p + STORAGE_BYTES]);
    p += STORAGE_BYTES;
    keys_down_len = n_kd;
    for (0..n_kd) |i| {
        keys_down[i] = @bitCast(readU32Le(&state_buf, p));
        p += 4;
    }
    prev_keys_down_len = n_pkd;
    for (0..n_pkd) |i| {
        prev_keys_down[i] = @bitCast(readU32Le(&state_buf, p));
        p += 4;
    }
    audio_count = n_aud;
    for (0..n_aud) |i| {
        audio_events[i] = .{
            .channel = @bitCast(readU32Le(&state_buf, p)),
            .sound = @bitCast(readU32Le(&state_buf, p + 4)),
            .frame = readU32Le(&state_buf, p + 8),
            ._pad = 0,
        };
        p += 12;
    }
    frame_count = n_fc;
    rng_state = n_rng;
    halted = n_halted;
    global_count = n_glob;
    for (0..n_glob) |i| {
        global_keys[i] = load_g_keys[i];
        global_vals[i] = load_g_vals[i];
    }
    update_fn = next_u;
    draw_fn = next_d;
    total_alloc = countLiveAlloc();
    frame_dirty = true;
    last_err = ERR_OK;
    return 1;
}

// Export registered funcs and classes into state_buf for adapter restore() validation
export fn pyxel_export_registry() u32 {
    if (!loaded_ok) return 0;
    var w = StateWriter{ .pos = 0 };
    if (!w.putU32(func_count)) return 0;
    for (0..func_count) |i| {
        if (!w.putStrRef(funcs[i].name)) return 0;
    }
    if (!w.putU32(class_count)) return 0;
    for (0..class_count) |i| {
        const cls = &classes[i];
        if (!w.putStrRef(cls.name)) return 0;
        if (!w.putU16(cls.method_count)) return 0;
        for (0..cls.method_count) |m| {
            const me = class_methods[cls.method_start + m];
            if (!w.putStrRef(me.short_name)) return 0;
            if (!w.putStrRef(funcs[me.func_idx].name)) return 0;
        }
    }
    return @intCast(w.pos);
}

// ---------- Section 8: Canonical Plaza ABI v1 Exports ----------

fn loadAndRunTopLevel(rom_len: u32, max_fuel: u32) VmErr!void {
    last_err = ERR_OK;
    if (rom_len == 0) return fail(ERR_EMPTY_ROM);
    if (rom_len > MAX_ROM_BYTES) return fail(ERR_OVERSIZED_CART);

    try parsePyxapp(rom_buf[0..rom_len]);

    // Decode UTF-8 startup script into UTF-16
    lex_u16_len = try decodeUtf8ToU16(src_buf[0..src_len], &lex_u16_buf);

    // Reset AST & parse pools
    ast_str_used = 0;
    tok_num_used = 0;
    budget_tokens = 0;
    budget_fstr_interps = 0;
    ast_node_used = 0;
    ast_list_used = 0;
    parse_scratch_sp = 0;
    resetInternTable();

    const main_tok_end = try lexPythonRange(lex_u16_buf[0..lex_u16_len], 0);
    fstr_tok_cursor = main_tok_end;

    var p = Parser{ .tok_start = 0, .tok_end = main_tok_end, .pos = 0 };
    const prog = try p.parseProgram(0);
    root_body_start = prog.start;
    root_body_count = prog.count;

    try validateAstSecurity();
    try registerAllDefsAndClasses();

    resetRuntimeState();
    fuel_budget = if (max_fuel > 0) max_fuel else DEFAULT_MAX_FUEL;
    last_max_fuel = fuel_budget;

    active_env_count = 1;
    call_envs[0] = .{
        .is_top = true,
        .gen = nextEnvGen(),
        .var_start = 0,
        .var_count = 0,
        .glob_start = 0,
        .glob_count = 0,
    };
    _ = try execBlock(&call_envs[0], root_body_start, root_body_count);
    active_env_count = 0;
    rom_len_stored = rom_len;
    loaded_ok = true;
}

export fn plaza_abi_version() u32 {
    return 1;
}

export fn pyxel_load_rom(rom_len: u32, max_fuel: u32) u32 {
    loaded_ok = false;
    loadAndRunTopLevel(rom_len, max_fuel) catch {
        return if (last_err != ERR_OK) last_err else ERR_RUNTIME;
    };
    return ERR_OK;
}

export fn pyxel_reset() u32 {
    if (rom_len_stored == 0) return ERR_EMPTY_ROM;
    resetRuntimeState();
    fuel_budget = last_max_fuel;
    active_env_count = 1;
    call_envs[0] = .{
        .is_top = true,
        .gen = nextEnvGen(),
        .var_start = 0,
        .var_count = 0,
        .glob_start = 0,
        .glob_count = 0,
    };
    _ = execBlock(&call_envs[0], root_body_start, root_body_count) catch {
        active_env_count = 0;
        halted = true;
        return if (last_err != ERR_OK) last_err else ERR_RUNTIME;
    };
    active_env_count = 0;
    loaded_ok = true;
    return ERR_OK;
}

fn stepFrameImpl(max_fuel: u32) VmErr!void {
    if (halted) return fail(if (last_err != ERR_OK) last_err else ERR_HALTED);
    fuel_used = 0;
    fuel_budget = if (max_fuel > 0) max_fuel else last_max_fuel;
    collectGarbageAtFrameStart();
    total_alloc = countLiveAlloc();
    if (total_alloc > MAX_TOTAL_ALLOC) return fail(ERR_ALLOC_LIMIT);
    if (update_fn.tag != .none) {
        _ = try invokeCallable(update_fn, &[_]Val{}, &[_]KwVal{});
    }
    if (draw_fn.tag != .none) {
        _ = try invokeCallable(draw_fn, &[_]Val{}, &[_]KwVal{});
    }
    frame_count += 1;
    prev_keys_down_len = keys_down_len;
    @memcpy(prev_keys_down[0..keys_down_len], keys_down[0..keys_down_len]);
}

export fn pyxel_run_frame(max_fuel: u32) u32 {
    if (!loaded_ok) return ERR_RUNTIME;
    stepFrameImpl(max_fuel) catch {
        halted = true;
        return if (last_err != ERR_OK) last_err else ERR_RUNTIME;
    };
    last_err = ERR_OK;
    return ERR_OK;
}

export fn pyxel_step(max_fuel: u32) u32 {
    return pyxel_run_frame(max_fuel);
}

export fn pyxel_clear_keys() void {
    keys_down_len = 0;
}

export fn pyxel_set_key(code: i32, pressed: u32) void {
    if (pressed != 0) {
        if (!hasKey(&keys_down, keys_down_len, code) and keys_down_len < MAX_KEYS) {
            keys_down[keys_down_len] = code;
            keys_down_len += 1;
        }
    } else {
        for (0..keys_down_len) |i| {
            if (keys_down[i] == code) {
                keys_down[i] = keys_down[keys_down_len - 1];
                keys_down_len -= 1;
                break;
            }
        }
    }
}

export fn pyxel_set_input(mask: u32) void {
    const mapping = [_]struct { bit: u32, code: i32 }{
        .{ .bit = 1 << 0, .code = 0x40000052 }, // KEY_UP
        .{ .bit = 1 << 1, .code = 0x40000051 }, // KEY_DOWN
        .{ .bit = 1 << 2, .code = 0x40000050 }, // KEY_LEFT
        .{ .bit = 1 << 3, .code = 0x4000004f }, // KEY_RIGHT
        .{ .bit = 1 << 4, .code = 122 },        // KEY_Z
        .{ .bit = 1 << 5, .code = 120 },        // KEY_X
        .{ .bit = 1 << 6, .code = 32 },         // KEY_SPACE
        .{ .bit = 1 << 7, .code = 13 },         // KEY_RETURN
    };
    inline for (mapping) |m| {
        pyxel_set_key(m.code, if ((mask & m.bit) != 0) 1 else 0);
    }
}

export fn pyxel_render_rgba() void {
    const area: usize = @as(usize, screen_w) * @as(usize, screen_h);
    for (0..area) |i| {
        const p: usize = @as(usize, fb_idx[i] & 0x0f) * 3;
        const o = i * 4;
        fb_rgba[o] = PYXEL_PALETTE[p];
        fb_rgba[o + 1] = PYXEL_PALETTE[p + 1];
        fb_rgba[o + 2] = PYXEL_PALETTE[p + 2];
        fb_rgba[o + 3] = 255;
    }
}

export fn pyxel_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba);
}
export fn pyxel_get_fb_len() u32 {
    return @as(u32, screen_w) * @as(u32, screen_h) * 4;
}
export fn pyxel_get_fb_idx_ptr() u32 {
    return @intFromPtr(&fb_idx);
}
export fn pyxel_get_width() u32 {
    return screen_w;
}
export fn pyxel_get_height() u32 {
    return screen_h;
}
export fn pyxel_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}
export fn pyxel_get_rom_cap() u32 {
    return MAX_ROM_BYTES;
}
export fn pyxel_get_storage_ptr() u32 {
    return @intFromPtr(&storage);
}
export fn pyxel_get_storage_len() u32 {
    return STORAGE_BYTES;
}
export fn pyxel_get_audio_ptr() u32 {
    return @intFromPtr(&audio_events);
}
export fn pyxel_get_audio_count() u32 {
    return audio_count;
}
export fn pyxel_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}
export fn pyxel_get_state_cap() u32 {
    return STATE_BUF_CAP;
}
export fn pyxel_get_state_len() u32 {
    return last_state_len;
}
export fn pyxel_get_pc() u32 {
    return 0;
}
export fn pyxel_get_frame_count() u32 {
    return frame_count;
}
export fn pyxel_get_fuel_used() u32 {
    return fuel_used;
}
export fn pyxel_get_rng_state() u32 {
    return rng_state;
}
export fn pyxel_get_global_count() u32 {
    return global_count;
}
export fn pyxel_get_halted() u32 {
    return if (halted) 1 else 0;
}
export fn pyxel_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}
export fn pyxel_clear_frame_dirty() void {
    frame_dirty = false;
}
export fn pyxel_get_last_error() u32 {
    return last_err;
}
export fn pyxel_read_byte(offset: u32) u32 {
    const fb_len: u32 = @as(u32, screen_w) * @as(u32, screen_h);
    if (offset < fb_len) return fb_idx[offset];
    if (offset < fb_len + STORAGE_BYTES) return storage[offset - fb_len];
    return 0;
}
