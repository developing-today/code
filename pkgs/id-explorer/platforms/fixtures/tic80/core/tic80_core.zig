//! Clean-room TIC-80 WASM core (Zig 0.16.0 -> wasm32-freestanding).
//! Zero imports, zero allocator, canonical Plaza ABI v1.

const std = @import("std");
const lua = @import("lua_subset");

const WIDTH: i32 = 240;
const HEIGHT: i32 = 136;
const FB_PIXELS: usize = 240 * 136;
const RAM_BYTES: usize = 96 * 1024;
const TILES_BYTES: usize = 8192;
const SPRITES_BYTES: usize = 8192;
const MAP_WIDTH: i32 = 240;
const MAP_HEIGHT: i32 = 136;
const MAP_BYTES: usize = 240 * 136;
const FLAGS_BYTES: usize = 512;
const PALETTE_BYTES: usize = 48;
const SFX_BYTES: usize = 4224;
const PMEM_SLOTS: usize = 256;
const MAX_ROM_BYTES: usize = 524_288;
const MAX_AUDIO_EVENTS: usize = 256;
const MAX_TRACE_ENTRIES: usize = 64;
const MAX_TRACE_BYTES: usize = 256;
const STATE_CAP: usize = 2 * 1024 * 1024;

const Vm = lua.Engine(.{
    .dialect = .lua53,
    .max_tokens = 65536,
    .max_ast_nodes = 24576,
    .max_node_lists = 32768,
    .max_funcs = 1024,
    .max_ast_depth = 64,
    .max_call_depth = 64,
    .max_ident_len = 256,
    .max_string_len = 16384,
    .max_strings = 8192,
    .str_arena_bytes = 1024 * 1024,
    .max_tables = 4096,
    .max_table_entries = 4096,
    .max_total_entries = 16384,
    .max_envs = 4096,
    .max_env_vars = 16384,
    .max_closures = 4096,
    .max_varargs = 4096,
    .strict_finite_math = false,
    .error_on_div_zero = false,
    .lexical_closures = true,
    .multi_return = true,
    .check_forbidden_globals = false,
});

const DEFAULT_PALETTE = [48]u8{
    0x1a, 0x1c, 0x2c, 0x5d, 0x27, 0x5d, 0xb1, 0x3e, 0x53, 0xef, 0x7d, 0x57,
    0xff, 0xcd, 0x75, 0xa7, 0xf0, 0x70, 0x38, 0xb7, 0x64, 0x25, 0x71, 0x79,
    0x29, 0x36, 0x6f, 0x3b, 0x5d, 0xc9, 0x41, 0xa6, 0xf6, 0x73, 0xef, 0xf7,
    0xf4, 0xf4, 0xf4, 0x94, 0xb0, 0xc2, 0x56, 0x6c, 0x86, 0x33, 0x3c, 0x57,
};

// Clean-room 5x7 ASCII bitmap glyphs (0x20..0x60 + 0x7B..0x7E)
const FONT_5X7 = [65][7]u8{
    .{ 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00 }, // 0x20
    .{ 0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04 }, // !
    .{ 0x0a, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00 }, // "
    .{ 0x0a, 0x1f, 0x0a, 0x0a, 0x1f, 0x0a, 0x00 }, // #
    .{ 0x04, 0x0f, 0x14, 0x0e, 0x05, 0x1e, 0x04 }, // $
    .{ 0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03 }, // %
    .{ 0x0c, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0d }, // &
    .{ 0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00 }, // '
    .{ 0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02 }, // (
    .{ 0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08 }, // )
    .{ 0x00, 0x04, 0x15, 0x0e, 0x15, 0x04, 0x00 }, // *
    .{ 0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00 }, // +
    .{ 0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08 }, // ,
    .{ 0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00 }, // -
    .{ 0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c }, // .
    .{ 0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00 }, // /
    .{ 0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e }, // 0
    .{ 0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e }, // 1
    .{ 0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f }, // 2
    .{ 0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e }, // 3
    .{ 0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02 }, // 4
    .{ 0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e }, // 5
    .{ 0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e }, // 6
    .{ 0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08 }, // 7
    .{ 0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e }, // 8
    .{ 0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c }, // 9
    .{ 0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00 }, // :
    .{ 0x00, 0x0c, 0x0c, 0x00, 0x04, 0x04, 0x08 }, // ;
    .{ 0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02 }, // <
    .{ 0x00, 0x00, 0x1f, 0x00, 0x1f, 0x00, 0x00 }, // =
    .{ 0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08 }, // >
    .{ 0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04 }, // ?
    .{ 0x0e, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0e }, // @
    .{ 0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11 }, // A
    .{ 0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e }, // B
    .{ 0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e }, // C
    .{ 0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c }, // D
    .{ 0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f }, // E
    .{ 0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10 }, // F
    .{ 0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f }, // G
    .{ 0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11 }, // H
    .{ 0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e }, // I
    .{ 0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c }, // J
    .{ 0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11 }, // K
    .{ 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f }, // L
    .{ 0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11 }, // M
    .{ 0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11 }, // N
    .{ 0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e }, // O
    .{ 0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10 }, // P
    .{ 0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d }, // Q
    .{ 0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11 }, // R
    .{ 0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e }, // S
    .{ 0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04 }, // T
    .{ 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e }, // U
    .{ 0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04 }, // V
    .{ 0x11, 0x11, 0x11, 0x15, 0x15, 0x1b, 0x11 }, // W
    .{ 0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11 }, // X
    .{ 0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04 }, // Y
    .{ 0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f }, // Z
    .{ 0x0e, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0e }, // [
    .{ 0x00, 0x10, 0x08, 0x04, 0x02, 0x01, 0x00 }, // \
    .{ 0x0e, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0e }, // ]
    .{ 0x04, 0x0a, 0x11, 0x00, 0x00, 0x00, 0x00 }, // ^
    .{ 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f }, // _
    .{ 0x08, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00 }, // `
};

const HostFn = struct {
    const CLS: u32 = lua.NativeId.HOST_BASE + 0;
    const PIX: u32 = lua.NativeId.HOST_BASE + 1;
    const RECT: u32 = lua.NativeId.HOST_BASE + 2;
    const RECTB: u32 = lua.NativeId.HOST_BASE + 3;
    const LINE: u32 = lua.NativeId.HOST_BASE + 4;
    const CIRC: u32 = lua.NativeId.HOST_BASE + 5;
    const CIRCB: u32 = lua.NativeId.HOST_BASE + 6;
    const TRI: u32 = lua.NativeId.HOST_BASE + 7;
    const TRIB: u32 = lua.NativeId.HOST_BASE + 8;
    const SPR: u32 = lua.NativeId.HOST_BASE + 9;
    const MAP: u32 = lua.NativeId.HOST_BASE + 10;
    const MGET: u32 = lua.NativeId.HOST_BASE + 11;
    const MSET: u32 = lua.NativeId.HOST_BASE + 12;
    const FGET: u32 = lua.NativeId.HOST_BASE + 13;
    const FSET: u32 = lua.NativeId.HOST_BASE + 14;
    const PRINT: u32 = lua.NativeId.HOST_BASE + 15;
    const BTN: u32 = lua.NativeId.HOST_BASE + 16;
    const BTNP: u32 = lua.NativeId.HOST_BASE + 17;
    const KEY: u32 = lua.NativeId.HOST_BASE + 18;
    const KEYP: u32 = lua.NativeId.HOST_BASE + 19;
    const CLIP: u32 = lua.NativeId.HOST_BASE + 20;
    const TIME: u32 = lua.NativeId.HOST_BASE + 21;
    const TSTAMP: u32 = lua.NativeId.HOST_BASE + 22;
    const PMEM: u32 = lua.NativeId.HOST_BASE + 23;
    const PEEK: u32 = lua.NativeId.HOST_BASE + 24;
    const POKE: u32 = lua.NativeId.HOST_BASE + 25;
    const PEEK4: u32 = lua.NativeId.HOST_BASE + 26;
    const POKE4: u32 = lua.NativeId.HOST_BASE + 27;
    const MEMCPY: u32 = lua.NativeId.HOST_BASE + 28;
    const MEMSET: u32 = lua.NativeId.HOST_BASE + 29;
    const SYNC: u32 = lua.NativeId.HOST_BASE + 30;
    const SFX: u32 = lua.NativeId.HOST_BASE + 31;
    const MUSIC: u32 = lua.NativeId.HOST_BASE + 32;
    const TRACE: u32 = lua.NativeId.HOST_BASE + 33;
    const RESET: u32 = lua.NativeId.HOST_BASE + 34;
    const EXIT: u32 = lua.NativeId.HOST_BASE + 35;
};

// 32-byte fixed audio event record (kind: 0=sfx, 1=music)
const AudioEvent = extern struct {
    kind: u32,
    a: i32, // sfx.id or music.track
    b: i32, // sfx.note or music.frame
    c: i32, // sfx.duration or music.row
    d: i32, // sfx.channel or music.loop (0/1)
    e: i32, // sfx.volume
    f: i32, // sfx.speed
    frame: u32, // sfx.frame
};

var vm: Vm = undefined;
var rom_buf: [MAX_ROM_BYTES]u8 = undefined;
var code_buf: [MAX_ROM_BYTES]u8 = undefined;
var code_len: usize = 0;

