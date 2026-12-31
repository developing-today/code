// Clean-room Sega Genesis / Mega Drive Motorola 68000 + VDP Core
// Target: Zig 0.16.0 -> wasm32-freestanding (import-free, zero heap allocation).
// License: MIT (Copyright developing.today LLC & contributors).
// Zero proprietary Sega TMSS/BIOS bytes; zero third-party code linked.

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 224;
pub const FB_LEN: usize = WIDTH * HEIGHT * 4; // 286,720 bytes RGBA8888
pub const RAM_LEN: usize = 65_536; // 64 KiB 68K Main RAM (0xFF0000..0xFFFFFF)
pub const VRAM_LEN: usize = 65_536; // 64 KiB VDP VRAM
pub const CRAM_LEN: usize = 128; // 64 x 9-bit colors (2 bytes each)
pub const VSRAM_LEN: usize = 80; // 40 x 16-bit vertical scroll entries
pub const ROM_CAP: usize = 1_048_576; // 1 MiB max ROM
pub const MIN_ROM_LEN: usize = 512;

pub const CYCLES_PER_LINE: u32 = 488;
pub const ACTIVE_LINES: u32 = 224;
pub const TOTAL_LINES: u32 = 262;
pub const CYCLES_PER_FRAME: u32 = CYCLES_PER_LINE * TOTAL_LINES; // 127,856
pub const DEFAULT_MAX_FUEL: u32 = 200_000;
pub const MAX_ALLOWED_FUEL: u32 = 2_000_000;

// Error codes
pub const ERR_NONE: u32 = 0;
pub const ERR_TRUNCATED_ROM: u32 = 1;
pub const ERR_ROM_TOO_LARGE: u32 = 2;
pub const ERR_UNALIGNED_ROM: u32 = 3;
pub const ERR_BAD_MAGIC: u32 = 4;
pub const ERR_INVALID_RESET_VECTOR: u32 = 5;
pub const ERR_INVALID_ROM_BOUNDS: u32 = 6;
pub const ERR_INVALID_INSTRUCTION: u32 = 7;
pub const ERR_BAD_STATE_HEADER: u32 = 8;
pub const ERR_FUEL_EXHAUSTED: u32 = 9;
pub const ERR_ADDRESS_ERROR: u32 = 10;

pub const AUDIO_SAMPLE_RATE: u32 = 44_100;
pub const AUDIO_FRAMES_PER_FRAME: usize = 735;
pub const Z80_RAM_LEN: usize = 8192;
const AUDIO_STATE_LEN: usize = 1024;

// Save state constants
const STATE_MAGIC: u32 = 0x47454E31; // "GEN1"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_LEN: usize = 256;
pub const STATE_LEN: usize = STATE_HEADER_LEN + RAM_LEN + VRAM_LEN + CRAM_LEN + VSRAM_LEN + Z80_RAM_LEN + AUDIO_STATE_LEN;

// Static linear memory buffers (zero allocator)
var rom_buf: [ROM_CAP]u8 align(4) = [_]u8{0} ** ROM_CAP;
var fb_rgba: [FB_LEN]u8 align(4) = [_]u8{0} ** FB_LEN;
var ram: [RAM_LEN]u8 align(4) = [_]u8{0} ** RAM_LEN;
var vram: [VRAM_LEN]u8 align(4) = [_]u8{0} ** VRAM_LEN;
var cram: [CRAM_LEN]u8 align(4) = [_]u8{0} ** CRAM_LEN;
var vsram: [VSRAM_LEN]u8 align(4) = [_]u8{0} ** VSRAM_LEN;
var z80_ram: [Z80_RAM_LEN]u8 align(4) = [_]u8{0} ** Z80_RAM_LEN;
var audio_pcm: [AUDIO_FRAMES_PER_FRAME * 2]i16 align(4) = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
var audio_frames_ready: u32 = 0;
var state_buf: [STATE_LEN]u8 align(4) = [_]u8{0} ** STATE_LEN;

// 68000 CPU State
var d_regs: [8]u32 = [_]u32{0} ** 8;
var a_regs: [8]u32 = [_]u32{0} ** 8;
var usp: u32 = 0;
var ssp: u32 = 0;
var pc: u32 = 0;
var sr: u16 = 0x2700;
var stopped: bool = false;

// Execution telemetry
var rom_loaded: bool = false;
var rom_len: u32 = 0;
var halted: bool = true;
var last_error: u32 = ERR_NONE;
var cycles: u64 = 0;
var frame_count: u32 = 0;
var frame_cycles: u32 = 0;
var scanline: u32 = 0;
var fuel_used: u32 = 0;
var budget_misses: u32 = 0;
var frame_dirty: bool = false;

// VDP State
var vdp_regs: [24]u8 = [_]u8{0} ** 24;
var vdp_addr: u16 = 0;
var vdp_code: u8 = 0;
var vdp_cmd_hi: u16 = 0;
var vdp_cmd_pending: bool = false;
var vdp_dma_fill_pending: bool = false;
var vblank_flag: bool = false;
var vint_pending: bool = false;

// I/O & Joypad 1 State
// Active-high host bitmask:
// bit 0: Up, bit 1: Down, bit 2: Left, bit 3: Right, bit 4: B, bit 5: C, bit 6: A, bit 7: Start
var input_mask: u32 = 0;
var io_data1: u8 = 0x40; // TH high by default
var io_ctrl1: u8 = 0x40;
var z80_busreq: u8 = 0;
var z80_reset_reg: u8 = 0;

// Clean-room Zilog Z80 Co-Processor State
const Z80_FLAG_C: u8 = 0x01;
const Z80_FLAG_N: u8 = 0x02;
const Z80_FLAG_PV: u8 = 0x04;
const Z80_FLAG_H: u8 = 0x10;
const Z80_FLAG_Z: u8 = 0x40;
const Z80_FLAG_S: u8 = 0x80;

var z80_a: u8 = 0;
var z80_f: u8 = 0;
var z80_b: u8 = 0;
var z80_c: u8 = 0;
var z80_d: u8 = 0;
var z80_e: u8 = 0;
var z80_h: u8 = 0;
var z80_l: u8 = 0;
var z80_a2: u8 = 0;
var z80_f2: u8 = 0;
var z80_b2: u8 = 0;
var z80_c2: u8 = 0;
var z80_d2: u8 = 0;
var z80_e2: u8 = 0;
var z80_h2: u8 = 0;
var z80_l2: u8 = 0;
var z80_ix: u16 = 0;
var z80_iy: u16 = 0;
var z80_sp: u16 = 0x2000;
var z80_pc: u16 = 0;
var z80_i: u8 = 0;
var z80_r: u8 = 0;
var z80_im: u8 = 0;
var z80_iff1: bool = false;
var z80_iff2: bool = false;
var z80_halted: bool = false;
var z80_ei_delay: bool = false;
var z80_irq_pending: bool = false;
var z80_bank: u16 = 0;
var z80_cyc_accum: i32 = 0;

// SN76489 PSG State
const PSG_VOL_TABLE: [16]i32 = .{
    4095, 3253, 2584, 2052, 1630, 1295, 1028, 817,
    649,  515,  409,  325,  258,  205,  163,  0,
};
const PSG_TICKS_PER_SAMPLE_FP: u32 = 332_467; // (3_579_545 << 16) / (16 * 44_100)

var psg_tone: [3]u16 = [_]u16{ 0, 0, 0 };
var psg_vol: [4]u8 = [_]u8{ 15, 15, 15, 15 };
var psg_counter: [4]u16 = [_]u16{ 1, 1, 1, 1 };
var psg_out: [4]u8 = [_]u8{ 1, 1, 1, 1 };
var psg_noise_ctrl: u8 = 0;
var psg_lfsr: u16 = 0x8000;
var psg_latch_ch: u8 = 0;
var psg_latch_vol: bool = false;
var psg_tick_accum: u32 = 0;

// YM2612 OPN2 FM + CH6 DAC State
const YM_SINE_TABLE: [256]i16 = blk: {
    @setEvalBranchQuota(10000);
    var tbl: [256]i16 = undefined;
    for (0..256) |i| {
        const angle = (@as(f64, @floatFromInt(i)) * 2.0 * 3.14159265358979323846) / 256.0;
        const s = @sin(angle) * 4095.0;
        tbl[i] = @intFromFloat(s);
    }
    break :blk tbl;
};

const YM_ATTEN_TABLE: [128]u16 = blk: {
    @setEvalBranchQuota(10000);
    var tbl: [128]u16 = undefined;
    for (0..128) |i| {
        // Each TL step is 0.75 dB: 2^(-i / 8) approx; 1024 = unity
        const db = -@as(f64, @floatFromInt(i)) * 0.75;
        const lin = @exp(db * 0.11512925464970229) * 1024.0;
        tbl[i] = if (i >= 120) 0 else @intFromFloat(lin);
    }
    break :blk tbl;
};

const YmOp = struct {
    mul: u8 = 1,
    dt: u8 = 0,
    tl: u8 = 127,
    ar: u8 = 0,
    d1r: u8 = 0,
    d2r: u8 = 0,
    d1l: u8 = 0,
    rr: u8 = 15,
    phase: u32 = 0, // 24-bit phase accumulator
    env: u16 = 1023, // 0 = max level, 1023 = silent (10-bit attenuation)
    env_state: u8 = 0, // 0=off, 1=attack, 2=decay, 3=sustain, 4=release
    env_cnt: u16 = 0,
    out1: i32 = 0,
    out2: i32 = 0,
};

const YmChan = struct {
    fnum: u16 = 0,
    block: u8 = 0,
    fnum_hi_latch: u8 = 0,
    algo: u8 = 0,
    fb: u8 = 0,
    pan: u8 = 0xC0, // bit 7 = L, bit 6 = R
    ops: [4]YmOp = [_]YmOp{.{}} ** 4,
};

var ym_addr: [2]u8 = [_]u8{ 0, 0 };
var ym_chans: [6]YmChan = [_]YmChan{.{}} ** 6;
var ym_dac_data: u8 = 0x80;
var ym_dac_enable: bool = false;

// Flag bits in SR
const FLAG_C: u16 = 0x0001;
const FLAG_V: u16 = 0x0002;
const FLAG_Z: u16 = 0x0004;
const FLAG_N: u16 = 0x0008;
const FLAG_X: u16 = 0x0010;
const FLAG_S: u16 = 0x2000;

// ---------- Helpers ----------

inline fn readBe16Slice(buf: []const u8, off: usize) u16 {
    return (@as(u16, buf[off]) << 8) | @as(u16, buf[off + 1]);
}

inline fn readBe32Slice(buf: []const u8, off: usize) u32 {
    return (@as(u32, buf[off]) << 24) |
        (@as(u32, buf[off + 1]) << 16) |
        (@as(u32, buf[off + 2]) << 8) |
        @as(u32, buf[off + 3]);
}

inline fn writeLe32(buf: []u8, off: usize, val: u32) void {
    buf[off] = @truncate(val & 0xFF);
    buf[off + 1] = @truncate((val >> 8) & 0xFF);
    buf[off + 2] = @truncate((val >> 16) & 0xFF);
    buf[off + 3] = @truncate((val >> 24) & 0xFF);
}

