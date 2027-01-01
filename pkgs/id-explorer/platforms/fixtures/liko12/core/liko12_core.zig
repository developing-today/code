//! Clean-room LIKO-12 DiskOS WASM core (Zig 0.16.0 -> wasm32-freestanding).
//! Zero imports, zero allocator, canonical Plaza ABI v1.

const std = @import("std");
const lua = @import("lua_subset");

const WIDTH: i32 = 192;
const HEIGHT: i32 = 128;
// Character cell dimensions used by both print and the DiskOS query.
const FONT_WIDTH = 4;
const FONT_HEIGHT = 6;
const FB_PIXELS: usize = 192 * 128;
const STORAGE_BYTES: usize = 4096;
const MAX_ROM_BYTES: usize = 1_048_576;
const MAX_SECTIONS: usize = 32;
const MAX_SPR_DIM: usize = 256;
const MAX_AUDIO_EVENTS: usize = 128;
const STATE_CAP: usize = 2 * 1024 * 1024;

const Vm = lua.Engine(.{
    .dialect = .liko12,
    .max_tokens = 65536,
    .max_ast_nodes = 24576,
    .max_node_lists = 32768,
    .max_funcs = 1024,
    .max_ast_depth = 48,
    .max_call_depth = 48,
    .max_ident_len = 256,
    .max_string_len = 16384,
    .max_strings = 8192,
    .str_arena_bytes = 1024 * 1024,
    .max_tables = 8192,
    .max_table_entries = 4096,
    .max_total_entries = 16384,
    .max_envs = 1024,
    .max_env_vars = 16384,
    .max_closures = 64,
    .max_varargs = 256,
    .strict_finite_math = true,
    .error_on_div_zero = true,
    .lexical_closures = false,
    .multi_return = true,
    .check_forbidden_globals = true,
});

const LIKO12_PALETTE = [48]u8{
    0x14, 0x0c, 0x1c,
    0x44, 0x24, 0x34,
    0x30, 0x34, 0x6d,
    0x4e, 0x4a, 0x4e,
    0x85, 0x4c, 0x30,
    0x34, 0x65, 0x24,
    0xd0, 0x46, 0x48,
    0x75, 0x71, 0x61,
    0x59, 0x7d, 0xce,
    0xd2, 0x7d, 0x2c,
    0x85, 0x95, 0xa1,
    0x6d, 0xaa, 0x2c,
    0xd2, 0xaa, 0x99,
    0x6d, 0xc2, 0xca,
    0xda, 0xd4, 0x5e,
    0xde, 0xee, 0xd6,
};

// Clean-room 4x6 ASCII bitmap font (0x20..0x5F, 3-bit wide rows)
const FONT_4X6 = [64][6]u8{
    .{ 0, 0, 0, 0, 0, 0 }, // 0x20 ' '
    .{ 2, 2, 2, 0, 2, 0 }, // !
    .{ 5, 5, 0, 0, 0, 0 }, // "
    .{ 5, 7, 5, 7, 5, 0 }, // #
    .{ 3, 6, 2, 3, 6, 0 }, // $
    .{ 5, 1, 2, 4, 5, 0 }, // %
    .{ 2, 5, 2, 5, 3, 0 }, // &
    .{ 2, 2, 0, 0, 0, 0 }, // '
    .{ 1, 2, 2, 2, 1, 0 }, // (
    .{ 4, 2, 2, 2, 4, 0 }, // )
    .{ 0, 5, 2, 5, 0, 0 }, // *
    .{ 0, 2, 7, 2, 0, 0 }, // +
    .{ 0, 0, 0, 2, 4, 0 }, // ,
    .{ 0, 0, 7, 0, 0, 0 }, // -
    .{ 0, 0, 0, 0, 2, 0 }, // .
    .{ 1, 1, 2, 4, 4, 0 }, // /
    .{ 7, 5, 5, 5, 7, 0 }, // 0
    .{ 2, 6, 2, 2, 7, 0 }, // 1
    .{ 7, 1, 7, 4, 7, 0 }, // 2
    .{ 7, 1, 7, 1, 7, 0 }, // 3
    .{ 5, 5, 7, 1, 1, 0 }, // 4
    .{ 7, 4, 7, 1, 7, 0 }, // 5
    .{ 7, 4, 7, 5, 7, 0 }, // 6
    .{ 7, 1, 1, 2, 2, 0 }, // 7
    .{ 7, 5, 7, 5, 7, 0 }, // 8
    .{ 7, 5, 7, 1, 7, 0 }, // 9
    .{ 0, 2, 0, 2, 0, 0 }, // :
    .{ 0, 2, 0, 2, 4, 0 }, // ;
    .{ 1, 2, 4, 2, 1, 0 }, // <
    .{ 0, 7, 0, 7, 0, 0 }, // =
    .{ 4, 2, 1, 2, 4, 0 }, // >
    .{ 7, 1, 2, 0, 2, 0 }, // ?
    .{ 7, 5, 7, 4, 7, 0 }, // @
    .{ 2, 5, 7, 5, 5, 0 }, // A
    .{ 6, 5, 6, 5, 6, 0 }, // B
    .{ 7, 4, 4, 4, 7, 0 }, // C
    .{ 6, 5, 5, 5, 6, 0 }, // D
    .{ 7, 4, 6, 4, 7, 0 }, // E
    .{ 7, 4, 6, 4, 4, 0 }, // F
    .{ 7, 4, 5, 5, 7, 0 }, // G
    .{ 5, 5, 7, 5, 5, 0 }, // H
    .{ 7, 2, 2, 2, 7, 0 }, // I
    .{ 1, 1, 1, 5, 7, 0 }, // J
    .{ 5, 5, 6, 5, 5, 0 }, // K
    .{ 4, 4, 4, 4, 7, 0 }, // L
    .{ 5, 7, 7, 5, 5, 0 }, // M
    .{ 7, 5, 5, 5, 5, 0 }, // N
    .{ 7, 5, 5, 5, 7, 0 }, // O
    .{ 7, 5, 7, 4, 4, 0 }, // P
    .{ 7, 5, 5, 7, 1, 0 }, // Q
    .{ 6, 5, 6, 5, 5, 0 }, // R
    .{ 7, 4, 7, 1, 7, 0 }, // S
    .{ 7, 2, 2, 2, 2, 0 }, // T
    .{ 5, 5, 5, 5, 7, 0 }, // U
    .{ 5, 5, 5, 5, 2, 0 }, // V
    .{ 5, 5, 7, 7, 5, 0 }, // W
    .{ 5, 5, 2, 5, 5, 0 }, // X
    .{ 5, 5, 2, 2, 2, 0 }, // Y
    .{ 7, 1, 2, 4, 7, 0 }, // Z
    .{ 6, 4, 4, 4, 6, 0 }, // [
    .{ 4, 4, 2, 1, 1, 0 }, // \
    .{ 3, 1, 1, 1, 3, 0 }, // ]
    .{ 2, 5, 0, 0, 0, 0 }, // ^
    .{ 0, 0, 0, 0, 7, 0 }, // _
};

