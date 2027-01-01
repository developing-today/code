// Clean-room CHIP-8 / Super-CHIP / XO-CHIP VM Core (Zig 0.16.0 -> wasm32-freestanding).
//
// Zero imports, zero heap allocator, static linear-memory buffers only.
// 1:1 behavioral parity with `pkgs/id/apps/chip8/game/Game.roc` across all 3 profiles:
//   0 = chip8     (4 KiB RAM, 3584 B max ROM, 64x32 1-plane, wrap draw, in-place shift)
//   1 = superchip (4 KiB RAM, 3584 B max ROM, 64x32/128x64 1-plane, clip draw, bigfont, RPL[0..7], BNNN+Vx)
//   2 = xochip    (64 KiB RAM, 65024 B max ROM, 64x32/128x64 2-plane, wrap draw, F000 NNNN, 5XY2/5XY3, 00DN, audio pattern/pitch, RPL[0..15])

const ABI_VERSION: u32 = 1;

const PROFILE_CHIP8: u32 = 0;
const PROFILE_SUPERCHIP: u32 = 1;
const PROFILE_XOCHIP: u32 = 2;

const BASE_MEM_SIZE: usize = 4096;
const XOCHIP_MEM_SIZE: usize = 65536;
const ROM_BASE: usize = 0x200;
const BASE_MAX_ROM: usize = BASE_MEM_SIZE - ROM_BASE; // 3584
const XOCHIP_MAX_ROM: usize = XOCHIP_MEM_SIZE - ROM_BASE; // 65024

const FONT_BASE: usize = 0x050;
const BIGFONT_BASE: usize = 0x0A0;

const LORES_W: usize = 64;
const LORES_H: usize = 32;
const HIRES_W: usize = 128;
const HIRES_H: usize = 64;
const MAX_PIXELS: usize = HIRES_W * HIRES_H; // 8192
const MAX_FB_BYTES: usize = MAX_PIXELS * 4; // 32768

const MAX_STACK: usize = 16;
const DEFAULT_SEED: u64 = 2685821657736338717;
const ZERO_SEED_FALLBACK: u64 = 88172645463325252;
const DEFAULT_PITCH: u8 = 64;
const DEFAULT_TICKRATE: u32 = 10;
const MAX_TICKRATE: u32 = 1000;

// Error codes matching adapter CORE_ERROR_CODES
const ERR_NONE: u32 = 0;
const ERR_PC_OOB: u32 = 1;
const ERR_STACK_UNDERFLOW: u32 = 2;
const ERR_STACK_OVERFLOW: u32 = 3;
const ERR_INVALID_OPCODE: u32 = 4;
const ERR_EXIT: u32 = 5;
const ERR_MEM_OOB: u32 = 6;
const ERR_UNSUPPORTED_PROFILE: u32 = 7;
const ERR_ROM_TOO_LARGE: u32 = 8;
const ERR_EMPTY_ROM: u32 = 9;
const ERR_INVALID_STATE: u32 = 10;

// 4-color RGBA8888 palette matching `pkgs/id-explorer/system/system.mjs:847-868`
const PALETTE: [4][4]u8 = .{
    .{ 11, 17, 24, 255 }, // 0: #0b1118 dark background
    .{ 0, 255, 136, 255 }, // 1: #00ff88 plane 1 phosphor green
    .{ 255, 226, 56, 255 }, // 2: #ffe238 plane 2 bright yellow
    .{ 248, 250, 252, 255 }, // 3: #f8fafc both planes bright white
};

// Standard 5-byte hex fontset (digits 0..F, 80 bytes at 0x050..0x09F)
const FONTSET: [80]u8 = .{
    0xF0, 0x90, 0x90, 0x90, 0xF0, // 0
    0x20, 0x60, 0x20, 0x20, 0x70, // 1
    0xF0, 0x10, 0xF0, 0x80, 0xF0, // 2
    0xF0, 0x10, 0xF0, 0x10, 0xF0, // 3
    0x90, 0x90, 0xF0, 0x10, 0x10, // 4
    0xF0, 0x80, 0xF0, 0x10, 0xF0, // 5
    0xF0, 0x80, 0xF0, 0x90, 0xF0, // 6
    0xF0, 0x10, 0x20, 0x40, 0x40, // 7
    0xF0, 0x90, 0xF0, 0x90, 0xF0, // 8
    0xF0, 0x90, 0xF0, 0x10, 0xF0, // 9
    0xF0, 0x90, 0xF0, 0x90, 0x90, // A
    0xE0, 0x90, 0xE0, 0x90, 0xE0, // B
    0xF0, 0x80, 0x80, 0x80, 0xF0, // C
    0xE0, 0x90, 0x90, 0x90, 0xE0, // D
    0xF0, 0x80, 0xF0, 0x80, 0xF0, // E
    0xF0, 0x80, 0xF0, 0x80, 0x80, // F
};

// Original 8x10 hex fontset (digits 0..F, 160 bytes at 0x0A0..0x13F) for superchip/xochip FX30
const BIGFONTSET: [160]u8 = .{
    0x3C, 0x7E, 0xE7, 0xC3, 0xC3, 0xC3, 0xC3, 0xE7, 0x7E, 0x3C, // 0
    0x18, 0x38, 0x78, 0x18, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x7E, // 1
    0x3C, 0x7E, 0xC3, 0x03, 0x0E, 0x1C, 0x38, 0x70, 0xFF, 0xFF, // 2
    0x7E, 0xFF, 0x03, 0x03, 0x3E, 0x3E, 0x03, 0x03, 0xFF, 0x7E, // 3
    0x06, 0x0E, 0x1E, 0x36, 0x66, 0xC6, 0xFF, 0xFF, 0x06, 0x06, // 4
    0xFF, 0xFF, 0xC0, 0xC0, 0xFE, 0x03, 0x03, 0xC3, 0x7E, 0x3C, // 5
    0x3C, 0x7E, 0xC0, 0xC0, 0xFE, 0xFF, 0xC3, 0xC3, 0x7E, 0x3C, // 6
    0xFF, 0xFF, 0x03, 0x06, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x30, // 7
    0x3C, 0x7E, 0xC3, 0xC3, 0x7E, 0x7E, 0xC3, 0xC3, 0x7E, 0x3C, // 8
    0x3C, 0x7E, 0xC3, 0xC3, 0x7F, 0x3F, 0x03, 0x03, 0x7E, 0x3C, // 9
    0x18, 0x3C, 0x66, 0xC3, 0xC3, 0xFF, 0xFF, 0xC3, 0xC3, 0xC3, // A
    0xFC, 0xFE, 0xC3, 0xC3, 0xFE, 0xFE, 0xC3, 0xC3, 0xFE, 0xFC, // B
    0x3C, 0x7E, 0xC3, 0xC0, 0xC0, 0xC0, 0xC0, 0xC3, 0x7E, 0x3C, // C
    0xFC, 0xFE, 0xC7, 0xC3, 0xC3, 0xC3, 0xC3, 0xC7, 0xFE, 0xFC, // D
    0xFF, 0xFF, 0xC0, 0xC0, 0xFC, 0xFC, 0xC0, 0xC0, 0xFF, 0xFF, // E
    0xFF, 0xFF, 0xC0, 0xC0, 0xFC, 0xFC, 0xC0, 0xC0, 0xC0, 0xC0, // F
};