inline fn readLe32(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

fn matchBytes(buf: []const u8, off: usize, expected: []const u8) bool {
    if (off + expected.len > buf.len) return false;
    for (expected, 0..) |b, i| {
        if (buf[off + i] != b) return false;
    }
    return true;
}

// ---------- VDP Operations ----------

fn vdpReadStatus() u16 {
    vdp_cmd_pending = false;
    var st: u16 = 0x3402; // FIFO empty (bit 1) + standard unused bits
    if (vblank_flag or scanline >= ACTIVE_LINES) {
        st |= 0x0008; // VBlank active
    }
    if (vint_pending) {
        st |= 0x0080; // VInt happened
    }
    return st;
}

fn vdpDmaLength() u32 {
    const raw: u32 = @as(u32, vdp_regs[19]) | (@as(u32, vdp_regs[20]) << 8);
    return if (raw == 0) 65536 else raw;
}

fn vdpWriteTargetWord(val: u16) void {
    const mode = vdp_code & 0x0F;
    switch (mode) {
        1 => { // VRAM write
            const a: usize = @intCast(vdp_addr & 0xFFFE);
            if ((vdp_addr & 1) != 0) {
                vram[a] = @truncate(val & 0xFF);
                vram[a + 1] = @truncate((val >> 8) & 0xFF);
            } else {
                vram[a] = @truncate((val >> 8) & 0xFF);
                vram[a + 1] = @truncate(val & 0xFF);
            }
        },
        3 => { // CRAM write
            const a: usize = @intCast(vdp_addr & 0x007E);
            cram[a] = @truncate((val >> 8) & 0xFF);
            cram[a + 1] = @truncate(val & 0xFF);
        },
        5 => { // VSRAM write
            const a: usize = @intCast(vdp_addr & 0x007E);
            if (a + 1 < VSRAM_LEN) {
                vsram[a] = @truncate((val >> 8) & 0xFF);
                vsram[a + 1] = @truncate(val & 0xFF);
            }
        },
        else => {},
    }
}

fn vdpRunDma68k() void {
    var len = vdpDmaLength();
    const inc: u16 = @as(u16, vdp_regs[15]);
    const src_hi: u32 = (@as(u32, vdp_regs[23] & 0x7F)) << 17;
    var src_lo: u32 = ((@as(u32, vdp_regs[22]) << 9) | (@as(u32, vdp_regs[21]) << 1)) & 0x1FFFF;

    while (len > 0) : (len -= 1) {
        const w = readBus16(src_hi | src_lo);
        vdpWriteTargetWord(w);
        vdp_addr = vdp_addr +% inc;
        src_lo = (src_lo + 2) & 0x1FFFF;
    }

    vdp_regs[19] = 0;
    vdp_regs[20] = 0;
    vdp_regs[21] = @truncate((src_lo >> 1) & 0xFF);
    vdp_regs[22] = @truncate((src_lo >> 9) & 0xFF);
}

fn vdpRunDmaCopy() void {
    var len = vdpDmaLength();
    const inc: u16 = @as(u16, vdp_regs[15]);
    var src: u16 = (@as(u16, vdp_regs[22]) << 8) | @as(u16, vdp_regs[21]);

    while (len > 0) : (len -= 1) {
        vram[vdp_addr] = vram[src];
        src +%= 1;
        vdp_addr = vdp_addr +% inc;
    }

    vdp_regs[19] = 0;
    vdp_regs[20] = 0;
    vdp_regs[21] = @truncate(src & 0xFF);
    vdp_regs[22] = @truncate((src >> 8) & 0xFF);
}

fn vdpRunDmaFill(val: u16) void {
    var len = vdpDmaLength();
    const inc: u16 = @as(u16, vdp_regs[15]);
    const lo: u8 = @truncate(val & 0xFF);
    const hi: u8 = @truncate((val >> 8) & 0xFF);

    // Authentic Genesis VRAM Fill (big-endian VRAM byte mapping):
    // initial write places low byte at odd/low partner, then fills len bytes with high byte
    vram[vdp_addr ^ 1] = lo;
    while (len > 0) : (len -= 1) {
        vram[vdp_addr] = hi;
        vdp_addr = vdp_addr +% inc;
    }

    vdp_regs[19] = 0;
    vdp_regs[20] = 0;
}

fn vdpWriteControl16(val: u16) void {
    if (!vdp_cmd_pending and (val & 0xC000) == 0x8000) {
        const reg_idx: usize = @intCast((val >> 8) & 0x1F);
        if (reg_idx < 24) {
            vdp_regs[reg_idx] = @truncate(val & 0xFF);
        }
        vdp_code = 0;
        vdp_dma_fill_pending = false;
        return;
    }
    if (!vdp_cmd_pending) {
        vdp_cmd_hi = val;
        vdp_cmd_pending = true;
        vdp_addr = (vdp_addr & 0xC000) | (val & 0x3FFF);
        vdp_code = (vdp_code & 0x3C) | @as(u8, @truncate((val >> 14) & 0x03));
    } else {
        vdp_cmd_pending = false;
        vdp_addr = (vdp_addr & 0x3FFF) | ((val & 0x0003) << 14);
        vdp_code = (vdp_code & 0x03) | @as(u8, @truncate(((val >> 4) & 0x0F) << 2));
        if ((vdp_regs[1] & 0x10) != 0 and (vdp_code & 0x20) != 0) {
            const dma_mode: u2 = @truncate(vdp_regs[23] >> 6);
            switch (dma_mode) {
                0, 1 => vdpRunDma68k(),
                2 => vdp_dma_fill_pending = true,
                3 => vdpRunDmaCopy(),
            }
        }
    }
}

fn vdpWriteData16(val: u16) void {
    vdp_cmd_pending = false;
    if (vdp_dma_fill_pending) {
        vdp_dma_fill_pending = false;
        vdpRunDmaFill(val);
        return;
    }
    vdpWriteTargetWord(val);
    const inc: u16 = @as(u16, vdp_regs[15]);
    vdp_addr = vdp_addr +% inc;
}

fn vdpReadData16() u16 {
    vdp_cmd_pending = false;
    const mode = vdp_code & 0x0F;
    var res: u16 = 0;
    switch (mode) {
        0 => { // VRAM read
            const a: usize = @intCast(vdp_addr & 0xFFFE);
            res = (@as(u16, vram[a]) << 8) | @as(u16, vram[a + 1]);
        },
        8 => { // CRAM read
            const a: usize = @intCast(vdp_addr & 0x007E);
            res = (@as(u16, cram[a]) << 8) | @as(u16, cram[a + 1]);
        },
        4 => { // VSRAM read
            const a: usize = @intCast(vdp_addr & 0x007E);
            if (a + 1 < VSRAM_LEN) {
                res = (@as(u16, vsram[a]) << 8) | @as(u16, vsram[a + 1]);
            }
        },
        else => {},
    }
    const inc: u16 = @as(u16, vdp_regs[15]);
    vdp_addr = vdp_addr +% inc;
    return res;
}

inline fn expand3To8(v: u16) u8 {
    return @truncate(((v & 7) * 255) / 7);
}

inline fn getCramRgba(idx: usize) [4]u8 {
    const a = (idx & 0x3F) * 2;
    const word: u16 = (@as(u16, cram[a]) << 8) | @as(u16, cram[a + 1]);
    const r = expand3To8((word >> 1) & 7);
    const g = expand3To8((word >> 5) & 7);
    const b = expand3To8((word >> 9) & 7);
    return .{ r, g, b, 255 };
}

fn planeDimTiles(bits: u8) u32 {
    return switch (bits & 3) {
        0 => 32,
        1 => 64,
        3 => 128,
        else => 32,
    };
}

inline fn samplePatternPixel(tile_idx: usize, ty: u32, tx: u32) usize {
    const pat_addr = (tile_idx * 32 + @as(usize, ty) * 4 + @as(usize, tx >> 1)) & 0xFFFF;
    const byte_val = vram[pat_addr];
    return if ((tx & 1) == 0)
        @intCast((byte_val >> 4) & 0x0F)
    else
        @intCast(byte_val & 0x0F);
}

inline fn isInWindow(x: u32, y: u32) bool {
    const r17 = vdp_regs[17];
    const r18 = vdp_regs[18];
    const whp: u32 = @as(u32, r17 & 0x1F) * 16;
    const wvp: u32 = @as(u32, r18 & 0x1F) * 8;
    const in_h = if ((r17 & 0x80) != 0) (x >= whp) else (x < whp);
    const in_v = if ((r18 & 0x80) != 0) (y >= wvp) else (y < wvp);
    return in_h or in_v;
}

fn renderScanlinePlanes(
    y: u32,
    active_w: u32,
    is_h40: bool,
    line_cram: *[WIDTH]u8,
    line_prio: *[WIDTH]u8,
) void {
    const plane_a_base: usize = (@as(usize, vdp_regs[2] & 0x38)) << 10;
    const plane_b_base: usize = (@as(usize, vdp_regs[4] & 0x07)) << 13;
    const win_base: usize = (@as(usize, vdp_regs[3] & (if (is_h40) @as(u8, 0x3C) else @as(u8, 0x3E)))) << 10;
    const win_stride: usize = if (is_h40) 64 else 32;

    const map_w = planeDimTiles(vdp_regs[16] & 0x03);
    const map_h = planeDimTiles((vdp_regs[16] >> 4) & 0x03);
    const map_w_px = map_w * 8;
    const map_h_px = map_h * 8;

    const hscroll_base: usize = (@as(usize, vdp_regs[13] & 0x3F)) << 10;
    const hscroll_mode: u8 = vdp_regs[11] & 0x03;
    const vscroll_2cell = (vdp_regs[11] & 0x04) != 0;

    const hs_base_off: usize = switch (hscroll_mode) {
        0 => hscroll_base,
        2 => hscroll_base + (@as(usize, y >> 3) * 32),
        3 => hscroll_base + (@as(usize, y) * 4),
        else => hscroll_base,
    };
    const hscroll_a: u32 = @as(u32, readBe16Slice(&vram, hs_base_off & 0xFFFE) & 0x03FF);
    const hscroll_b: u32 = @as(u32, readBe16Slice(&vram, (hs_base_off + 2) & 0xFFFE) & 0x03FF);

    const full_vs_a: u32 = @as(u32, readBe16Slice(&vsram, 0) & 0x03FF);
    const full_vs_b: u32 = @as(u32, readBe16Slice(&vsram, 2) & 0x03FF);

    // Priority ranks: Backdrop=0, Low B=1, Low A/W=2, Low Spr=3, High B=4, High A/W=5, High Spr=6
    var x: u32 = 0;
    while (x < active_w) : (x += 1) {
        const col: usize = @intCast(x >> 4);

        // Plane B
        const vs_b: u32 = if (vscroll_2cell) blk: {
            const vo = col * 4 + 2;
            break :blk if (vo + 1 < VSRAM_LEN) @as(u32, readBe16Slice(&vsram, vo) & 0x03FF) else 0;
        } else full_vs_b;
        const wy_b = (y +% vs_b) % map_h_px;
        const wx_b = (x +% (map_w_px -% (hscroll_b % map_w_px))) % map_w_px;
        const nt_b = (plane_b_base + (((wy_b >> 3) * map_w + (wx_b >> 3)) * 2)) & 0xFFFE;
        const entry_b = readBe16Slice(&vram, nt_b);
        {
            const rank_b: u8 = if ((entry_b & 0x8000) != 0) 4 else 1;
            const pal_b: u8 = @truncate((entry_b >> 13) & 0x03);
            const vflip_b = (entry_b & 0x1000) != 0;
            const hflip_b = (entry_b & 0x0800) != 0;
            const tile_b: usize = @intCast(entry_b & 0x07FF);
            const ty_b = if (vflip_b) (7 - (wy_b & 7)) else (wy_b & 7);
            const tx_b = if (hflip_b) (7 - (wx_b & 7)) else (wx_b & 7);
            const col_b = samplePatternPixel(tile_b, ty_b, tx_b);
            if (col_b != 0 and rank_b > line_prio[x]) {
                line_cram[x] = pal_b * 16 + @as(u8, @truncate(col_b));
                line_prio[x] = rank_b;
            }
        }

        // Plane A or Window Plane (Window replaces Plane A wherever active)
        if (isInWindow(x, y)) {
            const nt_w = (win_base + ((@as(usize, y >> 3) * win_stride + @as(usize, x >> 3)) * 2)) & 0xFFFE;
            const entry_w = readBe16Slice(&vram, nt_w);
            const rank_w: u8 = if ((entry_w & 0x8000) != 0) 5 else 2;
            if (rank_w > line_prio[x]) {
                const pal_w: u8 = @truncate((entry_w >> 13) & 0x03);
                const vflip_w = (entry_w & 0x1000) != 0;
                const hflip_w = (entry_w & 0x0800) != 0;
                const tile_w: usize = @intCast(entry_w & 0x07FF);
                const ty_w = if (vflip_w) (7 - (y & 7)) else (y & 7);
                const tx_w = if (hflip_w) (7 - (x & 7)) else (x & 7);
                const col_w = samplePatternPixel(tile_w, ty_w, tx_w);
                if (col_w != 0) {
                    line_cram[x] = pal_w * 16 + @as(u8, @truncate(col_w));
                    line_prio[x] = rank_w;
                }
            }
        } else {
            const vs_a: u32 = if (vscroll_2cell) blk: {
                const vo = col * 4;
                break :blk if (vo + 1 < VSRAM_LEN) @as(u32, readBe16Slice(&vsram, vo) & 0x03FF) else 0;
            } else full_vs_a;
            const wy_a = (y +% vs_a) % map_h_px;
            const wx_a = (x +% (map_w_px -% (hscroll_a % map_w_px))) % map_w_px;
            const nt_a = (plane_a_base + (((wy_a >> 3) * map_w + (wx_a >> 3)) * 2)) & 0xFFFE;
            const entry_a = readBe16Slice(&vram, nt_a);
            const rank_a: u8 = if ((entry_a & 0x8000) != 0) 5 else 2;
            if (rank_a > line_prio[x]) {
                const pal_a: u8 = @truncate((entry_a >> 13) & 0x03);
                const vflip_a = (entry_a & 0x1000) != 0;
                const hflip_a = (entry_a & 0x0800) != 0;
                const tile_a: usize = @intCast(entry_a & 0x07FF);
                const ty_a = if (vflip_a) (7 - (wy_a & 7)) else (wy_a & 7);
                const tx_a = if (hflip_a) (7 - (wx_a & 7)) else (wx_a & 7);
                const col_a = samplePatternPixel(tile_a, ty_a, tx_a);
                if (col_a != 0) {
                    line_cram[x] = pal_a * 16 + @as(u8, @truncate(col_a));
                    line_prio[x] = rank_a;
                }
            }
        }
    }
}

fn renderScanlineSprites(
    y: u32,
    active_w: u32,
    is_h40: bool,
    line_cram: *[WIDTH]u8,
    line_prio: *[WIDTH]u8,
) void {
    const sat_base: usize = (@as(usize, vdp_regs[5] & (if (is_h40) @as(u8, 0x7E) else @as(u8, 0x7F)))) << 9;
    const max_sprites: usize = if (is_h40) 80 else 64;
    const max_per_line: usize = if (is_h40) 20 else 16;

    var spr_drawn: [WIDTH]bool = [_]bool{false} ** WIDTH;
    var spr_cram: [WIDTH]u8 = [_]u8{0} ** WIDTH;
    var spr_rank: [WIDTH]u8 = [_]u8{0} ** WIDTH;

    var visited: [80]bool = [_]bool{false} ** 80;
    var idx: usize = 0;
    var steps: usize = 0;
    var line_sprites: usize = 0;
    var seen_nonzero_x: bool = false;
    var pixels_used: u32 = 0;

    while (steps < max_sprites and idx < max_sprites and !visited[idx]) : (steps += 1) {
        visited[idx] = true;
        const off = (sat_base + idx * 8) & 0xFFF8;
        const w0 = readBe16Slice(&vram, off);
        const w1 = readBe16Slice(&vram, off + 2);
        const w2 = readBe16Slice(&vram, off + 4);
        const w3 = readBe16Slice(&vram, off + 6);

        const link: usize = @intCast(w1 & 0x7F);
        const w_tiles: u32 = @as(u32, (w1 >> 10) & 3) + 1;
        const h_tiles: u32 = @as(u32, (w1 >> 8) & 3) + 1;
        const w_px: u32 = w_tiles * 8;
        const h_px: u32 = h_tiles * 8;

        const y_pos: i32 = @as(i32, @intCast(w0 & 0x03FF)) - 128;
        const y_i: i32 = @intCast(y);
        if (y_i >= y_pos and y_i < y_pos + @as(i32, @intCast(h_px))) {
            if (line_sprites >= max_per_line) break;
            line_sprites += 1;

            const x_raw: u32 = w3 & 0x01FF;
            if (x_raw == 0) {
                if (seen_nonzero_x) break; // Hardware sprite masking!
            } else {
                seen_nonzero_x = true;
                const x_pos: i32 = @as(i32, @intCast(x_raw)) - 128;
                const high_prio = (w2 & 0x8000) != 0;
                const pal: u8 = @truncate((w2 >> 13) & 0x03);
                const vflip = (w2 & 0x1000) != 0;
                const hflip = (w2 & 0x0800) != 0;
                const base_tile: usize = @intCast(w2 & 0x07FF);
                const dy: u32 = @intCast(y_i - y_pos);
                const sy: u32 = if (vflip) (h_px - 1 - dy) else dy;
                const tile_row: usize = @intCast(sy >> 3);
                const py: u32 = sy & 7;
                const rank: u8 = if (high_prio) 6 else 3;

                var dx: u32 = 0;
                while (dx < w_px) : (dx += 1) {
                    if (pixels_used >= active_w) break;
                    pixels_used += 1;
                    const screen_x_i = x_pos + @as(i32, @intCast(dx));
                    if (screen_x_i < 0 or screen_x_i >= @as(i32, @intCast(active_w))) continue;
                    const screen_x: usize = @intCast(screen_x_i);
                    if (spr_drawn[screen_x]) continue;

                    const sx: u32 = if (hflip) (w_px - 1 - dx) else dx;
                    const tile_col: usize = @intCast(sx >> 3);
                    // Genesis sprites use column-major tile ordering
                    const tile_idx = (base_tile + tile_col * @as(usize, h_tiles) + tile_row) & 0x07FF;
                    const col_idx = samplePatternPixel(tile_idx, py, sx & 7);
                    if (col_idx != 0) {
                        spr_drawn[screen_x] = true;
                        spr_cram[screen_x] = pal * 16 + @as(u8, @truncate(col_idx));
                        spr_rank[screen_x] = rank;
                    }
                }
            }
        }

        if (link == 0) break;
        idx = link;
    }

    var x: usize = 0;
    while (x < active_w) : (x += 1) {
        if (spr_drawn[x] and spr_rank[x] > line_prio[x]) {
            line_cram[x] = spr_cram[x];
            line_prio[x] = spr_rank[x];
        }
    }
}

fn renderFrame() void {
    const bg_idx: u8 = vdp_regs[7] & 0x3F;
    const display_on = (vdp_regs[1] & 0x40) != 0;
    const is_h40 = (vdp_regs[12] & 0x01) != 0;
    const active_w: u32 = if (is_h40) WIDTH else 256;

    var line_cram: [WIDTH]u8 = undefined;
    var line_prio: [WIDTH]u8 = undefined;

    var y: u32 = 0;
    while (y < HEIGHT) : (y += 1) {
        @memset(&line_cram, bg_idx);
        @memset(&line_prio, 0);

        if (display_on) {
            renderScanlinePlanes(y, active_w, is_h40, &line_cram, &line_prio);
            renderScanlineSprites(y, active_w, is_h40, &line_cram, &line_prio);
        }

        const row_off = @as(usize, y) * WIDTH * 4;
        var x: usize = 0;
        while (x < WIDTH) : (x += 1) {
            const rgba = getCramRgba(line_cram[x]);
            const off = row_off + x * 4;
            fb_rgba[off] = rgba[0];
            fb_rgba[off + 1] = rgba[1];
            fb_rgba[off + 2] = rgba[2];
            fb_rgba[off + 3] = 255;
        }
    }
    frame_dirty = true;
}

// ---------- SN76489 PSG & YM2612 OPN2 Audio Synthesis ----------

fn audioReset() void {
    @memset(&z80_ram, 0);
    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;
    z80_busreq = 0;
    z80_reset_reg = 0;

    psg_tone = [_]u16{ 0, 0, 0 };
    psg_vol = [_]u8{ 15, 15, 15, 15 };
    psg_counter = [_]u16{ 1, 1, 1, 1 };
    psg_out = [_]u8{ 1, 1, 1, 1 };
    psg_noise_ctrl = 0;
    psg_lfsr = 0x8000;
    psg_latch_ch = 0;
    psg_latch_vol = false;
    psg_tick_accum = 0;

    ym_addr = [_]u8{ 0, 0 };
    for (&ym_chans) |*ch| {
        ch.* = .{};
    }
    ym_dac_data = 0x80;
    ym_dac_enable = false;
}

fn psgWrite(val: u8) void {
    if ((val & 0x80) != 0) {
        psg_latch_ch = (val >> 5) & 0x03;
        psg_latch_vol = ((val >> 4) & 1) != 0;
        const data = val & 0x0F;
        if (psg_latch_vol) {
            psg_vol[psg_latch_ch] = data;
        } else if (psg_latch_ch < 3) {
            psg_tone[psg_latch_ch] = (psg_tone[psg_latch_ch] & 0x3F0) | @as(u16, data);
        } else {
            psg_noise_ctrl = data & 0x07;
            psg_lfsr = 0x8000;
        }
    } else {
        if (psg_latch_vol) {
            psg_vol[psg_latch_ch] = val & 0x0F;
        } else if (psg_latch_ch < 3) {
            psg_tone[psg_latch_ch] = (psg_tone[psg_latch_ch] & 0x00F) | (@as(u16, val & 0x3F) << 4);
        } else {
            psg_noise_ctrl = val & 0x07;
            psg_lfsr = 0x8000;
        }
    }
}

fn psgStepTick() void {
    var c: usize = 0;
    while (c < 3) : (c += 1) {
        if (psg_counter[c] > 0) psg_counter[c] -= 1;
        if (psg_counter[c] == 0) {
            const period = psg_tone[c];
            psg_counter[c] = if (period == 0) 1024 else period;
            if (period > 1) {
                psg_out[c] ^= 1;
            } else {
                psg_out[c] = 1;
            }
        }
    }
    // Noise channel 3
    if (psg_counter[3] > 0) psg_counter[3] -= 1;
    if (psg_counter[3] == 0) {
        const shift_rate = psg_noise_ctrl & 0x03;
        psg_counter[3] = switch (shift_rate) {
            0 => 16,
            1 => 32,
            2 => 64,
            else => if (psg_tone[2] == 0) 1024 else psg_tone[2],
        };
        psg_out[3] ^= 1;
        if (psg_out[3] != 0) {
            const white = (psg_noise_ctrl & 0x04) != 0;
            const fb: u16 = if (white)
                ((psg_lfsr & 1) ^ ((psg_lfsr >> 3) & 1))
            else
                (psg_lfsr & 1);
            psg_lfsr = (psg_lfsr >> 1) | (fb << 15);
        }
    }
}

fn psgSample() i32 {
    psg_tick_accum +%= PSG_TICKS_PER_SAMPLE_FP;
    const ticks = psg_tick_accum >> 16;
    psg_tick_accum &= 0xFFFF;
    var t: u32 = 0;
    while (t < ticks) : (t += 1) {
        psgStepTick();
    }

    var sum: i32 = 0;
    var c: usize = 0;
    while (c < 3) : (c += 1) {
        const vol = PSG_VOL_TABLE[psg_vol[c] & 0x0F];
        if (vol != 0) {
            sum += if (psg_out[c] != 0) vol else -vol;
        }
    }
    const nvol = PSG_VOL_TABLE[psg_vol[3] & 0x0F];
    if (nvol != 0) {
        sum += if ((psg_lfsr & 1) != 0) nvol else -nvol;
    }
    return sum;
}

fn ymWriteReg(part: usize, reg: u8, val: u8) void {
    if (part == 0) {
        if (reg == 0x28) {
            const ch_raw = val & 0x07;
            const ch_idx: usize = switch (ch_raw) {
                0, 1, 2 => ch_raw,
                4, 5, 6 => ch_raw - 1,
                else => return,
            };
            const op_mask = (val >> 4) & 0x0F;
            var oi: usize = 0;
            while (oi < 4) : (oi += 1) {
                var op = &ym_chans[ch_idx].ops[oi];
                const key_on = (op_mask & (@as(u8, 1) << @as(u3, @intCast(oi)))) != 0;
                if (key_on) {
                    if (op.env_state == 0 or op.env_state == 4) {
                        op.phase = 0;
                        op.env = 1023;
                        op.env_state = 1; // Attack
                        op.env_cnt = 0;
                        op.out1 = 0;
                        op.out2 = 0;
                    }
                } else {
                    if (op.env_state != 0) {
                        op.env_state = 4; // Release
                        op.env_cnt = 0;
                    }
                }
            }
            return;
        }
        if (reg == 0x2A) {
            ym_dac_data = val;
            return;
        }
        if (reg == 0x2B) {
            ym_dac_enable = (val & 0x80) != 0;
            return;
        }
    }

    if (reg >= 0x30 and reg < 0xA0) {
        const ch_sub = reg & 0x03;
        if (ch_sub == 3) return;
        const ch_idx = part * 3 + ch_sub;
        // YM2612 operator slot order: 0->OP1(0), 1->OP3(2), 2->OP2(1), 3->OP4(3)
        const slot_raw = (reg >> 2) & 0x03;
        const op_idx: usize = switch (slot_raw) {
            0 => 0,
            1 => 2,
            2 => 1,
            else => 3,
        };
        var op = &ym_chans[ch_idx].ops[op_idx];
        switch (reg & 0xF0) {
            0x30 => {
                op.mul = val & 0x0F;
                op.dt = (val >> 4) & 0x07;
            },
            0x40 => op.tl = val & 0x7F,
            0x50 => op.ar = val & 0x1F,
            0x60 => op.d1r = val & 0x1F,
            0x70 => op.d2r = val & 0x1F,
            0x80 => {
                op.rr = val & 0x0F;
                op.d1l = (val >> 4) & 0x0F;
            },
            else => {},
        }
        return;
    }

    if (reg >= 0xA0 and reg <= 0xB6) {
        const ch_sub = reg & 0x03;
        if (ch_sub == 3) return;
        const ch_idx = part * 3 + ch_sub;
        var ch = &ym_chans[ch_idx];
        switch (reg & 0xFC) {
            0xA0 => {
                ch.fnum = (@as(u16, ch.fnum_hi_latch & 0x07) << 8) | @as(u16, val);
                ch.block = (ch.fnum_hi_latch >> 3) & 0x07;
            },
            0xA4 => {
                ch.fnum_hi_latch = val & 0x3F;
                ch.fnum = (@as(u16, val & 0x07) << 8) | (ch.fnum & 0xFF);
                ch.block = (val >> 3) & 0x07;
            },
            0xB0 => {
                ch.algo = val & 0x07;
                ch.fb = (val >> 3) & 0x07;
            },
            0xB4 => {
                ch.pan = val & 0xC0;
            },
            else => {},
        }
    }
}

fn ymStepOpEnv(op: *YmOp) void {
    switch (op.env_state) {
        1 => { // Attack: env 1023 -> 0
            if (op.ar == 0) return;
            if (op.ar >= 31) {
                op.env = 0;
                op.env_state = 2;
                return;
            }
            const step: u16 = @intCast(@max(1, (@as(u32, 1) << @as(u5, @intCast(op.ar >> 2)))));
            if (op.env <= step) {
                op.env = 0;
                op.env_state = 2;
            } else {
                op.env -= step;
            }
        },
        2 => { // Decay 1: env -> d1l * 32
            const target: u16 = if (op.d1l == 15) 992 else @as(u16, op.d1l) * 32;
            if (op.env >= target) {
                op.env = target;
                op.env_state = 3;
                return;
            }
            if (op.d1r == 0) return;
            op.env_cnt +%= 1;
            const period: u16 = @intCast(@max(1, @as(u32, 32) >> @as(u5, @intCast(@min(op.d1r >> 2, 5)))));
            if (op.env_cnt >= period) {
                op.env_cnt = 0;
                op.env = @min(target, op.env + 1);
                if (op.env >= target) op.env_state = 3;
            }
        },
        3 => { // Sustain / Decay 2
            if (op.d2r == 0) return;
            op.env_cnt +%= 1;
            const period: u16 = @intCast(@max(1, @as(u32, 64) >> @as(u5, @intCast(@min(op.d2r >> 2, 6)))));
            if (op.env_cnt >= period) {
                op.env_cnt = 0;
                op.env = @min(1023, op.env + 1);
            }
        },
        4 => { // Release: env -> 1023
            op.env_cnt +%= 1;
            const rate: u32 = @as(u32, op.rr) * 2 + 1;
            const step: u16 = @intCast(@max(1, rate >> 2));
            if (op.env + step >= 1023) {
                op.env = 1023;
                op.env_state = 0;
            } else {
                op.env += step;
            }
        },
        else => {},
    }
}

inline fn ymEvalOp(op: *YmOp, base_inc: u32, mod: i32) i32 {
    ymStepOpEnv(op);
    const inc = if (op.mul == 0) (base_inc >> 1) else (base_inc *% @as(u32, op.mul));
    op.phase = (op.phase +% inc) & 0x00FF_FFFF;
    if (op.env_state == 0 or op.env >= 1023 or op.tl >= 120) {
        op.out2 = op.out1;
        op.out1 = 0;
        return 0;
    }
    const phase_idx: usize = @intCast(((@as(i32, @intCast(op.phase >> 16)) +% (mod >> 5)) & 0xFF));
    const sine: i32 = YM_SINE_TABLE[phase_idx];
    const total_atten: usize = @min(127, @as(usize, op.tl) + @as(usize, op.env >> 3));
    const gain: i32 = YM_ATTEN_TABLE[total_atten];
    const out = (sine * gain) >> 10;
    op.out2 = op.out1;
    op.out1 = out;
    return out;
}

fn ymSample(out_l: *i32, out_r: *i32) void {
    var mix_l: i32 = 0;
    var mix_r: i32 = 0;

    var ci: usize = 0;
    while (ci < 6) : (ci += 1) {
        var ch = &ym_chans[ci];
        var ch_out: i32 = 0;
        if (ci == 5 and ym_dac_enable) {
            ch_out = (@as(i32, ym_dac_data) - 128) * 64;
        } else {
            const base_inc: u32 = @truncate(((@as(u64, ch.fnum) << @as(u6, @intCast(ch.block))) * 633_272) >> 16);
            const fb_mod: i32 = if (ch.fb == 0) 0 else ((ch.ops[0].out1 + ch.ops[0].out2) >> @as(u5, @intCast(9 - ch.fb)));
            const o1 = ymEvalOp(&ch.ops[0], base_inc, fb_mod);
            switch (ch.algo) {
                0 => {
                    const o2 = ymEvalOp(&ch.ops[1], base_inc, o1);
                    const o3 = ymEvalOp(&ch.ops[2], base_inc, o2);
                    ch_out = ymEvalOp(&ch.ops[3], base_inc, o3);
                },
                1 => {
                    const o2 = ymEvalOp(&ch.ops[1], base_inc, 0);
                    const o3 = ymEvalOp(&ch.ops[2], base_inc, o1 + o2);
                    ch_out = ymEvalOp(&ch.ops[3], base_inc, o3);
                },
                2 => {
                    const o2 = ymEvalOp(&ch.ops[1], base_inc, 0);
                    const o3 = ymEvalOp(&ch.ops[2], base_inc, o2);
                    ch_out = ymEvalOp(&ch.ops[3], base_inc, o1 + o3);
                },
                3 => {
                    const o2 = ymEvalOp(&ch.ops[1], base_inc, o1);
                    const o3 = ymEvalOp(&ch.ops[2], base_inc, 0);
                    ch_out = ymEvalOp(&ch.ops[3], base_inc, o2 + o3);
                },
                4 => {
                    const o2 = ymEvalOp(&ch.ops[1], base_inc, o1);
                    const o3 = ymEvalOp(&ch.ops[2], base_inc, 0);
                    const o4 = ymEvalOp(&ch.ops[3], base_inc, o3);
                    ch_out = (o2 + o4) >> 1;
                },
                5 => {
                    const o2 = ymEvalOp(&ch.ops[1], base_inc, o1);
                    const o3 = ymEvalOp(&ch.ops[2], base_inc, o1);
                    const o4 = ymEvalOp(&ch.ops[3], base_inc, o1);
                    ch_out = (o2 + o3 + o4) >> 1;
                },
                6 => {
                    const o2 = ymEvalOp(&ch.ops[1], base_inc, o1);
                    const o3 = ymEvalOp(&ch.ops[2], base_inc, 0);
                    const o4 = ymEvalOp(&ch.ops[3], base_inc, 0);
                    ch_out = (o2 + o3 + o4) >> 1;
                },
                else => {
                    const o2 = ymEvalOp(&ch.ops[1], base_inc, 0);
                    const o3 = ymEvalOp(&ch.ops[2], base_inc, 0);
                    const o4 = ymEvalOp(&ch.ops[3], base_inc, 0);
                    ch_out = (o1 + o2 + o3 + o4) >> 2;
                },
            }
        }
        if ((ch.pan & 0x80) != 0) mix_l += ch_out;
        if ((ch.pan & 0x40) != 0) mix_r += ch_out;
    }

    out_l.* = mix_l;
    out_r.* = mix_r;
}

fn synthesizeAudioFrame() void {
    audio_frames_ready = @intCast(AUDIO_FRAMES_PER_FRAME);
    var i: usize = 0;
    while (i < AUDIO_FRAMES_PER_FRAME) : (i += 1) {
        const psg = psgSample();
        var fm_l: i32 = 0;
        var fm_r: i32 = 0;
        ymSample(&fm_l, &fm_r);
        const l = psg + fm_l;
        const r = psg + fm_r;
        audio_pcm[i * 2] = @intCast(@max(-32768, @min(32767, l)));
        audio_pcm[i * 2 + 1] = @intCast(@max(-32768, @min(32767, r)));
    }
}

// ---------- Clean-Room Zilog Z80 Co-Processor ----------

fn z80ResetCpu() void {
    z80_a = 0;
    z80_f = 0;
    z80_b = 0;
    z80_c = 0;
    z80_d = 0;
    z80_e = 0;
    z80_h = 0;
    z80_l = 0;
    z80_a2 = 0;
    z80_f2 = 0;
    z80_b2 = 0;
    z80_c2 = 0;
    z80_d2 = 0;
    z80_e2 = 0;
    z80_h2 = 0;
    z80_l2 = 0;
    z80_ix = 0;
    z80_iy = 0;
    z80_sp = 0x2000;
    z80_pc = 0;
    z80_i = 0;
    z80_r = 0;
    z80_im = 0;
    z80_iff1 = false;
    z80_iff2 = false;
    z80_halted = false;
    z80_ei_delay = false;
    z80_irq_pending = false;
    z80_bank = 0;
    z80_cyc_accum = 0;
}

inline fn z80Parity(v: u8) bool {
    return (@popCount(v) & 1) == 0;
}

inline fn z80GetBC() u16 {
    return (@as(u16, z80_b) << 8) | @as(u16, z80_c);
}
inline fn z80SetBC(v: u16) void {
    z80_b = @truncate(v >> 8);
    z80_c = @truncate(v);
}
inline fn z80GetDE() u16 {
    return (@as(u16, z80_d) << 8) | @as(u16, z80_e);
}
inline fn z80SetDE(v: u16) void {
    z80_d = @truncate(v >> 8);
    z80_e = @truncate(v);
}
inline fn z80GetHL() u16 {
    return (@as(u16, z80_h) << 8) | @as(u16, z80_l);
}
inline fn z80SetHL(v: u16) void {
    z80_h = @truncate(v >> 8);
    z80_l = @truncate(v);
}

fn z80Read(addr: u16) u8 {
    if (addr < 0x4000) {
        return z80_ram[addr & 0x1FFF];
    }
    if (addr < 0x6000) {
        return 0x00; // YM2612 status: ready
    }
    if (addr >= 0x8000) {
        const m68k_addr: u32 = (@as(u32, z80_bank & 0x1FF) << 15) | @as(u32, addr & 0x7FFF);
        if (m68k_addr >= 0xA00000 and m68k_addr < 0xA10000) return 0xFF;
        return readBus8(m68k_addr);
    }
    return 0xFF;
}

fn z80Write(addr: u16, val: u8) void {
    if (addr < 0x4000) {
        z80_ram[addr & 0x1FFF] = val;
        return;
    }
    if (addr < 0x6000) {
        switch (addr & 3) {
            0 => ym_addr[0] = val,
            1 => ymWriteReg(0, ym_addr[0], val),
            2 => ym_addr[1] = val,
            else => ymWriteReg(1, ym_addr[1], val),
        }
        return;
    }
    if (addr < 0x6100) {
        // 9-bit serial shift bank register
        z80_bank = ((z80_bank >> 1) | (@as(u16, val & 1) << 8)) & 0x1FF;
        return;
    }
    if (addr >= 0x7F00 and addr < 0x8000) {
        if ((addr & 0x19) == 0x11) {
            psgWrite(val);
        }
        return;
    }
    if (addr >= 0x8000) {
        const m68k_addr: u32 = (@as(u32, z80_bank & 0x1FF) << 15) | @as(u32, addr & 0x7FFF);
        if (m68k_addr >= 0xA00000 and m68k_addr < 0xA10000) return;
        writeBus8(m68k_addr, val);
    }
}

inline fn z80Fetch8() u8 {
    const v = z80Read(z80_pc);
    z80_pc +%= 1;
    return v;
}

inline fn z80Fetch16() u16 {
    const lo = z80Fetch8();
    const hi = z80Fetch8();
    return (@as(u16, hi) << 8) | @as(u16, lo);
}

inline fn z80Read16(addr: u16) u16 {
    const lo = z80Read(addr);
    const hi = z80Read(addr +% 1);
    return (@as(u16, hi) << 8) | @as(u16, lo);
}

inline fn z80Write16(addr: u16, val: u16) void {
    z80Write(addr, @truncate(val));
    z80Write(addr +% 1, @truncate(val >> 8));
}

inline fn z80Push16(val: u16) void {
    z80_sp -%= 1;
    z80Write(z80_sp, @truncate(val >> 8));
    z80_sp -%= 1;
    z80Write(z80_sp, @truncate(val));
}

inline fn z80Pop16() u16 {
    const lo = z80Read(z80_sp);
    z80_sp +%= 1;
    const hi = z80Read(z80_sp);
    z80_sp +%= 1;
    return (@as(u16, hi) << 8) | @as(u16, lo);
}

inline fn z80GetReg8(r: u3) u8 {
    return switch (r) {
        0 => z80_b,
        1 => z80_c,
        2 => z80_d,
        3 => z80_e,
        4 => z80_h,
        5 => z80_l,
        6 => z80Read(z80GetHL()),
        7 => z80_a,
    };
}

inline fn z80SetReg8(r: u3, val: u8) void {
    switch (r) {
        0 => z80_b = val,
        1 => z80_c = val,
        2 => z80_d = val,
        3 => z80_e = val,
        4 => z80_h = val,
        5 => z80_l = val,
        6 => z80Write(z80GetHL(), val),
        7 => z80_a = val,
    }
}

inline fn z80GetRP(p: u2) u16 {
    return switch (p) {
        0 => z80GetBC(),
        1 => z80GetDE(),
        2 => z80GetHL(),
        3 => z80_sp,
    };
}

inline fn z80SetRP(p: u2, val: u16) void {
    switch (p) {
        0 => z80SetBC(val),
        1 => z80SetDE(val),
        2 => z80SetHL(val),
        3 => z80_sp = val,
    }
}

inline fn z80Cond(cc: u3) bool {
    return switch (cc) {
        0 => (z80_f & Z80_FLAG_Z) == 0, // NZ
        1 => (z80_f & Z80_FLAG_Z) != 0, // Z
        2 => (z80_f & Z80_FLAG_C) == 0, // NC
        3 => (z80_f & Z80_FLAG_C) != 0, // C
        4 => (z80_f & Z80_FLAG_PV) == 0, // PO
        5 => (z80_f & Z80_FLAG_PV) != 0, // PE
        6 => (z80_f & Z80_FLAG_S) == 0, // P
        7 => (z80_f & Z80_FLAG_S) != 0, // M
    };
}

inline fn z80Inc8(v: u8) u8 {
    const r = v +% 1;
    var f: u8 = z80_f & Z80_FLAG_C;
    if (r == 0) f |= Z80_FLAG_Z;
    if ((r & 0x80) != 0) f |= Z80_FLAG_S;
    if ((v & 0x0F) == 0x0F) f |= Z80_FLAG_H;
    if (v == 0x7F) f |= Z80_FLAG_PV;
    z80_f = f;
    return r;
}

inline fn z80Dec8(v: u8) u8 {
    const r = v -% 1;
    var f: u8 = (z80_f & Z80_FLAG_C) | Z80_FLAG_N;
    if (r == 0) f |= Z80_FLAG_Z;
    if ((r & 0x80) != 0) f |= Z80_FLAG_S;
    if ((v & 0x0F) == 0) f |= Z80_FLAG_H;
    if (v == 0x80) f |= Z80_FLAG_PV;
    z80_f = f;
    return r;
}

fn z80Alu8(op_idx: u3, val: u8) void {
    switch (op_idx) {
        0, 1 => { // ADD, ADC
            const cin: u16 = if (op_idx == 1 and (z80_f & Z80_FLAG_C) != 0) 1 else 0;
            const sum: u16 = @as(u16, z80_a) + @as(u16, val) + cin;
            const r: u8 = @truncate(sum);
            var f: u8 = 0;
            if (r == 0) f |= Z80_FLAG_Z;
            if ((r & 0x80) != 0) f |= Z80_FLAG_S;
            if (sum > 0xFF) f |= Z80_FLAG_C;
            if (((z80_a & 0x0F) + (val & 0x0F) + @as(u8, @truncate(cin))) > 0x0F) f |= Z80_FLAG_H;
            if (((~(z80_a ^ val) & (z80_a ^ r)) & 0x80) != 0) f |= Z80_FLAG_PV;
            z80_a = r;
            z80_f = f;
        },
        2, 3, 7 => { // SUB, SBC, CP
            const cin: u16 = if (op_idx == 3 and (z80_f & Z80_FLAG_C) != 0) 1 else 0;
            const a16: u16 = z80_a;
            const b16: u16 = val;
            const diff: u16 = a16 -% b16 -% cin;
            const r: u8 = @truncate(diff);
            var f: u8 = Z80_FLAG_N;
            if (r == 0) f |= Z80_FLAG_Z;
            if ((r & 0x80) != 0) f |= Z80_FLAG_S;
            if (a16 < b16 + cin) f |= Z80_FLAG_C;
            if ((z80_a & 0x0F) < (val & 0x0F) + @as(u8, @truncate(cin))) f |= Z80_FLAG_H;
            if ((((z80_a ^ val) & (z80_a ^ r)) & 0x80) != 0) f |= Z80_FLAG_PV;
            if (op_idx != 7) z80_a = r;
            z80_f = f;
        },
        4 => { // AND
            z80_a &= val;
            var f: u8 = Z80_FLAG_H;
            if (z80_a == 0) f |= Z80_FLAG_Z;
            if ((z80_a & 0x80) != 0) f |= Z80_FLAG_S;
            if (z80Parity(z80_a)) f |= Z80_FLAG_PV;
            z80_f = f;
        },
        5 => { // XOR
            z80_a ^= val;
            var f: u8 = 0;
            if (z80_a == 0) f |= Z80_FLAG_Z;
            if ((z80_a & 0x80) != 0) f |= Z80_FLAG_S;
            if (z80Parity(z80_a)) f |= Z80_FLAG_PV;
            z80_f = f;
        },
        6 => { // OR
            z80_a |= val;
            var f: u8 = 0;
            if (z80_a == 0) f |= Z80_FLAG_Z;
            if ((z80_a & 0x80) != 0) f |= Z80_FLAG_S;
            if (z80Parity(z80_a)) f |= Z80_FLAG_PV;
            z80_f = f;
        },
    }
}

fn z80Add16(lhs: u16, rhs: u16) u16 {
    const sum: u32 = @as(u32, lhs) + @as(u32, rhs);
    var f: u8 = z80_f & (Z80_FLAG_S | Z80_FLAG_Z | Z80_FLAG_PV);
    if (sum > 0xFFFF) f |= Z80_FLAG_C;
    if (((lhs & 0x0FFF) + (rhs & 0x0FFF)) > 0x0FFF) f |= Z80_FLAG_H;
    z80_f = f;
    return @truncate(sum);
}

fn z80CbShift(op_idx: u3, v: u8) u8 {
    var r: u8 = 0;
    var carry: bool = false;
    switch (op_idx) {
        0 => { // RLC
            carry = (v & 0x80) != 0;
            r = (v << 1) | @as(u8, @intFromBool(carry));
        },
        1 => { // RRC
            carry = (v & 0x01) != 0;
            r = (v >> 1) | (if (carry) @as(u8, 0x80) else 0);
        },
        2 => { // RL
            carry = (v & 0x80) != 0;
            r = (v << 1) | @as(u8, @intFromBool((z80_f & Z80_FLAG_C) != 0));
        },
        3 => { // RR
            carry = (v & 0x01) != 0;
            r = (v >> 1) | (if ((z80_f & Z80_FLAG_C) != 0) @as(u8, 0x80) else 0);
        },
        4 => { // SLA
            carry = (v & 0x80) != 0;
            r = v << 1;
        },
        5 => { // SRA
            carry = (v & 0x01) != 0;
            r = (v >> 1) | (v & 0x80);
        },
        6 => { // SLL (undoc)
            carry = (v & 0x80) != 0;
            r = (v << 1) | 1;
        },
        7 => { // SRL
            carry = (v & 0x01) != 0;
            r = v >> 1;
        },
    }
    var f: u8 = if (carry) Z80_FLAG_C else 0;
    if (r == 0) f |= Z80_FLAG_Z;
    if ((r & 0x80) != 0) f |= Z80_FLAG_S;
    if (z80Parity(r)) f |= Z80_FLAG_PV;
    z80_f = f;
    return r;
}

fn z80StepCb() u32 {
    const op = z80Fetch8();
    const grp: u2 = @truncate(op >> 6);
    const bit: u3 = @truncate((op >> 3) & 7);
    const reg: u3 = @truncate(op & 7);
    const v = z80GetReg8(reg);
    switch (grp) {
        0 => z80SetReg8(reg, z80CbShift(bit, v)),
        1 => { // BIT b, r
            const zero = (v & (@as(u8, 1) << bit)) == 0;
            var f: u8 = (z80_f & Z80_FLAG_C) | Z80_FLAG_H;
            if (zero) f |= (Z80_FLAG_Z | Z80_FLAG_PV);
            if (!zero and bit == 7) f |= Z80_FLAG_S;
            z80_f = f;
        },
        2 => z80SetReg8(reg, v & ~(@as(u8, 1) << bit)), // RES
        3 => z80SetReg8(reg, v | (@as(u8, 1) << bit)), // SET
    }
    return if (reg == 6) (if (grp == 1) @as(u32, 12) else 15) else 8;
}

fn z80StepEd() u32 {
    const op = z80Fetch8();
    switch (op) {
        // ADC HL, rr / SBC HL, rr
        0x4A, 0x5A, 0x6A, 0x7A => {
            const rhs = z80GetRP(@truncate((op >> 4) & 3));
            const lhs = z80GetHL();
            const cin: u32 = if ((z80_f & Z80_FLAG_C) != 0) 1 else 0;
            const sum: u32 = @as(u32, lhs) + @as(u32, rhs) + cin;
            const res: u16 = @truncate(sum);
            var f: u8 = 0;
            if (res == 0) f |= Z80_FLAG_Z;
            if ((res & 0x8000) != 0) f |= Z80_FLAG_S;
            if (sum > 0xFFFF) f |= Z80_FLAG_C;
            if (((lhs & 0x0FFF) + (rhs & 0x0FFF) + @as(u16, @truncate(cin))) > 0x0FFF) f |= Z80_FLAG_H;
            if (((~(lhs ^ rhs) & (lhs ^ res)) & 0x8000) != 0) f |= Z80_FLAG_PV;
            z80SetHL(res);
            z80_f = f;
            return 15;
        },
        0x42, 0x52, 0x62, 0x72 => {
            const rhs = z80GetRP(@truncate((op >> 4) & 3));
            const lhs = z80GetHL();
            const cin: u32 = if ((z80_f & Z80_FLAG_C) != 0) 1 else 0;
            const diff: u32 = @as(u32, lhs) -% @as(u32, rhs) -% cin;
            const res: u16 = @truncate(diff);
            var f: u8 = Z80_FLAG_N;
            if (res == 0) f |= Z80_FLAG_Z;
            if ((res & 0x8000) != 0) f |= Z80_FLAG_S;
            if (@as(u32, lhs) < @as(u32, rhs) + cin) f |= Z80_FLAG_C;
            if ((lhs & 0x0FFF) < (rhs & 0x0FFF) + @as(u16, @truncate(cin))) f |= Z80_FLAG_H;
            if ((((lhs ^ rhs) & (lhs ^ res)) & 0x8000) != 0) f |= Z80_FLAG_PV;
            z80SetHL(res);
            z80_f = f;
            return 15;
        },
        // LD (nn), rr / LD rr, (nn)
        0x43, 0x53, 0x63, 0x73 => {
            const addr = z80Fetch16();
            z80Write16(addr, z80GetRP(@truncate((op >> 4) & 3)));
            return 20;
        },
        0x4B, 0x5B, 0x6B, 0x7B => {
            const addr = z80Fetch16();
            z80SetRP(@truncate((op >> 4) & 3), z80Read16(addr));
            return 20;
        },
        // NEG
        0x44, 0x4C, 0x54, 0x5C, 0x64, 0x6C, 0x74, 0x7C => {
            const old = z80_a;
            z80_a = 0;
            z80Alu8(2, old);
            return 8;
        },
        // RETN / RETI
        0x45, 0x55, 0x5D, 0x65, 0x6D, 0x75, 0x7D => {
            z80_iff1 = z80_iff2;
            z80_pc = z80Pop16();
            return 14;
        },
        0x4D => {
            z80_iff1 = z80_iff2;
            z80_pc = z80Pop16();
            return 14;
        },
        // IM 0 / 1 / 2
        0x46, 0x4E, 0x66, 0x6E => { z80_im = 0; return 8; },
        0x56, 0x76 => { z80_im = 1; return 8; },
        0x5E, 0x7E => { z80_im = 2; return 8; },
        // LD I/R, A & LD A, I/R
        0x47 => { z80_i = z80_a; return 9; },
        0x4F => { z80_r = z80_a; return 9; },
        0x57, 0x5F => {
            z80_a = if (op == 0x57) z80_i else z80_r;
            var f: u8 = z80_f & Z80_FLAG_C;
            if (z80_a == 0) f |= Z80_FLAG_Z;
            if ((z80_a & 0x80) != 0) f |= Z80_FLAG_S;
            if (z80_iff2) f |= Z80_FLAG_PV;
            z80_f = f;
            return 9;
        },
        // RRD / RLD
        0x67 => {
            const hl = z80GetHL();
            const m = z80Read(hl);
            const a_lo = z80_a & 0x0F;
            z80_a = (z80_a & 0xF0) | (m & 0x0F);
            z80Write(hl, (a_lo << 4) | (m >> 4));
            var f: u8 = z80_f & Z80_FLAG_C;
            if (z80_a == 0) f |= Z80_FLAG_Z;
            if ((z80_a & 0x80) != 0) f |= Z80_FLAG_S;
            if (z80Parity(z80_a)) f |= Z80_FLAG_PV;
            z80_f = f;
            return 18;
        },
        0x6F => {
            const hl = z80GetHL();
            const m = z80Read(hl);
            const a_lo = z80_a & 0x0F;
            z80_a = (z80_a & 0xF0) | (m >> 4);
            z80Write(hl, (m << 4) | a_lo);
            var f: u8 = z80_f & Z80_FLAG_C;
            if (z80_a == 0) f |= Z80_FLAG_Z;
            if ((z80_a & 0x80) != 0) f |= Z80_FLAG_S;
            if (z80Parity(z80_a)) f |= Z80_FLAG_PV;
            z80_f = f;
            return 18;
        },
        // Block transfers: LDI, LDD, LDIR, LDDR
        0xA0, 0xA8, 0xB0, 0xB8 => {
            const hl = z80GetHL();
            const de = z80GetDE();
            z80Write(de, z80Read(hl));
            const dec = (op & 0x08) != 0;
            z80SetHL(if (dec) hl -% 1 else hl +% 1);
            z80SetDE(if (dec) de -% 1 else de +% 1);
            const bc = z80GetBC() -% 1;
            z80SetBC(bc);
            var f: u8 = z80_f & (Z80_FLAG_S | Z80_FLAG_Z | Z80_FLAG_C);
            if (bc != 0) f |= Z80_FLAG_PV;
            z80_f = f;
            if ((op & 0x10) != 0 and bc != 0) {
                z80_pc -%= 2;
                return 21;
            }
            return 16;
        },
        // Block compares: CPI, CPD, CPIR, CPDR
        0xA1, 0xA9, 0xB1, 0xB9 => {
            const hl = z80GetHL();
            const m = z80Read(hl);
            const r = z80_a -% m;
            const dec = (op & 0x08) != 0;
            z80SetHL(if (dec) hl -% 1 else hl +% 1);
            const bc = z80GetBC() -% 1;
            z80SetBC(bc);
            var f: u8 = (z80_f & Z80_FLAG_C) | Z80_FLAG_N;
            if (r == 0) f |= Z80_FLAG_Z;
            if ((r & 0x80) != 0) f |= Z80_FLAG_S;
            if ((z80_a & 0x0F) < (m & 0x0F)) f |= Z80_FLAG_H;
            if (bc != 0) f |= Z80_FLAG_PV;
            z80_f = f;
            if ((op & 0x10) != 0 and bc != 0 and r != 0) {
                z80_pc -%= 2;
                return 21;
            }
            return 16;
        },
        else => return 8,
    }
}

fn z80StepIndexed(idx: *u16) u32 {
    const op = z80Fetch8();
    const calcAddr = struct {
        fn call(base: u16) u16 {
            const d: i8 = @bitCast(z80Fetch8());
            const sum: i32 = @as(i32, base) + @as(i32, d);
            return @truncate(@as(u32, @bitCast(sum)));
        }
    }.call;

    switch (op) {
        0x09 => { idx.* = z80Add16(idx.*, z80GetBC()); return 15; },
        0x19 => { idx.* = z80Add16(idx.*, z80GetDE()); return 15; },
        0x29 => { idx.* = z80Add16(idx.*, idx.*); return 15; },
        0x39 => { idx.* = z80Add16(idx.*, z80_sp); return 15; },
        0x21 => { idx.* = z80Fetch16(); return 14; },
        0x22 => { z80Write16(z80Fetch16(), idx.*); return 20; },
        0x23 => { idx.* +%= 1; return 10; },
        0x24 => {
            const hi = z80Inc8(@truncate(idx.* >> 8));
            idx.* = (@as(u16, hi) << 8) | (idx.* & 0xFF);
            return 8;
        },
        0x25 => {
            const hi = z80Dec8(@truncate(idx.* >> 8));
            idx.* = (@as(u16, hi) << 8) | (idx.* & 0xFF);
            return 8;
        },
        0x26 => {
            const hi = z80Fetch8();
            idx.* = (@as(u16, hi) << 8) | (idx.* & 0xFF);
            return 11;
        },
        0x2A => { idx.* = z80Read16(z80Fetch16()); return 20; },
        0x2B => { idx.* -%= 1; return 10; },
        0x2C => {
            const lo = z80Inc8(@truncate(idx.*));
            idx.* = (idx.* & 0xFF00) | @as(u16, lo);
            return 8;
        },
        0x2D => {
            const lo = z80Dec8(@truncate(idx.*));
            idx.* = (idx.* & 0xFF00) | @as(u16, lo);
            return 8;
        },
        0x2E => {
            const lo = z80Fetch8();
            idx.* = (idx.* & 0xFF00) | @as(u16, lo);
            return 11;
        },
        0x34 => {
            const a = calcAddr(idx.*);
            z80Write(a, z80Inc8(z80Read(a)));
            return 23;
        },
        0x35 => {
            const a = calcAddr(idx.*);
            z80Write(a, z80Dec8(z80Read(a)));
            return 23;
        },
        0x36 => {
            const a = calcAddr(idx.*);
            const imm = z80Fetch8();
            z80Write(a, imm);
            return 19;
        },
        0x46, 0x4E, 0x56, 0x5E, 0x66, 0x6E, 0x7E => {
            const dst: u3 = @truncate((op >> 3) & 7);
            z80SetReg8(dst, z80Read(calcAddr(idx.*)));
            return 19;
        },
        0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x77 => {
            const src: u3 = @truncate(op & 7);
            z80Write(calcAddr(idx.*), z80GetReg8(src));
            return 19;
        },
        0x86, 0x8E, 0x96, 0x9E, 0xA6, 0xAE, 0xB6, 0xBE => {
            z80Alu8(@truncate((op >> 3) & 7), z80Read(calcAddr(idx.*)));
            return 19;
        },
        0xCB => {
            // DDCB/FDCB: displacement comes BEFORE opcode!
            const a = calcAddr(idx.*);
            const cb_op = z80Fetch8();
            const grp: u2 = @truncate(cb_op >> 6);
            const bit: u3 = @truncate((cb_op >> 3) & 7);
            const dst: u3 = @truncate(cb_op & 7);
            const v = z80Read(a);
            switch (grp) {
                0 => {
                    const r = z80CbShift(bit, v);
                    z80Write(a, r);
                    if (dst != 6) z80SetReg8(dst, r);
                    return 23;
                },
                1 => {
                    const zero = (v & (@as(u8, 1) << bit)) == 0;
                    var f: u8 = (z80_f & Z80_FLAG_C) | Z80_FLAG_H;
                    if (zero) f |= (Z80_FLAG_Z | Z80_FLAG_PV);
                    if (!zero and bit == 7) f |= Z80_FLAG_S;
                    z80_f = f;
                    return 20;
                },
                2 => {
                    const r = v & ~(@as(u8, 1) << bit);
                    z80Write(a, r);
                    if (dst != 6) z80SetReg8(dst, r);
                    return 23;
                },
                3 => {
                    const r = v | (@as(u8, 1) << bit);
                    z80Write(a, r);
                    if (dst != 6) z80SetReg8(dst, r);
                    return 23;
                },
            }
        },
        0xE1 => { idx.* = z80Pop16(); return 14; },
        0xE3 => {
            const top = z80Read16(z80_sp);
            z80Write16(z80_sp, idx.*);
            idx.* = top;
            return 23;
        },
        0xE5 => { z80Push16(idx.*); return 15; },
        0xE9 => { z80_pc = idx.*; return 8; },
        0xF9 => { z80_sp = idx.*; return 10; },
        else => return 8,
    }
}

fn z80StepOne() u32 {
    if (z80_ei_delay) {
        z80_ei_delay = false;
    } else if (z80_irq_pending and z80_iff1) {
        z80_halted = false;
        z80_iff1 = false;
        z80_iff2 = false;
        z80_irq_pending = false;
        z80Push16(z80_pc);
        if (z80_im == 2) {
            const vec_addr = (@as(u16, z80_i) << 8) | 0xFF;
            z80_pc = z80Read16(vec_addr);
        } else {
            z80_pc = 0x0038;
        }
        return 13;
    }

    if (z80_halted) {
        return 4;
    }

    z80_r = (z80_r & 0x80) | ((z80_r +% 1) & 0x7F);
    const op = z80Fetch8();

    // 0x40..0x7F: LD r, r' and HALT
    if (op >= 0x40 and op <= 0x7F) {
        if (op == 0x76) {
            z80_halted = true;
            return 4;
        }
        const dst: u3 = @truncate((op >> 3) & 7);
        const src: u3 = @truncate(op & 7);
        z80SetReg8(dst, z80GetReg8(src));
        return if (dst == 6 or src == 6) 7 else 4;
    }

    // 0x80..0xBF: ALU A, r
    if (op >= 0x80 and op <= 0xBF) {
        const alu: u3 = @truncate((op >> 3) & 7);
        const src: u3 = @truncate(op & 7);
        z80Alu8(alu, z80GetReg8(src));
        return if (src == 6) 7 else 4;
    }

    switch (op) {
        0x00 => return 4, // NOP
        0x01, 0x11, 0x21, 0x31 => { // LD rr, nn
            z80SetRP(@truncate((op >> 4) & 3), z80Fetch16());
            return 10;
        },
        0x02 => { z80Write(z80GetBC(), z80_a); return 7; },
        0x12 => { z80Write(z80GetDE(), z80_a); return 7; },
        0x22 => { z80Write16(z80Fetch16(), z80GetHL()); return 16; },
        0x32 => { z80Write(z80Fetch16(), z80_a); return 13; },
        0x0A => { z80_a = z80Read(z80GetBC()); return 7; },
        0x1A => { z80_a = z80Read(z80GetDE()); return 7; },
        0x2A => { z80SetHL(z80Read16(z80Fetch16())); return 16; },
        0x3A => { z80_a = z80Read(z80Fetch16()); return 13; },
        0x03, 0x13, 0x23, 0x33 => { // INC rr
            const p: u2 = @truncate((op >> 4) & 3);
            z80SetRP(p, z80GetRP(p) +% 1);
            return 6;
        },
        0x0B, 0x1B, 0x2B, 0x3B => { // DEC rr
            const p: u2 = @truncate((op >> 4) & 3);
            z80SetRP(p, z80GetRP(p) -% 1);
            return 6;
        },
        0x09, 0x19, 0x29, 0x39 => { // ADD HL, rr
            const p: u2 = @truncate((op >> 4) & 3);
            z80SetHL(z80Add16(z80GetHL(), z80GetRP(p)));
            return 11;
        },
        0x04, 0x0C, 0x14, 0x1C, 0x24, 0x2C, 0x34, 0x3C => { // INC r
            const r: u3 = @truncate((op >> 3) & 7);
            z80SetReg8(r, z80Inc8(z80GetReg8(r)));
            return if (r == 6) 11 else 4;
        },
        0x05, 0x0D, 0x15, 0x1D, 0x25, 0x2D, 0x35, 0x3D => { // DEC r
            const r: u3 = @truncate((op >> 3) & 7);
            z80SetReg8(r, z80Dec8(z80GetReg8(r)));
            return if (r == 6) 11 else 4;
        },
        0x06, 0x0E, 0x16, 0x1E, 0x26, 0x2E, 0x36, 0x3E => { // LD r, n
            const r: u3 = @truncate((op >> 3) & 7);
            z80SetReg8(r, z80Fetch8());
            return if (r == 6) 10 else 7;
        },
        0x07 => { // RLCA
            const c = (z80_a & 0x80) != 0;
            z80_a = (z80_a << 1) | @as(u8, @intFromBool(c));
            z80_f = (z80_f & (Z80_FLAG_S | Z80_FLAG_Z | Z80_FLAG_PV)) | @as(u8, @intFromBool(c));
            return 4;
        },
        0x0F => { // RRCA
            const c = (z80_a & 0x01) != 0;
            z80_a = (z80_a >> 1) | (if (c) @as(u8, 0x80) else 0);
            z80_f = (z80_f & (Z80_FLAG_S | Z80_FLAG_Z | Z80_FLAG_PV)) | @as(u8, @intFromBool(c));
            return 4;
        },
        0x17 => { // RLA
            const c = (z80_a & 0x80) != 0;
            z80_a = (z80_a << 1) | (z80_f & Z80_FLAG_C);
            z80_f = (z80_f & (Z80_FLAG_S | Z80_FLAG_Z | Z80_FLAG_PV)) | @as(u8, @intFromBool(c));
            return 4;
        },
        0x1F => { // RRA
            const c = (z80_a & 0x01) != 0;
            z80_a = (z80_a >> 1) | (if ((z80_f & Z80_FLAG_C) != 0) @as(u8, 0x80) else 0);
            z80_f = (z80_f & (Z80_FLAG_S | Z80_FLAG_Z | Z80_FLAG_PV)) | @as(u8, @intFromBool(c));
            return 4;
        },
        0x08 => { // EX AF, AF'
            const ta = z80_a;
            const tf = z80_f;
            z80_a = z80_a2;
            z80_f = z80_f2;
            z80_a2 = ta;
            z80_f2 = tf;
            return 4;
        },
        0x10 => { // DJNZ e
            const rel: i8 = @bitCast(z80Fetch8());
            z80_b -%= 1;
            if (z80_b != 0) {
                const next: i32 = @as(i32, z80_pc) + @as(i32, rel);
                z80_pc = @truncate(@as(u32, @bitCast(next)));
                return 13;
            }
            return 8;
        },
        0x18 => { // JR e
            const rel: i8 = @bitCast(z80Fetch8());
            const next: i32 = @as(i32, z80_pc) + @as(i32, rel);
            z80_pc = @truncate(@as(u32, @bitCast(next)));
            return 12;
        },
        0x20, 0x28, 0x30, 0x38 => { // JR cc, e
            const rel: i8 = @bitCast(z80Fetch8());
            if (z80Cond(@truncate((op >> 3) & 3))) {
                const next: i32 = @as(i32, z80_pc) + @as(i32, rel);
                z80_pc = @truncate(@as(u32, @bitCast(next)));
                return 12;
            }
            return 7;
        },
        0x27 => { // DAA
            var corr: u8 = 0;
            var new_c = (z80_f & Z80_FLAG_C) != 0;
            if ((z80_f & Z80_FLAG_H) != 0 or (z80_a & 0x0F) > 9) corr |= 0x06;
            if (new_c or z80_a > 0x99) {
                corr |= 0x60;
                new_c = true;
            }
            if ((z80_f & Z80_FLAG_N) != 0) {
                z80_a -%= corr;
            } else {
                z80_a +%= corr;
            }
            var f: u8 = (z80_f & Z80_FLAG_N) | @as(u8, @intFromBool(new_c));
            if (z80_a == 0) f |= Z80_FLAG_Z;
            if ((z80_a & 0x80) != 0) f |= Z80_FLAG_S;
            if (z80Parity(z80_a)) f |= Z80_FLAG_PV;
            z80_f = f;
            return 4;
        },
        0x2F => { // CPL
            z80_a = ~z80_a;
            z80_f |= (Z80_FLAG_H | Z80_FLAG_N);
            return 4;
        },
        0x37 => { // SCF
            z80_f = (z80_f & (Z80_FLAG_S | Z80_FLAG_Z | Z80_FLAG_PV)) | Z80_FLAG_C;
            return 4;
        },
        0x3F => { // CCF
            const old_c = (z80_f & Z80_FLAG_C) != 0;
            z80_f = (z80_f & (Z80_FLAG_S | Z80_FLAG_Z | Z80_FLAG_PV)) |
                (if (old_c) Z80_FLAG_H else Z80_FLAG_C);
            return 4;
        },
        // Conditional RET
        0xC0, 0xC8, 0xD0, 0xD8, 0xE0, 0xE8, 0xF0, 0xF8 => {
            if (z80Cond(@truncate((op >> 3) & 7))) {
                z80_pc = z80Pop16();
                return 11;
            }
            return 5;
        },
        // POP qq
        0xC1 => { z80SetBC(z80Pop16()); return 10; },
        0xD1 => { z80SetDE(z80Pop16()); return 10; },
        0xE1 => { z80SetHL(z80Pop16()); return 10; },
        0xF1 => {
            const af = z80Pop16();
            z80_a = @truncate(af >> 8);
            z80_f = @truncate(af);
            return 10;
        },
        // PUSH qq
        0xC5 => { z80Push16(z80GetBC()); return 11; },
        0xD5 => { z80Push16(z80GetDE()); return 11; },
        0xE5 => { z80Push16(z80GetHL()); return 11; },
        0xF5 => { z80Push16((@as(u16, z80_a) << 8) | @as(u16, z80_f)); return 11; },
        // Conditional JP
        0xC2, 0xCA, 0xD2, 0xDA, 0xE2, 0xEA, 0xF2, 0xFA => {
            const target = z80Fetch16();
            if (z80Cond(@truncate((op >> 3) & 7))) {
                z80_pc = target;
            }
            return 10;
        },
        0xC3 => { z80_pc = z80Fetch16(); return 10; }, // JP nn
        // Conditional CALL
        0xC4, 0xCC, 0xD4, 0xDC, 0xE4, 0xEC, 0xF4, 0xFC => {
            const target = z80Fetch16();
            if (z80Cond(@truncate((op >> 3) & 7))) {
                z80Push16(z80_pc);
                z80_pc = target;
                return 17;
            }
            return 10;
        },
        0xCD => { // CALL nn
            const target = z80Fetch16();
            z80Push16(z80_pc);
            z80_pc = target;
            return 17;
        },
        // ALU A, n
        0xC6, 0xCE, 0xD6, 0xDE, 0xE6, 0xEE, 0xF6, 0xFE => {
            z80Alu8(@truncate((op >> 3) & 7), z80Fetch8());
            return 7;
        },
        // RST p
        0xC7, 0xCF, 0xD7, 0xDF, 0xE7, 0xEF, 0xF7, 0xFF => {
            z80Push16(z80_pc);
            z80_pc = @as(u16, op & 0x38);
            return 11;
        },
        0xC9 => { z80_pc = z80Pop16(); return 10; }, // RET
        0xCB => return z80StepCb(),
        0xD3 => { _ = z80Fetch8(); return 11; }, // OUT (n), A (unused on Genesis)
        0xDB => { _ = z80Fetch8(); z80_a = 0xFF; return 11; }, // IN A, (n)
        0xD9 => { // EXX
            var t = z80_b; z80_b = z80_b2; z80_b2 = t;
            t = z80_c; z80_c = z80_c2; z80_c2 = t;
            t = z80_d; z80_d = z80_d2; z80_d2 = t;
            t = z80_e; z80_e = z80_e2; z80_e2 = t;
            t = z80_h; z80_h = z80_h2; z80_h2 = t;
            t = z80_l; z80_l = z80_l2; z80_l2 = t;
            return 4;
        },
        0xDD => return z80StepIndexed(&z80_ix),
        0xE3 => { // EX (SP), HL
            const top = z80Read16(z80_sp);
            z80Write16(z80_sp, z80GetHL());
            z80SetHL(top);
            return 19;
        },
        0xE9 => { z80_pc = z80GetHL(); return 4; }, // JP (HL)
        0xEB => { // EX DE, HL
            const de = z80GetDE();
            z80SetDE(z80GetHL());
            z80SetHL(de);
            return 4;
        },
        0xED => return z80StepEd(),
        0xF3 => { z80_iff1 = false; z80_iff2 = false; return 4; }, // DI
        0xF9 => { z80_sp = z80GetHL(); return 6; }, // LD SP, HL
        0xFB => { z80_iff1 = true; z80_iff2 = true; z80_ei_delay = true; return 4; }, // EI
        0xFD => return z80StepIndexed(&z80_iy),
        else => return 4,
    }
}

fn z80StepForM68kCycles(m68k_cyc: u32) void {
    // Z80 executes only when bus is NOT requested by 68K and reset is released
    if (z80_busreq != 0 or z80_reset_reg == 0) return;
    // Clock ratio: ~3.58 MHz Z80 vs ~7.67 MHz 68K -> 7 / 15 (~228 Z80 cyc / 488 68K cyc scanline)
    z80_cyc_accum += @as(i32, @intCast(m68k_cyc)) * 7;
    var guard: u32 = 0;
    while (z80_cyc_accum >= 15 and guard < 4096) : (guard += 1) {
        const zc = z80StepOne();
        z80_cyc_accum -= @as(i32, @intCast(zc)) * 15;
    }
}

// ---------- Joypad 1 Read ----------

fn readJoypad1() u8 {
    // Active-high input_mask:
    // 0:Up, 1:Down, 2:Left, 3:Right, 4:B, 5:C, 6:A, 7:Start
    const up = (input_mask & (1 << 0)) != 0;
    const down = (input_mask & (1 << 1)) != 0;
    const left = (input_mask & (1 << 2)) != 0;
    const right = (input_mask & (1 << 3)) != 0;
    const btn_b = (input_mask & (1 << 4)) != 0;
    const btn_c = (input_mask & (1 << 5)) != 0;
    const btn_a = (input_mask & (1 << 6)) != 0;
    const btn_start = (input_mask & (1 << 7)) != 0;

    if ((io_data1 & 0x40) != 0) {
        // TH = 1: 0 1 C B R L D U (active-low)
        var v: u8 = 0x7F;
        if (up) v &= ~@as(u8, 0x01);
        if (down) v &= ~@as(u8, 0x02);
        if (left) v &= ~@as(u8, 0x04);
        if (right) v &= ~@as(u8, 0x08);
        if (btn_b) v &= ~@as(u8, 0x10);
        if (btn_c) v &= ~@as(u8, 0x20);
        return v;
    } else {
        // TH = 0: 0 0 S A 0 0 D U (active-low)
        var v: u8 = 0x33;
        if (up) v &= ~@as(u8, 0x01);
        if (down) v &= ~@as(u8, 0x02);
        if (btn_a) v &= ~@as(u8, 0x10);
        if (btn_start) v &= ~@as(u8, 0x20);
        return v;
    }
}

// ---------- 68000 Memory Bus (24-bit Big-Endian) ----------

fn readBus8(raw_addr: u32) u8 {
    const addr = raw_addr & 0x00FFFFFF;
    if (addr < 0x400000) {
        if (addr < rom_len) return rom_buf[@intCast(addr)];
        return 0;
    }
    if (addr >= 0xE00000) {
        return ram[@intCast(addr & 0xFFFF)];
    }
    if (addr >= 0xA00000 and addr < 0xA04000) {
        return z80_ram[@intCast(addr & 0x1FFF)];
    }
    if (addr >= 0xA04000 and addr < 0xA06000) {
        return 0x00; // YM2612 status: ready / not busy
    }
    if (addr >= 0xA10000 and addr < 0xA10020) {
        const reg = addr & 0x1F;
        return switch (reg) {
            0x00, 0x01 => 0xA0, // Overseas NTSC Genesis
            0x02, 0x03 => readJoypad1(),
            0x04, 0x05 => 0x7F, // Controller 2 idle
            0x08, 0x09 => io_ctrl1,
            else => 0x00,
        };
    }
    if (addr >= 0xA11100 and addr < 0xA11200) {
        if ((addr & 1) == 0) {
            // Bit 0 == 0 when 68K owns Z80 bus (busreq asserted & reset released)
            return if (z80_busreq != 0 and z80_reset_reg != 0) 0x00 else 0x01;
        }
        return 0x00;
    }
    if (addr >= 0xA11200 and addr < 0xA11300) {
        return if ((addr & 1) == 0) (z80_reset_reg & 1) else 0x00;
    }
    if (addr >= 0xC00000 and addr < 0xC00100) {
        const port = addr & 0x1F;
        if (port == 0x04 or port == 0x06) {
            return @truncate((vdpReadStatus() >> 8) & 0xFF);
        }
        if (port == 0x05 or port == 0x07) {
            return @truncate(vdpReadStatus() & 0xFF);
        }
        if (port == 0x08) {
            return @truncate(scanline & 0xFF);
        }
        if (port == 0x09) {
            return @truncate((frame_cycles >> 1) & 0xFF);
        }
        return 0;
    }
    return 0;
}

fn readBus16(raw_addr: u32) u16 {
    const addr = raw_addr & 0x00FFFFFE;
    if (addr < 0x400000) {
        if (addr + 1 < rom_len) {
            return (@as(u16, rom_buf[@intCast(addr)]) << 8) | @as(u16, rom_buf[@intCast(addr + 1)]);
        }
        return 0;
    }
    if (addr >= 0xE00000) {
        const off: usize = @intCast(addr & 0xFFFE);
        return (@as(u16, ram[off]) << 8) | @as(u16, ram[off + 1]);
    }
    if (addr >= 0xC00000 and addr < 0xC00100) {
        const port = addr & 0x1E;
        return switch (port) {
            0x00, 0x02 => vdpReadData16(),
            0x04, 0x06 => vdpReadStatus(),
            0x08 => ((@as(u16, @truncate(scanline & 0xFF))) << 8) | @as(u16, @truncate((frame_cycles >> 1) & 0xFF)),
            else => 0,
        };
    }
    return (@as(u16, readBus8(addr)) << 8) | @as(u16, readBus8(addr + 1));
}

fn readBus32(raw_addr: u32) u32 {
    const hi = readBus16(raw_addr);
    const lo = readBus16(raw_addr +% 2);
    return (@as(u32, hi) << 16) | @as(u32, lo);
}

fn writeBus8(raw_addr: u32, val: u8) void {
    const addr = raw_addr & 0x00FFFFFF;
    if (addr >= 0xE00000) {
        ram[@intCast(addr & 0xFFFF)] = val;
        return;
    }
    if (addr >= 0xA00000 and addr < 0xA04000) {
        z80_ram[@intCast(addr & 0x1FFF)] = val;
        return;
    }
    if (addr >= 0xA04000 and addr < 0xA06000) {
        switch (addr & 3) {
            0 => ym_addr[0] = val,
            1 => ymWriteReg(0, ym_addr[0], val),
            2 => ym_addr[1] = val,
            else => ymWriteReg(1, ym_addr[1], val),
        }
        return;
    }
    if (addr >= 0xA10000 and addr < 0xA10020) {
        const reg = addr & 0x1F;
        if (reg == 0x02 or reg == 0x03) {
            io_data1 = val;
        } else if (reg == 0x08 or reg == 0x09) {
            io_ctrl1 = val;
        }
        return;
    }
    if (addr >= 0xA11100 and addr < 0xA11200) {
        if ((addr & 1) == 0) {
            z80_busreq = val & 1;
        }
        return;
    }
    if (addr >= 0xA11200 and addr < 0xA11300) {
        if ((addr & 1) == 0) {
            const next = val & 1;
            if (next == 0) {
                z80ResetCpu();
            }
            z80_reset_reg = next;
        }
        return;
    }
    if (addr >= 0xC00000 and addr < 0xC00100) {
        const port_byte = addr & 0x1F;
        if ((port_byte & 0x19) == 0x11) {
            psgWrite(val);
            return;
        }
        const w: u16 = (@as(u16, val) << 8) | @as(u16, val);
        const port = addr & 0x1E;
        if (port == 0x00 or port == 0x02) {
            vdpWriteData16(w);
        } else if (port == 0x04 or port == 0x06) {
            vdpWriteControl16(w);
        }
    }
}

fn writeBus16(raw_addr: u32, val: u16) void {
    const addr = raw_addr & 0x00FFFFFE;
    if (addr >= 0xE00000) {
        const off: usize = @intCast(addr & 0xFFFE);
        ram[off] = @truncate((val >> 8) & 0xFF);
        ram[off + 1] = @truncate(val & 0xFF);
        return;
    }
    if (addr >= 0xC00000 and addr < 0xC00100) {
        const port = addr & 0x1E;
        if (port == 0x00 or port == 0x02) {
            vdpWriteData16(val);
        } else if (port == 0x04 or port == 0x06) {
            vdpWriteControl16(val);
        } else if ((port & 0x18) == 0x10) {
            psgWrite(@truncate(val & 0xFF));
        }
        return;
    }
    writeBus8(addr, @truncate((val >> 8) & 0xFF));
    writeBus8(addr + 1, @truncate(val & 0xFF));
}

fn writeBus32(raw_addr: u32, val: u32) void {
    writeBus16(raw_addr, @truncate((val >> 16) & 0xFFFF));
    writeBus16(raw_addr +% 2, @truncate(val & 0xFFFF));
}

// ---------- 68000 Fetch & Helpers ----------

inline fn fetch16() u16 {
    const w = readBus16(pc);
    pc = (pc +% 2) & 0x00FFFFFF;
    return w;
}

inline fn fetch32() u32 {
    const hi = fetch16();
    const lo = fetch16();
    return (@as(u32, hi) << 16) | @as(u32, lo);
}

inline fn push16(val: u16) void {
    a_regs[7] = (a_regs[7] -% 2) & 0x00FFFFFF;
    writeBus16(a_regs[7], val);
}

inline fn push32(val: u32) void {
    a_regs[7] = (a_regs[7] -% 4) & 0x00FFFFFF;
    writeBus32(a_regs[7], val);
}

inline fn pop16() u16 {
    const v = readBus16(a_regs[7]);
    a_regs[7] = (a_regs[7] +% 2) & 0x00FFFFFF;
    return v;
}

inline fn pop32() u32 {
    const v = readBus32(a_regs[7]);
    a_regs[7] = (a_regs[7] +% 4) & 0x00FFFFFF;
    return v;
}

inline fn signExt8(v: u8) u32 {
    return @bitCast(@as(i32, @as(i8, @bitCast(v))));
}

inline fn signExt16(v: u16) u32 {
    return @bitCast(@as(i32, @as(i16, @bitCast(v))));
}

inline fn setNZ(val: u32, size: u8) void {
    sr &= ~(FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
    const masked = switch (size) {
        1 => val & 0xFF,
        2 => val & 0xFFFF,
        else => val,
    };
    if (masked == 0) sr |= FLAG_Z;
    const neg = switch (size) {
        1 => (masked & 0x80) != 0,
        2 => (masked & 0x8000) != 0,
        else => (masked & 0x80000000) != 0,
    };
    if (neg) sr |= FLAG_N;
}

fn evalCondition(cc: u4) bool {
    const c = (sr & FLAG_C) != 0;
    const v = (sr & FLAG_V) != 0;
    const z = (sr & FLAG_Z) != 0;
    const n = (sr & FLAG_N) != 0;
    return switch (cc) {
        0 => true, // T
        1 => false, // F
        2 => !c and !z, // HI
        3 => c or z, // LS
        4 => !c, // CC
        5 => c, // CS
        6 => !z, // NE
        7 => z, // EQ
        8 => !v, // VC
        9 => v, // VS
        10 => !n, // PL
        11 => n, // MI
        12 => n == v, // GE
        13 => n != v, // LT
        14 => !z and (n == v), // GT
        15 => z or (n != v), // LE
    };
}

// Effective Address resolution
const EaLoc = struct {
    kind: enum { dreg, areg, mem, imm },
    reg: u3 = 0,
    addr: u32 = 0,
    imm_val: u32 = 0,
};

fn calcIndexEa(base: u32) u32 {
    const ext = fetch16();
    const disp = signExt8(@truncate(ext & 0xFF));
    const idx_reg: usize = @intCast((ext >> 12) & 7);
    const is_addr = (ext & 0x8000) != 0;
    const is_long = (ext & 0x0800) != 0;
    const raw_idx = if (is_addr) a_regs[idx_reg] else d_regs[idx_reg];
    const idx_val = if (is_long) raw_idx else signExt16(@truncate(raw_idx & 0xFFFF));
    return (base +% disp +% idx_val) & 0x00FFFFFF;
}

fn resolveEa(mode: u3, reg: u3, size: u8) EaLoc {
    const step: u32 = if (size == 1 and reg == 7) 2 else @as(u32, size);
    return switch (mode) {
        0 => .{ .kind = .dreg, .reg = reg },
        1 => .{ .kind = .areg, .reg = reg },
        2 => .{ .kind = .mem, .addr = a_regs[reg] & 0x00FFFFFF },
        3 => blk: {
            const addr = a_regs[reg] & 0x00FFFFFF;
            a_regs[reg] = a_regs[reg] +% step;
            break :blk .{ .kind = .mem, .addr = addr };
        },
        4 => blk: {
            a_regs[reg] = a_regs[reg] -% step;
            break :blk .{ .kind = .mem, .addr = a_regs[reg] & 0x00FFFFFF };
        },
        5 => blk: {
            const disp = signExt16(fetch16());
            break :blk .{ .kind = .mem, .addr = (a_regs[reg] +% disp) & 0x00FFFFFF };
        },
        6 => .{ .kind = .mem, .addr = calcIndexEa(a_regs[reg]) },
        7 => switch (reg) {
            0 => .{ .kind = .mem, .addr = signExt16(fetch16()) & 0x00FFFFFF },
            1 => .{ .kind = .mem, .addr = fetch32() & 0x00FFFFFF },
            2 => blk: {
                const base_pc = pc;
                const disp = signExt16(fetch16());
                break :blk .{ .kind = .mem, .addr = (base_pc +% disp) & 0x00FFFFFF };
            },
            3 => blk: {
                const base_pc = pc;
                break :blk .{ .kind = .mem, .addr = calcIndexEa(base_pc) };
            },
            4 => blk: {
                const v: u32 = switch (size) {
                    1 => @as(u32, fetch16() & 0xFF),
                    2 => @as(u32, fetch16()),
                    else => fetch32(),
                };
                break :blk .{ .kind = .imm, .imm_val = v };
            },
            else => .{ .kind = .imm, .imm_val = 0 },
        },
    };
}

fn readEa(loc: EaLoc, size: u8) u32 {
    return switch (loc.kind) {
        .dreg => switch (size) {
            1 => d_regs[loc.reg] & 0xFF,
            2 => d_regs[loc.reg] & 0xFFFF,
            else => d_regs[loc.reg],
        },
        .areg => switch (size) {
            1 => a_regs[loc.reg] & 0xFF,
            2 => a_regs[loc.reg] & 0xFFFF,
            else => a_regs[loc.reg],
        },
        .mem => switch (size) {
            1 => @as(u32, readBus8(loc.addr)),
            2 => @as(u32, readBus16(loc.addr)),
            else => readBus32(loc.addr),
        },
        .imm => loc.imm_val,
    };
}

fn writeEa(loc: EaLoc, size: u8, val: u32) void {
    switch (loc.kind) {
        .dreg => {
            switch (size) {
                1 => d_regs[loc.reg] = (d_regs[loc.reg] & 0xFFFFFF00) | (val & 0xFF),
                2 => d_regs[loc.reg] = (d_regs[loc.reg] & 0xFFFF0000) | (val & 0xFFFF),
                else => d_regs[loc.reg] = val,
            }
        },
        .areg => {
            a_regs[loc.reg] = if (size == 2) signExt16(@truncate(val & 0xFFFF)) else val;
        },
        .mem => {
            switch (size) {
                1 => writeBus8(loc.addr, @truncate(val & 0xFF)),
                2 => writeBus16(loc.addr, @truncate(val & 0xFFFF)),
                else => writeBus32(loc.addr, val),
            }
        },
        .imm => {},
    }
}

fn doAdd(dst: u32, src: u32, size: u8, set_x: bool) u32 {
    const mask: u64 = switch (size) {
        1 => 0xFF,
        2 => 0xFFFF,
        else => 0xFFFFFFFF,
    };
    const msb: u64 = switch (size) {
        1 => 0x80,
        2 => 0x8000,
        else => 0x80000000,
    };
    const a: u64 = @as(u64, dst) & mask;
    const b: u64 = @as(u64, src) & mask;
    const sum: u64 = a + b;
    const res: u64 = sum & mask;

    sr &= ~(FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
    if (set_x) sr &= ~FLAG_X;
    if (res == 0) sr |= FLAG_Z;
    if ((res & msb) != 0) sr |= FLAG_N;
    if (sum > mask) {
        sr |= FLAG_C;
        if (set_x) sr |= FLAG_X;
    }
    if (((~(a ^ b)) & (a ^ res) & msb) != 0) sr |= FLAG_V;
    return @truncate(res);
}

fn doSub(dst: u32, src: u32, size: u8, set_x: bool) u32 {
    const mask: u64 = switch (size) {
        1 => 0xFF,
        2 => 0xFFFF,
        else => 0xFFFFFFFF,
    };
    const msb: u64 = switch (size) {
        1 => 0x80,
        2 => 0x8000,
        else => 0x80000000,
    };
    const a: u64 = @as(u64, dst) & mask;
    const b: u64 = @as(u64, src) & mask;
    const res: u64 = (a -% b) & mask;

    sr &= ~(FLAG_N | FLAG_Z | FLAG_V | FLAG_C);
    if (set_x) sr &= ~FLAG_X;
    if (res == 0) sr |= FLAG_Z;
    if ((res & msb) != 0) sr |= FLAG_N;
    if (b > a) {
        sr |= FLAG_C;
        if (set_x) sr |= FLAG_X;
    }
    if (((a ^ b) & (a ^ res) & msb) != 0) sr |= FLAG_V;
    return @truncate(res);
}

fn decodeSize2(bits: u2) u8 {
    return switch (bits) {
        0 => 1,
        1 => 2,
        2 => 4,
        3 => 0,
    };
}

// ---------- VBlank IRQ & Cycle Advance ----------

fn checkVBlankIrq() void {
    if (!vint_pending) return;
    if ((vdp_regs[1] & 0x20) == 0) return;
    const ipl = (sr >> 8) & 7;
    if (ipl >= 6) return;

    vint_pending = false;
    stopped = false;
    const old_sr = sr;
    if ((sr & FLAG_S) == 0) {
        usp = a_regs[7];
        a_regs[7] = ssp;
    }
    sr = (sr & 0xF8FF) | FLAG_S | 0x0600;
    push32(pc);
    push16(old_sr);
    const vec = readBus32(0x000078) & 0x00FFFFFF;
    if (vec >= 0x0200 and vec < rom_len and (vec & 1) == 0) {
        pc = vec;
    }
}

fn advanceCycles(c: u32) void {
    cycles +%= c;
    frame_cycles +%= c;
    const new_line = frame_cycles / CYCLES_PER_LINE;
    if (new_line != scanline) {
        const prev_line = scanline;
        scanline = new_line;
        if (prev_line < ACTIVE_LINES and scanline >= ACTIVE_LINES) {
            vblank_flag = true;
            vint_pending = true;
            z80_irq_pending = true;
            checkVBlankIrq();
        }
    }
    z80StepForM68kCycles(c);
}

// ---------- 68000 Instruction Execution ----------

fn execOneInstruction() i32 {
    if (!rom_loaded or halted) return 0;

    if (stopped) {
        advanceCycles(4);
        checkVBlankIrq();
        return 4;
    }

    if ((pc & 1) != 0) {
        halted = true;
        last_error = ERR_ADDRESS_ERROR;
        return -@as(i32, @intCast(ERR_ADDRESS_ERROR));
    }

    const op = fetch16();
    const top4: u4 = @truncate(op >> 12);
    var cyc: u32 = 4;

    switch (top4) {
        0x0 => {
            // Immediate ALU & Bit operations
            if ((op & 0x0100) != 0) {
                // Dynamic bit ops: BTST/BCHG/BCLR/BSET Dn, <ea>
                const bit_reg: u3 = @truncate((op >> 9) & 7);
                const bit_op: u2 = @truncate((op >> 6) & 3);
                const mode: u3 = @truncate((op >> 3) & 7);
                const reg: u3 = @truncate(op & 7);
                const size: u8 = if (mode == 0) 4 else 1;
                const loc = resolveEa(mode, reg, size);
                const val = readEa(loc, size);
                const bit_idx: u5 = if (mode == 0)
                    @truncate(d_regs[bit_reg] & 31)
                else
                    @truncate(d_regs[bit_reg] & 7);
                const mask: u32 = @as(u32, 1) << bit_idx;
                if ((val & mask) == 0) sr |= FLAG_Z else sr &= ~FLAG_Z;
                switch (bit_op) {
                    0 => {}, // BTST
                    1 => writeEa(loc, size, val ^ mask), // BCHG
                    2 => writeEa(loc, size, val & ~mask), // BCLR
                    3 => writeEa(loc, size, val | mask), // BSET
                }
                cyc = 8;
            } else if ((op & 0x0F00) == 0x0800) {
                // Static bit ops: BTST/BCHG/BCLR/BSET #imm, <ea>
                const bit_op: u2 = @truncate((op >> 6) & 3);
                const mode: u3 = @truncate((op >> 3) & 7);
                const reg: u3 = @truncate(op & 7);
                const imm_bit = fetch16();
                const size: u8 = if (mode == 0) 4 else 1;
                const loc = resolveEa(mode, reg, size);
                const val = readEa(loc, size);
                const bit_idx: u5 = if (mode == 0)
                    @truncate(imm_bit & 31)
                else
                    @truncate(imm_bit & 7);
                const mask: u32 = @as(u32, 1) << bit_idx;
                if ((val & mask) == 0) sr |= FLAG_Z else sr &= ~FLAG_Z;
                switch (bit_op) {
                    0 => {},
                    1 => writeEa(loc, size, val ^ mask),
                    2 => writeEa(loc, size, val & ~mask),
                    3 => writeEa(loc, size, val | mask),
                }
                cyc = 10;
            } else {
                // ORI (0), ANDI (2), SUBI (4), ADDI (6), EORI (A), CMPI (C)
                const sub_op = (op >> 9) & 7;
                const size = decodeSize2(@truncate((op >> 6) & 3));
                if (size == 0) {
                    halted = true;
                    last_error = ERR_INVALID_INSTRUCTION;
                    return -@as(i32, @intCast(ERR_INVALID_INSTRUCTION));
                }
                const imm: u32 = switch (size) {
                    1 => @as(u32, fetch16() & 0xFF),
                    2 => @as(u32, fetch16()),
                    else => fetch32(),
                };
                const mode: u3 = @truncate((op >> 3) & 7);
                const reg: u3 = @truncate(op & 7);
                const loc = resolveEa(mode, reg, size);
                const dst = readEa(loc, size);
                switch (sub_op) {
                    0 => {
                        const r = dst | imm;
                        writeEa(loc, size, r);
                        setNZ(r, size);
                    },
                    1 => {
                        const r = dst & imm;
                        writeEa(loc, size, r);
                        setNZ(r, size);
                    },
                    2 => {
                        const r = doSub(dst, imm, size, true);
                        writeEa(loc, size, r);
                    },
                    3 => {
                        const r = doAdd(dst, imm, size, true);
                        writeEa(loc, size, r);
                    },
                    5 => {
                        const r = dst ^ imm;
                        writeEa(loc, size, r);
                        setNZ(r, size);
                    },
                    6 => {
                        _ = doSub(dst, imm, size, false);
                    },
                    else => {},
                }
                cyc = 8;
            }
        },
        0x1, 0x2, 0x3 => {
            // MOVE.B (1), MOVE.L (2), MOVE.W (3) and MOVEA
            const size: u8 = switch (top4) {
                0x1 => 1,
                0x3 => 2,
                else => 4,
            };
            const src_mode: u3 = @truncate((op >> 3) & 7);
            const src_reg: u3 = @truncate(op & 7);
            const dst_mode: u3 = @truncate((op >> 6) & 7);
            const dst_reg: u3 = @truncate((op >> 9) & 7);

            const src_loc = resolveEa(src_mode, src_reg, size);
            const val = readEa(src_loc, size);
            const dst_loc = resolveEa(dst_mode, dst_reg, size);
            writeEa(dst_loc, size, val);
            if (dst_mode != 1) { // MOVEA does not affect flags
                setNZ(val, size);
            }
            cyc = if (size == 4) 12 else 8;
        },
        0x4 => {
            // Miscellaneous instructions
            if (op == 0x4E71) {
                // NOP
                cyc = 4;
            } else if (op == 0x4E75) {
                // RTS
                pc = pop32() & 0x00FFFFFF;
                cyc = 16;
            } else if (op == 0x4E73) {
                // RTE
                const new_sr = pop16();
                const new_pc = pop32() & 0x00FFFFFF;
                if ((sr & FLAG_S) != 0 and (new_sr & FLAG_S) == 0) {
                    ssp = a_regs[7];
                    a_regs[7] = usp;
                }
                sr = new_sr;
                pc = new_pc;
                cyc = 20;
            } else if (op == 0x4E72) {
                // STOP #imm16
                sr = fetch16();
                stopped = true;
                cyc = 4;
            } else if ((op & 0xFFC0) == 0x4EC0) {
                // JMP <ea>
                const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), 4);
                pc = loc.addr & 0x00FFFFFF;
                cyc = 8;
            } else if ((op & 0xFFC0) == 0x4E80) {
                // JSR <ea>
                const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), 4);
                push32(pc);
                pc = loc.addr & 0x00FFFFFF;
                cyc = 16;
            } else if ((op & 0xF1C0) == 0x41C0) {
                // LEA <ea>, An
                const areg: u3 = @truncate((op >> 9) & 7);
                const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), 4);
                a_regs[areg] = loc.addr;
                cyc = 8;
            } else if ((op & 0xFFC0) == 0x4840 and ((op >> 3) & 7) == 0) {
                // SWAP Dn
                const reg: u3 = @truncate(op & 7);
                const v = d_regs[reg];
                const swapped = (v >> 16) | (v << 16);
                d_regs[reg] = swapped;
                setNZ(swapped, 4);
                cyc = 4;
            } else if ((op & 0xFFB8) == 0x4880) {
                // EXT.W Dn
                const reg: u3 = @truncate(op & 7);
                const ext = signExt8(@truncate(d_regs[reg] & 0xFF));
                d_regs[reg] = (d_regs[reg] & 0xFFFF0000) | (ext & 0xFFFF);
                setNZ(ext, 2);
                cyc = 4;
            } else if ((op & 0xFFB8) == 0x48C0) {
                // EXT.L Dn
                const reg: u3 = @truncate(op & 7);
                const ext = signExt16(@truncate(d_regs[reg] & 0xFFFF));
                d_regs[reg] = ext;
                setNZ(ext, 4);
                cyc = 4;
            } else if ((op & 0xFF00) == 0x4200) {
                // CLR <ea>
                const size = decodeSize2(@truncate((op >> 6) & 3));
                const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), size);
                writeEa(loc, size, 0);
                sr = (sr & ~(FLAG_N | FLAG_V | FLAG_C)) | FLAG_Z;
                cyc = 6;
            } else if ((op & 0xFF00) == 0x4400) {
                // NEG <ea>
                const size = decodeSize2(@truncate((op >> 6) & 3));
                const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), size);
                const v = readEa(loc, size);
                const r = doSub(0, v, size, true);
                writeEa(loc, size, r);
                cyc = 6;
            } else if ((op & 0xFF00) == 0x4600) {
                // NOT <ea> or MOVE <ea>, SR (when bits 6..7 == 3)
                const sz_bits: u2 = @truncate((op >> 6) & 3);
                if (sz_bits == 3) {
                    const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), 2);
                    sr = @truncate(readEa(loc, 2) & 0xFFFF);
                    cyc = 12;
                } else {
                    const size = decodeSize2(sz_bits);
                    const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), size);
                    const r = ~readEa(loc, size);
                    writeEa(loc, size, r);
                    setNZ(r, size);
                    cyc = 6;
                }
            } else if ((op & 0xFFC0) == 0x40C0) {
                // MOVE SR, <ea>
                const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), 2);
                writeEa(loc, 2, sr);
                cyc = 6;
            } else if ((op & 0xFF00) == 0x4A00) {
                // TST <ea>
                const size = decodeSize2(@truncate((op >> 6) & 3));
                const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), size);
                const v = readEa(loc, size);
                setNZ(v, size);
                cyc = 4;
            } else if ((op & 0xFB80) == 0x4880) {
                // MOVEM.W/L
                const dir_mem_to_reg = (op & 0x0400) != 0;
                const is_long = (op & 0x0040) != 0;
                const size: u8 = if (is_long) 4 else 2;
                const mask = fetch16();
                const mode: u3 = @truncate((op >> 3) & 7);
                const reg: u3 = @truncate(op & 7);

                if (!dir_mem_to_reg) {
                    // Reg -> Mem
                    if (mode == 4) {
                        // -(An): mask bits 0..15 correspond to A7..A0, D7..D0
                        var bit: u4 = 0;
                        while (true) : (bit += 1) {
                            if ((mask & (@as(u16, 1) << bit)) != 0) {
                                a_regs[reg] = (a_regs[reg] -% size) & 0x00FFFFFF;
                                const rval = if (bit < 8) a_regs[7 - bit] else d_regs[15 - bit];
                                if (is_long) writeBus32(a_regs[reg], rval) else writeBus16(a_regs[reg], @truncate(rval));
                            }
                            if (bit == 15) break;
                        }
                    } else {
                        var addr = resolveEa(mode, reg, size).addr;
                        var bit: u4 = 0;
                        while (true) : (bit += 1) {
                            if ((mask & (@as(u16, 1) << bit)) != 0) {
                                const rval = if (bit < 8) d_regs[bit] else a_regs[bit - 8];
                                if (is_long) writeBus32(addr, rval) else writeBus16(addr, @truncate(rval));
                                addr = (addr +% size) & 0x00FFFFFF;
                            }
                            if (bit == 15) break;
                        }
                    }
                } else {
                    // Mem -> Reg
                    var addr = if (mode == 3) a_regs[reg] & 0x00FFFFFF else resolveEa(mode, reg, size).addr;
                    var bit: u4 = 0;
                    while (true) : (bit += 1) {
                        if ((mask & (@as(u16, 1) << bit)) != 0) {
                            const rval = if (is_long) readBus32(addr) else signExt16(readBus16(addr));
                            if (bit < 8) d_regs[bit] = rval else a_regs[bit - 8] = rval;
                            addr = (addr +% size) & 0x00FFFFFF;
                        }
                        if (bit == 15) break;
                    }
                    if (mode == 3) a_regs[reg] = addr;
                }
                cyc = 16;
            } else {
                halted = true;
                last_error = ERR_INVALID_INSTRUCTION;
                return -@as(i32, @intCast(ERR_INVALID_INSTRUCTION));
            }
        },
        0x5 => {
            // ADDQ, SUBQ, Scc, DBcc
            const sz_bits: u2 = @truncate((op >> 6) & 3);
            if (sz_bits == 3) {
                const cc: u4 = @truncate((op >> 8) & 0xF);
                const mode: u3 = @truncate((op >> 3) & 7);
                const reg: u3 = @truncate(op & 7);
                if (mode == 1) {
                    // DBcc Dn, disp16
                    const base_pc = pc;
                    const disp = signExt16(fetch16());
                    if (!evalCondition(cc)) {
                        const lo: u16 = @truncate(d_regs[reg] & 0xFFFF);
                        const next_lo = lo -% 1;
                        d_regs[reg] = (d_regs[reg] & 0xFFFF0000) | @as(u32, next_lo);
                        if (next_lo != 0xFFFF) {
                            pc = (base_pc +% disp) & 0x00FFFFFF;
                        }
                    }
                    cyc = 10;
                } else {
                    // Scc <ea>
                    const loc = resolveEa(mode, reg, 1);
                    writeEa(loc, 1, if (evalCondition(cc)) 0xFF else 0x00);
                    cyc = 6;
                }
            } else {
                const size = decodeSize2(sz_bits);
                const raw_q: u32 = @as(u32, (op >> 9) & 7);
                const q: u32 = if (raw_q == 0) 8 else raw_q;
                const is_sub = (op & 0x0100) != 0;
                const mode: u3 = @truncate((op >> 3) & 7);
                const reg: u3 = @truncate(op & 7);
                if (mode == 1) {
                    // ADDQ/SUBQ to An: always 32-bit, no flags
                    a_regs[reg] = if (is_sub) a_regs[reg] -% q else a_regs[reg] +% q;
                } else {
                    const loc = resolveEa(mode, reg, size);
                    const dst = readEa(loc, size);
                    const res = if (is_sub) doSub(dst, q, size, true) else doAdd(dst, q, size, true);
                    writeEa(loc, size, res);
                }
                cyc = 4;
            }
        },
        0x6 => {
            // BRA (0), BSR (1), Bcc (2..F)
            const cc: u4 = @truncate((op >> 8) & 0xF);
            const disp8: u8 = @truncate(op & 0xFF);
            const base_pc = pc;
            const disp: u32 = if (disp8 == 0) signExt16(fetch16()) else signExt8(disp8);
            if (cc == 0) {
                pc = (base_pc +% disp) & 0x00FFFFFF;
                cyc = 10;
            } else if (cc == 1) {
                push32(pc);
                pc = (base_pc +% disp) & 0x00FFFFFF;
                cyc = 18;
            } else {
                if (evalCondition(cc)) {
                    pc = (base_pc +% disp) & 0x00FFFFFF;
                    cyc = 10;
                } else {
                    cyc = 8;
                }
            }
        },
        0x7 => {
            // MOVEQ #imm8, Dn
            const reg: u3 = @truncate((op >> 9) & 7);
            const val = signExt8(@truncate(op & 0xFF));
            d_regs[reg] = val;
            setNZ(val, 4);
            cyc = 4;
        },
        0x8 => {
            // OR / DIVU / DIVS
            const reg_d: u3 = @truncate((op >> 9) & 7);
            const opmode: u3 = @truncate((op >> 6) & 7);
            const mode: u3 = @truncate((op >> 3) & 7);
            const reg_e: u3 = @truncate(op & 7);
            if (opmode == 3) {
                // DIVU.W <ea>, Dn
                const loc = resolveEa(mode, reg_e, 2);
                const divisor = readEa(loc, 2) & 0xFFFF;
                if (divisor != 0) {
                    const dividend = d_regs[reg_d];
                    const quot = dividend / divisor;
                    const rem = dividend % divisor;
                    if (quot <= 0xFFFF) {
                        d_regs[reg_d] = (rem << 16) | (quot & 0xFFFF);
                        setNZ(quot, 2);
                    } else {
                        sr |= FLAG_V;
                    }
                }
                cyc = 76;
            } else if (opmode == 7) {
                // DIVS.W <ea>, Dn
                const loc = resolveEa(mode, reg_e, 2);
                const divisor_i: i32 = @as(i16, @bitCast(@as(u16, @truncate(readEa(loc, 2) & 0xFFFF))));
                if (divisor_i != 0) {
                    const dividend_i: i32 = @bitCast(d_regs[reg_d]);
                    const quot_i = @divTrunc(dividend_i, divisor_i);
                    const rem_i = @rem(dividend_i, divisor_i);
                    if (quot_i >= -32768 and quot_i <= 32767) {
                        const q16: u16 = @bitCast(@as(i16, @intCast(quot_i)));
                        const r16: u16 = @bitCast(@as(i16, @intCast(rem_i)));
                        d_regs[reg_d] = (@as(u32, r16) << 16) | @as(u32, q16);
                        setNZ(@as(u32, q16), 2);
                    } else {
                        sr |= FLAG_V;
                    }
                }
                cyc = 90;
            } else {
                const size = decodeSize2(@truncate(opmode & 3));
                const loc = resolveEa(mode, reg_e, size);
                if (opmode < 4) {
                    const r = readEa(loc, size) | d_regs[reg_d];
                    writeEa(.{ .kind = .dreg, .reg = reg_d }, size, r);
                    setNZ(r, size);
                } else {
                    const r = readEa(loc, size) | d_regs[reg_d];
                    writeEa(loc, size, r);
                    setNZ(r, size);
                }
                cyc = 6;
            }
        },
        0x9 => {
            // SUB / SUBA
            const reg_d: u3 = @truncate((op >> 9) & 7);
            const opmode: u3 = @truncate((op >> 6) & 7);
            const mode: u3 = @truncate((op >> 3) & 7);
            const reg_e: u3 = @truncate(op & 7);
            if (opmode == 3 or opmode == 7) {
                const size: u8 = if (opmode == 3) 2 else 4;
                const loc = resolveEa(mode, reg_e, size);
                const raw = readEa(loc, size);
                const src = if (size == 2) signExt16(@truncate(raw & 0xFFFF)) else raw;
                a_regs[reg_d] = a_regs[reg_d] -% src;
                cyc = 8;
            } else {
                const size = decodeSize2(@truncate(opmode & 3));
                const loc = resolveEa(mode, reg_e, size);
                if (opmode < 4) {
                    const r = doSub(d_regs[reg_d], readEa(loc, size), size, true);
                    writeEa(.{ .kind = .dreg, .reg = reg_d }, size, r);
                } else {
                    const r = doSub(readEa(loc, size), d_regs[reg_d], size, true);
                    writeEa(loc, size, r);
                }
                cyc = 6;
            }
        },
        0xB => {
            // CMP / CMPA / EOR
            const reg_d: u3 = @truncate((op >> 9) & 7);
            const opmode: u3 = @truncate((op >> 6) & 7);
            const mode: u3 = @truncate((op >> 3) & 7);
            const reg_e: u3 = @truncate(op & 7);
            if (opmode == 3 or opmode == 7) {
                // CMPA
                const size: u8 = if (opmode == 3) 2 else 4;
                const loc = resolveEa(mode, reg_e, size);
                const raw = readEa(loc, size);
                const src = if (size == 2) signExt16(@truncate(raw & 0xFFFF)) else raw;
                _ = doSub(a_regs[reg_d], src, 4, false);
                cyc = 6;
            } else if (opmode < 3) {
                // CMP <ea>, Dn
                const size = decodeSize2(@truncate(opmode & 3));
                const loc = resolveEa(mode, reg_e, size);
                _ = doSub(d_regs[reg_d], readEa(loc, size), size, false);
                cyc = 4;
            } else {
                // EOR Dn, <ea>
                const size = decodeSize2(@truncate(opmode & 3));
                const loc = resolveEa(mode, reg_e, size);
                const r = readEa(loc, size) ^ d_regs[reg_d];
                writeEa(loc, size, r);
                setNZ(r, size);
                cyc = 6;
            }
        },
        0xC => {
            // AND / MULU / MULS / EXG
            const reg_d: u3 = @truncate((op >> 9) & 7);
            const opmode: u3 = @truncate((op >> 6) & 7);
            const mode: u3 = @truncate((op >> 3) & 7);
            const reg_e: u3 = @truncate(op & 7);
            if (opmode == 3) {
                // MULU.W <ea>, Dn
                const loc = resolveEa(mode, reg_e, 2);
                const src = readEa(loc, 2) & 0xFFFF;
                const dst = d_regs[reg_d] & 0xFFFF;
                const res = dst *% src;
                d_regs[reg_d] = res;
                setNZ(res, 4);
                cyc = 42;
            } else if (opmode == 7) {
                // MULS.W <ea>, Dn
                const loc = resolveEa(mode, reg_e, 2);
                const src_i: i32 = @as(i16, @bitCast(@as(u16, @truncate(readEa(loc, 2) & 0xFFFF))));
                const dst_i: i32 = @as(i16, @bitCast(@as(u16, @truncate(d_regs[reg_d] & 0xFFFF))));
                const res: u32 = @bitCast(dst_i *% src_i);
                d_regs[reg_d] = res;
                setNZ(res, 4);
                cyc = 42;
            } else if ((op & 0xF1F8) == 0xC140) {
                // EXG Dx, Dy
                const tmp = d_regs[reg_d];
                d_regs[reg_d] = d_regs[reg_e];
                d_regs[reg_e] = tmp;
                cyc = 6;
            } else if ((op & 0xF1F8) == 0xC148) {
                // EXG Ax, Ay
                const tmp = a_regs[reg_d];
                a_regs[reg_d] = a_regs[reg_e];
                a_regs[reg_e] = tmp;
                cyc = 6;
            } else if ((op & 0xF1F8) == 0xC188) {
                // EXG Dx, Ay
                const tmp = d_regs[reg_d];
                d_regs[reg_d] = a_regs[reg_e];
                a_regs[reg_e] = tmp;
                cyc = 6;
            } else {
                const size = decodeSize2(@truncate(opmode & 3));
                const loc = resolveEa(mode, reg_e, size);
                if (opmode < 4) {
                    const r = readEa(loc, size) & d_regs[reg_d];
                    writeEa(.{ .kind = .dreg, .reg = reg_d }, size, r);
                    setNZ(r, size);
                } else {
                    const r = readEa(loc, size) & d_regs[reg_d];
                    writeEa(loc, size, r);
                    setNZ(r, size);
                }
                cyc = 6;
            }
        },
        0xD => {
            // ADD / ADDA
            const reg_d: u3 = @truncate((op >> 9) & 7);
            const opmode: u3 = @truncate((op >> 6) & 7);
            const mode: u3 = @truncate((op >> 3) & 7);
            const reg_e: u3 = @truncate(op & 7);
            if (opmode == 3 or opmode == 7) {
                const size: u8 = if (opmode == 3) 2 else 4;
                const loc = resolveEa(mode, reg_e, size);
                const raw = readEa(loc, size);
                const src = if (size == 2) signExt16(@truncate(raw & 0xFFFF)) else raw;
                a_regs[reg_d] = a_regs[reg_d] +% src;
                cyc = 8;
            } else {
                const size = decodeSize2(@truncate(opmode & 3));
                const loc = resolveEa(mode, reg_e, size);
                if (opmode < 4) {
                    const r = doAdd(d_regs[reg_d], readEa(loc, size), size, true);
                    writeEa(.{ .kind = .dreg, .reg = reg_d }, size, r);
                } else {
                    const r = doAdd(readEa(loc, size), d_regs[reg_d], size, true);
                    writeEa(loc, size, r);
                }
                cyc = 6;
            }
        },
        0xE => {
            // Shifts & Rotates (ASR/ASL, LSR/LSL, ROR/ROL)
            const sz_bits: u2 = @truncate((op >> 6) & 3);
            if (sz_bits == 3) {
                // Memory 1-bit shift
                const dir_left = (op & 0x0100) != 0;
                const kind: u2 = @truncate((op >> 9) & 3);
                const loc = resolveEa(@truncate((op >> 3) & 7), @truncate(op & 7), 2);
                const v: u16 = @truncate(readEa(loc, 2) & 0xFFFF);
                var r: u16 = v;
                var last_bit: bool = false;
                if (dir_left) {
                    last_bit = (v & 0x8000) != 0;
                    r = switch (kind) {
                        0, 1 => v << 1,
                        else => (v << 1) | (if (last_bit) @as(u16, 1) else 0),
                    };
                } else {
                    last_bit = (v & 1) != 0;
                    r = switch (kind) {
                        0 => @bitCast(@as(i16, @bitCast(v)) >> 1),
                        1 => v >> 1,
                        else => (v >> 1) | (if (last_bit) @as(u16, 0x8000) else 0),
                    };
                }
                writeEa(loc, 2, r);
                setNZ(r, 2);
                if (last_bit) {
                    sr |= FLAG_C;
                    if (kind <= 1) sr |= FLAG_X;
                } else if (kind <= 1) {
                    sr &= ~FLAG_X;
                }
                cyc = 8;
            } else {
                const size = decodeSize2(sz_bits);
                const dir_left = (op & 0x0100) != 0;
                const is_reg_cnt = (op & 0x0020) != 0;
                const kind: u2 = @truncate((op >> 3) & 3);
                const cnt_field: u3 = @truncate((op >> 9) & 7);
                const dst_reg: u3 = @truncate(op & 7);
                const count: u32 = if (is_reg_cnt)
                    (d_regs[cnt_field] & 63)
                else if (cnt_field == 0)
                    8
                else
                    @as(u32, cnt_field);

                const width_bits: u32 = @as(u32, size) * 8;
                const mask: u32 = switch (size) {
                    1 => 0xFF,
                    2 => 0xFFFF,
                    else => 0xFFFFFFFF,
                };
                const msb: u32 = @as(u32, 1) << @as(u5, @intCast(width_bits - 1));
                var val = d_regs[dst_reg] & mask;
                var last_bit: bool = false;

                var step_i: u32 = 0;
                while (step_i < count) : (step_i += 1) {
                    if (dir_left) {
                        last_bit = (val & msb) != 0;
                        val = switch (kind) {
                            0, 1 => (val << 1) & mask, // ASL / LSL
                            else => ((val << 1) | (if (last_bit) @as(u32, 1) else 0)) & mask, // ROL
                        };
                    } else {
                        last_bit = (val & 1) != 0;
                        val = switch (kind) {
                            0 => ((val >> 1) | (val & msb)) & mask, // ASR
                            1 => (val >> 1) & mask, // LSR
                            else => ((val >> 1) | (if (last_bit) msb else 0)) & mask, // ROR
                        };
                    }
                }
                writeEa(.{ .kind = .dreg, .reg = dst_reg }, size, val);
                setNZ(val, size);
                if (count > 0) {
                    if (last_bit) {
                        sr |= FLAG_C;
                        if (kind <= 1) sr |= FLAG_X;
                    } else if (kind <= 1) {
                        sr &= ~FLAG_X;
                    }
                }
                cyc = 6 + count * 2;
            }
        },
        else => {
            halted = true;
            last_error = ERR_INVALID_INSTRUCTION;
            return -@as(i32, @intCast(ERR_INVALID_INSTRUCTION));
        },
    }

    advanceCycles(cyc);
    return @intCast(cyc);
}