// Cart initial assets (for sync())
var cart_tiles: [TILES_BYTES]u8 = undefined;
var cart_sprites: [SPRITES_BYTES]u8 = undefined;
var cart_map: [MAP_BYTES]u8 = undefined;
var cart_flags: [FLAGS_BYTES]u8 = undefined;
var cart_palette: [PALETTE_BYTES]u8 = undefined;
var cart_sfx: [SFX_BYTES]u8 = undefined;

// Live mutable console state
var fb: [FB_PIXELS]u8 = undefined;
var prev_fb: [FB_PIXELS]u8 = undefined;
var fb_rgba: [FB_PIXELS * 4]u8 = undefined;
var ram: [RAM_BYTES]u8 = undefined;
var tiles: [TILES_BYTES]u8 = undefined;
var sprites: [SPRITES_BYTES]u8 = undefined;
var map_mem: [MAP_BYTES]u8 = undefined;
var flags_mem: [FLAGS_BYTES]u8 = undefined;
var palette: [PALETTE_BYTES]u8 = undefined;
var sfx_mem: [SFX_BYTES]u8 = undefined;
var pmem: [PMEM_SLOTS]i32 = undefined;
var buttons: u32 = 0;
var prev_buttons: u32 = 0;
var keys: [128]u8 = undefined;
var prev_keys: [128]u8 = undefined;
var clip_x: i32 = 0;
var clip_y: i32 = 0;
var clip_w: i32 = WIDTH;
var clip_h: i32 = HEIGHT;
var audio_events: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var audio_count: u32 = 0;
var trace_buf: [MAX_TRACE_ENTRIES][MAX_TRACE_BYTES]u8 = undefined;
var trace_lens: [MAX_TRACE_ENTRIES]u16 = undefined;
var trace_count: u32 = 0;
var frame_count: u32 = 0;
var halted: bool = false;
var pending_reset: bool = false;
var frame_dirty: bool = false;
var last_error: u32 = 0;
var loaded: bool = false;
var state_buf: [STATE_CAP]u8 = undefined;
var state_len: u32 = 0;

// Parser error codes (100+)
const ERR_EMPTY_CART: u32 = 100;
const ERR_ROM_TOO_LARGE: u32 = 101;
const ERR_TRUNC_HDR: u32 = 102;
const ERR_TRUNC_PAY: u32 = 103;
const ERR_CODE_ZIP: u32 = 104;
const ERR_MISSING_CODE: u32 = 105;
const ERR_UNSUP_LANG: u32 = 106;

fn argAt(args: []const lua.Value, i: usize) lua.Value {
    return if (i < args.len) args[i] else lua.Value.nil;
}

fn numOr(v: *Vm, val: lua.Value, def: f64) f64 {
    if (val.tag == .nil) return def;
    const n = v.toNum(val) catch return def;
    return if (std.math.isNan(n)) def else n;
}

fn numOrNaN(v: *Vm, val: lua.Value, def: f64) f64 {
    if (val.tag == .nil) return def;
    return v.toNum(val) catch std.math.nan(f64);
}

fn truncI32(n: f64) i32 {
    if (!std.math.isFinite(n)) return 0;
    const t = @trunc(n);
    const m = @mod(t, 4294967296.0);
    const u: u32 = @intFromFloat(m);
    return @bitCast(u);
}

const ClipBounds = struct { min_x: i32, min_y: i32, max_x: i32, max_y: i32 };

fn getClipBounds() ?ClipBounds {
    const min_x = @max(0, clip_x);
    const min_y = @max(0, clip_y);
    const max_x = @min(WIDTH - 1, clip_x + clip_w - 1);
    const max_y = @min(HEIGHT - 1, clip_y + clip_h - 1);
    if (min_x > max_x or min_y > max_y) return null;
    return .{ .min_x = min_x, .min_y = min_y, .max_x = max_x, .max_y = max_y };
}

fn putPix(x: f64, y: f64, col: i32) void {
    if (!std.math.isFinite(x) or !std.math.isFinite(y)) return;
    const ix: i64 = @intFromFloat(@floor(x));
    const iy: i64 = @intFromFloat(@floor(y));
    if (ix < clip_x or iy < clip_y or ix >= clip_x + clip_w or iy >= clip_y + clip_h) return;
    if (ix < 0 or iy < 0 or ix >= WIDTH or iy >= HEIGHT) return;
    fb[@intCast(iy * WIDTH + ix)] = @intCast(@as(u32, @bitCast(col)) & 0x0f);
}

fn getPix(x: f64, y: f64) u8 {
    if (!std.math.isFinite(x) or !std.math.isFinite(y)) return 0;
    const ix: i64 = @intFromFloat(@floor(x));
    const iy: i64 = @intFromFloat(@floor(y));
    if (ix < 0 or iy < 0 or ix >= WIDTH or iy >= HEIGHT) return 0;
    return fb[@intCast(iy * WIDTH + ix)];
}

fn drawHLine(x0: f64, x1: f64, y: f64, col: i32) void {
    if (!std.math.isFinite(x0) or !std.math.isFinite(x1) or !std.math.isFinite(y)) return;
    const b = getClipBounds() orelse return;
    const iy: i64 = @intFromFloat(@floor(y));
    if (iy < b.min_y or iy > b.max_y) return;
    const sx: i64 = @max(@as(i64, b.min_x), @as(i64, @intFromFloat(@floor(@min(x0, x1)))));
    const ex: i64 = @min(@as(i64, b.max_x), @as(i64, @intFromFloat(@floor(@max(x0, x1)))));
    if (sx > ex) return;
    const c: u8 = @intCast(@as(u32, @bitCast(col)) & 0x0f);
    const row_off: usize = @intCast(iy * WIDTH);
    var x = sx;
    while (x <= ex) : (x += 1) {
        fb[row_off + @as(usize, @intCast(x))] = c;
    }
}

fn clipSegment(x0: f64, y0: f64, x1: f64, y1: f64, b: ClipBounds) ?[4]f64 {
    const dx = x1 - x0;
    const dy = y1 - y0;
    var t0: f64 = 0.0;
    var t1: f64 = 1.0;
    const ps = [4]f64{ -dx, dx, -dy, dy };
    const qs = [4]f64{
        x0 - @as(f64, @floatFromInt(b.min_x)),
        @as(f64, @floatFromInt(b.max_x)) - x0,
        y0 - @as(f64, @floatFromInt(b.min_y)),
        @as(f64, @floatFromInt(b.max_y)) - y0,
    };
    var i: usize = 0;
    while (i < 4) : (i += 1) {
        const p = ps[i];
        const q = qs[i];
        if (p == 0.0) {
            if (q < 0.0) return null;
        } else {
            const r = q / p;
            if (p < 0.0) {
                if (r > t1) return null;
                if (r > t0) t0 = r;
            } else {
                if (r < t0) return null;
                if (r < t1) t1 = r;
            }
        }
    }
    return .{ x0 + t0 * dx, y0 + t0 * dy, x0 + t1 * dx, y0 + t1 * dy };
}

fn drawLine(x0: f64, y0: f64, x1: f64, y1: f64, col: i32) void {
    if (!std.math.isFinite(x0) or !std.math.isFinite(y0) or !std.math.isFinite(x1) or !std.math.isFinite(y1)) return;
    const b = getClipBounds() orelse return;
    var fx0 = @floor(x0);
    var fy0 = @floor(y0);
    var fx1 = @floor(x1);
    var fy1 = @floor(y1);
    const min_xf: f64 = @floatFromInt(b.min_x);
    const max_xf: f64 = @floatFromInt(b.max_x);
    const min_yf: f64 = @floatFromInt(b.min_y);
    const max_yf: f64 = @floatFromInt(b.max_y);
    const in0 = fx0 >= min_xf and fx0 <= max_xf and fy0 >= min_yf and fy0 <= max_yf;
    const in1 = fx1 >= min_xf and fx1 <= max_xf and fy1 >= min_yf and fy1 <= max_yf;
    if (!in0 or !in1) {
        const cl = clipSegment(fx0, fy0, fx1, fy1, b) orelse return;
        fx0 = @max(min_xf, @min(max_xf, @round(cl[0])));
        fy0 = @max(min_yf, @min(max_yf, @round(cl[1])));
        fx1 = @max(min_xf, @min(max_xf, @round(cl[2])));
        fy1 = @max(min_yf, @min(max_yf, @round(cl[3])));
    }
    var ix0: i32 = @intFromFloat(fx0);
    var iy0: i32 = @intFromFloat(fy0);
    const ix1: i32 = @intFromFloat(fx1);
    const iy1: i32 = @intFromFloat(fy1);
    const dx: i32 = @intCast(@abs(ix1 - ix0));
    const dy: i32 = -@as(i32, @intCast(@abs(iy1 - iy0)));
    const sx: i32 = if (ix0 < ix1) 1 else -1;
    const sy: i32 = if (iy0 < iy1) 1 else -1;
    var err: i32 = dx + dy;
    var step: i32 = 0;
    const max_steps: i32 = WIDTH + HEIGHT + 2;
    while (step < max_steps) : (step += 1) {
        putPix(@floatFromInt(ix0), @floatFromInt(iy0), col);
        if (ix0 == ix1 and iy0 == iy1) break;
        const e2 = 2 * err;
        if (e2 >= dy) {
            err += dy;
            ix0 += sx;
        }
        if (e2 <= dx) {
            err += dx;
            iy0 += sy;
        }
    }
}

