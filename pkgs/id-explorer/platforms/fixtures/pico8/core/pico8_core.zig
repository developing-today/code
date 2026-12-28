//! Clean-room PICO-8 WASM core (Zig 0.16.0 -> wasm32-freestanding).
//! Zero imports, zero allocator, canonical Plaza ABI v1.

const std = @import("std");
const lua = @import("lua_subset");

const WIDTH: i32 = 128;
const HEIGHT: i32 = 128;
const FB_PIXELS: usize = 128 * 128;
const RAM_BYTES: usize = 32 * 1024;
const SPRITES_BYTES: usize = 128 * 128;
const FLAGS_BYTES: usize = 256;
const MAP_WIDTH: i32 = 128;
const MAP_HEIGHT: i32 = 64;
const MAP_BYTES: usize = 128 * 64;
const CARTDATA_SLOTS: usize = 64;
const MAX_ROM_BYTES: usize = 262_144;
const MAX_AUDIO_EVENTS: usize = 256;
const MAX_TRACE_ENTRIES: usize = 64;
const MAX_TRACE_BYTES: usize = 256;
const STATE_CAP: usize = 2 * 1024 * 1024;

const Vm = lua.Engine(.{
    .dialect = .pico8,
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

const PICO8_PALETTE = [48]u8{
    0x00, 0x00, 0x00, 0x1d, 0x2b, 0x53, 0x7e, 0x25, 0x53, 0x00, 0x87, 0x51,
    0xab, 0x52, 0x36, 0x5f, 0x57, 0x4f, 0xc2, 0xc3, 0xc7, 0xff, 0xf1, 0xe8,
    0xff, 0x00, 0x4d, 0xff, 0xa3, 0x00, 0xff, 0xec, 0x27, 0x00, 0xe4, 0x36,
    0x29, 0xad, 0xff, 0x83, 0x76, 0x9c, 0xff, 0x77, 0xa8, 0xff, 0xcc, 0xaa,
};

// Clean-room 3x5 ASCII bitmap font (0x20..0x60 + 0x7B..0x7E)
const FONT_3X5 = [65][5]u8{
    .{ 0, 0, 0, 0, 0 }, // 0x20
    .{ 2, 2, 2, 0, 2 }, // !
    .{ 5, 5, 0, 0, 0 }, // "
    .{ 5, 7, 5, 7, 5 }, // #
    .{ 3, 6, 2, 3, 6 }, // $
    .{ 5, 1, 2, 4, 5 }, // %
    .{ 2, 5, 2, 5, 3 }, // &
    .{ 2, 2, 0, 0, 0 }, // '
    .{ 1, 2, 2, 2, 1 }, // (
    .{ 4, 2, 2, 2, 4 }, // )
    .{ 0, 5, 2, 5, 0 }, // *
    .{ 0, 2, 7, 2, 0 }, // +
    .{ 0, 0, 0, 2, 4 }, // ,
    .{ 0, 0, 7, 0, 0 }, // -
    .{ 0, 0, 0, 0, 2 }, // .
    .{ 1, 1, 2, 4, 4 }, // /
    .{ 7, 5, 5, 5, 7 }, // 0
    .{ 2, 6, 2, 2, 7 }, // 1
    .{ 7, 1, 7, 4, 7 }, // 2
    .{ 7, 1, 3, 1, 7 }, // 3
    .{ 5, 5, 7, 1, 1 }, // 4
    .{ 7, 4, 7, 1, 7 }, // 5
    .{ 7, 4, 7, 5, 7 }, // 6
    .{ 7, 1, 1, 2, 2 }, // 7
    .{ 7, 5, 7, 5, 7 }, // 8
    .{ 7, 5, 7, 1, 7 }, // 9
    .{ 0, 2, 0, 2, 0 }, // :
    .{ 0, 2, 0, 2, 4 }, // ;
    .{ 1, 2, 4, 2, 1 }, // <
    .{ 0, 7, 0, 7, 0 }, // =
    .{ 4, 2, 1, 2, 4 }, // >
    .{ 7, 1, 3, 0, 2 }, // ?
    .{ 7, 5, 7, 4, 7 }, // @
    .{ 2, 5, 7, 5, 5 }, // A
    .{ 6, 5, 6, 5, 6 }, // B
    .{ 7, 4, 4, 4, 7 }, // C
    .{ 6, 5, 5, 5, 6 }, // D
    .{ 7, 4, 6, 4, 7 }, // E
    .{ 7, 4, 6, 4, 4 }, // F
    .{ 7, 4, 5, 5, 7 }, // G
    .{ 5, 5, 7, 5, 5 }, // H
    .{ 7, 2, 2, 2, 7 }, // I
    .{ 1, 1, 1, 5, 7 }, // J
    .{ 5, 5, 6, 5, 5 }, // K
    .{ 4, 4, 4, 4, 7 }, // L
    .{ 5, 7, 7, 5, 5 }, // M
    .{ 5, 7, 7, 7, 5 }, // N
    .{ 7, 5, 5, 5, 7 }, // O
    .{ 7, 5, 7, 4, 4 }, // P
    .{ 7, 5, 5, 7, 1 }, // Q
    .{ 6, 5, 6, 5, 5 }, // R
    .{ 7, 4, 7, 1, 7 }, // S
    .{ 7, 2, 2, 2, 2 }, // T
    .{ 5, 5, 5, 5, 7 }, // U
    .{ 5, 5, 5, 5, 2 }, // V
    .{ 5, 5, 7, 7, 5 }, // W
    .{ 5, 5, 2, 5, 5 }, // X
    .{ 5, 5, 2, 2, 2 }, // Y
    .{ 7, 1, 2, 4, 7 }, // Z
    .{ 6, 4, 4, 4, 6 }, // [
    .{ 4, 4, 2, 1, 1 }, // \
    .{ 3, 1, 1, 1, 3 }, // ]
    .{ 2, 5, 0, 0, 0 }, // ^
    .{ 0, 0, 0, 0, 7 }, // _
    .{ 4, 2, 0, 0, 0 }, // `
};

const HostFn = struct {
    const CLS: u32 = lua.NativeId.HOST_BASE + 0;
    const COLOR: u32 = lua.NativeId.HOST_BASE + 1;
    const CAMERA: u32 = lua.NativeId.HOST_BASE + 2;
    const CLIP: u32 = lua.NativeId.HOST_BASE + 3;
    const PAL: u32 = lua.NativeId.HOST_BASE + 4;
    const PALT: u32 = lua.NativeId.HOST_BASE + 5;
    const PSET: u32 = lua.NativeId.HOST_BASE + 6;
    const PGET: u32 = lua.NativeId.HOST_BASE + 7;
    const LINE: u32 = lua.NativeId.HOST_BASE + 8;
    const RECT: u32 = lua.NativeId.HOST_BASE + 9;
    const RECTFILL: u32 = lua.NativeId.HOST_BASE + 10;
    const CIRC: u32 = lua.NativeId.HOST_BASE + 11;
    const CIRCFILL: u32 = lua.NativeId.HOST_BASE + 12;
    const OVAL: u32 = lua.NativeId.HOST_BASE + 13;
    const OVALFILL: u32 = lua.NativeId.HOST_BASE + 14;
    const SPR: u32 = lua.NativeId.HOST_BASE + 15;
    const SGET: u32 = lua.NativeId.HOST_BASE + 16;
    const SSET: u32 = lua.NativeId.HOST_BASE + 17;
    const FGET: u32 = lua.NativeId.HOST_BASE + 18;
    const FSET: u32 = lua.NativeId.HOST_BASE + 19;
    const MGET: u32 = lua.NativeId.HOST_BASE + 20;
    const MSET: u32 = lua.NativeId.HOST_BASE + 21;
    const MAP: u32 = lua.NativeId.HOST_BASE + 22;
    const PRINT: u32 = lua.NativeId.HOST_BASE + 23;
    const BTN: u32 = lua.NativeId.HOST_BASE + 24;
    const BTNP: u32 = lua.NativeId.HOST_BASE + 25;
    const CARTDATA: u32 = lua.NativeId.HOST_BASE + 26;
    const DGET: u32 = lua.NativeId.HOST_BASE + 27;
    const DSET: u32 = lua.NativeId.HOST_BASE + 28;
    const TIME: u32 = lua.NativeId.HOST_BASE + 29;
    const PEEK: u32 = lua.NativeId.HOST_BASE + 30;
    const POKE: u32 = lua.NativeId.HOST_BASE + 31;
    const PEEK2: u32 = lua.NativeId.HOST_BASE + 32;
    const POKE2: u32 = lua.NativeId.HOST_BASE + 33;
    const PEEK4: u32 = lua.NativeId.HOST_BASE + 34;
    const POKE4: u32 = lua.NativeId.HOST_BASE + 35;
    const MEMCPY: u32 = lua.NativeId.HOST_BASE + 36;
    const MEMSET: u32 = lua.NativeId.HOST_BASE + 37;
    const SFX: u32 = lua.NativeId.HOST_BASE + 38;
    const MUSIC: u32 = lua.NativeId.HOST_BASE + 39;
    const PRINTH: u32 = lua.NativeId.HOST_BASE + 40;
    const TOSTR_HEX: u32 = lua.NativeId.HOST_BASE + 41;
};

// 24-byte fixed audio event record (kind: 0=sfx, 1=music)
const AudioEvent = extern struct {
    kind: u32,
    n: i32,
    channel: i32,
    offset: i32,
    length: i32,
    frame: u32,
};

var vm: Vm = undefined;
var rom_buf: [MAX_ROM_BYTES]u8 = undefined;
var code_buf: [MAX_ROM_BYTES]u8 = undefined;
var code_len: usize = 0;

var fb: [FB_PIXELS]u8 = undefined;
var prev_fb: [FB_PIXELS]u8 = undefined;
var fb_rgba: [FB_PIXELS * 4]u8 = undefined;
var ram: [RAM_BYTES]u8 = undefined;
var sprites: [SPRITES_BYTES]u8 = undefined;
var flags_mem: [FLAGS_BYTES]u8 = undefined;
var map_mem: [MAP_BYTES]u8 = undefined;
var cartdata: [CARTDATA_SLOTS]i32 = undefined;
var cartdata_name: [64]u8 = undefined;
var cartdata_name_len: i32 = -1; // -1 = null
var draw_pal: [16]u8 = undefined;
var screen_pal: [16]u8 = undefined;
var palt_mask: u16 = 1;
var draw_color: u8 = 6;
var cam_x: i32 = 0;
var cam_y: i32 = 0;
var cursor_x: i32 = 0;
var cursor_y: i32 = 0;
var clip_x: i32 = 0;
var clip_y: i32 = 0;
var clip_w: i32 = WIDTH;
var clip_h: i32 = HEIGHT;
var target_hz: u32 = 30;
var buttons: u32 = 0;
var prev_buttons: u32 = 0;
var audio_events: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var audio_count: u32 = 0;
var trace_buf: [MAX_TRACE_ENTRIES][MAX_TRACE_BYTES]u8 = undefined;
var trace_lens: [MAX_TRACE_ENTRIES]u16 = undefined;
var trace_count: u32 = 0;
var frame_count: u32 = 0;
var halted: bool = false;
var frame_dirty: bool = false;
var last_error: u32 = 0;
var loaded: bool = false;
var state_buf: [STATE_CAP]u8 = undefined;
var state_len: u32 = 0;

// Parser error codes (100+)
const ERR_EMPTY_CART: u32 = 100;
const ERR_ROM_TOO_LARGE: u32 = 101;
const ERR_INVALID_HEADER: u32 = 102;
const ERR_MALFORMED_SECTION: u32 = 103;
const ERR_UNSUP_MULTICART: u32 = 104;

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

fn pickCol(v: *Vm, val: lua.Value) u8 {
    if (val.tag != .nil) {
        const n = numOr(v, val, @floatFromInt(draw_color));
        draw_color = @intCast(@as(u32, @bitCast(truncI32(@floor(n)))) & 0x0f);
    }
    return draw_color;
}

fn setScreenPix(sx: i64, sy: i64, col: u8) void {
    if (sx < clip_x or sy < clip_y or sx >= clip_x + clip_w or sy >= clip_y + clip_h) return;
    if (sx < 0 or sy < 0 or sx >= WIDTH or sy >= HEIGHT) return;
    fb[@intCast(sy * WIDTH + sx)] = draw_pal[col & 0x0f] & 0x0f;
}

fn setRawPix(x: f64, y: f64, col: u8) void {
    if (!std.math.isFinite(x) or !std.math.isFinite(y)) return;
    const sx: i64 = @as(i64, @intFromFloat(@floor(x))) - cam_x;
    const sy: i64 = @as(i64, @intFromFloat(@floor(y))) - cam_y;
    setScreenPix(sx, sy, col);
}

fn drawHLineScreen(x0: f64, x1: f64, sy: f64, col: u8) void {
    if (!std.math.isFinite(x0) or !std.math.isFinite(x1) or !std.math.isFinite(sy)) return;
    const b = getClipBounds() orelse return;
    const iy: i64 = @intFromFloat(@floor(sy));
    if (iy < b.min_y or iy > b.max_y) return;
    const sx: i64 = @max(@as(i64, b.min_x), @as(i64, @intFromFloat(@floor(@min(x0, x1)))));
    const ex: i64 = @min(@as(i64, b.max_x), @as(i64, @intFromFloat(@floor(@max(x0, x1)))));
    if (sx > ex) return;
    const mapped = draw_pal[col & 0x0f] & 0x0f;
    const row_off: usize = @intCast(iy * WIDTH);
    var x = sx;
    while (x <= ex) : (x += 1) {
        fb[row_off + @as(usize, @intCast(x))] = mapped;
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

fn drawLine(x0: f64, y0: f64, x1: f64, y1: f64, col: u8) void {
    if (!std.math.isFinite(x0) or !std.math.isFinite(y0) or !std.math.isFinite(x1) or !std.math.isFinite(y1)) return;
    const b = getClipBounds() orelse return;
    var fx0 = @floor(x0) - @as(f64, @floatFromInt(cam_x));
    var fy0 = @floor(y0) - @as(f64, @floatFromInt(cam_y));
    var fx1 = @floor(x1) - @as(f64, @floatFromInt(cam_x));
    var fy1 = @floor(y1) - @as(f64, @floatFromInt(cam_y));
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
        setScreenPix(ix0, iy0, col);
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

fn drawCirc(cx: f64, cy: f64, r: f64, col: u8, filled: bool) void {
    if (!std.math.isFinite(cx) or !std.math.isFinite(cy) or !std.math.isFinite(r)) return;
    const b = getClipBounds() orelse return;
    const icx = @floor(cx) - @as(f64, @floatFromInt(cam_x));
    const icy = @floor(cy) - @as(f64, @floatFromInt(cam_y));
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
                drawHLineScreen(icx - dx, icx + dx, @floatFromInt(py), col);
            } else {
                setScreenPix(@intFromFloat(@round(icx - dx)), py, col);
                setScreenPix(@intFromFloat(@round(icx + dx)), py, col);
            }
        }
        if (!filled) {
            var px = b.min_x;
            while (px <= b.max_x) : (px += 1) {
                const dx = @as(f64, @floatFromInt(px)) - icx;
                const rem = r2 - dx * dx;
                if (rem < 0.0) continue;
                const dy = @sqrt(rem);
                setScreenPix(px, @intFromFloat(@round(icy - dy)), col);
                setScreenPix(px, @intFromFloat(@round(icy + dy)), col);
            }
        }
        return;
    }
    var x: f64 = ir;
    var y: f64 = 0.0;
    var err: f64 = 1.0 - ir;
    while (x >= y) {
        if (filled) {
            drawHLineScreen(icx - x, icx + x, icy + y, col);
            drawHLineScreen(icx - x, icx + x, icy - y, col);
            drawHLineScreen(icx - y, icx + y, icy + x, col);
            drawHLineScreen(icx - y, icx + y, icy - x, col);
        } else {
            setScreenPix(@intFromFloat(icx + x), @intFromFloat(icy + y), col);
            setScreenPix(@intFromFloat(icx + y), @intFromFloat(icy + x), col);
            setScreenPix(@intFromFloat(icx - y), @intFromFloat(icy + x), col);
            setScreenPix(@intFromFloat(icx - x), @intFromFloat(icy + y), col);
            setScreenPix(@intFromFloat(icx - x), @intFromFloat(icy - y), col);
            setScreenPix(@intFromFloat(icx - y), @intFromFloat(icy - x), col);
            setScreenPix(@intFromFloat(icx + y), @intFromFloat(icy - x), col);
            setScreenPix(@intFromFloat(icx + x), @intFromFloat(icy - y), col);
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

// Clean-room midpoint ellipse rasterizer with dual-center odd/even symmetry & O(W+H) huge-axis clip
fn rasterizeEllipse(x0: f64, y0: f64, x1: f64, y1: f64, filled: bool, col: u8, b: ClipBounds) void {
    if (!std.math.isFinite(x0) or !std.math.isFinite(y0) or !std.math.isFinite(x1) or !std.math.isFinite(y1)) return;
    const lx = @floor(@min(x0, x1));
    const rx_edge = @floor(@max(x0, x1));
    const ty = @floor(@min(y0, y1));
    const by = @floor(@max(y0, y1));

    if (rx_edge < @as(f64, @floatFromInt(b.min_x)) or lx > @as(f64, @floatFromInt(b.max_x)) or
        by < @as(f64, @floatFromInt(b.min_y)) or ty > @as(f64, @floatFromInt(b.max_y))) return;

    const w = rx_edge - lx;
    const h = by - ty;
    if (w == 0.0 and h == 0.0) {
        setScreenPix(@intFromFloat(lx), @intFromFloat(ty), col);
        return;
    }
    if (h == 0.0) {
        drawHLineScreen(lx, rx_edge, ty, col);
        return;
    }
    if (w == 0.0) {
        const sy: i64 = @max(@as(i64, @intFromFloat(ty)), @as(i64, b.min_y));
        const ey: i64 = @min(@as(i64, @intFromFloat(by)), @as(i64, b.max_y));
        const lxi: i64 = @intFromFloat(lx);
        var y = sy;
        while (y <= ey) : (y += 1) setScreenPix(lxi, y, col);
        return;
    }

    const a = @floor(w / 2.0);
    const b_rad = @floor(h / 2.0);
    const max_axis: f64 = @floatFromInt(@as(i32, @max(WIDTH, HEIGHT)) * 2);
    if (a > max_axis or b_rad > max_axis) {
        const cx = (lx + rx_edge) / 2.0;
        const cy = (ty + by) / 2.0;
        const rx = @max(0.5, w / 2.0);
        const ry = @max(0.5, h / 2.0);
        const sy: i64 = @max(@as(i64, @intFromFloat(ty)), @as(i64, b.min_y));
        const ey: i64 = @min(@as(i64, @intFromFloat(by)), @as(i64, b.max_y));
        var y = sy;
        while (y <= ey) : (y += 1) {
            const ny = (@as(f64, @floatFromInt(y)) - cy) / ry;
            const t = 1.0 - ny * ny;
            if (t < 0.0) continue;
            const hw = rx * @sqrt(t);
            if (filled) {
                drawHLineScreen(cx - hw, cx + hw, @floatFromInt(y), col);
            } else {
                setScreenPix(@intFromFloat(@round(cx - hw)), y, col);
                setScreenPix(@intFromFloat(@round(cx + hw)), y, col);
            }
        }
        if (!filled) {
            const sx: i64 = @max(@as(i64, @intFromFloat(lx)), @as(i64, b.min_x));
            const ex: i64 = @min(@as(i64, @intFromFloat(rx_edge)), @as(i64, b.max_x));
            var x = sx;
            while (x <= ex) : (x += 1) {
                const nx = (@as(f64, @floatFromInt(x)) - cx) / rx;
                const t = 1.0 - nx * nx;
                if (t < 0.0) continue;
                const hh = ry * @sqrt(t);
                setScreenPix(x, @intFromFloat(@round(cy - hh)), col);
                setScreenPix(x, @intFromFloat(@round(cy + hh)), col);
            }
        }
        return;
    }

    const cx0 = lx + a;
    const cx1 = rx_edge - a;
    const cy0 = ty + b_rad;
    const cy1 = by - b_rad;
    const a2 = a * a;
    const b2 = b_rad * b_rad;

    var x: f64 = 0.0;
    var y: f64 = b_rad;
    var d1: f64 = b2 - a2 * b_rad + 0.25 * a2;
    var dx: f64 = 0.0;
    var dy: f64 = 2.0 * a2 * y;

    while (dx < dy) {
        plotEllipseSpan(cx0, cx1, cy0, cy1, x, y, filled, col);
        if (d1 < 0.0) {
            x += 1.0;
            dx += 2.0 * b2;
            d1 += dx + b2;
        } else {
            x += 1.0;
            y -= 1.0;
            dx += 2.0 * b2;
            dy -= 2.0 * a2;
            d1 += dx - dy + b2;
        }
    }

    var d2: f64 = b2 * (x + 0.5) * (x + 0.5) + a2 * (y - 1.0) * (y - 1.0) - a2 * b2;
    while (y >= 0.0) {
        plotEllipseSpan(cx0, cx1, cy0, cy1, x, y, filled, col);
        if (d2 > 0.0) {
            y -= 1.0;
            dy -= 2.0 * a2;
            d2 += a2 - dy;
        } else {
            y -= 1.0;
            x += 1.0;
            dx += 2.0 * b2;
            dy -= 2.0 * a2;
            d2 += dx - dy + a2;
        }
    }
}

fn plotEllipseSpan(cx0: f64, cx1: f64, cy0: f64, cy1: f64, x: f64, y: f64, filled: bool, col: u8) void {
    if (filled) {
        drawHLineScreen(cx0 - x, cx1 + x, cy0 - y, col);
        if (cy1 + y != cy0 - y) drawHLineScreen(cx0 - x, cx1 + x, cy1 + y, col);
    } else {
        setScreenPix(@intFromFloat(cx1 + x), @intFromFloat(cy0 - y), col);
        setScreenPix(@intFromFloat(cx0 - x), @intFromFloat(cy0 - y), col);
        setScreenPix(@intFromFloat(cx1 + x), @intFromFloat(cy1 + y), col);
        setScreenPix(@intFromFloat(cx0 - x), @intFromFloat(cy1 + y), col);
    }
}

fn drawSpr(n: f64, x: f64, y: f64, w: f64, h: f64, flip_x: bool, flip_y: bool) void {
    if (!std.math.isFinite(n) or !std.math.isFinite(x) or !std.math.isFinite(y) or !std.math.isFinite(w) or !std.math.isFinite(h)) return;
    const id: i64 = @intFromFloat(@floor(n));
    const pw: i64 = @max(0, @min(@as(i64, WIDTH), @as(i64, @intFromFloat(@floor(w * 8.0)))));
    const ph: i64 = @max(0, @min(@as(i64, HEIGHT), @as(i64, @intFromFloat(@floor(h * 8.0)))));
    const sx0: i64 = @mod(id, 16) * 8;
    const sy0: i64 = @divFloor(id, 16) * 8;
    const ix = @floor(x);
    const iy = @floor(y);
    var py: i64 = 0;
    while (py < ph) : (py += 1) {
        var px: i64 = 0;
        while (px < pw) : (px += 1) {
            const src_x = sx0 + (if (flip_x) pw - 1 - px else px);
            const src_y = sy0 + (if (flip_y) ph - 1 - py else py);
            if (src_x < 0 or src_y < 0 or src_x >= 128 or src_y >= 128) continue;
            const col = sprites[@intCast(src_y * 128 + src_x)] & 0x0f;
            if ((palt_mask & (@as(u16, 1) << @intCast(col))) != 0) continue;
            setRawPix(ix + @as(f64, @floatFromInt(px)), iy + @as(f64, @floatFromInt(py)), col);
        }
    }
}

fn hostCall(_: ?*anyopaque, v: *Vm, nid: u32, args: []const lua.Value) Vm.ExecError!lua.MultiVal {
    switch (nid) {
        HostFn.TOSTR_HEX => {
            if (args.len >= 2 and ((args[1].tag == .boolean and args[1].asBool()) or (args[1].tag == .number and args[1].asNum() == 1.0))) {
                const u: u32 = @bitCast(truncI32(numOr(v, argAt(args, 0), 0.0)));
                var buf: [16]u8 = undefined;
                const s = std.fmt.bufPrint(&buf, "0x{x:0>8}", .{u}) catch "0x00000000";
                return lua.MultiVal.one(lua.Value.fromStr(try v.internStr(s, false)));
            }
            return lua.MultiVal.one(lua.Value.fromStr(try v.valueToStr(argAt(args, 0))));
        },
        HostFn.CLS => {
            const c: u8 = @intCast(@as(u32, @bitCast(truncI32(numOr(v, argAt(args, 0), 0.0)))) & 0x0f);
            @memset(&fb, c);
            cursor_x = 0;
            cursor_y = 0;
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.COLOR => {
            const prev = draw_color;
            draw_color = @intCast(@as(u32, @bitCast(truncI32(numOr(v, argAt(args, 0), 6.0)))) & 0x0f);
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(prev)));
        },
        HostFn.CAMERA => {
            const px = cam_x;
            const py = cam_y;
            cam_x = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            cam_y = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            var mv = lua.MultiVal{ .len = 2 };
            mv.vals[0] = lua.Value.fromNum(@floatFromInt(px));
            mv.vals[1] = lua.Value.fromNum(@floatFromInt(py));
            return mv;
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
        HostFn.PAL => {
            if (args.len == 0 or args[0].tag == .nil) {
                var i: u8 = 0;
                while (i < 16) : (i += 1) {
                    draw_pal[i] = i;
                    screen_pal[i] = i;
                }
                palt_mask = 1;
                return lua.MultiVal.one(lua.Value.nil);
            }
            const c0: u8 = @intCast(@as(u32, @bitCast(truncI32(@floor(numOr(v, args[0], 0.0))))) & 0x0f);
            const c1: u8 = if (args.len >= 2 and args[1].tag != .nil)
                @intCast(@as(u32, @bitCast(truncI32(@floor(numOr(v, args[1], @floatFromInt(c0)))))) & 0x0f)
            else
                c0;
            const mode = truncI32(@floor(numOr(v, argAt(args, 2), 0.0)));
            if (mode == 1) {
                const prev = screen_pal[c0];
                screen_pal[c0] = c1;
                return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(prev)));
            }
            const prev = draw_pal[c0];
            draw_pal[c0] = c1;
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(prev)));
        },
        HostFn.PALT => {
            if (args.len == 0 or args[0].tag == .nil) {
                palt_mask = 1;
                return lua.MultiVal.one(lua.Value.nil);
            }
            if (args.len < 2 or args[1].tag == .nil) {
                palt_mask = @truncate(@as(u32, @bitCast(truncI32(numOr(v, args[0], 1.0)))));
                return lua.MultiVal.one(lua.Value.nil);
            }
            const col: u4 = @intCast(@as(u32, @bitCast(truncI32(@floor(numOr(v, args[0], 0.0))))) & 0x0f);
            if (args[1].isTruthy()) palt_mask |= (@as(u16, 1) << col) else palt_mask &= ~(@as(u16, 1) << col);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PSET => {
            setRawPix(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), pickCol(v, argAt(args, 2)));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PGET => {
            const x = numOrNaN(v, argAt(args, 0), 0.0);
            const y = numOrNaN(v, argAt(args, 1), 0.0);
            if (!std.math.isFinite(x) or !std.math.isFinite(y)) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            const ix: i64 = @as(i64, @intFromFloat(@floor(x))) - cam_x;
            const iy: i64 = @as(i64, @intFromFloat(@floor(y))) - cam_y;
            if (ix < 0 or iy < 0 or ix >= WIDTH or iy >= HEIGHT) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(fb[@intCast(iy * WIDTH + ix)])));
        },
        HostFn.LINE => {
            drawLine(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 0.0), numOrNaN(v, argAt(args, 3), 0.0), pickCol(v, argAt(args, 4)));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.RECT => {
            const c = pickCol(v, argAt(args, 4));
            const nx0 = numOrNaN(v, argAt(args, 0), 0.0);
            const ny0 = numOrNaN(v, argAt(args, 1), 0.0);
            const nx1 = numOrNaN(v, argAt(args, 2), 0.0);
            const ny1 = numOrNaN(v, argAt(args, 3), 0.0);
            if (std.math.isFinite(nx0) and std.math.isFinite(ny0) and std.math.isFinite(nx1) and std.math.isFinite(ny1)) {
                if (getClipBounds()) |b| {
                    const lx = @floor(@min(nx0, nx1)) - @as(f64, @floatFromInt(cam_x));
                    const rx = @floor(@max(nx0, nx1)) - @as(f64, @floatFromInt(cam_x));
                    const ty = @floor(@min(ny0, ny1)) - @as(f64, @floatFromInt(cam_y));
                    const by = @floor(@max(ny0, ny1)) - @as(f64, @floatFromInt(cam_y));
                    drawHLineScreen(lx, rx, ty, c);
                    drawHLineScreen(lx, rx, by, c);
                    const sy: i64 = @max(@as(i64, b.min_y), @as(i64, @intFromFloat(ty)));
                    const ey: i64 = @min(@as(i64, b.max_y), @as(i64, @intFromFloat(by)));
                    const draw_l = lx >= @as(f64, @floatFromInt(b.min_x)) and lx <= @as(f64, @floatFromInt(b.max_x));
                    const draw_r = rx >= @as(f64, @floatFromInt(b.min_x)) and rx <= @as(f64, @floatFromInt(b.max_x));
                    const lxi: i64 = @intFromFloat(lx);
                    const rxi: i64 = @intFromFloat(rx);
                    var y = sy;
                    while (y <= ey) : (y += 1) {
                        if (draw_l) setScreenPix(lxi, y, c);
                        if (draw_r) setScreenPix(rxi, y, c);
                    }
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.RECTFILL => {
            const c = pickCol(v, argAt(args, 4));
            const nx0 = numOrNaN(v, argAt(args, 0), 0.0);
            const ny0 = numOrNaN(v, argAt(args, 1), 0.0);
            const nx1 = numOrNaN(v, argAt(args, 2), 0.0);
            const ny1 = numOrNaN(v, argAt(args, 3), 0.0);
            if (std.math.isFinite(nx0) and std.math.isFinite(ny0) and std.math.isFinite(nx1) and std.math.isFinite(ny1)) {
                if (getClipBounds()) |b| {
                    const lx = @floor(@min(nx0, nx1)) - @as(f64, @floatFromInt(cam_x));
                    const rx = @floor(@max(nx0, nx1)) - @as(f64, @floatFromInt(cam_x));
                    const ty = @floor(@min(ny0, ny1)) - @as(f64, @floatFromInt(cam_y));
                    const by = @floor(@max(ny0, ny1)) - @as(f64, @floatFromInt(cam_y));
                    const sy: i64 = @max(@as(i64, b.min_y), @as(i64, @intFromFloat(ty)));
                    const ey: i64 = @min(@as(i64, b.max_y), @as(i64, @intFromFloat(by)));
                    var y = sy;
                    while (y <= ey) : (y += 1) drawHLineScreen(lx, rx, @floatFromInt(y), c);
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.CIRC => {
            drawCirc(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 4.0), pickCol(v, argAt(args, 3)), false);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.CIRCFILL => {
            drawCirc(numOrNaN(v, argAt(args, 0), 0.0), numOrNaN(v, argAt(args, 1), 0.0), numOrNaN(v, argAt(args, 2), 4.0), pickCol(v, argAt(args, 3)), true);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.OVAL => {
            const c = pickCol(v, argAt(args, 4));
            if (getClipBounds()) |b| {
                rasterizeEllipse(
                    numOrNaN(v, argAt(args, 0), 0.0) - @as(f64, @floatFromInt(cam_x)),
                    numOrNaN(v, argAt(args, 1), 0.0) - @as(f64, @floatFromInt(cam_y)),
                    numOrNaN(v, argAt(args, 2), 0.0) - @as(f64, @floatFromInt(cam_x)),
                    numOrNaN(v, argAt(args, 3), 0.0) - @as(f64, @floatFromInt(cam_y)),
                    false,
                    c,
                    b,
                );
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.OVALFILL => {
            const c = pickCol(v, argAt(args, 4));
            if (getClipBounds()) |b| {
                rasterizeEllipse(
                    numOrNaN(v, argAt(args, 0), 0.0) - @as(f64, @floatFromInt(cam_x)),
                    numOrNaN(v, argAt(args, 1), 0.0) - @as(f64, @floatFromInt(cam_y)),
                    numOrNaN(v, argAt(args, 2), 0.0) - @as(f64, @floatFromInt(cam_x)),
                    numOrNaN(v, argAt(args, 3), 0.0) - @as(f64, @floatFromInt(cam_y)),
                    true,
                    c,
                    b,
                );
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.SPR => {
            drawSpr(numOr(v, argAt(args, 0), 0.0), numOr(v, argAt(args, 1), 0.0), numOr(v, argAt(args, 2), 0.0), numOr(v, argAt(args, 3), 1.0), numOr(v, argAt(args, 4), 1.0), argAt(args, 5).isTruthy(), argAt(args, 6).isTruthy());
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.SGET => {
            const ix: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const iy: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            return lua.MultiVal.one(lua.Value.fromNum(if (ix >= 0 and iy >= 0 and ix < 128 and iy < 128) @floatFromInt(sprites[@intCast(iy * 128 + ix)]) else 0.0));
        },
        HostFn.SSET => {
            const ix: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const iy: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            if (ix >= 0 and iy >= 0 and ix < 128 and iy < 128) sprites[@intCast(iy * 128 + ix)] = pickCol(v, argAt(args, 2));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.FGET => {
            const id: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (id < 0 or id >= FLAGS_BYTES) {
                return lua.MultiVal.one(if (args.len < 2) lua.Value.fromNum(0.0) else lua.Value.fromBool(false));
            }
            if (args.len < 2 or args[1].tag == .nil) return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(flags_mem[@intCast(id)])));
            const f: i64 = @intFromFloat(@floor(numOr(v, args[1], 0.0)));
            if (f < 0 or f > 7) return lua.MultiVal.one(lua.Value.fromBool(false));
            return lua.MultiVal.one(lua.Value.fromBool((flags_mem[@intCast(id)] & (@as(u8, 1) << @intCast(f))) != 0));
        },
        HostFn.FSET => {
            const id: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (id >= 0 and id < FLAGS_BYTES) {
                if (args.len < 3) {
                    flags_mem[@intCast(id)] = @intCast(@as(u32, @bitCast(truncI32(@floor(numOr(v, argAt(args, 1), 0.0))))) & 0xff);
                } else {
                    const f: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
                    if (f >= 0 and f <= 7) {
                        const mask: u8 = @as(u8, 1) << @intCast(f);
                        if (args[2].isTruthy()) flags_mem[@intCast(id)] |= mask else flags_mem[@intCast(id)] &= ~mask;
                    }
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.MGET => {
            const ix: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const iy: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            return lua.MultiVal.one(lua.Value.fromNum(if (ix >= 0 and iy >= 0 and ix < MAP_WIDTH and iy < MAP_HEIGHT) @floatFromInt(map_mem[@intCast(iy * MAP_WIDTH + ix)]) else 0.0));
        },
        HostFn.MSET => {
            const ix: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const iy: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            if (ix >= 0 and iy >= 0 and ix < MAP_WIDTH and iy < MAP_HEIGHT) {
                map_mem[@intCast(iy * MAP_WIDTH + ix)] = @intCast(@as(u32, @bitCast(truncI32(@floor(numOr(v, argAt(args, 2), 0.0))))) & 0xff);
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.MAP => {
            const ix: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            const iy: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)));
            const ox: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 2), 0.0)));
            const oy: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 3), 0.0)));
            const w: i64 = @min(@as(i64, MAP_WIDTH), @max(0, @as(i64, @intFromFloat(@floor(numOr(v, argAt(args, 4), 128.0))))));
            const h: i64 = @min(@as(i64, MAP_HEIGHT), @max(0, @as(i64, @intFromFloat(@floor(numOr(v, argAt(args, 5), 64.0))))));
            const mask: u8 = @intCast(@as(u32, @bitCast(truncI32(@floor(numOr(v, argAt(args, 6), 0.0))))) & 0xff);
            var row: i64 = 0;
            while (row < h) : (row += 1) {
                var col: i64 = 0;
                while (col < w) : (col += 1) {
                    const mx = ix + col;
                    const my = iy + row;
                    if (mx < 0 or my < 0 or mx >= MAP_WIDTH or my >= MAP_HEIGHT) continue;
                    const tile = map_mem[@intCast(my * MAP_WIDTH + mx)];
                    if (tile == 0) continue;
                    if (mask != 0 and (flags_mem[tile] & mask) != mask) continue;
                    drawSpr(@floatFromInt(tile), @floatFromInt(ox + col * 8), @floatFromInt(oy + row * 8), 1.0, 1.0, false, false);
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PRINT => {
            const sid = try v.valueToStr(argAt(args, 0));
            const s = v.getStr(sid);
            const c = pickCol(v, argAt(args, 3));
            var cx: i32 = if (args.len >= 2 and args[1].tag != .nil) @intFromFloat(@floor(numOr(v, args[1], @floatFromInt(cursor_x)))) else cursor_x;
            var cy: i32 = if (args.len >= 3 and args[2].tag != .nil) @intFromFloat(@floor(numOr(v, args[2], @floatFromInt(cursor_y)))) else cursor_y;
            const start_x = cx;
            for (s) |ch| {
                if (ch == '\n') {
                    cx = start_x;
                    cy += 6;
                    continue;
                }
                var code: u8 = ch;
                if (code >= 'a' and code <= 'z') code -= 0x20;
                const glyph: [5]u8 = if (code >= 0x20 and code <= 0x60)
                    FONT_3X5[code - 0x20]
                else switch (code) {
                    0x7b => .{ 3, 2, 4, 2, 3 },
                    0x7c => .{ 2, 2, 2, 2, 2 },
                    0x7d => .{ 6, 2, 1, 2, 6 },
                    0x7e => .{ 0, 2, 5, 0, 0 },
                    else => FONT_3X5[0x3f - 0x20],
                };
                var row: i32 = 0;
                while (row < 5) : (row += 1) {
                    const bits = glyph[@intCast(row)];
                    var px: i32 = 0;
                    while (px < 3) : (px += 1) {
                        if ((bits & (@as(u8, 1) << @intCast(2 - px))) != 0) {
                            setRawPix(@floatFromInt(cx + px), @floatFromInt(cy + row), c);
                        }
                    }
                }
                cx += 4;
            }
            cursor_x = start_x;
            cursor_y = cy + 6;
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(cx)));
        },
        HostFn.BTN => {
            const idx: i64 = @as(i64, @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)))) + @as(i64, @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)))) * 6;
            return lua.MultiVal.one(lua.Value.fromBool(idx >= 0 and idx < 32 and (buttons & (@as(u32, 1) << @intCast(idx))) != 0));
        },
        HostFn.BTNP => {
            const idx: i64 = @as(i64, @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)))) + @as(i64, @intFromFloat(@floor(numOr(v, argAt(args, 1), 0.0)))) * 6;
            if (idx < 0 or idx >= 32) return lua.MultiVal.one(lua.Value.fromBool(false));
            const mask = @as(u32, 1) << @intCast(idx);
            return lua.MultiVal.one(lua.Value.fromBool((buttons & mask) != 0 and (prev_buttons & mask) == 0));
        },
        HostFn.CARTDATA => {
            const sid = if (args.len > 0 and args[0].tag != .nil) try v.valueToStr(args[0]) else 0;
            const s = v.getStr(sid);
            const take = @min(s.len, 64);
            @memcpy(cartdata_name[0..take], s[0..take]);
            cartdata_name_len = @intCast(take);
            return lua.MultiVal.one(lua.Value.fromBool(true));
        },
        HostFn.DGET => {
            const idx: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            return lua.MultiVal.one(lua.Value.fromNum(if (idx >= 0 and idx < CARTDATA_SLOTS) @floatFromInt(cartdata[@intCast(idx)]) else 0.0));
        },
        HostFn.DSET => {
            const idx: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (idx >= 0 and idx < CARTDATA_SLOTS) cartdata[@intCast(idx)] = truncI32(numOr(v, argAt(args, 1), 0.0));
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.TIME => return lua.MultiVal.one(lua.Value.fromNum(@as(f64, @floatFromInt(frame_count)) / @as(f64, @floatFromInt(target_hz)))),
        HostFn.PEEK => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            return lua.MultiVal.one(lua.Value.fromNum(if (a >= 0 and a < RAM_BYTES) @floatFromInt(ram[@intCast(a)]) else 0.0));
        },
        HostFn.POKE => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (a >= 0 and a < RAM_BYTES) ram[@intCast(a)] = @intCast(@as(u32, @bitCast(truncI32(numOr(v, argAt(args, 1), 0.0)))) & 0xff);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PEEK2 => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (a < 0 or a + 1 >= RAM_BYTES) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            const val = std.mem.readInt(i16, ram[@intCast(a)..][0..2], .little);
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(val)));
        },
        HostFn.POKE2 => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (a >= 0 and a + 1 < RAM_BYTES) {
                const iv: i16 = @truncate(truncI32(numOr(v, argAt(args, 1), 0.0)));
                std.mem.writeInt(i16, ram[@intCast(a)..][0..2], iv, .little);
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PEEK4 => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (a < 0 or a + 3 >= RAM_BYTES) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            const val = std.mem.readInt(i32, ram[@intCast(a)..][0..4], .little);
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(val)));
        },
        HostFn.POKE4 => {
            const a: i64 = @intFromFloat(@floor(numOr(v, argAt(args, 0), 0.0)));
            if (a >= 0 and a + 3 < RAM_BYTES) {
                std.mem.writeInt(i32, ram[@intCast(a)..][0..4], truncI32(numOr(v, argAt(args, 1), 0.0)), .little);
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
            if (d >= 0 and d + n <= RAM_BYTES) @memset(ram[@intCast(d) .. @intCast(d + n)], val);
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
                .n = truncI32(numOr(v, argAt(args, 0), -1.0)),
                .channel = truncI32(numOr(v, argAt(args, 1), -1.0)),
                .offset = truncI32(numOr(v, argAt(args, 2), 0.0)),
                .length = truncI32(numOr(v, argAt(args, 3), 0.0)),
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
            audio_events[audio_count] = .{
                .kind = 1,
                .n = truncI32(numOr(v, argAt(args, 0), -1.0)),
                .channel = 0,
                .offset = 0,
                .length = 0,
                .frame = frame_count,
            };
            audio_count += 1;
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PRINTH => {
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
        else => return lua.MultiVal.one(lua.Value.nil),
    }
}

fn registerPico8Builtins() Vm.ExecError!void {
    try vm.registerSharedStdlib();
    try vm.setGlobal("tostr", lua.Value.fromNative(HostFn.TOSTR_HEX));
    try vm.setGlobal("cls", lua.Value.fromNative(HostFn.CLS));
    try vm.setGlobal("color", lua.Value.fromNative(HostFn.COLOR));
    try vm.setGlobal("camera", lua.Value.fromNative(HostFn.CAMERA));
    try vm.setGlobal("clip", lua.Value.fromNative(HostFn.CLIP));
    try vm.setGlobal("pal", lua.Value.fromNative(HostFn.PAL));
    try vm.setGlobal("palt", lua.Value.fromNative(HostFn.PALT));
    try vm.setGlobal("pset", lua.Value.fromNative(HostFn.PSET));
    try vm.setGlobal("pget", lua.Value.fromNative(HostFn.PGET));
    try vm.setGlobal("line", lua.Value.fromNative(HostFn.LINE));
    try vm.setGlobal("rect", lua.Value.fromNative(HostFn.RECT));
    try vm.setGlobal("rectfill", lua.Value.fromNative(HostFn.RECTFILL));
    try vm.setGlobal("circ", lua.Value.fromNative(HostFn.CIRC));
    try vm.setGlobal("circfill", lua.Value.fromNative(HostFn.CIRCFILL));
    try vm.setGlobal("oval", lua.Value.fromNative(HostFn.OVAL));
    try vm.setGlobal("ovalfill", lua.Value.fromNative(HostFn.OVALFILL));
    try vm.setGlobal("spr", lua.Value.fromNative(HostFn.SPR));
    try vm.setGlobal("sget", lua.Value.fromNative(HostFn.SGET));
    try vm.setGlobal("sset", lua.Value.fromNative(HostFn.SSET));
    try vm.setGlobal("fget", lua.Value.fromNative(HostFn.FGET));
    try vm.setGlobal("fset", lua.Value.fromNative(HostFn.FSET));
    try vm.setGlobal("mget", lua.Value.fromNative(HostFn.MGET));
    try vm.setGlobal("mset", lua.Value.fromNative(HostFn.MSET));
    try vm.setGlobal("map", lua.Value.fromNative(HostFn.MAP));
    try vm.setGlobal("print", lua.Value.fromNative(HostFn.PRINT));
    try vm.setGlobal("btn", lua.Value.fromNative(HostFn.BTN));
    try vm.setGlobal("btnp", lua.Value.fromNative(HostFn.BTNP));
    try vm.setGlobal("cartdata", lua.Value.fromNative(HostFn.CARTDATA));
    try vm.setGlobal("dget", lua.Value.fromNative(HostFn.DGET));
    try vm.setGlobal("dset", lua.Value.fromNative(HostFn.DSET));
    try vm.setGlobal("time", lua.Value.fromNative(HostFn.TIME));
    try vm.setGlobal("t", lua.Value.fromNative(HostFn.TIME));
    try vm.setGlobal("peek", lua.Value.fromNative(HostFn.PEEK));
    try vm.setGlobal("poke", lua.Value.fromNative(HostFn.POKE));
    try vm.setGlobal("peek2", lua.Value.fromNative(HostFn.PEEK2));
    try vm.setGlobal("poke2", lua.Value.fromNative(HostFn.POKE2));
    try vm.setGlobal("peek4", lua.Value.fromNative(HostFn.PEEK4));
    try vm.setGlobal("poke4", lua.Value.fromNative(HostFn.POKE4));
    try vm.setGlobal("memcpy", lua.Value.fromNative(HostFn.MEMCPY));
    try vm.setGlobal("memset", lua.Value.fromNative(HostFn.MEMSET));
    try vm.setGlobal("sfx", lua.Value.fromNative(HostFn.SFX));
    try vm.setGlobal("music", lua.Value.fromNative(HostFn.MUSIC));
    try vm.setGlobal("printh", lua.Value.fromNative(HostFn.PRINTH));
    vm.snapshotInitialGlobals();
}

// ---------- .p8 Text Parser ----------

fn hexNibble(c: u8) ?u8 {
    if (c >= '0' and c <= '9') return c - '0';
    if (c >= 'a' and c <= 'f') return c - 'a' + 10;
    if (c >= 'A' and c <= 'F') return c - 'A' + 10;
    return null;
}

fn hasIncludeOutsideComments(src: []const u8) bool {
    var i: usize = 0;
    const n = src.len;
    while (i < n) {
        const c = src[i];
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
        if (c == '/' and i + 1 < n and src[i + 1] == '/') {
            i += 2;
            while (i < n and src[i] != '\n') : (i += 1) {}
            continue;
        }
        if (c == '"' or c == '\'') {
            const q = c;
            i += 1;
            while (i < n and src[i] != q) {
                if (src[i] == '\\') i += 2 else i += 1;
            }
            if (i < n) i += 1;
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
        if (c == '#' and i + 8 <= n and std.mem.eql(u8, src[i .. i + 8], "#include")) {
            if (i + 8 == n or !((src[i + 8] >= 'a' and src[i + 8] <= 'z') or (src[i + 8] >= 'A' and src[i + 8] <= 'Z') or (src[i + 8] >= '0' and src[i + 8] <= '9') or src[i + 8] == '_')) {
                return true;
            }
        }
        i += 1;
    }
    return false;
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

pub export fn plaza_abi_version() u32 { return 1; }

pub export fn pico8_reset() void {
    @memset(&fb, 0);
    @memset(&prev_fb, 0);
    @memset(&fb_rgba, 0);
    @memset(&ram, 0);
    @memset(&sprites, 0);
    @memset(&flags_mem, 0);
    @memset(&map_mem, 0);
    @memset(&cartdata, 0);
    cartdata_name_len = -1;
    var i: u8 = 0;
    while (i < 16) : (i += 1) {
        draw_pal[i] = i;
        screen_pal[i] = i;
    }
    palt_mask = 1;
    draw_color = 6;
    cam_x = 0;
    cam_y = 0;
    cursor_x = 0;
    cursor_y = 0;
    clip_x = 0;
    clip_y = 0;
    clip_w = WIDTH;
    clip_h = HEIGHT;
    target_hz = 30;
    buttons = 0;
    prev_buttons = 0;
    audio_count = 0;
    trace_count = 0;
    frame_count = 0;
    halted = false;
    frame_dirty = false;
    last_error = 0;
    loaded = false;
    vm.init();
}

pub export fn pico8_load_rom(len: u32, rng_seed: u32, preserve_cartdata: u32) u32 {
    if (len == 0) { last_error = ERR_EMPTY_CART; return ERR_EMPTY_CART; }
    if (len > MAX_ROM_BYTES) { last_error = ERR_ROM_TOO_LARGE; return ERR_ROM_TOO_LARGE; }

    var raw = rom_buf[0..len];
    if (raw.len >= 3 and raw[0] == 0xEF and raw[1] == 0xBB and raw[2] == 0xBF) raw = raw[3..];

    var line_it = std.mem.splitScalar(u8, raw, '\n');
    const l0 = std.mem.trim(u8, line_it.next() orelse "", " \t\r");
    if (l0.len < 16 or !std.ascii.eqlIgnoreCase(l0[0..16], "pico-8 cartridge")) {
        last_error = ERR_INVALID_HEADER;
        return ERR_INVALID_HEADER;
    }
    const l1 = std.mem.trim(u8, line_it.next() orelse "", " \t\r");
    if (l1.len < 8 or !std.ascii.eqlIgnoreCase(l1[0..7], "version")) {
        last_error = ERR_INVALID_HEADER;
        return ERR_INVALID_HEADER;
    }
    var vp: usize = 7;
    if (vp >= l1.len or (l1[vp] != ' ' and l1[vp] != '\t')) { last_error = ERR_INVALID_HEADER; return ERR_INVALID_HEADER; }
    while (vp < l1.len and (l1[vp] == ' ' or l1[vp] == '\t')) : (vp += 1) {}
    const dstart = vp;
    while (vp < l1.len and l1[vp] >= '0' and l1[vp] <= '9') : (vp += 1) {}
    if (vp == dstart or vp != l1.len) { last_error = ERR_INVALID_HEADER; return ERR_INVALID_HEADER; }

    @memset(&sprites, 0);
    @memset(&flags_mem, 0);
    @memset(&map_mem, 0);
    code_len = 0;

    const Sec = enum { none, lua, gfx, gff, map, sfx, music, label };
    var cur: Sec = .none;
    var gfx_row: usize = 0;
    var gff_row: usize = 0;
    var map_row: usize = 0;
    var label_row: usize = 0;
    var flag_idx: usize = 0;
    var first_lua_line = true;

    while (line_it.next()) |raw_ln| {
        const ln_no_cr = std.mem.trimEnd(u8, raw_ln, "\r");
        const trimmed = std.mem.trim(u8, ln_no_cr, " \t");
        if (std.mem.eql(u8, trimmed, "__lua__")) { cur = .lua; continue; }
        if (std.mem.eql(u8, trimmed, "__gfx__")) { cur = .gfx; continue; }
        if (std.mem.eql(u8, trimmed, "__gff__")) { cur = .gff; continue; }
        if (std.mem.eql(u8, trimmed, "__map__")) { cur = .map; continue; }
        if (std.mem.eql(u8, trimmed, "__sfx__")) { cur = .sfx; continue; }
        if (std.mem.eql(u8, trimmed, "__music__")) { cur = .music; continue; }
        if (std.mem.eql(u8, trimmed, "__label__")) { cur = .label; continue; }

        switch (cur) {
            .lua => {
                if (!first_lua_line and code_len < MAX_ROM_BYTES) {
                    code_buf[code_len] = '\n';
                    code_len += 1;
                }
                first_lua_line = false;
                const take = @min(ln_no_cr.len, MAX_ROM_BYTES - code_len);
                @memcpy(code_buf[code_len .. code_len + take], ln_no_cr[0..take]);
                code_len += take;
            },
            .gfx => {
                if (trimmed.len > 0) {
                    if (gfx_row >= 128 or trimmed.len > 128) { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; }
                    for (trimmed, 0..) |ch, x| {
                        const nib = hexNibble(ch) orelse { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; };
                        sprites[gfx_row * 128 + x] = nib;
                    }
                }
                gfx_row += 1;
            },
            .gff => {
                if (trimmed.len > 0) {
                    if (gff_row >= 2 or trimmed.len > 256) { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; }
                    var c: usize = 0;
                    while (c < trimmed.len) : (c += 1) {
                        if (hexNibble(trimmed[c]) == null) { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; }
                    }
                    c = 0;
                    while (c + 1 < trimmed.len and flag_idx < FLAGS_BYTES) : (c += 2) {
                        flags_mem[flag_idx] = (hexNibble(trimmed[c]).? << 4) | hexNibble(trimmed[c + 1]).?;
                        flag_idx += 1;
                    }
                }
                gff_row += 1;
            },
            .map => {
                if (trimmed.len > 0) {
                    if (map_row >= 32 or trimmed.len > 256) { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; }
                    var c: usize = 0;
                    while (c < trimmed.len) : (c += 1) {
                        if (hexNibble(trimmed[c]) == null) { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; }
                    }
                    var x: usize = 0;
                    while (x < 128 and x * 2 + 1 < trimmed.len) : (x += 1) {
                        map_mem[map_row * 128 + x] = (hexNibble(trimmed[x * 2]).? << 4) | hexNibble(trimmed[x * 2 + 1]).?;
                    }
                }
                map_row += 1;
            },
            .label => {
                if (trimmed.len > 0) {
                    if (label_row >= 128 or trimmed.len > 128) { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; }
                    for (trimmed) |ch| {
                        if (hexNibble(ch) == null) { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; }
                    }
                }
                label_row += 1;
            },
            .sfx, .music => {
                for (trimmed) |ch| {
                    if (hexNibble(ch) == null and ch != ' ' and ch != '\t') { last_error = ERR_MALFORMED_SECTION; return ERR_MALFORMED_SECTION; }
                }
            },
            .none => {},
        }
    }

    // Shared memory: bottom half of __gfx__ (rows 64..127) maps into map rows 32..63
    var sy: usize = 64;
    while (sy < 128) : (sy += 1) {
        const mr = 32 + (sy - 64) / 2;
        const col_base = (sy & 1) * 64;
        var sx: usize = 0;
        while (sx < 64) : (sx += 1) {
            const lo = sprites[sy * 128 + sx * 2] & 0x0f;
            const hi = sprites[sy * 128 + sx * 2 + 1] & 0x0f;
            map_mem[mr * 128 + col_base + sx] = (hi << 4) | lo;
        }
    }

    if (hasIncludeOutsideComments(code_buf[0..code_len])) {
        last_error = ERR_UNSUP_MULTICART;
        return ERR_UNSUP_MULTICART;
    }

    // Reset runtime state
    @memset(&fb, 0);
    @memset(&prev_fb, 0);
    @memset(&ram, 0);
    if (preserve_cartdata == 0) {
        @memset(&cartdata, 0);
        cartdata_name_len = -1;
    }
    var i: u8 = 0;
    while (i < 16) : (i += 1) {
        draw_pal[i] = i;
        screen_pal[i] = i;
    }
    palt_mask = 1;
    draw_color = 6;
    cam_x = 0;
    cam_y = 0;
    cursor_x = 0;
    cursor_y = 0;
    clip_x = 0;
    clip_y = 0;
    clip_w = WIDTH;
    clip_h = HEIGHT;
    target_hz = 30;
    buttons = 0;
    prev_buttons = 0;
    audio_count = 0;
    trace_count = 0;
    frame_count = 0;
    halted = false;
    frame_dirty = true;
    last_error = 0;

    vm.init();
    vm.rng_state = if (rng_seed != 0) rng_seed else 0x9e3779b9;
    vm.use_mulberry32 = true;
    vm.max_fuel = 250_000;
    vm.setHost(null, &hostCall);

    registerPico8Builtins() catch |e| {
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

    if (vm.getGlobal("_update60").tag == .func) target_hz = 60 else target_hz = 30;

    const init_fn = vm.getGlobal("_init");
    if (init_fn.tag == .func) {
        _ = vm.callValue(init_fn, &[_]lua.Value{}) catch |e| {
            const code = @intFromEnum(Vm.errToCode(e));
            last_error = code;
            halted = true;
            return code;
        };
    }

    loaded = true;
    return 0;
}

pub export fn pico8_run_frame(max_fuel: u32) u32 {
    if (!loaded or halted) return 0;
    @memcpy(&prev_fb, &fb);
    vm.max_fuel = if (max_fuel > 0) max_fuel else 250_000;
    vm.fuel_used = 0;
    vm.gcStrings();

    const upd60 = vm.getGlobal("_update60");
    if (upd60.tag == .func) {
        target_hz = 60;
        _ = vm.callValue(upd60, &[_]lua.Value{}) catch |e| {
            halted = true;
            last_error = @intFromEnum(Vm.errToCode(e));
            return last_error;
        };
    } else {
        const upd = vm.getGlobal("_update");
        if (upd.tag == .func) {
            _ = vm.callValue(upd, &[_]lua.Value{}) catch |e| {
                halted = true;
                last_error = @intFromEnum(Vm.errToCode(e));
                return last_error;
            };
        }
    }
    const drw = vm.getGlobal("_draw");
    if (drw.tag == .func) {
        _ = vm.callValue(drw, &[_]lua.Value{}) catch |e| {
            halted = true;
            last_error = @intFromEnum(Vm.errToCode(e));
            return last_error;
        };
    }

    frame_count += 1;
    prev_buttons = buttons;
    frame_dirty = !std.mem.eql(u8, &fb, &prev_fb);
    return 0;
}

pub export fn pico8_step(max_fuel: u32) u32 { return pico8_run_frame(max_fuel); }
pub export fn pico8_set_buttons(mask: u32) void { buttons = mask; }
pub export fn pico8_set_input(mask: u32) void { pico8_set_buttons(mask); }

pub export fn pico8_render_rgba() void {
    var i: usize = 0;
    while (i < FB_PIXELS) : (i += 1) {
        const mapped: usize = @as(usize, screen_pal[fb[i] & 0x0f] & 0x0f) * 3;
        const o = i * 4;
        fb_rgba[o] = PICO8_PALETTE[mapped];
        fb_rgba[o + 1] = PICO8_PALETTE[mapped + 1];
        fb_rgba[o + 2] = PICO8_PALETTE[mapped + 2];
        fb_rgba[o + 3] = 255;
    }
}

pub export fn pico8_save_state() u32 {
    if (!loaded) return 0;
    // Header (64 bytes): "PIC8"(4) + buttons(4) + prev_buttons(4) + rng(4) + frame_count(4) + clip(16) + cam(8) + cursor(8) + palt(2) + draw_color(1) + target_hz(1) + halted(1) + audio_count(2) + trace_count(1) + cd_name_len(4) = 64
    const fixed_sz = 64 + FB_PIXELS + RAM_BYTES + SPRITES_BYTES + CARTDATA_SLOTS * 4 + 16 + 16 + MAP_BYTES + FLAGS_BYTES;
    if (fixed_sz + 64 + audio_count * 24 + trace_count * (2 + MAX_TRACE_BYTES) > STATE_CAP) return 0;
    @memcpy(state_buf[0..4], "PIC8");
    std.mem.writeInt(u32, state_buf[4..8], buttons, .little);
    std.mem.writeInt(u32, state_buf[8..12], prev_buttons, .little);
    std.mem.writeInt(u32, state_buf[12..16], vm.rng_state, .little);
    std.mem.writeInt(u32, state_buf[16..20], frame_count, .little);
    std.mem.writeInt(i32, state_buf[20..24], clip_x, .little);
    std.mem.writeInt(i32, state_buf[24..28], clip_y, .little);
    std.mem.writeInt(i32, state_buf[28..32], clip_w, .little);
    std.mem.writeInt(i32, state_buf[32..36], clip_h, .little);
    std.mem.writeInt(i32, state_buf[36..40], cam_x, .little);
    std.mem.writeInt(i32, state_buf[40..44], cam_y, .little);
    std.mem.writeInt(i32, state_buf[44..48], cursor_x, .little);
    std.mem.writeInt(i32, state_buf[48..52], cursor_y, .little);
    std.mem.writeInt(u16, state_buf[52..54], palt_mask, .little);
    state_buf[54] = draw_color;
    state_buf[55] = @intCast(target_hz);
    state_buf[56] = if (halted) 1 else 0;
    std.mem.writeInt(u16, state_buf[57..59], @intCast(audio_count), .little);
    state_buf[59] = @intCast(trace_count);
    std.mem.writeInt(i32, state_buf[60..64], cartdata_name_len, .little);
    var pos: usize = 64;

    @memcpy(state_buf[pos .. pos + FB_PIXELS], &fb);
    pos += FB_PIXELS;
    @memcpy(state_buf[pos .. pos + RAM_BYTES], &ram);
    pos += RAM_BYTES;
    @memcpy(state_buf[pos .. pos + SPRITES_BYTES], &sprites);
    pos += SPRITES_BYTES;
    const cd_bytes = std.mem.sliceAsBytes(&cartdata);
    @memcpy(state_buf[pos .. pos + cd_bytes.len], cd_bytes);
    pos += cd_bytes.len;
    @memcpy(state_buf[pos .. pos + 16], &draw_pal);
    pos += 16;
    @memcpy(state_buf[pos .. pos + 16], &screen_pal);
    pos += 16;
    @memcpy(state_buf[pos .. pos + MAP_BYTES], &map_mem);
    pos += MAP_BYTES;
    @memcpy(state_buf[pos .. pos + FLAGS_BYTES], &flags_mem);
    pos += FLAGS_BYTES;

    if (cartdata_name_len > 0) {
        const nlen: usize = @intCast(cartdata_name_len);
        @memcpy(state_buf[pos .. pos + nlen], cartdata_name[0..nlen]);
        pos += nlen;
    }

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

pub export fn pico8_load_state(len: u32) u32 {
    const fixed_sz = 64 + FB_PIXELS + RAM_BYTES + SPRITES_BYTES + CARTDATA_SLOTS * 4 + 16 + 16 + MAP_BYTES + FLAGS_BYTES;
    if (!loaded or len < fixed_sz or len > STATE_CAP) return 1;
    if (!std.mem.eql(u8, state_buf[0..4], "PIC8")) return 1;

    const n_btn = std.mem.readInt(u32, state_buf[4..8], .little);
    const n_pbtn = std.mem.readInt(u32, state_buf[8..12], .little);
    const n_rng = std.mem.readInt(u32, state_buf[12..16], .little);
    const n_fc = std.mem.readInt(u32, state_buf[16..20], .little);
    const n_cx = std.mem.readInt(i32, state_buf[20..24], .little);
    const n_cy = std.mem.readInt(i32, state_buf[24..28], .little);
    const n_cw = std.mem.readInt(i32, state_buf[28..32], .little);
    const n_ch = std.mem.readInt(i32, state_buf[32..36], .little);
    const n_camx = std.mem.readInt(i32, state_buf[36..40], .little);
    const n_camy = std.mem.readInt(i32, state_buf[40..44], .little);
    const n_curx = std.mem.readInt(i32, state_buf[44..48], .little);
    const n_cury = std.mem.readInt(i32, state_buf[48..52], .little);
    const n_palt = std.mem.readInt(u16, state_buf[52..54], .little);
    const n_dc = state_buf[54];
    const n_hz = state_buf[55];
    const n_halt = state_buf[56] != 0;
    const n_ac = std.mem.readInt(u16, state_buf[57..59], .little);
    const n_tc = state_buf[59];
    const n_cdlen = std.mem.readInt(i32, state_buf[60..64], .little);
    if (n_ac > MAX_AUDIO_EVENTS or n_tc > MAX_TRACE_ENTRIES or n_cdlen < -1 or n_cdlen > 64) return 1;

    var pos: usize = fixed_sz;
    const cd_off = pos;
    if (n_cdlen > 0) {
        const nl: usize = @intCast(n_cdlen);
        if (nl > len - pos) return 1;
        pos += nl;
    }
    const aud_sz = @as(usize, n_ac) * 24;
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

    if (!vm.validateVmState(state_buf[pos..len])) return 1;
    if (!vm.deserializeVmState(state_buf[pos..len])) return 1;

    var p: usize = 64;
    @memcpy(&fb, state_buf[p .. p + FB_PIXELS]);
    p += FB_PIXELS;
    @memcpy(&ram, state_buf[p .. p + RAM_BYTES]);
    p += RAM_BYTES;
    @memcpy(&sprites, state_buf[p .. p + SPRITES_BYTES]);
    p += SPRITES_BYTES;
    const cd_bytes = std.mem.sliceAsBytes(&cartdata);
    @memcpy(cd_bytes, state_buf[p .. p + cd_bytes.len]);
    p += cd_bytes.len;
    @memcpy(&draw_pal, state_buf[p .. p + 16]);
    p += 16;
    @memcpy(&screen_pal, state_buf[p .. p + 16]);
    p += 16;
    @memcpy(&map_mem, state_buf[p .. p + MAP_BYTES]);
    p += MAP_BYTES;
    @memcpy(&flags_mem, state_buf[p .. p + FLAGS_BYTES]);

    if (n_cdlen > 0) {
        const nl: usize = @intCast(n_cdlen);
        @memcpy(cartdata_name[0..nl], state_buf[cd_off .. cd_off + nl]);
    }
    cartdata_name_len = n_cdlen;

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
    cam_x = n_camx;
    cam_y = n_camy;
    cursor_x = n_curx;
    cursor_y = n_cury;
    palt_mask = n_palt;
    draw_color = n_dc;
    target_hz = n_hz;
    halted = n_halt;
    frame_dirty = !std.mem.eql(u8, &fb, &prev_fb);
    @memcpy(&prev_fb, &fb);
    last_error = 0;
    return 0;
}

pub export fn pico8_get_fb_ptr() u32 { return @intFromPtr(&fb_rgba); }
pub export fn pico8_get_fb_len() u32 { return FB_PIXELS * 4; }
pub export fn pico8_get_rom_ptr() u32 { return @intFromPtr(&rom_buf); }
pub export fn pico8_get_rom_cap() u32 { return MAX_ROM_BYTES; }
pub export fn pico8_get_ram_ptr() u32 { return @intFromPtr(&ram); }
pub export fn pico8_get_ram_len() u32 { return RAM_BYTES; }
pub export fn pico8_get_cartdata_ptr() u32 { return @intFromPtr(&cartdata); }
pub export fn pico8_get_audio_ptr() u32 { return @intFromPtr(&audio_events); }
pub export fn pico8_get_audio_count() u32 { return audio_count; }
pub export fn pico8_get_trace_ptr(idx: u32) u32 { return if (idx < trace_count) @intFromPtr(&trace_buf[idx]) else 0; }
pub export fn pico8_get_trace_len(idx: u32) u32 { return if (idx < trace_count) trace_lens[idx] else 0; }
pub export fn pico8_get_trace_count() u32 { return trace_count; }
pub export fn pico8_get_state_ptr() u32 { return @intFromPtr(&state_buf); }
pub export fn pico8_get_state_len() u32 { return state_len; }
pub export fn pico8_get_state_cap() u32 { return STATE_CAP; }
pub export fn pico8_get_pc() u32 { return 0; }
pub export fn pico8_get_frame_count() u32 { return frame_count; }
pub export fn pico8_get_fuel_used() u32 { return vm.fuel_used; }
pub export fn pico8_get_buttons() u32 { return buttons; }
pub export fn pico8_get_draw_color() u32 { return draw_color; }
pub export fn pico8_get_cam_x() i32 { return cam_x; }
pub export fn pico8_get_cam_y() i32 { return cam_y; }
pub export fn pico8_get_target_hz() u32 { return target_hz; }
pub export fn pico8_get_func_count() u32 { return vm.func_count; }
pub export fn pico8_get_halted() u32 { return if (halted) 1 else 0; }
pub export fn pico8_get_frame_dirty() u32 { return if (frame_dirty) 1 else 0; }
pub export fn pico8_get_last_error() u32 { return last_error; }
pub export fn pico8_read_byte(offset: u32) u32 { return if (offset < RAM_BYTES) ram[offset] else 0; }