const HostFn = struct {
    const CLEAR: u32 = lua.NativeId.HOST_BASE + 0;
    const POINT: u32 = lua.NativeId.HOST_BASE + 1;
    const PGET: u32 = lua.NativeId.HOST_BASE + 2;
    const COLOR: u32 = lua.NativeId.HOST_BASE + 3;
    const RECT: u32 = lua.NativeId.HOST_BASE + 4;
    const RECTFILL: u32 = lua.NativeId.HOST_BASE + 5;
    const CIRCLE: u32 = lua.NativeId.HOST_BASE + 6;
    const CIRCLEFILL: u32 = lua.NativeId.HOST_BASE + 7;
    const LINE: u32 = lua.NativeId.HOST_BASE + 8;
    const PRINT: u32 = lua.NativeId.HOST_BASE + 9;
    const SPR: u32 = lua.NativeId.HOST_BASE + 10;
    const PAL: u32 = lua.NativeId.HOST_BASE + 11;
    const PALT: u32 = lua.NativeId.HOST_BASE + 12;
    const BTN: u32 = lua.NativeId.HOST_BASE + 13;
    const BTNP: u32 = lua.NativeId.HOST_BASE + 14;
    const SFX: u32 = lua.NativeId.HOST_BASE + 15;
    const SAVE_DATA: u32 = lua.NativeId.HOST_BASE + 16;
    const LOAD_DATA: u32 = lua.NativeId.HOST_BASE + 17;
    const SCREEN_SIZE: u32 = lua.NativeId.HOST_BASE + 18;
    const FONT_SIZE: u32 = lua.NativeId.HOST_BASE + 19;
};

const AudioEvent = extern struct {
    id: i32,
    frame: u32,
};

var vm: Vm = undefined;
var rom_buf: [MAX_ROM_BYTES]u8 = undefined;
var rom_len: usize = 0;
var sprites: [MAX_SPR_DIM * MAX_SPR_DIM]u8 = undefined;
var sprite_w: u32 = 0;
var sprite_h: u32 = 0;
var fb_idx: [FB_PIXELS]u8 = undefined;
var fb_rgba: [FB_PIXELS * 4]u8 = undefined;
var storage: [STORAGE_BYTES]u8 = undefined;
var pal_map: [16]u8 = undefined;
var palt_map: [16]u8 = undefined;
var draw_color: u8 = 15;
var buttons: [16]u8 = undefined;
var prev_buttons: [16]u8 = undefined;
var audio_events: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var audio_count: u32 = 0;
var frame_count: u32 = 0;
var halted: bool = false;
var frame_dirty: bool = true;
var last_error: u32 = 0;
var loaded: bool = false;
var state_buf: [STATE_CAP]u8 = undefined;
var state_len: u32 = 0;

// Parser error codes (100+)
const ERR_INVALID_MAGIC: u32 = 100;
const ERR_BYTECODE_FORBIDDEN: u32 = 101;
const ERR_BINARY_OR_NULL: u32 = 102;
const ERR_INVALID_UTF8: u32 = 103;
const ERR_PATH_TRAVERSAL: u32 = 104;
const ERR_INVALID_SECTION: u32 = 105;
const ERR_DUPLICATE_SECTION: u32 = 106;
const ERR_TOO_MANY_SECTIONS: u32 = 107;
const ERR_MISSING_LUACODE: u32 = 108;
const ERR_INVALID_SPRITESHEET: u32 = 109;

fn argAt(args: []const lua.Value, i: usize) lua.Value {
    return if (i < args.len) args[i] else lua.Value.nil;
}

fn toCoord(v: lua.Value) Vm.ExecError!f64 {
    if (v.tag == .nil) return std.math.nan(f64);
    return vm.toNum(v);
}

fn mod16(n: f64) u8 {
    const iv: i64 = @intFromFloat(@trunc(n));
    const m = @mod(iv, 16);
    return @intCast(m);
}

fn mapColor(v: lua.Value) Vm.ExecError!u8 {
    if (v.tag == .nil) return pal_map[draw_color & 0x0f] & 0x0f;
    const raw = try vm.toNum(v);
    if (!std.math.isFinite(raw)) return pal_map[draw_color & 0x0f] & 0x0f;
    return pal_map[mod16(raw)] & 0x0f;
}

fn setPixelIndex(x: i32, y: i32, c: u8) void {
    if (x < 0 or x >= WIDTH or y < 0 or y >= HEIGHT) return;
    fb_idx[@intCast(y * WIDTH + x)] = c;
    frame_dirty = true;
}

