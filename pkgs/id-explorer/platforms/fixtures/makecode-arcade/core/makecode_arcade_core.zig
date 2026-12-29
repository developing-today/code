// Clean-room Arcade Block Simulator (id.arcade-bundle/v1) core
// Compiled with Zig 0.16.0 to import-free wasm32-freestanding WebAssembly.
// Zero third-party code, zero host imports, zero heap allocator.
// SPDX-License-Identifier: MIT

const std = @import("std");

const WIDTH: u32 = 160;
const HEIGHT: u32 = 120;
const PIXELS: u32 = WIDTH * HEIGHT; // 19,200
const FB_LEN: u32 = PIXELS * 4; // 76,800

const MAX_ROM_BYTES: u32 = 524_288; // 512 KiB
const MAX_JSON_DEPTH: u32 = 32;
const MAX_SPRITES: u32 = 64;
const MAX_SPRITE_DIM: u32 = 64;
const MAX_EXPR_DEPTH: u32 = 24;
const MAX_CALL_DEPTH: u32 = 32;
const MAX_VARS: u32 = 256;
const MAX_FUNCS: u32 = 64;
const MAX_AUDIO_EVENTS: u32 = 256;
const DEFAULT_FUEL_PER_FRAME: u32 = 50_000;

const STR_POOL_CAP: u32 = 131_072; // 128 KiB
const EXPR_POOL_CAP: u32 = 8_192;
const CMD_POOL_CAP: u32 = 8_192;
const STATE_BUF_CAP: u32 = 147_456; // 144 KiB
const STATE_MAGIC: u32 = 0x4D4B4331; // "MKC1"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_LEN: u32 = 64;

const NONE: u16 = 0xFFFF;

// Runtime error codes (returned negated from run_frame / load_rom / load_state)
const ERR_NONE: u32 = 0;
const ERR_FUEL_EXHAUSTED: u32 = 1;
const ERR_EXPR_DEPTH: u32 = 2;
const ERR_CALL_DEPTH: u32 = 3;
const ERR_VAR_LIMIT: u32 = 4;
const ERR_SPRITE_LIMIT: u32 = 5;
const ERR_FORBIDDEN_KEY: u32 = 6;
const ERR_UNKNOWN_CMD: u32 = 7;
const ERR_INVALID_ROM: u32 = 8;
const ERR_POOL_EXHAUSTED: u32 = 9;
const ERR_INVALID_STATE: u32 = 10;

// Button bitmasks
const BTN_UP: u32 = 1 << 0;
const BTN_DOWN: u32 = 1 << 1;
const BTN_LEFT: u32 = 1 << 2;
const BTN_RIGHT: u32 = 1 << 3;
const BTN_A: u32 = 1 << 4;
const BTN_B: u32 = 1 << 5;

// Classic 16-color indexed palette packed as little-endian RGBA8888 (0xAABBGGRR)
const PALETTE_RGBA = [16]u32{
    0xFF000000, // 0 transparent/black: [0x00, 0x00, 0x00]
    0xFFFFFFFF, // 1 white:             [0xff, 0xff, 0xff]
    0xFF2121FF, // 2 red:               [0xff, 0x21, 0x21]
    0xFFC493FF, // 3 pink:              [0xff, 0x93, 0xc4]
    0xFF3581FF, // 4 orange:            [0xff, 0x81, 0x35]
    0xFF09F6FF, // 5 yellow:            [0xff, 0xf6, 0x09]
    0xFFA39C24, // 6 teal:              [0x24, 0x9c, 0xa3]
    0xFF52DC78, // 7 green:             [0x78, 0xdc, 0x52]
    0xFFAD3F00, // 8 blue:              [0x00, 0x3f, 0xad]
    0xFFFFF287, // 9 light blue:        [0x87, 0xf2, 0xff]
    0xFFC42E8E, // 10 purple:           [0x8e, 0x2e, 0xc4]
    0xFF9F83A4, // 11 slate:            [0xa4, 0x83, 0x9f]
    0xFF6C405C, // 12 dark purple:      [0x5c, 0x40, 0x6c]
    0xFFC4CDE5, // 13 tan:              [0xe5, 0xcd, 0xc4]
    0xFF3D4691, // 14 brown:            [0x91, 0x46, 0x3d]
    0xFF261B19, // 15 charcoal:         [0x19, 0x1b, 0x26]
};

// Clean-room 4x5 uppercase/digit bitmap font
fn getFontGlyph(ch: u8) [5]u8 {
    return switch (ch) {
        '!' => .{ 4, 4, 4, 0, 4 },
        ':' => .{ 0, 4, 0, 4, 0 },
        '-' => .{ 0, 0, 14, 0, 0 },
        '.' => .{ 0, 0, 0, 0, 4 },
        '+' => .{ 0, 4, 14, 4, 0 },
        '0' => .{ 14, 10, 10, 10, 14 },
        '1' => .{ 4, 12, 4, 4, 14 },
        '2' => .{ 14, 2, 14, 8, 14 },
        '3' => .{ 14, 2, 6, 2, 14 },
        '4' => .{ 10, 10, 14, 2, 2 },
        '5' => .{ 14, 8, 14, 2, 14 },
        '6' => .{ 14, 8, 14, 10, 14 },
        '7' => .{ 14, 2, 2, 4, 4 },
        '8' => .{ 14, 10, 14, 10, 14 },
        '9' => .{ 14, 10, 14, 2, 14 },
        'A' => .{ 4, 10, 14, 10, 10 },
        'B' => .{ 12, 10, 12, 10, 12 },
        'C' => .{ 14, 8, 8, 8, 14 },
        'D' => .{ 12, 10, 10, 10, 12 },
        'E' => .{ 14, 8, 12, 8, 14 },
        'F' => .{ 14, 8, 12, 8, 8 },
        'G' => .{ 14, 8, 11, 10, 14 },
        'H' => .{ 10, 10, 14, 10, 10 },
        'I' => .{ 14, 4, 4, 4, 14 },
        'J' => .{ 2, 2, 2, 10, 14 },
        'K' => .{ 10, 10, 12, 10, 10 },
        'L' => .{ 8, 8, 8, 8, 14 },
        'M' => .{ 10, 14, 14, 10, 10 },
        'N' => .{ 10, 14, 14, 14, 10 },
        'O' => .{ 14, 10, 10, 10, 14 },
        'P' => .{ 14, 10, 14, 8, 8 },
        'Q' => .{ 14, 10, 10, 12, 6 },
        'R' => .{ 14, 10, 12, 10, 10 },
        'S' => .{ 14, 8, 14, 2, 14 },
        'T' => .{ 14, 4, 4, 4, 4 },
        'U' => .{ 10, 10, 10, 10, 14 },
        'V' => .{ 10, 10, 10, 10, 4 },
        'W' => .{ 10, 10, 14, 14, 10 },
        'X' => .{ 10, 10, 4, 10, 10 },
        'Y' => .{ 10, 10, 4, 4, 4 },
        'Z' => .{ 14, 2, 4, 8, 14 },
        else => .{ 0, 0, 0, 0, 0 },
    };
}

const AudioEvent = extern struct {
    frame: u32,
    _pad: u32,
    freq: f64,
    duration_ms: f64,
};

comptime {
    if (@sizeOf(AudioEvent) != 24) {
        @compileError("AudioEvent must be exactly 24 bytes");
    }
}

const SpriteDef = struct {
    name_off: u32 = 0,
    name_len: u16 = 0,
    width: u8 = 0,
    height: u8 = 0,
    pixel_off: u32 = 0,
};

const FuncDef = struct {
    name_off: u32 = 0,
    name_len: u16 = 0,
    body_head: u16 = NONE,
};

const ExprKind = enum(u8) {
    e_zero = 0,
    e_null = 1,
    e_num = 2,
    e_bool = 3,
    e_str = 4,
    e_var = 5,
    e_score = 6,
    e_btn = 7,
    e_rand = 8,
    e_prop = 9,
    e_overlaps = 10,
    e_not = 11,
    e_bin = 12,
};

const BinOp = enum(u8) {
    op_unknown = 0,
    op_add = 1,
    op_sub = 2,
    op_mul = 3,
    op_div = 4,
    op_mod = 5,
    op_eq = 6,
    op_neq = 7,
    op_lt = 8,
    op_lte = 9,
    op_gt = 10,
    op_gte = 11,
    op_and = 12,
    op_or = 13,
};

const ExprNode = struct {
    kind: ExprKind = .e_zero,
    aux: u8 = 0, // bool value, btn mask, prop field (1=x,2=y,3=vx,4=vy), or BinOp
    c1: u16 = NONE,
    c2: u16 = NONE,
    str1_off: u32 = 0,
    str1_len: u16 = 0,
    str2_len: u16 = 0,
    str2_off: u32 = 0,
    num: f64 = 0.0,
};

const CmdOp = enum(u8) {
    op_noop = 0,
    op_unknown = 1,
    op_set = 2,
    op_inc = 3,
    op_if = 4,
    op_repeat = 5,
    op_while = 6,
    op_call = 7,
    op_scene_bg = 8,
    op_scene_pixel = 9,
    op_scene_fill_rect = 10,
    op_scene_draw_rect = 11,
    op_scene_draw_line = 12,
    op_scene_text = 13,
    op_sprite_create = 14,
    op_sprite_move = 15,
    op_sprite_set_pos = 16,
    op_sprite_set_vel = 17,
    op_sprite_say = 18,
    op_sprite_clamp = 19,
    op_info_set_score = 20,
    op_info_change_score = 21,
    op_music_play_tone = 22,
};

const CmdNode = struct {
    op: CmdOp = .op_noop,
    flags: u8 = 0,
    next: u16 = NONE,
    e1: u16 = NONE,
    e2: u16 = NONE,
    e3: u16 = NONE,
    e4: u16 = NONE,
    e5: u16 = NONE,
    block1: u16 = NONE,
    block2: u16 = NONE,
    str1_off: u32 = 0,
    str1_len: u16 = 0,
    str2_len: u16 = 0,
    str2_off: u32 = 0,
    str3_off: u32 = 0,
    str3_len: u16 = 0,
};

const ValTag = enum(u8) {
    v_null = 0,
    v_num = 1,
    v_bool = 2,
    v_str = 3,
};

const EMPTY_STR_BUF: [1]u8 = .{0};

const Val = struct {
    tag: ValTag = .v_num,
    b: bool = false,
    str_len: u16 = 0,
    num: f64 = 0.0,
    str_ptr: [*]const u8 = &EMPTY_STR_BUF,

    inline fn slice(self: Val) []const u8 {
        return self.str_ptr[0..self.str_len];
    }
};

const VarEntry = struct {
    key: [64]u8 = [_]u8{0} ** 64,
    key_len: u8 = 0,
    tag: ValTag = .v_num,
    b: bool = false,
    str_len: u16 = 0,
    num: f64 = 0.0,
    str_val: [256]u8 = [_]u8{0} ** 256,
};

const Entity = struct {
    id: [64]u8 = [_]u8{0} ** 64,
    id_len: u8 = 0,
    sprite: [64]u8 = [_]u8{0} ** 64,
    sprite_len: u8 = 0,
    kind: [64]u8 = [_]u8{0} ** 64,
    kind_len: u8 = 0,
    say: [24]u8 = [_]u8{0} ** 24,
    say_len: u8 = 0,
    x: f64 = 0.0,
    y: f64 = 0.0,
    vx: f64 = 0.0,
    vy: f64 = 0.0,
};

// ---------------- Static Linear Memory Buffers (Zero Allocator) ----------------

var rom_buf: [MAX_ROM_BYTES]u8 = [_]u8{0} ** MAX_ROM_BYTES;
var sprite_pixels: [MAX_SPRITES * MAX_SPRITE_DIM * MAX_SPRITE_DIM]u8 = undefined;
var sprite_defs: [MAX_SPRITES]SpriteDef = undefined;
var str_pool: [STR_POOL_CAP]u8 = undefined;
var expr_pool: [EXPR_POOL_CAP]ExprNode = undefined;
var cmd_pool: [CMD_POOL_CAP]CmdNode = undefined;
var func_defs: [MAX_FUNCS]FuncDef = undefined;
var vars: [MAX_VARS]VarEntry = undefined;
var entities: [MAX_SPRITES]Entity = undefined;
var fb_idx: [PIXELS]u8 = [_]u8{0} ** PIXELS;
var fb_rgba: [FB_LEN]u8 = [_]u8{0} ** FB_LEN;
var audio_ring: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var state_buf: [STATE_BUF_CAP]u8 = undefined;

