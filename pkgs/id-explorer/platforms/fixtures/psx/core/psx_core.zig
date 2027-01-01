// Clean-room Sony PlayStation (PSX) MIPS R3000A + GPU GP0/GP1 + GTE (COP2) +
// DMA Controller + CD-ROM HLE + 24-Voice SPU ADPCM core in Zig 0.16.0
// targeting import-free wasm32-freestanding.
//
// Zero Sony BIOS bytes, zero external imports, zero heap allocation.
// Executes genuine little-endian MIPS I (R3000A) machine code from 2 MiB main RAM
// loaded via standard 2048-byte "PS-X EXE" headers.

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
const CDROM_SECTOR_SIZE: u32 = 2048;
const EXTRA_STATE_SIZE: u32 = 1024 + CDROM_SECTOR_SIZE; // GTE + DMA + GPU extra + CDROM

const STATE_MAGIC: u32 = 0x50535831; // "PSX1"
const STATE_VERSION: u32 = 2;
const STATE_HEADER_SIZE: u32 = 512;
const STATE_LEN: u32 = STATE_HEADER_SIZE + RAM_SIZE + SCRATCHPAD_SIZE + VRAM_SIZE + SPU_STATE_SIZE + SPU_RAM_SIZE + EXTRA_STATE_SIZE;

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

// GTE (COP2) state: 32 data regs + 32 control regs
var gte_d: [32]u32 = [_]u32{0} ** 32;
var gte_c: [32]u32 = [_]u32{0} ** 32;

// DMA Controller (7 channels: 0=MDECin, 1=MDECout, 2=GPU, 3=CDROM, 4=SPU, 5=PIO, 6=OTC)
const DmaChannel = struct {
    madr: u32 = 0,
    bcr: u32 = 0,
    chcr: u32 = 0,
};
var dma_ch: [7]DmaChannel = [_]DmaChannel{.{}} ** 7;
var dma_dpcr: u32 = 0x0F65_FB21; // BIOS-initialized master enable for Ch2/Ch3/Ch4/Ch6
var dma_dicr: u32 = 0;

// CD-ROM Controller state (0x1F801800..0x1F801803)
var cd_index: u8 = 0;
var cd_stat: u8 = 0x02; // Motor on
var cd_mode: u8 = 0;
var cd_request: u8 = 0;
var cd_int_enable: u8 = 0;
var cd_int_flag: u8 = 0;
var cd_pending_int: u8 = 0;
var cd_loc_m: u8 = 0;
var cd_loc_s: u8 = 2;
var cd_loc_f: u8 = 0;
var cd_param_fifo: [16]u8 = [_]u8{0} ** 16;
var cd_param_len: u8 = 0;
var cd_resp_fifo: [16]u8 = [_]u8{0} ** 16;
var cd_resp_pos: u8 = 0;
var cd_resp_len: u8 = 0;
var cd_pend_resp: [16]u8 = [_]u8{0} ** 16;
var cd_pend_resp_len: u8 = 0;
var cd_data_buf: [CDROM_SECTOR_SIZE]u8 align(4) = [_]u8{0} ** CDROM_SECTOR_SIZE;
var cd_data_pos: u32 = 0;
var cd_data_len: u32 = 0;
var cd_data_ready: bool = false;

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
// gp0_mode: 0=cmd, 1=cpu->vram, 2=vram->cpu, 3=mono polyline, 4=gouraud polyline
var gp0_mode: u32 = 0;
var gp0_tx_x: u32 = 0;
var gp0_tx_y: u32 = 0;
var gp0_tx_w: u32 = 0;
var gp0_tx_h: u32 = 0;
var gp0_tx_cur_x: u32 = 0;
var gp0_tx_cur_y: u32 = 0;
var gp0_tx_rem_halfwords: u32 = 0;

var gp0_rx_x: u32 = 0;
var gp0_rx_y: u32 = 0;
var gp0_rx_w: u32 = 0;
var gp0_rx_h: u32 = 0;
var gp0_rx_cur_x: u32 = 0;
var gp0_rx_cur_y: u32 = 0;
var gp0_rx_rem_halfwords: u32 = 0;

var gp0_poly_cmd: u32 = 0;
var gp0_poly_prev_xy: u32 = 0;
var gp0_poly_prev_color: u32 = 0;
var gp0_poly_next_color: u32 = 0;
var gp0_poly_has_prev: u32 = 0;
var gp0_poly_expect_color: u32 = 0;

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
var gpu_texpage: u32 = 0;
var gpu_texwin: u32 = 0;
var gpu_mask_set: u32 = 0;
var gpu_mask_check: u32 = 0;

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
    env_phase: u8 = 0,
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

inline fn readVramRaw(x: u32, y: u32) u16 {
    const px = x & 0x3FF;
    const py = y & 0x1FF;
    return readLe16Slice(&vram, (py * VRAM_W + px) * 2);
}

inline fn writeVramRaw(x: u32, y: u32, color555: u16) void {
    const px = x & 0x3FF;
    const py = y & 0x1FF;
    writeLe16Slice(&vram, (py * VRAM_W + px) * 2, color555);
}

inline fn writeVramPixelMasked(x: i32, y: i32, r5_in: i32, g5_in: i32, b5_in: i32, stp_bit: bool, semi_trans: bool, semi_mode: u32) void {
    if (x < gpu_draw_x1 or x > gpu_draw_x2 or y < gpu_draw_y1 or y > gpu_draw_y2) return;
    if (x < 0 or y < 0 or x >= @as(i32, @intCast(VRAM_W)) or y >= @as(i32, @intCast(VRAM_H))) return;
    const ux: u32 = @intCast(x);
    const uy: u32 = @intCast(y);
    const off: u32 = (uy * VRAM_W + ux) * 2;
    const dst = readLe16Slice(&vram, off);
    if (gpu_mask_check != 0 and (dst & 0x8000) != 0) return;

    var fr: i32 = @max(0, @min(31, r5_in));
    var fg: i32 = @max(0, @min(31, g5_in));
    var fb: i32 = @max(0, @min(31, b5_in));

    if (semi_trans) {
        const br: i32 = @intCast(dst & 0x1F);
        const bg: i32 = @intCast((dst >> 5) & 0x1F);
        const bb: i32 = @intCast((dst >> 10) & 0x1F);
        switch (semi_mode & 3) {
            0 => { // 0.5*B + 0.5*F
                fr = (br + fr) >> 1;
                fg = (bg + fg) >> 1;
                fb = (bb + fb) >> 1;
            },
            1 => { // B + F
                fr = @min(31, br + fr);
                fg = @min(31, bg + fg);
                fb = @min(31, bb + fb);
            },
            2 => { // B - F
                fr = @max(0, br - fr);
                fg = @max(0, bg - fg);
                fb = @max(0, bb - fb);
            },
            else => { // B + 0.25*F
                fr = @min(31, br + (fr >> 2));
                fg = @min(31, bg + (fg >> 2));
                fb = @min(31, bb + (fb >> 2));
            },
        }
    }

    const mask_bit: u16 = if (gpu_mask_set != 0 or stp_bit) 0x8000 else 0;
    const out555: u16 = mask_bit | (@as(u16, @intCast(fb)) << 10) | (@as(u16, @intCast(fg)) << 5) | @as(u16, @intCast(fr));
    writeLe16Slice(&vram, off, out555);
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
    gp0_rx_x = 0;
    gp0_rx_y = 0;
    gp0_rx_w = 0;
    gp0_rx_h = 0;
    gp0_rx_cur_x = 0;
    gp0_rx_cur_y = 0;
    gp0_rx_rem_halfwords = 0;
    gp0_poly_cmd = 0;
    gp0_poly_prev_xy = 0;
    gp0_poly_prev_color = 0;
    gp0_poly_next_color = 0;
    gp0_poly_has_prev = 0;
    gp0_poly_expect_color = 0;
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
    gpu_texpage = 0;
    gpu_texwin = 0;
    gpu_mask_set = 0;
    gpu_mask_check = 0;
}

// ---------- GPU Texture Sampling & Primitives ----------

fn gpuSampleTexel(u_in: i32, v_in: i32, clut_word: u16, texpage_val: u32) u16 {
    const mask_x: u32 = (gpu_texwin & 0x1F) * 8;
    const mask_y: u32 = ((gpu_texwin >> 5) & 0x1F) * 8;
    const off_x: u32 = ((gpu_texwin >> 10) & 0x1F) * 8;
    const off_y: u32 = ((gpu_texwin >> 15) & 0x1F) * 8;

    const u_raw: u32 = @intCast(u_in & 0xFF);
    const v_raw: u32 = @intCast(v_in & 0xFF);
    const u: u32 = (u_raw & ~mask_x) | (off_x & mask_x);
    const v: u32 = (v_raw & ~mask_y) | (off_y & mask_y);

    const page_x: u32 = (texpage_val & 0x0F) * 64;
    const page_y: u32 = ((texpage_val >> 4) & 0x01) * 256;
    const depth: u32 = (texpage_val >> 7) & 0x03;

    const clut_x: u32 = (@as(u32, clut_word) & 0x3F) * 16;
    const clut_y: u32 = (@as(u32, clut_word) >> 6) & 0x1FF;

    return switch (depth) {
        0 => blk: { // 4bpp CLUT
            const hw = readVramRaw(page_x + (u >> 2), page_y + v);
            const shift: u4 = @intCast((u & 3) * 4);
            const idx: u32 = (hw >> shift) & 0x0F;
            break :blk readVramRaw(clut_x + idx, clut_y);
        },
        1 => blk: { // 8bpp CLUT
            const hw = readVramRaw(page_x + (u >> 1), page_y + v);
            const shift: u4 = @intCast((u & 1) * 8);
            const idx: u32 = (hw >> shift) & 0xFF;
            break :blk readVramRaw(clut_x + idx, clut_y);
        },
        else => readVramRaw(page_x + u, page_y + v), // 15bpp direct
    };
}

inline fn emitTexturedPixel(x: i32, y: i32, texel: u16, sr: i32, sg: i32, sb: i32, raw_tex: bool, semi_trans: bool, semi_mode: u32) void {
    if (texel == 0x0000) return; // Transparent texel skip
    const tr5: i32 = @intCast(texel & 0x1F);
    const tg5: i32 = @intCast((texel >> 5) & 0x1F);
    const tb5: i32 = @intCast((texel >> 10) & 0x1F);
    const stp = (texel & 0x8000) != 0;

    var r5 = tr5;
    var g5 = tg5;
    var b5 = tb5;
    if (!raw_tex) {
        // PSX texture modulation: (tex5 * shade8) >> 7 (0x80 = 1.0x)
        r5 = @min(31, (tr5 * sr) >> 7);
        g5 = @min(31, (tg5 * sg) >> 7);
        b5 = @min(31, (tb5 * sb) >> 7);
    }
    writeVramPixelMasked(x, y, r5, g5, b5, stp, semi_trans and stp, semi_mode);
}

fn gpuFillRect(color_word: u32, xy_word: u32, wh_word: u32) void {
    const color555 = rgb24ToBgr555(color_word);
    const x0: u32 = xy_word & 0x3F0;
    const y0: u32 = (xy_word >> 16) & 0x1FF;
    const w: u32 = ((wh_word & 0x3FF) + 0x0F) & ~@as(u32, 0x0F);
    const h: u32 = (wh_word >> 16) & 0x1FF;
    // Also support exact x0/w when unaligned if w == 0 fallback
    const exact_x0: u32 = xy_word & 0x3FF;
    const exact_w: u32 = wh_word & 0x3FF;
    const use_x0 = if ((xy_word & 0xF) == 0) x0 else exact_x0;
    const use_w = if ((wh_word & 0xF) == 0) w else exact_w;
    var dy: u32 = 0;
    while (dy < h) : (dy += 1) {
        const py: u32 = (y0 + dy) & 0x1FF;
        var dx: u32 = 0;
        while (dx < use_w) : (dx += 1) {
            const px: u32 = (use_x0 + dx) & 0x3FF;
            writeLe16Slice(&vram, (py * VRAM_W + px) * 2, color555);
        }
    }
}

