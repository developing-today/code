// Clean-room Uxn CPU + default-deny Varvara device core
// Compiled with Zig 0.16.0 to import-free wasm32-freestanding WebAssembly.
// Zero third-party code, zero host imports, zero heap allocator.
// SPDX-License-Identifier: MIT

const RAM_LEN: u32 = 65_536;
const LOAD_ADDR: u16 = 0x0100;
const MAX_ROM_BYTES: u32 = RAM_LEN - LOAD_ADDR; // 65,280
const STACK_LEN: u32 = 256;
const DEV_LEN: u32 = 256;
const WIDTH: u32 = 256;
const HEIGHT: u32 = 160;
const PIXELS: u32 = WIDTH * HEIGHT; // 40,960
const FB_LEN: u32 = PIXELS * 4; // 163,840
const MAX_AUDIO_EVENTS: u32 = 256;
const DENIAL_SLOTS: u32 = 9;

const VECTOR_RESET: u8 = 0;
const VECTOR_SCREEN: u8 = 1;
const VECTOR_CONTROLLER: u8 = 2;
const VECTOR_MOUSE: u8 = 3;

const ERR_NONE: u32 = 0;
const ERR_EMPTY_ROM: u32 = 1;
const ERR_ROM_TOO_LARGE: u32 = 2;
const ERR_BAD_STATE_HEADER: u32 = 3;
const ERR_FUEL_EXHAUSTED: u32 = 4;

const STATE_MAGIC: u32 = 0x55584E31; // "UXN1"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_LEN: u32 = 128;
const AUDIO_EVENT_BYTES: u32 = 16;
const AUDIO_RING_BYTES: u32 = MAX_AUDIO_EVENTS * AUDIO_EVENT_BYTES; // 4,096
const STATE_LEN: u32 =
    STATE_HEADER_LEN +
    RAM_LEN +
    STACK_LEN +
    STACK_LEN +
    DEV_LEN +
    PIXELS +
    PIXELS +
    AUDIO_RING_BYTES; // 152,448

const AudioEvent = extern struct {
    channel: u8,
    pitch: u8,
    volume: u8,
    _pad0: u8,
    adsr: u16,
    length: u16,
    addr: u16,
    _pad1: u16,
    frame_count: u32,
};

comptime {
    if (@sizeOf(AudioEvent) != AUDIO_EVENT_BYTES) {
        @compileError("AudioEvent must be exactly 16 bytes");
    }
}

const DEFAULT_PAL_R = [4]u8{ 0x0f, 0xff, 0x00, 0xaa };
const DEFAULT_PAL_G = [4]u8{ 0x17, 0xff, 0xaa, 0x55 };
const DEFAULT_PAL_B = [4]u8{ 0x2a, 0xff, 0xcc, 0xee };

const BLEND_TABLE = [16][4]u8{
    .{ 0, 0, 0, 0 },
    .{ 0, 1, 2, 3 },
    .{ 0, 2, 3, 1 },
    .{ 0, 3, 1, 2 },
    .{ 1, 0, 1, 1 },
    .{ 1, 1, 1, 1 },
    .{ 1, 2, 1, 2 },
    .{ 1, 3, 1, 3 },
    .{ 2, 0, 2, 2 },
    .{ 2, 1, 2, 1 },
    .{ 2, 2, 2, 2 },
    .{ 2, 3, 2, 3 },
    .{ 3, 0, 3, 3 },
    .{ 3, 1, 3, 1 },
    .{ 3, 2, 3, 2 },
    .{ 3, 3, 3, 3 },
};

// Static linear memory buffers (zero allocator).
var ram: [RAM_LEN]u8 = [_]u8{0} ** RAM_LEN;
var rom_buf: [MAX_ROM_BYTES]u8 = [_]u8{0} ** MAX_ROM_BYTES;
var wst: [STACK_LEN]u8 = [_]u8{0} ** STACK_LEN;
var rst: [STACK_LEN]u8 = [_]u8{0} ** STACK_LEN;
var dev: [DEV_LEN]u8 = [_]u8{0} ** DEV_LEN;
var bg: [PIXELS]u8 = [_]u8{0} ** PIXELS;
var fg: [PIXELS]u8 = [_]u8{0} ** PIXELS;
var fb_rgba: [FB_LEN]u8 = [_]u8{0} ** FB_LEN;
var pal_rgb: [12]u8 = [_]u8{0} ** 12; // [r0..r3, g0..g3, b0..b3]
var audio_ring: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var denial_counts: [DENIAL_SLOTS]u32 = [_]u32{0} ** DENIAL_SLOTS;
var state_buf: [STATE_LEN]u8 = [_]u8{0} ** STATE_LEN;

var rom_len: u32 = 0;
var pc: u16 = LOAD_ADDR;
var wst_ptr: u8 = 0;
var rst_ptr: u8 = 0;
var vector_active: bool = true;
var vector_kind: u8 = VECTOR_RESET;
var reset_done: bool = false;
var exited: bool = false;
var exit_code: u8 = 0;
var halted: bool = false;
var frame_count: u32 = 0;
var cycles: u64 = 0;
var fuel_used: u32 = 0;
var frame_dirty: bool = true;
var fb_stale: bool = true;
var pending_ctrl_vector: bool = false;
var pending_mouse_vector: bool = false;
var audio_count: u32 = 0;
var denials_total: u32 = 0;
var last_error: u32 = ERR_NONE;

const MAX_TELEMETRY_EVENTS: u32 = 64;
const TelemetryEvent = extern struct {
    frame_count: u32,
    kind: u8,
    flags: u8,
    board_id: u16,
    value_lo: u32,
    value_hi: i32,
    aux1: i32,
    aux2: i32,
};
var telemetry_enabled: bool = false;
var telemetry_ring: [MAX_TELEMETRY_EVENTS]TelemetryEvent = undefined;
var telemetry_count: u32 = 0;

inline fn devPeek16(addr: u8) u16 {
    const hi: u16 = dev[addr];
    const lo: u16 = dev[addr +% 1];
    return (hi << 8) | lo;
}

