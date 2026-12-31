// Clean-room Sony PlayStation (PSX) MIPS R3000A + GPU GP0/GP1 + OpenBIOS HLE
// core in Zig 0.16.0 targeting import-free wasm32-freestanding.
//
// Zero Sony BIOS bytes, zero external imports, zero heap allocation.
// Executes genuine little-endian MIPS I (R3000A) machine code from 2 MiB main RAM
// loaded via standard 2048-byte "PS-X EXE" headers, decodes GPU GP0/GP1 commands
// into 1 MiB BGR555 VRAM, renders 320x240 RGBA8888 frames, and polls Joypad MMIO.

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;
const FB_LEN: u32 = WIDTH * HEIGHT * 4; // 307,200 bytes

const RAM_SIZE: u32 = 2 * 1024 * 1024; // 2 MiB main RAM
const SCRATCHPAD_SIZE: u32 = 1024; // 1 KiB scratchpad
const VRAM_W: u32 = 1024;
const VRAM_H: u32 = 512;
const VRAM_SIZE: u32 = VRAM_W * VRAM_H * 2; // 1 MiB BGR555 VRAM

const ROM_CAP: u32 = 1024 * 1024; // 1 MiB max PS-X EXE
const PSX_HEADER_SIZE: u32 = 2048;

const CYCLES_PER_FRAME: u32 = 564_480; // 33.8688 MHz / 60 Hz
const MAX_ALLOWED_FUEL: u32 = 2_000_000;

const AUDIO_SAMPLE_RATE: u32 = 44_100;
const AUDIO_FRAMES_PER_FRAME: usize = 735;
const SPU_RAM_SIZE: u32 = 512 * 1024; // 512 KiB SPU Sound RAM
const SPU_VOICES: usize = 24;
const SPU_VOICE_STATE_STRIDE: u32 = 128;
const SPU_STATE_SIZE: u32 = 32 + SPU_VOICES * SPU_VOICE_STATE_STRIDE; // 3,104 bytes

const STATE_MAGIC: u32 = 0x50535831; // "PSX1"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_SIZE: u32 = 512;
const STATE_LEN: u32 = STATE_HEADER_SIZE + RAM_SIZE + SCRATCHPAD_SIZE + VRAM_SIZE + SPU_STATE_SIZE + SPU_RAM_SIZE;

// Error codes (matching adapters/psx.mjs CORE_ERROR_CODES)
const ERR_NONE: u32 = 0;
const ERR_TRUNCATED_ROM: u32 = 1;
const ERR_ROM_TOO_LARGE: u32 = 2;
const ERR_BAD_MAGIC: u32 = 3;
const ERR_INVALID_ENTRY_PC: u32 = 4;
const ERR_INVALID_LOAD_ADDR: u32 = 5;
const ERR_INVALID_TEXT_SIZE: u32 = 6;
const ERR_BAD_STATE_HEADER: u32 = 7;
const ERR_FUEL_EXHAUSTED: u32 = 8;
const ERR_INVALID_INSTRUCTION: u32 = 9;

// Static linear memory buffers (zero allocator)
var rom_buf: [ROM_CAP]u8 align(4) = [_]u8{0} ** ROM_CAP;
var main_ram: [RAM_SIZE]u8 align(4) = [_]u8{0} ** RAM_SIZE;
var scratchpad: [SCRATCHPAD_SIZE]u8 align(4) = [_]u8{0} ** SCRATCHPAD_SIZE;
var vram: [VRAM_SIZE]u8 align(4) = [_]u8{0} ** VRAM_SIZE;
var spu_ram: [SPU_RAM_SIZE]u8 align(4) = [_]u8{0} ** SPU_RAM_SIZE;
var audio_pcm: [AUDIO_FRAMES_PER_FRAME * 2]i16 align(4) = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
var audio_frames_ready: u32 = 0;
var fb_rgba: [FB_LEN]u8 align(4) = [_]u8{0} ** FB_LEN;
var state_buf: [STATE_LEN]u8 align(4) = [_]u8{0} ** STATE_LEN;

// CPU state (MIPS R3000A)
var regs: [32]u32 = [_]u32{0} ** 32;
var cp0: [32]u32 = [_]u32{0} ** 32;
var hi: u32 = 0;
var lo: u32 = 0;
var pc: u32 = 0x80010000;
var next_pc: u32 = 0x80010004;

// Execution & timing state
var rom_len: u32 = 0;
var rom_loaded: bool = false;
var halted: bool = false;
var last_error: u32 = ERR_NONE;
var cycles: u64 = 0;
var frame_cycles: u32 = 0;
var frame_count: u32 = 0;
var fuel_used: u32 = 0;
var budget_misses: u32 = 0;
var frame_dirty: bool = false;

// Interrupt & Input state
var i_stat: u32 = 0;
var i_mask: u32 = 0;
var input_mask: u32 = 0; // active-high host button mask (14 bits)

// GPU GP0/GP1 state
var gp0_buf: [16]u32 = [_]u32{0} ** 16;
var gp0_len: u32 = 0;
var gp0_expected: u32 = 0;
var gp0_mode: u32 = 0; // 0 = command, 1 = cpu->vram transfer
var gp0_tx_x: u32 = 0;
var gp0_tx_y: u32 = 0;
var gp0_tx_w: u32 = 0;
var gp0_tx_h: u32 = 0;
var gp0_tx_cur_x: u32 = 0;
var gp0_tx_cur_y: u32 = 0;
var gp0_tx_rem_halfwords: u32 = 0;

var gpu_display_disabled: u32 = 0;
var gpu_disp_x: u32 = 0;
var gpu_disp_y: u32 = 0;
var gpu_draw_x1: i32 = 0;
var gpu_draw_y1: i32 = 0;
var gpu_draw_x2: i32 = 1023;
var gpu_draw_y2: i32 = 511;
var gpu_draw_off_x: i32 = 0;
var gpu_draw_off_y: i32 = 0;
var gpu_read_latch: u32 = 0;

// SPU (24-voice ADPCM Sound Processing Unit) state
const SpuVoice = struct {
    vol_l: u16 = 0,
    vol_r: u16 = 0,
    pitch: u16 = 0,
    start_addr: u16 = 0,
    adsr1: u16 = 0,
    adsr2: u16 = 0,
    repeat_addr: u16 = 0,
    cur_addr: u32 = 0,
    pitch_counter: u32 = 0,
    sample_idx: u32 = 28,
    old1: i32 = 0,
    old2: i32 = 0,
    env_level: i32 = 0,
    env_phase: u8 = 0, // 0=off, 1=attack, 2=decay, 3=sustain, 4=release
    env_counter: u32 = 0,
    active: bool = false,
    last_flags: u8 = 0,
    decoded: [28]i16 = [_]i16{0} ** 28,
};

var spu_voices: [SPU_VOICES]SpuVoice = [_]SpuVoice{.{}} ** SPU_VOICES;
var spu_main_vol_l: u16 = 0;
var spu_main_vol_r: u16 = 0;
var spu_cnt: u16 = 0;
var spu_transfer_addr: u16 = 0;
var spu_transfer_ctrl: u16 = 0;
var spu_transfer_cur: u32 = 0;
var spu_endx: u32 = 0;

const SPU_ADPCM_POS: [5]i32 = .{ 0, 60, 115, 98, 122 };
const SPU_ADPCM_NEG: [5]i32 = .{ 0, 0, -52, -55, -60 };

inline fn readLe16Slice(buf: []const u8, off: u32) u16 {
    return @as(u16, buf[off]) | (@as(u16, buf[off + 1]) << 8);
}

inline fn readLe32Slice(buf: []const u8, off: u32) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

inline fn writeLe16Slice(buf: []u8, off: u32, val: u16) void {
    buf[off] = @truncate(val);
    buf[off + 1] = @truncate(val >> 8);
}

inline fn writeLe32Slice(buf: []u8, off: u32, val: u32) void {
    buf[off] = @truncate(val);
    buf[off + 1] = @truncate(val >> 8);
    buf[off + 2] = @truncate(val >> 16);
    buf[off + 3] = @truncate(val >> 24);
}

inline fn setReg(idx: u32, val: u32) void {
    if (idx != 0 and idx < 32) {
        regs[idx] = val;
    }
}

inline fn signExtend16(v: u32) u32 {
    const s: i16 = @bitCast(@as(u16, @truncate(v)));
    return @bitCast(@as(i32, s));
}

inline fn signExtend11(v: u32) i32 {
    const masked: u32 = v & 0x7FF;
    if ((masked & 0x400) != 0) {
        return @bitCast(masked | 0xFFFFF800);
    }
    return @bitCast(masked);
}

inline fn rgb24ToBgr555(word: u32) u16 {
    const r: u16 = @truncate((word >> 3) & 0x1F);
    const g: u16 = @truncate((word >> 11) & 0x1F);
    const b: u16 = @truncate((word >> 19) & 0x1F);
    return (b << 10) | (g << 5) | r;
}