// Bundle metadata & AST roots
var sprite_count: u32 = 0;
var sprite_pixel_used: u32 = 0;
var str_pool_used: u32 = 0;
var expr_pool_used: u32 = 0;
var cmd_pool_used: u32 = 0;
var func_count: u32 = 0;
var on_start_head: u16 = NONE;
var on_update_head: u16 = NONE;
var initial_bg_color: u8 = 15;
var rom_loaded: bool = false;

// Mutable VM runtime state
var var_count: u32 = 0;
var entity_count: u32 = 0;
var audio_count: u32 = 0;
var bg_color: u8 = 15;
var buttons: u32 = 0;
var score: i32 = 0;
var rng: u32 = 0x2468_ace1;
var started: bool = false;
var halted: bool = false;
var frame_dirty: bool = true;
var frame_count: u32 = 0;
var fuel_used: u32 = 0;
var last_error: u32 = ERR_NONE;

// ---------------- Helpers ----------------

inline fn eqlBytes(a: []const u8, b: []const u8) bool {
    if (a.len != b.len) return false;
    for (a, b) |ca, cb| {
        if (ca != cb) return false;
    }
    return true;
}

inline fn toLowerAscii(c: u8) u8 {
    return if (c >= 'A' and c <= 'Z') c + 32 else c;
}

inline fn toUpperAscii(c: u8) u8 {
    return if (c >= 'a' and c <= 'z') c - 32 else c;
}

fn eqlIgnoreCaseAscii(a: []const u8, b: []const u8) bool {
    if (a.len != b.len) return false;
    for (a, b) |ca, cb| {
        if (toLowerAscii(ca) != toLowerAscii(cb)) return false;
    }
    return true;
}

fn isDangerousKey(s: []const u8) bool {
    return eqlBytes(s, "__proto__") or eqlBytes(s, "constructor") or eqlBytes(s, "prototype");
}

fn jsToInt32(x: f64) i32 {
    if (std.math.isNan(x) or std.math.isInf(x) or x == 0.0) return 0;
    const t = @trunc(x);
    if (t == 0.0) return 0;
    const two32: f64 = 4294967296.0;
    var m = @rem(t, two32);
    if (m < 0.0) m += two32;
    if (m >= two32 or m < 0.0) return 0;
    const u: u32 = @intFromFloat(m);
    return @bitCast(u);
}

inline fn jsRoundToInt32(x: f64) i32 {
    if (std.math.isNan(x) or std.math.isInf(x)) return 0;
    return jsToInt32(@floor(x + 0.5));
}

fn toBool(v: Val) bool {
    return switch (v.tag) {
        .v_null => false,
        .v_bool => v.b,
        .v_num => v.num != 0.0 and !std.math.isNan(v.num),
        .v_str => v.str_len > 0,
    };
}

fn toNum(v: Val) f64 {
    return switch (v.tag) {
        .v_null => 0.0,
        .v_bool => if (v.b) 1.0 else 0.0,
        .v_num => v.num,
        .v_str => {
            const s = v.slice();
            var start: usize = 0;
            var end: usize = s.len;
            while (start < end and (s[start] == ' ' or s[start] == '\t' or s[start] == '\r' or s[start] == '\n')) : (start += 1) {}
            while (end > start and (s[end - 1] == ' ' or s[end - 1] == '\t' or s[end - 1] == '\r' or s[end - 1] == '\n')) : (end -= 1) {}
            if (start == end) return 0.0;
            return std.fmt.parseFloat(f64, s[start..end]) catch std.math.nan(f64);
        },
    };
}

fn strictEqual(l: Val, r: Val) bool {
    if (l.tag != r.tag) return false;
    return switch (l.tag) {
        .v_null => true,
        .v_bool => l.b == r.b,
        .v_num => l.num == r.num,
        .v_str => eqlBytes(l.slice(), r.slice()),
    };
}

fn formatValToSlice(v: Val, buf: *[64]u8) []const u8 {
    return switch (v.tag) {
        .v_str => v.slice(),
        .v_null => "null",
        .v_bool => if (v.b) "true" else "false",
        .v_num => blk: {
            if (std.math.isNan(v.num)) break :blk "NaN";
            if (std.math.isPositiveInf(v.num)) break :blk "Infinity";
            if (std.math.isNegativeInf(v.num)) break :blk "-Infinity";
            if (v.num == 0.0) break :blk "0";
            const trunc = @trunc(v.num);
            if (trunc == v.num and v.num >= -9007199254740991.0 and v.num <= 9007199254740991.0) {
                const iv: i64 = @intFromFloat(trunc);
                break :blk std.fmt.bufPrint(buf, "{d}", .{iv}) catch "0";
            }
            break :blk std.fmt.bufPrint(buf, "{d}", .{v.num}) catch "0";
        },
    };
}

const StrRef = struct { off: u32, len: u16 };

fn internStr(s: []const u8) ?StrRef {
    if (s.len > 65535) return null;
    if (str_pool_used + @as(u32, @intCast(s.len)) > STR_POOL_CAP) return null;
    const off = str_pool_used;
    @memcpy(str_pool[off .. off + s.len], s);
    str_pool_used += @intCast(s.len);
    return .{ .off = off, .len = @intCast(s.len) };
}

inline fn poolStr(off: u32, len: u16) []const u8 {
    return str_pool[off .. off + len];
}

fn allocExpr(node: ExprNode) ?u16 {
    if (expr_pool_used >= EXPR_POOL_CAP) return null;
    const idx: u16 = @intCast(expr_pool_used);
    expr_pool[idx] = node;
    expr_pool_used += 1;
    return idx;
}

fn allocCmd(node: CmdNode) ?u16 {
    if (cmd_pool_used >= CMD_POOL_CAP) return null;
    const idx: u16 = @intCast(cmd_pool_used);
    cmd_pool[idx] = node;
    cmd_pool_used += 1;
    return idx;
}

// ---------------- Recursive-Descent JSON Parser ----------------

const JsonError = error{
    InvalidJson,
    PoolExhausted,
    BadSchema,
    TooDeep,
};