inline fn devPoke16(addr: u8, val: u16) void {
    dev[addr] = @truncate(val >> 8);
    dev[addr +% 1] = @truncate(val);
}

inline fn expandNibble(n: u4) u8 {
    const v: u8 = n;
    return (v << 4) | v;
}

fn resetPalette() void {
    for (0..4) |i| {
        pal_rgb[i] = DEFAULT_PAL_R[i];
        pal_rgb[4 + i] = DEFAULT_PAL_G[i];
        pal_rgb[8 + i] = DEFAULT_PAL_B[i];
    }
}

fn updatePaletteFromDev() void {
    const r = devPeek16(0x08);
    const g = devPeek16(0x0a);
    const b = devPeek16(0x0c);
    for (0..4) |i| {
        const shift: u4 = @intCast((3 - i) * 4);
        pal_rgb[i] = expandNibble(@truncate(r >> shift));
        pal_rgb[4 + i] = expandNibble(@truncate(g >> shift));
        pal_rgb[8 + i] = expandNibble(@truncate(b >> shift));
    }
    frame_dirty = true;
    fb_stale = true;
}

inline fn deniedSlot(port: u8) ?usize {
    if (port == 0x02 or port == 0x03) return 0; // system.expansion
    return switch (port & 0xf0) {
        0x10 => 1, // console
        0x70 => 2, // reserved-0x70
        0xa0 => 3, // file0
        0xb0 => 4, // file1
        0xc0 => 5, // datetime
        0xd0 => 6, // reserved-0xd0
        0xe0 => 7, // reserved-0xe0
        0xf0 => if (telemetry_enabled) null else 8, // reserved-0xf0 (default-denied unless opted in)
        else => null,
    };
}

inline fn recordDenial(slot: usize) void {
    denials_total +%= 1;
    denial_counts[slot] +%= 1;
}

inline fn putPixel(layer: *[PIXELS]u8, x: i32, y: i32, color: u8) void {
    if (x < 0 or x >= @as(i32, WIDTH) or y < 0 or y >= @as(i32, HEIGHT)) return;
    const idx: usize = @intCast(@as(u32, @intCast(y)) * WIDTH + @as(u32, @intCast(x)));
    layer[idx] = color & 3;
    frame_dirty = true;
    fb_stale = true;
}

fn handleScreenPixel(ctrl: u8) void {
    const x: i32 = @as(i16, @bitCast(devPeek16(0x28)));
    const y: i32 = @as(i16, @bitCast(devPeek16(0x2a)));
    const color: u8 = ctrl & 0x03;
    const is_fg = (ctrl & 0x40) != 0;
    const is_fill = (ctrl & 0x80) != 0;
    const flip_x = (ctrl & 0x10) != 0;
    const flip_y = (ctrl & 0x20) != 0;
    const layer = if (is_fg) &fg else &bg;

    if (is_fill) {
        const w_i32: i32 = @intCast(WIDTH);
        const h_i32: i32 = @intCast(HEIGHT);
        const x0: i32 = if (flip_x) @max(0, x) else 0;
        const x1: i32 = if (flip_x) w_i32 else @min(w_i32, x);
        const y0: i32 = if (flip_y) @max(0, y) else 0;
        const y1: i32 = if (flip_y) h_i32 else @min(h_i32, y);
        if (x0 < x1 and y0 < y1) {
            var py: usize = @intCast(y0);
            const py_end: usize = @intCast(y1);
            const px0: usize = @intCast(x0);
            const px1: usize = @intCast(x1);
            while (py < py_end) : (py += 1) {
                const row = py * WIDTH;
                @memset(layer[row + px0 .. row + px1], color);
            }
        }
        frame_dirty = true;
        fb_stale = true;
    } else {
        putPixel(layer, x, y, color);
        const auto = dev[0x26];
        if ((auto & 0x01) != 0) devPoke16(0x28, @bitCast(@as(i16, @truncate(x +% 1))));
        if ((auto & 0x02) != 0) devPoke16(0x2a, @bitCast(@as(i16, @truncate(y +% 1))));
    }
}

fn drawSprite1bpp(layer: *[PIXELS]u8, x: i32, y: i32, addr: u16, ctrl: u8) void {
    const flip_x = (ctrl & 0x10) != 0;
    const flip_y = (ctrl & 0x20) != 0;
    const color: usize = ctrl & 0x0f;
    const opaque_mode = (color % 5) != 0;
    const row_table = BLEND_TABLE[color];
    var v: u16 = 0;
    while (v < 8) : (v += 1) {
        const ch = ram[addr +% v];
        const py: i32 = y + @as(i32, if (flip_y) 7 - @as(i32, v) else @as(i32, v));
        var h: u3 = 0;
        while (true) {
            const shift: u3 = 7 - h;
            const bit: usize = (ch >> shift) & 1;
            if (opaque_mode or bit != 0) {
                const px: i32 = x + @as(i32, if (flip_x) 7 - @as(i32, h) else @as(i32, h));
                putPixel(layer, px, py, row_table[bit]);
            }
            if (h == 7) break;
            h += 1;
        }
    }
}

fn drawSprite2bpp(layer: *[PIXELS]u8, x: i32, y: i32, addr: u16, ctrl: u8) void {
    const flip_x = (ctrl & 0x10) != 0;
    const flip_y = (ctrl & 0x20) != 0;
    const color: usize = ctrl & 0x0f;
    const opaque_mode = (color % 5) != 0;
    const row_table = BLEND_TABLE[color];
    var v: u16 = 0;
    while (v < 8) : (v += 1) {
        const ch1 = ram[addr +% v];
        const ch2 = ram[addr +% v +% 8];
        const py: i32 = y + @as(i32, if (flip_y) 7 - @as(i32, v) else @as(i32, v));
        var h: u3 = 0;
        while (true) {
            const shift: u3 = 7 - h;
            const ch: usize = ((ch1 >> shift) & 1) | (((ch2 >> shift) & 1) << 1);
            if (opaque_mode or ch != 0) {
                const px: i32 = x + @as(i32, if (flip_x) 7 - @as(i32, h) else @as(i32, h));
                putPixel(layer, px, py, row_table[ch]);
            }
            if (h == 7) break;
            h += 1;
        }
    }
}