// ---------- Core Reset ----------

fn resetInternal() void {
    @memset(&d_regs, 0);
    @memset(&a_regs, 0);
    usp = 0;
    ssp = 0;
    pc = 0;
    sr = 0x2700;
    stopped = false;

    @memset(&ram, 0);
    @memset(&vram, 0);
    @memset(&cram, 0);
    @memset(&vsram, 0);
    @memset(&vdp_regs, 0);
    vdp_regs[12] = 0x81; // Default H40 320px active display mode
    vdp_regs[15] = 2; // Default auto-increment = 2 bytes

    vdp_addr = 0;
    vdp_code = 0;
    vdp_cmd_hi = 0;
    vdp_cmd_pending = false;
    vdp_dma_fill_pending = false;
    vblank_flag = false;
    vint_pending = false;

    io_data1 = 0x40;
    io_ctrl1 = 0x40;
    input_mask = 0;

    cycles = 0;
    frame_count = 0;
    frame_cycles = 0;
    scanline = 0;
    fuel_used = 0;
    budget_misses = 0;
    last_error = ERR_NONE;

    if (rom_loaded and rom_len >= MIN_ROM_LEN) {
        ssp = readBe32Slice(&rom_buf, 0) & 0x00FFFFFF;
        a_regs[7] = ssp;
        pc = readBe32Slice(&rom_buf, 4) & 0x00FFFFFF;
        halted = false;
    } else {
        halted = true;
    }
    audioReset();
    z80ResetCpu();
    renderFrame();
}