inline fn writeVramPixel(x: i32, y: i32, color555: u16) void {
    if (x < 0 or y < 0 or x >= @as(i32, @intCast(VRAM_W)) or y >= @as(i32, @intCast(VRAM_H))) return;
    const ux: u32 = @intCast(x);
    const uy: u32 = @intCast(y);
    const off: u32 = (uy * VRAM_W + ux) * 2;
    writeLe16Slice(&vram, off, color555);
}

inline fn writeVramClipped(x: i32, y: i32, color555: u16) void {
    if (x < gpu_draw_x1 or x > gpu_draw_x2 or y < gpu_draw_y1 or y > gpu_draw_y2) return;
    writeVramPixel(x, y, color555);
}

fn gpuReset() void {
    @memset(&gp0_buf, 0);
    gp0_len = 0;
    gp0_expected = 0;
    gp0_mode = 0;
    gp0_tx_x = 0;
    gp0_tx_y = 0;
    gp0_tx_w = 0;
    gp0_tx_h = 0;
    gp0_tx_cur_x = 0;
    gp0_tx_cur_y = 0;
    gp0_tx_rem_halfwords = 0;
    gpu_display_disabled = 0;
    gpu_disp_x = 0;
    gpu_disp_y = 0;
    gpu_draw_x1 = 0;
    gpu_draw_y1 = 0;
    gpu_draw_x2 = 1023;
    gpu_draw_y2 = 511;
    gpu_draw_off_x = 0;
    gpu_draw_off_y = 0;
    gpu_read_latch = 0;
}

fn gpuFillRect(color_word: u32, xy_word: u32, wh_word: u32) void {
    const color555 = rgb24ToBgr555(color_word);
    const x0: u32 = xy_word & 0x3FF;
    const y0: u32 = (xy_word >> 16) & 0x1FF;
    const w: u32 = wh_word & 0x3FF;
    const h: u32 = (wh_word >> 16) & 0x1FF;
    var dy: u32 = 0;
    while (dy < h) : (dy += 1) {
        const py: u32 = (y0 + dy) & 0x1FF;
        var dx: u32 = 0;
        while (dx < w) : (dx += 1) {
            const px: u32 = (x0 + dx) & 0x3FF;
            const off: u32 = (py * VRAM_W + px) * 2;
            writeLe16Slice(&vram, off, color555);
        }
    }
}

fn gpuDrawRect(color_word: u32, xy_word: u32, w: i32, h: i32) void {
    const color555 = rgb24ToBgr555(color_word);
    const x0: i32 = signExtend11(xy_word & 0x7FF) + gpu_draw_off_x;
    const y0: i32 = signExtend11((xy_word >> 16) & 0x7FF) + gpu_draw_off_y;
    const min_x: i32 = @max(x0, gpu_draw_x1);
    const min_y: i32 = @max(y0, gpu_draw_y1);
    const max_x: i32 = @min(x0 + w - 1, gpu_draw_x2);
    const max_y: i32 = @min(y0 + h - 1, gpu_draw_y2);
    if (min_x > max_x or min_y > max_y) return;
    var y: i32 = min_y;
    while (y <= max_y) : (y += 1) {
        var x: i32 = min_x;
        while (x <= max_x) : (x += 1) {
            writeVramPixel(x, y, color555);
        }
    }
}

inline fn edgeFn(ax: i32, ay: i32, bx: i32, by: i32, cx: i32, cy: i32) i64 {
    return @as(i64, cx - ax) * @as(i64, by - ay) - @as(i64, cy - ay) * @as(i64, bx - ax);
}

fn gpuDrawTri(color555: u16, x0: i32, y0: i32, x1: i32, y1: i32, x2: i32, y2: i32) void {
    const min_x = @max(@min(x0, @min(x1, x2)), gpu_draw_x1);
    const max_x = @min(@max(x0, @max(x1, x2)), gpu_draw_x2);
    const min_y = @max(@min(y0, @min(y1, y2)), gpu_draw_y1);
    const max_y = @min(@max(y0, @max(y1, y2)), gpu_draw_y2);
    if (min_x > max_x or min_y > max_y) return;

    const area = edgeFn(x0, y0, x1, y1, x2, y2);
    if (area == 0) return;
    const sign: i64 = if (area > 0) 1 else -1;

    var y: i32 = min_y;
    while (y <= max_y) : (y += 1) {
        var x: i32 = min_x;
        while (x <= max_x) : (x += 1) {
            const w0 = edgeFn(x1, y1, x2, y2, x, y) * sign;
            const w1 = edgeFn(x2, y2, x0, y0, x, y) * sign;
            const w2 = edgeFn(x0, y0, x1, y1, x, y) * sign;
            if (w0 >= 0 and w1 >= 0 and w2 >= 0) {
                writeVramPixel(x, y, color555);
            }
        }
    }
}

fn gpuExecuteGp0() void {
    const cmd: u8 = @truncate(gp0_buf[0] >> 24);
    switch (cmd) {
        0x00, 0x01, 0xE1, 0xE2, 0xE6 => {},
        0x02 => {
            gpuFillRect(gp0_buf[0], gp0_buf[1], gp0_buf[2]);
        },
        0x20, 0x22 => {
            const c = rgb24ToBgr555(gp0_buf[0]);
            const x0 = signExtend11(gp0_buf[1] & 0x7FF) + gpu_draw_off_x;
            const y0 = signExtend11((gp0_buf[1] >> 16) & 0x7FF) + gpu_draw_off_y;
            const x1 = signExtend11(gp0_buf[2] & 0x7FF) + gpu_draw_off_x;
            const y1 = signExtend11((gp0_buf[2] >> 16) & 0x7FF) + gpu_draw_off_y;
            const x2 = signExtend11(gp0_buf[3] & 0x7FF) + gpu_draw_off_x;
            const y2 = signExtend11((gp0_buf[3] >> 16) & 0x7FF) + gpu_draw_off_y;
            gpuDrawTri(c, x0, y0, x1, y1, x2, y2);
        },
        0x28, 0x2A => {
            const c = rgb24ToBgr555(gp0_buf[0]);
            const x0 = signExtend11(gp0_buf[1] & 0x7FF) + gpu_draw_off_x;
            const y0 = signExtend11((gp0_buf[1] >> 16) & 0x7FF) + gpu_draw_off_y;
            const x1 = signExtend11(gp0_buf[2] & 0x7FF) + gpu_draw_off_x;
            const y1 = signExtend11((gp0_buf[2] >> 16) & 0x7FF) + gpu_draw_off_y;
            const x2 = signExtend11(gp0_buf[3] & 0x7FF) + gpu_draw_off_x;
            const y2 = signExtend11((gp0_buf[3] >> 16) & 0x7FF) + gpu_draw_off_y;
            const x3 = signExtend11(gp0_buf[4] & 0x7FF) + gpu_draw_off_x;
            const y3 = signExtend11((gp0_buf[4] >> 16) & 0x7FF) + gpu_draw_off_y;
            gpuDrawTri(c, x0, y0, x1, y1, x2, y2);
            gpuDrawTri(c, x1, y1, x2, y2, x3, y3);
        },
        0x60, 0x62 => {
            const w: i32 = @intCast(gp0_buf[2] & 0x3FF);
            const h: i32 = @intCast((gp0_buf[2] >> 16) & 0x1FF);
            gpuDrawRect(gp0_buf[0], gp0_buf[1], w, h);
        },
        0x68, 0x6A => {
            gpuDrawRect(gp0_buf[0], gp0_buf[1], 1, 1);
        },
        0x70, 0x72 => {
            gpuDrawRect(gp0_buf[0], gp0_buf[1], 8, 8);
        },
        0x78, 0x7A => {
            gpuDrawRect(gp0_buf[0], gp0_buf[1], 16, 16);
        },
        0xA0 => {
            gp0_tx_x = gp0_buf[1] & 0x3FF;
            gp0_tx_y = (gp0_buf[1] >> 16) & 0x1FF;
            gp0_tx_w = gp0_buf[2] & 0x3FF;
            gp0_tx_h = (gp0_buf[2] >> 16) & 0x1FF;
            if (gp0_tx_w == 0) gp0_tx_w = 1024;
            if (gp0_tx_h == 0) gp0_tx_h = 512;
            gp0_tx_cur_x = 0;
            gp0_tx_cur_y = 0;
            gp0_tx_rem_halfwords = gp0_tx_w * gp0_tx_h;
            if (gp0_tx_rem_halfwords > 0) {
                gp0_mode = 1;
            }
        },
        0xE3 => {
            gpu_draw_x1 = @intCast(gp0_buf[0] & 0x3FF);
            gpu_draw_y1 = @intCast((gp0_buf[0] >> 10) & 0x1FF);
        },
        0xE4 => {
            gpu_draw_x2 = @intCast(gp0_buf[0] & 0x3FF);
            gpu_draw_y2 = @intCast((gp0_buf[0] >> 10) & 0x1FF);
        },
        0xE5 => {
            gpu_draw_off_x = signExtend11(gp0_buf[0] & 0x7FF);
            gpu_draw_off_y = signExtend11((gp0_buf[0] >> 11) & 0x7FF);
        },
        else => {},
    }
}