fn handleScreenSprite(ctrl: u8) void {
    const auto = dev[0x26];
    const auto_x = (auto & 0x01) != 0;
    const auto_y = (auto & 0x02) != 0;
    const auto_addr = (auto & 0x04) != 0;
    const count: u32 = @as(u32, (auto >> 4) & 0x0f) + 1;
    const is_2bpp = (ctrl & 0x80) != 0;
    const is_fg = (ctrl & 0x40) != 0;
    const flip_x = (ctrl & 0x10) != 0;
    const flip_y = (ctrl & 0x20) != 0;
    const layer = if (is_fg) &fg else &bg;

    var x: i32 = @as(i16, @bitCast(devPeek16(0x28)));
    var y: i32 = @as(i16, @bitCast(devPeek16(0x2a)));
    var addr: u16 = devPeek16(0x2c);
    const step_addr: u16 = if (is_2bpp) 16 else 8;
    const dx: i32 = if (auto_y) (if (flip_x) @as(i32, -8) else 8) else 0;
    const dy: i32 = if (auto_x) (if (flip_y) @as(i32, -8) else 8) else 0;

    var i: u32 = 0;
    while (i < count) : (i += 1) {
        if (is_2bpp) {
            drawSprite2bpp(layer, x, y, addr, ctrl);
        } else {
            drawSprite1bpp(layer, x, y, addr, ctrl);
        }
        x +%= dx;
        y +%= dy;
        if (auto_addr) addr +%= step_addr;
    }

    if (auto_x) {
        const cur_x: i32 = @as(i16, @bitCast(devPeek16(0x28)));
        const step_x: i32 = if (flip_x) -8 else 8;
        devPoke16(0x28, @bitCast(@as(i16, @truncate(cur_x +% step_x))));
    }
    if (auto_y) {
        const cur_y: i32 = @as(i16, @bitCast(devPeek16(0x2a)));
        const step_y: i32 = if (flip_y) -8 else 8;
        devPoke16(0x2a, @bitCast(@as(i16, @truncate(cur_y +% step_y))));
    }
    if (auto_addr) devPoke16(0x2c, addr);
}

fn handleDei(port: u8) u8 {
    if (deniedSlot(port)) |slot| {
        recordDenial(slot);
        return 0;
    }
    return switch (port) {
        0x04 => wst_ptr,
        0x05 => rst_ptr,
        0x22 => @truncate(WIDTH >> 8),
        0x23 => @truncate(WIDTH),
        0x24 => @truncate(HEIGHT >> 8),
        0x25 => @truncate(HEIGHT),
        else => dev[port],
    };
}

fn handleDeo(port: u8, val: u8) void {
    if (deniedSlot(port)) |slot| {
        recordDenial(slot);
        return;
    }
    dev[port] = val;

    if (port == 0x04) {
        wst_ptr = val;
    } else if (port == 0x05) {
        rst_ptr = val;
    } else if (port >= 0x08 and port <= 0x0d) {
        updatePaletteFromDev();
    } else if (port == 0x0f and val != 0) {
        exit_code = val;
        exited = true;
        halted = true;
        vector_active = false;
    } else if (port == 0x2e) {
        handleScreenPixel(val);
    } else if (port == 0x2f) {
        handleScreenSprite(val);
    } else if (port >= 0x30 and port <= 0x6f and (port & 0x0f) == 0x0f) {
        const base: u8 = port & 0xf0;
        const channel: u8 = (base - 0x30) >> 4;
        const ev = AudioEvent{
            .channel = channel,
            .pitch = val,
            .volume = dev[base + 0x0e],
            ._pad0 = 0,
            .adsr = devPeek16(base + 0x08),
            .length = devPeek16(base + 0x0a),
            .addr = devPeek16(base + 0x0c),
            ._pad1 = 0,
            .frame_count = frame_count,
        };
        if (audio_count >= MAX_AUDIO_EVENTS) {
            var j: usize = 0;
            while (j + 1 < MAX_AUDIO_EVENTS) : (j += 1) {
                audio_ring[j] = audio_ring[j + 1];
            }
            audio_ring[MAX_AUDIO_EVENTS - 1] = ev;
        } else {
            audio_ring[audio_count] = ev;
            audio_count += 1;
        }
    } else if (telemetry_enabled and port == 0xff and val != 0) {
        const raw_lo: u32 = (@as(u32, dev[0xf4]) << 24) |
            (@as(u32, dev[0xf5]) << 16) |
            (@as(u32, dev[0xf6]) << 8) |
            @as(u32, dev[0xf7]);
        const raw_hi: u32 = (@as(u32, dev[0xf8]) << 24) |
            (@as(u32, dev[0xf9]) << 16) |
            (@as(u32, dev[0xfa]) << 8) |
            @as(u32, dev[0xfb]);
        const ev = TelemetryEvent{
            .frame_count = frame_count,
            .kind = dev[0xf0],
            .flags = dev[0xf1],
            .board_id = devPeek16(0xf2),
            .value_lo = raw_lo,
            .value_hi = @bitCast(raw_hi),
            .aux1 = @as(i16, @bitCast(devPeek16(0xfc))),
            .aux2 = @as(i8, @bitCast(dev[0xfe])),
        };
        if (telemetry_count < MAX_TELEMETRY_EVENTS) {
            telemetry_ring[telemetry_count] = ev;
            telemetry_count += 1;
        }
    }
}

const StepOutcome = struct {
    executed: bool,
    brk: bool,
};