fn gpuDrawFlatRect(color_word: u32, xy_word: u32, w: i32, h: i32, semi_trans: bool) void {
    const r5: i32 = @intCast((color_word >> 3) & 0x1F);
    const g5: i32 = @intCast((color_word >> 11) & 0x1F);
    const b5: i32 = @intCast((color_word >> 19) & 0x1F);
    const x0: i32 = signExtend11(xy_word & 0x7FF) + gpu_draw_off_x;
    const y0: i32 = signExtend11((xy_word >> 16) & 0x7FF) + gpu_draw_off_y;
    const min_x: i32 = @max(x0, gpu_draw_x1);
    const min_y: i32 = @max(y0, gpu_draw_y1);
    const max_x: i32 = @min(x0 + w - 1, gpu_draw_x2);
    const max_y: i32 = @min(y0 + h - 1, gpu_draw_y2);
    if (min_x > max_x or min_y > max_y) return;
    const semi_mode = (gpu_texpage >> 5) & 3;
    var y: i32 = min_y;
    while (y <= max_y) : (y += 1) {
        var x: i32 = min_x;
        while (x <= max_x) : (x += 1) {
            writeVramPixelMasked(x, y, r5, g5, b5, false, semi_trans, semi_mode);
        }
    }
}

fn gpuDrawTexRect(color_word: u32, xy_word: u32, uv_clut_word: u32, w: i32, h: i32, raw_tex: bool, semi_trans: bool) void {
    const sr: i32 = @intCast(color_word & 0xFF);
    const sg: i32 = @intCast((color_word >> 8) & 0xFF);
    const sb: i32 = @intCast((color_word >> 16) & 0xFF);
    const x0: i32 = signExtend11(xy_word & 0x7FF) + gpu_draw_off_x;
    const y0: i32 = signExtend11((xy_word >> 16) & 0x7FF) + gpu_draw_off_y;
    const tu0: i32 = @intCast(uv_clut_word & 0xFF);
    const tv0: i32 = @intCast((uv_clut_word >> 8) & 0xFF);
    const clut: u16 = @truncate(uv_clut_word >> 16);

    const min_x: i32 = @max(x0, gpu_draw_x1);
    const min_y: i32 = @max(y0, gpu_draw_y1);
    const max_x: i32 = @min(x0 + w - 1, gpu_draw_x2);
    const max_y: i32 = @min(y0 + h - 1, gpu_draw_y2);
    if (min_x > max_x or min_y > max_y) return;

    const semi_mode = (gpu_texpage >> 5) & 3;
    var y: i32 = min_y;
    while (y <= max_y) : (y += 1) {
        const v = tv0 + (y - y0);
        var x: i32 = min_x;
        while (x <= max_x) : (x += 1) {
            const u = tu0 + (x - x0);
            const texel = gpuSampleTexel(u, v, clut, gpu_texpage);
            emitTexturedPixel(x, y, texel, sr, sg, sb, raw_tex, semi_trans, semi_mode);
        }
    }
}

const GpuVertex = struct {
    x: i32,
    y: i32,
    r: i32,
    g: i32,
    b: i32,
    u: i32,
    v: i32,
};

inline fn edgeFn(ax: i32, ay: i32, bx: i32, by: i32, cx: i32, cy: i32) i64 {
    return @as(i64, cx - ax) * @as(i64, by - ay) - @as(i64, cy - ay) * @as(i64, bx - ax);
}

inline fn isTopLeftEdge(ax: i32, ay: i32, bx: i32, by: i32) bool {
    return (by > ay) or (by == ay and bx < ax);
}

fn gpuDrawTriGeneral(
    v0_in: GpuVertex,
    v1_in: GpuVertex,
    v2_in: GpuVertex,
    gouraud: bool,
    textured: bool,
    raw_tex: bool,
    semi_trans: bool,
    clut: u16,
    texpage_val: u32,
) void {
    const v0 = v0_in;
    var v1 = v1_in;
    var v2 = v2_in;

    var area = edgeFn(v0.x, v0.y, v1.x, v1.y, v2.x, v2.y);
    if (area == 0) return;
    if (area < 0) {
        const tmp = v1;
        v1 = v2;
        v2 = tmp;
        area = -area;
    }

    const min_x = @max(@min(v0.x, @min(v1.x, v2.x)), gpu_draw_x1);
    const max_x = @min(@max(v0.x, @max(v1.x, v2.x)), gpu_draw_x2);
    const min_y = @max(@min(v0.y, @min(v1.y, v2.y)), gpu_draw_y1);
    const max_y = @min(@max(v0.y, @max(v1.y, v2.y)), gpu_draw_y2);
    if (min_x > max_x or min_y > max_y) return;

    const bias0: i64 = if (isTopLeftEdge(v1.x, v1.y, v2.x, v2.y)) 0 else -1;
    const bias1: i64 = if (isTopLeftEdge(v2.x, v2.y, v0.x, v0.y)) 0 else -1;
    const bias2: i64 = if (isTopLeftEdge(v0.x, v0.y, v1.x, v1.y)) 0 else -1;
    const semi_mode = (texpage_val >> 5) & 3;

    var y: i32 = min_y;
    while (y <= max_y) : (y += 1) {
        var x: i32 = min_x;
        while (x <= max_x) : (x += 1) {
            const w0 = edgeFn(v1.x, v1.y, v2.x, v2.y, x, y);
            const w1 = edgeFn(v2.x, v2.y, v0.x, v0.y, x, y);
            const w2 = edgeFn(v0.x, v0.y, v1.x, v1.y, x, y);
            if (w0 + bias0 >= 0 and w1 + bias1 >= 0 and w2 + bias2 >= 0) {
                const sr: i32 = if (gouraud) @intCast(@divTrunc(w0 * v0.r + w1 * v1.r + w2 * v2.r, area)) else v0.r;
                const sg: i32 = if (gouraud) @intCast(@divTrunc(w0 * v0.g + w1 * v1.g + w2 * v2.g, area)) else v0.g;
                const sb: i32 = if (gouraud) @intCast(@divTrunc(w0 * v0.b + w1 * v1.b + w2 * v2.b, area)) else v0.b;

                if (textured) {
                    const u: i32 = @intCast(@divTrunc(w0 * v0.u + w1 * v1.u + w2 * v2.u, area));
                    const v: i32 = @intCast(@divTrunc(w0 * v0.v + w1 * v1.v + w2 * v2.v, area));
                    const texel = gpuSampleTexel(u, v, clut, texpage_val);
                    emitTexturedPixel(x, y, texel, sr, sg, sb, raw_tex, semi_trans, semi_mode);
                } else {
                    writeVramPixelMasked(x, y, sr >> 3, sg >> 3, sb >> 3, false, semi_trans, semi_mode);
                }
            }
        }
    }
}

fn gpuDrawLine(c0: u32, xy0: u32, c1: u32, xy1: u32, gouraud: bool, semi_trans: bool) void {
    var x0: i32 = signExtend11(xy0 & 0x7FF) + gpu_draw_off_x;
    var y0: i32 = signExtend11((xy0 >> 16) & 0x7FF) + gpu_draw_off_y;
    const x1: i32 = signExtend11(xy1 & 0x7FF) + gpu_draw_off_x;
    const y1: i32 = signExtend11((xy1 >> 16) & 0x7FF) + gpu_draw_off_y;

    const r0: i32 = @intCast(c0 & 0xFF);
    const g0: i32 = @intCast((c0 >> 8) & 0xFF);
    const b0: i32 = @intCast((c0 >> 16) & 0xFF);
    const r1: i32 = @intCast(c1 & 0xFF);
    const g1: i32 = @intCast((c1 >> 8) & 0xFF);
    const b1: i32 = @intCast((c1 >> 16) & 0xFF);

    const dx_abs: i32 = if (x1 >= x0) x1 - x0 else x0 - x1;
    const dy_abs: i32 = if (y1 >= y0) y1 - y0 else y0 - y1;
    if (dx_abs >= 1024 or dy_abs >= 512) return;
    const sx: i32 = if (x0 < x1) 1 else -1;
    const sy: i32 = if (y0 < y1) 1 else -1;
    const steps: i32 = @max(dx_abs, dy_abs);
    var err: i32 = dx_abs - dy_abs;
    const semi_mode = (gpu_texpage >> 5) & 3;

    var step: i32 = 0;
    while (step <= steps) : (step += 1) {
        const cr: i32 = if (gouraud and steps > 0) r0 + @divTrunc((r1 - r0) * step, steps) else r0;
        const cg: i32 = if (gouraud and steps > 0) g0 + @divTrunc((g1 - g0) * step, steps) else g0;
        const cb: i32 = if (gouraud and steps > 0) b0 + @divTrunc((b1 - b0) * step, steps) else b0;
        writeVramPixelMasked(x0, y0, cr >> 3, cg >> 3, cb >> 3, false, semi_trans, semi_mode);
        if (x0 == x1 and y0 == y1) break;
        const e2 = err * 2;
        if (e2 > -dy_abs) {
            err -= dy_abs;
            x0 += sx;
        }
        if (e2 < dx_abs) {
            err += dx_abs;
            y0 += sy;
        }
    }
}

fn gpuVramBlit(src_xy: u32, dst_xy: u32, wh: u32) void {
    const sx: u32 = src_xy & 0x3FF;
    const sy: u32 = (src_xy >> 16) & 0x1FF;
    const dx: u32 = dst_xy & 0x3FF;
    const dy: u32 = (dst_xy >> 16) & 0x1FF;
    var w: u32 = wh & 0x3FF;
    var h: u32 = (wh >> 16) & 0x1FF;
    if (w == 0) w = 1024;
    if (h == 0) h = 512;

    const mask_or: u16 = if (gpu_mask_set != 0) 0x8000 else 0;
    var row_buf: [1024]u16 = [_]u16{0} ** 1024;
    const rev_y = (dy > sy) and (dy < sy + h);

    var r: u32 = 0;
    while (r < h) : (r += 1) {
        const y_idx = if (rev_y) (h - 1 - r) else r;
        const src_y = (sy + y_idx) & 0x1FF;
        const dst_y = (dy + y_idx) & 0x1FF;
        var c: u32 = 0;
        while (c < w) : (c += 1) {
            row_buf[c] = readVramRaw(sx + c, src_y);
        }
        c = 0;
        while (c < w) : (c += 1) {
            const dst_x = (dx + c) & 0x3FF;
            if (gpu_mask_check != 0 and (readVramRaw(dst_x, dst_y) & 0x8000) != 0) continue;
            writeVramRaw(dst_x, dst_y, row_buf[c] | mask_or);
        }
    }
}

inline fn makeVertex(color_word: u32, xy_word: u32, uv_word: u32) GpuVertex {
    return .{
        .x = signExtend11(xy_word & 0x7FF) + gpu_draw_off_x,
        .y = signExtend11((xy_word >> 16) & 0x7FF) + gpu_draw_off_y,
        .r = @intCast(color_word & 0xFF),
        .g = @intCast((color_word >> 8) & 0xFF),
        .b = @intCast((color_word >> 16) & 0xFF),
        .u = @intCast(uv_word & 0xFF),
        .v = @intCast((uv_word >> 8) & 0xFF),
    };
}