// Binary save-state layout:
// [0..4]   magic "CH8S"
// [4..8]   version (u32 = 1)
// [8..12]  profile (u32: 0..2)
// [12..16] tickrate (u32)
// [16..20] pc (u32)
// [20..24] i_reg (u32)
// [24..28] sp (u32)
// [28..32] flags: bit0=halted, bit1=hires, bit2=has_rom
// [32..36] last_error (u32)
// [36..40] frame_count (u32)
// [40..44] rom_len (u32)
// [44..48] dt (u8), st (u8), planes (u8), pitch (u8)
// [48..56] cycles (u64)
// [56..64] rng (u64)
// [64..72] seed (u64)
// [72..76] key_mask (u32)
// [76..92] v[16]
// [92..108] rpl[16]
// [108..124] audio_pattern[16]
// [124..156] stack[16] (u16 LE each = 32 bytes)
// [156..160] reserved (4 bytes = 0)
// [160..65696] ram[65536]
// [65696..73888] plane0[8192]
// [73888..82080] plane1[8192]
// [82080..147104] rom_buf[65024]
const STATE_HEADER_LEN: usize = 160;
const STATE_TOTAL_LEN: usize = STATE_HEADER_LEN + XOCHIP_MEM_SIZE + MAX_PIXELS + MAX_PIXELS + XOCHIP_MAX_ROM;

const AUDIO_SAMPLE_RATE: u32 = 44100;
const AUDIO_FRAMES_PER_FRAME: usize = 735;
const AUDIO_PHASE_INC_440: u32 = 42851727; // round(440.0 * 2^32 / 44100.0)
const AUDIO_AMPLITUDE: i16 = 8192;

// Precomputed XO-CHIP phase increments per 44.1 kHz sample for pitch 0..255.
// Full 32-bit wrap = 128 pattern bits => inc = 4000 * 2^((pitch - 64) / 48) * (2^25 / 44100).
const XOCHIP_PHASE_INC: [256]u32 = blk: {
    @setEvalBranchQuota(10000);
    var tbl: [256]u32 = undefined;
    var p: usize = 0;
    while (p < 256) : (p += 1) {
        const exp_arg: f64 = (@as(f64, @floatFromInt(p)) - 64.0) / 48.0;
        const bit_rate: f64 = 4000.0 * @exp2(exp_arg);
        const inc_f: f64 = bit_rate * (33554432.0 / 44100.0);
        tbl[p] = @intFromFloat(@round(inc_f));
    }
    break :blk tbl;
};

// Static linear-memory buffers (zero heap allocation)
var ram: [XOCHIP_MEM_SIZE]u8 = [_]u8{0} ** XOCHIP_MEM_SIZE;
var rom_buf: [XOCHIP_MAX_ROM]u8 = [_]u8{0} ** XOCHIP_MAX_ROM;
var plane0: [MAX_PIXELS]u8 = [_]u8{0} ** MAX_PIXELS;
var plane1: [MAX_PIXELS]u8 = [_]u8{0} ** MAX_PIXELS;
var vram_packed: [MAX_PIXELS]u8 = [_]u8{0} ** MAX_PIXELS;
var fb_rgba: [MAX_FB_BYTES]u8 = [_]u8{0} ** MAX_FB_BYTES;
var state_buf: [STATE_TOTAL_LEN]u8 = [_]u8{0} ** STATE_TOTAL_LEN;
var audio_pcm: [AUDIO_FRAMES_PER_FRAME * 2]i16 = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
var audio_len: u32 = 0;
var audio_phase: u32 = 0;

// VM CPU state
var reg_v: [16]u8 = [_]u8{0} ** 16;
var reg_i: u32 = 0;
var reg_pc: u32 = ROM_BASE;
var reg_sp: u32 = 0;
var stack: [MAX_STACK]u16 = [_]u16{0} ** MAX_STACK;
var reg_dt: u8 = 0;
var reg_st: u8 = 0;
var reg_planes: u8 = 1;
var reg_pitch: u8 = DEFAULT_PITCH;
var rpl_flags: [16]u8 = [_]u8{0} ** 16;
var audio_pattern: [16]u8 = [_]u8{0} ** 16;

var cur_profile: u32 = PROFILE_CHIP8;
var cur_tickrate: u32 = DEFAULT_TICKRATE;
var cur_rom_len: u32 = 0;
var has_rom: bool = false;
var is_hires: bool = false;
var is_halted: bool = false;
var last_error: u32 = ERR_NONE;
var key_mask: u32 = 0;
var rng_state: u64 = DEFAULT_SEED;
var rng_seed: u64 = DEFAULT_SEED;
var cycles: u64 = 0;
var frame_count: u32 = 0;
var lit_pixels: u32 = 0;

fn profileMemSize(profile: u32) usize {
    return if (profile == PROFILE_XOCHIP) XOCHIP_MEM_SIZE else BASE_MEM_SIZE;
}

fn profileMaxRom(profile: u32) usize {
    return profileMemSize(profile) - ROM_BASE;
}

fn dispW() usize {
    return if (is_hires) HIRES_W else LORES_W;
}

fn dispH() usize {
    return if (is_hires) HIRES_H else LORES_H;
}

fn dispLen() usize {
    return dispW() * dispH();
}