// ---------- Exported Plaza ABI v1 ----------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn genesis_reset() void {
    resetInternal();
}

export fn genesis_load_rom(len: u32) i32 {
    if (len < MIN_ROM_LEN) {
        last_error = ERR_TRUNCATED_ROM;
        return -@as(i32, @intCast(ERR_TRUNCATED_ROM));
    }
    if (len > ROM_CAP) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, @intCast(ERR_ROM_TOO_LARGE));
    }
    if ((len & 1) != 0) {
        last_error = ERR_UNALIGNED_ROM;
        return -@as(i32, @intCast(ERR_UNALIGNED_ROM));
    }

    const is_md = matchBytes(&rom_buf, 0x0100, "SEGA MEGA DRIVE ");
    const is_gen = matchBytes(&rom_buf, 0x0100, "SEGA GENESIS    ");
    if (!is_md and !is_gen) {
        last_error = ERR_BAD_MAGIC;
        return -@as(i32, @intCast(ERR_BAD_MAGIC));
    }

    const init_ssp = readBe32Slice(&rom_buf, 0);
    const init_pc = readBe32Slice(&rom_buf, 4);
    if ((init_ssp & 1) != 0 or (init_pc & 1) != 0 or init_pc < 0x0200 or init_pc >= len) {
        last_error = ERR_INVALID_RESET_VECTOR;
        return -@as(i32, @intCast(ERR_INVALID_RESET_VECTOR));
    }

    const rom_start = readBe32Slice(&rom_buf, 0x01A0);
    const rom_end = readBe32Slice(&rom_buf, 0x01A4);
    if (rom_start != 0 or rom_end < rom_start) {
        last_error = ERR_INVALID_ROM_BOUNDS;
        return -@as(i32, @intCast(ERR_INVALID_ROM_BOUNDS));
    }

    rom_len = len;
    rom_loaded = true;
    resetInternal();
    return 0;
}