fn drawLineColor(x1: f64, y1: f64, x2: f64, y2: f64, c: u8) Vm.ExecError!void {
    if (!std.math.isFinite(x1) or !std.math.isFinite(y1) or !std.math.isFinite(x2) or !std.math.isFinite(y2)) return;
    var ax: i64 = @intFromFloat(@trunc(x1));
    var ay: i64 = @intFromFloat(@trunc(y1));
    const bx: i64 = @intFromFloat(@trunc(x2));
    const by: i64 = @intFromFloat(@trunc(y2));
    const abs_dx: u64 = @abs(bx - ax);
    const abs_dy: u64 = @abs(by - ay);
    const span: u32 = @intCast(@min(@as(u64, 4096), @max(abs_dx, abs_dy) +| 1));
    try vm.chargeFuel(@max(1, (span + 3) / 4));
    if (abs_dx > 1_000_000_000 or abs_dy > 1_000_000_000) return;
    const dx: i64 = @intCast(abs_dx);
    const dy: i64 = -@as(i64, @intCast(abs_dy));
    const sx: i64 = if (ax < bx) 1 else -1;
    const sy: i64 = if (ay < by) 1 else -1;
    var err: i64 = dx + dy;
    var guard: u32 = 0;
    while (guard < 4096) : (guard += 1) {
        if (ax >= 0 and ax < WIDTH and ay >= 0 and ay < HEIGHT) {
            setPixelIndex(@intCast(ax), @intCast(ay), c);
        }
        if (ax == bx and ay == by) break;
        const e2 = 2 * err;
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

fn drawRectFillRaw(nx: f64, ny: f64, nw: f64, nh: f64, c: u8) Vm.ExecError!void {
    if (!std.math.isFinite(nx) or !std.math.isFinite(ny) or !std.math.isFinite(nw) or !std.math.isFinite(nh)) return;
    const ix: i64 = @intFromFloat(@trunc(nx));
    const iy: i64 = @intFromFloat(@trunc(ny));
    const iw: i64 = @intFromFloat(@trunc(nw));
    const ih: i64 = @intFromFloat(@trunc(nh));
    if (iw <= 0 or ih <= 0) return;
    const x0: i64 = @max(0, ix);
    const y0: i64 = @max(0, iy);
    const x1: i64 = @min(WIDTH, ix +| iw);
    const y1: i64 = @min(HEIGHT, iy +| ih);
    if (x0 >= x1 or y0 >= y1) return;
    const cw: u32 = @intCast(x1 - x0);
    const ch: u32 = @intCast(y1 - y0);
    try vm.chargeFuel(@max(1, (cw * ch + 7) / 8));
    var py: i64 = y0;
    while (py < y1) : (py += 1) {
        const row: usize = @intCast(py * WIDTH);
        var px: i64 = x0;
        while (px < x1) : (px += 1) {
            fb_idx[row + @as(usize, @intCast(px))] = c;
        }
    }
    frame_dirty = true;
}

fn hostCall(_: ?*anyopaque, v: *Vm, nid: u32, args: []const lua.Value) Vm.ExecError!lua.MultiVal {
    switch (nid) {
        HostFn.CLEAR => {
            try v.chargeFuel(@max(1, (FB_PIXELS + 127) / 128));
            const c = if (args.len > 0) try mapColor(args[0]) else 0;
            @memset(&fb_idx, c);
            frame_dirty = true;
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.POINT => {
            const nx = try v.toNum(argAt(args, 0));
            const ny = try v.toNum(argAt(args, 1));
            const c = try mapColor(argAt(args, 2));
            if (std.math.isFinite(nx) and std.math.isFinite(ny)) {
                const ix: i64 = @intFromFloat(@trunc(nx));
                const iy: i64 = @intFromFloat(@trunc(ny));
                if (ix >= 0 and ix < WIDTH and iy >= 0 and iy < HEIGHT) {
                    setPixelIndex(@intCast(ix), @intCast(iy), c);
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PGET => {
            const nx = try v.toNum(argAt(args, 0));
            const ny = try v.toNum(argAt(args, 1));
            if (!std.math.isFinite(nx) or !std.math.isFinite(ny)) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            const ix: i64 = @intFromFloat(@trunc(nx));
            const iy: i64 = @intFromFloat(@trunc(ny));
            if (ix < 0 or ix >= WIDTH or iy < 0 or iy >= HEIGHT) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(fb_idx[@intCast(iy * WIDTH + ix)])));
        },
        HostFn.COLOR => {
            if (args.len > 0 and args[0].tag != .nil) {
                const raw = try v.toNum(args[0]);
                if (std.math.isFinite(raw)) {
                    draw_color = mod16(raw);
                }
            }
            return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(draw_color)));
        },
        HostFn.RECT => {
            const nx = try toCoord(argAt(args, 0));
            const ny = try toCoord(argAt(args, 1));
            const nw = try toCoord(argAt(args, 2));
            const nh = try toCoord(argAt(args, 3));
            const c = try mapColor(argAt(args, 4));
            if (std.math.isFinite(nx) and std.math.isFinite(ny) and std.math.isFinite(nw) and std.math.isFinite(nh)) {
                const ix = @trunc(nx);
                const iy = @trunc(ny);
                const iw = @trunc(nw);
                const ih = @trunc(nh);
                if (iw > 0 and ih > 0) {
                    try drawLineColor(ix, iy, ix + iw - 1, iy, c);
                    try drawLineColor(ix, iy + ih - 1, ix + iw - 1, iy + ih - 1, c);
                    try drawLineColor(ix, iy, ix, iy + ih - 1, c);
                    try drawLineColor(ix + iw - 1, iy, ix + iw - 1, iy + ih - 1, c);
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.RECTFILL => {
            const nx = try toCoord(argAt(args, 0));
            const ny = try toCoord(argAt(args, 1));
            const nw = try toCoord(argAt(args, 2));
            const nh = try toCoord(argAt(args, 3));
            const c = try mapColor(argAt(args, 4));
            try drawRectFillRaw(nx, ny, nw, nh, c);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.CIRCLE => {
            const ncx = try toCoord(argAt(args, 0));
            const ncy = try toCoord(argAt(args, 1));
            const nr = try toCoord(argAt(args, 2));
            const c = try mapColor(argAt(args, 3));
            if (std.math.isFinite(ncx) and std.math.isFinite(ncy) and std.math.isFinite(nr)) {
                const ix: i64 = @intFromFloat(@trunc(ncx));
                const iy: i64 = @intFromFloat(@trunc(ncy));
                const ir: i64 = @intFromFloat(@trunc(nr));
                if (ir >= 0 and ix +| ir >= 0 and ix -| ir < WIDTH and iy +| ir >= 0 and iy -| ir < HEIGHT) {
                    if (ir > @as(i64, @max(WIDTH, HEIGHT)) * 2) {
                        try v.chargeFuel(1);
                    } else {
                        var x: i32 = @intCast(ir);
                        var y: i32 = 0;
                        var err: i32 = 1 - x;
                        var iter: i32 = 0;
                        const max_iter: i32 = x + 2;
                        const ix32: i32 = @intCast(ix);
                        const iy32: i32 = @intCast(iy);
                        while (x >= y and iter < max_iter) : (iter += 1) {
                            try v.chargeFuel(1);
                            setPixelIndex(ix32 + x, iy32 + y, c);
                            setPixelIndex(ix32 + y, iy32 + x, c);
                            setPixelIndex(ix32 - y, iy32 + x, c);
                            setPixelIndex(ix32 - x, iy32 + y, c);
                            setPixelIndex(ix32 - x, iy32 - y, c);
                            setPixelIndex(ix32 - y, iy32 - x, c);
                            setPixelIndex(ix32 + y, iy32 - x, c);
                            setPixelIndex(ix32 + x, iy32 - y, c);
                            y += 1;
                            if (err < 0) {
                                err += 2 * y + 1;
                            } else {
                                x -= 1;
                                err += 2 * (y - x + 1);
                            }
                        }
                    }
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.CIRCLEFILL => {
            const ncx = try toCoord(argAt(args, 0));
            const ncy = try toCoord(argAt(args, 1));
            const nr = try toCoord(argAt(args, 2));
            const c = try mapColor(argAt(args, 3));
            if (std.math.isFinite(ncx) and std.math.isFinite(ncy) and std.math.isFinite(nr)) {
                const ix: i64 = @intFromFloat(@trunc(ncx));
                const iy: i64 = @intFromFloat(@trunc(ncy));
                const ir: i64 = @intFromFloat(@trunc(nr));
                if (ir >= 0 and ix +| ir >= 0 and ix -| ir < WIDTH and iy +| ir >= 0 and iy -| ir < HEIGHT) {
                    const rr: i64 = @min(ir, @as(i64, @max(WIDTH, HEIGHT)) * 2);
                    const r2: i64 = rr * rr;
                    const y0: i64 = @max(0, iy - rr);
                    const y1: i64 = @min(HEIGHT - 1, iy + rr);
                    const x0: i64 = @max(0, ix - rr);
                    const x1: i64 = @min(WIDTH - 1, ix + rr);
                    if (x0 <= x1 and y0 <= y1) {
                        const row_fuel: u32 = @max(1, @as(u32, @intCast(@divTrunc(x1 - x0 + 8, 8))));
                        var wrote = false;
                        var py = y0;
                        while (py <= y1) : (py += 1) {
                            try v.chargeFuel(row_fuel);
                            const dy = py - iy;
                            const dy2 = dy * dy;
                            const row: usize = @intCast(py * WIDTH);
                            var px = x0;
                            while (px <= x1) : (px += 1) {
                                const dx = px - ix;
                                if (dx * dx + dy2 <= r2) {
                                    fb_idx[row + @as(usize, @intCast(px))] = c;
                                    wrote = true;
                                }
                            }
                        }
                        if (wrote) frame_dirty = true;
                    }
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.LINE => {
            const nx1 = try toCoord(argAt(args, 0));
            const ny1 = try toCoord(argAt(args, 1));
            const nx2 = try toCoord(argAt(args, 2));
            const ny2 = try toCoord(argAt(args, 3));
            const c = try mapColor(argAt(args, 4));
            try drawLineColor(nx1, ny1, nx2, ny2, c);
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.SCREEN_SIZE, HostFn.FONT_SIZE => {
            // These are the guest's fixed dimensions, independent of the
            // presenter's device, zoom or installed fonts.
            try v.chargeFuel(2);
            const screen = nid == HostFn.SCREEN_SIZE;
            var dims = lua.MultiVal{ .len = 2 };
            dims.vals[0] = lua.Value.fromNum(@floatFromInt(if (screen) WIDTH else FONT_WIDTH));
            dims.vals[1] = lua.Value.fromNum(@floatFromInt(if (screen) HEIGHT else FONT_HEIGHT));
            return dims;
        },
        HostFn.PRINT => {
            const nx = if (args.len >= 2 and args[1].tag != .nil) try v.toNum(args[1]) else 0.0;
            const ny = if (args.len >= 3 and args[2].tag != .nil) try v.toNum(args[2]) else 0.0;
            const c = try mapColor(argAt(args, 3));
            if (std.math.isFinite(nx) and std.math.isFinite(ny)) {
                const sid = try v.valueToStr(argAt(args, 0));
                const str = v.getStr(sid);
                try v.chargeFuel(@max(1, @as(u32, @intCast(str.len)) * 2));
                var cx: i32 = @intFromFloat(@trunc(nx));
                var cy: i32 = @intFromFloat(@trunc(ny));
                const start_x = cx;
                for (str) |ch| {
                    if (ch == '\n') {
                        cx = start_x;
                        cy += FONT_HEIGHT;
                        continue;
                    }
                    var code: u8 = ch;
                    if (code >= 'a' and code <= 'z') code -= 0x20;
                    const gidx: usize = if (code >= 0x20 and code <= 0x5f) code - 0x20 else 0;
                    const glyph = FONT_4X6[gidx];
                    var ry: i32 = 0;
                    while (ry < FONT_HEIGHT) : (ry += 1) {
                        const row = glyph[@intCast(ry)];
                        var rx: i32 = 0;
                        while (rx < 3) : (rx += 1) {
                            if ((row & (@as(u8, 4) >> @intCast(rx))) != 0) {
                                setPixelIndex(cx + rx, cy + ry, c);
                            }
                        }
                    }
                    cx += FONT_WIDTH;
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.SPR => {
            if (sprite_w < 8 or sprite_h < 8) return lua.MultiVal.one(lua.Value.nil);
            const num_id = try v.toNum(argAt(args, 0));
            const nx = try v.toNum(argAt(args, 1));
            const ny = try v.toNum(argAt(args, 2));
            const raw_scale = if (args.len >= 4 and args[3].isTruthy()) try v.toNum(args[3]) else 1.0;
            const flip_x = args.len >= 5 and args[4].isTruthy();
            const flip_y = args.len >= 6 and args[5].isTruthy();
            if (!std.math.isFinite(num_id) or !std.math.isFinite(nx) or !std.math.isFinite(ny) or !std.math.isFinite(raw_scale)) {
                return lua.MultiVal.one(lua.Value.nil);
            }
            const cols: u32 = sprite_w / 8;
            const rows: u32 = sprite_h / 8;
            if (cols == 0 or rows == 0) return lua.MultiVal.one(lua.Value.nil);
            const max_sprites: i64 = @as(i64, cols) * @as(i64, rows);
            const trunc_id = @trunc(num_id);
            if (trunc_id < 0.0 or trunc_id >= @as(f64, @floatFromInt(max_sprites))) return lua.MultiVal.one(lua.Value.nil);
            const uidx: u32 = @intFromFloat(trunc_id);
            const sx0 = (uidx % cols) * 8;
            const sy0 = (uidx / cols) * 8;
            if (sy0 + 8 > sprite_h) return lua.MultiVal.one(lua.Value.nil);
            const ix: i64 = @intFromFloat(@trunc(nx));
            const iy: i64 = @intFromFloat(@trunc(ny));
            const sc: i64 = @max(1, @min(4, @as(i64, @intFromFloat(@trunc(raw_scale)))));
            if (ix + 8 * sc <= 0 or ix >= WIDTH or iy + 8 * sc <= 0 or iy >= HEIGHT) {
                try v.chargeFuel(1);
                return lua.MultiVal.one(lua.Value.nil);
            }
            try v.chargeFuel(16);
            var py: u32 = 0;
            while (py < 8) : (py += 1) {
                const sy = sy0 + (if (flip_y) 7 - py else py);
                var px: u32 = 0;
                while (px < 8) : (px += 1) {
                    const sx = sx0 + (if (flip_x) 7 - px else px);
                    const col = sprites[sy * sprite_w + sx];
                    if (palt_map[col & 0x0f] != 0) continue;
                    const mapped = pal_map[col & 0x0f] & 0x0f;
                    try drawRectFillRaw(@floatFromInt(ix + @as(i64, px) * sc), @floatFromInt(iy + @as(i64, py) * sc), @floatFromInt(sc), @floatFromInt(sc), mapped);
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PAL => {
            if (args.len == 0) {
                var i: u8 = 0;
                while (i < 16) : (i += 1) pal_map[i] = i;
            } else if (args.len >= 2) {
                const r0 = try v.toNum(args[0]);
                const r1 = try v.toNum(args[1]);
                if (std.math.isFinite(r0) and std.math.isFinite(r1)) {
                    pal_map[mod16(r0)] = mod16(r1);
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.PALT => {
            if (args.len == 0) {
                @memset(&palt_map, 0);
                palt_map[0] = 1;
            } else {
                const r = try v.toNum(args[0]);
                if (std.math.isFinite(r)) {
                    const is_false = args.len >= 2 and args[1].tag == .boolean and !args[1].asBool();
                    palt_map[mod16(r)] = if (is_false) 0 else 1;
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.BTN => {
            const b_f = if (args.len > 0 and args[0].tag != .nil) try v.toNum(args[0]) else 0.0;
            if (!std.math.isFinite(b_f)) return lua.MultiVal.one(lua.Value.fromBool(false));
            const b: i64 = @intFromFloat(@trunc(b_f));
            return lua.MultiVal.one(lua.Value.fromBool(b >= 0 and b < 16 and buttons[@intCast(b)] == 1));
        },
        HostFn.BTNP => {
            const b_f = if (args.len > 0 and args[0].tag != .nil) try v.toNum(args[0]) else 0.0;
            if (!std.math.isFinite(b_f)) return lua.MultiVal.one(lua.Value.fromBool(false));
            const b: i64 = @intFromFloat(@trunc(b_f));
            return lua.MultiVal.one(lua.Value.fromBool(b >= 0 and b < 16 and buttons[@intCast(b)] == 1 and prev_buttons[@intCast(b)] == 0));
        },
        HostFn.SFX => {
            if (audio_count < MAX_AUDIO_EVENTS) {
                const raw = if (args.len > 0 and args[0].tag != .nil) try v.toNum(args[0]) else 0.0;
                const id: i32 = if (std.math.isFinite(raw)) @intFromFloat(@trunc(raw)) else 0;
                audio_events[audio_count] = .{ .id = id, .frame = frame_count };
                audio_count += 1;
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.SAVE_DATA => {
            const idx_f = try v.toNum(argAt(args, 0));
            const val_f = try v.toNum(argAt(args, 1));
            if (std.math.isFinite(idx_f)) {
                const idx: i64 = @intFromFloat(@trunc(idx_f));
                if (idx >= 0 and idx < STORAGE_BYTES) {
                    const iv: i64 = if (std.math.isFinite(val_f)) @intFromFloat(@trunc(val_f)) else 0;
                    storage[@intCast(idx)] = @truncate(@as(u64, @bitCast(iv)));
                }
            }
            return lua.MultiVal.one(lua.Value.nil);
        },
        HostFn.LOAD_DATA => {
            const idx_f = try v.toNum(argAt(args, 0));
            if (!std.math.isFinite(idx_f)) return lua.MultiVal.one(lua.Value.fromNum(0.0));
            const idx: i64 = @intFromFloat(@trunc(idx_f));
            if (idx >= 0 and idx < STORAGE_BYTES) {
                return lua.MultiVal.one(lua.Value.fromNum(@floatFromInt(storage[@intCast(idx)])));
            }
            return lua.MultiVal.one(lua.Value.fromNum(0.0));
        },
        else => return lua.MultiVal.one(lua.Value.nil),
    }
}

fn registerDiskOsBuiltins() Vm.ExecError!void {
    try vm.registerSharedStdlib();
    try vm.setGlobal("clear", lua.Value.fromNative(HostFn.CLEAR));
    try vm.setGlobal("cls", lua.Value.fromNative(HostFn.CLEAR));
    try vm.setGlobal("point", lua.Value.fromNative(HostFn.POINT));
    try vm.setGlobal("pset", lua.Value.fromNative(HostFn.POINT));
    try vm.setGlobal("pget", lua.Value.fromNative(HostFn.PGET));
    try vm.setGlobal("color", lua.Value.fromNative(HostFn.COLOR));
    try vm.setGlobal("rect", lua.Value.fromNative(HostFn.RECT));
    try vm.setGlobal("rectFill", lua.Value.fromNative(HostFn.RECTFILL));
    try vm.setGlobal("rectfill", lua.Value.fromNative(HostFn.RECTFILL));
    try vm.setGlobal("circle", lua.Value.fromNative(HostFn.CIRCLE));
    try vm.setGlobal("circ", lua.Value.fromNative(HostFn.CIRCLE));
    try vm.setGlobal("circleFill", lua.Value.fromNative(HostFn.CIRCLEFILL));
    try vm.setGlobal("circfill", lua.Value.fromNative(HostFn.CIRCLEFILL));
    try vm.setGlobal("line", lua.Value.fromNative(HostFn.LINE));
    try vm.setGlobal("print", lua.Value.fromNative(HostFn.PRINT));
    try vm.setGlobal("screenSize", lua.Value.fromNative(HostFn.SCREEN_SIZE));
    try vm.setGlobal("fontSize", lua.Value.fromNative(HostFn.FONT_SIZE));
    try vm.setGlobal("spr", lua.Value.fromNative(HostFn.SPR));
    try vm.setGlobal("pal", lua.Value.fromNative(HostFn.PAL));
    try vm.setGlobal("palt", lua.Value.fromNative(HostFn.PALT));
    try vm.setGlobal("btn", lua.Value.fromNative(HostFn.BTN));
    try vm.setGlobal("btnp", lua.Value.fromNative(HostFn.BTNP));
    try vm.setGlobal("SFX", lua.Value.fromNative(HostFn.SFX));
    try vm.setGlobal("sfx", lua.Value.fromNative(HostFn.SFX));
    try vm.setGlobal("save_data", lua.Value.fromNative(HostFn.SAVE_DATA));
    try vm.setGlobal("load_data", lua.Value.fromNative(HostFn.LOAD_DATA));
    vm.snapshotInitialGlobals();
}

// ---------- .lk12 Parser ----------

fn hasUnsafePath(val: []const u8) bool {
    for (val) |c| {
        if (c < 0x20 or c == 0x7f or c == '/' or c == '\\') return true;
    }
    if (std.mem.indexOf(u8, val, "..") != null) return true;
    if (val.len >= 2 and ((val[0] >= 'a' and val[0] <= 'z') or (val[0] >= 'A' and val[0] <= 'Z')) and val[1] == ':') return true;
    return false;
}

fn hexNibble(c: u8) ?u8 {
    if (c >= '0' and c <= '9') return c - '0';
    if (c >= 'a' and c <= 'f') return c - 'a' + 10;
    if (c >= 'A' and c <= 'F') return c - 'A' + 10;
    return null;
}

// Only these complete, uncompressed DiskGame headers carry C:none as
// protocol syntax. A C: field in ordinary metadata is still a drive path.
fn isDiskGame(header: []const u8) bool {
    return std.mem.eql(u8, header, "LK12;OSData;DiskOS;DiskGame;V2;192x128;C:none;CLvl:0;") or
        std.mem.eql(u8, header, "LK12;OSData;DiskOS;DiskGame;V3;192x128;C:none;CLvl:0;") or
        std.mem.eql(u8, header, "LK12;OSData;DiskOS;DiskGame;V4;API_2;192x128;C:none;CLvl:0;");
}

// The 24 by 16 sheet has one hexadecimal byte per 8x8 sprite. Validate
// this separate plane even though drawing reads only the pixel indices.
fn validSpriteFlags(line: []const u8) bool {
    if (line.len < 768 or line.len > 1152 or line[0] != ';') return false;
    var fields = std.mem.splitScalar(u8, line[1..], ';');
    for (0..384) |_| {
        const field = fields.next() orelse return false;
        if (field.len == 0 or field.len > 2) return false;
        for (field) |ch| if (hexNibble(ch) == null) return false;
    }
    return fields.next() == null;
}

fn parseSpritesheet(data: []const u8, disk_game: bool) bool {
    sprite_w = 0;
    sprite_h = 0;
    var lines_buf: [MAX_SPR_DIM + 2][]const u8 = undefined;
    var line_count: usize = 0;

    var it = std.mem.splitScalar(u8, data, '\n');
    while (it.next()) |raw_line| {
        const line = std.mem.trim(u8, raw_line, " \t\r");
        if (line.len == 0) continue;
        if (line_count >= lines_buf.len) return false;
        lines_buf[line_count] = line;
        line_count += 1;
    }
    if (line_count == 0) return !disk_game;
    if (disk_game) {
        if (!std.mem.eql(u8, lines_buf[0], "LK12;GPUIMG;192x128;") or line_count != 130) return false;
        if (!validSpriteFlags(lines_buf[129])) return false;
        for (lines_buf[1..129], 0..) |row, y| {
            if (row.len != 192) return false;
            for (row, 0..) |ch, x| sprites[y * 192 + x] = hexNibble(ch) orelse return false;
        }
        sprite_w = 192;
        sprite_h = 128;
        return true;
    }

    var start_idx: usize = 0;
    var decl_w: usize = 0;
    var decl_h: usize = 0;
    // Check optional WxH header on first non-empty line
    const first = lines_buf[0];
    if (std.mem.indexOfAny(u8, first, "xX")) |xpos| {
        const ws = first[0..xpos];
        const hs = first[xpos + 1 ..];
        if (ws.len > 0 and hs.len > 0) {
            if (std.fmt.parseInt(usize, ws, 10)) |w| {
                if (std.fmt.parseInt(usize, hs, 10)) |h| {
                    if (w == 0 or h == 0 or w > MAX_SPR_DIM or h > MAX_SPR_DIM) return false;
                    decl_w = w;
                    decl_h = h;
                    start_idx = 1;
                } else |_| {}
            } else |_| {}
        }
    }

    const row_lines = lines_buf[start_idx..line_count];
    if (row_lines.len == 0) {
        sprite_w = @intCast(decl_w);
        sprite_h = @intCast(decl_h);
        @memset(sprites[0 .. sprite_w * sprite_h], 0);
        return true;
    }
    const w = if (decl_w > 0) decl_w else row_lines[0].len;
    const h = if (decl_h > 0) decl_h else row_lines.len;
    if (w == 0 or h == 0 or w > MAX_SPR_DIM or h > MAX_SPR_DIM) return false;
    if (row_lines.len > h) return false;
    @memset(sprites[0 .. w * h], 0);
    for (row_lines, 0..) |rl, y| {
        if (rl.len > w) return false;
        for (rl, 0..) |ch, x| {
            const nib = hexNibble(ch) orelse return false;
            sprites[y * w + x] = nib;
        }
    }
    sprite_w = @intCast(w);
    sprite_h = @intCast(h);
    return true;
}

// ---------- Exported Canonical Plaza ABI v1 ----------

pub export fn plaza_abi_version() u32 {
    return 1;
}

pub export fn liko12_reset() void {
    @memset(&fb_idx, 0);
    @memset(&fb_rgba, 0);
    @memset(&storage, 0);
    var i: u8 = 0;
    while (i < 16) : (i += 1) {
        pal_map[i] = i;
        palt_map[i] = 0;
    }
    palt_map[0] = 1;
    draw_color = 15;
    @memset(&buttons, 0);
    @memset(&prev_buttons, 0);
    audio_count = 0;
    frame_count = 0;
    halted = false;
    frame_dirty = true;
    last_error = 0;
    loaded = false;
    sprite_w = 0;
    sprite_h = 0;
    vm.init();
    vm.rng_state = 0x85ebca6b;
    vm.use_mulberry32 = false;
}

pub export fn liko12_load_rom(len: u32) u32 {
    if (len == 0 or len > MAX_ROM_BYTES) {
        last_error = ERR_INVALID_MAGIC;
        return ERR_INVALID_MAGIC;
    }
    rom_len = len;
    const raw = rom_buf[0..rom_len];

    // Reject LuaJIT / Lua bytecode
    if (raw.len >= 3 and raw[0] == 0x1b and ((raw[1] == 'L' and raw[2] == 'J') or (raw[1] == 'L' and raw[2] == 'u'))) {
        last_error = ERR_BYTECODE_FORBIDDEN;
        return ERR_BYTECODE_FORBIDDEN;
    }
    // Reject null bytes
    for (raw) |b| {
        if (b == 0) {
            last_error = ERR_BINARY_OR_NULL;
            return ERR_BINARY_OR_NULL;
        }
    }
    // Validate UTF-8
    if (!std.unicode.utf8ValidateSlice(raw)) {
        last_error = ERR_INVALID_UTF8;
        return ERR_INVALID_UTF8;
    }

    // Parse header line
    const first_nl = std.mem.indexOfScalar(u8, raw, '\n') orelse raw.len;
    const header = std.mem.trimEnd(u8, raw[0..first_nl], "\r");
    if (!std.mem.startsWith(u8, header, "LK12;OSData;") and !std.mem.startsWith(u8, header, "LK12;OSGame;")) {
        last_error = ERR_INVALID_MAGIC;
        return ERR_INVALID_MAGIC;
    }
    const disk_game = isDiskGame(header);
    if (!disk_game) {
        var h_it = std.mem.splitScalar(u8, header, ';');
        _ = h_it.next();
        _ = h_it.next();
        while (h_it.next()) |seg| {
            const unsafe = if (std.mem.indexOfScalar(u8, seg, '=')) |eq|
                hasUnsafePath(std.mem.trim(u8, seg[0..eq], " ")) or hasUnsafePath(std.mem.trim(u8, seg[eq + 1 ..], " "))
            else
                hasUnsafePath(std.mem.trim(u8, seg, " "));
            if (unsafe) {
                last_error = ERR_PATH_TRAVERSAL;
                return ERR_PATH_TRAVERSAL;
            }
        }
        if (std.mem.startsWith(u8, header, "LK12;OSData;DiskOS;DiskGame;")) {
            last_error = ERR_INVALID_MAGIC;
            return ERR_INVALID_MAGIC;
        }
    }

    // Parse ___section___ blocks
    var sec_names: [MAX_SECTIONS][]const u8 = undefined;
    var sec_count: usize = 0;
    var lua_start: usize = 0;
    var lua_end: usize = 0;
    var has_lua = false;
    var spr_start: usize = 0;
    var spr_end: usize = 0;
    var has_spr = false;

    var cur_name: []const u8 = "";
    var cur_body_start: usize = 0;
    var in_sec = false;

    var pos: usize = if (first_nl < raw.len) first_nl + 1 else raw.len;
    while (pos <= raw.len) {
        const line_end = if (pos < raw.len) (std.mem.indexOfScalarPos(u8, raw, pos, '\n') orelse raw.len) else raw.len;
        const line_raw = raw[pos..line_end];
        const line = std.mem.trimEnd(u8, line_raw, "\r");
        if (line.len >= 7 and std.mem.startsWith(u8, line, "___") and std.mem.endsWith(u8, line, "___")) {
            const sname = line[3 .. line.len - 3];
            // Validate section name [a-zA-Z0-9_-]+
            if (sname.len == 0 or sname.len > 64) {
                last_error = ERR_INVALID_SECTION;
                return ERR_INVALID_SECTION;
            }
            for (sname) |sc| {
                const ok = (sc >= 'a' and sc <= 'z') or (sc >= 'A' and sc <= 'Z') or (sc >= '0' and sc <= '9') or sc == '_' or sc == '-';
                if (!ok) {
                    last_error = ERR_INVALID_SECTION;
                    return ERR_INVALID_SECTION;
                }
            }
            if (in_sec) {
                const body_end = if (pos > 0) pos - 1 else 0;
                if (std.mem.eql(u8, cur_name, "luacode")) {
                    lua_start = cur_body_start;
                    lua_end = body_end;
                    has_lua = true;
                } else if (std.mem.eql(u8, cur_name, "spritesheet")) {
                    spr_start = cur_body_start;
                    spr_end = body_end;
                    has_spr = true;
                }
            }
            for (sec_names[0..sec_count]) |prev| {
                if (std.mem.eql(u8, prev, sname)) {
                    last_error = ERR_DUPLICATE_SECTION;
                    return ERR_DUPLICATE_SECTION;
                }
            }
            if (sec_count >= MAX_SECTIONS) {
                last_error = ERR_TOO_MANY_SECTIONS;
                return ERR_TOO_MANY_SECTIONS;
            }
            sec_names[sec_count] = sname;
            sec_count += 1;
            cur_name = sname;
            cur_body_start = if (line_end < raw.len) line_end + 1 else raw.len;
            in_sec = true;
        }
        if (line_end >= raw.len) break;
        pos = line_end + 1;
    }
    if (in_sec) {
        if (std.mem.eql(u8, cur_name, "luacode")) {
            lua_start = cur_body_start;
            lua_end = raw.len;
            has_lua = true;
        } else if (std.mem.eql(u8, cur_name, "spritesheet")) {
            spr_start = cur_body_start;
            spr_end = raw.len;
            has_spr = true;
        }
    }

    if (!has_lua) {
        last_error = ERR_MISSING_LUACODE;
        return ERR_MISSING_LUACODE;
    }

    // Preserve storage across reset? No, adapter preserves storage when preserveStorage=true via save/restore or copy.
    // Reset runtime state
    @memset(&fb_idx, 0);
    var i: u8 = 0;
    while (i < 16) : (i += 1) {
        pal_map[i] = i;
        palt_map[i] = 0;
    }
    palt_map[0] = 1;
    draw_color = 15;
    @memset(&buttons, 0);
    @memset(&prev_buttons, 0);
    audio_count = 0;
    frame_count = 0;
    halted = false;
    frame_dirty = true;
    last_error = 0;

    if (has_spr) {
        const sheet = if (spr_end > spr_start) raw[spr_start..spr_end] else raw[0..0];
        if (!parseSpritesheet(sheet, disk_game)) {
            last_error = ERR_INVALID_SPRITESHEET;
            return ERR_INVALID_SPRITESHEET;
        }
    } else {
        sprite_w = 0;
        sprite_h = 0;
    }

    vm.init();
    vm.rng_state = 0x85ebca6b;
    vm.use_mulberry32 = false;
    vm.max_fuel = 250_000;
    vm.setHost(null, &hostCall);

    registerDiskOsBuiltins() catch |e| {
        const code = @intFromEnum(Vm.errToCode(e));
        last_error = code;
        return code;
    };

    const code_slice = if (lua_end >= lua_start) raw[lua_start..lua_end] else raw[0..0];
    vm.parse(code_slice) catch |e| {
        const code = @intFromEnum(Vm.errToCode(e));
        last_error = code;
        return code;
    };

    // Run top-level chunk + _init()
    vm.fuel_used = 0;
    _ = vm.runChunk() catch |e| {
        const code = @intFromEnum(Vm.errToCode(e));
        last_error = code;
        halted = true;
        return code;
    };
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

pub export fn liko12_run_frame(max_fuel: u32) u32 {
    if (!loaded or halted) return if (last_error != 0) last_error else @intFromEnum(lua.ErrCode.runtime_error);
    vm.max_fuel = if (max_fuel > 0) max_fuel else 250_000;
    vm.fuel_used = 0;
    vm.gcStrings();
    vm.total_alloc = vm.countLiveAlloc();
    if (vm.total_alloc > 16384) {
        halted = true;
        last_error = @intFromEnum(lua.ErrCode.alloc_limit);
        return last_error;
    }

    const upd = vm.getGlobal("_update");
    if (upd.tag == .func) {
        _ = vm.callValue(upd, &[_]lua.Value{lua.Value.fromNum(1.0 / 60.0)}) catch |e| {
            halted = true;
            last_error = @intFromEnum(Vm.errToCode(e));
            return last_error;
        };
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
    @memcpy(&prev_buttons, &buttons);
    return 0;
}

pub export fn liko12_step(max_fuel: u32) u32 {
    return liko12_run_frame(max_fuel);
}

pub export fn liko12_set_button(btn: u32, pressed: u32) void {
    if (btn < 16) buttons[btn] = if (pressed != 0) 1 else 0;
}

pub export fn liko12_set_input(mask: u32) void {
    var i: u5 = 0;
    while (i < 16) : (i += 1) {
        buttons[i] = if ((mask & (@as(u32, 1) << i)) != 0) 1 else 0;
    }
}

pub export fn liko12_render_rgba() void {
    var i: usize = 0;
    while (i < FB_PIXELS) : (i += 1) {
        const p: usize = @as(usize, fb_idx[i] & 0x0f) * 3;
        const o = i * 4;
        fb_rgba[o] = LIKO12_PALETTE[p];
        fb_rgba[o + 1] = LIKO12_PALETTE[p + 1];
        fb_rgba[o + 2] = LIKO12_PALETTE[p + 2];
        fb_rgba[o + 3] = 255;
    }
}

pub export fn liko12_save_state() u32 {
    if (!loaded) return 0;
    var pos: usize = 0;
    // Header: "LK12" (4) + frame_count (4) + rng_state (4) + draw_color (1) + halted (1) + audio_count (2) = 16
    if (pos + 16 + FB_PIXELS + STORAGE_BYTES + 16 + 16 + 16 + 16 + audio_count * 8 > STATE_CAP) return 0;
    @memcpy(state_buf[0..4], "LK12");
    std.mem.writeInt(u32, state_buf[4..8], frame_count, .little);
    std.mem.writeInt(u32, state_buf[8..12], vm.rng_state, .little);
    state_buf[12] = draw_color;
    state_buf[13] = if (halted) 1 else 0;
    std.mem.writeInt(u16, state_buf[14..16], @intCast(audio_count), .little);
    pos = 16;

    @memcpy(state_buf[pos .. pos + FB_PIXELS], &fb_idx);
    pos += FB_PIXELS;
    @memcpy(state_buf[pos .. pos + STORAGE_BYTES], &storage);
    pos += STORAGE_BYTES;
    @memcpy(state_buf[pos .. pos + 16], &pal_map);
    pos += 16;
    @memcpy(state_buf[pos .. pos + 16], &palt_map);
    pos += 16;
    @memcpy(state_buf[pos .. pos + 16], &buttons);
    pos += 16;
    @memcpy(state_buf[pos .. pos + 16], &prev_buttons);
    pos += 16;

    var ai: u32 = 0;
    while (ai < audio_count) : (ai += 1) {
        std.mem.writeInt(i32, state_buf[pos..][0..4], audio_events[ai].id, .little);
        std.mem.writeInt(u32, state_buf[pos + 4 ..][0..4], audio_events[ai].frame, .little);
        pos += 8;
    }

    const vm_len = vm.serializeVmState(state_buf[pos..]) orelse return 0;
    pos += vm_len;
    state_len = @intCast(pos);
    return state_len;
}

pub export fn liko12_load_state(len: u32) u32 {
    if (!loaded or len < 16 + FB_PIXELS + STORAGE_BYTES + 64 or len > STATE_CAP) return 1;
    if (!std.mem.eql(u8, state_buf[0..4], "LK12")) return 1;
    const next_frame = std.mem.readInt(u32, state_buf[4..8], .little);
    const next_rng = std.mem.readInt(u32, state_buf[8..12], .little);
    const next_dc = state_buf[12];
    const next_halted = state_buf[13] != 0;
    const next_ac = std.mem.readInt(u16, state_buf[14..16], .little);
    if (next_dc >= 16 or next_ac > MAX_AUDIO_EVENTS) return 1;

    var pos: usize = 16;
    const fb_off = pos;
    pos += FB_PIXELS;
    const st_off = pos;
    pos += STORAGE_BYTES;
    const pal_off = pos;
    pos += 16;
    const palt_off = pos;
    pos += 16;
    const btn_off = pos;
    pos += 16;
    const pbtn_off = pos;
    pos += 16;

    const aud_sz = @as(usize, next_ac) * 8;
    if (aud_sz > len - pos) return 1;
    const aud_off = pos;
    pos += aud_sz;

    if (!vm.validateVmState(state_buf[pos..len])) return 1;
    if (!vm.deserializeVmState(state_buf[pos..len])) return 1;

    @memcpy(&fb_idx, state_buf[fb_off .. fb_off + FB_PIXELS]);
    @memcpy(&storage, state_buf[st_off .. st_off + STORAGE_BYTES]);
    @memcpy(&pal_map, state_buf[pal_off .. pal_off + 16]);
    @memcpy(&palt_map, state_buf[palt_off .. palt_off + 16]);
    @memcpy(&buttons, state_buf[btn_off .. btn_off + 16]);
    @memcpy(&prev_buttons, state_buf[pbtn_off .. pbtn_off + 16]);

    var ai: usize = 0;
    while (ai < next_ac) : (ai += 1) {
        const o = aud_off + ai * 8;
        audio_events[ai] = .{
            .id = std.mem.readInt(i32, state_buf[o..][0..4], .little),
            .frame = std.mem.readInt(u32, state_buf[o + 4 ..][0..4], .little),
        };
    }
    audio_count = next_ac;
    frame_count = next_frame;
    vm.rng_state = next_rng;
    draw_color = next_dc;
    halted = next_halted;
    frame_dirty = true;
    last_error = 0;
    return 0;
}

pub export fn liko12_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba);
}
pub export fn liko12_get_fb_len() u32 {
    return FB_PIXELS * 4;
}
pub export fn liko12_get_fb_idx_ptr() u32 {
    return @intFromPtr(&fb_idx);
}
pub export fn liko12_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}
pub export fn liko12_get_rom_cap() u32 {
    return MAX_ROM_BYTES;
}
pub export fn liko12_get_storage_ptr() u32 {
    return @intFromPtr(&storage);
}
pub export fn liko12_get_storage_len() u32 {
    return STORAGE_BYTES;
}
pub export fn liko12_get_audio_ptr() u32 {
    return @intFromPtr(&audio_events);
}
pub export fn liko12_get_audio_count() u32 {
    return audio_count;
}
pub export fn liko12_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}
pub export fn liko12_get_state_len() u32 {
    return state_len;
}
pub export fn liko12_get_state_cap() u32 {
    return STATE_CAP;
}
pub export fn liko12_get_pc() u32 {
    return 0;
}
pub export fn liko12_get_frame_count() u32 {
    return frame_count;
}
pub export fn liko12_get_fuel_used() u32 {
    return vm.fuel_used;
}
pub export fn liko12_get_draw_color() u32 {
    return draw_color;
}
pub export fn liko12_get_rng_state() u32 {
    return vm.rng_state;
}
pub export fn liko12_get_global_count() u32 {
    if (vm.globals_table == 0 or vm.globals_table > vm.table_count) return 0;
    return vm.tables[vm.globals_table - 1].len;
}
pub export fn liko12_get_func_count() u32 {
    return vm.func_count;
}
pub export fn liko12_get_halted() u32 {
    return if (halted) 1 else 0;
}
pub export fn liko12_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}
pub export fn liko12_clear_frame_dirty() void {
    frame_dirty = false;
}
pub export fn liko12_get_last_error() u32 {
    return last_error;
}
pub export fn liko12_read_byte(offset: u32) u32 {
    if (offset < FB_PIXELS) return fb_idx[offset];
    if (offset < FB_PIXELS + STORAGE_BYTES) return storage[offset - FB_PIXELS];
    return 0;
}