fn gpuWriteGp0(word: u32) void {
    if (gp0_mode == 1) {
        // Streaming CPU -> VRAM transfer (2 halfwords per 32-bit word)
        var i: u32 = 0;
        while (i < 2 and gp0_tx_rem_halfwords > 0) : (i += 1) {
            const hw: u16 = if (i == 0) @truncate(word) else @truncate(word >> 16);
            const px: u32 = (gp0_tx_x + gp0_tx_cur_x) & 0x3FF;
            const py: u32 = (gp0_tx_y + gp0_tx_cur_y) & 0x1FF;
            writeLe16Slice(&vram, (py * VRAM_W + px) * 2, hw);
            gp0_tx_cur_x += 1;
            if (gp0_tx_cur_x >= gp0_tx_w) {
                gp0_tx_cur_x = 0;
                gp0_tx_cur_y += 1;
            }
            gp0_tx_rem_halfwords -= 1;
        }
        if (gp0_tx_rem_halfwords == 0) {
            gp0_mode = 0;
        }
        return;
    }

    if (gp0_len == 0) {
        const cmd: u8 = @truncate(word >> 24);
        gp0_expected = switch (cmd) {
            0x02, 0x60, 0x62, 0xA0 => 3,
            0x20, 0x22 => 4,
            0x28, 0x2A => 5,
            0x68, 0x6A, 0x70, 0x72, 0x78, 0x7A => 2,
            else => 1,
        };
    }

    if (gp0_len < gp0_buf.len) {
        gp0_buf[gp0_len] = word;
        gp0_len += 1;
    }

    if (gp0_len >= gp0_expected) {
        gpuExecuteGp0();
        gp0_len = 0;
        gp0_expected = 0;
    }
}

fn gpuWriteGp1(word: u32) void {
    const cmd: u8 = @truncate(word >> 24);
    switch (cmd) {
        0x00 => gpuReset(),
        0x01 => {
            gp0_len = 0;
            gp0_expected = 0;
            gp0_mode = 0;
            gp0_tx_rem_halfwords = 0;
        },
        0x03 => {
            gpu_display_disabled = word & 1;
        },
        0x05 => {
            gpu_disp_x = word & 0x3FF;
            gpu_disp_y = (word >> 10) & 0x1FF;
        },
        else => {},
    }
}

fn renderFramebuffer() void {
    if (gpu_display_disabled != 0) {
        var i: u32 = 0;
        while (i < FB_LEN) : (i += 4) {
            fb_rgba[i] = 0;
            fb_rgba[i + 1] = 0;
            fb_rgba[i + 2] = 0;
            fb_rgba[i + 3] = 255;
        }
        frame_dirty = true;
        return;
    }

    var y: u32 = 0;
    while (y < HEIGHT) : (y += 1) {
        const vy: u32 = (gpu_disp_y + y) & 0x1FF;
        const row_vram: u32 = vy * VRAM_W;
        const row_fb: u32 = y * WIDTH * 4;
        var x: u32 = 0;
        while (x < WIDTH) : (x += 1) {
            const vx: u32 = (gpu_disp_x + x) & 0x3FF;
            const c555 = readLe16Slice(&vram, (row_vram + vx) * 2);
            const r5: u8 = @truncate(c555 & 0x1F);
            const g5: u8 = @truncate((c555 >> 5) & 0x1F);
            const b5: u8 = @truncate((c555 >> 10) & 0x1F);
            const dst: u32 = row_fb + x * 4;
            fb_rgba[dst] = (r5 << 3) | (r5 >> 2);
            fb_rgba[dst + 1] = (g5 << 3) | (g5 >> 2);
            fb_rgba[dst + 2] = (b5 << 3) | (b5 >> 2);
            fb_rgba[dst + 3] = 255;
        }
    }
    frame_dirty = true;
}

// ---------- SPU (24-Voice PlayStation ADPCM Sound Processing Unit) ----------

fn spuReset() void {
    @memset(&spu_ram, 0);
    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;
    for (&spu_voices) |*v| {
        v.* = .{};
    }
    spu_main_vol_l = 0;
    spu_main_vol_r = 0;
    spu_cnt = 0;
    spu_transfer_addr = 0;
    spu_transfer_ctrl = 0;
    spu_transfer_cur = 0;
    spu_endx = 0;
}

inline fn spuVolToI32(raw: u16) i32 {
    // Bit 15 == 0: fixed 15-bit signed volume (bits 0..14 << 1)
    // Bit 15 == 1: sweep mode (approximate as full positive for clean-room subset)
    if ((raw & 0x8000) != 0) return 0x7FFF;
    const shifted: u16 = raw << 1;
    return @as(i32, @as(i16, @bitCast(shifted)));
}

fn spuDecodeBlock(v: *SpuVoice, voice_idx: usize) void {
    const base: u32 = v.cur_addr & (SPU_RAM_SIZE - 16);
    const header = spu_ram[base];
    const flags = spu_ram[base + 1];
    var shift: u5 = @truncate(header & 0x0F);
    if (shift > 12) shift = 9;
    var filter: usize = (header >> 4) & 0x07;
    if (filter > 4) filter = 4;

    if ((flags & 0x04) != 0) {
        // Loop Start flag sets repeat address
        v.repeat_addr = @truncate((base >> 3) & 0xFFFF);
    }

    const f_pos = SPU_ADPCM_POS[filter];
    const f_neg = SPU_ADPCM_NEG[filter];

    var i: usize = 0;
    while (i < 14) : (i += 1) {
        const b = spu_ram[base + 2 + i];
        var nib: usize = 0;
        while (nib < 2) : (nib += 1) {
            const raw4: u4 = if (nib == 0) @truncate(b & 0x0F) else @truncate(b >> 4);
            const signed4: i32 = @as(i4, @bitCast(raw4));
            var sample: i32 = (signed4 << 12) >> shift;
            sample += (v.old1 * f_pos + v.old2 * f_neg + 32) >> 6;
            sample = @max(-32768, @min(32767, sample));
            v.old2 = v.old1;
            v.old1 = sample;
            v.decoded[i * 2 + nib] = @intCast(sample);
        }
    }

    v.last_flags = flags;
    if ((flags & 0x01) != 0) {
        // Loop End flag
        spu_endx |= (@as(u32, 1) << @as(u5, @intCast(voice_idx)));
        if ((flags & 0x02) != 0) {
            // Loop Repeat: jump to repeat_addr
            v.cur_addr = (@as(u32, v.repeat_addr) * 8) & (SPU_RAM_SIZE - 16);
        } else {
            // End without loop: silence voice
            v.active = false;
            v.env_level = 0;
            v.env_phase = 0;
        }
    } else {
        v.cur_addr = (base + 16) & (SPU_RAM_SIZE - 16);
    }
}

fn spuKeyOn(mask: u32) void {
    var i: usize = 0;
    while (i < SPU_VOICES) : (i += 1) {
        if ((mask & (@as(u32, 1) << @as(u5, @intCast(i)))) != 0) {
            var v = &spu_voices[i];
            v.cur_addr = (@as(u32, v.start_addr) * 8) & (SPU_RAM_SIZE - 16);
            v.pitch_counter = 0;
            v.sample_idx = 28;
            v.old1 = 0;
            v.old2 = 0;
            v.env_level = 0;
            v.env_phase = 1; // Attack
            v.env_counter = 0;
            v.active = true;
            spu_endx &= ~(@as(u32, 1) << @as(u5, @intCast(i)));
            spuDecodeBlock(v, i);
            v.sample_idx = 0;
        }
    }
}

fn spuKeyOff(mask: u32) void {
    var i: usize = 0;
    while (i < SPU_VOICES) : (i += 1) {
        if ((mask & (@as(u32, 1) << @as(u5, @intCast(i)))) != 0) {
            var v = &spu_voices[i];
            if (v.active) {
                v.env_phase = 4; // Release
                v.env_counter = 0;
            }
        }
    }
}