fn executeOneInstruction() StepOutcome {
    if (!vector_active or exited) {
        return .{ .executed = false, .brk = false };
    }

    const op = ram[pc];
    pc +%= 1;
    cycles += 1;
    fuel_used += 1;

    // Immediate / special opcodes.
    switch (op) {
        0x00 => { // BRK
            vector_active = false;
            if (vector_kind == VECTOR_RESET) {
                reset_done = true;
            }
            return .{ .executed = true, .brk = true };
        },
        0x20 => { // JCI
            const off: u16 = (@as(u16, ram[pc]) << 8) | ram[pc +% 1];
            pc +%= 2;
            wst_ptr -%= 1;
            const cond = wst[wst_ptr];
            if (cond != 0) pc +%= off;
            return .{ .executed = true, .brk = false };
        },
        0x40 => { // JMI
            const off: u16 = (@as(u16, ram[pc]) << 8) | ram[pc +% 1];
            pc +%= 2 +% off;
            return .{ .executed = true, .brk = false };
        },
        0x60 => { // JSI
            const off: u16 = (@as(u16, ram[pc]) << 8) | ram[pc +% 1];
            const ret: u16 = pc +% 2;
            rst[rst_ptr] = @truncate(ret >> 8);
            rst_ptr +%= 1;
            rst[rst_ptr] = @truncate(ret);
            rst_ptr +%= 1;
            pc = ret +% off;
            return .{ .executed = true, .brk = false };
        },
        0x80, 0xa0, 0xc0, 0xe0 => { // LIT, LIT2, LITr, LIT2r
            const use_rst = (op & 0x40) != 0;
            const is_short = (op & 0x20) != 0;
            if (use_rst) {
                rst[rst_ptr] = ram[pc];
                rst_ptr +%= 1;
                pc +%= 1;
                if (is_short) {
                    rst[rst_ptr] = ram[pc];
                    rst_ptr +%= 1;
                    pc +%= 1;
                }
            } else {
                wst[wst_ptr] = ram[pc];
                wst_ptr +%= 1;
                pc +%= 1;
                if (is_short) {
                    wst[wst_ptr] = ram[pc];
                    wst_ptr +%= 1;
                    pc +%= 1;
                }
            }
            return .{ .executed = true, .brk = false };
        },
        else => {},
    }

    const s2 = (op & 0x20) != 0;
    const sr = (op & 0x40) != 0;
    const sk = (op & 0x80) != 0;

    const src = if (sr) &rst else &wst;
    var src_ptr: u8 = if (sr) rst_ptr else wst_ptr;
    var read_ptr: u8 = src_ptr;

    const pop8 = struct {
        inline fn call(s: *[STACK_LEN]u8, rp: *u8, sp: *u8, keep: bool) u8 {
            rp.* -%= 1;
            const val = s[rp.*];
            if (!keep) sp.* = rp.*;
            return val;
        }
    }.call;

    const pop16 = struct {
        inline fn call(s: *[STACK_LEN]u8, rp: *u8, sp: *u8, keep: bool) u16 {
            const lo: u16 = pop8(s, rp, sp, keep);
            const hi: u16 = pop8(s, rp, sp, keep);
            return (hi << 8) | lo;
        }
    }.call;

    const popVal = struct {
        inline fn call(s: *[STACK_LEN]u8, rp: *u8, sp: *u8, keep: bool, short_mode: bool) u16 {
            return if (short_mode) pop16(s, rp, sp, keep) else pop8(s, rp, sp, keep);
        }
    }.call;

    const push8 = struct {
        inline fn call(s: *[STACK_LEN]u8, sp: *u8, val: u8) void {
            s[sp.*] = val;
            sp.* +%= 1;
        }
    }.call;

    const push16 = struct {
        inline fn call(s: *[STACK_LEN]u8, sp: *u8, val: u16) void {
            push8(s, sp, @truncate(val >> 8));
            push8(s, sp, @truncate(val));
        }
    }.call;

    const pushVal = struct {
        inline fn call(s: *[STACK_LEN]u8, sp: *u8, val: u16, short_mode: bool) void {
            if (short_mode) {
                push16(s, sp, val);
            } else {
                push8(s, sp, @truncate(val));
            }
        }
    }.call;

    const pushOther8 = struct {
        inline fn call(use_rst_src: bool, val: u8) void {
            if (use_rst_src) {
                wst[wst_ptr] = val;
                wst_ptr +%= 1;
            } else {
                rst[rst_ptr] = val;
                rst_ptr +%= 1;
            }
        }
    }.call;

    const pushOther16 = struct {
        inline fn call(use_rst_src: bool, val: u16) void {
            pushOther8(use_rst_src, @truncate(val >> 8));
            pushOther8(use_rst_src, @truncate(val));
        }
    }.call;

    const base: u8 = op & 0x1f;
    switch (base) {
        0x01 => { // INC
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a +% 1, s2);
        },
        0x02 => { // POP
            _ = popVal(src, &read_ptr, &src_ptr, sk, s2);
        },
        0x03 => { // NIP
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            _ = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, b, s2);
        },
        0x04 => { // SWP
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, b, s2);
            pushVal(src, &src_ptr, a, s2);
        },
        0x05 => { // ROT
            const c = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, b, s2);
            pushVal(src, &src_ptr, c, s2);
            pushVal(src, &src_ptr, a, s2);
        },
        0x06 => { // DUP
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a, s2);
            pushVal(src, &src_ptr, a, s2);
        },
        0x07 => { // OVR
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a, s2);
            pushVal(src, &src_ptr, b, s2);
            pushVal(src, &src_ptr, a, s2);
        },
        0x08 => { // EQU
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            push8(src, &src_ptr, if (a == b) 1 else 0);
        },
        0x09 => { // NEQ
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            push8(src, &src_ptr, if (a != b) 1 else 0);
        },
        0x0a => { // GTH
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            push8(src, &src_ptr, if (a > b) 1 else 0);
        },
        0x0b => { // LTH
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            push8(src, &src_ptr, if (a < b) 1 else 0);
        },
        0x0c => { // JMP
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            if (s2) {
                pc = a;
            } else {
                const rel: i16 = @as(i8, @bitCast(@as(u8, @truncate(a))));
                pc = pc +% @as(u16, @bitCast(rel));
            }
        },
        0x0d => { // JCN
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const b = pop8(src, &read_ptr, &src_ptr, sk);
            if (b != 0) {
                if (s2) {
                    pc = a;
                } else {
                    const rel: i16 = @as(i8, @bitCast(@as(u8, @truncate(a))));
                    pc = pc +% @as(u16, @bitCast(rel));
                }
            }
        },
        0x0e => { // JSR
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushOther16(sr, pc);
            if (s2) {
                pc = a;
            } else {
                const rel: i16 = @as(i8, @bitCast(@as(u8, @truncate(a))));
                pc = pc +% @as(u16, @bitCast(rel));
            }
        },
        0x0f => { // STH
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            if (s2) {
                pushOther16(sr, a);
            } else {
                pushOther8(sr, @truncate(a));
            }
        },
        0x10 => { // LDZ
            const a = pop8(src, &read_ptr, &src_ptr, sk);
            if (s2) {
                push16(src, &src_ptr, (@as(u16, ram[a]) << 8) | ram[a +% 1]);
            } else {
                push8(src, &src_ptr, ram[a]);
            }
        },
        0x11 => { // STZ
            const a = pop8(src, &read_ptr, &src_ptr, sk);
            if (s2) {
                const b = pop16(src, &read_ptr, &src_ptr, sk);
                ram[a] = @truncate(b >> 8);
                ram[a +% 1] = @truncate(b);
            } else {
                const b = pop8(src, &read_ptr, &src_ptr, sk);
                ram[a] = b;
            }
        },
        0x12 => { // LDR
            const rel: i16 = @as(i8, @bitCast(pop8(src, &read_ptr, &src_ptr, sk)));
            const a: u16 = pc +% @as(u16, @bitCast(rel));
            if (s2) {
                push16(src, &src_ptr, (@as(u16, ram[a]) << 8) | ram[a +% 1]);
            } else {
                push8(src, &src_ptr, ram[a]);
            }
        },
        0x13 => { // STR
            const rel: i16 = @as(i8, @bitCast(pop8(src, &read_ptr, &src_ptr, sk)));
            const a: u16 = pc +% @as(u16, @bitCast(rel));
            if (s2) {
                const b = pop16(src, &read_ptr, &src_ptr, sk);
                ram[a] = @truncate(b >> 8);
                ram[a +% 1] = @truncate(b);
            } else {
                const b = pop8(src, &read_ptr, &src_ptr, sk);
                ram[a] = b;
            }
        },
        0x14 => { // LDA
            const a = pop16(src, &read_ptr, &src_ptr, sk);
            if (s2) {
                push16(src, &src_ptr, (@as(u16, ram[a]) << 8) | ram[a +% 1]);
            } else {
                push8(src, &src_ptr, ram[a]);
            }
        },
        0x15 => { // STA
            const a = pop16(src, &read_ptr, &src_ptr, sk);
            if (s2) {
                const b = pop16(src, &read_ptr, &src_ptr, sk);
                ram[a] = @truncate(b >> 8);
                ram[a +% 1] = @truncate(b);
            } else {
                const b = pop8(src, &read_ptr, &src_ptr, sk);
                ram[a] = b;
            }
        },
        0x16 => { // DEI
            const a = pop8(src, &read_ptr, &src_ptr, sk);
            if (sr) rst_ptr = src_ptr else wst_ptr = src_ptr;
            if (s2) {
                const hi: u16 = handleDei(a);
                const lo: u16 = handleDei(a +% 1);
                push16(src, &src_ptr, (hi << 8) | lo);
            } else {
                push8(src, &src_ptr, handleDei(a));
            }
        },
        0x17 => { // DEO
            const a = pop8(src, &read_ptr, &src_ptr, sk);
            if (s2) {
                const b = pop16(src, &read_ptr, &src_ptr, sk);
                if (sr) rst_ptr = src_ptr else wst_ptr = src_ptr;
                handleDeo(a, @truncate(b >> 8));
                handleDeo(a +% 1, @truncate(b));
                if (a == 0x04 or a == 0x05 or (a +% 1) == 0x04 or (a +% 1) == 0x05) {
                    return .{ .executed = true, .brk = false };
                }
            } else {
                const b = pop8(src, &read_ptr, &src_ptr, sk);
                if (sr) rst_ptr = src_ptr else wst_ptr = src_ptr;
                handleDeo(a, b);
                if (a == 0x04 or a == 0x05) {
                    return .{ .executed = true, .brk = false };
                }
            }
        },
        0x18 => { // ADD
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a +% b, s2);
        },
        0x19 => { // SUB
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a -% b, s2);
        },
        0x1a => { // MUL
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a *% b, s2);
        },
        0x1b => { // DIV
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, if (b == 0) 0 else a / b, s2);
        },
        0x1c => { // AND
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a & b, s2);
        },
        0x1d => { // ORA
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a | b, s2);
        },
        0x1e => { // EOR
            const b = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            pushVal(src, &src_ptr, a ^ b, s2);
        },
        0x1f => { // SFT
            const b = pop8(src, &read_ptr, &src_ptr, sk);
            const a = popVal(src, &read_ptr, &src_ptr, sk, s2);
            const rshift: u4 = @truncate(b & 0x0f);
            const lshift: u4 = @truncate((b >> 4) & 0x0f);
            const shifted: u16 = (a >> rshift) << lshift;
            pushVal(src, &src_ptr, shifted, s2);
        },
        else => {},
    }

    if (sr) rst_ptr = src_ptr else wst_ptr = src_ptr;
    return .{ .executed = true, .brk = false };
}