fn gpuExecuteGp0() void {
    const cmd: u8 = @truncate(gp0_buf[0] >> 24);
    const semi_trans = (cmd & 0x02) != 0;
    const raw_tex = (cmd & 0x01) != 0;

    switch (cmd) {
        0x00, 0x01 => {},
        0x02 => gpuFillRect(gp0_buf[0], gp0_buf[1], gp0_buf[2]),

        // Flat Triangles (0x20, 0x22)
        0x20, 0x22 => {
            const v0 = makeVertex(gp0_buf[0], gp0_buf[1], 0);
            const v1 = makeVertex(gp0_buf[0], gp0_buf[2], 0);
            const v2 = makeVertex(gp0_buf[0], gp0_buf[3], 0);
            gpuDrawTriGeneral(v0, v1, v2, false, false, false, semi_trans, 0, gpu_texpage);
        },
        // Textured Triangles (0x24..0x27)
        0x24...0x27 => {
            const clut: u16 = @truncate(gp0_buf[2] >> 16);
            const tpage: u32 = (gp0_buf[4] >> 16) & 0xFFFF;
            gpu_texpage = (gpu_texpage & ~@as(u32, 0x01FF)) | (tpage & 0x01FF);
            const v0 = makeVertex(gp0_buf[0], gp0_buf[1], gp0_buf[2]);
            const v1 = makeVertex(gp0_buf[0], gp0_buf[3], gp0_buf[4]);
            const v2 = makeVertex(gp0_buf[0], gp0_buf[5], gp0_buf[6]);
            gpuDrawTriGeneral(v0, v1, v2, false, true, raw_tex, semi_trans, clut, tpage);
        },
        // Flat Quads (0x28, 0x2A)
        0x28, 0x2A => {
            const v0 = makeVertex(gp0_buf[0], gp0_buf[1], 0);
            const v1 = makeVertex(gp0_buf[0], gp0_buf[2], 0);
            const v2 = makeVertex(gp0_buf[0], gp0_buf[3], 0);
            const v3 = makeVertex(gp0_buf[0], gp0_buf[4], 0);
            gpuDrawTriGeneral(v0, v1, v2, false, false, false, semi_trans, 0, gpu_texpage);
            gpuDrawTriGeneral(v1, v2, v3, false, false, false, semi_trans, 0, gpu_texpage);
        },
        // Textured Quads (0x2C..0x2F)
        0x2C...0x2F => {
            const clut: u16 = @truncate(gp0_buf[2] >> 16);
            const tpage: u32 = (gp0_buf[4] >> 16) & 0xFFFF;
            gpu_texpage = (gpu_texpage & ~@as(u32, 0x01FF)) | (tpage & 0x01FF);
            const v0 = makeVertex(gp0_buf[0], gp0_buf[1], gp0_buf[2]);
            const v1 = makeVertex(gp0_buf[0], gp0_buf[3], gp0_buf[4]);
            const v2 = makeVertex(gp0_buf[0], gp0_buf[5], gp0_buf[6]);
            const v3 = makeVertex(gp0_buf[0], gp0_buf[7], gp0_buf[8]);
            gpuDrawTriGeneral(v0, v1, v2, false, true, raw_tex, semi_trans, clut, tpage);
            gpuDrawTriGeneral(v1, v2, v3, false, true, raw_tex, semi_trans, clut, tpage);
        },
        // Gouraud Triangles (0x30, 0x32)
        0x30, 0x32 => {
            const v0 = makeVertex(gp0_buf[0], gp0_buf[1], 0);
            const v1 = makeVertex(gp0_buf[2], gp0_buf[3], 0);
            const v2 = makeVertex(gp0_buf[4], gp0_buf[5], 0);
            gpuDrawTriGeneral(v0, v1, v2, true, false, false, semi_trans, 0, gpu_texpage);
        },
        // Gouraud + Textured Triangles (0x34..0x37)
        0x34...0x37 => {
            const clut: u16 = @truncate(gp0_buf[2] >> 16);
            const tpage: u32 = (gp0_buf[5] >> 16) & 0xFFFF;
            gpu_texpage = (gpu_texpage & ~@as(u32, 0x01FF)) | (tpage & 0x01FF);
            const v0 = makeVertex(gp0_buf[0], gp0_buf[1], gp0_buf[2]);
            const v1 = makeVertex(gp0_buf[3], gp0_buf[4], gp0_buf[5]);
            const v2 = makeVertex(gp0_buf[6], gp0_buf[7], gp0_buf[8]);
            gpuDrawTriGeneral(v0, v1, v2, true, true, raw_tex, semi_trans, clut, tpage);
        },
        // Gouraud Quads (0x38, 0x3A)
        0x38, 0x3A => {
            const v0 = makeVertex(gp0_buf[0], gp0_buf[1], 0);
            const v1 = makeVertex(gp0_buf[2], gp0_buf[3], 0);
            const v2 = makeVertex(gp0_buf[4], gp0_buf[5], 0);
            const v3 = makeVertex(gp0_buf[6], gp0_buf[7], 0);
            gpuDrawTriGeneral(v0, v1, v2, true, false, false, semi_trans, 0, gpu_texpage);
            gpuDrawTriGeneral(v1, v2, v3, true, false, false, semi_trans, 0, gpu_texpage);
        },
        // Gouraud + Textured Quads (0x3C..0x3F)
        0x3C...0x3F => {
            const clut: u16 = @truncate(gp0_buf[2] >> 16);
            const tpage: u32 = (gp0_buf[5] >> 16) & 0xFFFF;
            gpu_texpage = (gpu_texpage & ~@as(u32, 0x01FF)) | (tpage & 0x01FF);
            const v0 = makeVertex(gp0_buf[0], gp0_buf[1], gp0_buf[2]);
            const v1 = makeVertex(gp0_buf[3], gp0_buf[4], gp0_buf[5]);
            const v2 = makeVertex(gp0_buf[6], gp0_buf[7], gp0_buf[8]);
            const v3 = makeVertex(gp0_buf[9], gp0_buf[10], gp0_buf[11]);
            gpuDrawTriGeneral(v0, v1, v2, true, true, raw_tex, semi_trans, clut, tpage);
            gpuDrawTriGeneral(v1, v2, v3, true, true, raw_tex, semi_trans, clut, tpage);
        },

        // Monochrome Line (0x40, 0x42)
        0x40, 0x42 => gpuDrawLine(gp0_buf[0], gp0_buf[1], gp0_buf[0], gp0_buf[2], false, semi_trans),
        // Gouraud Line (0x50, 0x52)
        0x50, 0x52 => gpuDrawLine(gp0_buf[0], gp0_buf[1], gp0_buf[2], gp0_buf[3], true, semi_trans),

        // Flat / Textured Rectangles & Sprites
        0x60, 0x62 => {
            const w: i32 = @intCast(gp0_buf[2] & 0x3FF);
            const h: i32 = @intCast((gp0_buf[2] >> 16) & 0x1FF);
            gpuDrawFlatRect(gp0_buf[0], gp0_buf[1], w, h, semi_trans);
        },
        0x64...0x67 => {
            const w: i32 = @intCast(gp0_buf[3] & 0x3FF);
            const h: i32 = @intCast((gp0_buf[3] >> 16) & 0x1FF);
            gpuDrawTexRect(gp0_buf[0], gp0_buf[1], gp0_buf[2], w, h, raw_tex, semi_trans);
        },
        0x68, 0x6A => gpuDrawFlatRect(gp0_buf[0], gp0_buf[1], 1, 1, semi_trans),
        0x70, 0x72 => gpuDrawFlatRect(gp0_buf[0], gp0_buf[1], 8, 8, semi_trans),
        0x74...0x77 => gpuDrawTexRect(gp0_buf[0], gp0_buf[1], gp0_buf[2], 8, 8, raw_tex, semi_trans),
        0x78, 0x7A => gpuDrawFlatRect(gp0_buf[0], gp0_buf[1], 16, 16, semi_trans),
        0x7C...0x7F => gpuDrawTexRect(gp0_buf[0], gp0_buf[1], gp0_buf[2], 16, 16, raw_tex, semi_trans),

        // VRAM -> VRAM Blit (0x80)
        0x80 => gpuVramBlit(gp0_buf[1], gp0_buf[2], gp0_buf[3]),

        // CPU -> VRAM Copy (0xA0)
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
            if (gp0_tx_rem_halfwords > 0) gp0_mode = 1;
        },

        // VRAM -> CPU Copy (0xC0)
        0xC0 => {
            gp0_rx_x = gp0_buf[1] & 0x3FF;
            gp0_rx_y = (gp0_buf[1] >> 16) & 0x1FF;
            gp0_rx_w = gp0_buf[2] & 0x3FF;
            gp0_rx_h = (gp0_buf[2] >> 16) & 0x1FF;
            if (gp0_rx_w == 0) gp0_rx_w = 1024;
            if (gp0_rx_h == 0) gp0_rx_h = 512;
            gp0_rx_cur_x = 0;
            gp0_rx_cur_y = 0;
            gp0_rx_rem_halfwords = gp0_rx_w * gp0_rx_h;
            if (gp0_rx_rem_halfwords > 0) gp0_mode = 2;
        },

        // Drawing Environment Settings
        0xE1 => gpu_texpage = gp0_buf[0] & 0x0000_3FFF,
        0xE2 => gpu_texwin = gp0_buf[0] & 0x000F_FFFF,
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
        0xE6 => {
            gpu_mask_set = gp0_buf[0] & 1;
            gpu_mask_check = (gp0_buf[0] >> 1) & 1;
        },
        else => {},
    }
}

fn gpuReadData() u32 {
    if (gp0_mode == 2 and gp0_rx_rem_halfwords > 0) {
        var lo16: u16 = 0;
        var hi16: u16 = 0;
        var i: u32 = 0;
        while (i < 2 and gp0_rx_rem_halfwords > 0) : (i += 1) {
            const hw = readVramRaw(gp0_rx_x + gp0_rx_cur_x, gp0_rx_y + gp0_rx_cur_y);
            if (i == 0) lo16 = hw else hi16 = hw;
            gp0_rx_cur_x += 1;
            if (gp0_rx_cur_x >= gp0_rx_w) {
                gp0_rx_cur_x = 0;
                gp0_rx_cur_y += 1;
            }
            gp0_rx_rem_halfwords -= 1;
        }
        if (gp0_rx_rem_halfwords == 0) {
            gp0_mode = 0;
        }
        gpu_read_latch = @as(u32, lo16) | (@as(u32, hi16) << 16);
        return gpu_read_latch;
    }
    return gpu_read_latch;
}