fn spuStepAdsr(v: *SpuVoice) void {
    switch (v.env_phase) {
        1 => { // Attack
            const shift: u32 = (v.adsr1 >> 10) & 0x1F;
            const step_idx: u32 = (v.adsr1 >> 8) & 0x03;
            const base_step: i32 = @intCast(7 - step_idx);
            const period: u32 = if (shift > 11) (@as(u32, 1) << @as(u5, @intCast(@min(shift - 11, 20)))) else 1;
            const mult: i32 = if (shift < 11) (@as(i32, 1) << @as(u5, @intCast(11 - shift))) else 1;
            v.env_counter +%= 1;
            if (v.env_counter >= period) {
                v.env_counter = 0;
                v.env_level += base_step * mult;
                if (v.env_level >= 0x7FFF) {
                    v.env_level = 0x7FFF;
                    v.env_phase = 2; // Decay
                }
            }
        },
        2 => { // Decay
            const shift: u32 = (v.adsr1 >> 4) & 0x0F;
            const sustain_target: i32 = @min(@as(i32, @intCast(((v.adsr1 & 0x0F) + 1))) * 0x800, 0x7FFF);
            const period: u32 = if (shift > 11) (@as(u32, 1) << @as(u5, @intCast(@min(shift - 11, 20)))) else 1;
            const mult: i32 = if (shift < 11) (@as(i32, 1) << @as(u5, @intCast(11 - shift))) else 1;
            v.env_counter +%= 1;
            if (v.env_counter >= period) {
                v.env_counter = 0;
                v.env_level -= 8 * mult;
                if (v.env_level <= sustain_target) {
                    v.env_level = sustain_target;
                    v.env_phase = 3; // Sustain
                }
            }
        },
        3 => { // Sustain
            const shift: u32 = (v.adsr2 >> 8) & 0x1F;
            if (shift == 0x1F) return; // Hold indefinitely
            const dir_dec: bool = ((v.adsr2 >> 13) & 1) != 0;
            const step_idx: u32 = (v.adsr2 >> 6) & 0x03;
            const base_step: i32 = if (dir_dec) -@as(i32, @intCast(8 - step_idx)) else @as(i32, @intCast(7 - step_idx));
            const period: u32 = if (shift > 11) (@as(u32, 1) << @as(u5, @intCast(@min(shift - 11, 20)))) else 1;
            const mult: i32 = if (shift < 11) (@as(i32, 1) << @as(u5, @intCast(11 - shift))) else 1;
            v.env_counter +%= 1;
            if (v.env_counter >= period) {
                v.env_counter = 0;
                v.env_level = @max(0, @min(0x7FFF, v.env_level + base_step * mult));
            }
        },
        4 => { // Release
            const shift: u32 = v.adsr2 & 0x1F;
            const period: u32 = if (shift > 11) (@as(u32, 1) << @as(u5, @intCast(@min(shift - 11, 20)))) else 1;
            const mult: i32 = if (shift < 11) (@as(i32, 1) << @as(u5, @intCast(11 - shift))) else 1;
            v.env_counter +%= 1;
            if (v.env_counter >= period) {
                v.env_counter = 0;
                v.env_level -= 8 * mult;
                if (v.env_level <= 0) {
                    v.env_level = 0;
                    v.env_phase = 0;
                    v.active = false;
                }
            }
        },
        else => {},
    }
}

fn spuRead16(p: u32) u16 {
    const off = p - 0x1F801C00;
    if (off < 0x180) {
        const v_idx: usize = @intCast(off >> 4);
        const reg = off & 0x0E;
        const v = &spu_voices[v_idx];
        return switch (reg) {
            0x00 => v.vol_l,
            0x02 => v.vol_r,
            0x04 => v.pitch,
            0x06 => v.start_addr,
            0x08 => v.adsr1,
            0x0A => v.adsr2,
            0x0C => @intCast(@max(0, @min(0x7FFF, v.env_level))),
            0x0E => v.repeat_addr,
            else => 0,
        };
    }
    return switch (p) {
        0x1F801D80 => spu_main_vol_l,
        0x1F801D82 => spu_main_vol_r,
        0x1F801D9C => @truncate(spu_endx & 0xFFFF),
        0x1F801D9E => @truncate((spu_endx >> 16) & 0xFF),
        0x1F801DA6 => spu_transfer_addr,
        0x1F801DAA => spu_cnt,
        0x1F801DAC => spu_transfer_ctrl,
        0x1F801DAE => spu_cnt & 0x003F, // SPUSTAT ready
        else => 0,
    };
}

fn spuWrite16(p: u32, val: u16) void {
    const off = p - 0x1F801C00;
    if (off < 0x180) {
        const v_idx: usize = @intCast(off >> 4);
        const reg = off & 0x0E;
        var v = &spu_voices[v_idx];
        switch (reg) {
            0x00 => v.vol_l = val,
            0x02 => v.vol_r = val,
            0x04 => v.pitch = val,
            0x06 => v.start_addr = val,
            0x08 => v.adsr1 = val,
            0x0A => v.adsr2 = val,
            0x0C => v.env_level = @as(i32, val & 0x7FFF),
            0x0E => v.repeat_addr = val,
            else => {},
        }
        return;
    }
    switch (p) {
        0x1F801D80 => spu_main_vol_l = val,
        0x1F801D82 => spu_main_vol_r = val,
        0x1F801D88 => spuKeyOn(@as(u32, val)),
        0x1F801D8A => spuKeyOn(@as(u32, val & 0xFF) << 16),
        0x1F801D8C => spuKeyOff(@as(u32, val)),
        0x1F801D8E => spuKeyOff(@as(u32, val & 0xFF) << 16),
        0x1F801DA6 => {
            spu_transfer_addr = val;
            spu_transfer_cur = (@as(u32, val) * 8) & (SPU_RAM_SIZE - 2);
        },
        0x1F801DA8 => {
            writeLe16Slice(&spu_ram, spu_transfer_cur, val);
            spu_transfer_cur = (spu_transfer_cur + 2) & (SPU_RAM_SIZE - 2);
        },
        0x1F801DAA => spu_cnt = val,
        0x1F801DAC => spu_transfer_ctrl = val,
        else => {},
    }
}

fn synthesizeAudioFrame() void {
    audio_frames_ready = @intCast(AUDIO_FRAMES_PER_FRAME);

    // SPUCNT bit 15 = SPU Enable, bit 14 = Unmute (1 = unmuted)
    if ((spu_cnt & 0xC000) != 0xC000) {
        @memset(&audio_pcm, 0);
        return;
    }

    const ml = spuVolToI32(spu_main_vol_l);
    const mr = spuVolToI32(spu_main_vol_r);

    var frame: usize = 0;
    while (frame < AUDIO_FRAMES_PER_FRAME) : (frame += 1) {
        var mix_l: i32 = 0;
        var mix_r: i32 = 0;

        var vi: usize = 0;
        while (vi < SPU_VOICES) : (vi += 1) {
            var v = &spu_voices[vi];
            if (!v.active) continue;

            spuStepAdsr(v);
            if (!v.active) continue;

            const idx = @min(v.sample_idx, 27);
            const raw: i32 = v.decoded[idx];
            const env_s: i32 = (raw * v.env_level) >> 15;
            const vl = spuVolToI32(v.vol_l);
            const vr = spuVolToI32(v.vol_r);
            mix_l += (env_s * vl) >> 15;
            mix_r += (env_s * vr) >> 15;

            const step: u32 = @min(@as(u32, v.pitch), 0x4000);
            v.pitch_counter += step;
            const adv = v.pitch_counter >> 12;
            v.pitch_counter &= 0x0FFF;
            v.sample_idx += adv;
            while (v.sample_idx >= 28 and v.active) {
                v.sample_idx -= 28;
                spuDecodeBlock(v, vi);
            }
        }

        const out_l: i64 = (@as(i64, mix_l) * @as(i64, ml)) >> 15;
        const out_r: i64 = (@as(i64, mix_r) * @as(i64, mr)) >> 15;
        audio_pcm[frame * 2] = @intCast(@max(-32768, @min(32767, out_l)));
        audio_pcm[frame * 2 + 1] = @intCast(@max(-32768, @min(32767, out_r)));
    }
}

inline fn virtToPhys(addr: u32) u32 {
    if (addr < 0xC0000000) {
        return addr & 0x1FFFFFFF;
    }
    return addr;
}

fn busRead8(addr: u32) u8 {
    const p = virtToPhys(addr);
    if (p < RAM_SIZE) {
        return main_ram[p];
    }
    if (p >= 0x1F800000 and p < 0x1F800400) {
        return scratchpad[p - 0x1F800000];
    }
    const w = busRead32(addr & ~@as(u32, 3));
    const shift: u5 = @intCast((addr & 3) * 8);
    return @truncate(w >> shift);
}

fn busRead16(addr: u32) u16 {
    const p = virtToPhys(addr & ~@as(u32, 1));
    if (p + 1 < RAM_SIZE) {
        return readLe16Slice(&main_ram, p);
    }
    if (p >= 0x1F800000 and p + 1 < 0x1F800400) {
        return readLe16Slice(&scratchpad, p - 0x1F800000);
    }
    if (p >= 0x1F801C00 and p < 0x1F802000) {
        return spuRead16(p);
    }
    const w = busRead32(addr & ~@as(u32, 3));
    const shift: u5 = @intCast((addr & 2) * 8);
    return @truncate(w >> shift);
}

fn busRead32(addr: u32) u32 {
    const p = virtToPhys(addr & ~@as(u32, 3));
    if (p + 3 < RAM_SIZE) {
        return readLe32Slice(&main_ram, p);
    }
    if (p >= 0x1F800000 and p + 3 < 0x1F800400) {
        return readLe32Slice(&scratchpad, p - 0x1F800000);
    }
    if (p >= 0x1F801C00 and p < 0x1F802000) {
        const lo16: u32 = spuRead16(p);
        const hi16: u32 = spuRead16(p + 2);
        return lo16 | (hi16 << 16);
    }
    switch (p) {
        0x1F801040 => {
            // Joypad MMIO: 16-bit active-low controller state in low halfword
            const active_low: u32 = (~input_mask) & 0xFFFF;
            return 0xFFFF0000 | active_low;
        },
        0x1F801044 => return 0x00000007, // Joypad status ready
        0x1F801070 => {
            // I_STAT read: if guest is polling waiting for VBlank, advance idle cycles
            // deterministically so real VBlank poll loops complete well within fuel budget.
            if ((i_stat & 1) == 0) {
                frame_cycles += 256;
                cycles += 256;
            }
            return i_stat;
        },
        0x1F801074 => return i_mask,
        0x1F801810 => return gpu_read_latch,
        0x1F801814 => {
            // GPUSTAT: ready to receive cmd/DMA/VRAM (bits 26,27,28 set)
            return 0x1C000000 | ((gpu_display_disabled & 1) << 23);
        },
        else => return 0,
    }
}