inline fn startVector(kind: u8, addr: u16) void {
    pc = addr;
    vector_active = true;
    vector_kind = kind;
}

const VectorResult = struct {
    fuel_exhausted: bool,
    used: u32,
};

fn runVectorUntilBrk(fuel_remaining: u32) VectorResult {
    var used: u32 = 0;
    while (vector_active and !exited) {
        if (used >= fuel_remaining) {
            return .{ .fuel_exhausted = true, .used = used };
        }
        _ = executeOneInstruction();
        used += 1;
    }
    return .{ .fuel_exhausted = false, .used = used };
}

fn writeU32LE(buf: []u8, off: usize, val: u32) void {
    buf[off] = @truncate(val);
    buf[off + 1] = @truncate(val >> 8);
    buf[off + 2] = @truncate(val >> 16);
    buf[off + 3] = @truncate(val >> 24);
}

fn readU32LE(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

// ---------------- Exported Plaza ABI ----------------

export fn plaza_abi_version() callconv(.c) u32 {
    return 1;
}

export fn uxn_reset() callconv(.c) void {
    @memset(&ram, 0);
    @memset(&wst, 0);
    @memset(&rst, 0);
    @memset(&dev, 0);
    @memset(&bg, 0);
    @memset(&fg, 0);
    @memset(&fb_rgba, 0);
    @memset(&denial_counts, 0);
    resetPalette();

    if (rom_len > 0 and rom_len <= MAX_ROM_BYTES) {
        @memcpy(ram[LOAD_ADDR .. LOAD_ADDR + rom_len], rom_buf[0..rom_len]);
    }

    pc = LOAD_ADDR;
    wst_ptr = 0;
    rst_ptr = 0;
    vector_active = true;
    vector_kind = VECTOR_RESET;
    reset_done = false;
    exited = false;
    exit_code = 0;
    halted = false;
    frame_count = 0;
    cycles = 0;
    fuel_used = 0;
    frame_dirty = true;
    fb_stale = true;
    pending_ctrl_vector = false;
    pending_mouse_vector = false;
    audio_count = 0;
    denials_total = 0;
    telemetry_count = 0;
    last_error = ERR_NONE;
}

export fn uxn_load_rom(len: u32) callconv(.c) i32 {
    if (len == 0) {
        last_error = ERR_EMPTY_ROM;
        return -@as(i32, ERR_EMPTY_ROM);
    }
    if (len > MAX_ROM_BYTES) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, ERR_ROM_TOO_LARGE);
    }
    rom_len = len;
    uxn_reset();
    return 0;
}