const Parser = struct {
    data: []const u8,
    pos: usize = 0,
    depth: u32 = 0,

    fn skipWs(self: *Parser) void {
        while (self.pos < self.data.len) {
            const c = self.data[self.pos];
            if (c == ' ' or c == '\t' or c == '\r' or c == '\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(self: *Parser) ?u8 {
        self.skipWs();
        if (self.pos >= self.data.len) return null;
        return self.data[self.pos];
    }

    fn expect(self: *Parser, ch: u8) JsonError!void {
        self.skipWs();
        if (self.pos >= self.data.len or self.data[self.pos] != ch) return error.InvalidJson;
        self.pos += 1;
    }

    fn hexVal(c: u8) ?u16 {
        if (c >= '0' and c <= '9') return c - '0';
        if (c >= 'a' and c <= 'f') return c - 'a' + 10;
        if (c >= 'A' and c <= 'F') return c - 'A' + 10;
        return null;
    }

    fn parseHex4(self: *Parser) JsonError!u16 {
        if (self.pos + 4 > self.data.len) return error.InvalidJson;
        var v: u16 = 0;
        for (0..4) |_| {
            const d = hexVal(self.data[self.pos]) orelse return error.InvalidJson;
            v = (v << 4) | d;
            self.pos += 1;
        }
        return v;
    }

    fn appendUtf8(buf: []u8, out_len: *usize, cp: u21) JsonError!void {
        if (cp < 0x80) {
            if (out_len.* + 1 > buf.len) return error.PoolExhausted;
            buf[out_len.*] = @intCast(cp);
            out_len.* += 1;
        } else if (cp < 0x800) {
            if (out_len.* + 2 > buf.len) return error.PoolExhausted;
            buf[out_len.*] = @intCast(0xC0 | (cp >> 6));
            buf[out_len.* + 1] = @intCast(0x80 | (cp & 0x3F));
            out_len.* += 2;
        } else if (cp < 0x10000) {
            if (out_len.* + 3 > buf.len) return error.PoolExhausted;
            buf[out_len.*] = @intCast(0xE0 | (cp >> 12));
            buf[out_len.* + 1] = @intCast(0x80 | ((cp >> 6) & 0x3F));
            buf[out_len.* + 2] = @intCast(0x80 | (cp & 0x3F));
            out_len.* += 3;
        } else {
            if (out_len.* + 4 > buf.len) return error.PoolExhausted;
            buf[out_len.*] = @intCast(0xF0 | (cp >> 18));
            buf[out_len.* + 1] = @intCast(0x80 | ((cp >> 12) & 0x3F));
            buf[out_len.* + 2] = @intCast(0x80 | ((cp >> 6) & 0x3F));
            buf[out_len.* + 3] = @intCast(0x80 | (cp & 0x3F));
            out_len.* += 4;
        }
    }

    // Parse a JSON string into a caller-supplied buffer.
    fn parseStringBuf(self: *Parser, buf: []u8) JsonError![]const u8 {
        try self.expect('"');
        var out_len: usize = 0;
        while (self.pos < self.data.len) {
            const c = self.data[self.pos];
            self.pos += 1;
            if (c == '"') return buf[0..out_len];
            if (c == '\\') {
                if (self.pos >= self.data.len) return error.InvalidJson;
                const esc = self.data[self.pos];
                self.pos += 1;
                switch (esc) {
                    '"', '\\', '/' => {
                        if (out_len >= buf.len) return error.PoolExhausted;
                        buf[out_len] = esc;
                        out_len += 1;
                    },
                    'b' => {
                        if (out_len >= buf.len) return error.PoolExhausted;
                        buf[out_len] = 0x08;
                        out_len += 1;
                    },
                    'f' => {
                        if (out_len >= buf.len) return error.PoolExhausted;
                        buf[out_len] = 0x0C;
                        out_len += 1;
                    },
                    'n' => {
                        if (out_len >= buf.len) return error.PoolExhausted;
                        buf[out_len] = '\n';
                        out_len += 1;
                    },
                    'r' => {
                        if (out_len >= buf.len) return error.PoolExhausted;
                        buf[out_len] = '\r';
                        out_len += 1;
                    },
                    't' => {
                        if (out_len >= buf.len) return error.PoolExhausted;
                        buf[out_len] = '\t';
                        out_len += 1;
                    },
                    'u' => {
                        const unit1 = try self.parseHex4();
                        var cp: u21 = unit1;
                        if (unit1 >= 0xD800 and unit1 <= 0xDBFF) {
                            if (self.pos + 2 <= self.data.len and self.data[self.pos] == '\\' and self.data[self.pos + 1] == 'u') {
                                self.pos += 2;
                                const unit2 = try self.parseHex4();
                                if (unit2 >= 0xDC00 and unit2 <= 0xDFFF) {
                                    cp = 0x10000 + ((@as(u21, unit1 - 0xD800) << 10) | @as(u21, unit2 - 0xDC00));
                                }
                            }
                        }
                        try appendUtf8(buf, &out_len, cp);
                    },
                    else => return error.InvalidJson,
                }
            } else {
                if (c < 0x20) return error.InvalidJson;
                if (out_len >= buf.len) return error.PoolExhausted;
                buf[out_len] = c;
                out_len += 1;
            }
        }
        return error.InvalidJson;
    }

    fn parseStringIntern(self: *Parser) JsonError!StrRef {
        var tmp: [512]u8 = undefined;
        const s = try self.parseStringBuf(&tmp);
        return internStr(s) orelse return error.PoolExhausted;
    }

    fn parseNumber(self: *Parser) JsonError!f64 {
        self.skipWs();
        const start = self.pos;
        if (self.pos < self.data.len and self.data[self.pos] == '-') self.pos += 1;
        if (self.pos >= self.data.len) return error.InvalidJson;
        if (self.data[self.pos] == '0') {
            self.pos += 1;
        } else if (self.data[self.pos] >= '1' and self.data[self.pos] <= '9') {
            while (self.pos < self.data.len and self.data[self.pos] >= '0' and self.data[self.pos] <= '9') : (self.pos += 1) {}
        } else {
            return error.InvalidJson;
        }
        if (self.pos < self.data.len and self.data[self.pos] == '.') {
            self.pos += 1;
            const frac_start = self.pos;
            while (self.pos < self.data.len and self.data[self.pos] >= '0' and self.data[self.pos] <= '9') : (self.pos += 1) {}
            if (self.pos == frac_start) return error.InvalidJson;
        }
        if (self.pos < self.data.len and (self.data[self.pos] == 'e' or self.data[self.pos] == 'E')) {
            self.pos += 1;
            if (self.pos < self.data.len and (self.data[self.pos] == '+' or self.data[self.pos] == '-')) self.pos += 1;
            const exp_start = self.pos;
            while (self.pos < self.data.len and self.data[self.pos] >= '0' and self.data[self.pos] <= '9') : (self.pos += 1) {}
            if (self.pos == exp_start) return error.InvalidJson;
        }
        return std.fmt.parseFloat(f64, self.data[start..self.pos]) catch return error.InvalidJson;
    }

    fn parseLiteral(self: *Parser, lit: []const u8) JsonError!void {
        self.skipWs();
        if (self.pos + lit.len > self.data.len) return error.InvalidJson;
        if (!eqlBytes(self.data[self.pos .. self.pos + lit.len], lit)) return error.InvalidJson;
        self.pos += lit.len;
    }

    fn skipValue(self: *Parser) JsonError!void {
        const c = self.peek() orelse return error.InvalidJson;
        switch (c) {
            '"' => {
                var tmp: [512]u8 = undefined;
                _ = try self.parseStringBuf(&tmp);
            },
            't' => try self.parseLiteral("true"),
            'f' => try self.parseLiteral("false"),
            'n' => try self.parseLiteral("null"),
            '{' => {
                self.depth += 1;
                if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
                self.pos += 1;
                if (self.peek() == '}') {
                    self.pos += 1;
                    self.depth -= 1;
                    return;
                }
                while (true) {
                    var kbuf: [256]u8 = undefined;
                    _ = try self.parseStringBuf(&kbuf);
                    try self.expect(':');
                    try self.skipValue();
                    const nxt = self.peek() orelse return error.InvalidJson;
                    if (nxt == ',') {
                        self.pos += 1;
                    } else if (nxt == '}') {
                        self.pos += 1;
                        self.depth -= 1;
                        return;
                    } else {
                        return error.InvalidJson;
                    }
                }
            },
            '[' => {
                self.depth += 1;
                if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
                self.pos += 1;
                if (self.peek() == ']') {
                    self.pos += 1;
                    self.depth -= 1;
                    return;
                }
                while (true) {
                    try self.skipValue();
                    const nxt = self.peek() orelse return error.InvalidJson;
                    if (nxt == ',') {
                        self.pos += 1;
                    } else if (nxt == ']') {
                        self.pos += 1;
                        self.depth -= 1;
                        return;
                    } else {
                        return error.InvalidJson;
                    }
                }
            },
            '-', '0'...'9' => {
                _ = try self.parseNumber();
            },
            else => return error.InvalidJson,
        }
    }

    // Parse any scalar as string (matches JS `String(x)` for identifier fields).
    fn parseScalarAsIntern(self: *Parser) JsonError!StrRef {
        const c = self.peek() orelse return error.InvalidJson;
        switch (c) {
            '"' => return try self.parseStringIntern(),
            't' => {
                try self.parseLiteral("true");
                return internStr("true") orelse return error.PoolExhausted;
            },
            'f' => {
                try self.parseLiteral("false");
                return internStr("false") orelse return error.PoolExhausted;
            },
            'n' => {
                try self.parseLiteral("null");
                return internStr("") orelse return error.PoolExhausted;
            },
            '-', '0'...'9' => {
                const n = try self.parseNumber();
                var buf: [64]u8 = undefined;
                const s = formatValToSlice(.{ .tag = .v_num, .num = n }, &buf);
                return internStr(s) orelse return error.PoolExhausted;
            },
            else => {
                try self.skipValue();
                return internStr("") orelse return error.PoolExhausted;
            },
        }
    }

    fn parseBtnMask(s: []const u8) u8 {
        if (eqlIgnoreCaseAscii(s, "up")) return @intCast(BTN_UP);
        if (eqlIgnoreCaseAscii(s, "down")) return @intCast(BTN_DOWN);
        if (eqlIgnoreCaseAscii(s, "left")) return @intCast(BTN_LEFT);
        if (eqlIgnoreCaseAscii(s, "right")) return @intCast(BTN_RIGHT);
        if (eqlIgnoreCaseAscii(s, "a")) return @intCast(BTN_A);
        if (eqlIgnoreCaseAscii(s, "b")) return @intCast(BTN_B);
        return 0;
    }

    fn parseBinOp(s: []const u8) BinOp {
        if (eqlBytes(s, "+")) return .op_add;
        if (eqlBytes(s, "-")) return .op_sub;
        if (eqlBytes(s, "*")) return .op_mul;
        if (eqlBytes(s, "/")) return .op_div;
        if (eqlBytes(s, "%")) return .op_mod;
        if (eqlBytes(s, "==")) return .op_eq;
        if (eqlBytes(s, "!=")) return .op_neq;
        if (eqlBytes(s, "<")) return .op_lt;
        if (eqlBytes(s, "<=")) return .op_lte;
        if (eqlBytes(s, ">")) return .op_gt;
        if (eqlBytes(s, ">=")) return .op_gte;
        if (eqlBytes(s, "&&")) return .op_and;
        if (eqlBytes(s, "||")) return .op_or;
        return .op_unknown;
    }

    fn parseExpr(self: *Parser) JsonError!u16 {
        const c = self.peek() orelse return error.InvalidJson;
        switch (c) {
            'n' => {
                try self.parseLiteral("null");
                return allocExpr(.{ .kind = .e_null }) orelse return error.PoolExhausted;
            },
            't' => {
                try self.parseLiteral("true");
                return allocExpr(.{ .kind = .e_bool, .aux = 1 }) orelse return error.PoolExhausted;
            },
            'f' => {
                try self.parseLiteral("false");
                return allocExpr(.{ .kind = .e_bool, .aux = 0 }) orelse return error.PoolExhausted;
            },
            '-', '0'...'9' => {
                const n = try self.parseNumber();
                return allocExpr(.{ .kind = .e_num, .num = n }) orelse return error.PoolExhausted;
            },
            '"' => {
                const s = try self.parseStringIntern();
                return allocExpr(.{ .kind = .e_str, .str1_off = s.off, .str1_len = s.len }) orelse return error.PoolExhausted;
            },
            '[' => {
                try self.skipValue();
                return allocExpr(.{ .kind = .e_zero }) orelse return error.PoolExhausted;
            },
            '{' => {
                self.depth += 1;
                if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
                self.pos += 1;
                var node: ExprNode = .{ .kind = .e_zero };
                if (self.peek() == '}') {
                    self.pos += 1;
                    self.depth -= 1;
                    return allocExpr(node) orelse return error.PoolExhausted;
                }
                while (true) {
                    var kbuf: [64]u8 = undefined;
                    const key = try self.parseStringBuf(&kbuf);
                    try self.expect(':');

                    if (eqlBytes(key, "var")) {
                        const s = try self.parseScalarAsIntern();
                        node = .{ .kind = .e_var, .str1_off = s.off, .str1_len = s.len };
                    } else if (eqlBytes(key, "score")) {
                        try self.skipValue();
                        node = .{ .kind = .e_score };
                    } else if (eqlBytes(key, "btn")) {
                        var bbuf: [64]u8 = undefined;
                        if (self.peek() == '"') {
                            const bs = try self.parseStringBuf(&bbuf);
                            node = .{ .kind = .e_btn, .aux = parseBtnMask(bs) };
                        } else {
                            try self.skipValue();
                            node = .{ .kind = .e_btn, .aux = 0 };
                        }
                    } else if (eqlBytes(key, "rand")) {
                        if (self.peek() == '[') {
                            self.depth += 1;
                            if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
                            self.pos += 1;
                            var lo: u16 = NONE;
                            var hi: u16 = NONE;
                            var idx: usize = 0;
                            if (self.peek() != ']') {
                                while (true) {
                                    if (idx == 0) {
                                        lo = try self.parseExpr();
                                    } else if (idx == 1) {
                                        hi = try self.parseExpr();
                                    } else {
                                        try self.skipValue();
                                    }
                                    idx += 1;
                                    const nxt = self.peek() orelse return error.InvalidJson;
                                    if (nxt == ',') {
                                        self.pos += 1;
                                    } else if (nxt == ']') {
                                        break;
                                    } else {
                                        return error.InvalidJson;
                                    }
                                }
                            }
                            try self.expect(']');
                            self.depth -= 1;
                            if (lo == NONE) lo = allocExpr(.{ .kind = .e_zero }) orelse return error.PoolExhausted;
                            if (hi == NONE) hi = allocExpr(.{ .kind = .e_zero }) orelse return error.PoolExhausted;
                            node = .{ .kind = .e_rand, .c1 = lo, .c2 = hi };
                        } else {
                            try self.skipValue();
                        }
                    } else if (eqlBytes(key, "prop")) {
                        if (self.peek() == '[') {
                            self.depth += 1;
                            if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
                            self.pos += 1;
                            var id_s = internStr("") orelse return error.PoolExhausted;
                            var field_code: u8 = 0;
                            var idx: usize = 0;
                            if (self.peek() != ']') {
                                while (true) {
                                    if (idx == 0) {
                                        id_s = try self.parseScalarAsIntern();
                                    } else if (idx == 1) {
                                        var fbuf: [64]u8 = undefined;
                                        if (self.peek() == '"') {
                                            const fs = try self.parseStringBuf(&fbuf);
                                            if (eqlBytes(fs, "x")) field_code = 1 else if (eqlBytes(fs, "y")) field_code = 2 else if (eqlBytes(fs, "vx")) field_code = 3 else if (eqlBytes(fs, "vy")) field_code = 4;
                                        } else {
                                            try self.skipValue();
                                        }
                                    } else {
                                        try self.skipValue();
                                    }
                                    idx += 1;
                                    const nxt = self.peek() orelse return error.InvalidJson;
                                    if (nxt == ',') {
                                        self.pos += 1;
                                    } else if (nxt == ']') {
                                        break;
                                    } else {
                                        return error.InvalidJson;
                                    }
                                }
                            }
                            try self.expect(']');
                            self.depth -= 1;
                            node = .{ .kind = .e_prop, .str1_off = id_s.off, .str1_len = id_s.len, .aux = field_code };
                        } else {
                            try self.skipValue();
                        }
                    } else if (eqlBytes(key, "overlaps")) {
                        if (self.peek() == '[') {
                            self.depth += 1;
                            if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
                            self.pos += 1;
                            var id_a = internStr("") orelse return error.PoolExhausted;
                            var id_b = internStr("") orelse return error.PoolExhausted;
                            var idx: usize = 0;
                            if (self.peek() != ']') {
                                while (true) {
                                    if (idx == 0) {
                                        id_a = try self.parseScalarAsIntern();
                                    } else if (idx == 1) {
                                        id_b = try self.parseScalarAsIntern();
                                    } else {
                                        try self.skipValue();
                                    }
                                    idx += 1;
                                    const nxt = self.peek() orelse return error.InvalidJson;
                                    if (nxt == ',') {
                                        self.pos += 1;
                                    } else if (nxt == ']') {
                                        break;
                                    } else {
                                        return error.InvalidJson;
                                    }
                                }
                            }
                            try self.expect(']');
                            self.depth -= 1;
                            node = .{
                                .kind = .e_overlaps,
                                .str1_off = id_a.off,
                                .str1_len = id_a.len,
                                .str2_off = id_b.off,
                                .str2_len = id_b.len,
                            };
                        } else {
                            try self.skipValue();
                        }
                    } else if (eqlBytes(key, "not")) {
                        const sub = try self.parseExpr();
                        node = .{ .kind = .e_not, .c1 = sub };
                    } else if (eqlBytes(key, "bin")) {
                        if (self.peek() == '[') {
                            self.depth += 1;
                            if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
                            self.pos += 1;
                            var op: BinOp = .op_unknown;
                            var lhs: u16 = NONE;
                            var rhs: u16 = NONE;
                            var idx: usize = 0;
                            if (self.peek() != ']') {
                                while (true) {
                                    if (idx == 0) {
                                        if (self.peek() == '"') {
                                            var obuf: [16]u8 = undefined;
                                            const os = try self.parseStringBuf(&obuf);
                                            op = parseBinOp(os);
                                        } else {
                                            try self.skipValue();
                                        }
                                    } else if (idx == 1) {
                                        lhs = try self.parseExpr();
                                    } else if (idx == 2) {
                                        rhs = try self.parseExpr();
                                    } else {
                                        try self.skipValue();
                                    }
                                    idx += 1;
                                    const nxt = self.peek() orelse return error.InvalidJson;
                                    if (nxt == ',') {
                                        self.pos += 1;
                                    } else if (nxt == ']') {
                                        break;
                                    } else {
                                        return error.InvalidJson;
                                    }
                                }
                            }
                            try self.expect(']');
                            self.depth -= 1;
                            if (idx == 3) {
                                node = .{ .kind = .e_bin, .aux = @intFromEnum(op), .c1 = lhs, .c2 = rhs };
                            }
                        } else {
                            try self.skipValue();
                        }
                    } else {
                        try self.skipValue();
                    }

                    const nxt = self.peek() orelse return error.InvalidJson;
                    if (nxt == ',') {
                        self.pos += 1;
                    } else if (nxt == '}') {
                        self.pos += 1;
                        self.depth -= 1;
                        break;
                    } else {
                        return error.InvalidJson;
                    }
                }
                return allocExpr(node) orelse return error.PoolExhausted;
            },
            else => return error.InvalidJson,
        }
    }

    fn parseCmdOp(s: []const u8) CmdOp {
        if (eqlBytes(s, "set")) return .op_set;
        if (eqlBytes(s, "inc")) return .op_inc;
        if (eqlBytes(s, "if")) return .op_if;
        if (eqlBytes(s, "repeat")) return .op_repeat;
        if (eqlBytes(s, "while")) return .op_while;
        if (eqlBytes(s, "call")) return .op_call;
        if (eqlBytes(s, "scene.bg")) return .op_scene_bg;
        if (eqlBytes(s, "scene.pixel")) return .op_scene_pixel;
        if (eqlBytes(s, "scene.fillRect")) return .op_scene_fill_rect;
        if (eqlBytes(s, "scene.drawRect")) return .op_scene_draw_rect;
        if (eqlBytes(s, "scene.drawLine")) return .op_scene_draw_line;
        if (eqlBytes(s, "scene.text")) return .op_scene_text;
        if (eqlBytes(s, "sprite.create")) return .op_sprite_create;
        if (eqlBytes(s, "sprite.move")) return .op_sprite_move;
        if (eqlBytes(s, "sprite.setPos")) return .op_sprite_set_pos;
        if (eqlBytes(s, "sprite.setVel")) return .op_sprite_set_vel;
        if (eqlBytes(s, "sprite.say")) return .op_sprite_say;
        if (eqlBytes(s, "sprite.clamp")) return .op_sprite_clamp;
        if (eqlBytes(s, "info.setScore")) return .op_info_set_score;
        if (eqlBytes(s, "info.changeScore")) return .op_info_change_score;
        if (eqlBytes(s, "music.playTone")) return .op_music_play_tone;
        return .op_unknown;
    }

    fn parseOptExpr(self: *Parser) JsonError!u16 {
        if (self.peek() == 'n') {
            try self.parseLiteral("null");
            return NONE;
        }
        return try self.parseExpr();
    }

    fn parseCmdObject(self: *Parser) JsonError!u16 {
        const c = self.peek() orelse return error.InvalidJson;
        if (c != '{') {
            try self.skipValue();
            return allocCmd(.{ .op = .op_noop }) orelse return error.PoolExhausted;
        }
        self.depth += 1;
        if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
        self.pos += 1;

        var op: CmdOp = .op_unknown;
        var s_name = internStr("") orelse return error.PoolExhausted;
        var s_id = internStr("") orelse return error.PoolExhausted;
        var s_sprite = internStr("") orelse return error.PoolExhausted;
        var s_kind = internStr("") orelse return error.PoolExhausted;
        var has_kind = false;

        var e_value: u16 = NONE;
        var e_by: u16 = NONE;
        var e_cond: u16 = NONE;
        var e_count: u16 = NONE;
        var e_color: u16 = NONE;
        var e_x: u16 = NONE;
        var e_y: u16 = NONE;
        var e_w: u16 = NONE;
        var e_h: u16 = NONE;
        var e_x0: u16 = NONE;
        var e_y0: u16 = NONE;
        var e_x1: u16 = NONE;
        var e_y1: u16 = NONE;
        var e_dx: u16 = NONE;
        var e_dy: u16 = NONE;
        var e_vx: u16 = NONE;
        var e_vy: u16 = NONE;
        var e_text: u16 = NONE;
        var e_freq: u16 = NONE;
        var e_dur: u16 = NONE;

        var b_then: u16 = NONE;
        var b_else: u16 = NONE;
        var b_body: u16 = NONE;

        if (self.peek() != '}') {
            while (true) {
                var kbuf: [64]u8 = undefined;
                const key = try self.parseStringBuf(&kbuf);
                try self.expect(':');

                if (eqlBytes(key, "op")) {
                    if (self.peek() == '"') {
                        var obuf: [64]u8 = undefined;
                        const os = try self.parseStringBuf(&obuf);
                        op = parseCmdOp(os);
                    } else {
                        try self.skipValue();
                        op = .op_unknown;
                    }
                } else if (eqlBytes(key, "name")) {
                    s_name = try self.parseScalarAsIntern();
                } else if (eqlBytes(key, "id")) {
                    s_id = try self.parseScalarAsIntern();
                } else if (eqlBytes(key, "sprite")) {
                    s_sprite = try self.parseScalarAsIntern();
                } else if (eqlBytes(key, "kind")) {
                    s_kind = try self.parseScalarAsIntern();
                    has_kind = s_kind.len > 0;
                } else if (eqlBytes(key, "value")) {
                    e_value = try self.parseExpr();
                } else if (eqlBytes(key, "by")) {
                    e_by = try self.parseOptExpr();
                } else if (eqlBytes(key, "cond")) {
                    e_cond = try self.parseExpr();
                } else if (eqlBytes(key, "count")) {
                    e_count = try self.parseExpr();
                } else if (eqlBytes(key, "color")) {
                    e_color = try self.parseOptExpr();
                } else if (eqlBytes(key, "x")) {
                    e_x = try self.parseOptExpr();
                } else if (eqlBytes(key, "y")) {
                    e_y = try self.parseOptExpr();
                } else if (eqlBytes(key, "w")) {
                    e_w = try self.parseExpr();
                } else if (eqlBytes(key, "h")) {
                    e_h = try self.parseExpr();
                } else if (eqlBytes(key, "x0")) {
                    e_x0 = try self.parseExpr();
                } else if (eqlBytes(key, "y0")) {
                    e_y0 = try self.parseExpr();
                } else if (eqlBytes(key, "x1")) {
                    e_x1 = try self.parseExpr();
                } else if (eqlBytes(key, "y1")) {
                    e_y1 = try self.parseExpr();
                } else if (eqlBytes(key, "dx")) {
                    e_dx = try self.parseOptExpr();
                } else if (eqlBytes(key, "dy")) {
                    e_dy = try self.parseOptExpr();
                } else if (eqlBytes(key, "vx")) {
                    e_vx = try self.parseOptExpr();
                } else if (eqlBytes(key, "vy")) {
                    e_vy = try self.parseOptExpr();
                } else if (eqlBytes(key, "text")) {
                    e_text = try self.parseOptExpr();
                } else if (eqlBytes(key, "freq")) {
                    e_freq = try self.parseOptExpr();
                } else if (eqlBytes(key, "durationMs")) {
                    e_dur = try self.parseOptExpr();
                } else if (eqlBytes(key, "then")) {
                    b_then = try self.parseCmdBlockOpt();
                } else if (eqlBytes(key, "else")) {
                    b_else = try self.parseCmdBlockOpt();
                } else if (eqlBytes(key, "body")) {
                    b_body = try self.parseCmdBlockOpt();
                } else {
                    try self.skipValue();
                }

                const nxt = self.peek() orelse return error.InvalidJson;
                if (nxt == ',') {
                    self.pos += 1;
                } else if (nxt == '}') {
                    break;
                } else {
                    return error.InvalidJson;
                }
            }
        }
        try self.expect('}');
        self.depth -= 1;

        var node = CmdNode{ .op = op };
        switch (op) {
            .op_set => {
                node.str1_off = s_name.off;
                node.str1_len = s_name.len;
                node.e1 = e_value;
            },
            .op_inc => {
                node.str1_off = s_name.off;
                node.str1_len = s_name.len;
                node.e1 = e_by;
            },
            .op_if => {
                node.e1 = e_cond;
                node.block1 = b_then;
                node.block2 = b_else;
            },
            .op_repeat => {
                node.e1 = e_count;
                node.block1 = b_body;
            },
            .op_while => {
                node.e1 = e_cond;
                node.block1 = b_body;
            },
            .op_call => {
                node.str1_off = s_name.off;
                node.str1_len = s_name.len;
            },
            .op_scene_bg => {
                node.e1 = e_color;
            },
            .op_scene_pixel => {
                node.e1 = e_x;
                node.e2 = e_y;
                node.e3 = e_color;
            },
            .op_scene_fill_rect, .op_scene_draw_rect => {
                node.e1 = e_x;
                node.e2 = e_y;
                node.e3 = e_w;
                node.e4 = e_h;
                node.e5 = e_color;
            },
            .op_scene_draw_line => {
                node.e1 = e_x0;
                node.e2 = e_y0;
                node.e3 = e_x1;
                node.e4 = e_y1;
                node.e5 = e_color;
            },
            .op_scene_text => {
                node.e1 = e_text;
                node.e2 = e_x;
                node.e3 = e_y;
                node.e4 = e_color;
            },
            .op_sprite_create => {
                node.str1_off = s_id.off;
                node.str1_len = s_id.len;
                node.str2_off = s_sprite.off;
                node.str2_len = s_sprite.len;
                if (has_kind) {
                    node.str3_off = s_kind.off;
                    node.str3_len = s_kind.len;
                } else {
                    const def_k = internStr("player") orelse return error.PoolExhausted;
                    node.str3_off = def_k.off;
                    node.str3_len = def_k.len;
                }
                node.e1 = e_x;
                node.e2 = e_y;
            },
            .op_sprite_move => {
                node.str1_off = s_id.off;
                node.str1_len = s_id.len;
                node.e1 = e_dx;
                node.e2 = e_dy;
            },
            .op_sprite_set_pos => {
                node.str1_off = s_id.off;
                node.str1_len = s_id.len;
                node.e1 = e_x;
                node.e2 = e_y;
            },
            .op_sprite_set_vel => {
                node.str1_off = s_id.off;
                node.str1_len = s_id.len;
                node.e1 = e_vx;
                node.e2 = e_vy;
            },
            .op_sprite_say => {
                node.str1_off = s_id.off;
                node.str1_len = s_id.len;
                node.e1 = e_text;
            },
            .op_sprite_clamp => {
                node.str1_off = s_id.off;
                node.str1_len = s_id.len;
            },
            .op_info_set_score => {
                node.e1 = e_value;
            },
            .op_info_change_score => {
                node.e1 = e_by;
            },
            .op_music_play_tone => {
                node.e1 = e_freq;
                node.e2 = e_dur;
            },
            .op_noop, .op_unknown => {},
        }
        return allocCmd(node) orelse return error.PoolExhausted;
    }

    fn parseCmdBlockOpt(self: *Parser) JsonError!u16 {
        if (self.peek() != '[') {
            try self.skipValue();
            return NONE;
        }
        return try self.parseCmdBlock();
    }

    fn parseCmdBlock(self: *Parser) JsonError!u16 {
        try self.expect('[');
        self.depth += 1;
        if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
        var head: u16 = NONE;
        var tail: u16 = NONE;
        if (self.peek() != ']') {
            while (true) {
                const idx = try self.parseCmdObject();
                if (head == NONE) {
                    head = idx;
                } else {
                    cmd_pool[tail].next = idx;
                }
                tail = idx;
                const nxt = self.peek() orelse return error.InvalidJson;
                if (nxt == ',') {
                    self.pos += 1;
                } else if (nxt == ']') {
                    break;
                } else {
                    return error.InvalidJson;
                }
            }
        }
        try self.expect(']');
        self.depth -= 1;
        return head;
    }

    fn parseSprites(self: *Parser) JsonError!void {
        try self.expect('{');
        self.depth += 1;
        if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
        if (self.peek() == '}') {
            self.pos += 1;
            self.depth -= 1;
            return;
        }
        while (true) {
            if (sprite_count >= MAX_SPRITES) return error.BadSchema;
            const name_s = try self.parseStringIntern();
            if (isDangerousKey(poolStr(name_s.off, name_s.len))) return error.BadSchema;
            try self.expect(':');
            try self.expect('{');
            self.depth += 1;
            if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;

            var width: u8 = 0;
            var height: u8 = 0;
            const pixel_start = sprite_pixel_used;
            var has_rows = false;

            if (self.peek() != '}') {
                while (true) {
                    var kbuf: [64]u8 = undefined;
                    const key = try self.parseStringBuf(&kbuf);
                    try self.expect(':');
                    if (eqlBytes(key, "rows")) {
                        has_rows = true;
                        try self.expect('[');
                        self.depth += 1;
                        if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
                        if (self.peek() == ']') return error.BadSchema;
                        while (true) {
                            if (height >= MAX_SPRITE_DIM) return error.BadSchema;
                            var rbuf: [128]u8 = undefined;
                            const row = try self.parseStringBuf(&rbuf);
                            if (row.len == 0 or row.len > MAX_SPRITE_DIM) return error.BadSchema;
                            if (height == 0) {
                                width = @intCast(row.len);
                            } else if (row.len != width) {
                                return error.BadSchema;
                            }
                            if (sprite_pixel_used + @as(u32, @intCast(row.len)) > sprite_pixels.len) {
                                return error.PoolExhausted;
                            }
                            for (row) |ch| {
                                if (ch == '.') {
                                    sprite_pixels[sprite_pixel_used] = 0;
                                } else {
                                    const hv = hexVal(ch) orelse return error.BadSchema;
                                    sprite_pixels[sprite_pixel_used] = @intCast(hv & 0x0f);
                                }
                                sprite_pixel_used += 1;
                            }
                            height += 1;
                            const nxt_r = self.peek() orelse return error.InvalidJson;
                            if (nxt_r == ',') {
                                self.pos += 1;
                            } else if (nxt_r == ']') {
                                self.pos += 1;
                                self.depth -= 1;
                                break;
                            } else {
                                return error.InvalidJson;
                            }
                        }
                    } else {
                        try self.skipValue();
                    }
                    const nxt_f = self.peek() orelse return error.InvalidJson;
                    if (nxt_f == ',') {
                        self.pos += 1;
                    } else if (nxt_f == '}') {
                        break;
                    } else {
                        return error.InvalidJson;
                    }
                }
            }
            try self.expect('}');
            self.depth -= 1;

            if (!has_rows or width == 0 or height == 0) return error.BadSchema;
            sprite_defs[sprite_count] = .{
                .name_off = name_s.off,
                .name_len = name_s.len,
                .width = width,
                .height = height,
                .pixel_off = pixel_start,
            };
            sprite_count += 1;

            const nxt = self.peek() orelse return error.InvalidJson;
            if (nxt == ',') {
                self.pos += 1;
            } else if (nxt == '}') {
                self.pos += 1;
                self.depth -= 1;
                return;
            } else {
                return error.InvalidJson;
            }
        }
    }

    fn parseFunctions(self: *Parser) JsonError!void {
        if (self.peek() != '{') {
            try self.skipValue();
            return;
        }
        self.pos += 1;
        self.depth += 1;
        if (self.depth > MAX_JSON_DEPTH) return error.TooDeep;
        if (self.peek() == '}') {
            self.pos += 1;
            self.depth -= 1;
            return;
        }
        while (true) {
            if (func_count >= MAX_FUNCS) return error.PoolExhausted;
            const name_s = try self.parseStringIntern();
            try self.expect(':');
            const body = try self.parseCmdBlock();
            func_defs[func_count] = .{
                .name_off = name_s.off,
                .name_len = name_s.len,
                .body_head = body,
            };
            func_count += 1;
            const nxt = self.peek() orelse return error.InvalidJson;
            if (nxt == ',') {
                self.pos += 1;
            } else if (nxt == '}') {
                self.pos += 1;
                self.depth -= 1;
                return;
            } else {
                return error.InvalidJson;
            }
        }
    }

    fn parseBundle(self: *Parser) JsonError!void {
        try self.expect('{');
        self.depth += 1;
        var has_schema = false;
        var has_on_start = false;
        var has_on_update = false;
        var parsed_bg: u8 = 15;

        if (self.peek() != '}') {
            while (true) {
                var kbuf: [64]u8 = undefined;
                const key = try self.parseStringBuf(&kbuf);
                try self.expect(':');

                if (eqlBytes(key, "schema")) {
                    var sbuf: [64]u8 = undefined;
                    const s = try self.parseStringBuf(&sbuf);
                    if (!eqlBytes(s, "id.arcade-bundle/v1")) return error.BadSchema;
                    has_schema = true;
                } else if (eqlBytes(key, "bgColor")) {
                    if (self.peek()) |c| {
                        if (c == '-' or (c >= '0' and c <= '9')) {
                            const n = try self.parseNumber();
                            if (@trunc(n) == n and !std.math.isNan(n) and !std.math.isInf(n)) {
                                parsed_bg = @intCast(@as(u32, @bitCast(jsToInt32(n))) & 0x0f);
                            }
                        } else {
                            try self.skipValue();
                        }
                    } else return error.InvalidJson;
                } else if (eqlBytes(key, "sprites")) {
                    try self.parseSprites();
                } else if (eqlBytes(key, "onStart")) {
                    on_start_head = try self.parseCmdBlock();
                    has_on_start = true;
                } else if (eqlBytes(key, "onUpdate")) {
                    on_update_head = try self.parseCmdBlock();
                    has_on_update = true;
                } else if (eqlBytes(key, "functions")) {
                    try self.parseFunctions();
                } else {
                    try self.skipValue();
                }

                const nxt = self.peek() orelse return error.InvalidJson;
                if (nxt == ',') {
                    self.pos += 1;
                } else if (nxt == '}') {
                    break;
                } else {
                    return error.InvalidJson;
                }
            }
        }
        try self.expect('}');
        self.depth -= 1;
        if (!has_schema or !has_on_start or !has_on_update) return error.BadSchema;
        initial_bg_color = parsed_bg;
    }
};

// ---------------- Execution Engine ----------------

const RuntimeError = error{
    FuelExhausted,
    ExprDepthExceeded,
    CallDepthExceeded,
    VarLimitExceeded,
    SpriteLimitExceeded,
    ForbiddenKey,
    UnknownCommand,
};

const Budget = struct {
    used: u32 = 0,
    limit: u32 = DEFAULT_FUEL_PER_FRAME,
};

fn nextRand() u32 {
    var x: u32 = rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    rng = x;
    return x;
}

fn findSpriteDef(name: []const u8) ?*const SpriteDef {
    var i: u32 = 0;
    while (i < sprite_count) : (i += 1) {
        const sd = &sprite_defs[i];
        if (eqlBytes(poolStr(sd.name_off, sd.name_len), name)) return sd;
    }
    return null;
}

fn findVar(name: []const u8) ?*VarEntry {
    var i: u32 = 0;
    while (i < var_count) : (i += 1) {
        const v = &vars[i];
        if (eqlBytes(v.key[0..v.key_len], name)) return v;
    }
    return null;
}

fn findEntity(id: []const u8) ?*Entity {
    var i: u32 = 0;
    while (i < entity_count) : (i += 1) {
        const e = &entities[i];
        if (eqlBytes(e.id[0..e.id_len], id)) return e;
    }
    return null;
}

fn findFunc(name: []const u8) ?u16 {
    var i: u32 = 0;
    while (i < func_count) : (i += 1) {
        const f = &func_defs[i];
        if (eqlBytes(poolStr(f.name_off, f.name_len), name)) return f.body_head;
    }
    return null;
}

fn setVarValue(name: []const u8, val: Val) RuntimeError!void {
    if (isDangerousKey(name)) return error.ForbiddenKey;
    const entry = findVar(name) orelse blk: {
        if (var_count >= MAX_VARS) return error.VarLimitExceeded;
        const slot = &vars[var_count];
        const klen = @min(name.len, 64);
        @memcpy(slot.key[0..klen], name[0..klen]);
        slot.key_len = @intCast(klen);
        var_count += 1;
        break :blk slot;
    };
    entry.tag = val.tag;
    entry.num = val.num;
    entry.b = val.b;
    if (val.tag == .v_str) {
        const slen = @min(@as(usize, val.str_len), 256);
        @memcpy(entry.str_val[0..slen], val.str_ptr[0..slen]);
        entry.str_len = @intCast(slen);
    } else {
        entry.str_len = 0;
    }
}

inline fn setPixelInt(xi: i32, yi: i32, col: u8) void {
    if (xi < 0 or xi >= @as(i32, WIDTH) or yi < 0 or yi >= @as(i32, HEIGHT)) return;
    const ux: u32 = @intCast(xi);
    const uy: u32 = @intCast(yi);
    fb_idx[uy * WIDTH + ux] = col & 0x0f;
    frame_dirty = true;
}

fn fillRect(x: f64, y: f64, w: f64, h: f64, col: u8, budget: ?*Budget) RuntimeError!void {
    const c = col & 0x0f;
    const xi = jsToInt32(x);
    const yi = jsToInt32(y);
    const wi = @max(@as(i32, 0), jsToInt32(w));
    const hi = @max(@as(i32, 0), jsToInt32(h));
    const x0 = @max(@as(i32, 0), xi);
    const y0 = @max(@as(i32, 0), yi);
    const x1_i64 = @min(@as(i64, WIDTH), @as(i64, xi) + @as(i64, wi));
    const y1_i64 = @min(@as(i64, HEIGHT), @as(i64, yi) + @as(i64, hi));
    const x1: i32 = @intCast(@max(@as(i64, 0), x1_i64));
    const y1: i32 = @intCast(@max(@as(i64, 0), y1_i64));
    const dx: u32 = if (x1 > x0) @intCast(x1 - x0) else 0;
    const dy: u32 = if (y1 > y0) @intCast(y1 - y0) else 0;
    const area: u32 = dx * dy;
    if (budget) |b| {
        if (area > 0) {
            const cost: u32 = (area + 63) / 64;
            if (b.used + cost > b.limit) return error.FuelExhausted;
            b.used += cost;
        }
    }
    var py: i32 = y0;
    while (py < y1) : (py += 1) {
        const row_start: u32 = @as(u32, @intCast(py)) * WIDTH + @as(u32, @intCast(x0));
        @memset(fb_idx[row_start .. row_start + dx], c);
    }
    frame_dirty = true;
}

fn drawRect(x: f64, y: f64, w: f64, h: f64, col: u8, budget: ?*Budget) RuntimeError!void {
    const xi: i64 = jsToInt32(x);
    const yi: i64 = jsToInt32(y);
    const wi: i64 = @max(@as(i32, 0), jsToInt32(w));
    const hi: i64 = @max(@as(i32, 0), jsToInt32(h));
    if (wi == 0 or hi == 0) return;
    const x_end = xi + wi - 1;
    const y_end = yi + hi - 1;
    const cx0 = @max(@as(i64, 0), xi);
    const cx1 = @min(@as(i64, WIDTH - 1), x_end);
    const cy0 = @max(@as(i64, 0), yi);
    const cy1 = @min(@as(i64, HEIGHT - 1), y_end);
    if (cx0 > cx1 and cy0 > cy1) return;
    const top_in = yi >= 0 and yi < @as(i64, HEIGHT);
    const bot_in = y_end >= 0 and y_end < @as(i64, HEIGHT);
    const left_in = xi >= 0 and xi < @as(i64, WIDTH);
    const right_in = x_end >= 0 and x_end < @as(i64, WIDTH);
    const span_x: u32 = if (cx0 <= cx1) @intCast(cx1 - cx0 + 1) else 0;
    const span_y: u32 = if (cy0 <= cy1) @intCast(cy1 - cy0 + 1) else 0;
    const pixels: u32 =
        (if (top_in) span_x else 0) +
        (if (bot_in) span_x else 0) +
        (if (left_in) span_y else 0) +
        (if (right_in) span_y else 0);
    if (budget) |b| {
        if (pixels > 0) {
            const cost: u32 = (pixels + 63) / 64;
            if (b.used + cost > b.limit) return error.FuelExhausted;
            b.used += cost;
        }
    }
    if (cx0 <= cx1) {
        if (top_in) {
            var px = cx0;
            while (px <= cx1) : (px += 1) setPixelInt(@intCast(px), @intCast(yi), col);
        }
        if (bot_in and y_end != yi) {
            var px = cx0;
            while (px <= cx1) : (px += 1) setPixelInt(@intCast(px), @intCast(y_end), col);
        }
    }
    if (cy0 <= cy1) {
        if (left_in) {
            var py = cy0;
            while (py <= cy1) : (py += 1) setPixelInt(@intCast(xi), @intCast(py), col);
        }
        if (right_in and x_end != xi) {
            var py = cy0;
            while (py <= cy1) : (py += 1) setPixelInt(@intCast(x_end), @intCast(py), col);
        }
    }
}

fn drawLine(x0: f64, y0: f64, x1: f64, y1: f64, col: u8, budget: ?*Budget) RuntimeError!void {
    var cx: i64 = jsToInt32(x0);
    var cy: i64 = jsToInt32(y0);
    const tx: i64 = jsToInt32(x1);
    const ty: i64 = jsToInt32(y1);
    const dx: i64 = if (tx >= cx) tx - cx else cx - tx;
    const abs_dy: i64 = if (ty >= cy) ty - cy else cy - ty;
    const dy: i64 = -abs_dy;
    const sx: i64 = if (cx < tx) 1 else -1;
    const sy: i64 = if (cy < ty) 1 else -1;
    var err: i64 = dx + dy;
    var guard: i32 = @intCast(WIDTH + HEIGHT + 4);
    if (budget) |b| {
        const max_d: i64 = @max(dx, abs_dy) + 1;
        const steps: u32 = @intCast(@min(@as(i64, guard), max_d));
        const cost: u32 = @max(@as(u32, 1), (steps + 3) / 4);
        if (b.used + cost > b.limit) return error.FuelExhausted;
        b.used += cost;
    }
    while (guard > 0) {
        guard -= 1;
        setPixelInt(@intCast(cx), @intCast(cy), col);
        if (cx == tx and cy == ty) break;
        const e2 = err * 2;
        if (e2 >= dy) {
            err += dy;
            cx += sx;
        }
        if (e2 <= dx) {
            err += dx;
            cy += sy;
        }
    }
}

fn drawText(text: []const u8, x: f64, y: f64, col: u8, budget: ?*Budget) RuntimeError!void {
    const len: usize = @min(text.len, 32);
    if (budget) |b| {
        if (len > 0) {
            const cost: u32 = @max(@as(u32, 1), (@as(u32, @intCast(len)) * 20 + 7) / 8);
            if (b.used + cost > b.limit) return error.FuelExhausted;
            b.used += cost;
        }
    }
    var cx: i32 = jsToInt32(x);
    const cy: i32 = jsToInt32(y);
    for (text[0..len]) |raw_ch| {
        const glyph = getFontGlyph(toUpperAscii(raw_ch));
        for (0..5) |gy| {
            const row = glyph[gy];
            for (0..4) |gx| {
                const shift: u3 = @intCast(3 - gx);
                if (((row >> shift) & 1) != 0) {
                    setPixelInt(cx + @as(i32, @intCast(gx)), cy + @as(i32, @intCast(gy)), col);
                }
            }
        }
        cx +%= 5;
    }
}

fn drawSpriteEntity(ent: *const Entity) void {
    const def = findSpriteDef(ent.sprite[0..ent.sprite_len]) orelse return;
    const bx = jsRoundToInt32(ent.x);
    const by = jsRoundToInt32(ent.y);
    const w: usize = def.width;
    const h: usize = def.height;
    const pixels = sprite_pixels[def.pixel_off .. def.pixel_off + w * h];
    for (0..h) |sy| {
        const py = by + @as(i32, @intCast(sy));
        if (py < 0 or py >= @as(i32, HEIGHT)) continue;
        const row_base: u32 = @as(u32, @intCast(py)) * WIDTH;
        for (0..w) |sx| {
            const px = bx + @as(i32, @intCast(sx));
            if (px < 0 or px >= @as(i32, WIDTH)) continue;
            const c = pixels[sy * w + sx];
            if (c != 0) fb_idx[row_base + @as(u32, @intCast(px))] = c;
        }
    }
    if (ent.say_len > 0) {
        const slen: i32 = @intCast(ent.say_len);
        const tx = @max(@as(i32, 2), @min(@as(i32, WIDTH) - slen * 5 - 4, bx));
        const ty = @max(@as(i32, 2), by - 9);
        fillRect(@floatFromInt(tx - 1), @floatFromInt(ty - 1), @floatFromInt(slen * 5 + 1), 7.0, 1, null) catch {};
        drawText(ent.say[0..ent.say_len], @floatFromInt(tx), @floatFromInt(ty), 15, null) catch {};
    }
}

fn spritesOverlap(id_a: []const u8, id_b: []const u8) bool {
    const a = findEntity(id_a) orelse return false;
    const b = findEntity(id_b) orelse return false;
    const da = findSpriteDef(a.sprite[0..a.sprite_len]) orelse return false;
    const db = findSpriteDef(b.sprite[0..b.sprite_len]) orelse return false;
    const aw: f64 = @floatFromInt(da.width);
    const ah: f64 = @floatFromInt(da.height);
    const bw: f64 = @floatFromInt(db.width);
    const bh: f64 = @floatFromInt(db.height);
    return a.x < b.x + bw and a.x + aw > b.x and a.y < b.y + bh and a.y + ah > b.y;
}

fn evalExpr(idx: u16, budget: *Budget, depth: u32) RuntimeError!Val {
    if (depth > MAX_EXPR_DEPTH) return error.ExprDepthExceeded;
    if (budget.used >= budget.limit) return error.FuelExhausted;
    budget.used += 1;

    if (idx == NONE) return .{ .tag = .v_num, .num = 0.0 };
    const node = &expr_pool[idx];
    return switch (node.kind) {
        .e_zero => .{ .tag = .v_num, .num = 0.0 },
        .e_null => .{ .tag = .v_null },
        .e_num => .{ .tag = .v_num, .num = node.num },
        .e_bool => .{ .tag = .v_bool, .b = node.aux != 0 },
        .e_str => .{
            .tag = .v_str,
            .str_ptr = str_pool[node.str1_off..].ptr,
            .str_len = node.str1_len,
        },
        .e_var => blk: {
            const name = poolStr(node.str1_off, node.str1_len);
            if (findVar(name)) |v| {
                break :blk .{
                    .tag = v.tag,
                    .num = v.num,
                    .b = v.b,
                    .str_ptr = &v.str_val,
                    .str_len = v.str_len,
                };
            }
            break :blk .{ .tag = .v_num, .num = 0.0 };
        },
        .e_score => .{ .tag = .v_num, .num = @floatFromInt(score) },
        .e_btn => .{ .tag = .v_bool, .b = (buttons & @as(u32, node.aux)) != 0 },
        .e_rand => blk: {
            const lo = jsToInt32(toNum(try evalExpr(node.c1, budget, depth + 1)));
            const hi = jsToInt32(toNum(try evalExpr(node.c2, budget, depth + 1)));
            if (hi <= lo) break :blk .{ .tag = .v_num, .num = @floatFromInt(lo) };
            const span: u64 = @intCast(@as(i64, hi) - @as(i64, lo) + 1);
            const r: u64 = @as(u64, nextRand()) % span;
            const res: i64 = @as(i64, lo) + @as(i64, @intCast(r));
            break :blk .{ .tag = .v_num, .num = @floatFromInt(res) };
        },
        .e_prop => blk: {
            const ent = findEntity(poolStr(node.str1_off, node.str1_len)) orelse break :blk .{ .tag = .v_num, .num = 0.0 };
            const val: f64 = switch (node.aux) {
                1 => ent.x,
                2 => ent.y,
                3 => ent.vx,
                4 => ent.vy,
                else => 0.0,
            };
            break :blk .{ .tag = .v_num, .num = val };
        },
        .e_overlaps => .{
            .tag = .v_bool,
            .b = spritesOverlap(poolStr(node.str1_off, node.str1_len), poolStr(node.str2_off, node.str2_len)),
        },
        .e_not => .{ .tag = .v_bool, .b = !toBool(try evalExpr(node.c1, budget, depth + 1)) },
        .e_bin => blk: {
            // Eager evaluation of both operands matches JS adapter fuel & side-effect semantics.
            const l = try evalExpr(node.c1, budget, depth + 1);
            const r = try evalExpr(node.c2, budget, depth + 1);
            const bop: BinOp = @enumFromInt(node.aux);
            break :blk switch (bop) {
                .op_add => .{ .tag = .v_num, .num = toNum(l) + toNum(r) },
                .op_sub => .{ .tag = .v_num, .num = toNum(l) - toNum(r) },
                .op_mul => .{ .tag = .v_num, .num = toNum(l) * toNum(r) },
                .op_div => .{ .tag = .v_num, .num = blk2: {
                    const rn = toNum(r);
                    break :blk2 if (rn == 0.0) 0.0 else toNum(l) / rn;
                } },
                .op_mod => .{ .tag = .v_num, .num = blk2: {
                    const rn = toNum(r);
                    break :blk2 if (rn == 0.0) 0.0 else @rem(toNum(l), rn);
                } },
                .op_eq => .{ .tag = .v_bool, .b = strictEqual(l, r) },
                .op_neq => .{ .tag = .v_bool, .b = !strictEqual(l, r) },
                .op_lt => .{ .tag = .v_bool, .b = toNum(l) < toNum(r) },
                .op_lte => .{ .tag = .v_bool, .b = toNum(l) <= toNum(r) },
                .op_gt => .{ .tag = .v_bool, .b = toNum(l) > toNum(r) },
                .op_gte => .{ .tag = .v_bool, .b = toNum(l) >= toNum(r) },
                .op_and => .{ .tag = .v_bool, .b = toBool(l) and toBool(r) },
                .op_or => .{ .tag = .v_bool, .b = toBool(l) or toBool(r) },
                .op_unknown => .{ .tag = .v_num, .num = 0.0 },
            };
        },
    };
}

inline fn evalOptNum(idx: u16, default_val: f64, budget: *Budget) RuntimeError!f64 {
    if (idx != NONE) return toNum(try evalExpr(idx, budget, 0));
    if (budget.used >= budget.limit) return error.FuelExhausted;
    budget.used += 1;
    return default_val;
}

fn execBlock(head: u16, budget: *Budget, call_depth: u32) RuntimeError!void {
    var cur = head;
    while (cur != NONE) {
        if (budget.used >= budget.limit) return error.FuelExhausted;
        budget.used += 1;
        const cmd = &cmd_pool[cur];
        cur = cmd.next;

        switch (cmd.op) {
            .op_noop => {},
            .op_unknown => return error.UnknownCommand,
            .op_set => {
                const name = poolStr(cmd.str1_off, cmd.str1_len);
                if (isDangerousKey(name)) return error.ForbiddenKey;
                if (findVar(name) == null and var_count >= MAX_VARS) return error.VarLimitExceeded;
                const val = try evalExpr(cmd.e1, budget, 0);
                try setVarValue(name, val);
            },
            .op_inc => {
                const name = poolStr(cmd.str1_off, cmd.str1_len);
                if (isDangerousKey(name)) return error.ForbiddenKey;
                const existing = findVar(name);
                if (existing == null and var_count >= MAX_VARS) return error.VarLimitExceeded;
                const cur_num: f64 = if (existing) |v| toNum(.{
                    .tag = v.tag,
                    .num = v.num,
                    .b = v.b,
                    .str_ptr = &v.str_val,
                    .str_len = v.str_len,
                }) else 0.0;
                const by = try evalOptNum(cmd.e1, 1.0, budget);
                try setVarValue(name, .{ .tag = .v_num, .num = cur_num + by });
            },
            .op_if => {
                if (toBool(try evalExpr(cmd.e1, budget, 0))) {
                    try execBlock(cmd.block1, budget, call_depth);
                } else if (cmd.block2 != NONE) {
                    try execBlock(cmd.block2, budget, call_depth);
                }
            },
            .op_repeat => {
                const raw_count = jsToInt32(toNum(try evalExpr(cmd.e1, budget, 0)));
                const clamped: u32 = if (raw_count <= 0) 0 else @min(@as(u32, @intCast(raw_count)), budget.limit);
                var i: u32 = 0;
                while (i < clamped) : (i += 1) {
                    try execBlock(cmd.block1, budget, call_depth);
                }
            },
            .op_while => {
                while (toBool(try evalExpr(cmd.e1, budget, 0))) {
                    try execBlock(cmd.block1, budget, call_depth);
                }
            },
            .op_call => {
                if (call_depth >= MAX_CALL_DEPTH) return error.CallDepthExceeded;
                const name = poolStr(cmd.str1_off, cmd.str1_len);
                if (findFunc(name)) |fn_head| {
                    try execBlock(fn_head, budget, call_depth + 1);
                }
            },
            .op_scene_bg => {
                const col_val = try evalOptNum(cmd.e1, 0.0, budget);
                const col: u8 = @intCast(@as(u32, @bitCast(jsToInt32(col_val))) & 0x0f);
                const cost: u32 = (PIXELS + 15) / 16; // 1200
                if (budget.used + cost > budget.limit) return error.FuelExhausted;
                budget.used += cost;
                bg_color = col;
                @memset(fb_idx[0..PIXELS], bg_color);
                frame_dirty = true;
            },
            .op_scene_pixel => {
                const x = try evalOptNum(cmd.e1, 0.0, budget);
                const y = try evalOptNum(cmd.e2, 0.0, budget);
                const col_val = try evalOptNum(cmd.e3, 0.0, budget);
                const col: u8 = @intCast(@as(u32, @bitCast(jsToInt32(col_val))) & 0x0f);
                setPixelInt(jsToInt32(x), jsToInt32(y), col);
            },
            .op_scene_fill_rect => {
                const x = try evalOptNum(cmd.e1, 0.0, budget);
                const y = try evalOptNum(cmd.e2, 0.0, budget);
                const w = toNum(try evalExpr(cmd.e3, budget, 0));
                const h = toNum(try evalExpr(cmd.e4, budget, 0));
                const col_val = try evalOptNum(cmd.e5, 0.0, budget);
                const col: u8 = @intCast(@as(u32, @bitCast(jsToInt32(col_val))) & 0x0f);
                try fillRect(x, y, w, h, col, budget);
            },
            .op_scene_draw_rect => {
                const x = try evalOptNum(cmd.e1, 0.0, budget);
                const y = try evalOptNum(cmd.e2, 0.0, budget);
                const w = toNum(try evalExpr(cmd.e3, budget, 0));
                const h = toNum(try evalExpr(cmd.e4, budget, 0));
                const col_val = try evalOptNum(cmd.e5, 0.0, budget);
                const col: u8 = @intCast(@as(u32, @bitCast(jsToInt32(col_val))) & 0x0f);
                try drawRect(x, y, w, h, col, budget);
            },
            .op_scene_draw_line => {
                const x0 = toNum(try evalExpr(cmd.e1, budget, 0));
                const y0 = toNum(try evalExpr(cmd.e2, budget, 0));
                const x1 = toNum(try evalExpr(cmd.e3, budget, 0));
                const y1 = toNum(try evalExpr(cmd.e4, budget, 0));
                const col_val = try evalOptNum(cmd.e5, 0.0, budget);
                const col: u8 = @intCast(@as(u32, @bitCast(jsToInt32(col_val))) & 0x0f);
                try drawLine(x0, y0, x1, y1, col, budget);
            },
            .op_scene_text => {
                const tv = if (cmd.e1 != NONE) try evalExpr(cmd.e1, budget, 0) else blk: {
                    if (budget.used >= budget.limit) return error.FuelExhausted;
                    budget.used += 1;
                    break :blk Val{ .tag = .v_str };
                };
                const x = try evalOptNum(cmd.e2, 0.0, budget);
                const y = try evalOptNum(cmd.e3, 0.0, budget);
                const col_val = try evalOptNum(cmd.e4, 1.0, budget);
                const col: u8 = @intCast(@as(u32, @bitCast(jsToInt32(col_val))) & 0x0f);
                var fmt_buf: [64]u8 = undefined;
                const txt = formatValToSlice(tv, &fmt_buf);
                try drawText(txt, x, y, col, budget);
            },
            .op_sprite_create => {
                const id = poolStr(cmd.str1_off, cmd.str1_len);
                const spr = poolStr(cmd.str2_off, cmd.str2_len);
                const kind = poolStr(cmd.str3_off, cmd.str3_len);
                const existing = findEntity(id);
                if (existing == null and entity_count >= MAX_SPRITES) return error.SpriteLimitExceeded;
                const x = try evalOptNum(cmd.e1, 0.0, budget);
                const y = try evalOptNum(cmd.e2, 0.0, budget);
                const slot = existing orelse blk: {
                    const s = &entities[entity_count];
                    entity_count += 1;
                    break :blk s;
                };
                const id_len = @min(id.len, 64);
                @memcpy(slot.id[0..id_len], id[0..id_len]);
                slot.id_len = @intCast(id_len);
                const spr_len = @min(spr.len, 64);
                @memcpy(slot.sprite[0..spr_len], spr[0..spr_len]);
                slot.sprite_len = @intCast(spr_len);
                const k_len = @min(kind.len, 64);
                @memcpy(slot.kind[0..k_len], kind[0..k_len]);
                slot.kind_len = @intCast(k_len);
                slot.x = x;
                slot.y = y;
                slot.vx = 0.0;
                slot.vy = 0.0;
                slot.say_len = 0;
            },
            .op_sprite_move => {
                const id = poolStr(cmd.str1_off, cmd.str1_len);
                if (findEntity(id)) |ent| {
                    ent.x += try evalOptNum(cmd.e1, 0.0, budget);
                    ent.y += try evalOptNum(cmd.e2, 0.0, budget);
                }
            },
            .op_sprite_set_pos => {
                const id = poolStr(cmd.str1_off, cmd.str1_len);
                if (findEntity(id)) |ent| {
                    ent.x = try evalOptNum(cmd.e1, ent.x, budget);
                    ent.y = try evalOptNum(cmd.e2, ent.y, budget);
                }
            },
            .op_sprite_set_vel => {
                const id = poolStr(cmd.str1_off, cmd.str1_len);
                if (findEntity(id)) |ent| {
                    ent.vx = try evalOptNum(cmd.e1, ent.vx, budget);
                    ent.vy = try evalOptNum(cmd.e2, ent.vy, budget);
                }
            },
            .op_sprite_say => {
                const id = poolStr(cmd.str1_off, cmd.str1_len);
                if (findEntity(id)) |ent| {
                    const tv = if (cmd.e1 != NONE) try evalExpr(cmd.e1, budget, 0) else blk: {
                        if (budget.used >= budget.limit) return error.FuelExhausted;
                        budget.used += 1;
                        break :blk Val{ .tag = .v_str };
                    };
                    var fmt_buf: [64]u8 = undefined;
                    const txt = formatValToSlice(tv, &fmt_buf);
                    const slen = @min(txt.len, 24);
                    @memcpy(ent.say[0..slen], txt[0..slen]);
                    ent.say_len = @intCast(slen);
                }
            },
            .op_sprite_clamp => {
                const id = poolStr(cmd.str1_off, cmd.str1_len);
                if (findEntity(id)) |ent| {
                    const def = findSpriteDef(ent.sprite[0..ent.sprite_len]);
                    const w: f64 = if (def) |d| @floatFromInt(d.width) else 8.0;
                    const h: f64 = if (def) |d| @floatFromInt(d.height) else 8.0;
                    ent.x = @max(0.0, @min(@as(f64, WIDTH) - w, ent.x));
                    ent.y = @max(0.0, @min(@as(f64, HEIGHT) - h, ent.y));
                }
            },
            .op_info_set_score => {
                const v = try evalOptNum(cmd.e1, 0.0, budget);
                score = jsToInt32(v);
            },
            .op_info_change_score => {
                const by = try evalOptNum(cmd.e1, 1.0, budget);
                score +%= jsToInt32(by);
            },
            .op_music_play_tone => {
                const freq = try evalOptNum(cmd.e1, 440.0, budget);
                const dur = try evalOptNum(cmd.e2, 120.0, budget);
                if (audio_count >= MAX_AUDIO_EVENTS) {
                    var i: u32 = 1;
                    while (i < MAX_AUDIO_EVENTS) : (i += 1) {
                        audio_ring[i - 1] = audio_ring[i];
                    }
                    audio_count = MAX_AUDIO_EVENTS - 1;
                }
                audio_ring[audio_count] = .{
                    .frame = frame_count,
                    ._pad = 0,
                    .freq = freq,
                    .duration_ms = dur,
                };
                audio_count += 1;
            },
        }
    }
}

fn errorToCode(err: RuntimeError) u32 {
    return switch (err) {
        error.FuelExhausted => ERR_FUEL_EXHAUSTED,
        error.ExprDepthExceeded => ERR_EXPR_DEPTH,
        error.CallDepthExceeded => ERR_CALL_DEPTH,
        error.VarLimitExceeded => ERR_VAR_LIMIT,
        error.SpriteLimitExceeded => ERR_SPRITE_LIMIT,
        error.ForbiddenKey => ERR_FORBIDDEN_KEY,
        error.UnknownCommand => ERR_UNKNOWN_CMD,
    };
}

// ---------------- Binary State Serialization Helpers ----------------

inline fn writeU16Le(dst: []u8, off: usize, v: u16) void {
    dst[off] = @intCast(v & 0xff);
    dst[off + 1] = @intCast((v >> 8) & 0xff);
}

inline fn writeU32Le(dst: []u8, off: usize, v: u32) void {
    dst[off] = @intCast(v & 0xff);
    dst[off + 1] = @intCast((v >> 8) & 0xff);
    dst[off + 2] = @intCast((v >> 16) & 0xff);
    dst[off + 3] = @intCast((v >> 24) & 0xff);
}

inline fn writeF64Le(dst: []u8, off: usize, v: f64) void {
    const bits: u64 = @bitCast(v);
    writeU32Le(dst, off, @intCast(bits & 0xFFFF_FFFF));
    writeU32Le(dst, off + 4, @intCast(bits >> 32));
}

inline fn readU16Le(src: []const u8, off: usize) u16 {
    return @as(u16, src[off]) | (@as(u16, src[off + 1]) << 8);
}

inline fn readU32Le(src: []const u8, off: usize) u32 {
    return @as(u32, src[off]) |
        (@as(u32, src[off + 1]) << 8) |
        (@as(u32, src[off + 2]) << 16) |
        (@as(u32, src[off + 3]) << 24);
}

inline fn readF64Le(src: []const u8, off: usize) f64 {
    const lo: u64 = readU32Le(src, off);
    const hi: u64 = readU32Le(src, off + 4);
    return @bitCast(lo | (hi << 32));
}

fn resetRuntimeState() void {
    var_count = 0;
    entity_count = 0;
    audio_count = 0;
    bg_color = initial_bg_color;
    buttons = 0;
    score = 0;
    rng = 0x2468_ace1;
    started = false;
    halted = false;
    frame_dirty = true;
    frame_count = 0;
    fuel_used = 0;
    last_error = ERR_NONE;
    @memset(fb_idx[0..PIXELS], 0);
    @memset(fb_rgba[0..FB_LEN], 0);
}

// ---------------- Exported Plaza ABI v1 Functions ----------------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn makecode_reset() void {
    resetRuntimeState();
}

export fn makecode_load_rom(len: u32) i32 {
    if (len == 0 or len > MAX_ROM_BYTES) {
        last_error = ERR_INVALID_ROM;
        return -@as(i32, ERR_INVALID_ROM);
    }

    // Clear AST/pool state before parsing.
    sprite_count = 0;
    sprite_pixel_used = 0;
    str_pool_used = 0;
    expr_pool_used = 0;
    cmd_pool_used = 0;
    func_count = 0;
    on_start_head = NONE;
    on_update_head = NONE;
    initial_bg_color = 15;
    rom_loaded = false;

    var parser = Parser{ .data = rom_buf[0..len] };
    parser.parseBundle() catch |err| {
        const code: u32 = switch (err) {
            error.PoolExhausted => ERR_POOL_EXHAUSTED,
            else => ERR_INVALID_ROM,
        };
        last_error = code;
        return -@as(i32, @intCast(code));
    };

    rom_loaded = true;
    resetRuntimeState();
    return 0;
}

fn runFrameInner(budget: *Budget) RuntimeError!void {
    if (!started) {
        @memset(fb_idx[0..PIXELS], bg_color);
        try execBlock(on_start_head, budget, 0);
        started = true;
    }
    try execBlock(on_update_head, budget, 0);
}

export fn makecode_run_frame(max_fuel: u32) i32 {
    if (!rom_loaded) return -@as(i32, ERR_INVALID_ROM);
    if (halted) return -@as(i32, @intCast(last_error));

    var budget = Budget{
        .used = 0,
        .limit = if (max_fuel == 0) DEFAULT_FUEL_PER_FRAME else max_fuel,
    };

    runFrameInner(&budget) catch |err| {
        const code = errorToCode(err);
        halted = true;
        last_error = code;
        fuel_used = budget.used;
        return -@as(i32, @intCast(code));
    };

    var i: u32 = 0;
    while (i < entity_count) : (i += 1) {
        entities[i].x += entities[i].vx;
        entities[i].y += entities[i].vy;
        drawSpriteEntity(&entities[i]);
    }

    fuel_used = budget.used;
    frame_count +%= 1;
    frame_dirty = true;
    return 0;
}

export fn makecode_step_instruction() i32 {
    return makecode_run_frame(DEFAULT_FUEL_PER_FRAME);
}

export fn makecode_composite_fb() void {
    const dst: [*]align(1) u32 = @ptrCast(&fb_rgba[0]);
    var i: u32 = 0;
    while (i < PIXELS) : (i += 1) {
        dst[i] = PALETTE_RGBA[fb_idx[i] & 0x0f];
    }
}

export fn makecode_set_input(mask: u32) void {
    buttons = mask & 0x3f;
}

export fn makecode_key_down(mask: u32) void {
    buttons |= (mask & 0x3f);
}

export fn makecode_key_up(mask: u32) void {
    buttons &= ~(mask & 0x3f);
}

export fn makecode_save_state() i32 {
    if (!rom_loaded) return -@as(i32, ERR_INVALID_STATE);
    var pos: usize = STATE_HEADER_LEN;

    // Header
    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    writeU32Le(&state_buf, 0, STATE_MAGIC);
    writeU32Le(&state_buf, 4, STATE_VERSION);
    writeU32Le(&state_buf, 8, bg_color);
    writeU32Le(&state_buf, 12, buttons);
    writeU32Le(&state_buf, 16, @bitCast(score));
    writeU32Le(&state_buf, 20, rng);
    writeU32Le(&state_buf, 24, frame_count);
    writeU32Le(&state_buf, 28, fuel_used);
    const flags: u32 =
        (if (started) @as(u32, 1) else 0) |
        (if (halted) @as(u32, 2) else 0) |
        (if (frame_dirty) @as(u32, 4) else 0);
    writeU32Le(&state_buf, 32, flags);
    writeU32Le(&state_buf, 36, last_error);
    writeU32Le(&state_buf, 40, var_count);
    writeU32Le(&state_buf, 44, entity_count);
    writeU32Le(&state_buf, 48, audio_count);

    // Indexed framebuffer
    if (pos + PIXELS > STATE_BUF_CAP) return -@as(i32, ERR_INVALID_STATE);
    @memcpy(state_buf[pos .. pos + PIXELS], fb_idx[0..PIXELS]);
    pos += PIXELS;

    // Variables
    var i: u32 = 0;
    while (i < var_count) : (i += 1) {
        const v = &vars[i];
        const need: usize = 1 + @as(usize, v.key_len) + 1 + switch (v.tag) {
            .v_null => 0,
            .v_num => 8,
            .v_bool => 1,
            .v_str => 2 + @as(usize, v.str_len),
        };
        if (pos + need > STATE_BUF_CAP) return -@as(i32, ERR_INVALID_STATE);
        state_buf[pos] = v.key_len;
        pos += 1;
        @memcpy(state_buf[pos .. pos + v.key_len], v.key[0..v.key_len]);
        pos += v.key_len;
        state_buf[pos] = @intFromEnum(v.tag);
        pos += 1;
        switch (v.tag) {
            .v_null => {},
            .v_num => {
                writeF64Le(&state_buf, pos, v.num);
                pos += 8;
            },
            .v_bool => {
                state_buf[pos] = if (v.b) 1 else 0;
                pos += 1;
            },
            .v_str => {
                writeU16Le(&state_buf, pos, v.str_len);
                pos += 2;
                @memcpy(state_buf[pos .. pos + v.str_len], v.str_val[0..v.str_len]);
                pos += v.str_len;
            },
        }
    }

    // Entities
    i = 0;
    while (i < entity_count) : (i += 1) {
        const e = &entities[i];
        const need: usize = 4 + @as(usize, e.id_len) + @as(usize, e.sprite_len) + @as(usize, e.kind_len) + @as(usize, e.say_len) + 32;
        if (pos + need > STATE_BUF_CAP) return -@as(i32, ERR_INVALID_STATE);
        state_buf[pos] = e.id_len;
        pos += 1;
        @memcpy(state_buf[pos .. pos + e.id_len], e.id[0..e.id_len]);
        pos += e.id_len;
        state_buf[pos] = e.sprite_len;
        pos += 1;
        @memcpy(state_buf[pos .. pos + e.sprite_len], e.sprite[0..e.sprite_len]);
        pos += e.sprite_len;
        state_buf[pos] = e.kind_len;
        pos += 1;
        @memcpy(state_buf[pos .. pos + e.kind_len], e.kind[0..e.kind_len]);
        pos += e.kind_len;
        state_buf[pos] = e.say_len;
        pos += 1;
        @memcpy(state_buf[pos .. pos + e.say_len], e.say[0..e.say_len]);
        pos += e.say_len;
        writeF64Le(&state_buf, pos, e.x);
        writeF64Le(&state_buf, pos + 8, e.y);
        writeF64Le(&state_buf, pos + 16, e.vx);
        writeF64Le(&state_buf, pos + 24, e.vy);
        pos += 32;
    }

    return @intCast(pos);
}

export fn makecode_load_state(len: u32) i32 {
    if (!rom_loaded or len < STATE_HEADER_LEN + PIXELS or len > STATE_BUF_CAP) {
        return -@as(i32, ERR_INVALID_STATE);
    }
    const magic = readU32Le(&state_buf, 0);
    const version = readU32Le(&state_buf, 4);
    if (magic != STATE_MAGIC or version != STATE_VERSION) {
        return -@as(i32, ERR_INVALID_STATE);
    }
    const next_bg: u8 = @intCast(readU32Le(&state_buf, 8) & 0x0f);
    const next_buttons: u32 = readU32Le(&state_buf, 12) & 0x3f;
    const next_score: i32 = @bitCast(readU32Le(&state_buf, 16));
    const raw_rng: u32 = readU32Le(&state_buf, 20);
    const next_rng: u32 = if (raw_rng == 0) 1 else raw_rng;
    const next_frame_count: u32 = readU32Le(&state_buf, 24);
    const next_fuel_used: u32 = readU32Le(&state_buf, 28);
    const next_flags: u32 = readU32Le(&state_buf, 32);
    const next_last_error: u32 = readU32Le(&state_buf, 36);
    const next_var_count: u32 = readU32Le(&state_buf, 40);
    const next_entity_count: u32 = readU32Le(&state_buf, 44);

    if (next_var_count > MAX_VARS or next_entity_count > MAX_SPRITES) {
        return -@as(i32, ERR_INVALID_STATE);
    }

    // Two-pass validation: validate all variable/entity lengths before mutating state.
    var pos: usize = STATE_HEADER_LEN + PIXELS;
    const limit: usize = @intCast(len);

    var i: u32 = 0;
    while (i < next_var_count) : (i += 1) {
        if (pos + 2 > limit) return -@as(i32, ERR_INVALID_STATE);
        const klen = state_buf[pos];
        pos += 1;
        if (klen > 64 or pos + klen + 1 > limit) return -@as(i32, ERR_INVALID_STATE);
        if (isDangerousKey(state_buf[pos .. pos + klen])) return -@as(i32, ERR_FORBIDDEN_KEY);
        pos += klen;
        const tag = state_buf[pos];
        pos += 1;
        switch (tag) {
            0 => {},
            1 => {
                if (pos + 8 > limit) return -@as(i32, ERR_INVALID_STATE);
                pos += 8;
            },
            2 => {
                if (pos + 1 > limit) return -@as(i32, ERR_INVALID_STATE);
                pos += 1;
            },
            3 => {
                if (pos + 2 > limit) return -@as(i32, ERR_INVALID_STATE);
                const slen = readU16Le(&state_buf, pos);
                pos += 2;
                if (slen > 256 or pos + slen > limit) return -@as(i32, ERR_INVALID_STATE);
                pos += slen;
            },
            else => return -@as(i32, ERR_INVALID_STATE),
        }
    }

    i = 0;
    while (i < next_entity_count) : (i += 1) {
        if (pos + 1 > limit) return -@as(i32, ERR_INVALID_STATE);
        const id_len = state_buf[pos];
        pos += 1;
        if (id_len > 64 or pos + id_len + 1 > limit) return -@as(i32, ERR_INVALID_STATE);
        if (isDangerousKey(state_buf[pos .. pos + id_len])) return -@as(i32, ERR_FORBIDDEN_KEY);
        pos += id_len;

        const spr_len = state_buf[pos];
        pos += 1;
        if (spr_len > 64 or pos + spr_len + 1 > limit) return -@as(i32, ERR_INVALID_STATE);
        pos += spr_len;

        const k_len = state_buf[pos];
        pos += 1;
        if (k_len > 64 or pos + k_len + 1 > limit) return -@as(i32, ERR_INVALID_STATE);
        pos += k_len;

        const say_len = state_buf[pos];
        pos += 1;
        if (say_len > 24 or pos + say_len + 32 > limit) return -@as(i32, ERR_INVALID_STATE);
        pos += say_len + 32;
    }

    if (pos != limit) return -@as(i32, ERR_INVALID_STATE);

    // Commit atomically.
    @memcpy(fb_idx[0..PIXELS], state_buf[STATE_HEADER_LEN .. STATE_HEADER_LEN + PIXELS]);
    pos = STATE_HEADER_LEN + PIXELS;

    i = 0;
    while (i < next_var_count) : (i += 1) {
        const v = &vars[i];
        v.key_len = state_buf[pos];
        pos += 1;
        @memcpy(v.key[0..v.key_len], state_buf[pos .. pos + v.key_len]);
        pos += v.key_len;
        v.tag = @enumFromInt(state_buf[pos]);
        pos += 1;
        v.num = 0.0;
        v.b = false;
        v.str_len = 0;
        switch (v.tag) {
            .v_null => {},
            .v_num => {
                v.num = readF64Le(&state_buf, pos);
                pos += 8;
            },
            .v_bool => {
                v.b = state_buf[pos] != 0;
                pos += 1;
            },
            .v_str => {
                v.str_len = readU16Le(&state_buf, pos);
                pos += 2;
                @memcpy(v.str_val[0..v.str_len], state_buf[pos .. pos + v.str_len]);
                pos += v.str_len;
            },
        }
    }

    i = 0;
    while (i < next_entity_count) : (i += 1) {
        const e = &entities[i];
        e.id_len = state_buf[pos];
        pos += 1;
        @memcpy(e.id[0..e.id_len], state_buf[pos .. pos + e.id_len]);
        pos += e.id_len;
        e.sprite_len = state_buf[pos];
        pos += 1;
        @memcpy(e.sprite[0..e.sprite_len], state_buf[pos .. pos + e.sprite_len]);
        pos += e.sprite_len;
        e.kind_len = state_buf[pos];
        pos += 1;
        @memcpy(e.kind[0..e.kind_len], state_buf[pos .. pos + e.kind_len]);
        pos += e.kind_len;
        e.say_len = state_buf[pos];
        pos += 1;
        @memcpy(e.say[0..e.say_len], state_buf[pos .. pos + e.say_len]);
        pos += e.say_len;
        e.x = readF64Le(&state_buf, pos);
        e.y = readF64Le(&state_buf, pos + 8);
        e.vx = readF64Le(&state_buf, pos + 16);
        e.vy = readF64Le(&state_buf, pos + 24);
        pos += 32;
    }

    var_count = next_var_count;
    entity_count = next_entity_count;
    bg_color = next_bg;
    buttons = next_buttons;
    score = next_score;
    rng = next_rng;
    frame_count = next_frame_count;
    fuel_used = next_fuel_used;
    started = (next_flags & 1) != 0;
    halted = (next_flags & 2) != 0;
    frame_dirty = true;
    last_error = next_last_error;
    return 0;
}

// ---------------- Buffer & Debugger Getters ----------------

export fn makecode_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba[0]);
}