fn xorshift64(s: u64) u64 {
    var x: u64 = if (s == 0) ZERO_SEED_FALLBACK else s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    return x;
}

fn clearBuffers(profile: u32) void {
    const ms = profileMemSize(profile);
    var idx: usize = 0;
    while (idx < ms) : (idx += 1) {
        ram[idx] = 0;
    }
    // Load standard 5-byte hex fontset at 0x050
    idx = 0;
    while (idx < FONTSET.len) : (idx += 1) {
        ram[FONT_BASE + idx] = FONTSET[idx];
    }
    // Load 8x10 big fontset at 0x0A0 for superchip/xochip
    if (profile != PROFILE_CHIP8) {
        idx = 0;
        while (idx < BIGFONTSET.len) : (idx += 1) {
            ram[BIGFONT_BASE + idx] = BIGFONTSET[idx];
        }
    }
    idx = 0;
    while (idx < MAX_PIXELS) : (idx += 1) {
        plane0[idx] = 0;
        plane1[idx] = 0;
    }
}

fn renderFb() void {
    const total = dispLen();
    const is_xo = cur_profile == PROFILE_XOCHIP;
    var lit: u32 = 0;
    var i: usize = 0;
    while (i < total) : (i += 1) {
        const p0: u8 = plane0[i] & 1;
        const p1: u8 = if (is_xo) (plane1[i] & 1) else 0;
        const color_idx: u8 = p0 | (p1 << 1);
        if (color_idx != 0) lit += 1;
        vram_packed[i] = color_idx;
        const pal = PALETTE[color_idx];
        const off = i * 4;
        fb_rgba[off] = pal[0];
        fb_rgba[off + 1] = pal[1];
        fb_rgba[off + 2] = pal[2];
        fb_rgba[off + 3] = pal[3];
    }
    lit_pixels = lit;
}

fn resetInternal(profile: u32, seed: u64, keep_rom: bool) void {
    const eff_profile = if (profile <= PROFILE_XOCHIP) profile else PROFILE_CHIP8;
    const eff_seed: u64 = if (seed == 0) DEFAULT_SEED else seed;
    cur_profile = eff_profile;
    rng_seed = eff_seed;
    rng_state = eff_seed;
    clearBuffers(eff_profile);

    var i: usize = 0;
    while (i < 16) : (i += 1) {
        reg_v[i] = 0;
        stack[i] = 0;
        rpl_flags[i] = 0;
        audio_pattern[i] = 0;
    }
    reg_i = 0;
    reg_pc = ROM_BASE;
    reg_sp = 0;
    reg_dt = 0;
    reg_st = 0;
    reg_planes = 1;
    reg_pitch = DEFAULT_PITCH;
    is_hires = false;
    is_halted = false;
    last_error = ERR_NONE;
    key_mask = 0;
    cycles = 0;
    frame_count = 0;
    audio_len = 0;
    audio_phase = 0;

    if (keep_rom and has_rom and cur_rom_len > 0) {
        const max_r = profileMaxRom(eff_profile);
        const copy_len = if (cur_rom_len <= max_r) @as(usize, cur_rom_len) else max_r;
        i = 0;
        while (i < copy_len) : (i += 1) {
            ram[ROM_BASE + i] = rom_buf[i];
        }
    } else {
        has_rom = false;
        cur_rom_len = 0;
    }

    renderFb();
}

fn synthesizeAudioFrame(sound_active: bool) void {
    if (!sound_active) {
        var i: usize = 0;
        while (i < AUDIO_FRAMES_PER_FRAME * 2) : (i += 1) {
            audio_pcm[i] = 0;
        }
        audio_len = AUDIO_FRAMES_PER_FRAME;
        return;
    }
    if (cur_profile == PROFILE_XOCHIP) {
        var any_zero: bool = false;
        var any_one: bool = false;
        var b: usize = 0;
        while (b < 16) : (b += 1) {
            if (audio_pattern[b] != 0x00) any_one = true;
            if (audio_pattern[b] != 0xFF) any_zero = true;
        }
        const inc = XOCHIP_PHASE_INC[reg_pitch];
        var s: usize = 0;
        while (s < AUDIO_FRAMES_PER_FRAME) : (s += 1) {
            var sample: i16 = 0;
            if (any_one and any_zero) {
                const bit_idx: u32 = audio_phase >> 25;
                const byte_val: u8 = audio_pattern[bit_idx >> 3];
                const shift: u3 = @intCast(7 - (bit_idx & 7));
                const bit: u8 = (byte_val >> shift) & 1;
                sample = if (bit != 0) AUDIO_AMPLITUDE else -AUDIO_AMPLITUDE;
            }
            audio_pcm[s * 2] = sample;
            audio_pcm[s * 2 + 1] = sample;
            audio_phase +%= inc;
        }
    } else {
        var s: usize = 0;
        while (s < AUDIO_FRAMES_PER_FRAME) : (s += 1) {
            const sample: i16 = if ((audio_phase >> 31) != 0) AUDIO_AMPLITUDE else -AUDIO_AMPLITUDE;
            audio_pcm[s * 2] = sample;
            audio_pcm[s * 2 + 1] = sample;
            audio_phase +%= AUDIO_PHASE_INC_440;
        }
    }
    audio_len = AUDIO_FRAMES_PER_FRAME;
}

fn haltWith(err: u32) i32 {
    is_halted = true;
    last_error = err;
    return -@as(i32, @intCast(err));
}

fn skipNext() void {
    if (cur_profile == PROFILE_XOCHIP and reg_pc + 1 < XOCHIP_MEM_SIZE) {
        const hi = ram[reg_pc];
        const lo = ram[reg_pc + 1];
        if (hi == 0xF0 and lo == 0x00) {
            reg_pc += 4;
            return;
        }
    }
    reg_pc += 2;
}

fn clearPlane(plane: *[MAX_PIXELS]u8, len: usize) void {
    var i: usize = 0;
    while (i < len) : (i += 1) {
        plane[i] = 0;
    }
}