export fn uxn_step_instruction() callconv(.c) i32 {
    if (exited or halted) return 0;
    frame_dirty = false;
    if (!vector_active) {
        const screen_vec = devPeek16(0x20);
        if (screen_vec == 0) return 0;
        startVector(VECTOR_SCREEN, screen_vec);
    }
    const res = executeOneInstruction();
    if (res.brk and vector_kind == VECTOR_SCREEN) {
        frame_count += 1;
    }
    return if (res.executed) 1 else 0;
}

export fn uxn_run_frame(max_fuel: u32) callconv(.c) i32 {
    if (exited or halted) return 0;
    fuel_used = 0;
    frame_dirty = false;
    var remaining: u32 = max_fuel;

    if (vector_active) {
        const res = runVectorUntilBrk(remaining);
        remaining -= res.used;
        if (res.fuel_exhausted) {
            halted = true;
            last_error = ERR_FUEL_EXHAUSTED;
            return -@as(i32, ERR_FUEL_EXHAUSTED);
        }
    }

    if (pending_ctrl_vector and !exited) {
        pending_ctrl_vector = false;
        const ctrl_vec = devPeek16(0x80);
        if (ctrl_vec != 0) {
            startVector(VECTOR_CONTROLLER, ctrl_vec);
            const res = runVectorUntilBrk(remaining);
            remaining -= res.used;
            if (res.fuel_exhausted) {
                halted = true;
                last_error = ERR_FUEL_EXHAUSTED;
                return -@as(i32, ERR_FUEL_EXHAUSTED);
            }
        }
    }

    if (pending_mouse_vector and !exited) {
        pending_mouse_vector = false;
        const mouse_vec = devPeek16(0x90);
        if (mouse_vec != 0) {
            startVector(VECTOR_MOUSE, mouse_vec);
            const res = runVectorUntilBrk(remaining);
            remaining -= res.used;
            if (res.fuel_exhausted) {
                halted = true;
                last_error = ERR_FUEL_EXHAUSTED;
                return -@as(i32, ERR_FUEL_EXHAUSTED);
            }
        }
    }

    if (!exited) {
        const screen_vec = devPeek16(0x20);
        if (screen_vec != 0) {
            startVector(VECTOR_SCREEN, screen_vec);
            const res = runVectorUntilBrk(remaining);
            if (res.fuel_exhausted) {
                halted = true;
                last_error = ERR_FUEL_EXHAUSTED;
                return -@as(i32, ERR_FUEL_EXHAUSTED);
            }
        }
    }

    frame_count += 1;
    dev[0x83] = 0;
    return 0;
}

export fn uxn_composite_fb() callconv(.c) void {
    if (!fb_stale) return;
    var out_idx: usize = 0;
    for (0..PIXELS) |i| {
        const f = fg[i];
        const ci: usize = (if (f != 0) f else bg[i]) & 3;
        fb_rgba[out_idx] = pal_rgb[ci];
        fb_rgba[out_idx + 1] = pal_rgb[4 + ci];
        fb_rgba[out_idx + 2] = pal_rgb[8 + ci];
        fb_rgba[out_idx + 3] = 255;
        out_idx += 4;
    }
    fb_stale = false;
}

export fn uxn_set_buttons(buttons: u32) callconv(.c) void {
    const next: u8 = @truncate(buttons);
    if (next != dev[0x82]) {
        dev[0x82] = next;
        pending_ctrl_vector = true;
    }
}

export fn uxn_set_key(key: u32) callconv(.c) void {
    const k: u8 = @truncate(key);
    dev[0x83] = k;
    if (k != 0) pending_ctrl_vector = true;
}