export fn genesis_step_instruction() i32 {
    if (!rom_loaded or halted) return 0;
    const rc = execOneInstruction();
    if (rc > 0) {
        fuel_used +%= 1;
        if (frame_cycles >= CYCLES_PER_FRAME) {
            frame_cycles -= CYCLES_PER_FRAME;
            scanline = frame_cycles / CYCLES_PER_LINE;
            vblank_flag = false;
            frame_count +%= 1;
            renderFrame();
        }
    }
    return rc;
}

export fn genesis_run_frame(max_fuel_in: u32) i32 {
    if (!rom_loaded or halted) return 0;
    const max_fuel: u32 = if (max_fuel_in == 0)
        DEFAULT_MAX_FUEL
    else
        @min(max_fuel_in, MAX_ALLOWED_FUEL);

    fuel_used = 0;
    vblank_flag = false;
    vint_pending = false;

    while (frame_cycles < CYCLES_PER_FRAME and !halted) {
        if (fuel_used >= max_fuel) {
            budget_misses +%= 1;
            last_error = ERR_FUEL_EXHAUSTED;
            renderFrame();
            synthesizeAudioFrame();
            return 0;
        }
        const rc = execOneInstruction();
        fuel_used +%= 1;
        if (rc < 0) {
            renderFrame();
            synthesizeAudioFrame();
            return rc;
        }
    }

    if (frame_cycles >= CYCLES_PER_FRAME) {
        frame_cycles -= CYCLES_PER_FRAME;
    }
    scanline = frame_cycles / CYCLES_PER_LINE;
    vblank_flag = false;
    frame_count +%= 1;
    renderFrame();
    synthesizeAudioFrame();
    return 1;
}