fn busWrite8(addr: u32, val: u8) void {
    const p = virtToPhys(addr);
    if (p < RAM_SIZE) {
        main_ram[p] = val;
        return;
    }
    if (p >= 0x1F800000 and p < 0x1F800400) {
        scratchpad[p - 0x1F800000] = val;
        return;
    }
}

fn busWrite16(addr: u32, val: u16) void {
    const p = virtToPhys(addr & ~@as(u32, 1));
    if (p + 1 < RAM_SIZE) {
        writeLe16Slice(&main_ram, p, val);
        return;
    }
    if (p >= 0x1F800000 and p + 1 < 0x1F800400) {
        writeLe16Slice(&scratchpad, p - 0x1F800000, val);
        return;
    }
    if (p >= 0x1F801C00 and p < 0x1F802000) {
        spuWrite16(p, val);
        return;
    }
    if (p == 0x1F801070) {
        i_stat &= @as(u32, val);
    } else if (p == 0x1F801074) {
        i_mask = @as(u32, val);
    }
}

fn busWrite32(addr: u32, val: u32) void {
    const p = virtToPhys(addr & ~@as(u32, 3));
    if (p + 3 < RAM_SIZE) {
        writeLe32Slice(&main_ram, p, val);
        return;
    }
    if (p >= 0x1F800000 and p + 3 < 0x1F800400) {
        writeLe32Slice(&scratchpad, p - 0x1F800000, val);
        return;
    }
    if (p >= 0x1F801C00 and p < 0x1F802000) {
        spuWrite16(p, @truncate(val));
        spuWrite16(p + 2, @truncate(val >> 16));
        return;
    }
    switch (p) {
        0x1F801070 => i_stat &= val,
        0x1F801074 => i_mask = val,
        0x1F801810 => gpuWriteGp0(val),
        0x1F801814 => gpuWriteGp1(val),
        else => {},
    }
}