// mask bits: 1=x, 2=y, 4=state, 8=scrollX, 16=scrollY
export fn uxn_set_mouse(x: i32, y: i32, state: u32, sx: i32, sy: i32, mask: u32) callconv(.c) void {
    if ((mask & 1) != 0) {
        devPoke16(0x92, @bitCast(@as(i16, @truncate(x))));
        pending_mouse_vector = true;
    }
    if ((mask & 2) != 0) {
        devPoke16(0x94, @bitCast(@as(i16, @truncate(y))));
        pending_mouse_vector = true;
    }
    if ((mask & 4) != 0) {
        dev[0x96] = @truncate(state);
        pending_mouse_vector = true;
    }
    if ((mask & 8) != 0) {
        devPoke16(0x9a, @bitCast(@as(i16, @truncate(sx))));
        pending_mouse_vector = true;
    }
    if ((mask & 16) != 0) {
        devPoke16(0x9c, @bitCast(@as(i16, @truncate(sy))));
        pending_mouse_vector = true;
    }
}

export fn uxn_key_down(button_mask: u32, ascii_code: u32) callconv(.c) void {
    if (button_mask != 0) {
        dev[0x82] |= @truncate(button_mask);
        pending_ctrl_vector = true;
    }
    if (ascii_code != 0) {
        dev[0x83] = @truncate(ascii_code);
        pending_ctrl_vector = true;
    }
}

export fn uxn_key_up(button_mask: u32) callconv(.c) void {
    if (button_mask != 0) {
        dev[0x82] &= ~@as(u8, @truncate(button_mask));
        pending_ctrl_vector = true;
    }
}

export fn uxn_save_state() callconv(.c) u32 {
    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    writeU32LE(&state_buf, 0, STATE_MAGIC);
    writeU32LE(&state_buf, 4, STATE_VERSION);
    writeU32LE(&state_buf, 8, pc);
    writeU32LE(&state_buf, 12, wst_ptr);
    writeU32LE(&state_buf, 16, rst_ptr);
    const flags: u32 =
        (@as(u32, @intFromBool(vector_active)) << 0) |
        (@as(u32, @intFromBool(reset_done)) << 1) |
        (@as(u32, @intFromBool(exited)) << 2) |
        (@as(u32, @intFromBool(halted)) << 3) |
        (@as(u32, @intFromBool(pending_ctrl_vector)) << 4) |
        (@as(u32, @intFromBool(pending_mouse_vector)) << 5) |
        (@as(u32, @intFromBool(frame_dirty)) << 6);
    writeU32LE(&state_buf, 20, flags);
    writeU32LE(&state_buf, 24, vector_kind);
    writeU32LE(&state_buf, 28, exit_code);
    writeU32LE(&state_buf, 32, frame_count);
    writeU32LE(&state_buf, 36, @truncate(cycles));
    writeU32LE(&state_buf, 40, @truncate(cycles >> 32));
    writeU32LE(&state_buf, 44, fuel_used);
    writeU32LE(&state_buf, 48, denials_total);
    for (0..DENIAL_SLOTS) |i| {
        writeU32LE(&state_buf, 52 + i * 4, denial_counts[i]);
    }
    writeU32LE(&state_buf, 88, audio_count);
    @memcpy(state_buf[92..104], &pal_rgb);

    var off: usize = STATE_HEADER_LEN;
    @memcpy(state_buf[off .. off + RAM_LEN], &ram);
    off += RAM_LEN;
    @memcpy(state_buf[off .. off + STACK_LEN], &wst);
    off += STACK_LEN;
    @memcpy(state_buf[off .. off + STACK_LEN], &rst);
    off += STACK_LEN;
    @memcpy(state_buf[off .. off + DEV_LEN], &dev);
    off += DEV_LEN;
    @memcpy(state_buf[off .. off + PIXELS], &bg);
    off += PIXELS;
    @memcpy(state_buf[off .. off + PIXELS], &fg);
    off += PIXELS;
    const audio_bytes: [*]const u8 = @ptrCast(&audio_ring);
    @memcpy(state_buf[off .. off + AUDIO_RING_BYTES], audio_bytes[0..AUDIO_RING_BYTES]);
    return STATE_LEN;
}

export fn uxn_load_state(len: u32) callconv(.c) i32 {
    if (len != STATE_LEN) return -@as(i32, ERR_BAD_STATE_HEADER);
    const magic = readU32LE(&state_buf, 0);
    const ver = readU32LE(&state_buf, 4);
    if (magic != STATE_MAGIC or ver != STATE_VERSION) return -@as(i32, ERR_BAD_STATE_HEADER);

    const next_pc = readU32LE(&state_buf, 8);
    const next_wst_ptr = readU32LE(&state_buf, 12);
    const next_rst_ptr = readU32LE(&state_buf, 16);
    const flags = readU32LE(&state_buf, 20);
    const next_vkind = readU32LE(&state_buf, 24);
    const next_exit_code = readU32LE(&state_buf, 28);
    const next_frame_count = readU32LE(&state_buf, 32);
    const next_cyc_lo = readU32LE(&state_buf, 36);
    const next_cyc_hi = readU32LE(&state_buf, 40);
    const next_fuel = readU32LE(&state_buf, 44);
    const next_denials_total = readU32LE(&state_buf, 48);
    const next_audio_count = readU32LE(&state_buf, 88);

    if (next_pc > 0xffff or next_wst_ptr > 0xff or next_rst_ptr > 0xff or
        next_vkind > VECTOR_MOUSE or next_exit_code > 0xff or next_audio_count > MAX_AUDIO_EVENTS)
    {
        return -@as(i32, ERR_BAD_STATE_HEADER);
    }

    pc = @truncate(next_pc);
    wst_ptr = @truncate(next_wst_ptr);
    rst_ptr = @truncate(next_rst_ptr);
    vector_active = (flags & 1) != 0;
    reset_done = (flags & 2) != 0;
    exited = (flags & 4) != 0;
    halted = (flags & 8) != 0;
    pending_ctrl_vector = (flags & 16) != 0;
    pending_mouse_vector = (flags & 32) != 0;
    frame_dirty = (flags & 64) != 0;
    fb_stale = true;
    vector_kind = @truncate(next_vkind);
    exit_code = @truncate(next_exit_code);
    frame_count = next_frame_count;
    cycles = (@as(u64, next_cyc_hi) << 32) | @as(u64, next_cyc_lo);
    fuel_used = next_fuel;
    denials_total = next_denials_total;
    for (0..DENIAL_SLOTS) |i| {
        denial_counts[i] = readU32LE(&state_buf, 52 + i * 4);
    }
    audio_count = next_audio_count;
    @memcpy(&pal_rgb, state_buf[92..104]);

    var off: usize = STATE_HEADER_LEN;
    @memcpy(&ram, state_buf[off .. off + RAM_LEN]);
    off += RAM_LEN;
    @memcpy(&wst, state_buf[off .. off + STACK_LEN]);
    off += STACK_LEN;
    @memcpy(&rst, state_buf[off .. off + STACK_LEN]);
    off += STACK_LEN;
    @memcpy(&dev, state_buf[off .. off + DEV_LEN]);
    off += DEV_LEN;
    @memcpy(&bg, state_buf[off .. off + PIXELS]);
    off += PIXELS;
    @memcpy(&fg, state_buf[off .. off + PIXELS]);
    off += PIXELS;
    const audio_bytes: [*]u8 = @ptrCast(&audio_ring);
    @memcpy(audio_bytes[0..AUDIO_RING_BYTES], state_buf[off .. off + AUDIO_RING_BYTES]);

    last_error = ERR_NONE;
    uxn_composite_fb();
    return 0;
}