export fn genesis_set_input(mask: u32) void {
    input_mask = mask & 0xFF;
}

// ---------- Save / Load State ----------

export fn genesis_save_state() u32 {
    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    writeLe32(&state_buf, 0, STATE_MAGIC);
    writeLe32(&state_buf, 4, STATE_VERSION);
    writeLe32(&state_buf, 8, rom_len);
    writeLe32(&state_buf, 12, @intCast(STATE_LEN));

    var off: usize = 16;
    for (0..8) |i| {
        writeLe32(&state_buf, off, d_regs[i]);
        off += 4;
    }
    for (0..8) |i| {
        writeLe32(&state_buf, off, a_regs[i]);
        off += 4;
    }
    writeLe32(&state_buf, off, usp);
    off += 4;
    writeLe32(&state_buf, off, ssp);
    off += 4;
    writeLe32(&state_buf, off, pc);
    off += 4;
    writeLe32(&state_buf, off, @as(u32, sr));
    off += 4;
    writeLe32(&state_buf, off, @as(u32, @intFromBool(stopped)) | (@as(u32, @intFromBool(halted)) << 1) | (@as(u32, @intFromBool(vdp_cmd_pending)) << 2) | (@as(u32, @intFromBool(vblank_flag)) << 3) | (@as(u32, @intFromBool(vint_pending)) << 4) | (@as(u32, @intFromBool(vdp_dma_fill_pending)) << 5));
    off += 4;
    writeLe32(&state_buf, off, last_error);
    off += 4;
    writeLe32(&state_buf, off, @truncate(cycles & 0xFFFFFFFF));
    off += 4;
    writeLe32(&state_buf, off, @truncate(cycles >> 32));
    off += 4;
    writeLe32(&state_buf, off, frame_count);
    off += 4;
    writeLe32(&state_buf, off, frame_cycles);
    off += 4;
    writeLe32(&state_buf, off, scanline);
    off += 4;
    writeLe32(&state_buf, off, fuel_used);
    off += 4;
    writeLe32(&state_buf, off, budget_misses);
    off += 4;
    writeLe32(&state_buf, off, (@as(u32, vdp_addr)) | (@as(u32, vdp_code) << 16));
    off += 4;
    writeLe32(&state_buf, off, @as(u32, vdp_cmd_hi));
    off += 4;
    writeLe32(&state_buf, off, input_mask);
    off += 4;
    writeLe32(&state_buf, off, (@as(u32, io_data1)) | (@as(u32, io_ctrl1) << 8));
    off += 4;

    @memcpy(state_buf[off .. off + 24], &vdp_regs);

    var mem_off: usize = STATE_HEADER_LEN;
    @memcpy(state_buf[mem_off .. mem_off + RAM_LEN], &ram);
    mem_off += RAM_LEN;
    @memcpy(state_buf[mem_off .. mem_off + VRAM_LEN], &vram);
    mem_off += VRAM_LEN;
    @memcpy(state_buf[mem_off .. mem_off + CRAM_LEN], &cram);
    mem_off += CRAM_LEN;
    @memcpy(state_buf[mem_off .. mem_off + VSRAM_LEN], &vsram);
    mem_off += VSRAM_LEN;
    @memcpy(state_buf[mem_off .. mem_off + Z80_RAM_LEN], &z80_ram);
    mem_off += Z80_RAM_LEN;

    @memset(state_buf[mem_off .. mem_off + AUDIO_STATE_LEN], 0);
    var aoff = mem_off;
    writeLe32(&state_buf, aoff, @as(u32, psg_tone[0]) | (@as(u32, psg_tone[1]) << 16));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, psg_tone[2]) | (@as(u32, psg_lfsr) << 16));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, psg_vol[0]) | (@as(u32, psg_vol[1]) << 8) | (@as(u32, psg_vol[2]) << 16) | (@as(u32, psg_vol[3]) << 24));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, psg_counter[0]) | (@as(u32, psg_counter[1]) << 16));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, psg_counter[2]) | (@as(u32, psg_counter[3]) << 16));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, psg_out[0]) | (@as(u32, psg_out[1]) << 8) | (@as(u32, psg_out[2]) << 16) | (@as(u32, psg_out[3]) << 24));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, psg_noise_ctrl) | (@as(u32, psg_latch_ch) << 8) | (@as(u32, @intFromBool(psg_latch_vol)) << 16) | (@as(u32, z80_busreq) << 24));
    aoff += 4;
    writeLe32(&state_buf, aoff, psg_tick_accum);
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, ym_addr[0]) | (@as(u32, ym_addr[1]) << 8) | (@as(u32, ym_dac_data) << 16) | (@as(u32, @intFromBool(ym_dac_enable)) << 24));
    aoff += 4;

    for (0..6) |ci| {
        const ch = &ym_chans[ci];
        writeLe32(&state_buf, aoff, @as(u32, ch.fnum) | (@as(u32, ch.block) << 16) | (@as(u32, ch.fnum_hi_latch) << 24));
        aoff += 4;
        writeLe32(&state_buf, aoff, @as(u32, ch.algo) | (@as(u32, ch.fb) << 8) | (@as(u32, ch.pan) << 16));
        aoff += 4;
        for (0..4) |oi| {
            const op = &ch.ops[oi];
            writeLe32(&state_buf, aoff, @as(u32, op.mul) | (@as(u32, op.dt) << 8) | (@as(u32, op.tl) << 16) | (@as(u32, op.ar) << 24));
            aoff += 4;
            writeLe32(&state_buf, aoff, @as(u32, op.d1r) | (@as(u32, op.d2r) << 8) | (@as(u32, op.d1l) << 16) | (@as(u32, op.rr) << 24));
            aoff += 4;
            writeLe32(&state_buf, aoff, op.phase);
            aoff += 4;
            writeLe32(&state_buf, aoff, @as(u32, op.env) | (@as(u32, op.env_state) << 16) | (@as(u32, op.env_cnt & 0xFF) << 24));
            aoff += 4;
            writeLe32(&state_buf, aoff, @bitCast(op.out1));
            aoff += 4;
            writeLe32(&state_buf, aoff, @bitCast(op.out2));
            aoff += 4;
        }
    }

    // Extended Z80 Co-Processor State (36 bytes within AUDIO_STATE_LEN)
    writeLe32(&state_buf, aoff, @as(u32, z80_a) | (@as(u32, z80_f) << 8) | (@as(u32, z80_b) << 16) | (@as(u32, z80_c) << 24));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, z80_d) | (@as(u32, z80_e) << 8) | (@as(u32, z80_h) << 16) | (@as(u32, z80_l) << 24));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, z80_a2) | (@as(u32, z80_f2) << 8) | (@as(u32, z80_b2) << 16) | (@as(u32, z80_c2) << 24));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, z80_d2) | (@as(u32, z80_e2) << 8) | (@as(u32, z80_h2) << 16) | (@as(u32, z80_l2) << 24));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, z80_ix) | (@as(u32, z80_iy) << 16));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, z80_sp) | (@as(u32, z80_pc) << 16));
    aoff += 4;
    writeLe32(&state_buf, aoff, @as(u32, z80_i) | (@as(u32, z80_r) << 8) | (@as(u32, z80_im) << 16) | (@as(u32, z80_reset_reg) << 24));
    aoff += 4;
    const z80_flags: u32 = @as(u32, @intFromBool(z80_iff1)) |
        (@as(u32, @intFromBool(z80_iff2)) << 1) |
        (@as(u32, @intFromBool(z80_halted)) << 2) |
        (@as(u32, @intFromBool(z80_ei_delay)) << 3) |
        (@as(u32, @intFromBool(z80_irq_pending)) << 4);
    writeLe32(&state_buf, aoff, z80_flags | (@as(u32, z80_bank & 0x1FF) << 16));
    aoff += 4;
    writeLe32(&state_buf, aoff, @bitCast(z80_cyc_accum));

    return @intCast(STATE_LEN);
}