fn stepOneInstruction() i32 {
    if (!rom_loaded or halted) return 0;

    // Clean-room OpenBIOS HLE trampoline for A0/B0/C0 BIOS vector calls
    const phys_pc = virtToPhys(pc);
    if (phys_pc == 0x000000A0 or phys_pc == 0x000000B0 or phys_pc == 0x000000C0) {
        // Return cleanly to caller ($ra) with $v0 = 0
        setReg(2, 0);
        pc = regs[31];
        next_pc = pc +% 4;
        regs[0] = 0;
        cycles += 4;
        frame_cycles += 4;
        fuel_used += 1;
        return 4;
    }

    const instr = busRead32(pc);
    const cur_pc = pc;
    pc = next_pc;
    next_pc = next_pc +% 4;

    const op: u6 = @truncate(instr >> 26);
    const rs: u5 = @truncate(instr >> 21);
    const rt: u5 = @truncate(instr >> 16);
    const rd: u5 = @truncate(instr >> 11);
    const shamt: u5 = @truncate(instr >> 6);
    const funct: u6 = @truncate(instr & 0x3F);
    const imm16: u32 = instr & 0xFFFF;
    const simm: u32 = signExtend16(imm16);
    const branch_target: u32 = pc +% (simm << 2);

    var cyc: u32 = 2;

    switch (op) {
        0x00 => { // SPECIAL
            switch (funct) {
                0x00 => setReg(rd, regs[rt] << shamt), // SLL
                0x02 => setReg(rd, regs[rt] >> shamt), // SRL
                0x03 => { // SRA
                    const s: i32 = @bitCast(regs[rt]);
                    setReg(rd, @bitCast(s >> shamt));
                },
                0x04 => { // SLLV
                    const s: u5 = @truncate(regs[rs]);
                    setReg(rd, regs[rt] << s);
                },
                0x06 => { // SRLV
                    const s: u5 = @truncate(regs[rs]);
                    setReg(rd, regs[rt] >> s);
                },
                0x07 => { // SRAV
                    const s: u5 = @truncate(regs[rs]);
                    const sv: i32 = @bitCast(regs[rt]);
                    setReg(rd, @bitCast(sv >> s));
                },
                0x08 => { // JR
                    next_pc = regs[rs];
                    cyc = 3;
                },
                0x09 => { // JALR
                    const target = regs[rs];
                    setReg(rd, cur_pc +% 8);
                    next_pc = target;
                    cyc = 3;
                },
                0x0C => { // SYSCALL (clean-room HLE)
                    setReg(2, 0);
                    cyc = 8;
                },
                0x0D => { // BREAK
                    halted = true;
                    cyc = 2;
                },
                0x10 => setReg(rd, hi), // MFHI
                0x11 => hi = regs[rs], // MTHI
                0x12 => setReg(rd, lo), // MFLO
                0x13 => lo = regs[rs], // MTLO
                0x18 => { // MULT
                    const a: i64 = @as(i32, @bitCast(regs[rs]));
                    const b: i64 = @as(i32, @bitCast(regs[rt]));
                    const prod: u64 = @bitCast(a * b);
                    lo = @truncate(prod);
                    hi = @truncate(prod >> 32);
                    cyc = 12;
                },
                0x19 => { // MULTU
                    const prod: u64 = @as(u64, regs[rs]) * @as(u64, regs[rt]);
                    lo = @truncate(prod);
                    hi = @truncate(prod >> 32);
                    cyc = 12;
                },
                0x1A => { // DIV
                    const n: i32 = @bitCast(regs[rs]);
                    const d: i32 = @bitCast(regs[rt]);
                    if (d == 0) {
                        hi = regs[rs];
                        lo = if (n >= 0) 0xFFFFFFFF else 1;
                    } else if (n == -2147483648 and d == -1) {
                        lo = 0x80000000;
                        hi = 0;
                    } else {
                        lo = @bitCast(@divTrunc(n, d));
                        hi = @bitCast(@rem(n, d));
                    }
                    cyc = 35;
                },
                0x1B => { // DIVU
                    const n: u32 = regs[rs];
                    const d: u32 = regs[rt];
                    if (d == 0) {
                        hi = n;
                        lo = 0xFFFFFFFF;
                    } else {
                        lo = n / d;
                        hi = n % d;
                    }
                    cyc = 35;
                },
                0x20, 0x21 => setReg(rd, regs[rs] +% regs[rt]), // ADD, ADDU
                0x22, 0x23 => setReg(rd, regs[rs] -% regs[rt]), // SUB, SUBU
                0x24 => setReg(rd, regs[rs] & regs[rt]), // AND
                0x25 => setReg(rd, regs[rs] | regs[rt]), // OR
                0x26 => setReg(rd, regs[rs] ^ regs[rt]), // XOR
                0x27 => setReg(rd, ~(regs[rs] | regs[rt])), // NOR
                0x2A => { // SLT
                    const a: i32 = @bitCast(regs[rs]);
                    const b: i32 = @bitCast(regs[rt]);
                    setReg(rd, if (a < b) 1 else 0);
                },
                0x2B => setReg(rd, if (regs[rs] < regs[rt]) 1 else 0), // SLTU
                else => {
                    last_error = ERR_INVALID_INSTRUCTION;
                    halted = true;
                    return -@as(i32, @intCast(ERR_INVALID_INSTRUCTION));
                },
            }
        },
        0x01 => { // REGIMM
            const s: i32 = @bitCast(regs[rs]);
            const is_bgez = (rt & 1) != 0;
            const is_link = (rt & 0x1E) == 0x10;
            if (is_link) setReg(31, cur_pc +% 8);
            const take = if (is_bgez) (s >= 0) else (s < 0);
            if (take) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x02 => { // J
            next_pc = (pc & 0xF0000000) | ((instr & 0x03FFFFFF) << 2);
            cyc = 3;
        },
        0x03 => { // JAL
            setReg(31, cur_pc +% 8);
            next_pc = (pc & 0xF0000000) | ((instr & 0x03FFFFFF) << 2);
            cyc = 3;
        },
        0x04 => { // BEQ
            if (regs[rs] == regs[rt]) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x05 => { // BNE
            if (regs[rs] != regs[rt]) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x06 => { // BLEZ
            const s: i32 = @bitCast(regs[rs]);
            if (s <= 0) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x07 => { // BGTZ
            const s: i32 = @bitCast(regs[rs]);
            if (s > 0) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x08, 0x09 => setReg(rt, regs[rs] +% simm), // ADDI, ADDIU
        0x0A => { // SLTI
            const a: i32 = @bitCast(regs[rs]);
            const b: i32 = @bitCast(simm);
            setReg(rt, if (a < b) 1 else 0);
        },
        0x0B => setReg(rt, if (regs[rs] < simm) 1 else 0), // SLTIU
        0x0C => setReg(rt, regs[rs] & imm16), // ANDI
        0x0D => setReg(rt, regs[rs] | imm16), // ORI
        0x0E => setReg(rt, regs[rs] ^ imm16), // XORI
        0x0F => setReg(rt, imm16 << 16), // LUI
        0x10 => { // COP0
            if (rs == 0x00) {
                setReg(rt, cp0[rd]); // MFC0
            } else if (rs == 0x04) {
                cp0[rd] = regs[rt]; // MTC0
            } else if (rs == 0x10 and funct == 0x10) {
                // RFE: restore interrupt enable mode bits
                const sr = cp0[12];
                cp0[12] = (sr & ~@as(u32, 0xF)) | ((sr >> 2) & 0xF);
            }
        },
        0x20 => { // LB
            const addr = regs[rs] +% simm;
            const b: i8 = @bitCast(busRead8(addr));
            setReg(rt, @bitCast(@as(i32, b)));
            cyc = 4;
        },
        0x21 => { // LH
            const addr = regs[rs] +% simm;
            const h: i16 = @bitCast(busRead16(addr));
            setReg(rt, @bitCast(@as(i32, h)));
            cyc = 4;
        },
        0x22 => { // LWL
            const addr = regs[rs] +% simm;
            const aligned = busRead32(addr & ~@as(u32, 3));
            const cur = regs[rt];
            const res = switch (addr & 3) {
                0 => (cur & 0x00FFFFFF) | (aligned << 24),
                1 => (cur & 0x0000FFFF) | (aligned << 16),
                2 => (cur & 0x000000FF) | (aligned << 8),
                else => aligned,
            };
            setReg(rt, res);
            cyc = 4;
        },
        0x23 => { // LW
            const addr = regs[rs] +% simm;
            setReg(rt, busRead32(addr));
            cyc = 4;
        },
        0x24 => { // LBU
            const addr = regs[rs] +% simm;
            setReg(rt, @as(u32, busRead8(addr)));
            cyc = 4;
        },
        0x25 => { // LHU
            const addr = regs[rs] +% simm;
            setReg(rt, @as(u32, busRead16(addr)));
            cyc = 4;
        },
        0x26 => { // LWR
            const addr = regs[rs] +% simm;
            const aligned = busRead32(addr & ~@as(u32, 3));
            const cur = regs[rt];
            const res = switch (addr & 3) {
                0 => aligned,
                1 => (cur & 0xFF000000) | (aligned >> 8),
                2 => (cur & 0xFFFF0000) | (aligned >> 16),
                else => (cur & 0xFFFFFF00) | (aligned >> 24),
            };
            setReg(rt, res);
            cyc = 4;
        },
        0x28 => { // SB
            busWrite8(regs[rs] +% simm, @truncate(regs[rt]));
            cyc = 4;
        },
        0x29 => { // SH
            busWrite16(regs[rs] +% simm, @truncate(regs[rt]));
            cyc = 4;
        },
        0x2A => { // SWL
            const addr = regs[rs] +% simm;
            const aligned_addr = addr & ~@as(u32, 3);
            const cur = busRead32(aligned_addr);
            const v = regs[rt];
            const out = switch (addr & 3) {
                0 => (cur & 0xFFFFFF00) | (v >> 24),
                1 => (cur & 0xFFFF0000) | (v >> 16),
                2 => (cur & 0xFF000000) | (v >> 8),
                else => v,
            };
            busWrite32(aligned_addr, out);
            cyc = 4;
        },
        0x2B => { // SW
            busWrite32(regs[rs] +% simm, regs[rt]);
            cyc = 4;
        },
        0x2E => { // SWR
            const addr = regs[rs] +% simm;
            const aligned_addr = addr & ~@as(u32, 3);
            const cur = busRead32(aligned_addr);
            const v = regs[rt];
            const out = switch (addr & 3) {
                0 => v,
                1 => (cur & 0x000000FF) | (v << 8),
                2 => (cur & 0x0000FFFF) | (v << 16),
                else => (cur & 0x00FFFFFF) | (v << 24),
            };
            busWrite32(aligned_addr, out);
            cyc = 4;
        },
        else => {
            last_error = ERR_INVALID_INSTRUCTION;
            halted = true;
            return -@as(i32, @intCast(ERR_INVALID_INSTRUCTION));
        },
    }

    regs[0] = 0;
    cycles += cyc;
    frame_cycles += cyc;
    fuel_used += 1;
    return @intCast(cyc);
}

// ---------- Plaza ABI v1 Exports ----------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn psx_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba);
}

export fn psx_get_fb_len() u32 {
    return FB_LEN;
}

export fn psx_get_ram_ptr() u32 {
    return @intFromPtr(&main_ram);
}

export fn psx_get_ram_len() u32 {
    return RAM_SIZE;
}

export fn psx_get_vram_ptr() u32 {
    return @intFromPtr(&vram);
}

export fn psx_get_vram_len() u32 {
    return VRAM_SIZE;
}

export fn psx_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}

export fn psx_get_rom_cap() u32 {
    return ROM_CAP;
}

export fn psx_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}

export fn psx_get_state_len() u32 {
    return STATE_LEN;
}

export fn psx_reset() void {
    @memset(&main_ram, 0);
    @memset(&scratchpad, 0);
    @memset(&vram, 0);
    @memset(&fb_rgba, 0);
    @memset(&regs, 0);
    @memset(&cp0, 0);
    cp0[15] = 0x00000002; // R3000A PRId
    hi = 0;
    lo = 0;
    pc = 0x80010000;
    next_pc = 0x80010004;
    regs[29] = 0x801FFFF0; // $sp
    regs[30] = 0x801FFFF0; // $fp
    rom_len = 0;
    rom_loaded = false;
    halted = false;
    last_error = ERR_NONE;
    cycles = 0;
    frame_cycles = 0;
    frame_count = 0;
    fuel_used = 0;
    budget_misses = 0;
    frame_dirty = false;
    i_stat = 0;
    i_mask = 0;
    input_mask = 0;
    gpuReset();
    spuReset();
}

export fn psx_load_rom(len: u32) i32 {
    if (len <= PSX_HEADER_SIZE) {
        last_error = ERR_TRUNCATED_ROM;
        return -@as(i32, @intCast(ERR_TRUNCATED_ROM));
    }
    if (len > ROM_CAP) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, @intCast(ERR_ROM_TOO_LARGE));
    }

    // Verify 8-byte ASCII magic "PS-X EXE"
    const magic = "PS-X EXE";
    var i: u32 = 0;
    while (i < 8) : (i += 1) {
        if (rom_buf[i] != magic[i]) {
            last_error = ERR_BAD_MAGIC;
            return -@as(i32, @intCast(ERR_BAD_MAGIC));
        }
    }

    const init_pc = readLe32Slice(&rom_buf, 0x10);
    const init_gp = readLe32Slice(&rom_buf, 0x14);
    const load_addr = readLe32Slice(&rom_buf, 0x18);
    const text_size = readLe32Slice(&rom_buf, 0x1C);
    const sp_base = readLe32Slice(&rom_buf, 0x30);
    const sp_offset = readLe32Slice(&rom_buf, 0x34);

    // Validate initial PC: 4-byte aligned, KSEG0 RAM 0x80010000..0x801FFFFC
    if ((init_pc & 3) != 0 or init_pc < 0x80010000 or init_pc > 0x801FFFFC) {
        last_error = ERR_INVALID_ENTRY_PC;
        return -@as(i32, @intCast(ERR_INVALID_ENTRY_PC));
    }

    // Validate load address: 4-byte aligned, KSEG0 RAM 0x80010000..0x801FFFFC
    if ((load_addr & 3) != 0 or load_addr < 0x80010000 or load_addr > 0x801FFFFC) {
        last_error = ERR_INVALID_LOAD_ADDR;
        return -@as(i32, @intCast(ERR_INVALID_LOAD_ADDR));
    }

    const ram_off = load_addr & 0x1FFFFF;
    if (text_size == 0 or (text_size & 3) != 0 or
        PSX_HEADER_SIZE + text_size > len or
        ram_off + text_size > RAM_SIZE)
    {
        last_error = ERR_INVALID_TEXT_SIZE;
        return -@as(i32, @intCast(ERR_INVALID_TEXT_SIZE));
    }

    // Commit atomically after all header checks pass
    psx_reset();
    @memcpy(main_ram[ram_off .. ram_off + text_size], rom_buf[PSX_HEADER_SIZE .. PSX_HEADER_SIZE + text_size]);

    rom_len = len;
    rom_loaded = true;
    pc = init_pc;
    next_pc = init_pc +% 4;
    regs[28] = init_gp;
    if (sp_base != 0) {
        const sp_val = sp_base +% sp_offset;
        regs[29] = sp_val;
        regs[30] = sp_val;
    } else {
        regs[29] = 0x801FFFF0;
        regs[30] = 0x801FFFF0;
    }
    regs[0] = 0;
    renderFramebuffer();
    return 0;
}