fn scrollPlaneDown(plane: *[MAX_PIXELS]u8, w: usize, h: usize, n: usize) void {
    if (n == 0) return;
    if (n >= h) {
        clearPlane(plane, w * h);
        return;
    }
    var y: usize = h;
    while (y > n) {
        y -= 1;
        const dst_row = y * w;
        const src_row = (y - n) * w;
        var x: usize = 0;
        while (x < w) : (x += 1) {
            plane[dst_row + x] = plane[src_row + x];
        }
    }
    var clear_y: usize = 0;
    while (clear_y < n) : (clear_y += 1) {
        const dst_row = clear_y * w;
        var x: usize = 0;
        while (x < w) : (x += 1) {
            plane[dst_row + x] = 0;
        }
    }
}

fn scrollPlaneUp(plane: *[MAX_PIXELS]u8, w: usize, h: usize, n: usize) void {
    if (n == 0) return;
    if (n >= h) {
        clearPlane(plane, w * h);
        return;
    }
    var y: usize = 0;
    while (y < h - n) : (y += 1) {
        const dst_row = y * w;
        const src_row = (y + n) * w;
        var x: usize = 0;
        while (x < w) : (x += 1) {
            plane[dst_row + x] = plane[src_row + x];
        }
    }
    while (y < h) : (y += 1) {
        const dst_row = y * w;
        var x: usize = 0;
        while (x < w) : (x += 1) {
            plane[dst_row + x] = 0;
        }
    }
}

fn scrollPlaneRight(plane: *[MAX_PIXELS]u8, w: usize, h: usize, n: usize) void {
    if (n == 0) return;
    if (n >= w) {
        clearPlane(plane, w * h);
        return;
    }
    var y: usize = 0;
    while (y < h) : (y += 1) {
        const row = y * w;
        var x: usize = w;
        while (x > n) {
            x -= 1;
            plane[row + x] = plane[row + x - n];
        }
        var cx: usize = 0;
        while (cx < n) : (cx += 1) {
            plane[row + cx] = 0;
        }
    }
}

fn scrollPlaneLeft(plane: *[MAX_PIXELS]u8, w: usize, h: usize, n: usize) void {
    if (n == 0) return;
    if (n >= w) {
        clearPlane(plane, w * h);
        return;
    }
    var y: usize = 0;
    while (y < h) : (y += 1) {
        const row = y * w;
        var x: usize = 0;
        while (x < w - n) : (x += 1) {
            plane[row + x] = plane[row + x + n];
        }
        while (x < w) : (x += 1) {
            plane[row + x] = 0;
        }
    }
}

fn drawPlane(
    plane: *[MAX_PIXELS]u8,
    ms: usize,
    base_addr: usize,
    vx: usize,
    vy: usize,
    w: usize,
    h: usize,
    sprite_w: usize,
    sprite_h: usize,
    clip: bool,
) u8 {
    const x0 = vx % w;
    const y0 = vy % h;
    const bytes_per_row = sprite_w / 8;
    var collision: u8 = 0;

    var row: usize = 0;
    while (row < sprite_h) : (row += 1) {
        const py_raw = y0 + row;
        if (clip and py_raw >= h) continue;
        const py = py_raw % h;

        var byte_col: usize = 0;
        while (byte_col < bytes_per_row) : (byte_col += 1) {
            const sprite = ram[(base_addr + row * bytes_per_row + byte_col) % ms];
            if (sprite == 0) continue;
            var bit: usize = 0;
            while (bit < 8) : (bit += 1) {
                const shift: u3 = @intCast(7 - bit);
                if (((sprite >> shift) & 1) != 0) {
                    const px_raw = x0 + byte_col * 8 + bit;
                    if (clip and px_raw >= w) continue;
                    const px = px_raw % w;
                    const idx = py * w + px;
                    const old = plane[idx] & 1;
                    if (old == 1) collision = 1;
                    plane[idx] = old ^ 1;
                }
            }
        }
    }
    return collision;
}