export fn genesis_load_state(len: u32) i32 {
    if (!rom_loaded or len != STATE_LEN) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const magic = readLe32(&state_buf, 0);
    const version = readLe32(&state_buf, 4);
    const s_rom_len = readLe32(&state_buf, 8);
    const s_state_len = readLe32(&state_buf, 12);

    if (magic != STATE_MAGIC or version != STATE_VERSION or s_rom_len != rom_len or s_state_len != STATE_LEN) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    const new_pc = readLe32(&state_buf, 16 + 64 + 8);
    const new_scanline = readLe32(&state_buf, 16 + 64 + 40);
    const new_frame_cycles = readLe32(&state_buf, 16 + 64 + 36);
    if ((new_pc & 1) != 0 or new_pc >= 0x01000000 or new_scanline > TOTAL_LINES or new_frame_cycles > CYCLES_PER_FRAME * 2) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    // All invariants verified — atomically commit state
    var off: usize = 16;
    for (0..8) |i| {
        d_regs[i] = readLe32(&state_buf, off);
        off += 4;
    }
    for (0..8) |i| {
        a_regs[i] = readLe32(&state_buf, off);
        off += 4;
    }
    usp = readLe32(&state_buf, off);
    off += 4;
    ssp = readLe32(&state_buf, off);
    off += 4;
    pc = readLe32(&state_buf, off);
    off += 4;
    sr = @truncate(readLe32(&state_buf, off) & 0xFFFF);
    off += 4;
    const flags_word = readLe32(&state_buf, off);
    stopped = (flags_word & 1) != 0;
    halted = (flags_word & 2) != 0;
    vdp_cmd_pending = (flags_word & 4) != 0;
    vblank_flag = (flags_word & 8) != 0;
    vint_pending = (flags_word & 16) != 0;
    vdp_dma_fill_pending = (flags_word & 32) != 0;
    off += 4;
    last_error = readLe32(&state_buf, off);
    off += 4;
    const cyc_lo = readLe32(&state_buf, off);
    off += 4;
    const cyc_hi = readLe32(&state_buf, off);
    off += 4;
    cycles = (@as(u64, cyc_hi) << 32) | @as(u64, cyc_lo);
    frame_count = readLe32(&state_buf, off);
    off += 4;
    frame_cycles = readLe32(&state_buf, off);
    off += 4;
    scanline = readLe32(&state_buf, off);
    off += 4;
    fuel_used = readLe32(&state_buf, off);
    off += 4;
    budget_misses = readLe32(&state_buf, off);
    off += 4;
    const vdp_pack = readLe32(&state_buf, off);
    vdp_addr = @truncate(vdp_pack & 0xFFFF);
    vdp_code = @truncate((vdp_pack >> 16) & 0xFF);
    off += 4;
    vdp_cmd_hi = @truncate(readLe32(&state_buf, off) & 0xFFFF);
    off += 4;
    input_mask = readLe32(&state_buf, off) & 0xFF;
    off += 4;
    const io_pack = readLe32(&state_buf, off);
    io_data1 = @truncate(io_pack & 0xFF);
    io_ctrl1 = @truncate((io_pack >> 8) & 0xFF);
    off += 4;

    @memcpy(&vdp_regs, state_buf[off .. off + 24]);

    var mem_off: usize = STATE_HEADER_LEN;
    @memcpy(&ram, state_buf[mem_off .. mem_off + RAM_LEN]);
    mem_off += RAM_LEN;
    @memcpy(&vram, state_buf[mem_off .. mem_off + VRAM_LEN]);
    mem_off += VRAM_LEN;
    @memcpy(&cram, state_buf[mem_off .. mem_off + CRAM_LEN]);
    mem_off += CRAM_LEN;
    @memcpy(&vsram, state_buf[mem_off .. mem_off + VSRAM_LEN]);
    mem_off += VSRAM_LEN;
    @memcpy(&z80_ram, state_buf[mem_off .. mem_off + Z80_RAM_LEN]);
    mem_off += Z80_RAM_LEN;

    var aoff = mem_off;
    const p0 = readLe32(&state_buf, aoff);
    aoff += 4;
    psg_tone[0] = @truncate(p0 & 0x3FF);
    psg_tone[1] = @truncate((p0 >> 16) & 0x3FF);
    const p1 = readLe32(&state_buf, aoff);
    aoff += 4;
    psg_tone[2] = @truncate(p1 & 0x3FF);
    psg_lfsr = @truncate(p1 >> 16);
    const p2 = readLe32(&state_buf, aoff);
    aoff += 4;
    psg_vol[0] = @truncate(p2 & 0x0F);
    psg_vol[1] = @truncate((p2 >> 8) & 0x0F);
    psg_vol[2] = @truncate((p2 >> 16) & 0x0F);
    psg_vol[3] = @truncate((p2 >> 24) & 0x0F);
    const p3 = readLe32(&state_buf, aoff);
    aoff += 4;
    psg_counter[0] = @truncate(p3 & 0xFFFF);
    psg_counter[1] = @truncate(p3 >> 16);
    const p4 = readLe32(&state_buf, aoff);
    aoff += 4;
    psg_counter[2] = @truncate(p4 & 0xFFFF);
    psg_counter[3] = @truncate(p4 >> 16);
    const p5 = readLe32(&state_buf, aoff);
    aoff += 4;
    psg_out[0] = @truncate(p5 & 1);
    psg_out[1] = @truncate((p5 >> 8) & 1);
    psg_out[2] = @truncate((p5 >> 16) & 1);
    psg_out[3] = @truncate((p5 >> 24) & 1);
    const p6 = readLe32(&state_buf, aoff);
    aoff += 4;
    psg_noise_ctrl = @truncate(p6 & 0x07);
    psg_latch_ch = @truncate((p6 >> 8) & 0x03);
    psg_latch_vol = ((p6 >> 16) & 1) != 0;
    z80_busreq = @truncate((p6 >> 24) & 1);
    psg_tick_accum = readLe32(&state_buf, aoff);
    aoff += 4;
    const y0 = readLe32(&state_buf, aoff);
    aoff += 4;
    ym_addr[0] = @truncate(y0 & 0xFF);
    ym_addr[1] = @truncate((y0 >> 8) & 0xFF);
    ym_dac_data = @truncate((y0 >> 16) & 0xFF);
    ym_dac_enable = ((y0 >> 24) & 1) != 0;

    for (0..6) |ci| {
        var ch = &ym_chans[ci];
        const c0 = readLe32(&state_buf, aoff);
        aoff += 4;
        ch.fnum = @truncate(c0 & 0x7FF);
        ch.block = @truncate((c0 >> 16) & 0x07);
        ch.fnum_hi_latch = @truncate((c0 >> 24) & 0x3F);
        const c1 = readLe32(&state_buf, aoff);
        aoff += 4;
        ch.algo = @truncate(c1 & 0x07);
        ch.fb = @truncate((c1 >> 8) & 0x07);
        ch.pan = @truncate((c1 >> 16) & 0xC0);
        for (0..4) |oi| {
            var op = &ch.ops[oi];
            const o0 = readLe32(&state_buf, aoff);
            aoff += 4;
            op.mul = @truncate(o0 & 0x0F);
            op.dt = @truncate((o0 >> 8) & 0x07);
            op.tl = @truncate((o0 >> 16) & 0x7F);
            op.ar = @truncate((o0 >> 24) & 0x1F);
            const o1 = readLe32(&state_buf, aoff);
            aoff += 4;
            op.d1r = @truncate(o1 & 0x1F);
            op.d2r = @truncate((o1 >> 8) & 0x1F);
            op.d1l = @truncate((o1 >> 16) & 0x0F);
            op.rr = @truncate((o1 >> 24) & 0x0F);
            op.phase = readLe32(&state_buf, aoff) & 0x00FF_FFFF;
            aoff += 4;
            const o3 = readLe32(&state_buf, aoff);
            aoff += 4;
            op.env = @min(@as(u16, @truncate(o3 & 0xFFFF)), 1023);
            op.env_state = @truncate((o3 >> 16) & 0x07);
            op.env_cnt = @truncate((o3 >> 24) & 0xFF);
            op.out1 = @bitCast(readLe32(&state_buf, aoff));
            aoff += 4;
            op.out2 = @bitCast(readLe32(&state_buf, aoff));
            aoff += 4;
        }
    }

    // Restore Extended Z80 Co-Processor State
    const z0 = readLe32(&state_buf, aoff);
    aoff += 4;
    z80_a = @truncate(z0);
    z80_f = @truncate(z0 >> 8);
    z80_b = @truncate(z0 >> 16);
    z80_c = @truncate(z0 >> 24);
    const z1 = readLe32(&state_buf, aoff);
    aoff += 4;
    z80_d = @truncate(z1);
    z80_e = @truncate(z1 >> 8);
    z80_h = @truncate(z1 >> 16);
    z80_l = @truncate(z1 >> 24);
    const z2 = readLe32(&state_buf, aoff);
    aoff += 4;
    z80_a2 = @truncate(z2);
    z80_f2 = @truncate(z2 >> 8);
    z80_b2 = @truncate(z2 >> 16);
    z80_c2 = @truncate(z2 >> 24);
    const z3 = readLe32(&state_buf, aoff);
    aoff += 4;
    z80_d2 = @truncate(z3);
    z80_e2 = @truncate(z3 >> 8);
    z80_h2 = @truncate(z3 >> 16);
    z80_l2 = @truncate(z3 >> 24);
    const z4 = readLe32(&state_buf, aoff);
    aoff += 4;
    z80_ix = @truncate(z4);
    z80_iy = @truncate(z4 >> 16);
    const z5 = readLe32(&state_buf, aoff);
    aoff += 4;
    z80_sp = @truncate(z5);
    z80_pc = @truncate(z5 >> 16);
    const z6 = readLe32(&state_buf, aoff);
    aoff += 4;
    z80_i = @truncate(z6);
    z80_r = @truncate(z6 >> 8);
    z80_im = @min(@as(u8, @truncate(z6 >> 16)), 2);
    z80_reset_reg = @truncate((z6 >> 24) & 1);
    const z7 = readLe32(&state_buf, aoff);
    aoff += 4;
    z80_iff1 = (z7 & 1) != 0;
    z80_iff2 = (z7 & 2) != 0;
    z80_halted = (z7 & 4) != 0;
    z80_ei_delay = (z7 & 8) != 0;
    z80_irq_pending = (z7 & 16) != 0;
    z80_bank = @truncate((z7 >> 16) & 0x1FF);
    z80_cyc_accum = @bitCast(readLe32(&state_buf, aoff));

    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;

    renderFrame();
    return 0;
}