export fn psx_step_instruction() i32 {
    if (!rom_loaded or halted) return 0;
    fuel_used = 0;
    const res = stepOneInstruction();
    if (res < 0) return res;
    if (frame_cycles >= CYCLES_PER_FRAME) {
        frame_cycles -= CYCLES_PER_FRAME;
        i_stat |= 1; // VBlank IRQ flag
        frame_count += 1;
        renderFramebuffer();
    }
    return res;
}

export fn psx_run_frame(max_fuel_in: u32) i32 {
    if (!rom_loaded or halted) return 0;
    const max_fuel = @min(@max(max_fuel_in, 1), MAX_ALLOWED_FUEL);
    fuel_used = 0;
    frame_dirty = false;

    while (fuel_used < max_fuel and !halted) {
        const res = stepOneInstruction();
        if (res < 0) {
            renderFramebuffer();
            synthesizeAudioFrame();
            return res;
        }
        if (frame_cycles >= CYCLES_PER_FRAME) {
            frame_cycles -= CYCLES_PER_FRAME;
            i_stat |= 1; // VBlank IRQ flag
            frame_count += 1;
            renderFramebuffer();
            synthesizeAudioFrame();
            return 1;
        }
    }

    if (!halted) {
        budget_misses += 1;
        last_error = ERR_FUEL_EXHAUSTED;
    }
    renderFramebuffer();
    synthesizeAudioFrame();
    return 0;
}

export fn psx_set_input(active_high_mask: u32) void {
    input_mask = active_high_mask & 0x3FFF;
}

export fn psx_save_state() u32 {
    @memset(state_buf[0..STATE_HEADER_SIZE], 0);
    var off: u32 = 0;
    writeLe32Slice(&state_buf, off, STATE_MAGIC);
    off += 4;
    writeLe32Slice(&state_buf, off, STATE_VERSION);
    off += 4;
    writeLe32Slice(&state_buf, off, rom_len);
    off += 4;
    writeLe32Slice(&state_buf, off, if (rom_loaded) 1 else 0);
    off += 4;
    writeLe32Slice(&state_buf, off, if (halted) 1 else 0);
    off += 4;
    writeLe32Slice(&state_buf, off, last_error);
    off += 4;
    writeLe32Slice(&state_buf, off, pc);
    off += 4;
    writeLe32Slice(&state_buf, off, next_pc);
    off += 4;
    writeLe32Slice(&state_buf, off, hi);
    off += 4;
    writeLe32Slice(&state_buf, off, lo);
    off += 4;
    writeLe32Slice(&state_buf, off, @truncate(cycles));
    off += 4;
    writeLe32Slice(&state_buf, off, @truncate(cycles >> 32));
    off += 4;
    writeLe32Slice(&state_buf, off, frame_cycles);
    off += 4;
    writeLe32Slice(&state_buf, off, frame_count);
    off += 4;
    writeLe32Slice(&state_buf, off, fuel_used);
    off += 4;
    writeLe32Slice(&state_buf, off, budget_misses);
    off += 4;
    writeLe32Slice(&state_buf, off, i_stat);
    off += 4;
    writeLe32Slice(&state_buf, off, i_mask);
    off += 4;
    writeLe32Slice(&state_buf, off, input_mask);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_len);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_expected);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_mode);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_tx_x);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_tx_y);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_tx_w);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_tx_h);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_tx_cur_x);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_tx_cur_y);
    off += 4;
    writeLe32Slice(&state_buf, off, gp0_tx_rem_halfwords);
    off += 4;
    writeLe32Slice(&state_buf, off, gpu_display_disabled);
    off += 4;
    writeLe32Slice(&state_buf, off, gpu_disp_x);
    off += 4;
    writeLe32Slice(&state_buf, off, gpu_disp_y);
    off += 4;
    writeLe32Slice(&state_buf, off, @bitCast(gpu_draw_x1));
    off += 4;
    writeLe32Slice(&state_buf, off, @bitCast(gpu_draw_y1));
    off += 4;
    writeLe32Slice(&state_buf, off, @bitCast(gpu_draw_x2));
    off += 4;
    writeLe32Slice(&state_buf, off, @bitCast(gpu_draw_y2));
    off += 4;
    writeLe32Slice(&state_buf, off, @bitCast(gpu_draw_off_x));
    off += 4;
    writeLe32Slice(&state_buf, off, @bitCast(gpu_draw_off_y));
    off += 4;
    writeLe32Slice(&state_buf, off, gpu_read_latch);
    off += 4;

    // 32 GPRs (128 bytes)
    var r: u32 = 0;
    while (r < 32) : (r += 1) {
        writeLe32Slice(&state_buf, off, regs[r]);
        off += 4;
    }
    // 16 GP0 buffer words (64 bytes)
    var g: u32 = 0;
    while (g < 16) : (g += 1) {
        writeLe32Slice(&state_buf, off, gp0_buf[g]);
        off += 4;
    }
    // Key CP0 regs (Status, Cause, EPC, PRId)
    writeLe32Slice(&state_buf, off, cp0[12]);
    off += 4;
    writeLe32Slice(&state_buf, off, cp0[13]);
    off += 4;
    writeLe32Slice(&state_buf, off, cp0[14]);
    off += 4;
    writeLe32Slice(&state_buf, off, cp0[15]);

    @memcpy(state_buf[STATE_HEADER_SIZE .. STATE_HEADER_SIZE + RAM_SIZE], &main_ram);
    @memcpy(
        state_buf[STATE_HEADER_SIZE + RAM_SIZE .. STATE_HEADER_SIZE + RAM_SIZE + SCRATCHPAD_SIZE],
        &scratchpad,
    );
    const vram_start: u32 = STATE_HEADER_SIZE + RAM_SIZE + SCRATCHPAD_SIZE;
    @memcpy(state_buf[vram_start .. vram_start + VRAM_SIZE], &vram);

    const spu_state_start: u32 = vram_start + VRAM_SIZE;
    @memset(state_buf[spu_state_start .. spu_state_start + SPU_STATE_SIZE], 0);
    var soff: u32 = spu_state_start;
    writeLe32Slice(&state_buf, soff, spu_cnt);
    soff += 4;
    writeLe32Slice(&state_buf, soff, spu_main_vol_l);
    soff += 4;
    writeLe32Slice(&state_buf, soff, spu_main_vol_r);
    soff += 4;
    writeLe32Slice(&state_buf, soff, spu_transfer_addr);
    soff += 4;
    writeLe32Slice(&state_buf, soff, spu_transfer_ctrl);
    soff += 4;
    writeLe32Slice(&state_buf, soff, spu_transfer_cur);
    soff += 4;
    writeLe32Slice(&state_buf, soff, spu_endx);
    soff = spu_state_start + 32;

    var vi: usize = 0;
    while (vi < SPU_VOICES) : (vi += 1) {
        const v = &spu_voices[vi];
        var vo = soff;
        writeLe32Slice(&state_buf, vo, @as(u32, v.vol_l) | (@as(u32, v.vol_r) << 16));
        vo += 4;
        writeLe32Slice(&state_buf, vo, @as(u32, v.pitch) | (@as(u32, v.start_addr) << 16));
        vo += 4;
        writeLe32Slice(&state_buf, vo, @as(u32, v.adsr1) | (@as(u32, v.adsr2) << 16));
        vo += 4;
        writeLe32Slice(&state_buf, vo, @as(u32, v.repeat_addr) | (@as(u32, v.env_phase) << 16) | (@as(u32, if (v.active) 1 else 0) << 24));
        vo += 4;
        writeLe32Slice(&state_buf, vo, v.cur_addr);
        vo += 4;
        writeLe32Slice(&state_buf, vo, v.pitch_counter);
        vo += 4;
        writeLe32Slice(&state_buf, vo, v.sample_idx);
        vo += 4;
        writeLe32Slice(&state_buf, vo, @bitCast(v.old1));
        vo += 4;
        writeLe32Slice(&state_buf, vo, @bitCast(v.old2));
        vo += 4;
        writeLe32Slice(&state_buf, vo, @bitCast(v.env_level));
        vo += 4;
        writeLe32Slice(&state_buf, vo, v.env_counter);
        vo += 4;
        writeLe32Slice(&state_buf, vo, v.last_flags);
        vo += 4;
        var si: usize = 0;
        while (si < 28) : (si += 1) {
            writeLe16Slice(&state_buf, vo, @bitCast(v.decoded[si]));
            vo += 2;
        }
        soff += SPU_VOICE_STATE_STRIDE;
    }

    const spu_ram_start: u32 = spu_state_start + SPU_STATE_SIZE;
    @memcpy(state_buf[spu_ram_start .. spu_ram_start + SPU_RAM_SIZE], &spu_ram);
    return STATE_LEN;
}