fn stepOne() i32 {
    if (is_halted) return -@as(i32, @intCast(last_error));
    const ms = profileMemSize(cur_profile);
    if (reg_pc + 1 >= ms) {
        return haltWith(ERR_PC_OOB);
    }

    const hi: u32 = ram[reg_pc];
    const lo: u32 = ram[reg_pc + 1];
    const op: u32 = (hi << 8) | lo;
    reg_pc += 2;
    cycles += 1;

    const top: u32 = (op >> 12) & 0xF;
    const nnn: u32 = op & 0xFFF;
    const nn: u8 = @intCast(op & 0xFF);
    const x: usize = @intCast((op >> 8) & 0xF);
    const y: usize = @intCast((op >> 4) & 0xF);
    const n: u32 = op & 0xF;
    const vx: u8 = reg_v[x];
    const vy: u8 = reg_v[y];
    const is_schip = cur_profile == PROFILE_SUPERCHIP;
    const is_xochip = cur_profile == PROFILE_XOCHIP;

    switch (top) {
        0x0 => {
            if (op == 0x00E0) {
                const len = dispLen();
                if (is_xochip) {
                    if ((reg_planes & 1) != 0) clearPlane(&plane0, len);
                    if ((reg_planes & 2) != 0) clearPlane(&plane1, len);
                } else {
                    clearPlane(&plane0, len);
                }
                renderFb();
                return 0;
            } else if (op == 0x00EE) {
                if (reg_sp == 0) return haltWith(ERR_STACK_UNDERFLOW);
                reg_sp -= 1;
                reg_pc = stack[reg_sp];
                return 0;
            } else if ((op >> 4) == 0x00C) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                const w = dispW();
                const h = dispH();
                if (is_xochip) {
                    if ((reg_planes & 1) != 0) scrollPlaneDown(&plane0, w, h, n);
                    if ((reg_planes & 2) != 0) scrollPlaneDown(&plane1, w, h, n);
                } else {
                    scrollPlaneDown(&plane0, w, h, n);
                }
                renderFb();
                return 0;
            } else if ((op >> 4) == 0x00D) {
                if (!is_xochip) return haltWith(ERR_INVALID_OPCODE);
                const w = dispW();
                const h = dispH();
                if ((reg_planes & 1) != 0) scrollPlaneUp(&plane0, w, h, n);
                if ((reg_planes & 2) != 0) scrollPlaneUp(&plane1, w, h, n);
                renderFb();
                return 0;
            } else if (op == 0x00FB) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                const w = dispW();
                const h = dispH();
                if (is_xochip) {
                    if ((reg_planes & 1) != 0) scrollPlaneRight(&plane0, w, h, 4);
                    if ((reg_planes & 2) != 0) scrollPlaneRight(&plane1, w, h, 4);
                } else {
                    scrollPlaneRight(&plane0, w, h, 4);
                }
                renderFb();
                return 0;
            } else if (op == 0x00FC) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                const w = dispW();
                const h = dispH();
                if (is_xochip) {
                    if ((reg_planes & 1) != 0) scrollPlaneLeft(&plane0, w, h, 4);
                    if ((reg_planes & 2) != 0) scrollPlaneLeft(&plane1, w, h, 4);
                } else {
                    scrollPlaneLeft(&plane0, w, h, 4);
                }
                renderFb();
                return 0;
            } else if (op == 0x00FD) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                return haltWith(ERR_EXIT);
            } else if (op == 0x00FE) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                is_hires = false;
                clearPlane(&plane0, MAX_PIXELS);
                clearPlane(&plane1, MAX_PIXELS);
                renderFb();
                return 0;
            } else if (op == 0x00FF) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                is_hires = true;
                clearPlane(&plane0, MAX_PIXELS);
                clearPlane(&plane1, MAX_PIXELS);
                renderFb();
                return 0;
            } else {
                return haltWith(ERR_INVALID_OPCODE);
            }
        },
        0x1 => {
            reg_pc = nnn;
            return 0;
        },
        0x2 => {
            if (reg_sp >= MAX_STACK) return haltWith(ERR_STACK_OVERFLOW);
            stack[reg_sp] = @intCast(reg_pc & 0xFFFF);
            reg_sp += 1;
            reg_pc = nnn;
            return 0;
        },
        0x3 => {
            if (vx == nn) skipNext();
            return 0;
        },
        0x4 => {
            if (vx != nn) skipNext();
            return 0;
        },
        0x5 => {
            if (n == 0) {
                if (vx == vy) skipNext();
                return 0;
            } else if (n == 2 and is_xochip) {
                const count: usize = if (x <= y) (y - x + 1) else (x - y + 1);
                if (@as(usize, reg_i) + count > XOCHIP_MEM_SIZE) return haltWith(ERR_MEM_OOB);
                var off: usize = 0;
                while (off < count) : (off += 1) {
                    const reg_idx = if (x <= y) (x + off) else (x - off);
                    ram[reg_i + off] = reg_v[reg_idx];
                }
                return 0;
            } else if (n == 3 and is_xochip) {
                const count: usize = if (x <= y) (y - x + 1) else (x - y + 1);
                if (@as(usize, reg_i) + count > XOCHIP_MEM_SIZE) return haltWith(ERR_MEM_OOB);
                var off: usize = 0;
                while (off < count) : (off += 1) {
                    const reg_idx = if (x <= y) (x + off) else (x - off);
                    reg_v[reg_idx] = ram[reg_i + off];
                }
                return 0;
            } else {
                return haltWith(ERR_INVALID_OPCODE);
            }
        },
        0x6 => {
            reg_v[x] = nn;
            return 0;
        },
        0x7 => {
            reg_v[x] = vx +% nn;
            return 0;
        },
        0x8 => {
            switch (n) {
                0x0 => reg_v[x] = vy,
                0x1 => reg_v[x] = vx | vy, // Does NOT clear VF (matches Game.roc)
                0x2 => reg_v[x] = vx & vy,
                0x3 => reg_v[x] = vx ^ vy,
                0x4 => {
                    const sum: u16 = @as(u16, vx) + @as(u16, vy);
                    reg_v[x] = @intCast(sum & 0xFF);
                    reg_v[15] = if (sum > 255) 1 else 0;
                },
                0x5 => {
                    const not_borrow: u8 = if (vx >= vy) 1 else 0;
                    reg_v[x] = vx -% vy;
                    reg_v[15] = not_borrow;
                },
                0x6 => {
                    // chip8/superchip shift Vx in place; xochip shifts Vy into Vx
                    const src = if (is_xochip) vy else vx;
                    const lsb: u8 = src & 1;
                    reg_v[x] = src >> 1;
                    reg_v[15] = lsb;
                },
                0x7 => {
                    const not_borrow: u8 = if (vy >= vx) 1 else 0;
                    reg_v[x] = vy -% vx;
                    reg_v[15] = not_borrow;
                },
                0xE => {
                    // chip8/superchip shift Vx in place; xochip shifts Vy into Vx
                    const src = if (is_xochip) vy else vx;
                    const msb: u8 = (src >> 7) & 1;
                    reg_v[x] = src << 1;
                    reg_v[15] = msb;
                },
                else => return haltWith(ERR_INVALID_OPCODE),
            }
            return 0;
        },
        0x9 => {
            if (n == 0) {
                if (vx != vy) skipNext();
                return 0;
            }
            return haltWith(ERR_INVALID_OPCODE);
        },
        0xA => {
            reg_i = nnn;
            return 0;
        },
        0xB => {
            const offset: u32 = if (is_schip) vx else reg_v[0];
            reg_pc = @intCast((@as(usize, nnn) + @as(usize, offset)) % ms);
            return 0;
        },
        0xC => {
            rng_state = xorshift64(rng_state);
            const rbyte: u8 = @intCast(rng_state & 0xFF);
            reg_v[x] = rbyte & nn;
            return 0;
        },
        0xD => {
            const w = dispW();
            const h = dispH();
            if (is_xochip) {
                const sprite_w: usize = if (n == 0) 16 else 8;
                const sprite_h: usize = if (n == 0) 16 else @intCast(n);
                const bytes_per_plane: usize = if (n == 0) 32 else @intCast(n);
                const draw0 = (reg_planes & 1) != 0;
                const draw1 = (reg_planes & 2) != 0;
                var coll: u8 = 0;
                if (draw0) {
                    coll |= drawPlane(&plane0, XOCHIP_MEM_SIZE, reg_i, vx, vy, w, h, sprite_w, sprite_h, false);
                }
                if (draw1) {
                    const p1_addr = if (draw0) (@as(usize, reg_i) + bytes_per_plane) % XOCHIP_MEM_SIZE else @as(usize, reg_i);
                    coll |= drawPlane(&plane1, XOCHIP_MEM_SIZE, p1_addr, vx, vy, w, h, sprite_w, sprite_h, false);
                }
                reg_v[15] = coll;
            } else if (is_schip) {
                const sprite_w: usize = if (n == 0) 16 else 8;
                const sprite_h: usize = if (n == 0) 16 else @intCast(n);
                reg_v[15] = drawPlane(&plane0, BASE_MEM_SIZE, reg_i, vx, vy, w, h, sprite_w, sprite_h, true);
            } else {
                // Base CHIP-8: wraps at 64x32, N == 0 is 0-row no-op
                reg_v[15] = drawPlane(&plane0, BASE_MEM_SIZE, reg_i, vx, vy, LORES_W, LORES_H, 8, @intCast(n), false);
            }
            renderFb();
            return 0;
        },
        0xE => {
            const key_bit: u5 = @intCast(vx & 0xF);
            const pressed = ((key_mask >> key_bit) & 1) != 0;
            if (nn == 0x9E) {
                if (pressed) skipNext();
                return 0;
            } else if (nn == 0xA1) {
                if (!pressed) skipNext();
                return 0;
            } else {
                return haltWith(ERR_INVALID_OPCODE);
            }
        },
        0xF => {
            if (op == 0xF000) {
                if (!is_xochip) return haltWith(ERR_INVALID_OPCODE);
                if (reg_pc + 1 >= XOCHIP_MEM_SIZE) return haltWith(ERR_PC_OOB);
                const ahi: u32 = ram[reg_pc];
                const alo: u32 = ram[reg_pc + 1];
                reg_i = (ahi << 8) | alo;
                reg_pc += 2;
                return 0;
            } else if (nn == 0x01) {
                if (!is_xochip) return haltWith(ERR_INVALID_OPCODE);
                reg_planes = @intCast(x & 3);
                return 0;
            } else if (op == 0xF002) {
                if (!is_xochip) return haltWith(ERR_INVALID_OPCODE);
                if (@as(usize, reg_i) + 16 > XOCHIP_MEM_SIZE) return haltWith(ERR_MEM_OOB);
                var k: usize = 0;
                while (k < 16) : (k += 1) {
                    audio_pattern[k] = ram[reg_i + k];
                }
                return 0;
            } else if (nn == 0x07) {
                reg_v[x] = reg_dt;
                return 0;
            } else if (nn == 0x0A) {
                var k: u5 = 0;
                while (k < 16) : (k += 1) {
                    if (((key_mask >> k) & 1) != 0) {
                        reg_v[x] = @intCast(k);
                        return 0;
                    }
                }
                reg_pc -= 2;
                return 0;
            } else if (nn == 0x15) {
                reg_dt = vx;
                return 0;
            } else if (nn == 0x18) {
                reg_st = vx;
                return 0;
            } else if (nn == 0x1E) {
                reg_i = @intCast((@as(usize, reg_i) + @as(usize, vx)) % ms);
                return 0;
            } else if (nn == 0x29) {
                reg_i = @intCast(FONT_BASE + @as(usize, vx & 0xF) * 5);
                return 0;
            } else if (nn == 0x30) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                reg_i = @intCast(BIGFONT_BASE + @as(usize, vx & 0xF) * 10);
                return 0;
            } else if (nn == 0x33) {
                ram[@as(usize, reg_i) % ms] = vx / 100;
                ram[(@as(usize, reg_i) + 1) % ms] = (vx / 10) % 10;
                ram[(@as(usize, reg_i) + 2) % ms] = vx % 10;
                return 0;
            } else if (nn == 0x3A) {
                if (!is_xochip) return haltWith(ERR_INVALID_OPCODE);
                reg_pitch = vx;
                return 0;
            } else if (nn == 0x55) {
                var idx: usize = 0;
                while (idx <= x) : (idx += 1) {
                    ram[(@as(usize, reg_i) + idx) % ms] = reg_v[idx];
                }
                if (is_xochip) {
                    reg_i = @intCast((@as(usize, reg_i) + x + 1) % ms);
                }
                return 0;
            } else if (nn == 0x65) {
                var idx: usize = 0;
                while (idx <= x) : (idx += 1) {
                    reg_v[idx] = ram[(@as(usize, reg_i) + idx) % ms];
                }
                if (is_xochip) {
                    reg_i = @intCast((@as(usize, reg_i) + x + 1) % ms);
                }
                return 0;
            } else if (nn == 0x75) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                const limit: usize = if (is_xochip) x else if (x > 7) 7 else x;
                var idx: usize = 0;
                while (idx <= limit) : (idx += 1) {
                    rpl_flags[idx] = reg_v[idx];
                }
                return 0;
            } else if (nn == 0x85) {
                if (!is_schip and !is_xochip) return haltWith(ERR_INVALID_OPCODE);
                const limit: usize = if (is_xochip) x else if (x > 7) 7 else x;
                var idx: usize = 0;
                while (idx <= limit) : (idx += 1) {
                    reg_v[idx] = rpl_flags[idx];
                }
                return 0;
            } else {
                return haltWith(ERR_INVALID_OPCODE);
            }
        },
        else => return haltWith(ERR_INVALID_OPCODE),
    }
}