// ---------- Pointer / Length / Telemetry / Debug Getters ----------

export fn genesis_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba);
}
export fn genesis_get_fb_len() u32 {
    return @intCast(FB_LEN);
}
export fn genesis_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}
export fn genesis_get_rom_cap() u32 {
    return @intCast(ROM_CAP);
}
export fn genesis_get_ram_ptr() u32 {
    return @intFromPtr(&ram);
}
export fn genesis_get_ram_len() u32 {
    return @intCast(RAM_LEN);
}
export fn genesis_get_vram_ptr() u32 {
    return @intFromPtr(&vram);
}
export fn genesis_get_vram_len() u32 {
    return @intCast(VRAM_LEN);
}
export fn genesis_get_cram_ptr() u32 {
    return @intFromPtr(&cram);
}
export fn genesis_get_cram_len() u32 {
    return @intCast(CRAM_LEN);
}
export fn genesis_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}
export fn genesis_get_state_len() u32 {
    return @intCast(STATE_LEN);
}

export fn genesis_get_pc() u32 {
    return pc;
}
export fn genesis_get_sp() u32 {
    return a_regs[7];
}
export fn genesis_get_sr() u32 {
    return @as(u32, sr);
}
export fn genesis_get_dreg(idx: u32) u32 {
    if (idx >= 8) return 0;
    return d_regs[@intCast(idx)];
}
export fn genesis_get_areg(idx: u32) u32 {
    if (idx >= 8) return 0;
    return a_regs[@intCast(idx)];
}
export fn genesis_read_byte(addr: u32) u32 {
    return @as(u32, readBus8(addr));
}

export fn genesis_get_cycles() u32 {
    return @truncate(cycles & 0xFFFFFFFF);
}
export fn genesis_get_cycles_hi() u32 {
    return @truncate(cycles >> 32);
}
export fn genesis_get_frame_count() u32 {
    return frame_count;
}
export fn genesis_get_scanline() u32 {
    return scanline;
}
export fn genesis_get_halted() u32 {
    return @intFromBool(halted);
}
export fn genesis_get_last_error() u32 {
    return last_error;
}
export fn genesis_get_fuel_used() u32 {
    return fuel_used;
}
export fn genesis_get_budget_misses() u32 {
    return budget_misses;
}
export fn genesis_get_frame_dirty() u32 {
    return @intFromBool(frame_dirty);
}
export fn genesis_get_audio_ptr() u32 {
    return @intFromPtr(&audio_pcm);
}
export fn genesis_get_audio_len() u32 {
    return audio_frames_ready;
}
export fn genesis_get_audio_sample_rate() u32 {
    return AUDIO_SAMPLE_RATE;
}