fn gpuWriteGp0(word: u32) void {
    if (gp0_mode == 1) {
        const mask_or: u16 = if (gpu_mask_set != 0) 0x8000 else 0;
        var i: u32 = 0;
        while (i < 2 and gp0_tx_rem_halfwords > 0) : (i += 1) {
            const hw: u16 = if (i == 0) @truncate(word) else @truncate(word >> 16);
            const px: u32 = (gp0_tx_x + gp0_tx_cur_x) & 0x3FF;
            const py: u32 = (gp0_tx_y + gp0_tx_cur_y) & 0x1FF;
            if (gpu_mask_check == 0 or (readVramRaw(px, py) & 0x8000) == 0) {
                writeVramRaw(px, py, hw | mask_or);
            }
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

    if (gp0_mode == 3) {
        // Monochrome polyline vertex stream
        if ((word & 0xF000_F000) == 0x5000_5000) {
            gp0_mode = 0;
            return;
        }
        if (gp0_poly_has_prev != 0) {
            const semi_trans = (gp0_poly_cmd & 0x02) != 0;
            gpuDrawLine(gp0_poly_prev_color, gp0_poly_prev_xy, gp0_poly_prev_color, word, false, semi_trans);
        }
        gp0_poly_prev_xy = word;
        gp0_poly_has_prev = 1;
        return;
    }

    if (gp0_mode == 4) {
        // Gouraud polyline stream: V0, C1, V1, C2, V2, ... terminated by 0x5xxx5xxx
        if (gp0_poly_expect_color != 0) {
            if ((word & 0xF000_F000) == 0x5000_5000) {
                gp0_mode = 0;
                return;
            }
            gp0_poly_next_color = word;
            gp0_poly_expect_color = 0;
        } else {
            if (gp0_poly_has_prev != 0) {
                const semi_trans = (gp0_poly_cmd & 0x02) != 0;
                gpuDrawLine(gp0_poly_prev_color, gp0_poly_prev_xy, gp0_poly_next_color, word, true, semi_trans);
                gp0_poly_prev_color = gp0_poly_next_color;
            }
            gp0_poly_prev_xy = word;
            gp0_poly_has_prev = 1;
            gp0_poly_expect_color = 1;
        }
        return;
    }

    if (gp0_len == 0) {
        const cmd: u8 = @truncate(word >> 24);
        if (cmd == 0x48 or cmd == 0x4A) {
            gp0_mode = 3;
            gp0_poly_cmd = cmd;
            gp0_poly_prev_color = word;
            gp0_poly_has_prev = 0;
            return;
        }
        if (cmd == 0x58 or cmd == 0x5A) {
            gp0_mode = 4;
            gp0_poly_cmd = cmd;
            gp0_poly_prev_color = word;
            gp0_poly_next_color = word;
            gp0_poly_has_prev = 0;
            gp0_poly_expect_color = 0;
            return;
        }
        gp0_expected = switch (cmd) {
            0x02, 0x40, 0x42, 0x60, 0x62, 0x74...0x77, 0x7C...0x7F, 0xA0, 0xC0 => 3,
            0x20, 0x22, 0x50, 0x52, 0x64...0x67, 0x80 => 4,
            0x28, 0x2A => 5,
            0x30, 0x32 => 6,
            0x24...0x27 => 7,
            0x38, 0x3A => 8,
            0x2C...0x2F, 0x34...0x37 => 9,
            0x3C...0x3F => 12,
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
            gp0_rx_rem_halfwords = 0;
        },
        0x03 => gpu_display_disabled = word & 1,
        0x05 => {
            gpu_disp_x = word & 0x3FF;
            gpu_disp_y = (word >> 10) & 0x1FF;
        },
        0x10 => {
            // Get GPU Info
            switch (word & 0x07) {
                2 => gpu_read_latch = gpu_texwin,
                3 => gpu_read_latch = (@as(u32, @intCast(gpu_draw_y1 & 0x1FF)) << 10) | @as(u32, @intCast(gpu_draw_x1 & 0x3FF)),
                4 => gpu_read_latch = (@as(u32, @intCast(gpu_draw_y2 & 0x1FF)) << 10) | @as(u32, @intCast(gpu_draw_x2 & 0x3FF)),
                5 => gpu_read_latch = (@as(u32, @intCast(gpu_draw_off_y & 0x7FF)) << 11) | @as(u32, @intCast(gpu_draw_off_x & 0x7FF)),
                7 => gpu_read_latch = 2, // GPU type 2
                else => {},
            }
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

// ---------- GTE (Geometry Transformation Engine — COP2) ----------

fn gteReset() void {
    @memset(&gte_d, 0);
    @memset(&gte_c, 0);
}

inline fn gteI16Lo(w: u32) i32 {
    return @as(i32, @as(i16, @bitCast(@as(u16, @truncate(w)))));
}

inline fn gteI16Hi(w: u32) i32 {
    return @as(i32, @as(i16, @bitCast(@as(u16, @truncate(w >> 16)))));
}

inline fn gteClampI64(v: i64, lo_lim: i64, hi_lim: i64, flag_bit: u5) i32 {
    if (v < lo_lim) {
        gte_c[31] |= (@as(u32, 1) << flag_bit);
        return @intCast(lo_lim);
    }
    if (v > hi_lim) {
        gte_c[31] |= (@as(u32, 1) << flag_bit);
        return @intCast(hi_lim);
    }
    return @intCast(v);
}

fn gteUpdateFlagSummary() void {
    gte_c[31] &= 0x7FFF_F000;
    if ((gte_c[31] & 0x7F87_E000) != 0) {
        gte_c[31] |= 0x8000_0000;
    }
}

fn gteSetMac123(idx: usize, val: i64, sf: u6) i64 {
    if (val > 0x7FF_FFFF_FFFF) {
        gte_c[31] |= (@as(u32, 1) << @as(u5, @intCast(31 - idx)));
    } else if (val < -0x800_0000_0000) {
        gte_c[31] |= (@as(u32, 1) << @as(u5, @intCast(28 - idx)));
    }
    const shifted: i64 = if (sf != 0) (val >> 12) else val;
    gte_d[24 + idx] = @bitCast(@as(i32, @truncate(shifted)));
    return shifted;
}

fn gteSetMac0(val: i64) i32 {
    if (val > 0x7FFF_FFFF) {
        gte_c[31] |= (1 << 16);
    } else if (val < -0x8000_0000) {
        gte_c[31] |= (1 << 15);
    }
    const res: i32 = @truncate(val);
    gte_d[24] = @bitCast(res);
    return res;
}

fn gteSetIr123(idx: usize, val: i64, lm: bool) i32 {
    const lo_lim: i64 = if (lm) 0 else -0x8000;
    const flag_bit: u5 = @intCast(25 - idx); // IR1=24, IR2=23, IR3=22
    const clamped = gteClampI64(val, lo_lim, 0x7FFF, flag_bit);
    gte_d[8 + idx] = @bitCast(clamped);
    return clamped;
}

fn gteSetIr0(val: i64) i32 {
    const clamped = gteClampI64(val, 0, 0x1000, 12);
    gte_d[8] = @bitCast(clamped);
    return clamped;
}

fn gtePushSz(val: i64) u16 {
    const clamped: u16 = @intCast(gteClampI64(val, 0, 0xFFFF, 18));
    gte_d[16] = gte_d[17];
    gte_d[17] = gte_d[18];
    gte_d[18] = gte_d[19];
    gte_d[19] = clamped;
    return clamped;
}

fn gtePushSxy(sx: i64, sy: i64) void {
    const cx = gteClampI64(sx, -1024, 1023, 14);
    const cy = gteClampI64(sy, -1024, 1023, 13);
    const packed_xy: u32 = (@as(u32, @as(u16, @bitCast(@as(i16, @intCast(cy))))) << 16) |
        @as(u32, @as(u16, @bitCast(@as(i16, @intCast(cx)))));
    gte_d[12] = gte_d[13];
    gte_d[13] = gte_d[14];
    gte_d[14] = packed_xy;
}

fn gtePushRgb(r_in: i64, g_in: i64, b_in: i64) void {
    const cr: u32 = @intCast(gteClampI64(r_in, 0, 0xFF, 21));
    const cg: u32 = @intCast(gteClampI64(g_in, 0, 0xFF, 20));
    const cb: u32 = @intCast(gteClampI64(b_in, 0, 0xFF, 19));
    const code: u32 = gte_d[6] & 0xFF00_0000;
    gte_d[20] = gte_d[21];
    gte_d[21] = gte_d[22];
    gte_d[22] = code | (cb << 16) | (cg << 8) | cr;
}

fn gteReadMatrix(mx: u32) [9]i64 {
    const base: usize = switch (mx) {
        0 => 0, // RT
        1 => 8, // LLM
        2 => 16, // LCM
        else => return [_]i64{0} ** 9,
    };
    return .{
        gteI16Lo(gte_c[base]),
        gteI16Hi(gte_c[base]),
        gteI16Lo(gte_c[base + 1]),
        gteI16Hi(gte_c[base + 1]),
        gteI16Lo(gte_c[base + 2]),
        gteI16Hi(gte_c[base + 2]),
        gteI16Lo(gte_c[base + 3]),
        gteI16Hi(gte_c[base + 3]),
        gteI16Lo(gte_c[base + 4]),
    };
}

fn gteReadVec(v_idx: u32) [3]i64 {
    return switch (v_idx) {
        0 => .{ gteI16Lo(gte_d[0]), gteI16Hi(gte_d[0]), gteI16Lo(gte_d[1]) },
        1 => .{ gteI16Lo(gte_d[2]), gteI16Hi(gte_d[2]), gteI16Lo(gte_d[3]) },
        2 => .{ gteI16Lo(gte_d[4]), gteI16Hi(gte_d[4]), gteI16Lo(gte_d[5]) },
        else => .{ gteI16Lo(gte_d[9]), gteI16Lo(gte_d[10]), gteI16Lo(gte_d[11]) },
    };
}

fn gteReadTrans(cv: u32) [3]i64 {
    const base: usize = switch (cv) {
        0 => 5, // TR
        1 => 13, // BK
        2 => 21, // FC
        else => return .{ 0, 0, 0 },
    };
    return .{
        @as(i64, @as(i32, @bitCast(gte_c[base]))) << 12,
        @as(i64, @as(i32, @bitCast(gte_c[base + 1]))) << 12,
        @as(i64, @as(i32, @bitCast(gte_c[base + 2]))) << 12,
    };
}

fn gteMulMatVec(mx: u32, v_idx: u32, cv: u32, sf: u6, lm: bool) void {
    const m = gteReadMatrix(mx);
    const v = gteReadVec(v_idx);
    const t = gteReadTrans(cv);
    const r1 = gteSetMac123(1, t[0] + m[0] * v[0] + m[1] * v[1] + m[2] * v[2], sf);
    const r2 = gteSetMac123(2, t[1] + m[3] * v[0] + m[4] * v[1] + m[5] * v[2], sf);
    const r3 = gteSetMac123(3, t[2] + m[6] * v[0] + m[7] * v[1] + m[8] * v[2], sf);
    _ = gteSetIr123(1, r1, lm);
    _ = gteSetIr123(2, r2, lm);
    _ = gteSetIr123(3, r3, lm);
}

fn gteRtpSingle(v_idx: u32, sf: u6, lm: bool, do_dq: bool) void {
    const m = gteReadMatrix(0);
    const v = gteReadVec(v_idx);
    const t = gteReadTrans(0);

    const raw1 = t[0] + m[0] * v[0] + m[1] * v[1] + m[2] * v[2];
    const raw2 = t[1] + m[3] * v[0] + m[4] * v[1] + m[5] * v[2];
    const raw3 = t[2] + m[6] * v[0] + m[7] * v[1] + m[8] * v[2];

    const m1 = gteSetMac123(1, raw1, sf);
    const m2 = gteSetMac123(2, raw2, sf);
    const m3 = gteSetMac123(3, raw3, sf);

    const ir1 = gteSetIr123(1, m1, lm);
    const ir2 = gteSetIr123(2, m2, lm);
    _ = gteSetIr123(3, m3, lm);

    const sz3 = gtePushSz(raw3 >> 12);

    const h: u64 = gte_c[26] & 0xFFFF;
    var h_over_sz: i64 = 0x1FFFF;
    if (sz3 <= (h >> 1)) {
        gte_c[31] |= (1 << 17); // Divide overflow
        h_over_sz = 0x1FFFF;
    } else {
        const q: u64 = ((h << 17) / @as(u64, sz3) + 1) >> 1;
        h_over_sz = @intCast(@min(q, 0x1FFFF));
    }

    const ofx: i64 = @as(i32, @bitCast(gte_c[24]));
    const ofy: i64 = @as(i32, @bitCast(gte_c[25]));
    const sx_fp = h_over_sz * @as(i64, ir1) + ofx;
    const sy_fp = h_over_sz * @as(i64, ir2) + ofy;
    _ = gteSetMac0(sx_fp);
    _ = gteSetMac0(sy_fp);
    gtePushSxy(sx_fp >> 16, sy_fp >> 16);

    if (do_dq) {
        const dqa: i64 = gteI16Lo(gte_c[27]);
        const dqb: i64 = @as(i32, @bitCast(gte_c[28]));
        const dq_val = h_over_sz * dqa + dqb;
        _ = gteSetMac0(dq_val);
        _ = gteSetIr0(dq_val >> 12);
    }
}

fn gteDepthCue(r_in: i64, g_in: i64, b_in: i64, sf: u6, lm: bool) void {
    const fc = gteReadTrans(2);
    const ir0: i64 = gteI16Lo(gte_d[8]);
    const dr = gteSetIr123(1, gteSetMac123(1, fc[0] - r_in, sf), false);
    const dg = gteSetIr123(2, gteSetMac123(2, fc[1] - g_in, sf), false);
    const db = gteSetIr123(3, gteSetMac123(3, fc[2] - b_in, sf), false);
    const m1 = gteSetMac123(1, r_in + ir0 * @as(i64, dr), sf);
    const m2 = gteSetMac123(2, g_in + ir0 * @as(i64, dg), sf);
    const m3 = gteSetMac123(3, b_in + ir0 * @as(i64, db), sf);
    _ = gteSetIr123(1, m1, lm);
    _ = gteSetIr123(2, m2, lm);
    _ = gteSetIr123(3, m3, lm);
    gtePushRgb(m1 >> 4, m2 >> 4, m3 >> 4);
}

fn gteNormalColorSingle(v_idx: u32, sf: u6, lm: bool, modulate_rgbc: bool, depth_cue: bool) void {
    // [IR1,IR2,IR3] = [LLM] * [V]
    gteMulMatVec(1, v_idx, 3, sf, lm);
    // [IR1,IR2,IR3] = [BK] + [LCM] * [IR]
    gteMulMatVec(2, 3, 1, sf, lm);

    if (!modulate_rgbc) {
        const m1: i64 = @as(i32, @bitCast(gte_d[25]));
        const m2: i64 = @as(i32, @bitCast(gte_d[26]));
        const m3: i64 = @as(i32, @bitCast(gte_d[27]));
        gtePushRgb(m1 >> 4, m2 >> 4, m3 >> 4);
        return;
    }

    const rr: i64 = @intCast(gte_d[6] & 0xFF);
    const gg: i64 = @intCast((gte_d[6] >> 8) & 0xFF);
    const bb: i64 = @intCast((gte_d[6] >> 16) & 0xFF);
    const r_prod = (rr * @as(i64, gteI16Lo(gte_d[9]))) << 4;
    const g_prod = (gg * @as(i64, gteI16Lo(gte_d[10]))) << 4;
    const b_prod = (bb * @as(i64, gteI16Lo(gte_d[11]))) << 4;

    if (depth_cue) {
        gteDepthCue(r_prod, g_prod, b_prod, sf, lm);
    } else {
        const m1 = gteSetMac123(1, r_prod, sf);
        const m2 = gteSetMac123(2, g_prod, sf);
        const m3 = gteSetMac123(3, b_prod, sf);
        _ = gteSetIr123(1, m1, lm);
        _ = gteSetIr123(2, m2, lm);
        _ = gteSetIr123(3, m3, lm);
        gtePushRgb(m1 >> 4, m2 >> 4, m3 >> 4);
    }
}

fn gteReadData(rd: u5) u32 {
    return switch (rd) {
        1, 3, 5, 8, 9, 10, 11 => signExtend16(gte_d[rd]),
        7, 16, 17, 18, 19 => gte_d[rd] & 0xFFFF,
        15 => gte_d[14], // SXYP mirrors SXY2
        28, 29 => blk: {
            // ORGB packs IR1/IR2/IR3 >> 7 clamped [0..31] into BGR555
            const r5: u32 = @intCast(@max(0, @min(31, gteI16Lo(gte_d[9]) >> 7)));
            const g5: u32 = @intCast(@max(0, @min(31, gteI16Lo(gte_d[10]) >> 7)));
            const b5: u32 = @intCast(@max(0, @min(31, gteI16Lo(gte_d[11]) >> 7)));
            break :blk (b5 << 10) | (g5 << 5) | r5;
        },
        else => gte_d[rd],
    };
}

fn gteWriteData(rd: u5, val: u32) void {
    switch (rd) {
        1, 3, 5, 8, 9, 10, 11 => gte_d[rd] = signExtend16(val),
        7, 16, 17, 18, 19 => gte_d[rd] = val & 0xFFFF,
        15 => {
            // SXYP FIFO push
            gte_d[12] = gte_d[13];
            gte_d[13] = gte_d[14];
            gte_d[14] = val;
        },
        28 => {
            // IRGB unpacks 5-bit RGB -> IR1/2/3 = c5 * 0x80
            gte_d[28] = val & 0x7FFF;
            gte_d[9] = (val & 0x1F) << 7;
            gte_d[10] = ((val >> 5) & 0x1F) << 7;
            gte_d[11] = ((val >> 10) & 0x1F) << 7;
        },
        29, 31 => {}, // ORGB, LZCR are read-only
        30 => {
            // LZCS: count leading bits equal to bit 31
            gte_d[30] = val;
            const sign_bit = val >> 31;
            var cnt: u32 = 0;
            while (cnt < 32) : (cnt += 1) {
                const bit = (val >> @as(u5, @intCast(31 - cnt))) & 1;
                if (bit != sign_bit) break;
            }
            gte_d[31] = cnt;
        },
        else => gte_d[rd] = val,
    }
}

fn gteReadCtrl(rd: u5) u32 {
    return switch (rd) {
        4, 12, 20, 26, 27, 29, 30 => signExtend16(gte_c[rd]),
        else => gte_c[rd],
    };
}

fn gteWriteCtrl(rd: u5, val: u32) void {
    switch (rd) {
        4, 12, 20, 27, 29, 30 => gte_c[rd] = signExtend16(val),
        26 => gte_c[26] = val & 0xFFFF,
        31 => {
            gte_c[31] = val & 0x7FFF_F000;
            gteUpdateFlagSummary();
        },
        else => gte_c[rd] = val,
    }
}

fn gteExecute(instr: u32) void {
    const func: u6 = @truncate(instr & 0x3F);
    const sf: u6 = if (((instr >> 19) & 1) != 0) 12 else 0;
    const mx: u32 = (instr >> 17) & 3;
    const v_idx: u32 = (instr >> 15) & 3;
    const cv: u32 = (instr >> 13) & 3;
    const lm: bool = ((instr >> 10) & 1) != 0;

    gte_c[31] = 0; // Reset FLAG at command start

    switch (func) {
        0x01 => gteRtpSingle(0, sf, lm, true), // RTPS
        0x06 => { // NCLIP
            const sx0: i64 = gteI16Lo(gte_d[12]);
            const sy0: i64 = gteI16Hi(gte_d[12]);
            const sx1: i64 = gteI16Lo(gte_d[13]);
            const sy1: i64 = gteI16Hi(gte_d[13]);
            const sx2: i64 = gteI16Lo(gte_d[14]);
            const sy2: i64 = gteI16Hi(gte_d[14]);
            const cross = sx0 * sy1 + sx1 * sy2 + sx2 * sy0 - sx0 * sy2 - sx1 * sy0 - sx2 * sy1;
            _ = gteSetMac0(cross);
        },
        0x0C => { // OP (outer product)
            const d1: i64 = gteI16Lo(gte_c[0]); // RT11
            const d2: i64 = gteI16Lo(gte_c[2]); // RT22
            const d3: i64 = gteI16Lo(gte_c[4]); // RT33
            const ir1: i64 = gteI16Lo(gte_d[9]);
            const ir2: i64 = gteI16Lo(gte_d[10]);
            const ir3: i64 = gteI16Lo(gte_d[11]);
            const m1 = gteSetMac123(1, ir3 * d2 - ir2 * d3, sf);
            const m2 = gteSetMac123(2, ir1 * d3 - ir3 * d1, sf);
            const m3 = gteSetMac123(3, ir2 * d1 - ir1 * d2, sf);
            _ = gteSetIr123(1, m1, lm);
            _ = gteSetIr123(2, m2, lm);
            _ = gteSetIr123(3, m3, lm);
        },
        0x10 => { // DPCS
            const r: i64 = @as(i64, gte_d[6] & 0xFF) << 16;
            const g: i64 = @as(i64, (gte_d[6] >> 8) & 0xFF) << 16;
            const b: i64 = @as(i64, (gte_d[6] >> 16) & 0xFF) << 16;
            gteDepthCue(r, g, b, sf, lm);
        },
        0x11 => { // INTPL
            const r: i64 = @as(i64, gteI16Lo(gte_d[9])) << 12;
            const g: i64 = @as(i64, gteI16Lo(gte_d[10])) << 12;
            const b: i64 = @as(i64, gteI16Lo(gte_d[11])) << 12;
            gteDepthCue(r, g, b, sf, lm);
        },
        0x12 => gteMulMatVec(mx, v_idx, cv, sf, lm), // MVMVA
        0x13 => gteNormalColorSingle(0, sf, lm, true, true), // NCDS
        0x14 => { // CDP
            gteMulMatVec(2, 3, 1, sf, lm);
            const r_prod = (@as(i64, gte_d[6] & 0xFF) * @as(i64, gteI16Lo(gte_d[9]))) << 4;
            const g_prod = (@as(i64, (gte_d[6] >> 8) & 0xFF) * @as(i64, gteI16Lo(gte_d[10]))) << 4;
            const b_prod = (@as(i64, (gte_d[6] >> 16) & 0xFF) * @as(i64, gteI16Lo(gte_d[11]))) << 4;
            gteDepthCue(r_prod, g_prod, b_prod, sf, lm);
        },
        0x16 => { // NCDT
            gteNormalColorSingle(0, sf, lm, true, true);
            gteNormalColorSingle(1, sf, lm, true, true);
            gteNormalColorSingle(2, sf, lm, true, true);
        },
        0x1B => gteNormalColorSingle(0, sf, lm, true, false), // NCCS
        0x1C => { // CC
            gteMulMatVec(2, 3, 1, sf, lm);
            const m1 = gteSetMac123(1, (@as(i64, gte_d[6] & 0xFF) * @as(i64, gteI16Lo(gte_d[9]))) << 4, sf);
            const m2 = gteSetMac123(2, (@as(i64, (gte_d[6] >> 8) & 0xFF) * @as(i64, gteI16Lo(gte_d[10]))) << 4, sf);
            const m3 = gteSetMac123(3, (@as(i64, (gte_d[6] >> 16) & 0xFF) * @as(i64, gteI16Lo(gte_d[11]))) << 4, sf);
            _ = gteSetIr123(1, m1, lm);
            _ = gteSetIr123(2, m2, lm);
            _ = gteSetIr123(3, m3, lm);
            gtePushRgb(m1 >> 4, m2 >> 4, m3 >> 4);
        },
        0x1E => gteNormalColorSingle(0, sf, lm, false, false), // NCS
        0x20 => { // NCT
            gteNormalColorSingle(0, sf, lm, false, false);
            gteNormalColorSingle(1, sf, lm, false, false);
            gteNormalColorSingle(2, sf, lm, false, false);
        },
        0x28 => { // SQR
            const ir1: i64 = gteI16Lo(gte_d[9]);
            const ir2: i64 = gteI16Lo(gte_d[10]);
            const ir3: i64 = gteI16Lo(gte_d[11]);
            const m1 = gteSetMac123(1, ir1 * ir1, sf);
            const m2 = gteSetMac123(2, ir2 * ir2, sf);
            const m3 = gteSetMac123(3, ir3 * ir3, sf);
            _ = gteSetIr123(1, m1, lm);
            _ = gteSetIr123(2, m2, lm);
            _ = gteSetIr123(3, m3, lm);
        },
        0x2A => { // DPCT (depth cue RGB0 triple)
            var i: u32 = 0;
            while (i < 3) : (i += 1) {
                const rgb0 = gte_d[20];
                const r: i64 = @as(i64, rgb0 & 0xFF) << 16;
                const g: i64 = @as(i64, (rgb0 >> 8) & 0xFF) << 16;
                const b: i64 = @as(i64, (rgb0 >> 16) & 0xFF) << 16;
                gteDepthCue(r, g, b, sf, lm);
            }
        },
        0x2D => { // AVSZ3
            const zsf3: i64 = gteI16Lo(gte_c[29]);
            const sum: i64 = @as(i64, gte_d[17] & 0xFFFF) + @as(i64, gte_d[18] & 0xFFFF) + @as(i64, gte_d[19] & 0xFFFF);
            const res = zsf3 * sum;
            _ = gteSetMac0(res);
            gte_d[7] = @intCast(gteClampI64(res >> 12, 0, 0xFFFF, 18));
        },
        0x2E => { // AVSZ4
            const zsf4: i64 = gteI16Lo(gte_c[30]);
            const sum: i64 = @as(i64, gte_d[16] & 0xFFFF) + @as(i64, gte_d[17] & 0xFFFF) + @as(i64, gte_d[18] & 0xFFFF) + @as(i64, gte_d[19] & 0xFFFF);
            const res = zsf4 * sum;
            _ = gteSetMac0(res);
            gte_d[7] = @intCast(gteClampI64(res >> 12, 0, 0xFFFF, 18));
        },
        0x30 => { // RTPT
            gteRtpSingle(0, sf, lm, false);
            gteRtpSingle(1, sf, lm, false);
            gteRtpSingle(2, sf, lm, true);
        },
        0x3D => { // GPF
            const ir0: i64 = gteI16Lo(gte_d[8]);
            const m1 = gteSetMac123(1, ir0 * @as(i64, gteI16Lo(gte_d[9])), sf);
            const m2 = gteSetMac123(2, ir0 * @as(i64, gteI16Lo(gte_d[10])), sf);
            const m3 = gteSetMac123(3, ir0 * @as(i64, gteI16Lo(gte_d[11])), sf);
            _ = gteSetIr123(1, m1, lm);
            _ = gteSetIr123(2, m2, lm);
            _ = gteSetIr123(3, m3, lm);
            gtePushRgb(m1 >> 4, m2 >> 4, m3 >> 4);
        },
        0x3E => { // GPL
            const ir0: i64 = gteI16Lo(gte_d[8]);
            const base1: i64 = @as(i64, @as(i32, @bitCast(gte_d[25]))) << sf;
            const base2: i64 = @as(i64, @as(i32, @bitCast(gte_d[26]))) << sf;
            const base3: i64 = @as(i64, @as(i32, @bitCast(gte_d[27]))) << sf;
            const m1 = gteSetMac123(1, base1 + ir0 * @as(i64, gteI16Lo(gte_d[9])), sf);
            const m2 = gteSetMac123(2, base2 + ir0 * @as(i64, gteI16Lo(gte_d[10])), sf);
            const m3 = gteSetMac123(3, base3 + ir0 * @as(i64, gteI16Lo(gte_d[11])), sf);
            _ = gteSetIr123(1, m1, lm);
            _ = gteSetIr123(2, m2, lm);
            _ = gteSetIr123(3, m3, lm);
            gtePushRgb(m1 >> 4, m2 >> 4, m3 >> 4);
        },
        0x3F => { // NCCT
            gteNormalColorSingle(0, sf, lm, true, false);
            gteNormalColorSingle(1, sf, lm, true, false);
            gteNormalColorSingle(2, sf, lm, true, false);
        },
        else => {},
    }

    gteUpdateFlagSummary();
}

// ---------- CD-ROM Controller HLE (0x1F801800..0x1F801803) ----------

fn cdromReset() void {
    cd_index = 0;
    cd_stat = 0x02;
    cd_mode = 0;
    cd_request = 0;
    cd_int_enable = 0;
    cd_int_flag = 0;
    cd_pending_int = 0;
    cd_loc_m = 0;
    cd_loc_s = 2;
    cd_loc_f = 0;
    @memset(&cd_param_fifo, 0);
    cd_param_len = 0;
    @memset(&cd_resp_fifo, 0);
    cd_resp_pos = 0;
    cd_resp_len = 0;
    @memset(&cd_pend_resp, 0);
    cd_pend_resp_len = 0;
    @memset(&cd_data_buf, 0);
    cd_data_pos = 0;
    cd_data_len = 0;
    cd_data_ready = false;
}

inline fn bcdToBin(b: u8) u32 {
    return @as(u32, (b >> 4) & 0x0F) * 10 + @as(u32, b & 0x0F);
}

fn cdromUpdateIrq() void {
    if (cd_int_flag != 0 and (cd_int_flag & cd_int_enable) != 0) {
        i_stat |= (1 << 2); // IRQ2 = CDROM
    }
}

fn cdromSetResponse(int_type: u8, bytes: []const u8) void {
    cd_resp_pos = 0;
    cd_resp_len = @intCast(@min(bytes.len, 16));
    var i: usize = 0;
    while (i < cd_resp_len) : (i += 1) {
        cd_resp_fifo[i] = bytes[i];
    }
    cd_int_flag = int_type & 0x07;
    cdromUpdateIrq();
}

fn cdromQueueSecondResponse(int_type: u8, bytes: []const u8) void {
    cd_pending_int = int_type & 0x07;
    cd_pend_resp_len = @intCast(@min(bytes.len, 16));
    var i: usize = 0;
    while (i < cd_pend_resp_len) : (i += 1) {
        cd_pend_resp[i] = bytes[i];
    }
}

fn cdromPopulateSector() void {
    const m = bcdToBin(cd_loc_m);
    const s = bcdToBin(cd_loc_s);
    const f = bcdToBin(cd_loc_f);
    const abs_frames: u32 = m * 4500 + s * 75 + f;
    const lba: u32 = if (abs_frames >= 150) abs_frames - 150 else 0;

    // Deterministic 2048-byte clean-room virtual sector keyed by LBA
    cd_data_buf[0] = 'P';
    cd_data_buf[1] = 'S';
    cd_data_buf[2] = 'X';
    cd_data_buf[3] = 0x00;
    writeLe32Slice(&cd_data_buf, 4, lba);
    cd_data_buf[8] = cd_loc_m;
    cd_data_buf[9] = cd_loc_s;
    cd_data_buf[10] = cd_loc_f;
    cd_data_buf[11] = cd_mode;

    var i: u32 = 12;
    while (i < CDROM_SECTOR_SIZE) : (i += 1) {
        cd_data_buf[i] = @truncate((lba *% 131 +% i *% 17 +% 0x5A) & 0xFF);
    }
    cd_data_pos = 0;
    cd_data_len = CDROM_SECTOR_SIZE;
    cd_data_ready = true;
}

fn cdromExecCommand(cmd: u8) void {
    cd_pending_int = 0;
    cd_pend_resp_len = 0;

    switch (cmd) {
        0x01 => { // Getstat
            cdromSetResponse(3, &[_]u8{cd_stat});
        },
        0x02 => { // Setloc (mm, ss, ff BCD)
            if (cd_param_len >= 3) {
                cd_loc_m = cd_param_fifo[0];
                cd_loc_s = cd_param_fifo[1];
                cd_loc_f = cd_param_fifo[2];
            }
            cdromSetResponse(3, &[_]u8{cd_stat});
        },
        0x06, 0x1B => { // ReadN, ReadS
            cd_stat = (cd_stat & 0x1F) | 0x22; // Motor on + Reading
            cdromPopulateSector();
            cdromSetResponse(3, &[_]u8{cd_stat});
            cdromQueueSecondResponse(1, &[_]u8{cd_stat});
        },
        0x08 => { // Stop
            cdromSetResponse(3, &[_]u8{cd_stat});
            cd_stat = 0x00;
            cdromQueueSecondResponse(2, &[_]u8{0x00});
        },
        0x09 => { // Pause
            cdromSetResponse(3, &[_]u8{cd_stat});
            cd_stat = 0x02;
            cdromQueueSecondResponse(2, &[_]u8{0x02});
        },
        0x0A => { // Init
            cd_stat = 0x02;
            cd_mode = 0;
            cdromSetResponse(3, &[_]u8{0x02});
            cdromQueueSecondResponse(2, &[_]u8{0x02});
        },
        0x0B, 0x0C => { // Mute, Demute
            cdromSetResponse(3, &[_]u8{cd_stat});
        },
        0x0E => { // Setmode
            if (cd_param_len >= 1) cd_mode = cd_param_fifo[0];
            cdromSetResponse(3, &[_]u8{cd_stat});
        },
        0x15, 0x16 => { // SeekL, SeekP
            cd_stat = 0x02;
            cdromSetResponse(3, &[_]u8{cd_stat});
            cdromQueueSecondResponse(2, &[_]u8{cd_stat});
        },
        0x19 => { // Test
            const sub: u8 = if (cd_param_len >= 1) cd_param_fifo[0] else 0;
            if (sub == 0x20) {
                cdromSetResponse(3, &[_]u8{ 0x94, 0x09, 0x19, 0xC0 });
            } else {
                cdromSetResponse(3, &[_]u8{0x00});
            }
        },
        0x1A => { // GetID
            cdromSetResponse(3, &[_]u8{cd_stat});
            cdromQueueSecondResponse(2, &[_]u8{ cd_stat, 0x00, 0x20, 0x00, 'S', 'C', 'E', 'A' });
        },
        else => {
            cdromSetResponse(5, &[_]u8{ cd_stat | 0x01, 0x40 });
        },
    }
    cd_param_len = 0;
}

fn cdromReadDataByte() u8 {
    if (!cd_data_ready or cd_data_pos >= cd_data_len) return 0;
    const b = cd_data_buf[cd_data_pos];
    cd_data_pos += 1;
    return b;
}

fn cdromRead8(reg: u32) u8 {
    return switch (reg) {
        0 => blk: { // Status register
            var st: u8 = cd_index & 0x03;
            if (cd_param_len == 0) st |= 0x08; // PRMEMPT
            if (cd_param_len < 16) st |= 0x10; // PRMWRDY
            if (cd_resp_pos < cd_resp_len) st |= 0x20; // RSLRRDY
            if ((cd_request & 0x80) != 0 and cd_data_ready and cd_data_pos < cd_data_len) st |= 0x40; // DRQSTS
            break :blk st;
        },
        1 => blk: { // Response FIFO
            if (cd_resp_pos < cd_resp_len) {
                const b = cd_resp_fifo[cd_resp_pos];
                cd_resp_pos += 1;
                break :blk b;
            }
            break :blk 0;
        },
        2 => cdromReadDataByte(), // Data FIFO
        3 => blk: {
            if (cd_index == 0 or cd_index == 2) {
                break :blk 0xE0 | (cd_int_enable & 0x1F);
            }
            break :blk 0xE0 | (cd_int_flag & 0x07);
        },
        else => 0,
    };
}

fn cdromWrite8(reg: u32, val: u8) void {
    switch (reg) {
        0 => cd_index = val & 0x03,
        1 => {
            if (cd_index == 0) {
                cdromExecCommand(val);
            }
        },
        2 => {
            if (cd_index == 0) {
                if (cd_param_len < 16) {
                    cd_param_fifo[cd_param_len] = val;
                    cd_param_len += 1;
                }
            } else if (cd_index == 1) {
                cd_int_enable = val & 0x1F;
                cdromUpdateIrq();
            }
        },
        3 => {
            if (cd_index == 0) {
                cd_request = val;
                if ((val & 0x80) == 0) {
                    cd_data_pos = 0;
                }
            } else if (cd_index == 1) {
                if ((val & 0x40) != 0) {
                    cd_param_len = 0;
                }
                cd_int_flag &= ~(val & 0x1F);
                if (cd_int_flag == 0 and cd_pending_int != 0) {
                    const p_int = cd_pending_int;
                    const p_len = cd_pend_resp_len;
                    cd_pending_int = 0;
                    cd_pend_resp_len = 0;
                    cdromSetResponse(p_int, cd_pend_resp[0..p_len]);
                }
            }
        },
        else => {},
    }
}

// ---------- DMA Controller (0x1F801080..0x1F8010FF) ----------

fn dmaReset() void {
    for (&dma_ch) |*c| c.* = .{};
    dma_dpcr = 0x0F65_FB21;
    dma_dicr = 0;
}

fn dmaMasterIrqBit(dicr: u32) bool {
    const force = (dicr & 0x0000_8000) != 0;
    const master_en = (dicr & 0x0080_0000) != 0;
    const en = (dicr >> 16) & 0x7F;
    const flags = (dicr >> 24) & 0x7F;
    return force or (master_en and (en & flags) != 0);
}

fn dmaCompleteChannel(ch: usize) void {
    dma_ch[ch].chcr &= ~@as(u32, 0x1100_0000); // Clear start/busy (bit 24) & trigger (bit 28)
    const prev_master = dmaMasterIrqBit(dma_dicr);
    const ch_en_mask: u32 = @as(u32, 1) << @as(u5, @intCast(16 + ch));
    const ch_flag_mask: u32 = @as(u32, 1) << @as(u5, @intCast(24 + ch));
    if ((dma_dicr & ch_en_mask) != 0) {
        dma_dicr |= ch_flag_mask;
    }
    const new_master = dmaMasterIrqBit(dma_dicr);
    if (new_master) {
        dma_dicr |= 0x8000_0000;
    } else {
        dma_dicr &= ~@as(u32, 0x8000_0000);
    }
    if (!prev_master and new_master) {
        i_stat |= (1 << 3); // IRQ3 = DMA
    }
}

fn dmaExecuteChannel(ch: usize) void {
    const en_bit: u32 = @as(u32, 1) << @as(u5, @intCast(ch * 4 + 3));
    if ((dma_dpcr & en_bit) == 0) return;

    const chcr = dma_ch[ch].chcr;
    const busy = (chcr & 0x0100_0000) != 0;
    if (!busy) return;
    const sync_mode = (chcr >> 9) & 3;
    const trigger = (chcr & 0x1000_0000) != 0;
    if (sync_mode == 0 and !trigger) return;

    const dir_from_ram = (chcr & 1) != 0;
    const step_dec = (chcr & 2) != 0;
    const bcr = dma_ch[ch].bcr;
    var addr: u32 = dma_ch[ch].madr & 0x001F_FFFC;

    switch (ch) {
        2 => {
            // GPU DMA
            if (sync_mode == 2) {
                // Linked-List Ordering Table
                var nodes: u32 = 0;
                while (nodes < 65536) : (nodes += 1) {
                    const hdr = readLe32Slice(&main_ram, addr);
                    const word_count: u32 = (hdr >> 24) & 0xFF;
                    const next_addr: u32 = hdr & 0x00FF_FFFF;
                    var i: u32 = 0;
                    while (i < word_count) : (i += 1) {
                        const w_addr = (addr +% (i + 1) * 4) & 0x001F_FFFC;
                        gpuWriteGp0(readLe32Slice(&main_ram, w_addr));
                    }
                    if ((next_addr & 0x0080_0000) != 0) break;
                    addr = next_addr & 0x001F_FFFC;
                }
                dma_ch[2].madr = addr;
            } else {
                const words: u32 = if (sync_mode == 1)
                    (bcr & 0xFFFF) * ((bcr >> 16) & 0xFFFF)
                else blk: {
                    const w = bcr & 0xFFFF;
                    break :blk if (w == 0) 0x10000 else w;
                };
                var i: u32 = 0;
                while (i < words) : (i += 1) {
                    if (dir_from_ram) {
                        gpuWriteGp0(readLe32Slice(&main_ram, addr));
                    } else {
                        writeLe32Slice(&main_ram, addr, gpuReadData());
                    }
                    addr = (if (step_dec) addr -% 4 else addr +% 4) & 0x001F_FFFC;
                }
                dma_ch[2].madr = addr;
                if (sync_mode == 1) dma_ch[2].bcr &= 0xFFFF;
            }
        },
        3 => {
            // CD-ROM DMA -> RAM
            var words: u32 = bcr & 0xFFFF;
            if (words == 0) words = 0x10000;
            var i: u32 = 0;
            while (i < words) : (i += 1) {
                const b0: u32 = cdromReadDataByte();
                const b1: u32 = cdromReadDataByte();
                const b2: u32 = cdromReadDataByte();
                const b3: u32 = cdromReadDataByte();
                writeLe32Slice(&main_ram, addr, b0 | (b1 << 8) | (b2 << 16) | (b3 << 24));
                addr = (if (step_dec) addr -% 4 else addr +% 4) & 0x001F_FFFC;
            }
            dma_ch[3].madr = addr;
        },
        4 => {
            // SPU DMA (RAM <-> SPU RAM)
            const words: u32 = if (sync_mode == 1)
                (bcr & 0xFFFF) * ((bcr >> 16) & 0xFFFF)
            else blk: {
                const w = bcr & 0xFFFF;
                break :blk if (w == 0) 0x10000 else w;
            };
            var i: u32 = 0;
            while (i < words) : (i += 1) {
                if (dir_from_ram) {
                    const w = readLe32Slice(&main_ram, addr);
                    writeLe16Slice(&spu_ram, spu_transfer_cur, @truncate(w));
                    spu_transfer_cur = (spu_transfer_cur + 2) & (SPU_RAM_SIZE - 2);
                    writeLe16Slice(&spu_ram, spu_transfer_cur, @truncate(w >> 16));
                    spu_transfer_cur = (spu_transfer_cur + 2) & (SPU_RAM_SIZE - 2);
                } else {
                    const lo16: u32 = readLe16Slice(&spu_ram, spu_transfer_cur);
                    spu_transfer_cur = (spu_transfer_cur + 2) & (SPU_RAM_SIZE - 2);
                    const hi16: u32 = readLe16Slice(&spu_ram, spu_transfer_cur);
                    spu_transfer_cur = (spu_transfer_cur + 2) & (SPU_RAM_SIZE - 2);
                    writeLe32Slice(&main_ram, addr, lo16 | (hi16 << 16));
                }
                addr = (if (step_dec) addr -% 4 else addr +% 4) & 0x001F_FFFC;
            }
            dma_ch[4].madr = addr;
        },
        6 => {
            // OTC: Reverse Ordering Table Clear
            var count: u32 = bcr & 0xFFFF;
            if (count == 0) count = 0x10000;
            var i: u32 = 0;
            while (i < count) : (i += 1) {
                if (i + 1 == count) {
                    writeLe32Slice(&main_ram, addr, 0x00FF_FFFF);
                } else {
                    const prev = (addr -% 4) & 0x001F_FFFC;
                    writeLe32Slice(&main_ram, addr, prev);
                    addr = prev;
                }
            }
            dma_ch[6].madr = addr;
        },
        else => {}, // Ch0, Ch1, Ch5 complete cleanly
    }

    dmaCompleteChannel(ch);
}

fn dmaRead32(p: u32) u32 {
    if (p == 0x1F8010F0) return dma_dpcr;
    if (p == 0x1F8010F4) {
        if (dmaMasterIrqBit(dma_dicr)) return dma_dicr | 0x8000_0000;
        return dma_dicr & 0x7FFF_FFFF;
    }
    const off = p - 0x1F801080;
    const ch: usize = @intCast(off >> 4);
    if (ch >= 7) return 0;
    return switch (off & 0x0C) {
        0x00 => dma_ch[ch].madr,
        0x04 => dma_ch[ch].bcr,
        0x08 => dma_ch[ch].chcr,
        else => 0,
    };
}

fn dmaWrite32(p: u32, val: u32) void {
    if (p == 0x1F8010F0) {
        dma_dpcr = val;
        return;
    }
    if (p == 0x1F8010F4) {
        const prev_master = dmaMasterIrqBit(dma_dicr);
        const ack = (val & 0x7F00_0000);
        const flags = (dma_dicr & 0x7F00_0000) & ~ack;
        dma_dicr = (val & 0x00FF_803F) | flags;
        const new_master = dmaMasterIrqBit(dma_dicr);
        if (new_master) {
            dma_dicr |= 0x8000_0000;
            if (!prev_master) i_stat |= (1 << 3);
        }
        return;
    }
    const off = p - 0x1F801080;
    const ch: usize = @intCast(off >> 4);
    if (ch >= 7) return;
    switch (off & 0x0C) {
        0x00 => dma_ch[ch].madr = val & 0x00FF_FFFF,
        0x04 => dma_ch[ch].bcr = val,
        0x08 => {
            dma_ch[ch].chcr = val;
            dmaExecuteChannel(ch);
        },
        else => {},
    }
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
        spu_endx |= (@as(u32, 1) << @as(u5, @intCast(voice_idx)));
        if ((flags & 0x02) != 0) {
            v.cur_addr = (@as(u32, v.repeat_addr) * 8) & (SPU_RAM_SIZE - 16);
        } else {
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
            v.env_phase = 1;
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
                v.env_phase = 4;
                v.env_counter = 0;
            }
        }
    }
}

fn spuStepAdsr(v: *SpuVoice) void {
    switch (v.env_phase) {
        1 => {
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
                    v.env_phase = 2;
                }
            }
        },
        2 => {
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
                    v.env_phase = 3;
                }
            }
        },
        3 => {
            const shift: u32 = (v.adsr2 >> 8) & 0x1F;
            if (shift == 0x1F) return;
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
        4 => {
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
        0x1F801DAE => spu_cnt & 0x003F,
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

// ---------- Memory Bus ----------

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
    if (p >= 0x1F801800 and p <= 0x1F801803) {
        return cdromRead8(p - 0x1F801800);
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
    if (p == 0x1F801802) {
        const b0: u16 = cdromReadDataByte();
        const b1: u16 = cdromReadDataByte();
        return b0 | (b1 << 8);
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
    if (p >= 0x1F801080 and p < 0x1F801100) {
        return dmaRead32(p);
    }
    if (p >= 0x1F801C00 and p < 0x1F802000) {
        const lo16: u32 = spuRead16(p);
        const hi16: u32 = spuRead16(p + 2);
        return lo16 | (hi16 << 16);
    }
    switch (p) {
        0x1F801040 => {
            const active_low: u32 = (~input_mask) & 0xFFFF;
            return 0xFFFF0000 | active_low;
        },
        0x1F801044 => return 0x00000007,
        0x1F801070 => {
            if ((i_stat & 1) == 0) {
                frame_cycles += 256;
                cycles += 256;
            }
            return i_stat;
        },
        0x1F801074 => return i_mask,
        0x1F801810 => return gpuReadData(),
        0x1F801814 => {
            // GPUSTAT: texpage(0..10), mask(11..12), disp_dis(23), ready(26,27,28)
            var stat: u32 = 0x1400_0000; // bits 26, 28 always ready
            if (gp0_mode == 2 and gp0_rx_rem_halfwords > 0) {
                stat |= 0x0800_0000; // bit 27: ready to send VRAM to CPU
            } else {
                stat |= 0x0800_0000;
            }
            stat |= (gpu_texpage & 0x07FF);
            stat |= ((gpu_mask_set & 1) << 11);
            stat |= ((gpu_mask_check & 1) << 12);
            stat |= ((gpu_display_disabled & 1) << 23);
            return stat;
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
    if (p >= 0x1F801800 and p <= 0x1F801803) {
        cdromWrite8(p - 0x1F801800, val);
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
    if (p >= 0x1F801080 and p < 0x1F801100) {
        dmaWrite32(p, val);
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

// ---------- MIPS R3000A CPU Execution ----------

fn stepOneInstruction() i32 {
    if (!rom_loaded or halted) return 0;

    // Clean-room OpenBIOS HLE trampoline for A0/B0/C0 BIOS vector calls
    const phys_pc = virtToPhys(pc);
    if (phys_pc == 0x000000A0 or phys_pc == 0x000000B0 or phys_pc == 0x000000C0) {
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
        0x00 => {
            switch (funct) {
                0x00 => setReg(rd, regs[rt] << shamt),
                0x02 => setReg(rd, regs[rt] >> shamt),
                0x03 => {
                    const s: i32 = @bitCast(regs[rt]);
                    setReg(rd, @bitCast(s >> shamt));
                },
                0x04 => {
                    const s: u5 = @truncate(regs[rs]);
                    setReg(rd, regs[rt] << s);
                },
                0x06 => {
                    const s: u5 = @truncate(regs[rs]);
                    setReg(rd, regs[rt] >> s);
                },
                0x07 => {
                    const s: u5 = @truncate(regs[rs]);
                    const sv: i32 = @bitCast(regs[rt]);
                    setReg(rd, @bitCast(sv >> s));
                },
                0x08 => {
                    next_pc = regs[rs];
                    cyc = 3;
                },
                0x09 => {
                    const target = regs[rs];
                    setReg(rd, cur_pc +% 8);
                    next_pc = target;
                    cyc = 3;
                },
                0x0C => {
                    setReg(2, 0);
                    cyc = 8;
                },
                0x0D => {
                    halted = true;
                    cyc = 2;
                },
                0x10 => setReg(rd, hi),
                0x11 => hi = regs[rs],
                0x12 => setReg(rd, lo),
                0x13 => lo = regs[rs],
                0x18 => {
                    const a: i64 = @as(i32, @bitCast(regs[rs]));
                    const b: i64 = @as(i32, @bitCast(regs[rt]));
                    const prod: u64 = @bitCast(a * b);
                    lo = @truncate(prod);
                    hi = @truncate(prod >> 32);
                    cyc = 12;
                },
                0x19 => {
                    const prod: u64 = @as(u64, regs[rs]) * @as(u64, regs[rt]);
                    lo = @truncate(prod);
                    hi = @truncate(prod >> 32);
                    cyc = 12;
                },
                0x1A => {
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
                0x1B => {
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
                0x20, 0x21 => setReg(rd, regs[rs] +% regs[rt]),
                0x22, 0x23 => setReg(rd, regs[rs] -% regs[rt]),
                0x24 => setReg(rd, regs[rs] & regs[rt]),
                0x25 => setReg(rd, regs[rs] | regs[rt]),
                0x26 => setReg(rd, regs[rs] ^ regs[rt]),
                0x27 => setReg(rd, ~(regs[rs] | regs[rt])),
                0x2A => {
                    const a: i32 = @bitCast(regs[rs]);
                    const b: i32 = @bitCast(regs[rt]);
                    setReg(rd, if (a < b) 1 else 0);
                },
                0x2B => setReg(rd, if (regs[rs] < regs[rt]) 1 else 0),
                else => {
                    last_error = ERR_INVALID_INSTRUCTION;
                    halted = true;
                    return -@as(i32, @intCast(ERR_INVALID_INSTRUCTION));
                },
            }
        },
        0x01 => {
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
        0x02 => {
            next_pc = (pc & 0xF0000000) | ((instr & 0x03FFFFFF) << 2);
            cyc = 3;
        },
        0x03 => {
            setReg(31, cur_pc +% 8);
            next_pc = (pc & 0xF0000000) | ((instr & 0x03FFFFFF) << 2);
            cyc = 3;
        },
        0x04 => {
            if (regs[rs] == regs[rt]) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x05 => {
            if (regs[rs] != regs[rt]) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x06 => {
            const s: i32 = @bitCast(regs[rs]);
            if (s <= 0) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x07 => {
            const s: i32 = @bitCast(regs[rs]);
            if (s > 0) {
                next_pc = branch_target;
                cyc = 3;
            }
        },
        0x08, 0x09 => setReg(rt, regs[rs] +% simm),
        0x0A => {
            const a: i32 = @bitCast(regs[rs]);
            const b: i32 = @bitCast(simm);
            setReg(rt, if (a < b) 1 else 0);
        },
        0x0B => setReg(rt, if (regs[rs] < simm) 1 else 0),
        0x0C => setReg(rt, regs[rs] & imm16),
        0x0D => setReg(rt, regs[rs] | imm16),
        0x0E => setReg(rt, regs[rs] ^ imm16),
        0x0F => setReg(rt, imm16 << 16),
        0x10 => {
            if (rs == 0x00) {
                setReg(rt, cp0[rd]);
            } else if (rs == 0x04) {
                cp0[rd] = regs[rt];
            } else if (rs == 0x10 and funct == 0x10) {
                const sr = cp0[12];
                cp0[12] = (sr & ~@as(u32, 0xF)) | ((sr >> 2) & 0xF);
            }
        },
        0x12 => {
            // COP2 (GTE)
            if ((instr & 0x0200_0000) != 0) {
                gteExecute(instr);
                cyc = 8;
            } else {
                switch (rs) {
                    0x00 => setReg(rt, gteReadData(rd)), // MFC2
                    0x02 => setReg(rt, gteReadCtrl(rd)), // CFC2
                    0x04 => gteWriteData(rd, regs[rt]), // MTC2
                    0x06 => gteWriteCtrl(rd, regs[rt]), // CTC2
                    else => {},
                }
            }
        },
        0x20 => {
            const addr = regs[rs] +% simm;
            const b: i8 = @bitCast(busRead8(addr));
            setReg(rt, @bitCast(@as(i32, b)));
            cyc = 4;
        },
        0x21 => {
            const addr = regs[rs] +% simm;
            const h: i16 = @bitCast(busRead16(addr));
            setReg(rt, @bitCast(@as(i32, h)));
            cyc = 4;
        },
        0x22 => {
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
        0x23 => {
            const addr = regs[rs] +% simm;
            setReg(rt, busRead32(addr));
            cyc = 4;
        },
        0x24 => {
            const addr = regs[rs] +% simm;
            setReg(rt, @as(u32, busRead8(addr)));
            cyc = 4;
        },
        0x25 => {
            const addr = regs[rs] +% simm;
            setReg(rt, @as(u32, busRead16(addr)));
            cyc = 4;
        },
        0x26 => {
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
        0x28 => {
            busWrite8(regs[rs] +% simm, @truncate(regs[rt]));
            cyc = 4;
        },
        0x29 => {
            busWrite16(regs[rs] +% simm, @truncate(regs[rt]));
            cyc = 4;
        },
        0x2A => {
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
        0x2B => {
            busWrite32(regs[rs] +% simm, regs[rt]);
            cyc = 4;
        },
        0x2E => {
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
        0x32 => { // LWC2 (GTE data load from memory)
            gteWriteData(rt, busRead32(regs[rs] +% simm));
            cyc = 4;
        },
        0x3A => { // SWC2 (GTE data store to memory)
            busWrite32(regs[rs] +% simm, gteReadData(rt));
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
    regs[29] = 0x801FFFF0;
    regs[30] = 0x801FFFF0;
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
    gteReset();
    dmaReset();
    cdromReset();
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

    if ((init_pc & 3) != 0 or init_pc < 0x80010000 or init_pc > 0x801FFFFC) {
        last_error = ERR_INVALID_ENTRY_PC;
        return -@as(i32, @intCast(ERR_INVALID_ENTRY_PC));
    }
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
        i_stat |= 1;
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
            i_stat |= 1;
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

    var r: u32 = 0;
    while (r < 32) : (r += 1) {
        writeLe32Slice(&state_buf, off, regs[r]);
        off += 4;
    }
    var g: u32 = 0;
    while (g < 16) : (g += 1) {
        writeLe32Slice(&state_buf, off, gp0_buf[g]);
        off += 4;
    }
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

    // Extra state block: GPU extra + GTE + DMA + CD-ROM + sector buffer
    const extra_start: u32 = spu_ram_start + SPU_RAM_SIZE;
    @memset(state_buf[extra_start .. extra_start + EXTRA_STATE_SIZE], 0);
    var eoff: u32 = extra_start;
    writeLe32Slice(&state_buf, eoff, gpu_texpage);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gpu_texwin);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gpu_mask_set);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gpu_mask_check);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_rx_x);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_rx_y);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_rx_w);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_rx_h);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_rx_cur_x);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_rx_cur_y);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_rx_rem_halfwords);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_poly_cmd);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_poly_prev_xy);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_poly_prev_color);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, gp0_poly_next_color);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, (gp0_poly_has_prev & 1) | ((gp0_poly_expect_color & 1) << 1));
    eoff += 4;

    // GTE (32 data + 32 ctrl = 256 bytes)
    var k: usize = 0;
    while (k < 32) : (k += 1) {
        writeLe32Slice(&state_buf, eoff, gte_d[k]);
        eoff += 4;
    }
    k = 0;
    while (k < 32) : (k += 1) {
        writeLe32Slice(&state_buf, eoff, gte_c[k]);
        eoff += 4;
    }

    // DMA (7*3 + 2 = 23 words = 92 bytes)
    k = 0;
    while (k < 7) : (k += 1) {
        writeLe32Slice(&state_buf, eoff, dma_ch[k].madr);
        eoff += 4;
        writeLe32Slice(&state_buf, eoff, dma_ch[k].bcr);
        eoff += 4;
        writeLe32Slice(&state_buf, eoff, dma_ch[k].chcr);
        eoff += 4;
    }
    writeLe32Slice(&state_buf, eoff, dma_dpcr);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, dma_dicr);
    eoff += 4;

    // CD-ROM control & FIFOs
    writeLe32Slice(&state_buf, eoff, @as(u32, cd_index) | (@as(u32, cd_stat) << 8) | (@as(u32, cd_mode) << 16) | (@as(u32, cd_request) << 24));
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, @as(u32, cd_int_enable) | (@as(u32, cd_int_flag) << 8) | (@as(u32, cd_pending_int) << 16) | (@as(u32, if (cd_data_ready) 1 else 0) << 24));
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, @as(u32, cd_loc_m) | (@as(u32, cd_loc_s) << 8) | (@as(u32, cd_loc_f) << 16) | (@as(u32, cd_param_len) << 24));
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, @as(u32, cd_resp_pos) | (@as(u32, cd_resp_len) << 8) | (@as(u32, cd_pend_resp_len) << 16));
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, cd_data_pos);
    eoff += 4;
    writeLe32Slice(&state_buf, eoff, cd_data_len);
    eoff += 4;
    @memcpy(state_buf[eoff .. eoff + 16], &cd_param_fifo);
    eoff += 16;
    @memcpy(state_buf[eoff .. eoff + 16], &cd_resp_fifo);
    eoff += 16;
    @memcpy(state_buf[eoff .. eoff + 16], &cd_pend_resp);

    const cd_buf_start = extra_start + 1024;
    @memcpy(state_buf[cd_buf_start .. cd_buf_start + CDROM_SECTOR_SIZE], &cd_data_buf);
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

    if (magic != STATE_MAGIC or version != STATE_VERSION or
        saved_rom_len != rom_len or saved_rom_loaded > 1 or saved_halted > 1 or
        (saved_pc & 3) != 0 or (saved_next_pc & 3) != 0 or
        saved_gp0_len > 16 or saved_gp0_mode > 4 or saved_disp_dis > 1)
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

    const extra_start: u32 = spu_ram_start + SPU_RAM_SIZE;
    var eoff: u32 = extra_start;
    gpu_texpage = readLe32Slice(&state_buf, eoff) & 0x3FFF;
    eoff += 4;
    gpu_texwin = readLe32Slice(&state_buf, eoff) & 0x000F_FFFF;
    eoff += 4;
    gpu_mask_set = readLe32Slice(&state_buf, eoff) & 1;
    eoff += 4;
    gpu_mask_check = readLe32Slice(&state_buf, eoff) & 1;
    eoff += 4;
    gp0_rx_x = readLe32Slice(&state_buf, eoff) & 0x3FF;
    eoff += 4;
    gp0_rx_y = readLe32Slice(&state_buf, eoff) & 0x1FF;
    eoff += 4;
    gp0_rx_w = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_rx_h = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_rx_cur_x = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_rx_cur_y = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_rx_rem_halfwords = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_poly_cmd = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_poly_prev_xy = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_poly_prev_color = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_poly_next_color = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    const pflags = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    gp0_poly_has_prev = pflags & 1;
    gp0_poly_expect_color = (pflags >> 1) & 1;

    var k: usize = 0;
    while (k < 32) : (k += 1) {
        gte_d[k] = readLe32Slice(&state_buf, eoff);
        eoff += 4;
    }
    k = 0;
    while (k < 32) : (k += 1) {
        gte_c[k] = readLe32Slice(&state_buf, eoff);
        eoff += 4;
    }
    k = 0;
    while (k < 7) : (k += 1) {
        dma_ch[k].madr = readLe32Slice(&state_buf, eoff) & 0x00FF_FFFF;
        eoff += 4;
        dma_ch[k].bcr = readLe32Slice(&state_buf, eoff);
        eoff += 4;
        dma_ch[k].chcr = readLe32Slice(&state_buf, eoff);
        eoff += 4;
    }
    dma_dpcr = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    dma_dicr = readLe32Slice(&state_buf, eoff);
    eoff += 4;

    const cd0 = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    cd_index = @truncate(cd0 & 3);
    cd_stat = @truncate(cd0 >> 8);
    cd_mode = @truncate(cd0 >> 16);
    cd_request = @truncate(cd0 >> 24);
    const cd1 = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    cd_int_enable = @truncate(cd1 & 0x1F);
    cd_int_flag = @truncate((cd1 >> 8) & 0x07);
    cd_pending_int = @truncate((cd1 >> 16) & 0x07);
    cd_data_ready = ((cd1 >> 24) & 1) != 0;
    const cd2 = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    cd_loc_m = @truncate(cd2);
    cd_loc_s = @truncate(cd2 >> 8);
    cd_loc_f = @truncate(cd2 >> 16);
    cd_param_len = @truncate(@min(cd2 >> 24, 16));
    const cd3 = readLe32Slice(&state_buf, eoff);
    eoff += 4;
    cd_resp_pos = @truncate(@min(cd3 & 0xFF, 16));
    cd_resp_len = @truncate(@min((cd3 >> 8) & 0xFF, 16));
    cd_pend_resp_len = @truncate(@min((cd3 >> 16) & 0xFF, 16));
    cd_data_pos = @min(readLe32Slice(&state_buf, eoff), CDROM_SECTOR_SIZE);
    eoff += 4;
    cd_data_len = @min(readLe32Slice(&state_buf, eoff), CDROM_SECTOR_SIZE);
    eoff += 4;
    @memcpy(&cd_param_fifo, state_buf[eoff .. eoff + 16]);
    eoff += 16;
    @memcpy(&cd_resp_fifo, state_buf[eoff .. eoff + 16]);
    eoff += 16;
    @memcpy(&cd_pend_resp, state_buf[eoff .. eoff + 16]);

    const cd_buf_start = extra_start + 1024;
    @memcpy(&cd_data_buf, state_buf[cd_buf_start .. cd_buf_start + CDROM_SECTOR_SIZE]);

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