fn writeU16Le(buf: []u8, off: usize, val: u16) void {
    buf[off] = @intCast(val & 0xFF);
    buf[off + 1] = @intCast((val >> 8) & 0xFF);
}

fn readU16Le(buf: []const u8, off: usize) u16 {
    return @as(u16, buf[off]) | (@as(u16, buf[off + 1]) << 8);
}

fn writeU32Le(buf: []u8, off: usize, val: u32) void {
    buf[off] = @intCast(val & 0xFF);
    buf[off + 1] = @intCast((val >> 8) & 0xFF);
    buf[off + 2] = @intCast((val >> 16) & 0xFF);
    buf[off + 3] = @intCast((val >> 24) & 0xFF);
}

fn readU32Le(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

fn writeU64Le(buf: []u8, off: usize, val: u64) void {
    writeU32Le(buf, off, @intCast(val & 0xFFFFFFFF));
    writeU32Le(buf, off + 4, @intCast((val >> 32) & 0xFFFFFFFF));
}

fn readU64Le(buf: []const u8, off: usize) u64 {
    return @as(u64, readU32Le(buf, off)) | (@as(u64, readU32Le(buf, off + 4)) << 32);
}

// ---------------- Exported Plaza ABI ----------------

export fn plaza_abi_version() u32 {
    return ABI_VERSION;
}

export fn chip8_reset(profile: u32, seed_lo: u32, seed_hi: u32) void {
    const seed: u64 = @as(u64, seed_lo) | (@as(u64, seed_hi) << 32);
    resetInternal(profile, seed, false);
}

export fn chip8_load_rom(len: u32, profile: u32, tickrate: u32) i32 {
    if (profile > PROFILE_XOCHIP) {
        last_error = ERR_UNSUPPORTED_PROFILE;
        return -@as(i32, @intCast(ERR_UNSUPPORTED_PROFILE));
    }
    if (len == 0) {
        last_error = ERR_EMPTY_ROM;
        return -@as(i32, @intCast(ERR_EMPTY_ROM));
    }
    const max_r = profileMaxRom(profile);
    if (len > max_r) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, @intCast(ERR_ROM_TOO_LARGE));
    }
    cur_rom_len = len;
    has_rom = true;
    cur_tickrate = if (tickrate == 0) DEFAULT_TICKRATE else if (tickrate > MAX_TICKRATE) MAX_TICKRATE else tickrate;
    resetInternal(profile, rng_seed, true);
    return 0;
}