fn drawRect(x: f64, y: f64, w: f64, h: f64, col: i32) void {
    if (!std.math.isFinite(x) or !std.math.isFinite(y) or !std.math.isFinite(w) or !std.math.isFinite(h)) return;
    const b = getClipBounds() orelse return;
    const ix: i64 = @intFromFloat(@floor(x));
    const iy: i64 = @intFromFloat(@floor(y));
    const iw: i64 = @intFromFloat(@floor(w));
    const ih: i64 = @intFromFloat(@floor(h));
    if (iw <= 0 or ih <= 0) return;
    const sx: i64 = @max(@as(i64, b.min_x), ix);
    const ex: i64 = @min(@as(i64, b.max_x), ix +| iw - 1);
    const sy: i64 = @max(@as(i64, b.min_y), iy);
    const ey: i64 = @min(@as(i64, b.max_y), iy +| ih - 1);
    if (sx > ex or sy > ey) return;
    const c: u8 = @intCast(@as(u32, @bitCast(col)) & 0x0f);
    var py = sy;
    while (py <= ey) : (py += 1) {
        const row_off: usize = @intCast(py * WIDTH);
        var px = sx;
        while (px <= ex) : (px += 1) {
            fb[row_off + @as(usize, @intCast(px))] = c;
        }
    }
}

fn drawRectB(x: f64, y: f64, w: f64, h: f64, col: i32) void {
    if (!std.math.isFinite(x) or !std.math.isFinite(y) or !std.math.isFinite(w) or !std.math.isFinite(h)) return;
    const b = getClipBounds() orelse return;
    const ix = @floor(x);
    const iy = @floor(y);
    const iw = @floor(w);
    const ih = @floor(h);
    if (iw <= 0 or ih <= 0) return;
    const rx = ix + iw - 1.0;
    const by = iy + ih - 1.0;
    drawHLine(ix, rx, iy, col);
    drawHLine(ix, rx, by, col);
    const sy: i64 = @max(@as(i64, b.min_y), @as(i64, @intFromFloat(iy)));
    const ey: i64 = @min(@as(i64, b.max_y), @as(i64, @intFromFloat(by)));
    const draw_left = ix >= @as(f64, @floatFromInt(b.min_x)) and ix <= @as(f64, @floatFromInt(b.max_x));
    const draw_right = rx >= @as(f64, @floatFromInt(b.min_x)) and rx <= @as(f64, @floatFromInt(b.max_x));
    var py = sy;
    while (py <= ey) : (py += 1) {
        if (draw_left) putPix(ix, @floatFromInt(py), col);
        if (draw_right) putPix(rx, @floatFromInt(py), col);
    }
}

fn drawCirc(cx: f64, cy: f64, r: f64, col: i32, filled: bool) void {
    if (!std.math.isFinite(cx) or !std.math.isFinite(cy) or !std.math.isFinite(r)) return;
    const b = getClipBounds() orelse return;
    const icx = @floor(cx);
    const icy = @floor(cy);
    const ir = @floor(r);
    if (ir < 0.0) return;
    if (icx + ir < @as(f64, @floatFromInt(b.min_x)) or icx - ir > @as(f64, @floatFromInt(b.max_x)) or
        icy + ir < @as(f64, @floatFromInt(b.min_y)) or icy - ir > @as(f64, @floatFromInt(b.max_y))) return;
    if (ir > @as(f64, @floatFromInt(@as(i32, @max(WIDTH, HEIGHT)) * 2))) {
        const r2 = ir * ir;
        var py = b.min_y;
        while (py <= b.max_y) : (py += 1) {
            const dy = @as(f64, @floatFromInt(py)) - icy;
            const rem = r2 - dy * dy;
            if (rem < 0.0) continue;
            const dx = @sqrt(rem);
            if (filled) {
                drawHLine(icx - dx, icx + dx, @floatFromInt(py), col);
            } else {
                putPix(@round(icx - dx), @floatFromInt(py), col);
                putPix(@round(icx + dx), @floatFromInt(py), col);
            }
        }
        if (!filled) {
            var px = b.min_x;
            while (px <= b.max_x) : (px += 1) {
                const dx = @as(f64, @floatFromInt(px)) - icx;
                const rem = r2 - dx * dx;
                if (rem < 0.0) continue;
                const dy = @sqrt(rem);
                putPix(@floatFromInt(px), @round(icy - dy), col);
                putPix(@floatFromInt(px), @round(icy + dy), col);
            }
        }
        return;
    }
    var x: f64 = ir;
    var y: f64 = 0.0;
    var err: f64 = 1.0 - ir;
    while (x >= y) {
        if (filled) {
            drawHLine(icx - x, icx + x, icy + y, col);
            drawHLine(icx - x, icx + x, icy - y, col);
            drawHLine(icx - y, icx + y, icy + x, col);
            drawHLine(icx - y, icx + y, icy - x, col);
        } else {
            putPix(icx + x, icy + y, col);
            putPix(icx + y, icy + x, col);
            putPix(icx - y, icy + x, col);
            putPix(icx - x, icy + y, col);
            putPix(icx - x, icy - y, col);
            putPix(icx - y, icy - x, col);
            putPix(icx + y, icy - x, col);
            putPix(icx + x, icy - y, col);
        }
        y += 1.0;
        if (err < 0.0) {
            err += 2.0 * y + 1.0;
        } else {
            x -= 1.0;
            err += 2.0 * (y - x) + 1.0;
        }
    }
}

fn drawTri(x1: f64, y1: f64, x2: f64, y2: f64, x3: f64, y3: f64, col: i32) void {
    if (!std.math.isFinite(x1) or !std.math.isFinite(y1) or !std.math.isFinite(x2) or !std.math.isFinite(y2) or !std.math.isFinite(x3) or !std.math.isFinite(y3)) return;
    const b = getClipBounds() orelse return;
    var ax = @floor(x1);
    var ay = @floor(y1);
    var bx = @floor(x2);
    var by = @floor(y2);
    var cx = @floor(x3);
    var cy = @floor(y3);
    if (ay > by) {
        std.mem.swap(f64, &ax, &bx);
        std.mem.swap(f64, &ay, &by);
    }
    if (by > cy) {
        std.mem.swap(f64, &bx, &cx);
        std.mem.swap(f64, &by, &cy);
    }
    if (ay > by) {
        std.mem.swap(f64, &ax, &bx);
        std.mem.swap(f64, &ay, &by);
    }
    if (cy < @as(f64, @floatFromInt(b.min_y)) or ay > @as(f64, @floatFromInt(b.max_y))) return;
    const total_h = cy - ay;
    if (total_h == 0.0) {
        drawHLine(@min(@min(ax, bx), cx), @max(@max(ax, bx), cx), ay, col);
        return;
    }
    const start_y: i64 = @max(@as(i64, @intFromFloat(ay)), @as(i64, b.min_y));
    const end_y: i64 = @min(@as(i64, @intFromFloat(cy)), @as(i64, b.max_y));
    var y = start_y;
    while (y <= end_y) : (y += 1) {
        const yf: f64 = @floatFromInt(y);
        const second = yf > by or by == ay;
        const seg_h = if (second) cy - by else by - ay;
        const alpha = (yf - ay) / total_h;
        const beta = if (seg_h == 0.0) 0.0 else (yf - (if (second) by else ay)) / seg_h;
        const lx = ax + (cx - ax) * alpha;
        const rx = if (second) bx + (cx - bx) * beta else ax + (bx - ax) * beta;
        drawHLine(lx, rx, yf, col);
    }
}

fn getTilePixel(id: i32, px: i32, py: i32) u8 {
    const idx: u32 = @as(u32, @bitCast(id)) & 0x1ff;
    const bank = if (idx < 256) &tiles else &sprites;
    const local_id = idx & 0xff;
    const byte_off = local_id * 32 + (@as(u32, @bitCast(py)) & 7) * 4 + ((@as(u32, @bitCast(px)) & 7) >> 1);
    const b = bank[byte_off];
    return if ((px & 1) == 0) (b & 0x0f) else ((b >> 4) & 0x0f);
}

fn drawSpr(v: *Vm, id: f64, x: f64, y: f64, colorkey: f64, scale: f64, flip: f64, rotate: f64, w: f64, h: f64) Vm.ExecError!void {
    if (!std.math.isFinite(id) or !std.math.isFinite(x) or !std.math.isFinite(y) or
        !std.math.isFinite(colorkey) or !std.math.isFinite(scale) or !std.math.isFinite(flip) or
        !std.math.isFinite(rotate) or !std.math.isFinite(w) or !std.math.isFinite(h)) return;
    const b = getClipBounds() orelse return;
    const s: i64 = @max(1, @min(8, @as(i64, @intFromFloat(@floor(scale)))));
    const tw: i64 = @max(1, @min(32, @as(i64, @intFromFloat(@floor(w)))));
    const th: i64 = @max(1, @min(32, @as(i64, @intFromFloat(@floor(h)))));
    const base_id: i32 = @intFromFloat(@floor(id));
    const ix: i64 = @intFromFloat(@floor(x));
    const iy: i64 = @intFromFloat(@floor(y));
    const ck: i32 = @intFromFloat(@floor(colorkey));
    const rot: u32 = @as(u32, @bitCast(truncI32(rotate))) & 3;
    const flp: u32 = @as(u32, @bitCast(truncI32(flip))) & 3;
    const full_w: i32 = @intCast(tw * 8);
    const full_h: i32 = @intCast(th * 8);
    const out_w: i64 = if (rot == 1 or rot == 3) full_h else full_w;
    const out_h: i64 = if (rot == 1 or rot == 3) full_w else full_h;
    const dest_min_x: i64 = @max(@as(i64, b.min_x), ix);
    const dest_max_x: i64 = @min(@as(i64, b.max_x), ix +| out_w * s - 1);
    const dest_min_y: i64 = @max(@as(i64, b.min_y), iy);
    const dest_max_y: i64 = @min(@as(i64, b.max_y), iy +| out_h * s - 1);
    if (dest_min_x > dest_max_x or dest_min_y > dest_max_y) return;
    const span_w: u32 = @intCast(dest_max_x - dest_min_x + 1);

    var sy = dest_min_y;
    while (sy <= dest_max_y) : (sy += 1) {
        try v.chargeFuel(span_w);
        const ry: i32 = @intCast(@divFloor(sy - iy, s));
        const row_off: usize = @intCast(sy * WIDTH);
        var sx = dest_min_x;
        while (sx <= dest_max_x) : (sx += 1) {
            const rx: i32 = @intCast(@divFloor(sx - ix, s));
            var fx = rx;
            var fy = ry;
            if (rot == 1) {
                fx = ry;
                fy = full_h - 1 - rx;
            } else if (rot == 2) {
                fx = full_w - 1 - rx;
                fy = full_h - 1 - ry;
            } else if (rot == 3) {
                fx = full_w - 1 - ry;
                fy = rx;
            }
            if ((flp & 1) != 0) fx = full_w - 1 - fx;
            if ((flp & 2) != 0) fy = full_h - 1 - fy;
            const tx = fx >> 3;
            const ty = fy >> 3;
            const tile_id = base_id + ty * 16 + tx;
            const col = getTilePixel(tile_id, fx & 7, fy & 7);
            if (@as(i32, col) == ck) continue;
            fb[row_off + @as(usize, @intCast(sx))] = col & 0x0f;
        }
    }
}