// Buffer pointers and lengths.
export fn uxn_get_fb_ptr() callconv(.c) u32 {
    return @intFromPtr(&fb_rgba);
}
export fn uxn_get_fb_len() callconv(.c) u32 {
    return FB_LEN;
}
export fn uxn_get_ram_ptr() callconv(.c) u32 {
    return @intFromPtr(&ram);
}
export fn uxn_get_ram_len() callconv(.c) u32 {
    return RAM_LEN;
}
export fn uxn_get_rom_ptr() callconv(.c) u32 {
    return @intFromPtr(&rom_buf);
}
export fn uxn_get_rom_cap() callconv(.c) u32 {
    return MAX_ROM_BYTES;
}
export fn uxn_get_wst_ptr() callconv(.c) u32 {
    return @intFromPtr(&wst);
}
export fn uxn_get_wst_len() callconv(.c) u32 {
    return STACK_LEN;
}
export fn uxn_get_rst_ptr() callconv(.c) u32 {
    return @intFromPtr(&rst);
}
export fn uxn_get_rst_len() callconv(.c) u32 {
    return STACK_LEN;
}
export fn uxn_get_dev_ptr() callconv(.c) u32 {
    return @intFromPtr(&dev);
}
export fn uxn_get_dev_len() callconv(.c) u32 {
    return DEV_LEN;
}
export fn uxn_get_pal_ptr() callconv(.c) u32 {
    return @intFromPtr(&pal_rgb);
}
export fn uxn_get_pal_len() callconv(.c) u32 {
    return 12;
}
export fn uxn_get_state_ptr() callconv(.c) u32 {
    return @intFromPtr(&state_buf);
}
export fn uxn_get_state_len() callconv(.c) u32 {
    return STATE_LEN;
}
export fn uxn_get_audio_ptr() callconv(.c) u32 {
    return @intFromPtr(&audio_ring);
}
export fn uxn_get_audio_count() callconv(.c) u32 {
    return audio_count;
}
export fn uxn_get_denials_ptr() callconv(.c) u32 {
    return @intFromPtr(&denial_counts);
}
export fn uxn_get_denials_total() callconv(.c) u32 {
    return denials_total;
}

// Diagnostics / Contract #4 getters.
export fn uxn_get_pc() callconv(.c) u32 {
    return pc;
}
export fn uxn_get_wst_ptr_val() callconv(.c) u32 {
    return wst_ptr;
}
export fn uxn_get_rst_ptr_val() callconv(.c) u32 {
    return rst_ptr;
}
export fn uxn_get_vector_kind() callconv(.c) u32 {
    return vector_kind;
}
export fn uxn_get_flags() callconv(.c) u32 {
    return (@as(u32, @intFromBool(vector_active)) << 0) |
        (@as(u32, @intFromBool(reset_done)) << 1) |
        (@as(u32, @intFromBool(exited)) << 2) |
        (@as(u32, @intFromBool(halted)) << 3) |
        (@as(u32, @intFromBool(frame_dirty)) << 4);
}
export fn uxn_get_exit_code() callconv(.c) u32 {
    return exit_code;
}
export fn uxn_get_cycles() callconv(.c) u32 {
    return @truncate(cycles);
}
export fn uxn_get_cycles_hi() callconv(.c) u32 {
    return @truncate(cycles >> 32);
}
export fn uxn_get_frame_count() callconv(.c) u32 {
    return frame_count;
}
export fn uxn_get_fuel_used() callconv(.c) u32 {
    return fuel_used;
}
export fn uxn_get_frame_dirty() callconv(.c) u32 {
    return @intFromBool(frame_dirty);
}
export fn uxn_get_halted() callconv(.c) u32 {
    return @intFromBool(halted);
}
export fn uxn_get_exited() callconv(.c) u32 {
    return @intFromBool(exited);
}
export fn uxn_get_last_error() callconv(.c) u32 {
    return last_error;
}
export fn uxn_read_byte(addr: u32) callconv(.c) u32 {
    if (addr >= RAM_LEN) return 0;
    return ram[addr];
}
export fn uxn_set_telemetry_enabled(enabled: u32) callconv(.c) void {
    telemetry_enabled = enabled != 0;
    telemetry_count = 0;
}
export fn uxn_get_telemetry_ptr() callconv(.c) u32 {
    return @intFromPtr(&telemetry_ring);
}
export fn uxn_get_telemetry_count() callconv(.c) u32 {
    return telemetry_count;
}