export fn chip8_reset_same_rom() i32 {
    if (!has_rom or cur_rom_len == 0) {
        last_error = ERR_EMPTY_ROM;
        return -@as(i32, @intCast(ERR_EMPTY_ROM));
    }
    resetInternal(cur_profile, rng_seed, true);
    return 0;
}

export fn chip8_step_instruction() i32 {
    return stepOne();
}

export fn chip8_step_n(count: u32) i32 {
    var i: u32 = 0;
    while (i < count) : (i += 1) {
        const rc = stepOne();
        if (rc != 0) return rc;
    }
    return 0;
}

export fn chip8_tick_timers(count: u32) void {
    if (count == 0) return;
    if (count >= reg_dt) {
        reg_dt = 0;
    } else {
        reg_dt -= @intCast(count);
    }
    if (count >= reg_st) {
        reg_st = 0;
    } else {
        reg_st -= @intCast(count);
    }
}

export fn chip8_run_frame(max_steps: u32) i32 {
    const steps = if (max_steps == 0) cur_tickrate else max_steps;
    var rc: i32 = 0;
    var i: u32 = 0;
    while (i < steps) : (i += 1) {
        rc = stepOne();
        if (rc != 0) break;
    }
    const sound_active = reg_st > 0;
    synthesizeAudioFrame(sound_active);
    if (reg_dt > 0) reg_dt -= 1;
    if (reg_st > 0) reg_st -= 1;
    frame_count +%= 1;
    return rc;
}

export fn chip8_set_input(mask: u32) void {
    key_mask = mask & 0xFFFF;
}

export fn chip8_get_fb_ptr() u32 {
    return @intCast(@intFromPtr(&fb_rgba[0]));
}

export fn chip8_get_fb_len() u32 {
    return @intCast(dispLen() * 4);
}

export fn chip8_get_fb_w() u32 {
    return @intCast(dispW());
}

export fn chip8_get_fb_h() u32 {
    return @intCast(dispH());
}

export fn chip8_get_vram_ptr() u32 {
    return @intCast(@intFromPtr(&vram_packed[0]));
}

export fn chip8_get_vram_len() u32 {
    return @intCast(dispLen());
}

export fn chip8_get_rom_ptr() u32 {
    return @intCast(@intFromPtr(&rom_buf[0]));
}

export fn chip8_get_rom_cap() u32 {
    return @intCast(XOCHIP_MAX_ROM);
}

export fn chip8_get_ram_ptr() u32 {
    return @intCast(@intFromPtr(&ram[0]));
}

export fn chip8_get_ram_len() u32 {
    return @intCast(profileMemSize(cur_profile));
}

export fn chip8_get_state_ptr() u32 {
    return @intCast(@intFromPtr(&state_buf[0]));
}

export fn chip8_get_state_len() u32 {
    return @intCast(STATE_TOTAL_LEN);
}

export fn chip8_save_state() u32 {
    state_buf[0] = 'C';
    state_buf[1] = 'H';
    state_buf[2] = '8';
    state_buf[3] = 'S';
    writeU32Le(&state_buf, 4, 1);
    writeU32Le(&state_buf, 8, cur_profile);
    writeU32Le(&state_buf, 12, cur_tickrate);
    writeU32Le(&state_buf, 16, reg_pc);
    writeU32Le(&state_buf, 20, reg_i);
    writeU32Le(&state_buf, 24, reg_sp);
    const flags: u32 = (@as(u32, if (is_halted) 1 else 0)) |
        (@as(u32, if (is_hires) 2 else 0)) |
        (@as(u32, if (has_rom) 4 else 0));
    writeU32Le(&state_buf, 28, flags);
    writeU32Le(&state_buf, 32, last_error);
    writeU32Le(&state_buf, 36, frame_count);
    writeU32Le(&state_buf, 40, cur_rom_len);
    state_buf[44] = reg_dt;
    state_buf[45] = reg_st;
    state_buf[46] = reg_planes;
    state_buf[47] = reg_pitch;
    writeU64Le(&state_buf, 48, cycles);
    writeU64Le(&state_buf, 56, rng_state);
    writeU64Le(&state_buf, 64, rng_seed);
    writeU32Le(&state_buf, 72, key_mask);

    var i: usize = 0;
    while (i < 16) : (i += 1) {
        state_buf[76 + i] = reg_v[i];
        state_buf[92 + i] = rpl_flags[i];
        state_buf[108 + i] = audio_pattern[i];
        writeU16Le(&state_buf, 124 + i * 2, stack[i]);
    }
    writeU32Le(&state_buf, 156, audio_phase);

    var off: usize = STATE_HEADER_LEN;
    i = 0;
    while (i < XOCHIP_MEM_SIZE) : (i += 1) {
        state_buf[off + i] = ram[i];
    }
    off += XOCHIP_MEM_SIZE;
    i = 0;
    while (i < MAX_PIXELS) : (i += 1) {
        state_buf[off + i] = plane0[i];
    }
    off += MAX_PIXELS;
    i = 0;
    while (i < MAX_PIXELS) : (i += 1) {
        state_buf[off + i] = plane1[i];
    }
    off += MAX_PIXELS;
    i = 0;
    while (i < XOCHIP_MAX_ROM) : (i += 1) {
        state_buf[off + i] = rom_buf[i];
    }
    return @intCast(STATE_TOTAL_LEN);
}