fn hostCall(_: ?*anyopaque, v: *Vm, nid: u32, args: []const lua.Value) Vm.ExecError!lua.MultiVal {
    switch (nid) {
        HostFn.CLS => {
            const c: u8 = @intCast(@as(u32, @bitCast(truncI32(numOr(v, argAt(args, 0), 0.0)))) & 0x0f);
            @memset(&fb, c);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PIX => {
            const x = numOrNaN(v, argAt(args, 0), 0.0);
            const y = numOrNaN(v, argAt(args, 1), 0.0);
            if (args.len < 3 or args[2].tag == .nil) {
                return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(getPix(x, y))));
            }
            putPix(x, y, truncI32(numOr(v, args[2], 0.0)));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.RECT => {
            drawRect(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 0.0), numOrNaN(v, argAt(args, 3), 0.0), truncI32(numOr(v, argAt(args, 4), 0.0)));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.RECTB => {
            drawRectB(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 0.0), numOrNaN(v, argAt(args, 3), 0.0), truncI32(numOr(v, argAt(args, 4), 0.0)));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.LINE => {
            drawLine(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 0.0), numOrNaN(v, argAt(args, 3), 0.0), truncI32(numOr(v, argAt(args, 4), 0.0)));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.CIRC => {
            drawCirc(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 0.0), truncI32(numOr(v, argAt(args, 3), 0.0)), true);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.CIRCB => {
            drawCirc(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 0.0), truncI32(numOr(v, argAt(args, 3), 0.0)), false);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.TRI => {
            drawTri(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 0.0), numOrNaN(v, argAt(args, 3), 0.0), numOrNaN(v, argAt(args, 4), 0.0), numOrNaN(v, argAt(args, 5), 0.0), truncI32(numOr(v, argAt(args, 6), 0.0)));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.TRIB => {
            const x1 = numOrNaN(v, argAt(args, 0), 0.0);
            const y1 = numOrNaN(v, argAt(args, 1), 0.0);
            const x2 = numOrNaN(v, argAt(args, 2), 0.0);
            const y2 = numOrNaN(v, argAt(args, 3), 0.0);
            const x3 = numOrNaN(v, argAt(args, 4), 0.0);
            const y3 = numOrNaN(v, argAt(args, 5), 0.0);
            const c = truncI32(numOr(v, argAt(args, 6), 0.0));
            drawLine(x1, y1, x2, y2, c);
            drawLine(x2, y2, x3, y3, c);
            drawLine(x3, y3, x1, y1, c);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.SPR => {
            try drawSpr(v, numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 0.0), numOrNaN(v, argAt(args, 3), -1.0), numOrNaN(v, argAt(args, 4), 1.0), numOrNaN(v, argAt(args, 5), 0.0), numOrNaN(v, argAt(args, 6), 0.0), numOrNaN(v, argAt(args, 7), 1.0), numOrNaN(v, argAt(args, 8), 1.0));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.MAP => {
            const b = getClipBounds() orelse return lua.MultiVal.one(lua.Value.nil);
            const r_mx = numOrNaN(v, argAt(args, 0), 0.0);
            const r_my = numOrNaN(v, argAt(args, 1), 0.0);
            const r_mw = numOrNaN(v, argAt(args, 2), 30.0);
            const r_mh = numOrNaN(v, argAt(args, 3), 17.0);
            const r_sx = numOrNaN(v, argAt(args, 4), 0.0);
            const r_sy = numOrNaN(v, argAt(args, 5), 0.0);
            const r_ck = numOrNaN(v, argAt(args, 6), -1.0);
            const r_sc = numOrNaN(v, argAt(args, 7), 1.0);
            if (!std.math.isFinite(r_mx) or !std.math.isFinite(r_my) or !std.math.isFinite(r_mw) or !std.math.isFinite(r_mh) or
                !std.math.isFinite(r_sx) or !std.math.isFinite(r_sy) or !std.math.isFinite(r_ck) or !std.math.isFinite(r_sc))
            {
                return lua.MultiVal.one(lua.Value.nil);
            }
            const s: i64 = @max(1, @min(8, @as(i64, @intFromFloat(@floor(r_sc)))));
            const ix: i64 = @intFromFloat(@floor(r_mx));
            const iy: i64 = @intFromFloat(@floor(r_my));
            const iw: i64 = @min(@as(i64, MAP_WIDTH), @max(0, @as(i64, @intFromFloat(@floor(r_mw)))));
            const ih: i64 = @min(@as(i64, MAP_HEIGHT), @max(0, @as(i64, @intFromFloat(@floor(r_mh)))));
            const ox: i64 = @intFromFloat(@floor(r_sx));
            const oy: i64 = @intFromFloat(@floor(r_sy));
            const ck: i32 = @intFromFloat(@floor(r_ck));
            const tile_px: i64 = 8 * s;
            const col_start = @max(@as(i64, 0), @max(-ix, @divFloor(@as(i64, b.min_x) - ox, tile_px)));
            const col_end = @min(iw - 1, @min(@as(i64, MAP_WIDTH - 1) - ix, @divFloor(@as(i64, b.max_x) - ox, tile_px)));
            const row_start = @max(@as(i64, 0), @max(-iy, @divFloor(@as(i64, b.min_y) - oy, tile_px)));
            const row_end = @min(ih - 1, @min(@as(i64, MAP_HEIGHT - 1) - iy, @divFloor(@as(i64, b.max_y) - oy, tile_px)));
            if (col_start > col_end or row_start > row_end) return lua.MultiVal.one(lua.Value.nil);
            var row = row_start;
            while (row <= row_end) : (row += 1) {
                const ry = iy + row;
                var col = col_start;
                while (col <= col_end) : (col += 1) {
                    try v.chargeFuel(1);
                    const rx = ix + col;
                    const tile_id = map_mem[@intCast(ry * MAP_WIDTH + rx)];
                    if (tile_id == 0 and ck == 0) continue;
                    try drawSpr(v, @floatFromInt(tile_id), @floatFromInt(ox + col * tile_px), @floatFromInt(oy + row * tile_px), @floatFromInt(ck), @floatFromInt(s), 0.0, 0.0, 1.0, 1.0);
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.MGET => {
            const ix: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const iy: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            if (ix < 0 or iy < 0 or ix >= MAP_WIDTH or iy >= MAP_HEIGHT) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(map_mem[@intCast(iy * MAP_WIDTH + ix)])));
        },
        HostFn.MSET => {
            const ix: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const iy: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            if (ix >= 0 and iy >= 0 and ix < MAP_WIDTH and iy < MAP_HEIGHT) {
                map_mem[@intCast(iy * MAP_WIDTH + ix)] = @intCast(@as(u32, @bitCast(truncI32(numOr(v, argAt(args, 2), 0.0)))) & 0xff);
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.FGET => {
            const id: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const fl: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            if (id < 0 or id >= FLAGS_BYTES or fl < 0 or fl > 7) return lua.MultiVal.one(lua.Value.fromBool(false));
            return lua.MultiVal.one(lua.Value.fromBool((flags_mem[@intCast(id)] & (@as(u8, 1) << @intCast(fl))) != 0));
        },
        HostFn.FSET => {
            const id: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const fl: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            if (id >= 0 and id < FLAGS_BYTES and fl >= 0 and fl <= 7) {
                const mask: u8 = @as(u8, 1) << @intCast(fl);
                if (argAt(args, 2).isTruthy()) flags_mem[@intCast(id)] |= mask else flags_mem[@intCast(id)] &= ~mask;
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PRINT => {
            const sid = try v.valueToStr(argAt(args, 0));
            const str = v.getStr(sid);
            const x = numOr(v, argAt(args, 1), 0.0);
            const y = numOr(v, argAt(args, 2), 0.0);
            const col = truncI32(numOr(v, argAt(args, 3), 12.0));
            const sc: i32 = @max(1, @min(8, @as(i32, @intFromFloat(@floor(numOr(v, argAt(args, 5), 1.0))))));
            var cx: i32 = @intFromFloat(@floor(x));
            const start_x = cx;
            var cy: i32 = @intFromFloat(@floor(y));
            const advance: i32 = 6 * sc;
            for (str) |ch| {
                if (ch == '\n') {
                    cx = start_x;
                    cy += 8 * sc;
                    continue;
                }
                var code: u8 = ch;
                if (code >= 'a' and code <= 'z') code -= 0x20;
                const glyph: [7]u8 = if (code >= 0x20 and code <= 0x60)
                    FONT_5X7[code - 0x20]
                else switch (code) {
                    0x7b => .{ 0x02, 0x04, 0x04, 0x08, 0x04, 0x04, 0x02 },
                    0x7c => .{ 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04 },
                    0x7d => .{ 0x08, 0x04, 0x04, 0x02, 0x04, 0x04, 0x08 },
                    0x7e => .{ 0x00, 0x08, 0x15, 0x02, 0x00, 0x00, 0x00 },
                    else => FONT_5X7[0x3f - 0x20],
                };
                var r: i32 = 0;
                while (r < 7) : (r += 1) {
                    const bits = glyph[@intCast(r)];
                    var c: i32 = 0;
                    while (c < 5) : (c += 1) {
                        if ((bits & (@as(u8, 1) << @intCast(4 - c))) != 0) {
                            var sy: i32 = 0;
                            while (sy < sc) : (sy += 1) {
                                var sx: i32 = 0;
                                while (sx < sc) : (sx += 1) {
                                    putPix(@floatFromInt(cx + c * sc + sx), @floatFromInt(cy + r * sc + sy), col);
                                }
                            }
                        }
                    }
                }
                cx += advance;
            }
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(cx - start_x)));
        },
        HostFn.BTN => {
            const b: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (b < 0 or b >= 32) return lua.MultiVal.one(lua.Value.fromBool(false));
            return lua.MultiVal.one(lua.Value.fromBool((buttons & (@as(u32, 1) << @intCast(b))) != 0));
        },
        HostFn.BTNP => {
            const b: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (b < 0 or b >= 32) return lua.MultiVal.one(lua.Value.fromBool(false));
            const mask = @as(u32, 1) << @intCast(b);
            return lua.MultiVal.one(lua.Value.fromBool((buttons & mask) != 0 and (prev_buttons & mask) == 0));
        },
        HostFn.KEY => {
            const c: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            return lua.MultiVal.one(lua.Value.fromBool(c >= 0 and c < 128 and keys[@intCast(c)] != 0));
        },
        HostFn.KEYP => {
            const c: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            return lua.MultiVal.one(lua.Value.fromBool(c >= 0 and c < 128 and keys[@intCast(c)] != 0 and prev_keys[@intCast(c)] == 0));
        },
        HostFn.CLIP => {
            if (args.len == 0 or args[0].tag == .nil) {
                clip_x = 0;
                clip_y = 0;
                clip_w = WIDTH;
                clip_h = HEIGHT;
            } else {
                const rx = numOrNaN(v, argAt(args, 0), 0.0);
                const ry = numOrNaN(v, argAt(args, 1), 0.0);
                const rw = numOrNaN(v, argAt(args, 2), @floatFromInt(WIDTH));
                const rh = numOrNaN(v, argAt(args, 3), @floatFromInt(HEIGHT));
                const nx: i64 = if (std.math.isFinite(rx)) @intFromFloat(@floor(rx)) else 0;
                const ny: i64 = if (std.math.isFinite(ry)) @intFromFloat(@floor(ry)) else 0;
                const nw: i64 = if (std.math.isFinite(rw)) @intFromFloat(@floor(rw)) else WIDTH;
                const nh: i64 = if (std.math.isFinite(rh)) @intFromFloat(@floor(rh)) else HEIGHT;
                clip_x = @intCast(@max(0, @min(@as(i64, WIDTH), nx)));
                clip_y = @intCast(@max(0, @min(@as(i64, HEIGHT), ny)));
                clip_w = @intCast(@max(0, @min(@as(i64, WIDTH - clip_x), nw)));
                clip_h = @intCast(@max(0, @min(@as(i64, HEIGHT - clip_y), nh)));
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.TIME => return lua.MultiVal.one(lua.Value.fromNum(@as(f64, @floatFromInt(frame_count)) * (1000.0 / 60.0))),
        HostFn.TSTAMP => return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(frame_count / 60))),
        HostFn.PMEM => {
            const raw_idx = numOrNaN(v, argAt(args, 0), 0.0);
            if (!std.math.isFinite(raw_idx)) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            const idx: i64 = @intFromFloat(@floor(raw_idx));
            if (idx < 0 or idx >= PMEM_SLOTS) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            const prev = pmem[@intCast(idx)];
            if (args.len >= 2 and args[1].tag != .nil) {
                pmem[@intCast(idx)] = truncI32(numOr(v, args[1], 0.0));
            }
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(prev)));
        },
        HostFn.PEEK => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            return lua.MultiVal.one(lua.Value.fromNum(if (a >= 0 and a < RAM_BYTES) @floatFromInt(ram[@intCast(a)]) else 0.0));
        },
        HostFn.POKE => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (a >= 0 and a < RAM_BYTES) ram[@intCast(a)] = @intCast(@as(u32, @bitCast(truncI32(numOr(v, argAt(args, 1), 0.0)))) & 0xff);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PEEK4 => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const ba = a >> 1;
            if (ba < 0 or ba >= RAM_BYTES) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            const b = ram[@intCast(ba)];
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(if ((a & 1) == 0) (b & 0x0f) else ((b >> 4) & 0x0f))));
        },
        HostFn.POKE4 => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const ba = a >> 1;
            if (ba >= 0 and ba < RAM_BYTES) {
                const nib: u8 = @intCast(@as(u32, @bitCast(truncI32(numOr(v, argAt(args, 1), 0.0)))) & 0x0f);
                const idx: usize = @intCast(ba);
                ram[idx] = if ((a & 1) == 0) (ram[idx] & 0xf0) | nib else (ram[idx] & 0x0f) | (nib << 4);
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.MEMCPY => {
            const d: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const s: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            const n: i64 = @max(0, @min(@as(i64, RAM_BYTES), @as(i64, @intFromFloat(@floor(numOr(v, argAt(args, 2), 0.0))))));
            if (s >= 0 and d >= 0 and s + n <= RAM_BYTES and d + n <= RAM_BYTES) {
                const su: usize = @intCast(s);
                const du: usize = @intCast(d);
                const nu: usize = @intCast(n);
                if (du < su) {
                    var i: usize = 0;
                    while (i < nu) : (i += 1) ram[du + i] = ram[su + i];
                } else if (du > su) {
                    var i: usize = nu;
                    while (i > 0) {
                        i -= 1;
                        ram[du + i] = ram[su + i];
                    }
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.MEMSET => {
            const d: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const val: u8 = @intCast(@as(u32, @bitCast(truncI32(numOr(v, argAt(args, 1), 0.0)))) & 0xff);
            const n: i64 = @max(0, @min(@as(i64, RAM_BYTES), @as(i64, @intFromFloat(@floor(numOr(v, argAt(args, 2), 0.0))))));
            if (d >= 0 and d + n <= RAM_BYTES) {
                @memset(ram[@intCast(d) .. @intCast(d + n)], val);
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.SYNC => {
            const m: u32 = @bitCast(truncI32(numOr(v, argAt(args, 0), 0.0)));
            if (m == 0 or (m & 1) != 0) @memcpy(&tiles, &cart_tiles);
            if (m == 0 or (m & 2) != 0) @memcpy(&sprites, &cart_sprites);
            if (m == 0 or (m & 4) != 0) @memcpy(&map_mem, &cart_map);
            if (m == 0 or (m & 16) != 0) @memcpy(&palette, &cart_palette);
            if (m == 0 or (m & 32) != 0) @memcpy(&flags_mem, &cart_flags);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.SFX => {
            if (audio_count >= MAX_AUDIO_EVENTS) {
                var i: usize = 1;
                while (i < MAX_AUDIO_EVENTS) : (i += 1) audio_events[i - 1] = audio_events[i];
                audio_count = MAX_AUDIO_EVENTS - 1;
            }
            audio_events[audio_count] = .{
                .kind = 0,
                .a = truncI32(numOr(v, argAt(args, 0), -1.0)),
                .b = truncI32(numOr(v, argAt(args, 1), -1.0)),
                .c = truncI32(numOr(v, argAt(args, 2), -1.0)),
                .d = truncI32(numOr(v, argAt(args, 3), 0.0)),
                .e = truncI32(numOr(v, argAt(args, 4), 15.0)),
                .f = truncI32(numOr(v, argAt(args, 5), 0.0)),
                .frame = frame_count,
            };
            audio_count += 1;
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.MUSIC => {
            if (audio_count >= MAX_AUDIO_EVENTS) {
                var i: usize = 1;
                while (i < MAX_AUDIO_EVENTS) : (i += 1) audio_events[i - 1] = audio_events[i];
                audio_count = MAX_AUDIO_EVENTS - 1;
            }
            const lp = if (args.len >= 4) args[3].isTruthy() else true;
            audio_events[audio_count] = .{
                .kind = 1,
                .a = truncI32(numOr(v, argAt(args, 0), -1.0)),
                .b = truncI32(numOr(v, argAt(args, 1), -1.0)),
                .c = truncI32(numOr(v, argAt(args, 2), -1.0)),
                .d = if (lp) 1 else 0,
                .e = 0,
                .f = 0,
                .frame = frame_count,
            };
            audio_count += 1;
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.TRACE => {
            const sid = if (args.len > 0 and args[0].tag != .nil) try v.valueToStr(args[0]) else 0;
            const s = v.getStr(sid);
            const take = @min(s.len, MAX_TRACE_BYTES);
            if (trace_count >= MAX_TRACE_ENTRIES) {
                var i: usize = 1;
                while (i < MAX_TRACE_ENTRIES) : (i += 1) {
                    trace_buf[i - 1] = trace_buf[i];
                    trace_lens[i - 1] = trace_lens[i];
                }
                trace_count = MAX_TRACE_ENTRIES - 1;
            }
            @memcpy(trace_buf[trace_count][0..take], s[0..take]);
            trace_lens[trace_count] = @intCast(take);
            trace_count += 1;
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.RESET => {
            pending_reset = true;
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.EXIT => {
            halted = true;
            return lua.MultiVal.one(lua.Value.nil);
        },
        else => return lua.MultiVal.one(lua.Value.nil),
    }
}

fn registerTicBuiltins() Vm.ExecError!void {
    try vm.registerSharedStdlib();
    try vm.setGlobal("cls", lua.Value.fromNative(HostFn.CLS));
    try vm.setGlobal("pix", lua.Value.fromNative(HostFn.PIX));
    try vm.setGlobal("rect", lua.Value.fromNative(HostFn.RECT));
    try vm.setGlobal("rectb", lua.Value.fromNative(HostFn.RECTB));
    try vm.setGlobal("line", lua.Value.fromNative(HostFn.LINE));
    try vm.setGlobal("circ", lua.Value.fromNative(HostFn.CIRC));
    try vm.setGlobal("circb", lua.Value.fromNative(HostFn.CIRCB));
    try vm.setGlobal("tri", lua.Value.fromNative(HostFn.TRI));
    try vm.setGlobal("trib", lua.Value.fromNative(HostFn.TRIB));
    try vm.setGlobal("spr", lua.Value.fromNative(HostFn.SPR));
    try vm.setGlobal("map", lua.Value.fromNative(HostFn.MAP));
    try vm.setGlobal("mget", lua.Value.fromNative(HostFn.MGET));
    try vm.setGlobal("mset", lua.Value.fromNative(HostFn.MSET));
    try vm.setGlobal("fget", lua.Value.fromNative(HostFn.FGET));
    try vm.setGlobal("fset", lua.Value.fromNative(HostFn.FSET));
    try vm.setGlobal("print", lua.Value.fromNative(HostFn.PRINT));
    try vm.setGlobal("btn", lua.Value.fromNative(HostFn.BTN));
    try vm.setGlobal("btnp", lua.Value.fromNative(HostFn.BTNP));
    try vm.setGlobal("key", lua.Value.fromNative(HostFn.KEY));
    try vm.setGlobal("keyp", lua.Value.fromNative(HostFn.KEYP));
    try vm.setGlobal("clip", lua.Value.fromNative(HostFn.CLIP));
    try vm.setGlobal("time", lua.Value.fromNative(HostFn.TIME));
    try vm.setGlobal("tstamp", lua.Value.fromNative(HostFn.TSTAMP));
    try vm.setGlobal("pmem", lua.Value.fromNative(HostFn.PMEM));
    try vm.setGlobal("peek", lua.Value.fromNative(HostFn.PEEK));
    try vm.setGlobal("poke", lua.Value.fromNative(HostFn.POKE));
    try vm.setGlobal("peek4", lua.Value.fromNative(HostFn.PEEK4));
    try vm.setGlobal("poke4", lua.Value.fromNative(HostFn.POKE4));
    try vm.setGlobal("memcpy", lua.Value.fromNative(HostFn.MEMCPY));
    try vm.setGlobal("memset", lua.Value.fromNative(HostFn.MEMSET));
    try vm.setGlobal("sync", lua.Value.fromNative(HostFn.SYNC));
    try vm.setGlobal("sfx", lua.Value.fromNative(HostFn.SFX));
    try vm.setGlobal("music", lua.Value.fromNative(HostFn.MUSIC));
    try vm.setGlobal("trace", lua.Value.fromNative(HostFn.TRACE));
    try vm.setGlobal("reset", lua.Value.fromNative(HostFn.RESET));
    try vm.setGlobal("exit", lua.Value.fromNative(HostFn.EXIT));
    vm.snapshotInitialGlobals();
}

// ---------- Binary .tic Parser & Script-Lang Directive Scanner ----------

fn checkScriptLangLua(src: []const u8) bool {
    var i: usize = 0;
    const n = src.len;
    var at_line_start = true;
    while (i < n) {
        const c = src[i];
        if (at_line_start) {
            // Skip leading spaces, tabs, CR, NUL
            while (i < n and (src[i] == ' ' or src[i] == '\t' or src[i] == '\r' or src[i] == 0)) : (i += 1) {}
            if (i >= n) break;
            if (src[i] == '\n') {
                i += 1;
                continue;
            }
            // Check directive prefix: --, //, ;+, #
            var p = i;
            var is_comment = false;
            if (p + 1 < n and src[p] == '-' and src[p + 1] == '-') {
                // Check long comment --[=[
                if (p + 2 < n and src[p + 2] == '[') {
                    var q = p + 3;
                    while (q < n and src[q] == '=') : (q += 1) {}
                    if (q < n and src[q] == '[') {
                        const eqs = q - (p + 3);
                        i = skipLongBracket(src, q + 1, eqs);
                        at_line_start = false;
                        continue;
                    }
                }
                p += 2;
                is_comment = true;
            } else if (p + 1 < n and src[p] == '/' and src[p + 1] == '/') {
                p += 2;
                is_comment = true;
            } else if (src[p] == ';') {
                while (p < n and src[p] == ';') : (p += 1) {}
                is_comment = true;
            } else if (src[p] == '#') {
                p += 1;
                is_comment = true;
            }
            if (is_comment) {
                while (p < n and (src[p] == ' ' or src[p] == '\t')) : (p += 1) {}
                if (p + 7 <= n and std.ascii.eqlIgnoreCase(src[p .. p + 7], "script:")) {
                    p += 7;
                    while (p < n and (src[p] == ' ' or src[p] == '\t')) : (p += 1) {}
                    const lstart = p;
                    while (p < n and ((src[p] >= 'a' and src[p] <= 'z') or (src[p] >= 'A' and src[p] <= 'Z') or (src[p] >= '0' and src[p] <= '9') or src[p] == '_' or src[p] == '-')) : (p += 1) {}
                    if (p > lstart and !std.ascii.eqlIgnoreCase(src[lstart..p], "lua")) {
                        return false;
                    }
                }
                while (i < n and src[i] != '\n') : (i += 1) {}
                if (i < n) i += 1;
                at_line_start = true;
                continue;
            }
            at_line_start = false;
            continue;
        }
        if (c == '\n') {
            at_line_start = true;
            i += 1;
            continue;
        }
        if (c == '"' or c == '\'') {
            const q = c;
            i += 1;
            while (i < n) {
                if (src[i] == '\\') {
                    i += 2;
                    continue;
                }
                if (src[i] == '\n') {
                    at_line_start = true;
                    i += 1;
                    break;
                }
                if (src[i] == q) {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if (c == '[') {
            var q = i + 1;
            while (q < n and src[q] == '=') : (q += 1) {}
            if (q < n and src[q] == '[') {
                const eqs = q - (i + 1);
                i = skipLongBracket(src, q + 1, eqs);
                continue;
            }
        }
        if (c == '-' and i + 1 < n and src[i + 1] == '-') {
            i += 2;
            if (i < n and src[i] == '[') {
                var q = i + 1;
                while (q < n and src[q] == '=') : (q += 1) {}
                if (q < n and src[q] == '[') {
                    const eqs = q - (i + 1);
                    i = skipLongBracket(src, q + 1, eqs);
                    continue;
                }
            }
            while (i < n and src[i] != '\n') : (i += 1) {}
            continue;
        }
        i += 1;
    }
    return true;
}

fn skipLongBracket(src: []const u8, start: usize, eqs: usize) usize {
    var p = start;
    while (p < src.len) : (p += 1) {
        if (src[p] == ']') {
            var q = p + 1;
            var matched: usize = 0;
            while (q < src.len and matched < eqs and src[q] == '=') : ({
                q += 1;
                matched += 1;
            }) {}
            if (matched == eqs and q < src.len and src[q] == ']') return q + 1;
        }
    }
    return src.len;
}

// ---------- Exported Canonical Plaza ABI v1 ----------

pub export fn plaza_abi_version() u32 {
    return 1;
}

pub export fn tic80_reset() void {
    @memset(&fb, 0);
    @memset(&prev_fb, 0);
    @memset(&fb_rgba, 0);
    @memset(&ram, 0);
    @memset(&cart_tiles, 0);
    @memset(&cart_sprites, 0);
    @memset(&cart_map, 0);
    @memset(&cart_flags, 0);
    @memcpy(&cart_palette, &DEFAULT_PALETTE);
    @memset(&cart_sfx, 0);
    @memset(&tiles, 0);
    @memset(&sprites, 0);
    @memset(&map_mem, 0);
    @memset(&flags_mem, 0);
    @memcpy(&palette, &DEFAULT_PALETTE);
    @memset(&sfx_mem, 0);
    @memset(&pmem, 0);
    buttons = 0;
    prev_buttons = 0;
    @memset(&keys, 0);
    @memset(&prev_keys, 0);
    clip_x = 0;
    clip_y = 0;
    clip_w = WIDTH;
    clip_h = HEIGHT;
    audio_count = 0;
    trace_count = 0;
    frame_count = 0;
    halted = false;
    pending_reset = false;
    frame_dirty = false;
    last_error = 0;
    loaded = false;
    vm.init();
}

pub export fn tic80_load_rom(len: u32, rng_seed: u32, preserve_pmem: u32) u32 {
    if (len == 0) {
        last_error = ERR_EMPTY_CART;
        return ERR_EMPTY_CART;
    }
    if (len > MAX_ROM_BYTES) {
        last_error = ERR_ROM_TOO_LARGE;
        return ERR_ROM_TOO_LARGE;
    }

    const raw = rom_buf[0..len];
    @memset(&cart_tiles, 0);
    @memset(&cart_sprites, 0);
    @memset(&cart_map, 0);
    @memset(&cart_flags, 0);
    @memcpy(&cart_palette, &DEFAULT_PALETTE);
    @memset(&cart_sfx, 0);

    // First pass: validate chunks & find bank code offsets
    var bank_has_code = [_]bool{false} ** 8;
    var has_any_code = false;
    var off: usize = 0;
    while (off < len) {
        if (off + 4 > len) {
            last_error = ERR_TRUNC_HDR;
            return ERR_TRUNC_HDR;
        }
        const b0 = raw[off];
        const bank: usize = (b0 >> 5) & 7;
        const ctype: u8 = b0 & 31;
        const csize: usize = @as(usize, raw[off + 1]) | (@as(usize, raw[off + 2]) << 8);
        off += 4;
        if (off + csize > len) {
            last_error = ERR_TRUNC_PAY;
            return ERR_TRUNC_PAY;
        }
        const payload = raw[off .. off + csize];
        off += csize;

        if (ctype == 16) {
            last_error = ERR_CODE_ZIP;
            return ERR_CODE_ZIP;
        }
        if (ctype == 5) {
            bank_has_code[bank] = true;
            has_any_code = true;
        } else if (bank == 0) {
            switch (ctype) {
                1 => @memcpy(cart_tiles[0..@min(csize, TILES_BYTES)], payload[0..@min(csize, TILES_BYTES)]),
                2 => @memcpy(cart_sprites[0..@min(csize, SPRITES_BYTES)], payload[0..@min(csize, SPRITES_BYTES)]),
                4 => @memcpy(cart_map[0..@min(csize, MAP_BYTES)], payload[0..@min(csize, MAP_BYTES)]),
                6 => @memcpy(cart_flags[0..@min(csize, FLAGS_BYTES)], payload[0..@min(csize, FLAGS_BYTES)]),
                9 => @memcpy(cart_sfx[0..@min(csize, SFX_BYTES)], payload[0..@min(csize, SFX_BYTES)]),
                12 => {
                    if (csize >= 3) {
                        @memcpy(cart_palette[0..@min(csize, PALETTE_BYTES)], payload[0..@min(csize, PALETTE_BYTES)]);
                    }
                },
                else => {},
            }
        }
    }

    if (!has_any_code) {
        last_error = ERR_MISSING_CODE;
        return ERR_MISSING_CODE;
    }

    // Assemble CODE chunks by bank ascending 0..7, joined with '\n'
    code_len = 0;
    var first_bank = true;
    var bk: usize = 0;
    while (bk < 8) : (bk += 1) {
        if (!bank_has_code[bk]) continue;
        if (!first_bank and code_len < MAX_ROM_BYTES) {
            code_buf[code_len] = '\n';
            code_len += 1;
        }
        first_bank = false;
        var p: usize = 0;
        while (p < len) {
            const b0 = raw[p];
            const bank: usize = (b0 >> 5) & 7;
            const ctype: u8 = b0 & 31;
            const csize: usize = @as(usize, raw[p + 1]) | (@as(usize, raw[p + 2]) << 8);
            p += 4;
            if (ctype == 5 and bank == bk) {
                const take = @min(csize, MAX_ROM_BYTES - code_len);
                @memcpy(code_buf[code_len .. code_len + take], raw[p .. p + take]);
                code_len += take;
            }
            p += csize;
        }
    }
    while (code_len > 0 and code_buf[code_len - 1] == 0) : (code_len -= 1) {}

    if (!checkScriptLangLua(code_buf[0..code_len])) {
        last_error = ERR_UNSUP_LANG;
        return ERR_UNSUP_LANG;
    }

    // Reset console state (preserving pmem if requested)
    @memset(&fb, 0);
    @memset(&prev_fb, 0);
    @memset(&ram, 0);
    @memcpy(&tiles, &cart_tiles);
    @memcpy(&sprites, &cart_sprites);
    @memcpy(&map_mem, &cart_map);
    @memcpy(&flags_mem, &cart_flags);
    @memcpy(&palette, &cart_palette);
    @memcpy(&sfx_mem, &cart_sfx);
    if (preserve_pmem == 0) @memset(&pmem, 0);
    buttons = 0;
    prev_buttons = 0;
    @memset(&keys, 0);
    @memset(&prev_keys, 0);
    clip_x = 0;
    clip_y = 0;
    clip_w = WIDTH;
    clip_h = HEIGHT;
    audio_count = 0;
    trace_count = 0;
    frame_count = 0;
    halted = false;
    pending_reset = false;
    frame_dirty = true;
    last_error = 0;

    vm.init();
    vm.rng_state = if (rng_seed != 0) rng_seed else 0x12345678;
    vm.use_mulberry32 = true;
    vm.max_fuel = 250_000;
    vm.setHost(null, &hostCall);

    registerTicBuiltins() catch |e| {
        const code = @intFromEnum(Vm.errToCode(e));
        last_error = code;
        return code;
    };

    vm.parse(code_buf[0..code_len]) catch |e| {
        const code = @intFromEnum(Vm.errToCode(e));
        last_error = code;
        return code;
    };

    vm.fuel_used = 0;
    _ = vm.runChunk() catch |e| {
        const code = @intFromEnum(Vm.errToCode(e));
        last_error = code;
        halted = true;
        return code;
    };

    loaded = true;
    return 0;
}

pub export fn tic80_run_frame(max_fuel: u32) u32 {
    if (!loaded or halted) return 0;
    @memcpy(&prev_fb, &fb);
    vm.max_fuel = if (max_fuel > 0) max_fuel else 250_000;
    vm.fuel_used = 0;
    vm.gcStrings();

    const tic_fn = vm.getGlobal("TIC");
    if (tic_fn.tag == .func) {
        _ = vm.callValue(tic_fn, &[_]lua.Value{}) catch |e| {
            halted = true;
            last_error = @intFromEnum(Vm.errToCode(e));
            return last_error;
        };
    }
    frame_count += 1;
    prev_buttons = buttons;
    @memcpy(&prev_keys, &keys);
    frame_dirty = !std.mem.eql(u8, &fb, &prev_fb);
    return 0;
}

pub export fn tic80_step(max_fuel: u32) u32 {
    return tic80_run_frame(max_fuel);
}

pub export fn tic80_set_buttons(mask: u32) void {
    buttons = mask;
}
pub export fn tic80_set_input(mask: u32) void {
    tic80_set_buttons(mask);
}
pub export fn tic80_set_key(code: u32, pressed: u32) void {
    if (code < 128) keys[code] = if (pressed != 0) 1 else 0;
}
pub export fn tic80_clear_keys() void {
    @memset(&keys, 0);
}

pub export fn tic80_render_rgba() void {
    var i: usize = 0;
    while (i < FB_PIXELS) : (i += 1) {
        const ci: usize = @as(usize, fb[i] & 0x0f) * 3;
        const o = i * 4;
        fb_rgba[o] = palette[ci];
        fb_rgba[o + 1] = palette[ci + 1];
        fb_rgba[o + 2] = palette[ci + 2];
        fb_rgba[o + 3] = 255;
    }
}

pub export fn tic80_save_state() u32 {
    if (!loaded) return 0;
    // Header: "TIC8" (4) + buttons(4) + prev_buttons(4) + rng(4) + frame_count(4) + clip x,y,w,h (16) + halted(1) + audio_count(2) + trace_count(1) = 40
    const fixed_sz = 40 + FB_PIXELS + RAM_BYTES + PMEM_SLOTS * 4 + PALETTE_BYTES + TILES_BYTES + SPRITES_BYTES + MAP_BYTES + FLAGS_BYTES + SFX_BYTES + 128 + 128;
    if (fixed_sz + audio_count * 32 + trace_count * (2 + MAX_TRACE_BYTES) > STATE_CAP) return 0;
    @memcpy(state_buf[0..4], "TIC8");
    std.mem.writeInt(u32, state_buf[4..8], buttons, .little);
    std.mem.writeInt(u32, state_buf[8..12], prev_buttons, .little);
    std.mem.writeInt(u32, state_buf[12..16], vm.rng_state, .little);
    std.mem.writeInt(u32, state_buf[16..20], frame_count, .little);
    std.mem.writeInt(i32, state_buf[20..24], clip_x, .little);
    std.mem.writeInt(i32, state_buf[24..28], clip_y, .little);
    std.mem.writeInt(i32, state_buf[28..32], clip_w, .little);
    std.mem.writeInt(i32, state_buf[32..36], clip_h, .little);
    state_buf[36] = if (halted) 1 else 0;
    std.mem.writeInt(u16, state_buf[37..39], @intCast(audio_count), .little);
    state_buf[39] = @intCast(trace_count);
    var pos: usize = 40;

    @memcpy(state_buf[pos .. pos + FB_PIXELS], &fb);
    pos += FB_PIXELS;
    @memcpy(state_buf[pos .. pos + RAM_BYTES], &ram);
    pos += RAM_BYTES;
    const pmem_bytes = std.mem.sliceAsBytes(&pmem);
    @memcpy(state_buf[pos .. pos + pmem_bytes.len], pmem_bytes);
    pos += pmem_bytes.len;
    @memcpy(state_buf[pos .. pos + PALETTE_BYTES], &palette);
    pos += PALETTE_BYTES;
    @memcpy(state_buf[pos .. pos + TILES_BYTES], &tiles);
    pos += TILES_BYTES;
    @memcpy(state_buf[pos .. pos + SPRITES_BYTES], &sprites);
    pos += SPRITES_BYTES;
    @memcpy(state_buf[pos .. pos + MAP_BYTES], &map_mem);
    pos += MAP_BYTES;
    @memcpy(state_buf[pos .. pos + FLAGS_BYTES], &flags_mem);
    pos += FLAGS_BYTES;
    @memcpy(state_buf[pos .. pos + SFX_BYTES], &sfx_mem);
    pos += SFX_BYTES;
    @memcpy(state_buf[pos .. pos + 128], &keys);
    pos += 128;
    @memcpy(state_buf[pos .. pos + 128], &prev_keys);
    pos += 128;

    const aud_bytes = std.mem.sliceAsBytes(audio_events[0..audio_count]);
    @memcpy(state_buf[pos .. pos + aud_bytes.len], aud_bytes);
    pos += aud_bytes.len;

    var ti: u32 = 0;
    while (ti < trace_count) : (ti += 1) {
        const tl = trace_lens[ti];
        std.mem.writeInt(u16, state_buf[pos..][0..2], tl, .little);
        pos += 2;
        @memcpy(state_buf[pos .. pos + tl], trace_buf[ti][0..tl]);
        pos += tl;
    }

    const vm_len = vm.serializeVmState(state_buf[pos..]) orelse return 0;
    pos += vm_len;
    state_len = @intCast(pos);
    return state_len;
}

pub export fn tic80_load_state(len: u32) u32 {
    const fixed_sz = 40 + FB_PIXELS + RAM_BYTES + PMEM_SLOTS * 4 + PALETTE_BYTES + TILES_BYTES + SPRITES_BYTES + MAP_BYTES + FLAGS_BYTES + SFX_BYTES + 128 + 128;
    if (!loaded or len < fixed_sz or len > STATE_CAP) return 1;
    if (!std.mem.eql(u8, state_buf[0..4], "TIC8")) return 1;
    const n_btn = std.mem.readInt(u32, state_buf[4..8], .little);
    const n_pbtn = std.mem.readInt(u32, state_buf[8..12], .little);
    const n_rng = std.mem.readInt(u32, state_buf[12..16], .little);
    const n_fc = std.mem.readInt(u32, state_buf[16..20], .little);
    const n_cx = std.mem.readInt(i32, state_buf[20..24], .little);
    const n_cy = std.mem.readInt(i32, state_buf[24..28], .little);
    const n_cw = std.mem.readInt(i32, state_buf[28..32], .little);
    const n_ch = std.mem.readInt(i32, state_buf[32..36], .little);
    const n_halt = state_buf[36] != 0;
    const n_ac = std.mem.readInt(u16, state_buf[37..39], .little);
    const n_tc = state_buf[39];
    if (n_ac > MAX_AUDIO_EVENTS or n_tc > MAX_TRACE_ENTRIES) return 1;

    var pos: usize = fixed_sz;
    const aud_sz = @as(usize, n_ac) * 32;
    if (aud_sz > len - pos) return 1;
    const aud_off = pos;
    pos += aud_sz;

    const tr_off = pos;
    var ti: u32 = 0;
    while (ti < n_tc) : (ti += 1) {
        if (len - pos < 2) return 1;
        const tl = std.mem.readInt(u16, state_buf[pos..][0..2], .little);
        if (tl > MAX_TRACE_BYTES or @as(usize, tl) + 2 > len - pos) return 1;
        pos += 2 + @as(usize, tl);
    }

    // Validate & deserialize VM state first (100% atomic: validateVmState runs before any mutation!)
    if (!vm.validateVmState(state_buf[pos..len])) return 1;
    if (!vm.deserializeVmState(state_buf[pos..len])) return 1;

    // Commit hardware buffers
    var p: usize = 40;
    @memcpy(&fb, state_buf[p .. p + FB_PIXELS]);
    p += FB_PIXELS;
    @memcpy(&ram, state_buf[p .. p + RAM_BYTES]);
    p += RAM_BYTES;
    const pmem_bytes = std.mem.sliceAsBytes(&pmem);
    @memcpy(pmem_bytes, state_buf[p .. p + pmem_bytes.len]);
    p += pmem_bytes.len;
    @memcpy(&palette, state_buf[p .. p + PALETTE_BYTES]);
    p += PALETTE_BYTES;
    @memcpy(&tiles, state_buf[p .. p + TILES_BYTES]);
    p += TILES_BYTES;
    @memcpy(&sprites, state_buf[p .. p + SPRITES_BYTES]);
    p += SPRITES_BYTES;
    @memcpy(&map_mem, state_buf[p .. p + MAP_BYTES]);
    p += MAP_BYTES;
    @memcpy(&flags_mem, state_buf[p .. p + FLAGS_BYTES]);
    p += FLAGS_BYTES;
    @memcpy(&sfx_mem, state_buf[p .. p + SFX_BYTES]);
    p += SFX_BYTES;
    @memcpy(&keys, state_buf[p .. p + 128]);
    p += 128;
    @memcpy(&prev_keys, state_buf[p .. p + 128]);

    if (n_ac > 0) {
        const dst = std.mem.sliceAsBytes(audio_events[0..n_ac]);
        @memcpy(dst, state_buf[aud_off .. aud_off + aud_sz]);
    }
    audio_count = n_ac;

    var tp = tr_off;
    ti = 0;
    while (ti < n_tc) : (ti += 1) {
        const tl = std.mem.readInt(u16, state_buf[tp..][0..2], .little);
        tp += 2;
        @memcpy(trace_buf[ti][0..tl], state_buf[tp .. tp + tl]);
        trace_lens[ti] = tl;
        tp += tl;
    }
    trace_count = n_tc;

    buttons = n_btn;
    prev_buttons = n_pbtn;
    vm.rng_state = n_rng;
    frame_count = n_fc;
    clip_x = n_cx;
    clip_y = n_cy;
    clip_w = n_cw;
    clip_h = n_ch;
    halted = n_halt;
    pending_reset = false;
    frame_dirty = !std.mem.eql(u8, &fb, &prev_fb);
    @memcpy(&prev_fb, &fb);
    last_error = 0;
    return 0;
}

pub export fn tic80_get_fb_ptr() u32 { return @intFromPtr(&fb_rgba); }
pub export fn tic80_get_fb_len() u32 { return FB_PIXELS * 4; }
pub export fn tic80_get_rom_ptr() u32 { return @intFromPtr(&rom_buf); }
pub export fn tic80_get_rom_cap() u32 { return MAX_ROM_BYTES; }
pub export fn tic80_get_ram_ptr() u32 { return @intFromPtr(&ram); }
pub export fn tic80_get_ram_len() u32 { return RAM_BYTES; }
pub export fn tic80_get_pmem_ptr() u32 { return @intFromPtr(&pmem); }
pub export fn tic80_get_palette_ptr() u32 { return @intFromPtr(&palette); }
pub export fn tic80_get_audio_ptr() u32 { return @intFromPtr(&audio_events); }
pub export fn tic80_get_audio_count() u32 { return audio_count; }
pub export fn tic80_get_trace_ptr(idx: u32) u32 { return if (idx < trace_count) @intFromPtr(&trace_buf[idx]) else 0; }
pub export fn tic80_get_trace_len(idx: u32) u32 { return if (idx < trace_count) trace_lens[idx] else 0; }
pub export fn tic80_get_trace_count() u32 { return trace_count; }
pub export fn tic80_get_state_ptr() u32 { return @intFromPtr(&state_buf); }
pub export fn tic80_get_state_len() u32 { return state_len; }
pub export fn tic80_get_state_cap() u32 { return STATE_CAP; }
pub export fn tic80_get_pc() u32 { return 0; }
pub export fn tic80_get_frame_count() u32 { return frame_count; }
pub export fn tic80_get_fuel_used() u32 { return vm.fuel_used; }
pub export fn tic80_get_buttons() u32 { return buttons; }
pub export fn tic80_get_clip_x() i32 { return clip_x; }
pub export fn tic80_get_clip_y() i32 { return clip_y; }
pub export fn tic80_get_clip_w() i32 { return clip_w; }
pub export fn tic80_get_clip_h() i32 { return clip_h; }
pub export fn tic80_get_func_count() u32 { return vm.func_count; }
pub export fn tic80_get_halted() u32 { return if (halted) 1 else 0; }
pub export fn tic80_get_pending_reset() u32 { return if (pending_reset) 1 else 0; }
pub export fn tic80_get_frame_dirty() u32 { return if (frame_dirty) 1 else 0; }
pub export fn tic80_get_last_error() u32 { return last_error; }
pub export fn tic80_read_byte(offset: u32) u32 { return if (offset < RAM_BYTES) ram[offset] else 0; }