export fn makecode_get_fb_len() u32 {
    return FB_LEN;
}

export fn makecode_get_fb_idx_ptr() u32 {
    return @intFromPtr(&fb_idx[0]);
}

export fn makecode_get_fb_idx_len() u32 {
    return PIXELS;
}

export fn makecode_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf[0]);
}

export fn makecode_get_rom_cap() u32 {
    return MAX_ROM_BYTES;
}

export fn makecode_get_state_ptr() u32 {
    return @intFromPtr(&state_buf[0]);
}

export fn makecode_get_state_len() u32 {
    return STATE_BUF_CAP;
}

export fn makecode_get_audio_ptr() u32 {
    return @intFromPtr(&audio_ring[0]);
}

export fn makecode_get_audio_count() u32 {
    return audio_count;
}

export fn makecode_get_pc() u32 {
    return 0;
}

export fn makecode_read_byte(offset: u32) u32 {
    if (offset >= PIXELS) return 0;
    return fb_idx[offset];
}

export fn makecode_get_score() i32 {
    return score;
}

export fn makecode_get_bg_color() u32 {
    return bg_color;
}

export fn makecode_get_buttons() u32 {
    return buttons;
}

export fn makecode_get_entity_count() u32 {
    return entity_count;
}

export fn makecode_get_var_count() u32 {
    return var_count;
}

export fn makecode_get_rng() u32 {
    return rng;
}

export fn makecode_get_frame_count() u32 {
    return frame_count;
}

export fn makecode_get_fuel_used() u32 {
    return fuel_used;
}

export fn makecode_get_flags() u32 {
    return (if (started) @as(u32, 1) else 0) |
        (if (halted) @as(u32, 2) else 0) |
        (if (frame_dirty) @as(u32, 4) else 0);
}

export fn makecode_get_last_error() u32 {
    return last_error;
}