export fn psx_load_state(len: u32) i32 {
    if (len != STATE_LEN) {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const magic = readLe32Slice(&state_buf, 0);
    const version = readLe32Slice(&state_buf, 4);
    const saved_rom_len = readLe32Slice(&state_buf, 8);
    const saved_rom_loaded = readLe32Slice(&state_buf, 12);
    const saved_halted = readLe32Slice(&state_buf, 16);
    const saved_pc = readLe32Slice(&state_buf, 24);
    const saved_next_pc = readLe32Slice(&state_buf, 28);
    const saved_gp0_len = readLe32Slice(&state_buf, 76);
    const saved_gp0_mode = readLe32Slice(&state_buf, 84);
    const saved_disp_dis = readLe32Slice(&state_buf, 116);

    // Validate all header invariants BEFORE mutating live state
    if (magic != STATE_MAGIC or version != STATE_VERSION or
        saved_rom_len != rom_len or saved_rom_loaded > 1 or saved_halted > 1 or
        (saved_pc & 3) != 0 or (saved_next_pc & 3) != 0 or
        saved_gp0_len > 16 or saved_gp0_mode > 1 or saved_disp_dis > 1)
    {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    var off: u32 = 12;
    rom_loaded = readLe32Slice(&state_buf, off) != 0;
    off += 4;
    halted = readLe32Slice(&state_buf, off) != 0;
    off += 4;
    last_error = readLe32Slice(&state_buf, off);
    off += 4;
    pc = readLe32Slice(&state_buf, off);
    off += 4;
    next_pc = readLe32Slice(&state_buf, off);
    off += 4;
    hi = readLe32Slice(&state_buf, off);
    off += 4;
    lo = readLe32Slice(&state_buf, off);
    off += 4;
    const cyc_lo: u64 = readLe32Slice(&state_buf, off);
    off += 4;
    const cyc_hi: u64 = readLe32Slice(&state_buf, off);
    off += 4;
    cycles = cyc_lo | (cyc_hi << 32);
    frame_cycles = readLe32Slice(&state_buf, off);
    off += 4;
    frame_count = readLe32Slice(&state_buf, off);
    off += 4;
    fuel_used = readLe32Slice(&state_buf, off);
    off += 4;
    budget_misses = readLe32Slice(&state_buf, off);
    off += 4;
    i_stat = readLe32Slice(&state_buf, off);
    off += 4;
    i_mask = readLe32Slice(&state_buf, off);
    off += 4;
    input_mask = readLe32Slice(&state_buf, off) & 0x3FFF;
    off += 4;
    gp0_len = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_expected = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_mode = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_tx_x = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_tx_y = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_tx_w = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_tx_h = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_tx_cur_x = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_tx_cur_y = readLe32Slice(&state_buf, off);
    off += 4;
    gp0_tx_rem_halfwords = readLe32Slice(&state_buf, off);
    off += 4;
    gpu_display_disabled = readLe32Slice(&state_buf, off);
    off += 4;
    gpu_disp_x = readLe32Slice(&state_buf, off) & 0x3FF;
    off += 4;
    gpu_disp_y = readLe32Slice(&state_buf, off) & 0x1FF;
    off += 4;
    gpu_draw_x1 = @bitCast(readLe32Slice(&state_buf, off));
    off += 4;
    gpu_draw_y1 = @bitCast(readLe32Slice(&state_buf, off));
    off += 4;
    gpu_draw_x2 = @bitCast(readLe32Slice(&state_buf, off));
    off += 4;
    gpu_draw_y2 = @bitCast(readLe32Slice(&state_buf, off));
    off += 4;
    gpu_draw_off_x = @bitCast(readLe32Slice(&state_buf, off));
    off += 4;
    gpu_draw_off_y = @bitCast(readLe32Slice(&state_buf, off));
    off += 4;
    gpu_read_latch = readLe32Slice(&state_buf, off);
    off += 4;

    var r: u32 = 0;
    while (r < 32) : (r += 1) {
        regs[r] = readLe32Slice(&state_buf, off);
        off += 4;
    }
    regs[0] = 0;

    var g: u32 = 0;
    while (g < 16) : (g += 1) {
        gp0_buf[g] = readLe32Slice(&state_buf, off);
        off += 4;
    }
    cp0[12] = readLe32Slice(&state_buf, off);
    off += 4;
    cp0[13] = readLe32Slice(&state_buf, off);
    off += 4;
    cp0[14] = readLe32Slice(&state_buf, off);
    off += 4;
    cp0[15] = readLe32Slice(&state_buf, off);

    @memcpy(&main_ram, state_buf[STATE_HEADER_SIZE .. STATE_HEADER_SIZE + RAM_SIZE]);
    @memcpy(
        &scratchpad,
        state_buf[STATE_HEADER_SIZE + RAM_SIZE .. STATE_HEADER_SIZE + RAM_SIZE + SCRATCHPAD_SIZE],
    );
    const vram_start: u32 = STATE_HEADER_SIZE + RAM_SIZE + SCRATCHPAD_SIZE;
    @memcpy(&vram, state_buf[vram_start .. vram_start + VRAM_SIZE]);

    const spu_state_start: u32 = vram_start + VRAM_SIZE;
    var soff: u32 = spu_state_start;
    spu_cnt = @truncate(readLe32Slice(&state_buf, soff));
    soff += 4;
    spu_main_vol_l = @truncate(readLe32Slice(&state_buf, soff));
    soff += 4;
    spu_main_vol_r = @truncate(readLe32Slice(&state_buf, soff));
    soff += 4;
    spu_transfer_addr = @truncate(readLe32Slice(&state_buf, soff));
    soff += 4;
    spu_transfer_ctrl = @truncate(readLe32Slice(&state_buf, soff));
    soff += 4;
    spu_transfer_cur = readLe32Slice(&state_buf, soff) & (SPU_RAM_SIZE - 2);
    soff += 4;
    spu_endx = readLe32Slice(&state_buf, soff);
    soff = spu_state_start + 32;

    var vi: usize = 0;
    while (vi < SPU_VOICES) : (vi += 1) {
        var v = &spu_voices[vi];
        var vo = soff;
        const w0 = readLe32Slice(&state_buf, vo);
        vo += 4;
        v.vol_l = @truncate(w0);
        v.vol_r = @truncate(w0 >> 16);
        const w1 = readLe32Slice(&state_buf, vo);
        vo += 4;
        v.pitch = @truncate(w1);
        v.start_addr = @truncate(w1 >> 16);
        const w2 = readLe32Slice(&state_buf, vo);
        vo += 4;
        v.adsr1 = @truncate(w2);
        v.adsr2 = @truncate(w2 >> 16);
        const w3 = readLe32Slice(&state_buf, vo);
        vo += 4;
        v.repeat_addr = @truncate(w3);
        v.env_phase = @truncate((w3 >> 16) & 0xFF);
        v.active = ((w3 >> 24) & 1) != 0;
        v.cur_addr = readLe32Slice(&state_buf, vo) & (SPU_RAM_SIZE - 16);
        vo += 4;
        v.pitch_counter = readLe32Slice(&state_buf, vo) & 0x0FFF;
        vo += 4;
        v.sample_idx = @min(readLe32Slice(&state_buf, vo), 28);
        vo += 4;
        v.old1 = @bitCast(readLe32Slice(&state_buf, vo));
        vo += 4;
        v.old2 = @bitCast(readLe32Slice(&state_buf, vo));
        vo += 4;
        v.env_level = @max(0, @min(0x7FFF, @as(i32, @bitCast(readLe32Slice(&state_buf, vo)))));
        vo += 4;
        v.env_counter = readLe32Slice(&state_buf, vo);
        vo += 4;
        v.last_flags = @truncate(readLe32Slice(&state_buf, vo));
        vo += 4;
        var si: usize = 0;
        while (si < 28) : (si += 1) {
            v.decoded[si] = @bitCast(readLe16Slice(&state_buf, vo));
            vo += 2;
        }
        soff += SPU_VOICE_STATE_STRIDE;
    }

    const spu_ram_start: u32 = spu_state_start + SPU_STATE_SIZE;
    @memcpy(&spu_ram, state_buf[spu_ram_start .. spu_ram_start + SPU_RAM_SIZE]);
    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;

    renderFramebuffer();
    return 0;
}

export fn psx_get_pc() u32 {
    return pc;
}

export fn psx_get_sp() u32 {
    return regs[29];
}

export fn psx_get_hi() u32 {
    return hi;
}

export fn psx_get_lo() u32 {
    return lo;
}

export fn psx_get_reg(idx: u32) u32 {
    if (idx >= 32) return 0;
    return regs[idx];
}

export fn psx_read_byte(addr: u32) u32 {
    return @as(u32, busRead8(addr));
}

export fn psx_get_cycles() u32 {
    return @truncate(cycles);
}

export fn psx_get_cycles_hi() u32 {
    return @truncate(cycles >> 32);
}

export fn psx_get_frame_count() u32 {
    return frame_count;
}

export fn psx_get_halted() u32 {
    return if (halted) 1 else 0;
}

export fn psx_get_last_error() u32 {
    return last_error;
}

export fn psx_get_fuel_used() u32 {
    return fuel_used;
}

export fn psx_get_budget_misses() u32 {
    return budget_misses;
}

export fn psx_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}

export fn psx_get_audio_ptr() u32 {
    return @intFromPtr(&audio_pcm);
}

export fn psx_get_audio_len() u32 {
    return audio_frames_ready;
}

export fn psx_get_audio_sample_rate() u32 {
    return AUDIO_SAMPLE_RATE;
}