export fn chip8_load_state(len: u32) i32 {
    if (len != STATE_TOTAL_LEN) return -@as(i32, @intCast(ERR_INVALID_STATE));
    if (state_buf[0] != 'C' or state_buf[1] != 'H' or state_buf[2] != '8' or state_buf[3] != 'S') {
        return -@as(i32, @intCast(ERR_INVALID_STATE));
    }
    const ver = readU32Le(&state_buf, 4);
    if (ver != 1) return -@as(i32, @intCast(ERR_INVALID_STATE));
    const prof = readU32Le(&state_buf, 8);
    if (prof > PROFILE_XOCHIP) return -@as(i32, @intCast(ERR_UNSUPPORTED_PROFILE));
    const tr = readU32Le(&state_buf, 12);
    const pc = readU32Le(&state_buf, 16);
    const ireg = readU32Le(&state_buf, 20);
    const sp = readU32Le(&state_buf, 24);
    const flags = readU32Le(&state_buf, 28);
    const err = readU32Le(&state_buf, 32);
    const fc = readU32Le(&state_buf, 36);
    const rlen = readU32Le(&state_buf, 40);
    const planes = state_buf[46];

    const ms = profileMemSize(prof);
    if (sp > MAX_STACK) return -@as(i32, @intCast(ERR_INVALID_STATE));
    if (pc > ms) return -@as(i32, @intCast(ERR_INVALID_STATE));
    if (ireg >= ms) return -@as(i32, @intCast(ERR_INVALID_STATE));
    if (rlen > profileMaxRom(prof)) return -@as(i32, @intCast(ERR_INVALID_STATE));
    if (planes > 3) return -@as(i32, @intCast(ERR_INVALID_STATE));
    if (prof == PROFILE_CHIP8 and (flags & 2) != 0) return -@as(i32, @intCast(ERR_INVALID_STATE));

    cur_profile = prof;
    cur_tickrate = if (tr == 0) DEFAULT_TICKRATE else if (tr > MAX_TICKRATE) MAX_TICKRATE else tr;
    reg_pc = pc;
    reg_i = ireg;
    reg_sp = sp;
    is_halted = (flags & 1) != 0;
    is_hires = (flags & 2) != 0;
    has_rom = (flags & 4) != 0;
    last_error = err;
    frame_count = fc;
    cur_rom_len = rlen;
    reg_dt = state_buf[44];
    reg_st = state_buf[45];
    reg_planes = planes;
    reg_pitch = state_buf[47];
    cycles = readU64Le(&state_buf, 48);
    rng_state = readU64Le(&state_buf, 56);
    rng_seed = readU64Le(&state_buf, 64);
    key_mask = readU32Le(&state_buf, 72) & 0xFFFF;

    var i: usize = 0;
    while (i < 16) : (i += 1) {
        reg_v[i] = state_buf[76 + i];
        rpl_flags[i] = state_buf[92 + i];
        audio_pattern[i] = state_buf[108 + i];
        stack[i] = readU16Le(&state_buf, 124 + i * 2);
    }
    audio_phase = readU32Le(&state_buf, 156);
    audio_len = 0;

    var off: usize = STATE_HEADER_LEN;
    i = 0;
    while (i < XOCHIP_MEM_SIZE) : (i += 1) {
        ram[i] = state_buf[off + i];
    }
    off += XOCHIP_MEM_SIZE;
    i = 0;
    while (i < MAX_PIXELS) : (i += 1) {
        plane0[i] = state_buf[off + i] & 1;
    }
    off += MAX_PIXELS;
    i = 0;
    while (i < MAX_PIXELS) : (i += 1) {
        plane1[i] = state_buf[off + i] & 1;
    }
    off += MAX_PIXELS;
    i = 0;
    while (i < XOCHIP_MAX_ROM) : (i += 1) {
        rom_buf[i] = state_buf[off + i];
    }

    renderFb();
    return 0;
}

// ---------------- Debugger & Diagnostics Getters ----------------

export fn chip8_get_pc() u32 {
    return reg_pc;
}

export fn chip8_get_sp() u32 {
    return reg_sp;
}

export fn chip8_get_i() u32 {
    return reg_i;
}

export fn chip8_get_v(idx: u32) u32 {
    if (idx >= 16) return 0;
    return reg_v[idx];
}

export fn chip8_get_dt() u32 {
    return reg_dt;
}

export fn chip8_get_st() u32 {
    return reg_st;
}

export fn chip8_get_planes() u32 {
    return reg_planes;
}

export fn chip8_get_pitch() u32 {
    return reg_pitch;
}

export fn chip8_get_hires() u32 {
    return if (is_hires) 1 else 0;
}

export fn chip8_get_profile() u32 {
    return cur_profile;
}

export fn chip8_get_tickrate() u32 {
    return cur_tickrate;
}

export fn chip8_get_cycles() u32 {
    return @intCast(cycles & 0xFFFFFFFF);
}

export fn chip8_get_cycles_hi() u32 {
    return @intCast((cycles >> 32) & 0xFFFFFFFF);
}

export fn chip8_get_frame_count() u32 {
    return frame_count;
}

export fn chip8_get_halted() u32 {
    return if (is_halted) 1 else 0;
}

export fn chip8_get_last_error() u32 {
    return last_error;
}

export fn chip8_read_byte(addr: u32) u32 {
    const ms = profileMemSize(cur_profile);
    if (addr >= ms) return 0;
    return ram[addr];
}

export fn chip8_get_audio_pattern_ptr() u32 {
    return @intCast(@intFromPtr(&audio_pattern[0]));
}

export fn chip8_get_rpl_ptr() u32 {
    return @intCast(@intFromPtr(&rpl_flags[0]));
}

export fn chip8_get_lit_pixels() u32 {
    return lit_pixels;
}

export fn chip8_get_audio_ptr() u32 {
    return @intCast(@intFromPtr(&audio_pcm[0]));
}

export fn chip8_get_audio_len() u32 {
    return audio_len;
}

export fn chip8_get_audio_sample_rate() u32 {
    return AUDIO_SAMPLE_RATE;
}
