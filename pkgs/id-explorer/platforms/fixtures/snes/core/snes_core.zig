// Clean-room Super Nintendo Entertainment System (SNES) WDC 65816 + LoROM + PPU core.
// Target: Zig 0.16.0 -> wasm32-freestanding (import-free, zero heap allocation).
// License: MIT (see NOTICE and pkgs/id-explorer/platforms/notices/snes.json).
// Zero proprietary Nintendo ROM/BIOS/SPC700 bytes.

const ABI_VERSION: u32 = 1;

const FB_WIDTH: u32 = 256;
const FB_HEIGHT: u32 = 224;
const FB_LEN: usize = @as(usize, FB_WIDTH) * @as(usize, FB_HEIGHT) * 4; // 229,376 bytes

const ROM_MIN: usize = 32_768; // 32 KiB
const ROM_CAP: usize = 1_048_576; // 1 MiB
const WRAM_LEN: usize = 131_072; // 128 KiB
const VRAM_LEN: usize = 65_536; // 64 KiB
const CGRAM_LEN: usize = 512; // 256 x BGR555
const OAM_LEN: usize = 544; // 544 bytes OAM
const SRAM_LEN: usize = 32_768; // 32 KiB cartridge SRAM

const CYCLES_PER_FRAME: u32 = 59_659; // 3.58 MHz / 60 Hz
const MAX_ALLOWED_FUEL: u32 = 2_000_000;

const AUDIO_SAMPLE_RATE: u32 = 44_100;
const AUDIO_FRAMES_PER_FRAME: usize = 735;
const ARAM_LEN: usize = 65_536; // 64 KiB SPC700 ARAM
const APU_STATE_LEN: usize = 1024;

const STATE_MAGIC: u32 = 0x534E4531; // "SNE1"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_LEN: usize = 256;
const STATE_LEN: usize = STATE_HEADER_LEN + WRAM_LEN + VRAM_LEN + CGRAM_LEN + OAM_LEN + SRAM_LEN + ARAM_LEN + APU_STATE_LEN;

// Error codes (returned negated from load_rom / step / run_frame / load_state)
const ERR_NONE: u32 = 0;
const ERR_TRUNCATED_ROM: u32 = 1;
const ERR_ROM_TOO_LARGE: u32 = 2;
const ERR_MISALIGNED_ROM: u32 = 3;
const ERR_UNSUPPORTED_HIROM: u32 = 4;
const ERR_BAD_CHECKSUM: u32 = 5;
const ERR_INVALID_RESET_VECTOR: u32 = 6;
const ERR_BAD_STATE: u32 = 7;
const ERR_FUEL_EXHAUSTED: u32 = 8;
const ERR_INVALID_OPCODE: u32 = 9;
const ERR_NOT_LOADED: u32 = 10;

// 65816 P status flags
const FLAG_C: u8 = 0x01;
const FLAG_Z: u8 = 0x02;
const FLAG_I: u8 = 0x04;
const FLAG_D: u8 = 0x08;
const FLAG_X: u8 = 0x10;
const FLAG_M: u8 = 0x20;
const FLAG_V: u8 = 0x40;
const FLAG_N: u8 = 0x80;

// Static linear-memory buffers (zero allocator)
var rom_buf: [ROM_CAP + 512]u8 align(4) = undefined;
var wram: [WRAM_LEN]u8 align(4) = undefined;
var vram: [VRAM_LEN]u8 align(4) = undefined;
var cgram: [CGRAM_LEN]u8 align(4) = undefined;
var oam: [OAM_LEN]u8 align(4) = undefined;
var sram: [SRAM_LEN]u8 align(4) = undefined;
var aram: [ARAM_LEN]u8 align(4) = undefined;
var audio_pcm: [AUDIO_FRAMES_PER_FRAME * 2]i16 align(4) = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
var audio_frames_ready: u32 = 0;
var fb_rgba: [FB_LEN]u8 align(4) = undefined;
var state_buf: [STATE_LEN]u8 align(4) = undefined;

// ROM & lifecycle state
var rom_loaded: bool = false;
var loaded_rom_len: u32 = 0;

// WDC 65816 CPU registers
var reg_a: u16 = 0;
var reg_x: u16 = 0;
var reg_y: u16 = 0;
var reg_sp: u16 = 0x01FF;
var reg_d: u16 = 0;
var reg_dbr: u8 = 0;
var reg_pbr: u8 = 0;
var reg_pc: u16 = 0x8000;
var reg_p: u8 = FLAG_M | FLAG_X | FLAG_I;
var emu_mode: bool = true;
var cpu_waiting: bool = false;
var cpu_halted: bool = false;

// PPU & MMIO state
var ppu_inidisp: u8 = 0x80; // forced blank on reset
var ppu_obsel: u8 = 0; // $2101
var ppu_oamadd_reload: u16 = 0; // $2102/$2103 (9-bit word addr)
var ppu_oamadd_internal: u16 = 0; // 10-bit byte addr
var ppu_oam_prio_rot: bool = false; // $2103 bit 7
var ppu_oam_lsb: u8 = 0; // $2104 low-byte latch
var ppu_bgmode: u8 = 0x01; // $2105
var ppu_bgsc: [4]u8 = [_]u8{ 0, 0, 0, 0 }; // $2107..$210A
var ppu_bg12nba: u8 = 0; // $210B
var ppu_bg34nba: u8 = 0; // $210C
var ppu_bg_hofs: [4]u16 = [_]u16{ 0, 0, 0, 0 }; // $210D/$210F/$2111/$2113
var ppu_bg_vofs: [4]u16 = [_]u16{ 0, 0, 0, 0 }; // $210E/$2110/$2112/$2114
var ppu_bgofs_latch: u8 = 0; // Shared BGnHOFS/BGnVOFS previous byte latch
var ppu_bghofs_latch: u8 = 0; // Fine horizontal scroll latch (bits 0..2)
var ppu_vmain: u8 = 0x80;
var ppu_vmadd: u16 = 0;
var ppu_m7sel: u8 = 0; // $211A
var ppu_m7_latch: u8 = 0; // Shared write-twice latch for $210D/$210E/$211B-$2120
var ppu_m7a: i16 = 0; // $211B (signed 8.8)
var ppu_m7b: i16 = 0; // $211C (signed 8.8)
var ppu_m7c: i16 = 0; // $211D (signed 8.8)
var ppu_m7d: i16 = 0; // $211E (signed 8.8)
var ppu_m7x: i16 = 0; // $211F (13-bit signed center X)
var ppu_m7y: i16 = 0; // $2120 (13-bit signed center Y)
var ppu_m7_hofs: i16 = 0; // $210D (13-bit signed Mode 7 H scroll)
var ppu_m7_vofs: i16 = 0; // $210E (13-bit signed Mode 7 V scroll)
var ppu_mpy_result: i32 = 0; // 24-bit signed M7A * (M7B >> 8) at $2134..$2136
var ppu_cgadd: u8 = 0;
var ppu_cg_latch: u8 = 0;
var ppu_cg_lsb: u8 = 0;
var ppu_tm: u8 = 0;
var reg_nmitimen: u8 = 0;
var reg_rdnmi: u8 = 0x02;
var reg_hvbjoy: u8 = 0;

// Input & telemetry
var input_mask: u32 = 0;
var total_cycles: u64 = 0;
var frame_count: u32 = 0;
var last_error: u32 = ERR_NONE;
var fuel_used: u32 = 0;
var budget_misses: u32 = 0;
var frame_dirty: bool = false;

// SNES APU (Full 256-Opcode SPC700 + Timers + S-DSP 8-Voice BRR ADPCM) State
const DspVoice = struct {
    brr_addr: u16 = 0,
    pitch_counter: u32 = 0,
    sample_idx: u8 = 16,
    old1: i32 = 0,
    old2: i32 = 0,
    env: i32 = 0, // 0..2047 (11-bit S-DSP envelope)
    env_mode: u8 = 0, // 0=off, 1=attack, 2=decay, 3=sustain, 4=release, 5=gain
    env_cnt: u16 = 0,
    active: bool = false,
    out_sample: i16 = 0,
    decoded: [16]i16 = [_]i16{0} ** 16,
};

// SPC700 PSW flag masks
const SPC_C: u8 = 0x01;
const SPC_Z: u8 = 0x02;
const SPC_I: u8 = 0x04;
const SPC_H: u8 = 0x08;
const SPC_B: u8 = 0x10;
const SPC_P: u8 = 0x20;
const SPC_V: u8 = 0x40;
const SPC_N: u8 = 0x80;

const SPC_CYCLES_PER_FRAME: i32 = 17_067; // 1.024 MHz / 60 Hz

var apu_in: [4]u8 = [_]u8{ 0, 0, 0, 0 }; // CPU -> SPC ($2140..$2143)
var apu_out: [4]u8 = [_]u8{ 0xAA, 0xBB, 0, 0 }; // SPC -> CPU ($2140..$2143)
var apu_ipl_state: u8 = 0; // 0=ready, 1=transfer, 2=running
var apu_ipl_addr: u16 = 0;
var apu_ipl_counter: u8 = 0;
var spc_pc: u16 = 0;
var spc_a: u8 = 0;
var spc_x: u8 = 0;
var spc_y: u8 = 0;
var spc_sp: u8 = 0xEF;
var spc_psw: u8 = 0x02;
var spc_dsp_addr: u8 = 0;
var spc_control: u8 = 0x80;
var spc_sleeping: bool = false;
var spc_stopped: bool = false;
var spc_executed_non_nop: bool = false;
var spc_cyc_accum: i32 = 0;
var spc_timer_target: [3]u8 = [_]u8{ 0, 0, 0 };
var spc_timer_prescale: [3]u16 = [_]u16{ 0, 0, 0 };
var spc_timer_stage2: [3]u8 = [_]u8{ 0, 0, 0 };
var spc_timer_out: [3]u8 = [_]u8{ 0, 0, 0 };

var dsp_regs: [128]u8 = [_]u8{0} ** 128;
var dsp_voices: [8]DspVoice = [_]DspVoice{.{}} ** 8;
var dsp_noise_lfsr: i16 = 0x4000;
var dsp_noise_cnt: u16 = 0;
var dsp_resample_phase: u32 = 0; // 16.16 FP: 32000 / 44100 = 47552 / 65536
var dsp_prev_l: i16 = 0;
var dsp_prev_r: i16 = 0;
var dsp_cur_l: i16 = 0;
var dsp_cur_r: i16 = 0;

const DSP_RATE_TABLE: [32]u16 = .{
    0,    2048, 1536, 1280, 1024, 768, 640, 512,
    384,  320,  256,  192,  160,  128, 96,  80,
    64,   48,   40,   32,   24,   20,  16,  12,
    10,   8,    6,    5,    4,    3,   2,   1,
};
const DSP_RESAMPLE_STEP_FP: u32 = 47_552; // (32_000 << 16) / 44_100

inline fn isM8() bool {
    return emu_mode or ((reg_p & FLAG_M) != 0);
}

inline fn isX8() bool {
    return emu_mode or ((reg_p & FLAG_X) != 0);
}

inline fn enforceModeInvariants() void {
    if (emu_mode) {
        reg_p |= (FLAG_M | FLAG_X);
        reg_sp = 0x0100 | (reg_sp & 0x00FF);
        reg_x &= 0x00FF;
        reg_y &= 0x00FF;
    } else if ((reg_p & FLAG_X) != 0) {
        reg_x &= 0x00FF;
        reg_y &= 0x00FF;
    }
}

inline fn setFlag(flag: u8, cond: bool) void {
    if (cond) {
        reg_p |= flag;
    } else {
        reg_p &= ~flag;
    }
}

inline fn setNZ8(v: u8) void {
    setFlag(FLAG_Z, v == 0);
    setFlag(FLAG_N, (v & 0x80) != 0);
}

inline fn setNZ16(v: u16) void {
    setFlag(FLAG_Z, v == 0);
    setFlag(FLAG_N, (v & 0x8000) != 0);
}

inline fn readU16LE(buf: []const u8, off: usize) u16 {
    return @as(u16, buf[off]) | (@as(u16, buf[off + 1]) << 8);
}

inline fn writeU16LE(buf: []u8, off: usize, v: u16) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
}

inline fn readU32LE(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

inline fn writeU32LE(buf: []u8, off: usize, v: u32) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
    buf[off + 2] = @truncate(v >> 16);
    buf[off + 3] = @truncate(v >> 24);
}

fn joy1Word() u16 {
    // Host input_mask active-high bits:
    // 0:B 1:Y 2:Select 3:Start 4:Up 5:Down 6:Left 7:Right 8:A 9:X 10:L 11:R
    // SNES JOY1 ($4218=low, $4219=high):
    // bit 15:B, 14:Y, 13:Select, 12:Start, 11:Up, 10:Down, 9:Left, 8:Right,
    // bit 7:A, 6:X, 5:L, 4:R, 3..0:0
    var w: u16 = 0;
    if ((input_mask & (1 << 0)) != 0) w |= (1 << 15); // B
    if ((input_mask & (1 << 1)) != 0) w |= (1 << 14); // Y
    if ((input_mask & (1 << 2)) != 0) w |= (1 << 13); // Select
    if ((input_mask & (1 << 3)) != 0) w |= (1 << 12); // Start
    if ((input_mask & (1 << 4)) != 0) w |= (1 << 11); // Up
    if ((input_mask & (1 << 5)) != 0) w |= (1 << 10); // Down
    if ((input_mask & (1 << 6)) != 0) w |= (1 << 9); // Left
    if ((input_mask & (1 << 7)) != 0) w |= (1 << 8); // Right
    if ((input_mask & (1 << 8)) != 0) w |= (1 << 7); // A
    if ((input_mask & (1 << 9)) != 0) w |= (1 << 6); // X
    if ((input_mask & (1 << 10)) != 0) w |= (1 << 5); // L
    if ((input_mask & (1 << 11)) != 0) w |= (1 << 4); // R
    return w;
}

fn vramStep() u16 {
    return switch (ppu_vmain & 0x03) {
        0 => 1,
        1 => 32,
        else => 128,
    };
}

fn readRomLoRom(bank: u8, addr: u16) u8 {
    if (loaded_rom_len == 0) return 0;
    const b: u32 = @as(u32, bank & 0x7F);
    const off: u32 = b * 0x8000 + @as(u32, addr & 0x7FFF);
    return rom_buf[off % loaded_rom_len];
}

inline fn signExtend13(v: u16) i16 {
    return if ((v & 0x1000) != 0) @bitCast(v | 0xE000) else @bitCast(v & 0x1FFF);
}

inline fn updateM7Multiply() void {
    const m7b_u: u16 = @bitCast(ppu_m7b);
    const m7b_hi: i8 = @bitCast(@as(u8, @truncate(m7b_u >> 8)));
    ppu_mpy_result = @as(i32, ppu_m7a) * @as(i32, m7b_hi);
}

inline fn writeBgHofs(layer: usize, val: u8) void {
    ppu_bg_hofs[layer] = ((@as(u16, val) << 8) | (@as(u16, ppu_bgofs_latch) & 0xF8) | (@as(u16, ppu_bghofs_latch) & 0x07)) & 0x03FF;
    ppu_bgofs_latch = val;
    ppu_bghofs_latch = val;
}

inline fn writeBgVofs(layer: usize, val: u8) void {
    ppu_bg_vofs[layer] = ((@as(u16, val) << 8) | @as(u16, ppu_bgofs_latch)) & 0x03FF;
    ppu_bgofs_latch = val;
}

fn readBus(bank: u8, addr: u16) u8 {
    if (bank == 0x7E) {
        return wram[addr];
    }
    if (bank == 0x7F) {
        return wram[0x10000 + @as(usize, addr)];
    }
    if (bank >= 0x70 and bank <= 0x7D and addr < 0x8000) {
        return sram[addr & 0x7FFF];
    }
    const low_bank = bank & 0x7F;
    if (low_bank <= 0x3F) {
        if (addr < 0x2000) {
            return wram[addr];
        }
        if (addr >= 0x2100 and addr <= 0x213F) {
            return switch (addr) {
                0x2134 => @truncate(@as(u32, @bitCast(ppu_mpy_result))),
                0x2135 => @truncate(@as(u32, @bitCast(ppu_mpy_result)) >> 8),
                0x2136 => @truncate(@as(u32, @bitCast(ppu_mpy_result)) >> 16),
                0x2138 => blk: {
                    const v = if (ppu_oamadd_internal < 512)
                        oam[ppu_oamadd_internal]
                    else
                        oam[512 + (ppu_oamadd_internal & 0x1F)];
                    ppu_oamadd_internal = (ppu_oamadd_internal + 1) & 0x3FF;
                    break :blk v;
                },
                0x2139 => vram[@as(usize, ppu_vmadd & 0x7FFF) * 2],
                0x213A => vram[@as(usize, ppu_vmadd & 0x7FFF) * 2 + 1],
                0x213E => 0x01,
                0x213F => 0x01,
                else => 0,
            };
        }
        if (addr >= 0x2140 and addr <= 0x217F) {
            return apu_out[addr & 3];
        }
        if (addr >= 0x4200 and addr <= 0x421F) {
            return switch (addr) {
                0x4210 => blk: {
                    const v = reg_rdnmi;
                    reg_rdnmi &= 0x7F;
                    break :blk v;
                },
                0x4212 => reg_hvbjoy,
                0x4218 => @truncate(joy1Word()),
                0x4219 => @truncate(joy1Word() >> 8),
                else => 0,
            };
        }
        if (addr >= 0x8000) {
            return readRomLoRom(bank, addr);
        }
        return 0;
    }
    return readRomLoRom(bank, addr);
}

fn writeBus(bank: u8, addr: u16, val: u8) void {
    if (bank == 0x7E) {
        wram[addr] = val;
        return;
    }
    if (bank == 0x7F) {
        wram[0x10000 + @as(usize, addr)] = val;
        return;
    }
    if (bank >= 0x70 and bank <= 0x7D and addr < 0x8000) {
        sram[addr & 0x7FFF] = val;
        return;
    }
    const low_bank = bank & 0x7F;
    if (low_bank <= 0x3F) {
        if (addr < 0x2000) {
            wram[addr] = val;
            return;
        }
        if (addr >= 0x2100 and addr <= 0x213F) {
            switch (addr) {
                0x2100 => ppu_inidisp = val,
                0x2101 => ppu_obsel = val,
                0x2102 => {
                    ppu_oamadd_reload = (ppu_oamadd_reload & 0x0100) | @as(u16, val);
                    ppu_oamadd_internal = (ppu_oamadd_reload & 0x01FF) << 1;
                },
                0x2103 => {
                    ppu_oamadd_reload = (ppu_oamadd_reload & 0x00FF) | (@as(u16, val & 0x01) << 8);
                    ppu_oam_prio_rot = (val & 0x80) != 0;
                    ppu_oamadd_internal = (ppu_oamadd_reload & 0x01FF) << 1;
                },
                0x2104 => {
                    if (ppu_oamadd_internal < 512) {
                        if ((ppu_oamadd_internal & 1) == 0) {
                            ppu_oam_lsb = val;
                        } else {
                            oam[ppu_oamadd_internal - 1] = ppu_oam_lsb;
                            oam[ppu_oamadd_internal] = val;
                        }
                    } else {
                        oam[512 + (ppu_oamadd_internal & 0x1F)] = val;
                    }
                    ppu_oamadd_internal = (ppu_oamadd_internal + 1) & 0x3FF;
                },
                0x2105 => ppu_bgmode = val,
                0x2107 => ppu_bgsc[0] = val,
                0x2108 => ppu_bgsc[1] = val,
                0x2109 => ppu_bgsc[2] = val,
                0x210A => ppu_bgsc[3] = val,
                0x210B => ppu_bg12nba = val,
                0x210C => ppu_bg34nba = val,
                0x210D => {
                    writeBgHofs(0, val);
                    ppu_m7_hofs = signExtend13((@as(u16, val) << 8) | @as(u16, ppu_m7_latch));
                    ppu_m7_latch = val;
                },
                0x210E => {
                    writeBgVofs(0, val);
                    ppu_m7_vofs = signExtend13((@as(u16, val) << 8) | @as(u16, ppu_m7_latch));
                    ppu_m7_latch = val;
                },
                0x210F => writeBgHofs(1, val),
                0x2110 => writeBgVofs(1, val),
                0x2111 => writeBgHofs(2, val),
                0x2112 => writeBgVofs(2, val),
                0x2113 => writeBgHofs(3, val),
                0x2114 => writeBgVofs(3, val),
                0x2115 => ppu_vmain = val,
                0x2116 => ppu_vmadd = (ppu_vmadd & 0xFF00) | val,
                0x2117 => ppu_vmadd = (ppu_vmadd & 0x00FF) | (@as(u16, val) << 8),
                0x2118 => {
                    const idx = @as(usize, ppu_vmadd & 0x7FFF) * 2;
                    vram[idx] = val;
                    if ((ppu_vmain & 0x80) == 0) {
                        ppu_vmadd = (ppu_vmadd +% vramStep()) & 0x7FFF;
                    }
                },
                0x2119 => {
                    const idx = @as(usize, ppu_vmadd & 0x7FFF) * 2 + 1;
                    vram[idx] = val;
                    if ((ppu_vmain & 0x80) != 0) {
                        ppu_vmadd = (ppu_vmadd +% vramStep()) & 0x7FFF;
                    }
                },
                0x211A => ppu_m7sel = val,
                0x211B => {
                    ppu_m7a = @bitCast((@as(u16, val) << 8) | @as(u16, ppu_m7_latch));
                    ppu_m7_latch = val;
                    updateM7Multiply();
                },
                0x211C => {
                    ppu_m7b = @bitCast((@as(u16, val) << 8) | @as(u16, ppu_m7_latch));
                    ppu_m7_latch = val;
                    updateM7Multiply();
                },
                0x211D => {
                    ppu_m7c = @bitCast((@as(u16, val) << 8) | @as(u16, ppu_m7_latch));
                    ppu_m7_latch = val;
                },
                0x211E => {
                    ppu_m7d = @bitCast((@as(u16, val) << 8) | @as(u16, ppu_m7_latch));
                    ppu_m7_latch = val;
                },
                0x211F => {
                    ppu_m7x = signExtend13((@as(u16, val) << 8) | @as(u16, ppu_m7_latch));
                    ppu_m7_latch = val;
                },
                0x2120 => {
                    ppu_m7y = signExtend13((@as(u16, val) << 8) | @as(u16, ppu_m7_latch));
                    ppu_m7_latch = val;
                },
                0x2121 => {
                    ppu_cgadd = val;
                    ppu_cg_latch = 0;
                },
                0x2122 => {
                    if (ppu_cg_latch == 0) {
                        ppu_cg_lsb = val;
                        ppu_cg_latch = 1;
                    } else {
                        const idx = @as(usize, ppu_cgadd) * 2;
                        cgram[idx] = ppu_cg_lsb;
                        cgram[idx + 1] = val & 0x7F;
                        ppu_cgadd +%= 1;
                        ppu_cg_latch = 0;
                    }
                },
                0x212C => ppu_tm = val,
                else => {},
            }
            return;
        }
        if (addr >= 0x2140 and addr <= 0x217F) {
            apuWritePort(@truncate(addr & 3), val);
            return;
        }
        if (addr >= 0x4200 and addr <= 0x421F) {
            if (addr == 0x4200) {
                reg_nmitimen = val;
            }
            return;
        }
    }
}

inline fn readBus16(bank: u8, addr: u16) u16 {
    const lo = readBus(bank, addr);
    const hi = readBus(bank, addr +% 1);
    return @as(u16, lo) | (@as(u16, hi) << 8);
}

inline fn writeBus16(bank: u8, addr: u16, v: u16) void {
    writeBus(bank, addr, @truncate(v));
    writeBus(bank, addr +% 1, @truncate(v >> 8));
}

inline fn fetch8() u8 {
    const v = readBus(reg_pbr, reg_pc);
    reg_pc +%= 1;
    return v;
}

inline fn fetch16() u16 {
    const lo = fetch8();
    const hi = fetch8();
    return @as(u16, lo) | (@as(u16, hi) << 8);
}

inline fn push8(v: u8) void {
    writeBus(0x00, reg_sp, v);
    if (emu_mode) {
        reg_sp = 0x0100 | ((reg_sp -% 1) & 0x00FF);
    } else {
        reg_sp -%= 1;
    }
}

inline fn pull8() u8 {
    if (emu_mode) {
        reg_sp = 0x0100 | ((reg_sp +% 1) & 0x00FF);
    } else {
        reg_sp +%= 1;
    }
    return readBus(0x00, reg_sp);
}

inline fn push16(v: u16) void {
    push8(@truncate(v >> 8));
    push8(@truncate(v));
}

inline fn pull16() u16 {
    const lo = pull8();
    const hi = pull8();
    return @as(u16, lo) | (@as(u16, hi) << 8);
}

fn doAdc(val: u16) void {
    const carry: u32 = if ((reg_p & FLAG_C) != 0) 1 else 0;
    if (isM8()) {
        const a: u32 = reg_a & 0xFF;
        const b: u32 = val & 0xFF;
        const sum: u32 = a + b + carry;
        const res: u8 = @truncate(sum);
        setFlag(FLAG_C, sum > 0xFF);
        setFlag(FLAG_V, ((~(a ^ b) & (a ^ sum)) & 0x80) != 0);
        reg_a = (reg_a & 0xFF00) | res;
        setNZ8(res);
    } else {
        const a: u32 = reg_a;
        const b: u32 = val;
        const sum: u32 = a + b + carry;
        const res: u16 = @truncate(sum);
        setFlag(FLAG_C, sum > 0xFFFF);
        setFlag(FLAG_V, ((~(a ^ b) & (a ^ sum)) & 0x8000) != 0);
        reg_a = res;
        setNZ16(res);
    }
}

fn doSbc(val: u16) void {
    if (isM8()) {
        doAdc((val ^ 0xFF) & 0xFF);
    } else {
        doAdc(val ^ 0xFFFF);
    }
}

fn doCmp(lhs: u16, rhs: u16, is8: bool) void {
    if (is8) {
        const a: u8 = @truncate(lhs);
        const b: u8 = @truncate(rhs);
        const res: u8 = a -% b;
        setFlag(FLAG_C, a >= b);
        setNZ8(res);
    } else {
        const res: u16 = lhs -% rhs;
        setFlag(FLAG_C, lhs >= rhs);
        setNZ16(res);
    }
}

fn readVal(bank: u8, addr: u16, is8: bool) u16 {
    if (is8) return readBus(bank, addr);
    return readBus16(bank, addr);
}

fn writeVal(bank: u8, addr: u16, val: u16, is8: bool) void {
    if (is8) {
        writeBus(bank, addr, @truncate(val));
    } else {
        writeBus16(bank, addr, val);
    }
}

const EffAddr = struct { bank: u8, addr: u16 };

fn addrDp() EffAddr {
    const off = fetch8();
    return .{ .bank = 0x00, .addr = reg_d +% off };
}

fn addrDpX() EffAddr {
    const off = fetch8();
    return .{ .bank = 0x00, .addr = reg_d +% off +% reg_x };
}

fn addrDpY() EffAddr {
    const off = fetch8();
    return .{ .bank = 0x00, .addr = reg_d +% off +% reg_y };
}

fn addrAbs() EffAddr {
    return .{ .bank = reg_dbr, .addr = fetch16() };
}

fn addrAbsX() EffAddr {
    const base = fetch16();
    const sum: u32 = @as(u32, base) + @as(u32, reg_x);
    return .{ .bank = reg_dbr +% @as(u8, @truncate(sum >> 16)), .addr = @truncate(sum) };
}

fn addrAbsY() EffAddr {
    const base = fetch16();
    const sum: u32 = @as(u32, base) + @as(u32, reg_y);
    return .{ .bank = reg_dbr +% @as(u8, @truncate(sum >> 16)), .addr = @truncate(sum) };
}

fn addrLong() EffAddr {
    const addr = fetch16();
    const bank = fetch8();
    return .{ .bank = bank, .addr = addr };
}

fn addrLongX() EffAddr {
    const addr = fetch16();
    const bank = fetch8();
    const sum: u32 = (@as(u32, bank) << 16) + @as(u32, addr) + @as(u32, reg_x);
    return .{ .bank = @truncate(sum >> 16), .addr = @truncate(sum) };
}

fn addrIndY() EffAddr {
    const dp = reg_d +% fetch8();
    const ptr = readBus16(0x00, dp);
    const sum: u32 = @as(u32, ptr) + @as(u32, reg_y);
    return .{ .bank = reg_dbr +% @as(u8, @truncate(sum >> 16)), .addr = @truncate(sum) };
}

fn addrInd() EffAddr {
    const dp = reg_d +% fetch8();
    const ptr = readBus16(0x00, dp);
    return .{ .bank = reg_dbr, .addr = ptr };
}

fn branchIf(cond: bool) u32 {
    const rel: i8 = @bitCast(fetch8());
    if (cond) {
        const delta: i32 = @as(i32, rel);
        const next: i32 = @as(i32, reg_pc) + delta;
        reg_pc = @truncate(@as(u32, @bitCast(next)));
        return 3;
    }
    return 2;
}

fn dispatchNmi() void {
    cpu_waiting = false;
    if (!emu_mode) {
        push8(reg_pbr);
    }
    push16(reg_pc);
    push8(reg_p);
    reg_p |= FLAG_I;
    reg_p &= ~FLAG_D;
    reg_pbr = 0;
    const vec_addr: u16 = if (emu_mode) 0xFFFA else 0xFFEA;
    reg_pc = readBus16(0x00, vec_addr);
    total_cycles += 8;
}

fn stepOneCpu() i32 {
    if (!rom_loaded) {
        last_error = ERR_NOT_LOADED;
        return -@as(i32, ERR_NOT_LOADED);
    }
    if (cpu_halted) {
        return 0;
    }
    if (cpu_waiting) {
        total_cycles += 2;
        return 2;
    }

    const op = fetch8();
    var cyc: u32 = 2;

    switch (op) {
        // --- Control / Flags ---
        0xEA => cyc = 2, // NOP
        0x18 => {
            setFlag(FLAG_C, false);
            cyc = 2;
        }, // CLC
        0x38 => {
            setFlag(FLAG_C, true);
            cyc = 2;
        }, // SEC
        0x58 => {
            setFlag(FLAG_I, false);
            cyc = 2;
        }, // CLI
        0x78 => {
            setFlag(FLAG_I, true);
            cyc = 2;
        }, // SEI
        0xD8 => {
            setFlag(FLAG_D, false);
            cyc = 2;
        }, // CLD
        0xF8 => {
            setFlag(FLAG_D, true);
            cyc = 2;
        }, // SED
        0xB8 => {
            setFlag(FLAG_V, false);
            cyc = 2;
        }, // CLV
        0xFB => {
            // XCE: exchange Carry and Emulation flags
            const old_c = (reg_p & FLAG_C) != 0;
            setFlag(FLAG_C, emu_mode);
            emu_mode = old_c;
            enforceModeInvariants();
            cyc = 2;
        },
        0xC2 => {
            // REP #imm8
            const mask = fetch8();
            reg_p &= ~mask;
            enforceModeInvariants();
            cyc = 3;
        },
        0xE2 => {
            // SEP #imm8
            const mask = fetch8();
            reg_p |= mask;
            enforceModeInvariants();
            cyc = 3;
        },
        0xCB => {
            // WAI
            cpu_waiting = true;
            cyc = 3;
        },
        0xDB => {
            // STP
            cpu_halted = true;
            cyc = 3;
        },
        0xEB => {
            // XBA
            reg_a = ((reg_a & 0x00FF) << 8) | ((reg_a >> 8) & 0x00FF);
            setNZ8(@truncate(reg_a));
            cyc = 3;
        },

        // --- LDA ---
        0xA9 => {
            if (isM8()) {
                const v = fetch8();
                reg_a = (reg_a & 0xFF00) | v;
                setNZ8(v);
                cyc = 2;
            } else {
                reg_a = fetch16();
                setNZ16(reg_a);
                cyc = 3;
            }
        },
        0xA5, 0xB5, 0xAD, 0xBD, 0xB9, 0xAF, 0xBF, 0xB1, 0xB2 => {
            const ea = switch (op) {
                0xA5 => addrDp(),
                0xB5 => addrDpX(),
                0xAD => addrAbs(),
                0xBD => addrAbsX(),
                0xB9 => addrAbsY(),
                0xAF => addrLong(),
                0xBF => addrLongX(),
                0xB1 => addrIndY(),
                else => addrInd(),
            };
            const v = readVal(ea.bank, ea.addr, isM8());
            if (isM8()) {
                reg_a = (reg_a & 0xFF00) | (v & 0xFF);
                setNZ8(@truncate(v));
            } else {
                reg_a = v;
                setNZ16(v);
            }
            cyc = 4;
        },

        // --- LDX ---
        0xA2 => {
            if (isX8()) {
                reg_x = fetch8();
                setNZ8(@truncate(reg_x));
                cyc = 2;
            } else {
                reg_x = fetch16();
                setNZ16(reg_x);
                cyc = 3;
            }
        },
        0xA6, 0xB6, 0xAE, 0xBE => {
            const ea = switch (op) {
                0xA6 => addrDp(),
                0xB6 => addrDpY(),
                0xAE => addrAbs(),
                else => addrAbsY(),
            };
            const v = readVal(ea.bank, ea.addr, isX8());
            if (isX8()) {
                reg_x = v & 0xFF;
                setNZ8(@truncate(v));
            } else {
                reg_x = v;
                setNZ16(v);
            }
            cyc = 4;
        },

        // --- LDY ---
        0xA0 => {
            if (isX8()) {
                reg_y = fetch8();
                setNZ8(@truncate(reg_y));
                cyc = 2;
            } else {
                reg_y = fetch16();
                setNZ16(reg_y);
                cyc = 3;
            }
        },
        0xA4, 0xB4, 0xAC, 0xBC => {
            const ea = switch (op) {
                0xA4 => addrDp(),
                0xB4 => addrDpX(),
                0xAC => addrAbs(),
                else => addrAbsX(),
            };
            const v = readVal(ea.bank, ea.addr, isX8());
            if (isX8()) {
                reg_y = v & 0xFF;
                setNZ8(@truncate(v));
            } else {
                reg_y = v;
                setNZ16(v);
            }
            cyc = 4;
        },

        // --- STA ---
        0x85, 0x95, 0x8D, 0x9D, 0x99, 0x8F, 0x9F, 0x91, 0x92 => {
            const ea = switch (op) {
                0x85 => addrDp(),
                0x95 => addrDpX(),
                0x8D => addrAbs(),
                0x9D => addrAbsX(),
                0x99 => addrAbsY(),
                0x8F => addrLong(),
                0x9F => addrLongX(),
                0x91 => addrIndY(),
                else => addrInd(),
            };
            writeVal(ea.bank, ea.addr, reg_a, isM8());
            cyc = 4;
        },

        // --- STX ---
        0x86, 0x96, 0x8E => {
            const ea = switch (op) {
                0x86 => addrDp(),
                0x96 => addrDpY(),
                else => addrAbs(),
            };
            writeVal(ea.bank, ea.addr, reg_x, isX8());
            cyc = 4;
        },

        // --- STY ---
        0x84, 0x94, 0x8C => {
            const ea = switch (op) {
                0x84 => addrDp(),
                0x94 => addrDpX(),
                else => addrAbs(),
            };
            writeVal(ea.bank, ea.addr, reg_y, isX8());
            cyc = 4;
        },

        // --- STZ ---
        0x64, 0x74, 0x9C, 0x9E => {
            const ea = switch (op) {
                0x64 => addrDp(),
                0x74 => addrDpX(),
                0x9C => addrAbs(),
                else => addrAbsX(),
            };
            writeVal(ea.bank, ea.addr, 0, isM8());
            cyc = 4;
        },

        // --- Transfers ---
        0xAA => {
            // TAX
            if (isX8()) {
                reg_x = reg_a & 0xFF;
                setNZ8(@truncate(reg_x));
            } else {
                reg_x = reg_a;
                setNZ16(reg_x);
            }
            cyc = 2;
        },
        0xA8 => {
            // TAY
            if (isX8()) {
                reg_y = reg_a & 0xFF;
                setNZ8(@truncate(reg_y));
            } else {
                reg_y = reg_a;
                setNZ16(reg_y);
            }
            cyc = 2;
        },
        0x8A => {
            // TXA
            if (isM8()) {
                reg_a = (reg_a & 0xFF00) | (reg_x & 0xFF);
                setNZ8(@truncate(reg_a));
            } else {
                reg_a = reg_x;
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x98 => {
            // TYA
            if (isM8()) {
                reg_a = (reg_a & 0xFF00) | (reg_y & 0xFF);
                setNZ8(@truncate(reg_a));
            } else {
                reg_a = reg_y;
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0xBA => {
            // TSX
            if (isX8()) {
                reg_x = reg_sp & 0xFF;
                setNZ8(@truncate(reg_x));
            } else {
                reg_x = reg_sp;
                setNZ16(reg_x);
            }
            cyc = 2;
        },
        0x9A => {
            // TXS
            if (emu_mode) {
                reg_sp = 0x0100 | (reg_x & 0xFF);
            } else {
                reg_sp = reg_x;
            }
            cyc = 2;
        },
        0x9B => {
            // TXY
            reg_y = if (isX8()) (reg_x & 0xFF) else reg_x;
            if (isX8()) setNZ8(@truncate(reg_y)) else setNZ16(reg_y);
            cyc = 2;
        },
        0xBB => {
            // TYX
            reg_x = if (isX8()) (reg_y & 0xFF) else reg_y;
            if (isX8()) setNZ8(@truncate(reg_x)) else setNZ16(reg_x);
            cyc = 2;
        },
        0x5B => {
            // TCD
            reg_d = reg_a;
            setNZ16(reg_d);
            cyc = 2;
        },
        0x7B => {
            // TDC
            reg_a = reg_d;
            setNZ16(reg_a);
            cyc = 2;
        },
        0x1B => {
            // TCS
            reg_sp = if (emu_mode) (0x0100 | (reg_a & 0xFF)) else reg_a;
            cyc = 2;
        },
        0x3B => {
            // TSC
            reg_a = reg_sp;
            setNZ16(reg_a);
            cyc = 2;
        },

        // --- Stack ---
        0x48 => {
            if (isM8()) push8(@truncate(reg_a)) else push16(reg_a);
            cyc = 3;
        },
        0x68 => {
            if (isM8()) {
                const v = pull8();
                reg_a = (reg_a & 0xFF00) | v;
                setNZ8(v);
            } else {
                reg_a = pull16();
                setNZ16(reg_a);
            }
            cyc = 4;
        },
        0xDA => {
            if (isX8()) push8(@truncate(reg_x)) else push16(reg_x);
            cyc = 3;
        },
        0xFA => {
            if (isX8()) {
                reg_x = pull8();
                setNZ8(@truncate(reg_x));
            } else {
                reg_x = pull16();
                setNZ16(reg_x);
            }
            cyc = 4;
        },
        0x5A => {
            if (isX8()) push8(@truncate(reg_y)) else push16(reg_y);
            cyc = 3;
        },
        0x7A => {
            if (isX8()) {
                reg_y = pull8();
                setNZ8(@truncate(reg_y));
            } else {
                reg_y = pull16();
                setNZ16(reg_y);
            }
            cyc = 4;
        },
        0x08 => {
            push8(reg_p);
            cyc = 3;
        },
        0x28 => {
            reg_p = pull8();
            enforceModeInvariants();
            cyc = 4;
        },
        0x8B => {
            push8(reg_dbr);
            cyc = 3;
        },
        0xAB => {
            reg_dbr = pull8();
            setNZ8(reg_dbr);
            cyc = 4;
        },
        0x4B => {
            push8(reg_pbr);
            cyc = 3;
        },
        0x0B => {
            push16(reg_d);
            cyc = 4;
        },
        0x2B => {
            reg_d = pull16();
            setNZ16(reg_d);
            cyc = 5;
        },

        // --- ALU: ADC ---
        0x69 => {
            const v: u16 = if (isM8()) fetch8() else fetch16();
            doAdc(v);
            cyc = 2;
        },
        0x65, 0x75, 0x6D, 0x7D, 0x79, 0x6F => {
            const ea = switch (op) {
                0x65 => addrDp(),
                0x75 => addrDpX(),
                0x6D => addrAbs(),
                0x7D => addrAbsX(),
                0x79 => addrAbsY(),
                else => addrLong(),
            };
            doAdc(readVal(ea.bank, ea.addr, isM8()));
            cyc = 4;
        },

        // --- ALU: SBC ---
        0xE9 => {
            const v: u16 = if (isM8()) fetch8() else fetch16();
            doSbc(v);
            cyc = 2;
        },
        0xE5, 0xF5, 0xED, 0xFD, 0xF9, 0xEF => {
            const ea = switch (op) {
                0xE5 => addrDp(),
                0xF5 => addrDpX(),
                0xED => addrAbs(),
                0xFD => addrAbsX(),
                0xF9 => addrAbsY(),
                else => addrLong(),
            };
            doSbc(readVal(ea.bank, ea.addr, isM8()));
            cyc = 4;
        },

        // --- ALU: AND ---
        0x29 => {
            if (isM8()) {
                const v = (@as(u8, @truncate(reg_a))) & fetch8();
                reg_a = (reg_a & 0xFF00) | v;
                setNZ8(v);
            } else {
                reg_a &= fetch16();
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x25, 0x35, 0x2D, 0x3D, 0x39, 0x2F => {
            const ea = switch (op) {
                0x25 => addrDp(),
                0x35 => addrDpX(),
                0x2D => addrAbs(),
                0x3D => addrAbsX(),
                0x39 => addrAbsY(),
                else => addrLong(),
            };
            const v = readVal(ea.bank, ea.addr, isM8());
            if (isM8()) {
                const r: u8 = @truncate(reg_a & v);
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                reg_a &= v;
                setNZ16(reg_a);
            }
            cyc = 4;
        },

        // --- ALU: ORA ---
        0x09 => {
            if (isM8()) {
                const v = (@as(u8, @truncate(reg_a))) | fetch8();
                reg_a = (reg_a & 0xFF00) | v;
                setNZ8(v);
            } else {
                reg_a |= fetch16();
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x05, 0x15, 0x0D, 0x1D, 0x19, 0x0F => {
            const ea = switch (op) {
                0x05 => addrDp(),
                0x15 => addrDpX(),
                0x0D => addrAbs(),
                0x1D => addrAbsX(),
                0x19 => addrAbsY(),
                else => addrLong(),
            };
            const v = readVal(ea.bank, ea.addr, isM8());
            if (isM8()) {
                const r: u8 = @truncate(reg_a | v);
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                reg_a |= v;
                setNZ16(reg_a);
            }
            cyc = 4;
        },

        // --- ALU: EOR ---
        0x49 => {
            if (isM8()) {
                const v = (@as(u8, @truncate(reg_a))) ^ fetch8();
                reg_a = (reg_a & 0xFF00) | v;
                setNZ8(v);
            } else {
                reg_a ^= fetch16();
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x45, 0x55, 0x4D, 0x5D, 0x59, 0x4F => {
            const ea = switch (op) {
                0x45 => addrDp(),
                0x55 => addrDpX(),
                0x4D => addrAbs(),
                0x5D => addrAbsX(),
                0x59 => addrAbsY(),
                else => addrLong(),
            };
            const v = readVal(ea.bank, ea.addr, isM8());
            if (isM8()) {
                const r: u8 = @truncate(reg_a ^ v);
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                reg_a ^= v;
                setNZ16(reg_a);
            }
            cyc = 4;
        },

        // --- CMP / CPX / CPY / BIT ---
        0xC9 => {
            const v: u16 = if (isM8()) fetch8() else fetch16();
            doCmp(reg_a, v, isM8());
            cyc = 2;
        },
        0xC5, 0xD5, 0xCD, 0xDD, 0xD9, 0xCF => {
            const ea = switch (op) {
                0xC5 => addrDp(),
                0xD5 => addrDpX(),
                0xCD => addrAbs(),
                0xDD => addrAbsX(),
                0xD9 => addrAbsY(),
                else => addrLong(),
            };
            doCmp(reg_a, readVal(ea.bank, ea.addr, isM8()), isM8());
            cyc = 4;
        },
        0xE0 => {
            const v: u16 = if (isX8()) fetch8() else fetch16();
            doCmp(reg_x, v, isX8());
            cyc = 2;
        },
        0xE4, 0xEC => {
            const ea = if (op == 0xE4) addrDp() else addrAbs();
            doCmp(reg_x, readVal(ea.bank, ea.addr, isX8()), isX8());
            cyc = 4;
        },
        0xC0 => {
            const v: u16 = if (isX8()) fetch8() else fetch16();
            doCmp(reg_y, v, isX8());
            cyc = 2;
        },
        0xC4, 0xCC => {
            const ea = if (op == 0xC4) addrDp() else addrAbs();
            doCmp(reg_y, readVal(ea.bank, ea.addr, isX8()), isX8());
            cyc = 4;
        },
        0x89 => {
            if (isM8()) {
                const v = fetch8();
                setFlag(FLAG_Z, ((@as(u8, @truncate(reg_a))) & v) == 0);
            } else {
                const v = fetch16();
                setFlag(FLAG_Z, (reg_a & v) == 0);
            }
            cyc = 2;
        },
        0x24, 0x2C => {
            const ea = if (op == 0x24) addrDp() else addrAbs();
            const v = readVal(ea.bank, ea.addr, isM8());
            if (isM8()) {
                const b: u8 = @truncate(v);
                setFlag(FLAG_Z, ((@as(u8, @truncate(reg_a))) & b) == 0);
                setFlag(FLAG_N, (b & 0x80) != 0);
                setFlag(FLAG_V, (b & 0x40) != 0);
            } else {
                setFlag(FLAG_Z, (reg_a & v) == 0);
                setFlag(FLAG_N, (v & 0x8000) != 0);
                setFlag(FLAG_V, (v & 0x4000) != 0);
            }
            cyc = 4;
        },

        // --- INC / DEC / INX / INY / DEX / DEY ---
        0x1A => {
            if (isM8()) {
                const r: u8 = @truncate((reg_a +% 1) & 0xFF);
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                reg_a +%= 1;
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x3A => {
            if (isM8()) {
                const r: u8 = @truncate((reg_a -% 1) & 0xFF);
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                reg_a -%= 1;
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0xE6, 0xEE => {
            const ea = if (op == 0xE6) addrDp() else addrAbs();
            if (isM8()) {
                const r: u8 = readBus(ea.bank, ea.addr) +% 1;
                writeBus(ea.bank, ea.addr, r);
                setNZ8(r);
            } else {
                const r: u16 = readBus16(ea.bank, ea.addr) +% 1;
                writeBus16(ea.bank, ea.addr, r);
                setNZ16(r);
            }
            cyc = 5;
        },
        0xC6, 0xCE => {
            const ea = if (op == 0xC6) addrDp() else addrAbs();
            if (isM8()) {
                const r: u8 = readBus(ea.bank, ea.addr) -% 1;
                writeBus(ea.bank, ea.addr, r);
                setNZ8(r);
            } else {
                const r: u16 = readBus16(ea.bank, ea.addr) -% 1;
                writeBus16(ea.bank, ea.addr, r);
                setNZ16(r);
            }
            cyc = 5;
        },
        0xE8 => {
            if (isX8()) {
                reg_x = (reg_x +% 1) & 0xFF;
                setNZ8(@truncate(reg_x));
            } else {
                reg_x +%= 1;
                setNZ16(reg_x);
            }
            cyc = 2;
        },
        0xC8 => {
            if (isX8()) {
                reg_y = (reg_y +% 1) & 0xFF;
                setNZ8(@truncate(reg_y));
            } else {
                reg_y +%= 1;
                setNZ16(reg_y);
            }
            cyc = 2;
        },
        0xCA => {
            if (isX8()) {
                reg_x = (reg_x -% 1) & 0xFF;
                setNZ8(@truncate(reg_x));
            } else {
                reg_x -%= 1;
                setNZ16(reg_x);
            }
            cyc = 2;
        },
        0x88 => {
            if (isX8()) {
                reg_y = (reg_y -% 1) & 0xFF;
                setNZ8(@truncate(reg_y));
            } else {
                reg_y -%= 1;
                setNZ16(reg_y);
            }
            cyc = 2;
        },

        // --- Shifts & Rotates ---
        0x0A => {
            // ASL A
            if (isM8()) {
                const v: u8 = @truncate(reg_a);
                setFlag(FLAG_C, (v & 0x80) != 0);
                const r = v << 1;
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                setFlag(FLAG_C, (reg_a & 0x8000) != 0);
                reg_a <<= 1;
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x06, 0x0E => {
            const ea = if (op == 0x06) addrDp() else addrAbs();
            if (isM8()) {
                const v = readBus(ea.bank, ea.addr);
                setFlag(FLAG_C, (v & 0x80) != 0);
                const r = v << 1;
                writeBus(ea.bank, ea.addr, r);
                setNZ8(r);
            } else {
                const v = readBus16(ea.bank, ea.addr);
                setFlag(FLAG_C, (v & 0x8000) != 0);
                const r = v << 1;
                writeBus16(ea.bank, ea.addr, r);
                setNZ16(r);
            }
            cyc = 5;
        },
        0x4A => {
            // LSR A
            if (isM8()) {
                const v: u8 = @truncate(reg_a);
                setFlag(FLAG_C, (v & 0x01) != 0);
                const r = v >> 1;
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                setFlag(FLAG_C, (reg_a & 0x0001) != 0);
                reg_a >>= 1;
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x46, 0x4E => {
            const ea = if (op == 0x46) addrDp() else addrAbs();
            if (isM8()) {
                const v = readBus(ea.bank, ea.addr);
                setFlag(FLAG_C, (v & 0x01) != 0);
                const r = v >> 1;
                writeBus(ea.bank, ea.addr, r);
                setNZ8(r);
            } else {
                const v = readBus16(ea.bank, ea.addr);
                setFlag(FLAG_C, (v & 0x0001) != 0);
                const r = v >> 1;
                writeBus16(ea.bank, ea.addr, r);
                setNZ16(r);
            }
            cyc = 5;
        },
        0x2A => {
            // ROL A
            const cin: u16 = if ((reg_p & FLAG_C) != 0) 1 else 0;
            if (isM8()) {
                const v: u8 = @truncate(reg_a);
                setFlag(FLAG_C, (v & 0x80) != 0);
                const r: u8 = (v << 1) | @as(u8, @truncate(cin));
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                setFlag(FLAG_C, (reg_a & 0x8000) != 0);
                reg_a = (reg_a << 1) | cin;
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x26, 0x2E => {
            const ea = if (op == 0x26) addrDp() else addrAbs();
            const cin: u16 = if ((reg_p & FLAG_C) != 0) 1 else 0;
            if (isM8()) {
                const v = readBus(ea.bank, ea.addr);
                setFlag(FLAG_C, (v & 0x80) != 0);
                const r: u8 = (v << 1) | @as(u8, @truncate(cin));
                writeBus(ea.bank, ea.addr, r);
                setNZ8(r);
            } else {
                const v = readBus16(ea.bank, ea.addr);
                setFlag(FLAG_C, (v & 0x8000) != 0);
                const r: u16 = (v << 1) | cin;
                writeBus16(ea.bank, ea.addr, r);
                setNZ16(r);
            }
            cyc = 5;
        },
        0x6A => {
            // ROR A
            const cin: u16 = if ((reg_p & FLAG_C) != 0) 1 else 0;
            if (isM8()) {
                const v: u8 = @truncate(reg_a);
                setFlag(FLAG_C, (v & 0x01) != 0);
                const r: u8 = (v >> 1) | (@as(u8, @truncate(cin)) << 7);
                reg_a = (reg_a & 0xFF00) | r;
                setNZ8(r);
            } else {
                setFlag(FLAG_C, (reg_a & 0x0001) != 0);
                reg_a = (reg_a >> 1) | (cin << 15);
                setNZ16(reg_a);
            }
            cyc = 2;
        },
        0x66, 0x6E => {
            const ea = if (op == 0x66) addrDp() else addrAbs();
            const cin: u16 = if ((reg_p & FLAG_C) != 0) 1 else 0;
            if (isM8()) {
                const v = readBus(ea.bank, ea.addr);
                setFlag(FLAG_C, (v & 0x01) != 0);
                const r: u8 = (v >> 1) | (@as(u8, @truncate(cin)) << 7);
                writeBus(ea.bank, ea.addr, r);
                setNZ8(r);
            } else {
                const v = readBus16(ea.bank, ea.addr);
                setFlag(FLAG_C, (v & 0x0001) != 0);
                const r: u16 = (v >> 1) | (cin << 15);
                writeBus16(ea.bank, ea.addr, r);
                setNZ16(r);
            }
            cyc = 5;
        },

        // --- Branches ---
        0x10 => cyc = branchIf((reg_p & FLAG_N) == 0), // BPL
        0x30 => cyc = branchIf((reg_p & FLAG_N) != 0), // BMI
        0x50 => cyc = branchIf((reg_p & FLAG_V) == 0), // BVC
        0x70 => cyc = branchIf((reg_p & FLAG_V) != 0), // BVS
        0x80 => cyc = branchIf(true), // BRA
        0x82 => {
            // BRL rel16
            const rel: i16 = @bitCast(fetch16());
            const next: i32 = @as(i32, reg_pc) + @as(i32, rel);
            reg_pc = @truncate(@as(u32, @bitCast(next)));
            cyc = 4;
        },
        0x90 => cyc = branchIf((reg_p & FLAG_C) == 0), // BCC
        0xB0 => cyc = branchIf((reg_p & FLAG_C) != 0), // BCS
        0xD0 => cyc = branchIf((reg_p & FLAG_Z) == 0), // BNE
        0xF0 => cyc = branchIf((reg_p & FLAG_Z) != 0), // BEQ

        // --- Jumps & Calls ---
        0x4C => {
            // JMP abs
            reg_pc = fetch16();
            cyc = 3;
        },
        0x5C => {
            // JMP long
            const addr = fetch16();
            const bank = fetch8();
            reg_pc = addr;
            reg_pbr = bank;
            cyc = 4;
        },
        0x6C => {
            // JMP (abs)
            const ptr = fetch16();
            reg_pc = readBus16(0x00, ptr);
            cyc = 5;
        },
        0x20 => {
            // JSR abs
            const target = fetch16();
            push16(reg_pc -% 1);
            reg_pc = target;
            cyc = 6;
        },
        0x22 => {
            // JSL long
            const addr = fetch16();
            const bank = fetch8();
            push8(reg_pbr);
            push16(reg_pc -% 1);
            reg_pc = addr;
            reg_pbr = bank;
            cyc = 8;
        },
        0x60 => {
            // RTS
            reg_pc = pull16() +% 1;
            cyc = 6;
        },
        0x6B => {
            // RTL
            reg_pc = pull16() +% 1;
            reg_pbr = pull8();
            cyc = 6;
        },
        0x40 => {
            // RTI
            reg_p = pull8();
            reg_pc = pull16();
            if (!emu_mode) {
                reg_pbr = pull8();
            }
            enforceModeInvariants();
            cyc = 6;
        },

        else => {
            last_error = ERR_INVALID_OPCODE;
            cpu_halted = true;
            return -@as(i32, ERR_INVALID_OPCODE);
        },
    }

    total_cycles += cyc;
    return @intCast(cyc);
}

inline fn bgr555ToRgba(c15: u16, brightness: u8, out: []u8, off: usize) void {
    const r5: u32 = c15 & 0x1F;
    const g5: u32 = (c15 >> 5) & 0x1F;
    const b5: u32 = (c15 >> 10) & 0x1F;
    const r8: u32 = (r5 << 3) | (r5 >> 2);
    const g8: u32 = (g5 << 3) | (g5 >> 2);
    const b8: u32 = (b5 << 3) | (b5 >> 2);
    const br: u32 = brightness;
    out[off] = @truncate((r8 * br) / 15);
    out[off + 1] = @truncate((g8 * br) / 15);
    out[off + 2] = @truncate((b8 * br) / 15);
    out[off + 3] = 255;
}

const ObjSizePair = struct { sw: u32, sh: u32, lw: u32, lh: u32 };
const OBJ_SIZE_TABLE: [8]ObjSizePair = .{
    .{ .sw = 8, .sh = 8, .lw = 16, .lh = 16 },
    .{ .sw = 8, .sh = 8, .lw = 32, .lh = 32 },
    .{ .sw = 8, .sh = 8, .lw = 64, .lh = 64 },
    .{ .sw = 16, .sh = 16, .lw = 32, .lh = 32 },
    .{ .sw = 16, .sh = 16, .lw = 64, .lh = 64 },
    .{ .sw = 32, .sh = 32, .lw = 64, .lh = 64 },
    .{ .sw = 16, .sh = 32, .lw = 32, .lh = 64 },
    .{ .sw = 16, .sh = 32, .lw = 32, .lh = 32 },
};

inline fn m7Clip(v: i32) i32 {
    return if ((v & 0x2000) != 0) (v | ~@as(i32, 0x03FF)) else (v & 0x03FF);
}

fn bgChrBase(layer: usize) usize {
    return switch (layer) {
        0 => @as(usize, ppu_bg12nba & 0x0F) << 13,
        1 => @as(usize, (ppu_bg12nba >> 4) & 0x0F) << 13,
        2 => @as(usize, ppu_bg34nba & 0x0F) << 13,
        else => @as(usize, (ppu_bg34nba >> 4) & 0x0F) << 13,
    };
}

fn renderBgLayerLine(
    y: u32,
    layer: usize,
    bpp: u32,
    pal_base: usize,
    rank_low: u8,
    rank_high: u8,
    line_color: *[FB_WIDTH]u16,
    line_prio: *[FB_WIDTH]u8,
) void {
    const sc = ppu_bgsc[layer];
    const map_base: usize = @as(usize, sc & 0xFC) << 9;
    const wide = (sc & 0x01) != 0;
    const tall = (sc & 0x02) != 0;
    const chr_base = bgChrBase(layer);
    const bytes_per_tile: usize = @as(usize, bpp) * 8;
    const is_16 = (ppu_bgmode & (@as(u8, 0x10) << @as(u3, @intCast(layer)))) != 0;
    const tile_shift: u5 = if (is_16) 4 else 3;
    const tx_mask: u32 = if (wide) 63 else 31;
    const ty_mask: u32 = if (tall) 63 else 31;

    const hofs: u32 = ppu_bg_hofs[layer];
    const vofs: u32 = ppu_bg_vofs[layer];
    const sy: u32 = y +% vofs;
    const ty: u32 = (sy >> tile_shift) & ty_mask;
    const py_in: u32 = if (is_16) (sy & 15) else (sy & 7);
    const screen_y_add: usize = if (ty >= 32) (if (wide) @as(usize, 2) else @as(usize, 1)) else 0;
    const ty_local: usize = @intCast(ty & 31);

    var x: u32 = 0;
    while (x < FB_WIDTH) : (x += 1) {
        const sx: u32 = x +% hofs;
        const tx: u32 = (sx >> tile_shift) & tx_mask;
        const px_in: u32 = if (is_16) (sx & 15) else (sx & 7);
        const screen_idx: usize = screen_y_add + (if (tx >= 32) @as(usize, 1) else 0);
        const entry_off = (map_base + screen_idx * 2048 + (ty_local * 32 + @as(usize, tx & 31)) * 2) & 0xFFFE;
        const entry = readU16LE(&vram, entry_off);

        const rank: u8 = if ((entry & 0x2000) != 0) rank_high else rank_low;
        if (rank <= line_prio[x]) continue;

        const base_tile: usize = entry & 0x03FF;
        const pal_idx: usize = (entry >> 10) & 0x07;
        const h_flip = (entry & 0x4000) != 0;
        const v_flip = (entry & 0x8000) != 0;

        var actual_tile: usize = base_tile;
        var row: usize = 0;
        var bit: u3 = 0;
        if (is_16) {
            const fx = if (h_flip) (15 - px_in) else px_in;
            const fy = if (v_flip) (15 - py_in) else py_in;
            actual_tile = (base_tile + @as(usize, fx >> 3) + @as(usize, fy >> 3) * 16) & 0x03FF;
            row = @intCast(fy & 7);
            bit = @intCast(7 - (fx & 7));
        } else {
            row = @intCast(if (v_flip) (7 - py_in) else py_in);
            bit = @intCast(if (h_flip) px_in else (7 - px_in));
        }

        const tile_off = (chr_base + actual_tile * bytes_per_tile) & 0xFFFF;
        var color_idx: usize = 0;
        const p0 = vram[(tile_off + row * 2) & 0xFFFF];
        const p1 = vram[(tile_off + row * 2 + 1) & 0xFFFF];
        color_idx |= ((@as(usize, p0) >> bit) & 1);
        color_idx |= ((@as(usize, p1) >> bit) & 1) << 1;

        if (bpp >= 4) {
            const p2 = vram[(tile_off + 16 + row * 2) & 0xFFFF];
            const p3 = vram[(tile_off + 16 + row * 2 + 1) & 0xFFFF];
            color_idx |= ((@as(usize, p2) >> bit) & 1) << 2;
            color_idx |= ((@as(usize, p3) >> bit) & 1) << 3;
        }
        if (bpp == 8) {
            const p4 = vram[(tile_off + 32 + row * 2) & 0xFFFF];
            const p5 = vram[(tile_off + 32 + row * 2 + 1) & 0xFFFF];
            const p6 = vram[(tile_off + 48 + row * 2) & 0xFFFF];
            const p7 = vram[(tile_off + 48 + row * 2 + 1) & 0xFFFF];
            color_idx |= ((@as(usize, p4) >> bit) & 1) << 4;
            color_idx |= ((@as(usize, p5) >> bit) & 1) << 5;
            color_idx |= ((@as(usize, p6) >> bit) & 1) << 6;
            color_idx |= ((@as(usize, p7) >> bit) & 1) << 7;
        }

        if (color_idx != 0) {
            const cgram_idx: usize = if (bpp == 8)
                (color_idx & 0xFF)
            else if (bpp == 4)
                ((pal_idx * 16 + color_idx) & 0xFF)
            else
                ((pal_base + pal_idx * 4 + color_idx) & 0xFF);
            line_color[x] = readU16LE(&cgram, cgram_idx * 2) & 0x7FFF;
            line_prio[x] = rank;
        }
    }
}

fn renderMode7Line(
    y: u32,
    rank: u8,
    line_color: *[FB_WIDTH]u16,
    line_prio: *[FB_WIDTH]u8,
) void {
    const h_flip = (ppu_m7sel & 0x01) != 0;
    const v_flip = (ppu_m7sel & 0x02) != 0;
    const screen_over: u8 = (ppu_m7sel >> 6) & 0x03;

    const sy: i32 = if (v_flip) (255 - @as(i32, @intCast(y))) else @as(i32, @intCast(y));
    const dx_org = m7Clip(@as(i32, ppu_m7_hofs) - @as(i32, ppu_m7x));
    const dy_org = m7Clip(@as(i32, ppu_m7_vofs) - @as(i32, ppu_m7y));

    const m7a: i32 = ppu_m7a;
    const m7b: i32 = ppu_m7b;
    const m7c: i32 = ppu_m7c;
    const m7d: i32 = ppu_m7d;

    const base_x: i32 = ((m7a * dx_org) & ~@as(i32, 63)) +
        ((m7b * dy_org) & ~@as(i32, 63)) +
        ((m7b * sy) & ~@as(i32, 63)) +
        (@as(i32, ppu_m7x) << 8);
    const base_y: i32 = ((m7c * dx_org) & ~@as(i32, 63)) +
        ((m7d * dy_org) & ~@as(i32, 63)) +
        ((m7d * sy) & ~@as(i32, 63)) +
        (@as(i32, ppu_m7y) << 8);

    var x: u32 = 0;
    while (x < FB_WIDTH) : (x += 1) {
        const sx: i32 = if (h_flip) (255 - @as(i32, @intCast(x))) else @as(i32, @intCast(x));
        const px_world: i32 = (base_x + m7a * sx) >> 8;
        const py_world: i32 = (base_y + m7c * sx) >> 8;

        const oob = (px_world < 0 or px_world >= 1024 or py_world < 0 or py_world >= 1024);
        var tile_idx: usize = 0;
        var pix_x: usize = 0;
        var pix_y: usize = 0;

        if (oob) {
            if (screen_over == 2) {
                continue; // Transparent
            } else if (screen_over == 3) {
                tile_idx = 0;
                pix_x = @intCast(px_world & 7);
                pix_y = @intCast(py_world & 7);
            } else {
                const wx: usize = @intCast(px_world & 0x3FF);
                const wy: usize = @intCast(py_world & 0x3FF);
                const map_word = (wy >> 3) * 128 + (wx >> 3);
                tile_idx = vram[map_word * 2];
                pix_x = wx & 7;
                pix_y = wy & 7;
            }
        } else {
            const wx: usize = @intCast(px_world);
            const wy: usize = @intCast(py_world);
            const map_word = (wy >> 3) * 128 + (wx >> 3);
            tile_idx = vram[map_word * 2];
            pix_x = wx & 7;
            pix_y = wy & 7;
        }

        const pix_word = tile_idx * 64 + pix_y * 8 + pix_x;
        const color_idx: usize = vram[(pix_word * 2 + 1) & 0xFFFF];
        if (color_idx != 0 and rank > line_prio[x]) {
            line_color[x] = readU16LE(&cgram, color_idx * 2) & 0x7FFF;
            line_prio[x] = rank;
        }
    }
}

fn renderObjLine(
    y: u32,
    obj_ranks: [4]u8,
    line_color: *[FB_WIDTH]u16,
    line_prio: *[FB_WIDTH]u8,
) void {
    const sizes = OBJ_SIZE_TABLE[(ppu_obsel >> 5) & 0x07];
    const name_base: usize = @as(usize, ppu_obsel & 0x07) << 14;
    const name_gap: usize = (@as(usize, (ppu_obsel >> 3) & 0x03) + 1) << 13;

    var obj_present: [FB_WIDTH]bool = [_]bool{false} ** FB_WIDTH;
    var obj_color: [FB_WIDTH]u16 = [_]u16{0} ** FB_WIDTH;
    var obj_prio: [FB_WIDTH]u8 = [_]u8{0} ** FB_WIDTH;

    const start_obj: usize = if (ppu_oam_prio_rot) @as(usize, (ppu_oamadd_reload >> 1) & 0x7F) else 0;
    var count: usize = 0;
    while (count < 128) : (count += 1) {
        const i = (start_obj + count) & 0x7F;
        const lo_off = i * 4;
        const hi_byte = oam[512 + (i >> 2)];
        const hi_shift: u3 = @intCast((i & 3) * 2);
        const hi_bits = (hi_byte >> hi_shift) & 0x03;

        const is_large = (hi_bits & 0x02) != 0;
        const obj_w: u32 = if (is_large) sizes.lw else sizes.sw;
        const obj_h: u32 = if (is_large) sizes.lh else sizes.sh;

        const obj_y: u32 = oam[lo_off + 1];
        const dy: u32 = (y -% obj_y) & 0xFF;
        if (dy >= obj_h) continue;

        const x_lo: i32 = @intCast(oam[lo_off]);
        const obj_x: i32 = if ((hi_bits & 0x01) != 0) (x_lo - 256) else x_lo;
        if (obj_x >= @as(i32, FB_WIDTH) or obj_x + @as(i32, @intCast(obj_w)) <= 0) continue;

        const tile_lo: u8 = oam[lo_off + 2];
        const attr: u8 = oam[lo_off + 3];
        const table_base: usize = (name_base + (if ((attr & 0x01) != 0) name_gap else 0)) & 0xFFFF;
        const pal: usize = (attr >> 1) & 0x07;
        const prio: u8 = (attr >> 4) & 0x03;
        const h_flip = (attr & 0x40) != 0;
        const v_flip = (attr & 0x80) != 0;

        const sy: u32 = if (v_flip) (obj_h - 1 - dy) else dy;
        const sub_y: u8 = @truncate(sy >> 3);
        const row: usize = @intCast(sy & 7);
        const ty_tile: usize = (((@as(usize, tile_lo) >> 4) + sub_y) & 0x0F) << 4;

        var dx: u32 = 0;
        while (dx < obj_w) : (dx += 1) {
            const screen_x_i: i32 = obj_x + @as(i32, @intCast(dx));
            if (screen_x_i < 0 or screen_x_i >= @as(i32, FB_WIDTH)) continue;
            const screen_x: usize = @intCast(screen_x_i);
            if (obj_present[screen_x]) continue;

            const sx: u32 = if (h_flip) (obj_w - 1 - dx) else dx;
            const sub_x: u8 = @truncate(sx >> 3);
            const tx_tile: usize = ((@as(usize, tile_lo) + sub_x) & 0x0F);
            const actual_tile: usize = ty_tile | tx_tile;
            const bit: u3 = @intCast(7 - (sx & 7));

            const tile_off = (table_base + actual_tile * 32) & 0xFFFF;
            const p0 = vram[(tile_off + row * 2) & 0xFFFF];
            const p1 = vram[(tile_off + row * 2 + 1) & 0xFFFF];
            const p2 = vram[(tile_off + 16 + row * 2) & 0xFFFF];
            const p3 = vram[(tile_off + 16 + row * 2 + 1) & 0xFFFF];
            const color_idx: usize = ((@as(usize, p0) >> bit) & 1) |
                (((@as(usize, p1) >> bit) & 1) << 1) |
                (((@as(usize, p2) >> bit) & 1) << 2) |
                (((@as(usize, p3) >> bit) & 1) << 3);

            if (color_idx != 0) {
                obj_present[screen_x] = true;
                const cgram_idx: usize = 128 + pal * 16 + color_idx;
                obj_color[screen_x] = readU16LE(&cgram, cgram_idx * 2) & 0x7FFF;
                obj_prio[screen_x] = prio;
            }
        }
    }

    var x: usize = 0;
    while (x < FB_WIDTH) : (x += 1) {
        if (obj_present[x]) {
            const rank = obj_ranks[obj_prio[x]];
            if (rank > line_prio[x]) {
                line_color[x] = obj_color[x];
                line_prio[x] = rank;
            }
        }
    }
}

fn renderFrame() void {
    const forced_blank = (ppu_inidisp & 0x80) != 0;
    const brightness: u8 = ppu_inidisp & 0x0F;

    if (forced_blank or brightness == 0) {
        var i: usize = 0;
        while (i < FB_LEN) : (i += 4) {
            fb_rgba[i] = 0;
            fb_rgba[i + 1] = 0;
            fb_rgba[i + 2] = 0;
            fb_rgba[i + 3] = 255;
        }
        frame_dirty = true;
        return;
    }

    const backdrop_c15 = readU16LE(&cgram, 0) & 0x7FFF;
    const mode = ppu_bgmode & 0x07;
    const bg3_top = (ppu_bgmode & 0x08) != 0;
    const tm = ppu_tm;

    var line_color: [FB_WIDTH]u16 = undefined;
    var line_prio: [FB_WIDTH]u8 = undefined;

    var y: u32 = 0;
    while (y < FB_HEIGHT) : (y += 1) {
        @memset(&line_color, backdrop_c15);
        @memset(&line_prio, 0);

        var obj_ranks: [4]u8 = .{ 3, 6, 9, 12 };

        switch (mode) {
            0 => {
                // Mode 0: BG1-4 all 2bpp with 32-color palette offsets
                // Back->front: BG4L(1), BG3L(2), OBJ0(3), BG4H(4), BG3H(5), OBJ1(6),
                //              BG2L(7), BG1L(8), OBJ2(9), BG2H(10), BG1H(11), OBJ3(12)
                obj_ranks = .{ 3, 6, 9, 12 };
                if ((tm & 0x08) != 0) renderBgLayerLine(y, 3, 2, 96, 1, 4, &line_color, &line_prio);
                if ((tm & 0x04) != 0) renderBgLayerLine(y, 2, 2, 64, 2, 5, &line_color, &line_prio);
                if ((tm & 0x02) != 0) renderBgLayerLine(y, 1, 2, 32, 7, 10, &line_color, &line_prio);
                if ((tm & 0x01) != 0) renderBgLayerLine(y, 0, 2, 0, 8, 11, &line_color, &line_prio);
            },
            1 => {
                // Mode 1: BG1/2 4bpp, BG3 2bpp (optional BG3 high-prio above all)
                if (bg3_top) {
                    obj_ranks = .{ 2, 3, 6, 9 };
                    if ((tm & 0x04) != 0) renderBgLayerLine(y, 2, 2, 0, 1, 10, &line_color, &line_prio);
                    if ((tm & 0x02) != 0) renderBgLayerLine(y, 1, 4, 0, 4, 7, &line_color, &line_prio);
                    if ((tm & 0x01) != 0) renderBgLayerLine(y, 0, 4, 0, 5, 8, &line_color, &line_prio);
                } else {
                    obj_ranks = .{ 2, 4, 7, 10 };
                    if ((tm & 0x04) != 0) renderBgLayerLine(y, 2, 2, 0, 1, 3, &line_color, &line_prio);
                    if ((tm & 0x02) != 0) renderBgLayerLine(y, 1, 4, 0, 5, 8, &line_color, &line_prio);
                    if ((tm & 0x01) != 0) renderBgLayerLine(y, 0, 4, 0, 6, 9, &line_color, &line_prio);
                }
            },
            2, 3, 4, 5 => {
                // Modes 2-5: BG1 + BG2
                // Back->front: BG2L(1), OBJ0(2), BG1L(3), OBJ1(4), BG2H(5), OBJ2(6), BG1H(7), OBJ3(8)
                obj_ranks = .{ 2, 4, 6, 8 };
                const bg1_bpp: u32 = if (mode == 3 or mode == 4) 8 else 4;
                const bg2_bpp: u32 = if (mode == 2 or mode == 3) 4 else 2;
                if ((tm & 0x02) != 0) renderBgLayerLine(y, 1, bg2_bpp, 0, 1, 5, &line_color, &line_prio);
                if ((tm & 0x01) != 0) renderBgLayerLine(y, 0, bg1_bpp, 0, 3, 7, &line_color, &line_prio);
            },
            6 => {
                // Mode 6: BG1 4bpp only
                obj_ranks = .{ 1, 3, 4, 6 };
                if ((tm & 0x01) != 0) renderBgLayerLine(y, 0, 4, 0, 2, 5, &line_color, &line_prio);
            },
            else => {
                // Mode 7: Affine 8bpp BG1
                obj_ranks = .{ 1, 3, 4, 5 };
                if ((tm & 0x01) != 0) renderMode7Line(y, 2, &line_color, &line_prio);
            },
        }

        if ((tm & 0x10) != 0) {
            renderObjLine(y, obj_ranks, &line_color, &line_prio);
        }

        const row_off = @as(usize, y) * @as(usize, FB_WIDTH) * 4;
        var x: usize = 0;
        while (x < FB_WIDTH) : (x += 1) {
            bgr555ToRgba(line_color[x], brightness, &fb_rgba, row_off + x * 4);
        }
    }
    frame_dirty = true;
}

// ---------- SNES APU (Full 256-Opcode SPC700 + Timers + S-DSP 8-Voice BRR ADPCM) ----------

fn apuReset() void {
    @memset(&aram, 0);
    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;
    apu_in = [_]u8{ 0, 0, 0, 0 };
    apu_out = [_]u8{ 0xAA, 0xBB, 0, 0 };
    apu_ipl_state = 0;
    apu_ipl_addr = 0;
    apu_ipl_counter = 0;
    spc_pc = 0;
    spc_a = 0;
    spc_x = 0;
    spc_y = 0;
    spc_sp = 0xEF;
    spc_psw = 0x02;
    spc_dsp_addr = 0;
    spc_control = 0x80;
    spc_sleeping = false;
    spc_stopped = false;
    spc_executed_non_nop = false;
    spc_cyc_accum = 0;
    spc_timer_target = [_]u8{ 0, 0, 0 };
    spc_timer_prescale = [_]u16{ 0, 0, 0 };
    spc_timer_stage2 = [_]u8{ 0, 0, 0 };
    spc_timer_out = [_]u8{ 0, 0, 0 };
    @memset(&dsp_regs, 0);
    dsp_regs[0x6C] = 0xE0; // Soft reset + mute on power-up
    for (&dsp_voices) |*v| {
        v.* = .{};
    }
    dsp_noise_lfsr = 0x4000;
    dsp_noise_cnt = 0;
    dsp_resample_phase = 0;
    dsp_prev_l = 0;
    dsp_prev_r = 0;
    dsp_cur_l = 0;
    dsp_cur_r = 0;
}

fn dspDecodeBrrBlock(v: *DspVoice, vi: usize) void {
    const base: usize = v.brr_addr;
    const header = aram[base];
    const shift: u5 = @truncate((header >> 4) & 0x0F);
    const filter: u8 = (header >> 2) & 0x03;
    const loop_flag = (header & 0x02) != 0;
    const end_flag = (header & 0x01) != 0;

    var i: usize = 0;
    while (i < 8) : (i += 1) {
        const b = aram[(base + 1 + i) & 0xFFFF];
        var nib_i: usize = 0;
        while (nib_i < 2) : (nib_i += 1) {
            // SNES BRR is big-endian nibble order (high nibble first)
            const raw4: u4 = if (nib_i == 0) @truncate(b >> 4) else @truncate(b & 0x0F);
            const signed4: i32 = @as(i4, @bitCast(raw4));
            var s: i32 = if (shift <= 12)
                (signed4 << shift) >> 1
            else if (signed4 < 0)
                -2048
            else
                0;

            const o1 = v.old1;
            const o2 = v.old2;
            switch (filter) {
                0 => {},
                1 => s += o1 + ((-o1) >> 4),
                2 => s += (o1 << 1) + ((-(o1 * 3)) >> 5) - o2 + (o2 >> 4),
                else => s += (o1 << 1) + ((-(o1 * 13)) >> 6) - o2 + ((o2 * 3) >> 4),
            }
            s = @max(-32768, @min(32767, s));
            // Clamp to 15-bit signed precision per S-DSP hardware
            const s16: i16 = @intCast(s);
            const wrapped: i32 = @as(i16, @bitCast(@as(u16, @bitCast(s16)) << 1)) >> 1;
            v.old2 = v.old1;
            v.old1 = wrapped;
            v.decoded[i * 2 + nib_i] = @intCast(wrapped);
        }
    }

    if (end_flag) {
        dsp_regs[0x7C] |= (@as(u8, 1) << @as(u3, @intCast(vi)));
        if (loop_flag) {
            const dir_base: usize = @as(usize, dsp_regs[0x5D]) << 8;
            const srcn: usize = dsp_regs[vi * 0x10 + 0x04];
            const entry = (dir_base + srcn * 4) & 0xFFFF;
            v.brr_addr = @as(u16, aram[(entry + 2) & 0xFFFF]) | (@as(u16, aram[(entry + 3) & 0xFFFF]) << 8);
        } else {
            v.active = false;
            v.env = 0;
            v.env_mode = 0;
        }
    } else {
        v.brr_addr +%= 9;
    }
}

fn dspWrite(reg: u8, val: u8) void {
    const r = reg & 0x7F;
    dsp_regs[r] = val;

    if (r == 0x4C) {
        // KON: key on voices
        var vi: usize = 0;
        while (vi < 8) : (vi += 1) {
            if ((val & (@as(u8, 1) << @as(u3, @intCast(vi)))) != 0) {
                var v = &dsp_voices[vi];
                const dir_base: usize = @as(usize, dsp_regs[0x5D]) << 8;
                const srcn: usize = dsp_regs[vi * 0x10 + 0x04];
                const entry = (dir_base + srcn * 4) & 0xFFFF;
                v.brr_addr = @as(u16, aram[entry]) | (@as(u16, aram[(entry + 1) & 0xFFFF]) << 8);
                v.pitch_counter = 0;
                v.sample_idx = 0;
                v.old1 = 0;
                v.old2 = 0;
                v.env_cnt = 0;
                v.active = true;
                dsp_regs[0x7C] &= ~(@as(u8, 1) << @as(u3, @intCast(vi)));
                const adsr1 = dsp_regs[vi * 0x10 + 0x05];
                if ((adsr1 & 0x80) != 0) {
                    v.env = 0;
                    v.env_mode = 1; // Attack
                } else {
                    const gain = dsp_regs[vi * 0x10 + 0x07];
                    v.env_mode = 5; // GAIN
                    v.env = if ((gain & 0x80) == 0) (@as(i32, gain & 0x7F) << 4) else 0;
                }
                dspDecodeBrrBlock(v, vi);
            }
        }
    } else if (r == 0x5C) {
        // KOFF: key off voices
        var vi: usize = 0;
        while (vi < 8) : (vi += 1) {
            if ((val & (@as(u8, 1) << @as(u3, @intCast(vi)))) != 0) {
                var v = &dsp_voices[vi];
                if (v.active) {
                    v.env_mode = 4; // Release
                }
            }
        }
    } else if (r == 0x6C) {
        if ((val & 0x80) != 0) {
            // Soft reset
            for (&dsp_voices) |*v| {
                v.active = false;
                v.env = 0;
                v.env_mode = 0;
            }
        }
    } else if (r == 0x7C) {
        dsp_regs[0x7C] = 0;
    }
}

fn spcWrite(addr: u16, val: u8) void {
    // Always mirror writes to ARAM as on hardware
    aram[addr] = val;
    if (addr >= 0x00F0 and addr <= 0x00FF) {
        switch (addr) {
            0x00F0 => {}, // TEST
            0x00F1 => {
                // CONTROL: bits 0-2 timer enable (0->1 resets stage2 & counter), bits 4-5 clear CPU->SPC ports
                var ti: usize = 0;
                while (ti < 3) : (ti += 1) {
                    const bit: u8 = @as(u8, 1) << @as(u3, @intCast(ti));
                    if ((spc_control & bit) == 0 and (val & bit) != 0) {
                        spc_timer_prescale[ti] = 0;
                        spc_timer_stage2[ti] = 0;
                        spc_timer_out[ti] = 0;
                    }
                }
                if ((val & 0x10) != 0) {
                    apu_in[0] = 0;
                    apu_in[1] = 0;
                }
                if ((val & 0x20) != 0) {
                    apu_in[2] = 0;
                    apu_in[3] = 0;
                }
                spc_control = val;
            },
            0x00F2 => spc_dsp_addr = val,
            0x00F3 => dspWrite(spc_dsp_addr, val),
            0x00F4 => apu_out[0] = val,
            0x00F5 => apu_out[1] = val,
            0x00F6 => apu_out[2] = val,
            0x00F7 => apu_out[3] = val,
            0x00FA => spc_timer_target[0] = val,
            0x00FB => spc_timer_target[1] = val,
            0x00FC => spc_timer_target[2] = val,
            else => {},
        }
    }
}

fn spcRead(addr: u16) u8 {
    if (addr >= 0x00F0 and addr <= 0x00FF) {
        return switch (addr) {
            0x00F0, 0x00F1, 0x00FA, 0x00FB, 0x00FC => 0, // Write-only
            0x00F2 => spc_dsp_addr,
            0x00F3 => dsp_regs[spc_dsp_addr & 0x7F],
            0x00F4 => apu_in[0],
            0x00F5 => apu_in[1],
            0x00F6 => apu_in[2],
            0x00F7 => apu_in[3],
            0x00FD => blk: {
                const v = spc_timer_out[0] & 0x0F;
                spc_timer_out[0] = 0;
                break :blk v;
            },
            0x00FE => blk: {
                const v = spc_timer_out[1] & 0x0F;
                spc_timer_out[1] = 0;
                break :blk v;
            },
            0x00FF => blk: {
                const v = spc_timer_out[2] & 0x0F;
                spc_timer_out[2] = 0;
                break :blk v;
            },
            else => aram[addr],
        };
    }
    return aram[addr];
}

inline fn spcDp(dp: u8) u16 {
    return (@as(u16, spc_psw & SPC_P) << 3) | @as(u16, dp);
}

inline fn spcFetch8() u8 {
    const v = spcRead(spc_pc);
    spc_pc +%= 1;
    return v;
}

inline fn spcFetch16() u16 {
    const lo = spcFetch8();
    const hi = spcFetch8();
    return (@as(u16, hi) << 8) | @as(u16, lo);
}

inline fn spcRead16(addr: u16) u16 {
    const lo = spcRead(addr);
    const hi = spcRead(addr +% 1);
    return (@as(u16, hi) << 8) | @as(u16, lo);
}

inline fn spcReadDp16(dp: u8) u16 {
    const lo = spcRead(spcDp(dp));
    const hi = spcRead(spcDp(dp +% 1));
    return (@as(u16, hi) << 8) | @as(u16, lo);
}

inline fn spcPush(v: u8) void {
    spcWrite(0x0100 | @as(u16, spc_sp), v);
    spc_sp -%= 1;
}

inline fn spcPop() u8 {
    spc_sp +%= 1;
    return spcRead(0x0100 | @as(u16, spc_sp));
}

inline fn spcSetFlag(flag: u8, cond: bool) void {
    if (cond) spc_psw |= flag else spc_psw &= ~flag;
}

inline fn spcSetNZ(v: u8) void {
    spcSetFlag(SPC_Z, v == 0);
    spcSetFlag(SPC_N, (v & 0x80) != 0);
}

inline fn spcBranch(cond: bool) u32 {
    const rel: i8 = @bitCast(spcFetch8());
    if (cond) {
        const next: i32 = @as(i32, spc_pc) + @as(i32, rel);
        spc_pc = @truncate(@as(u32, @bitCast(next)));
        return 4;
    }
    return 2;
}

fn spcAdc(a: u8, b: u8) u8 {
    const cin: u16 = if ((spc_psw & SPC_C) != 0) 1 else 0;
    const sum: u16 = @as(u16, a) + @as(u16, b) + cin;
    const res: u8 = @truncate(sum);
    spcSetFlag(SPC_C, sum > 0xFF);
    spcSetFlag(SPC_H, ((a & 0x0F) + (b & 0x0F) + @as(u8, @truncate(cin))) > 0x0F);
    spcSetFlag(SPC_V, ((~(a ^ b) & (a ^ res)) & 0x80) != 0);
    spcSetNZ(res);
    return res;
}

fn spcSbc(a: u8, b: u8) u8 {
    return spcAdc(a, ~b);
}

fn spcCmp(a: u8, b: u8) void {
    const res: u8 = a -% b;
    spcSetFlag(SPC_C, a >= b);
    spcSetNZ(res);
}

fn spcAlu(alu_op: u3, lhs: u8, rhs: u8) u8 {
    return switch (alu_op) {
        0 => blk: { // OR
            const r = lhs | rhs;
            spcSetNZ(r);
            break :blk r;
        },
        1 => blk: { // AND
            const r = lhs & rhs;
            spcSetNZ(r);
            break :blk r;
        },
        2 => blk: { // EOR
            const r = lhs ^ rhs;
            spcSetNZ(r);
            break :blk r;
        },
        3 => blk: { // CMP
            spcCmp(lhs, rhs);
            break :blk lhs;
        },
        4 => spcAdc(lhs, rhs), // ADC
        else => spcSbc(lhs, rhs), // SBC
    };
}

fn spcRmw(rmw_op: u3, v: u8) u8 {
    return switch (rmw_op) {
        0 => blk: { // ASL
            spcSetFlag(SPC_C, (v & 0x80) != 0);
            const r = v << 1;
            spcSetNZ(r);
            break :blk r;
        },
        1 => blk: { // ROL
            const cin: u8 = if ((spc_psw & SPC_C) != 0) 1 else 0;
            spcSetFlag(SPC_C, (v & 0x80) != 0);
            const r = (v << 1) | cin;
            spcSetNZ(r);
            break :blk r;
        },
        2 => blk: { // LSR
            spcSetFlag(SPC_C, (v & 0x01) != 0);
            const r = v >> 1;
            spcSetNZ(r);
            break :blk r;
        },
        3 => blk: { // ROR
            const cin: u8 = if ((spc_psw & SPC_C) != 0) 0x80 else 0;
            spcSetFlag(SPC_C, (v & 0x01) != 0);
            const r = (v >> 1) | cin;
            spcSetNZ(r);
            break :blk r;
        },
        4 => blk: { // DEC
            const r = v -% 1;
            spcSetNZ(r);
            break :blk r;
        },
        else => blk: { // INC
            const r = v +% 1;
            spcSetNZ(r);
            break :blk r;
        },
    };
}

fn spcAdvanceTimers(cyc: u32) void {
    const periods: [3]u16 = .{ 128, 128, 16 }; // T0/T1: 8 kHz (128 cyc), T2: 64 kHz (16 cyc)
    var ti: usize = 0;
    while (ti < 3) : (ti += 1) {
        const en_bit: u8 = @as(u8, 1) << @as(u3, @intCast(ti));
        if ((spc_control & en_bit) == 0) continue;
        spc_timer_prescale[ti] += @intCast(cyc);
        while (spc_timer_prescale[ti] >= periods[ti]) {
            spc_timer_prescale[ti] -= periods[ti];
            spc_timer_stage2[ti] +%= 1;
            if (spc_timer_stage2[ti] == spc_timer_target[ti]) {
                spc_timer_stage2[ti] = 0;
                spc_timer_out[ti] = (spc_timer_out[ti] + 1) & 0x0F;
            }
        }
    }
}

fn spcStepOne() u32 {
    if (spc_sleeping or spc_stopped) {
        spcAdvanceTimers(2);
        return 2;
    }

    const op = spcFetch8();
    if (op != 0x00) {
        spc_executed_non_nop = true;
    }
    var cyc: u32 = 2;

    switch (op) {
        // --- Col 0x0: NOP, Branches, Flags ---
        0x00 => cyc = 2, // NOP
        0x10 => cyc = spcBranch((spc_psw & SPC_N) == 0), // BPL
        0x20 => { spcSetFlag(SPC_P, false); cyc = 2; }, // CLRP
        0x30 => cyc = spcBranch((spc_psw & SPC_N) != 0), // BMI
        0x40 => { spcSetFlag(SPC_P, true); cyc = 2; }, // SETP
        0x50 => cyc = spcBranch((spc_psw & SPC_V) == 0), // BVC
        0x60 => { spcSetFlag(SPC_C, false); cyc = 2; }, // CLRC
        0x70 => cyc = spcBranch((spc_psw & SPC_V) != 0), // BVS
        0x80 => { spcSetFlag(SPC_C, true); cyc = 2; }, // SETC
        0x90 => cyc = spcBranch((spc_psw & SPC_C) == 0), // BCC
        0xA0 => { spcSetFlag(SPC_I, true); cyc = 3; }, // EI
        0xB0 => cyc = spcBranch((spc_psw & SPC_C) != 0), // BCS
        0xC0 => { spcSetFlag(SPC_I, false); cyc = 3; }, // DI
        0xD0 => cyc = spcBranch((spc_psw & SPC_Z) == 0), // BNE
        0xE0 => { spcSetFlag(SPC_V, false); spcSetFlag(SPC_H, false); cyc = 2; }, // CLRV
        0xF0 => cyc = spcBranch((spc_psw & SPC_Z) != 0), // BEQ

        // --- Col 0x1: TCALL 0..15 ---
        0x01, 0x11, 0x21, 0x31, 0x41, 0x51, 0x61, 0x71, 0x81, 0x91, 0xA1, 0xB1, 0xC1, 0xD1, 0xE1, 0xF1 => {
            const n: u16 = @as(u16, op >> 4);
            spcPush(@truncate(spc_pc >> 8));
            spcPush(@truncate(spc_pc));
            spc_pc = spcRead16(0xFFDE - n * 2);
            cyc = 8;
        },

        // --- Col 0x2: SET1 / CLR1 d.b ---
        0x02, 0x22, 0x42, 0x62, 0x82, 0xA2, 0xC2, 0xE2 => {
            const mask: u8 = @as(u8, 1) << @as(u3, @truncate(op >> 5));
            const a = spcDp(spcFetch8());
            spcWrite(a, spcRead(a) | mask);
            cyc = 4;
        },
        0x12, 0x32, 0x52, 0x72, 0x92, 0xB2, 0xD2, 0xF2 => {
            const mask: u8 = @as(u8, 1) << @as(u3, @truncate(op >> 5));
            const a = spcDp(spcFetch8());
            spcWrite(a, spcRead(a) & ~mask);
            cyc = 4;
        },

        // --- Col 0x3: BBS / BBC d.b, rel ---
        0x03, 0x23, 0x43, 0x63, 0x83, 0xA3, 0xC3, 0xE3 => {
            const mask: u8 = @as(u8, 1) << @as(u3, @truncate(op >> 5));
            const v = spcRead(spcDp(spcFetch8()));
            cyc = 3 + spcBranch((v & mask) != 0);
        },
        0x13, 0x33, 0x53, 0x73, 0x93, 0xB3, 0xD3, 0xF3 => {
            const mask: u8 = @as(u8, 1) << @as(u3, @truncate(op >> 5));
            const v = spcRead(spcDp(spcFetch8()));
            cyc = 3 + spcBranch((v & mask) == 0);
        },

        // --- ALU A, dp ---
        0x04, 0x24, 0x44, 0x64, 0x84, 0xA4 => {
            const v = spcRead(spcDp(spcFetch8()));
            spc_a = spcAlu(@truncate(op >> 5), spc_a, v);
            cyc = 3;
        },
        // --- ALU A, dp+X ---
        0x14, 0x34, 0x54, 0x74, 0x94, 0xB4 => {
            const v = spcRead(spcDp(spcFetch8() +% spc_x));
            spc_a = spcAlu(@truncate(op >> 5), spc_a, v);
            cyc = 4;
        },
        // --- ALU A, !abs ---
        0x05, 0x25, 0x45, 0x65, 0x85, 0xA5 => {
            const v = spcRead(spcFetch16());
            spc_a = spcAlu(@truncate(op >> 5), spc_a, v);
            cyc = 4;
        },
        // --- ALU A, !abs+X ---
        0x15, 0x35, 0x55, 0x75, 0x95, 0xB5 => {
            const v = spcRead(spcFetch16() +% spc_x);
            spc_a = spcAlu(@truncate(op >> 5), spc_a, v);
            cyc = 5;
        },
        // --- ALU A, (X) ---
        0x06, 0x26, 0x46, 0x66, 0x86, 0xA6 => {
            const v = spcRead(spcDp(spc_x));
            spc_a = spcAlu(@truncate(op >> 5), spc_a, v);
            cyc = 3;
        },
        // --- ALU A, !abs+Y ---
        0x16, 0x36, 0x56, 0x76, 0x96, 0xB6 => {
            const v = spcRead(spcFetch16() +% spc_y);
            spc_a = spcAlu(@truncate(op >> 5), spc_a, v);
            cyc = 5;
        },
        // --- ALU A, [dp+X] ---
        0x07, 0x27, 0x47, 0x67, 0x87, 0xA7 => {
            const ptr = spcReadDp16(spcFetch8() +% spc_x);
            spc_a = spcAlu(@truncate(op >> 5), spc_a, spcRead(ptr));
            cyc = 6;
        },
        // --- ALU A, [dp]+Y ---
        0x17, 0x37, 0x57, 0x77, 0x97, 0xB7 => {
            const ptr = spcReadDp16(spcFetch8()) +% spc_y;
            spc_a = spcAlu(@truncate(op >> 5), spc_a, spcRead(ptr));
            cyc = 6;
        },
        // --- ALU A, #imm ---
        0x08, 0x28, 0x48, 0x68, 0x88, 0xA8 => {
            const imm = spcFetch8();
            spc_a = spcAlu(@truncate(op >> 5), spc_a, imm);
            cyc = 2;
        },
        // --- ALU dp, #imm (imm first, then dp) ---
        0x18, 0x38, 0x58, 0x78, 0x98, 0xB8 => {
            const imm = spcFetch8();
            const dst_a = spcDp(spcFetch8());
            const alu_op: u3 = @truncate(op >> 5);
            const r = spcAlu(alu_op, spcRead(dst_a), imm);
            if (alu_op != 3) spcWrite(dst_a, r);
            cyc = 5;
        },
        // --- ALU dp_dst, dp_src (src first, then dst) ---
        0x09, 0x29, 0x49, 0x69, 0x89, 0xA9 => {
            const src_v = spcRead(spcDp(spcFetch8()));
            const dst_a = spcDp(spcFetch8());
            const alu_op: u3 = @truncate(op >> 5);
            const r = spcAlu(alu_op, spcRead(dst_a), src_v);
            if (alu_op != 3) spcWrite(dst_a, r);
            cyc = 6;
        },
        // --- ALU (X), (Y) ---
        0x19, 0x39, 0x59, 0x79, 0x99, 0xB9 => {
            const rhs = spcRead(spcDp(spc_y));
            const dst_a = spcDp(spc_x);
            const alu_op: u3 = @truncate(op >> 5);
            const r = spcAlu(alu_op, spcRead(dst_a), rhs);
            if (alu_op != 3) spcWrite(dst_a, r);
            cyc = 5;
        },

        // --- MOV A/X/Y memory/imm ---
        0xC4 => { spcWrite(spcDp(spcFetch8()), spc_a); cyc = 4; }, // MOV dp, A
        0xD4 => { spcWrite(spcDp(spcFetch8() +% spc_x), spc_a); cyc = 5; }, // MOV dp+X, A
        0xE4 => { spc_a = spcRead(spcDp(spcFetch8())); spcSetNZ(spc_a); cyc = 3; }, // MOV A, dp
        0xF4 => { spc_a = spcRead(spcDp(spcFetch8() +% spc_x)); spcSetNZ(spc_a); cyc = 4; }, // MOV A, dp+X
        0xC5 => { spcWrite(spcFetch16(), spc_a); cyc = 5; }, // MOV !abs, A
        0xD5 => { spcWrite(spcFetch16() +% spc_x, spc_a); cyc = 6; }, // MOV !abs+X, A
        0xE5 => { spc_a = spcRead(spcFetch16()); spcSetNZ(spc_a); cyc = 4; }, // MOV A, !abs
        0xF5 => { spc_a = spcRead(spcFetch16() +% spc_x); spcSetNZ(spc_a); cyc = 5; }, // MOV A, !abs+X
        0xC6 => { spcWrite(spcDp(spc_x), spc_a); cyc = 4; }, // MOV (X), A
        0xD6 => { spcWrite(spcFetch16() +% spc_y, spc_a); cyc = 6; }, // MOV !abs+Y, A
        0xE6 => { spc_a = spcRead(spcDp(spc_x)); spcSetNZ(spc_a); cyc = 3; }, // MOV A, (X)
        0xF6 => { spc_a = spcRead(spcFetch16() +% spc_y); spcSetNZ(spc_a); cyc = 5; }, // MOV A, !abs+Y
        0xC7 => { spcWrite(spcReadDp16(spcFetch8() +% spc_x), spc_a); cyc = 7; }, // MOV [dp+X], A
        0xD7 => { spcWrite(spcReadDp16(spcFetch8()) +% spc_y, spc_a); cyc = 7; }, // MOV [dp]+Y, A
        0xE7 => { spc_a = spcRead(spcReadDp16(spcFetch8() +% spc_x)); spcSetNZ(spc_a); cyc = 6; }, // MOV A, [dp+X]
        0xF7 => { spc_a = spcRead(spcReadDp16(spcFetch8()) +% spc_y); spcSetNZ(spc_a); cyc = 6; }, // MOV A, [dp]+Y
        0xC8 => { spcCmp(spc_x, spcFetch8()); cyc = 2; }, // CMP X, #imm
        0xD8 => { spcWrite(spcDp(spcFetch8()), spc_x); cyc = 4; }, // MOV dp, X
        0xE8 => { spc_a = spcFetch8(); spcSetNZ(spc_a); cyc = 2; }, // MOV A, #imm
        0xF8 => { spc_x = spcRead(spcDp(spcFetch8())); spcSetNZ(spc_x); cyc = 3; }, // MOV X, dp
        0xC9 => { spcWrite(spcFetch16(), spc_x); cyc = 5; }, // MOV !abs, X
        0xD9 => { spcWrite(spcDp(spcFetch8() +% spc_y), spc_x); cyc = 5; }, // MOV dp+Y, X
        0xE9 => { spc_x = spcRead(spcFetch16()); spcSetNZ(spc_x); cyc = 4; }, // MOV X, !abs
        0xF9 => { spc_x = spcRead(spcDp(spcFetch8() +% spc_y)); spcSetNZ(spc_x); cyc = 4; }, // MOV X, dp+Y

        // --- Col 0xA: Bit-Carry & 16-bit Word Ops ---
        0x0A, 0x2A, 0x4A, 0x6A, 0x8A, 0xAA, 0xCA, 0xEA => {
            const raw = spcFetch16();
            const addr: u16 = raw & 0x1FFF;
            const bit_mask: u8 = @as(u8, 1) << @as(u3, @truncate(raw >> 13));
            const mem_val = spcRead(addr);
            const bit_set = (mem_val & bit_mask) != 0;
            const c_set = (spc_psw & SPC_C) != 0;
            switch (op) {
                0x0A => { spcSetFlag(SPC_C, c_set or bit_set); cyc = 5; }, // OR1 C, m.b
                0x2A => { spcSetFlag(SPC_C, c_set or !bit_set); cyc = 5; }, // OR1 C, /m.b
                0x4A => { spcSetFlag(SPC_C, c_set and bit_set); cyc = 4; }, // AND1 C, m.b
                0x6A => { spcSetFlag(SPC_C, c_set and !bit_set); cyc = 4; }, // AND1 C, /m.b
                0x8A => { spcSetFlag(SPC_C, c_set != bit_set); cyc = 5; }, // EOR1 C, m.b
                0xAA => { spcSetFlag(SPC_C, bit_set); cyc = 4; }, // MOV1 C, m.b
                0xCA => {
                    spcWrite(addr, if (c_set) (mem_val | bit_mask) else (mem_val & ~bit_mask));
                    cyc = 6;
                }, // MOV1 m.b, C
                else => {
                    spcWrite(addr, mem_val ^ bit_mask);
                    cyc = 5;
                }, // NOT1 m.b
            }
        },
        0x1A => { // DECW dp
            const dp = spcFetch8();
            const lo_a = spcDp(dp);
            const hi_a = spcDp(dp +% 1);
            const w: u16 = (@as(u16, spcRead(hi_a)) << 8) | @as(u16, spcRead(lo_a));
            const res = w -% 1;
            spcWrite(lo_a, @truncate(res));
            spcWrite(hi_a, @truncate(res >> 8));
            spcSetFlag(SPC_Z, res == 0);
            spcSetFlag(SPC_N, (res & 0x8000) != 0);
            cyc = 6;
        },
        0x3A => { // INCW dp
            const dp = spcFetch8();
            const lo_a = spcDp(dp);
            const hi_a = spcDp(dp +% 1);
            const w: u16 = (@as(u16, spcRead(hi_a)) << 8) | @as(u16, spcRead(lo_a));
            const res = w +% 1;
            spcWrite(lo_a, @truncate(res));
            spcWrite(hi_a, @truncate(res >> 8));
            spcSetFlag(SPC_Z, res == 0);
            spcSetFlag(SPC_N, (res & 0x8000) != 0);
            cyc = 6;
        },
        0x5A => { // CMPW YA, dp
            const val = spcReadDp16(spcFetch8());
            const ya: u16 = (@as(u16, spc_y) << 8) | @as(u16, spc_a);
            const diff = ya -% val;
            spcSetFlag(SPC_C, ya >= val);
            spcSetFlag(SPC_Z, diff == 0);
            spcSetFlag(SPC_N, (diff & 0x8000) != 0);
            cyc = 4;
        },
        0x7A => { // ADDW YA, dp
            const val: u32 = spcReadDp16(spcFetch8());
            const ya: u32 = (@as(u32, spc_y) << 8) | @as(u32, spc_a);
            const sum: u32 = ya + val;
            const res: u16 = @truncate(sum);
            spcSetFlag(SPC_C, sum > 0xFFFF);
            spcSetFlag(SPC_H, ((ya & 0x0FFF) + (val & 0x0FFF)) > 0x0FFF);
            spcSetFlag(SPC_V, ((~(ya ^ val) & (ya ^ sum)) & 0x8000) != 0);
            spcSetFlag(SPC_Z, res == 0);
            spcSetFlag(SPC_N, (res & 0x8000) != 0);
            spc_a = @truncate(res);
            spc_y = @truncate(res >> 8);
            cyc = 5;
        },
        0x9A => { // SUBW YA, dp
            const val: u32 = spcReadDp16(spcFetch8());
            const ya: u32 = (@as(u32, spc_y) << 8) | @as(u32, spc_a);
            const inv: u32 = (~val) & 0xFFFF;
            const sum: u32 = ya + inv + 1;
            const res: u16 = @truncate(sum);
            spcSetFlag(SPC_C, sum > 0xFFFF);
            spcSetFlag(SPC_H, ((ya & 0x0FFF) + (inv & 0x0FFF) + 1) > 0x0FFF);
            spcSetFlag(SPC_V, ((~(ya ^ inv) & (ya ^ sum)) & 0x8000) != 0);
            spcSetFlag(SPC_Z, res == 0);
            spcSetFlag(SPC_N, (res & 0x8000) != 0);
            spc_a = @truncate(res);
            spc_y = @truncate(res >> 8);
            cyc = 5;
        },
        0xBA => { // MOVW YA, dp
            const val = spcReadDp16(spcFetch8());
            spc_a = @truncate(val);
            spc_y = @truncate(val >> 8);
            spcSetFlag(SPC_Z, val == 0);
            spcSetFlag(SPC_N, (val & 0x8000) != 0);
            cyc = 5;
        },
        0xDA => { // MOVW dp, YA
            const dp = spcFetch8();
            spcWrite(spcDp(dp), spc_a);
            spcWrite(spcDp(dp +% 1), spc_y);
            cyc = 5;
        },
        0xFA => { // MOV dp_dst, dp_src (src first, dst second)
            const src_v = spcRead(spcDp(spcFetch8()));
            const dst_a = spcDp(spcFetch8());
            spcWrite(dst_a, src_v);
            cyc = 5;
        },

        // --- Cols 0xB, 0xC: RMW Shifts/Inc/Dec & Y moves ---
        0x0B, 0x2B, 0x4B, 0x6B, 0x8B, 0xAB => {
            const a = spcDp(spcFetch8());
            spcWrite(a, spcRmw(@truncate(op >> 5), spcRead(a)));
            cyc = 4;
        },
        0x1B, 0x3B, 0x5B, 0x7B, 0x9B, 0xBB => {
            const a = spcDp(spcFetch8() +% spc_x);
            spcWrite(a, spcRmw(@truncate(op >> 5), spcRead(a)));
            cyc = 5;
        },
        0x0C, 0x2C, 0x4C, 0x6C, 0x8C, 0xAC => {
            const a = spcFetch16();
            spcWrite(a, spcRmw(@truncate(op >> 5), spcRead(a)));
            cyc = 5;
        },
        0x1C, 0x3C, 0x5C, 0x7C, 0x9C, 0xBC => {
            spc_a = spcRmw(@truncate(op >> 5), spc_a);
            cyc = 2;
        },
        0xCB => { spcWrite(spcDp(spcFetch8()), spc_y); cyc = 4; }, // MOV dp, Y
        0xDB => { spcWrite(spcDp(spcFetch8() +% spc_x), spc_y); cyc = 5; }, // MOV dp+X, Y
        0xEB => { spc_y = spcRead(spcDp(spcFetch8())); spcSetNZ(spc_y); cyc = 3; }, // MOV Y, dp
        0xFB => { spc_y = spcRead(spcDp(spcFetch8() +% spc_x)); spcSetNZ(spc_y); cyc = 4; }, // MOV Y, dp+X
        0xCC => { spcWrite(spcFetch16(), spc_y); cyc = 5; }, // MOV !abs, Y
        0xDC => { spc_y -%= 1; spcSetNZ(spc_y); cyc = 2; }, // DEC Y
        0xEC => { spc_y = spcRead(spcFetch16()); spcSetNZ(spc_y); cyc = 4; }, // MOV Y, !abs
        0xFC => { spc_y +%= 1; spcSetNZ(spc_y); cyc = 2; }, // INC Y

        // --- Col 0xD: Push, Transfers, Imm ---
        0x0D => { spcPush(spc_psw); cyc = 4; }, // PUSH PSW
        0x1D => { spc_x -%= 1; spcSetNZ(spc_x); cyc = 2; }, // DEC X
        0x2D => { spcPush(spc_a); cyc = 4; }, // PUSH A
        0x3D => { spc_x +%= 1; spcSetNZ(spc_x); cyc = 2; }, // INC X
        0x4D => { spcPush(spc_x); cyc = 4; }, // PUSH X
        0x5D => { spc_x = spc_a; spcSetNZ(spc_x); cyc = 2; }, // MOV X, A
        0x6D => { spcPush(spc_y); cyc = 4; }, // PUSH Y
        0x7D => { spc_a = spc_x; spcSetNZ(spc_a); cyc = 2; }, // MOV A, X
        0x8D => { spc_y = spcFetch8(); spcSetNZ(spc_y); cyc = 2; }, // MOV Y, #imm
        0x9D => { spc_x = spc_sp; spcSetNZ(spc_x); cyc = 2; }, // MOV X, SP
        0xAD => { spcCmp(spc_y, spcFetch8()); cyc = 2; }, // CMP Y, #imm
        0xBD => { spc_sp = spc_x; cyc = 2; }, // MOV SP, X (no flags)
        0xCD => { spc_x = spcFetch8(); spcSetNZ(spc_x); cyc = 2; }, // MOV X, #imm
        0xDD => { spc_a = spc_y; spcSetNZ(spc_a); cyc = 2; }, // MOV A, Y
        0xED => { spc_psw ^= SPC_C; cyc = 3; }, // NOTC
        0xFD => { spc_y = spc_a; spcSetNZ(spc_y); cyc = 2; }, // MOV Y, A

        // --- Col 0xE: TSET1/TCLR1, CMP X/Y, CBNE/DBNZ, POP, DIV, DAS ---
        0x0E => { // TSET1 !abs
            const a = spcFetch16();
            const v = spcRead(a);
            spcSetNZ(spc_a -% v);
            spcWrite(a, v | spc_a);
            cyc = 6;
        },
        0x1E => { spcCmp(spc_x, spcRead(spcFetch16())); cyc = 4; }, // CMP X, !abs
        0x2E => { // CBNE dp, rel
            const v = spcRead(spcDp(spcFetch8()));
            cyc = 3 + spcBranch(spc_a != v);
        },
        0x3E => { spcCmp(spc_x, spcRead(spcDp(spcFetch8()))); cyc = 3; }, // CMP X, dp
        0x4E => { // TCLR1 !abs
            const a = spcFetch16();
            const v = spcRead(a);
            spcSetNZ(spc_a -% v);
            spcWrite(a, v & ~spc_a);
            cyc = 6;
        },
        0x5E => { spcCmp(spc_y, spcRead(spcFetch16())); cyc = 4; }, // CMP Y, !abs
        0x6E => { // DBNZ dp, rel
            const a = spcDp(spcFetch8());
            const v = spcRead(a) -% 1;
            spcWrite(a, v);
            cyc = 3 + spcBranch(v != 0);
        },
        0x7E => { spcCmp(spc_y, spcRead(spcDp(spcFetch8()))); cyc = 3; }, // CMP Y, dp
        0x8E => { spc_psw = spcPop(); cyc = 4; }, // POP PSW
        0x9E => { // DIV YA, X (hardware 9-step shift-subtract algorithm)
            spcSetFlag(SPC_H, (spc_x & 0x0F) <= (spc_y & 0x0F));
            spcSetFlag(SPC_V, spc_y >= spc_x);
            var yva: u32 = (@as(u32, spc_y) << 8) | @as(u32, spc_a);
            const x_shifted: u32 = @as(u32, spc_x) << 9;
            var i: usize = 0;
            while (i < 9) : (i += 1) {
                yva <<= 1;
                if ((yva & 0x20000) != 0) {
                    yva = (yva & 0x1FFFF) | 1;
                }
                if (yva >= x_shifted) {
                    yva ^= 1;
                }
                if ((yva & 1) != 0) {
                    yva = (yva -% x_shifted) & 0x1FFFF;
                }
            }
            spc_a = @truncate(yva);
            spc_y = @truncate(yva >> 9);
            spcSetNZ(spc_a);
            cyc = 12;
        },
        0xAE => { spc_a = spcPop(); cyc = 4; }, // POP A
        0xBE => { // DAS A
            if ((spc_psw & SPC_C) == 0 or spc_a > 0x99) {
                spc_a -%= 0x60;
                spcSetFlag(SPC_C, false);
            }
            if ((spc_psw & SPC_H) == 0 or (spc_a & 0x0F) > 0x09) {
                spc_a -%= 0x06;
            }
            spcSetNZ(spc_a);
            cyc = 3;
        },
        0xCE => { spc_x = spcPop(); cyc = 4; }, // POP X
        0xDE => { // CBNE dp+X, rel
            const v = spcRead(spcDp(spcFetch8() +% spc_x));
            cyc = 4 + spcBranch(spc_a != v);
        },
        0xEE => { spc_y = spcPop(); cyc = 4; }, // POP Y
        0xFE => { // DBNZ Y, rel
            spc_y -%= 1;
            cyc = 2 + spcBranch(spc_y != 0);
        },

        // --- Col 0xF: Control, Calls, Jumps, MUL, DAA, XCN, Auto-Inc ---
        0x0F => { // BRK
            spcPush(@truncate(spc_pc >> 8));
            spcPush(@truncate(spc_pc));
            spcPush(spc_psw);
            spcSetFlag(SPC_B, true);
            spcSetFlag(SPC_I, false);
            spc_pc = spcRead16(0xFFDE);
            cyc = 8;
        },
        0x1F => { // JMP [!abs+X]
            const ptr = spcFetch16() +% spc_x;
            spc_pc = spcRead16(ptr);
            cyc = 6;
        },
        0x2F => { // BRA rel
            cyc = spcBranch(true);
        },
        0x3F => { // CALL !abs
            const target = spcFetch16();
            spcPush(@truncate(spc_pc >> 8));
            spcPush(@truncate(spc_pc));
            spc_pc = target;
            cyc = 8;
        },
        0x4F => { // PCALL u
            const u = spcFetch8();
            spcPush(@truncate(spc_pc >> 8));
            spcPush(@truncate(spc_pc));
            spc_pc = 0xFF00 | @as(u16, u);
            cyc = 6;
        },
        0x5F => { // JMP !abs
            spc_pc = spcFetch16();
            cyc = 3;
        },
        0x6F => { // RET
            const lo = spcPop();
            const hi = spcPop();
            spc_pc = (@as(u16, hi) << 8) | @as(u16, lo);
            cyc = 5;
        },
        0x7F => { // RETI
            spc_psw = spcPop();
            const lo = spcPop();
            const hi = spcPop();
            spc_pc = (@as(u16, hi) << 8) | @as(u16, lo);
            cyc = 6;
        },
        0x8F => { // MOV dp, #imm (imm first, dp second)
            const imm = spcFetch8();
            const a = spcDp(spcFetch8());
            spcWrite(a, imm);
            cyc = 5;
        },
        0x9F => { // XCN A
            spc_a = (spc_a >> 4) | (spc_a << 4);
            spcSetNZ(spc_a);
            cyc = 5;
        },
        0xAF => { // MOV (X)+, A
            spcWrite(spcDp(spc_x), spc_a);
            spc_x +%= 1;
            cyc = 4;
        },
        0xBF => { // MOV A, (X)+
            spc_a = spcRead(spcDp(spc_x));
            spc_x +%= 1;
            spcSetNZ(spc_a);
            cyc = 4;
        },
        0xCF => { // MUL YA (sets N/Z from Y only per hardware!)
            const prod: u16 = @as(u16, spc_y) * @as(u16, spc_a);
            spc_a = @truncate(prod);
            spc_y = @truncate(prod >> 8);
            spcSetNZ(spc_y);
            cyc = 9;
        },
        0xDF => { // DAA A
            if ((spc_psw & SPC_C) != 0 or spc_a > 0x99) {
                spc_a +%= 0x60;
                spcSetFlag(SPC_C, true);
            }
            if ((spc_psw & SPC_H) != 0 or (spc_a & 0x0F) > 0x09) {
                spc_a +%= 0x06;
            }
            spcSetNZ(spc_a);
            cyc = 3;
        },
        0xEF => { spc_sleeping = true; cyc = 3; }, // SLEEP
        0xFF => { spc_stopped = true; cyc = 3; }, // STOP
    }

    spcAdvanceTimers(cyc);
    return cyc;
}

fn spcStepForCpuCycles(cpu_cyc: u32) void {
    if (apu_ipl_state != 2) return;
    spc_cyc_accum += @as(i32, @intCast(cpu_cyc)) * SPC_CYCLES_PER_FRAME;
    const denom: i32 = @intCast(CYCLES_PER_FRAME);
    var guard: u32 = 0;
    while (spc_cyc_accum >= denom and guard < 20_000) : (guard += 1) {
        const sc = spcStepOne();
        spc_cyc_accum -= @as(i32, @intCast(sc)) * denom;
    }
}

fn apuWritePort(port: u2, val: u8) void {
    apu_in[port] = val;
    if (port != 0) return;

    // Clean-room direct S-DSP register command (active only during IPL idle or NOP-slide,
    // never hijacking ports when an uploaded SPC700 driver is executing real instructions):
    // $2141 = 0x00, $2142 = dsp_reg (0x00..0x7F), $2143 = dsp_val, $2140 = 0xDD or 0xDE
    if (apu_ipl_state != 1 and !spc_executed_non_nop and apu_in[1] == 0x00 and (val == 0xDD or val == 0xDE)) {
        dspWrite(apu_in[2] & 0x7F, apu_in[3]);
        apu_out[0] = val;
        return;
    }

    switch (apu_ipl_state) {
        0 => { // Ready ($AA/$BB handshake)
            if (val == 0xCC) {
                if (apu_in[1] != 0) {
                    apu_ipl_addr = (@as(u16, apu_in[3]) << 8) | @as(u16, apu_in[2]);
                    apu_ipl_counter = 0;
                    apu_ipl_state = 1;
                    apu_out[0] = val;
                } else {
                    spc_pc = (@as(u16, apu_in[3]) << 8) | @as(u16, apu_in[2]);
                    spc_sleeping = false;
                    spc_stopped = false;
                    spc_executed_non_nop = false;
                    apu_ipl_state = 2;
                    apu_out[0] = val;
                }
            }
        },
        1 => { // Transferring bytes into ARAM
            if (val == apu_ipl_counter) {
                aram[apu_ipl_addr] = apu_in[1];
                apu_ipl_addr +%= 1;
                apu_out[0] = val;
                apu_ipl_counter +%= 1;
            } else {
                // End of block (val != counter, typically counter + 2 or non-sequential)
                const diff = val -% apu_ipl_counter;
                if (diff != 0xFF) {
                    if (apu_in[1] != 0) {
                        // Start next block
                        apu_ipl_addr = (@as(u16, apu_in[3]) << 8) | @as(u16, apu_in[2]);
                        apu_ipl_counter = 0;
                        apu_out[0] = val;
                    } else {
                        // Start executing uploaded SPC700 routine
                        spc_pc = (@as(u16, apu_in[3]) << 8) | @as(u16, apu_in[2]);
                        spc_sleeping = false;
                        spc_stopped = false;
                        spc_executed_non_nop = false;
                        apu_ipl_state = 2;
                        apu_out[0] = val;
                    }
                }
            }
        },
        else => { // Running
            // Allow re-entering IPL upload if no active SPC driver is running
            if (!spc_executed_non_nop and val == 0xCC and apu_in[1] != 0) {
                apu_ipl_addr = (@as(u16, apu_in[3]) << 8) | @as(u16, apu_in[2]);
                apu_ipl_counter = 0;
                apu_ipl_state = 1;
                apu_out[0] = val;
            }
        },
    }
}

fn dspStepVoiceEnv(v: *DspVoice, vi: usize) void {
    const base = vi * 0x10;
    const adsr1 = dsp_regs[base + 0x05];
    const adsr2 = dsp_regs[base + 0x06];
    const gain = dsp_regs[base + 0x07];

    switch (v.env_mode) {
        1 => { // Attack
            const ar: usize = adsr1 & 0x0F;
            const rate_idx: usize = ar * 2 + 1;
            const period = DSP_RATE_TABLE[rate_idx];
            v.env_cnt +%= 1;
            if (period > 0 and v.env_cnt >= period) {
                v.env_cnt = 0;
                v.env += if (ar == 15) 1024 else 32;
                if (v.env >= 0x7FF) {
                    v.env = 0x7FF;
                    v.env_mode = 2; // Decay
                }
            }
        },
        2 => { // Decay
            const dr: usize = (adsr1 >> 4) & 0x07;
            const sl: i32 = (@as(i32, (adsr2 >> 5) & 0x07) + 1) * 0x100;
            const period = DSP_RATE_TABLE[dr * 2 + 16];
            v.env_cnt +%= 1;
            if (period > 0 and v.env_cnt >= period) {
                v.env_cnt = 0;
                v.env -= ((v.env - 1) >> 8) + 1;
                if (v.env <= sl) {
                    v.env = @max(0, sl);
                    v.env_mode = 3; // Sustain
                }
            }
        },
        3 => { // Sustain
            const sr: usize = adsr2 & 0x1F;
            if (sr == 0) return; // Infinite sustain
            const period = DSP_RATE_TABLE[sr];
            v.env_cnt +%= 1;
            if (period > 0 and v.env_cnt >= period) {
                v.env_cnt = 0;
                v.env -= ((v.env - 1) >> 8) + 1;
                if (v.env < 0) v.env = 0;
            }
        },
        4 => { // Release
            v.env -= 8;
            if (v.env <= 0) {
                v.env = 0;
                v.env_mode = 0;
                v.active = false;
            }
        },
        5 => { // GAIN
            if ((gain & 0x80) == 0) {
                v.env = @as(i32, gain & 0x7F) << 4;
            } else {
                const mode = (gain >> 5) & 0x03;
                const rate_idx: usize = gain & 0x1F;
                const period = DSP_RATE_TABLE[rate_idx];
                if (period == 0) return;
                v.env_cnt +%= 1;
                if (v.env_cnt >= period) {
                    v.env_cnt = 0;
                    switch (mode) {
                        0 => v.env = @max(0, v.env - 32), // Linear decrease
                        1 => v.env = @max(0, v.env - (((v.env - 1) >> 8) + 1)), // Exp decrease
                        2 => v.env = @min(0x7FF, v.env + 32), // Linear increase
                        else => v.env = @min(0x7FF, v.env + (if (v.env < 0x600) @as(i32, 32) else @as(i32, 8))), // Bent increase
                    }
                }
            }
        },
        else => {},
    }
    dsp_regs[base + 0x08] = @truncate(@as(u32, @intCast(@max(0, v.env))) >> 4);
}

fn dspStep32k(out_l: *i16, out_r: *i16) void {
    // FLG bit 7 = soft reset, bit 6 = mute
    const flg = dsp_regs[0x6C];
    if ((flg & 0xC0) != 0) {
        out_l.* = 0;
        out_r.* = 0;
        return;
    }

    // Step noise generator
    const nrate = DSP_RATE_TABLE[flg & 0x1F];
    if (nrate > 0) {
        dsp_noise_cnt +%= 1;
        if (dsp_noise_cnt >= nrate) {
            dsp_noise_cnt = 0;
            const fb: i16 = ((dsp_noise_lfsr & 1) ^ ((dsp_noise_lfsr >> 1) & 1));
            dsp_noise_lfsr = (dsp_noise_lfsr >> 1) | (fb << 14);
        }
    }

    var mix_l: i32 = 0;
    var mix_r: i32 = 0;
    const non = dsp_regs[0x3D];

    var vi: usize = 0;
    while (vi < 8) : (vi += 1) {
        var v = &dsp_voices[vi];
        if (!v.active) continue;

        dspStepVoiceEnv(v, vi);
        if (!v.active) continue;

        const base = vi * 0x10;
        const use_noise = (non & (@as(u8, 1) << @as(u3, @intCast(vi)))) != 0;
        const raw: i32 = if (use_noise)
            @as(i32, dsp_noise_lfsr) << 1
        else
            @as(i32, v.decoded[@min(v.sample_idx, 15)]);

        const env_s: i32 = (raw * v.env) >> 11;
        v.out_sample = @intCast(@max(-32768, @min(32767, env_s)));
        dsp_regs[base + 0x09] = @truncate(@as(u32, @bitCast(env_s >> 8)));

        const vl: i32 = @as(i8, @bitCast(dsp_regs[base + 0x00]));
        const vr: i32 = @as(i8, @bitCast(dsp_regs[base + 0x01]));
        mix_l += (env_s * vl) >> 7;
        mix_r += (env_s * vr) >> 7;

        // Advance 14-bit pitch counter (4096 = 1.0x at 32 kHz)
        const pitch: u32 = (@as(u32, dsp_regs[base + 0x02]) | (@as(u32, dsp_regs[base + 0x03] & 0x3F) << 8));
        v.pitch_counter += pitch;
        const adv: u32 = v.pitch_counter >> 12;
        v.pitch_counter &= 0x0FFF;
        var s_idx: u32 = @as(u32, v.sample_idx) + adv;
        while (s_idx >= 16 and v.active) {
            s_idx -= 16;
            dspDecodeBrrBlock(v, vi);
        }
        v.sample_idx = @truncate(@min(s_idx, 15));
    }

    const ml: i32 = @as(i8, @bitCast(dsp_regs[0x0C]));
    const mr: i32 = @as(i8, @bitCast(dsp_regs[0x1C]));
    const final_l = (mix_l * ml) >> 7;
    const final_r = (mix_r * mr) >> 7;
    out_l.* = @intCast(@max(-32768, @min(32767, final_l)));
    out_r.* = @intCast(@max(-32768, @min(32767, final_r)));
}

fn synthesizeAudioFrame() void {
    audio_frames_ready = @intCast(AUDIO_FRAMES_PER_FRAME);

    var i: usize = 0;
    while (i < AUDIO_FRAMES_PER_FRAME) : (i += 1) {
        const frac: i32 = @intCast(dsp_resample_phase & 0xFFFF);
        const dl: i32 = @as(i32, dsp_cur_l) - @as(i32, dsp_prev_l);
        const dr: i32 = @as(i32, dsp_cur_r) - @as(i32, dsp_prev_r);
        const out_l: i32 = @as(i32, dsp_prev_l) + ((dl * frac) >> 16);
        const out_r: i32 = @as(i32, dsp_prev_r) + ((dr * frac) >> 16);
        audio_pcm[i * 2] = @intCast(@max(-32768, @min(32767, out_l)));
        audio_pcm[i * 2 + 1] = @intCast(@max(-32768, @min(32767, out_r)));

        dsp_resample_phase +%= DSP_RESAMPLE_STEP_FP;
        while (dsp_resample_phase >= 0x10000) {
            dsp_resample_phase -= 0x10000;
            dsp_prev_l = dsp_cur_l;
            dsp_prev_r = dsp_cur_r;
            dspStep32k(&dsp_cur_l, &dsp_cur_r);
        }
    }
}

fn resetInternal() void {
    @memset(&wram, 0);
    @memset(&vram, 0);
    @memset(&cgram, 0);
    @memset(&oam, 0);
    @memset(&sram, 0);
    @memset(&fb_rgba, 0);

    reg_a = 0;
    reg_x = 0;
    reg_y = 0;
    reg_sp = 0x01FF;
    reg_d = 0;
    reg_dbr = 0;
    reg_pbr = 0;
    reg_p = FLAG_M | FLAG_X | FLAG_I;
    emu_mode = true;
    cpu_waiting = false;
    cpu_halted = false;

    ppu_inidisp = 0x80;
    ppu_obsel = 0;
    ppu_oamadd_reload = 0;
    ppu_oamadd_internal = 0;
    ppu_oam_prio_rot = false;
    ppu_oam_lsb = 0;
    ppu_bgmode = 0x01;
    ppu_bgsc = [_]u8{ 0, 0, 0, 0 };
    ppu_bg12nba = 0;
    ppu_bg34nba = 0;
    ppu_bg_hofs = [_]u16{ 0, 0, 0, 0 };
    ppu_bg_vofs = [_]u16{ 0, 0, 0, 0 };
    ppu_bgofs_latch = 0;
    ppu_bghofs_latch = 0;
    ppu_vmain = 0x80;
    ppu_vmadd = 0;
    ppu_m7sel = 0;
    ppu_m7_latch = 0;
    ppu_m7a = 0;
    ppu_m7b = 0;
    ppu_m7c = 0;
    ppu_m7d = 0;
    ppu_m7x = 0;
    ppu_m7y = 0;
    ppu_m7_hofs = 0;
    ppu_m7_vofs = 0;
    ppu_mpy_result = 0;
    ppu_cgadd = 0;
    ppu_cg_latch = 0;
    ppu_cg_lsb = 0;
    ppu_tm = 0;
    reg_nmitimen = 0;
    reg_rdnmi = 0x02;
    reg_hvbjoy = 0;

    input_mask = 0;
    total_cycles = 0;
    frame_count = 0;
    last_error = ERR_NONE;
    fuel_used = 0;
    budget_misses = 0;
    frame_dirty = false;

    if (rom_loaded and loaded_rom_len >= ROM_MIN) {
        reg_pc = readBus16(0x00, 0xFFFC);
    } else {
        reg_pc = 0x8000;
    }
    apuReset();
    renderFrame();
}

// ---------- Plaza ABI v1 Exports ----------

export fn plaza_abi_version() u32 {
    return ABI_VERSION;
}

export fn snes_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}

export fn snes_get_rom_cap() u32 {
    return @intCast(ROM_CAP + 512);
}

export fn snes_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba);
}

export fn snes_get_fb_len() u32 {
    return @intCast(FB_LEN);
}

export fn snes_get_wram_ptr() u32 {
    return @intFromPtr(&wram);
}

export fn snes_get_wram_len() u32 {
    return @intCast(WRAM_LEN);
}

export fn snes_get_vram_ptr() u32 {
    return @intFromPtr(&vram);
}

export fn snes_get_vram_len() u32 {
    return @intCast(VRAM_LEN);
}

export fn snes_get_cgram_ptr() u32 {
    return @intFromPtr(&cgram);
}

export fn snes_get_cgram_len() u32 {
    return @intCast(CGRAM_LEN);
}

export fn snes_get_sram_ptr() u32 {
    return @intFromPtr(&sram);
}

export fn snes_get_sram_len() u32 {
    return @intCast(SRAM_LEN);
}

export fn snes_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}

export fn snes_get_state_len() u32 {
    return @intCast(STATE_LEN);
}

export fn snes_reset() void {
    resetInternal();
}

export fn snes_load_rom(raw_len: u32) i32 {
    var len: usize = @as(usize, raw_len);
    if (len > ROM_CAP + 512) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, ERR_ROM_TOO_LARGE);
    }
    // Strip optional 512-byte SMC copier header
    var base_off: usize = 0;
    if (len >= ROM_MIN + 512 and (len % 1024) == 512) {
        base_off = 512;
        len -= 512;
    }
    if (len < ROM_MIN) {
        last_error = ERR_TRUNCATED_ROM;
        return -@as(i32, ERR_TRUNCATED_ROM);
    }
    if (len > ROM_CAP) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, ERR_ROM_TOO_LARGE);
    }
    if ((len % 32_768) != 0) {
        last_error = ERR_MISALIGNED_ROM;
        return -@as(i32, ERR_MISALIGNED_ROM);
    }

    // Validate LoROM header at $7FC0..$7FFF
    const map_mode = rom_buf[base_off + 0x7FD5];
    if ((map_mode & 0x01) != 0) {
        last_error = ERR_UNSUPPORTED_HIROM;
        return -@as(i32, ERR_UNSUPPORTED_HIROM);
    }
    const comp = readU16LE(&rom_buf, base_off + 0x7FDC);
    const chksum = readU16LE(&rom_buf, base_off + 0x7FDE);
    if ((comp ^ chksum) != 0xFFFF) {
        last_error = ERR_BAD_CHECKSUM;
        return -@as(i32, ERR_BAD_CHECKSUM);
    }
    const reset_vec = readU16LE(&rom_buf, base_off + 0x7FFC);
    if (reset_vec < 0x8000) {
        last_error = ERR_INVALID_RESET_VECTOR;
        return -@as(i32, ERR_INVALID_RESET_VECTOR);
    }

    // Shift down if 512-byte SMC header was stripped
    if (base_off == 512) {
        var i: usize = 0;
        while (i < len) : (i += 1) {
            rom_buf[i] = rom_buf[512 + i];
        }
    }

    loaded_rom_len = @intCast(len);
    rom_loaded = true;
    resetInternal();
    return 0;
}

export fn snes_set_input(mask: u32) void {
    input_mask = mask & 0x0FFF;
}

export fn snes_step_instruction() i32 {
    const res = stepOneCpu();
    if (res > 0) {
        fuel_used += 1;
        spcStepForCpuCycles(@intCast(res));
    }
    return res;
}

export fn snes_run_frame(max_fuel_in: u32) i32 {
    if (!rom_loaded) {
        last_error = ERR_NOT_LOADED;
        return -@as(i32, ERR_NOT_LOADED);
    }
    if (cpu_halted) {
        return 0;
    }
    const max_fuel: u32 = if (max_fuel_in == 0) 1 else @min(max_fuel_in, MAX_ALLOWED_FUEL);
    fuel_used = 0;
    reg_hvbjoy &= ~@as(u8, 0x80);

    var frame_cyc: u32 = 0;

    while (frame_cyc < CYCLES_PER_FRAME) {
        if (fuel_used >= max_fuel) {
            budget_misses += 1;
            last_error = ERR_FUEL_EXHAUSTED;
            renderFrame();
            synthesizeAudioFrame();
            frame_count += 1;
            return 0;
        }
        if (cpu_halted) {
            renderFrame();
            synthesizeAudioFrame();
            frame_count += 1;
            return 0;
        }
        if (cpu_waiting) {
            // Advance directly to VBlank (coupled proportionally to SPC700)
            const rem = CYCLES_PER_FRAME - frame_cyc;
            total_cycles += rem;
            spcStepForCpuCycles(rem);
            frame_cyc = CYCLES_PER_FRAME;
            break;
        }
        const c = stepOneCpu();
        if (c < 0) {
            renderFrame();
            synthesizeAudioFrame();
            return c;
        }
        const cu: u32 = @intCast(c);
        spcStepForCpuCycles(cu);
        fuel_used += 1;
        frame_cyc += cu;
    }

    // Enter VBlank: reload internal OAM address if display active, dispatch NMI if enabled
    if ((ppu_inidisp & 0x80) == 0) {
        ppu_oamadd_internal = (ppu_oamadd_reload & 0x01FF) << 1;
    }
    reg_hvbjoy |= 0x80;
    reg_rdnmi |= 0x80;
    if ((reg_nmitimen & 0x80) != 0 and !cpu_halted) {
        dispatchNmi();
        // Execute NMI handler up to VBlank cycle budget or until WAI/RTI/fuel
        var vblank_cyc: u32 = 0;
        while (vblank_cyc < 10_000 and !cpu_halted and !cpu_waiting and fuel_used < max_fuel) {
            const c = stepOneCpu();
            if (c < 0) {
                renderFrame();
                synthesizeAudioFrame();
                return c;
            }
            const cu: u32 = @intCast(c);
            spcStepForCpuCycles(cu);
            fuel_used += 1;
            vblank_cyc += cu;
        }
    }

    renderFrame();
    synthesizeAudioFrame();
    frame_count += 1;
    return 1;
}

export fn snes_save_state() u32 {
    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    writeU32LE(&state_buf, 0, STATE_MAGIC);
    writeU32LE(&state_buf, 4, STATE_VERSION);
    writeU32LE(&state_buf, 8, loaded_rom_len);
    writeU16LE(&state_buf, 12, reg_a);
    writeU16LE(&state_buf, 14, reg_x);
    writeU16LE(&state_buf, 16, reg_y);
    writeU16LE(&state_buf, 18, reg_sp);
    writeU16LE(&state_buf, 20, reg_d);
    writeU16LE(&state_buf, 22, reg_pc);
    state_buf[24] = reg_dbr;
    state_buf[25] = reg_pbr;
    state_buf[26] = reg_p;
    state_buf[27] = if (emu_mode) 1 else 0;
    state_buf[28] = if (cpu_waiting) 1 else 0;
    state_buf[29] = if (cpu_halted) 1 else 0;
    state_buf[30] = ppu_inidisp;
    state_buf[31] = ppu_bgmode;
    state_buf[32] = ppu_bgsc[0];
    state_buf[33] = ppu_bgsc[1];
    state_buf[34] = ppu_bg12nba;
    state_buf[35] = ppu_bgsc[2];
    writeU16LE(&state_buf, 36, ppu_bg_hofs[0]);
    writeU16LE(&state_buf, 38, ppu_bg_vofs[0]);
    state_buf[40] = ppu_bgofs_latch;
    state_buf[41] = ppu_bghofs_latch;
    state_buf[42] = ppu_vmain;
    state_buf[43] = ppu_bgsc[3];
    writeU16LE(&state_buf, 44, ppu_vmadd);
    state_buf[46] = ppu_cgadd;
    state_buf[47] = ppu_cg_latch;
    state_buf[48] = ppu_cg_lsb;
    state_buf[49] = ppu_tm;
    state_buf[50] = reg_nmitimen;
    state_buf[51] = reg_rdnmi;
    state_buf[52] = reg_hvbjoy;
    writeU32LE(&state_buf, 56, input_mask);
    writeU32LE(&state_buf, 60, @truncate(total_cycles));
    writeU32LE(&state_buf, 64, @truncate(total_cycles >> 32));
    writeU32LE(&state_buf, 68, frame_count);
    writeU32LE(&state_buf, 72, fuel_used);
    writeU32LE(&state_buf, 76, budget_misses);
    state_buf[80] = if (frame_dirty) 1 else 0;
    state_buf[81] = ppu_obsel;
    writeU16LE(&state_buf, 82, ppu_oamadd_reload);
    writeU16LE(&state_buf, 84, ppu_oamadd_internal);
    state_buf[86] = if (ppu_oam_prio_rot) 1 else 0;
    state_buf[87] = ppu_oam_lsb;
    state_buf[88] = ppu_bg34nba;
    state_buf[89] = ppu_m7sel;
    state_buf[90] = ppu_m7_latch;
    writeU16LE(&state_buf, 92, ppu_bg_hofs[1]);
    writeU16LE(&state_buf, 94, ppu_bg_hofs[2]);
    writeU16LE(&state_buf, 96, ppu_bg_hofs[3]);
    writeU16LE(&state_buf, 98, ppu_bg_vofs[1]);
    writeU16LE(&state_buf, 100, ppu_bg_vofs[2]);
    writeU16LE(&state_buf, 102, ppu_bg_vofs[3]);
    writeU16LE(&state_buf, 104, @bitCast(ppu_m7a));
    writeU16LE(&state_buf, 106, @bitCast(ppu_m7b));
    writeU16LE(&state_buf, 108, @bitCast(ppu_m7c));
    writeU16LE(&state_buf, 110, @bitCast(ppu_m7d));
    writeU16LE(&state_buf, 112, @bitCast(ppu_m7x));
    writeU16LE(&state_buf, 114, @bitCast(ppu_m7y));
    writeU16LE(&state_buf, 116, @bitCast(ppu_m7_hofs));
    writeU16LE(&state_buf, 118, @bitCast(ppu_m7_vofs));
    writeU32LE(&state_buf, 120, @bitCast(ppu_mpy_result));

    var off: usize = STATE_HEADER_LEN;
    @memcpy(state_buf[off .. off + WRAM_LEN], &wram);
    off += WRAM_LEN;
    @memcpy(state_buf[off .. off + VRAM_LEN], &vram);
    off += VRAM_LEN;
    @memcpy(state_buf[off .. off + CGRAM_LEN], &cgram);
    off += CGRAM_LEN;
    @memcpy(state_buf[off .. off + OAM_LEN], &oam);
    off += OAM_LEN;
    @memcpy(state_buf[off .. off + SRAM_LEN], &sram);
    off += SRAM_LEN;
    @memcpy(state_buf[off .. off + ARAM_LEN], &aram);
    off += ARAM_LEN;

    @memset(state_buf[off .. off + APU_STATE_LEN], 0);
    var aoff = off;
    @memcpy(state_buf[aoff .. aoff + 4], &apu_in);
    aoff += 4;
    @memcpy(state_buf[aoff .. aoff + 4], &apu_out);
    aoff += 4;
    state_buf[aoff] = apu_ipl_state;
    state_buf[aoff + 1] = apu_ipl_counter;
    writeU16LE(&state_buf, aoff + 2, apu_ipl_addr);
    aoff += 4;
    writeU16LE(&state_buf, aoff, spc_pc);
    state_buf[aoff + 2] = spc_a;
    state_buf[aoff + 3] = spc_x;
    aoff += 4;
    state_buf[aoff] = spc_y;
    state_buf[aoff + 1] = spc_dsp_addr;
    writeU16LE(&state_buf, aoff + 2, @bitCast(dsp_noise_lfsr));
    aoff += 4;
    writeU16LE(&state_buf, aoff, dsp_noise_cnt);
    aoff += 4;
    writeU32LE(&state_buf, aoff, dsp_resample_phase);
    aoff += 4;
    writeU16LE(&state_buf, aoff, @bitCast(dsp_prev_l));
    writeU16LE(&state_buf, aoff + 2, @bitCast(dsp_prev_r));
    aoff += 4;
    writeU16LE(&state_buf, aoff, @bitCast(dsp_cur_l));
    writeU16LE(&state_buf, aoff + 2, @bitCast(dsp_cur_r));
    aoff += 4;
    @memcpy(state_buf[aoff .. aoff + 128], &dsp_regs);
    aoff += 128;

    for (0..8) |vi| {
        const v = &dsp_voices[vi];
        writeU16LE(&state_buf, aoff, v.brr_addr);
        state_buf[aoff + 2] = v.sample_idx;
        state_buf[aoff + 3] = v.env_mode;
        aoff += 4;
        writeU32LE(&state_buf, aoff, v.pitch_counter);
        aoff += 4;
        writeU32LE(&state_buf, aoff, @bitCast(v.old1));
        aoff += 4;
        writeU32LE(&state_buf, aoff, @bitCast(v.old2));
        aoff += 4;
        writeU32LE(&state_buf, aoff, @bitCast(v.env));
        aoff += 4;
        writeU16LE(&state_buf, aoff, v.env_cnt);
        state_buf[aoff + 2] = if (v.active) 1 else 0;
        aoff += 4;
        writeU16LE(&state_buf, aoff, @bitCast(v.out_sample));
        aoff += 4;
        for (0..16) |si| {
            writeU16LE(&state_buf, aoff, @bitCast(v.decoded[si]));
            aoff += 2;
        }
    }

    // Extended SPC700 CPU + timer state (24 bytes within APU_STATE_LEN)
    state_buf[aoff] = spc_sp;
    state_buf[aoff + 1] = spc_psw;
    state_buf[aoff + 2] = spc_control;
    state_buf[aoff + 3] = @as(u8, @intFromBool(spc_sleeping)) |
        (@as(u8, @intFromBool(spc_stopped)) << 1) |
        (@as(u8, @intFromBool(spc_executed_non_nop)) << 2);
    aoff += 4;
    writeU32LE(&state_buf, aoff, @bitCast(spc_cyc_accum));
    aoff += 4;
    state_buf[aoff] = spc_timer_target[0];
    state_buf[aoff + 1] = spc_timer_target[1];
    state_buf[aoff + 2] = spc_timer_target[2];
    aoff += 4;
    writeU16LE(&state_buf, aoff, spc_timer_prescale[0]);
    writeU16LE(&state_buf, aoff + 2, spc_timer_prescale[1]);
    aoff += 4;
    writeU16LE(&state_buf, aoff, spc_timer_prescale[2]);
    state_buf[aoff + 2] = spc_timer_stage2[0];
    state_buf[aoff + 3] = spc_timer_stage2[1];
    aoff += 4;
    state_buf[aoff] = spc_timer_stage2[2];
    state_buf[aoff + 1] = spc_timer_out[0];
    state_buf[aoff + 2] = spc_timer_out[1];
    state_buf[aoff + 3] = spc_timer_out[2];

    return @intCast(STATE_LEN);
}

export fn snes_load_state(len: u32) i32 {
    if (!rom_loaded) {
        last_error = ERR_NOT_LOADED;
        return -@as(i32, ERR_NOT_LOADED);
    }
    if (len != STATE_LEN) {
        last_error = ERR_BAD_STATE;
        return -@as(i32, ERR_BAD_STATE);
    }
    const magic = readU32LE(&state_buf, 0);
    const ver = readU32LE(&state_buf, 4);
    const s_rom_len = readU32LE(&state_buf, 8);
    if (magic != STATE_MAGIC or ver != STATE_VERSION or s_rom_len != loaded_rom_len) {
        last_error = ERR_BAD_STATE;
        return -@as(i32, ERR_BAD_STATE);
    }
    if (state_buf[27] > 1 or state_buf[28] > 1 or state_buf[29] > 1 or
        state_buf[47] > 1 or state_buf[80] > 1 or state_buf[86] > 1)
    {
        last_error = ERR_BAD_STATE;
        return -@as(i32, ERR_BAD_STATE);
    }

    // All invariants validated -> atomic commit
    reg_a = readU16LE(&state_buf, 12);
    reg_x = readU16LE(&state_buf, 14);
    reg_y = readU16LE(&state_buf, 16);
    reg_sp = readU16LE(&state_buf, 18);
    reg_d = readU16LE(&state_buf, 20);
    reg_pc = readU16LE(&state_buf, 22);
    reg_dbr = state_buf[24];
    reg_pbr = state_buf[25];
    reg_p = state_buf[26];
    emu_mode = state_buf[27] == 1;
    cpu_waiting = state_buf[28] == 1;
    cpu_halted = state_buf[29] == 1;
    ppu_inidisp = state_buf[30];
    ppu_bgmode = state_buf[31];
    ppu_bgsc[0] = state_buf[32];
    ppu_bgsc[1] = state_buf[33];
    ppu_bg12nba = state_buf[34];
    ppu_bgsc[2] = state_buf[35];
    ppu_bg_hofs[0] = readU16LE(&state_buf, 36) & 0x03FF;
    ppu_bg_vofs[0] = readU16LE(&state_buf, 38) & 0x03FF;
    ppu_bgofs_latch = state_buf[40];
    ppu_bghofs_latch = state_buf[41];
    ppu_vmain = state_buf[42];
    ppu_bgsc[3] = state_buf[43];
    ppu_vmadd = readU16LE(&state_buf, 44);
    ppu_cgadd = state_buf[46];
    ppu_cg_latch = state_buf[47];
    ppu_cg_lsb = state_buf[48];
    ppu_tm = state_buf[49];
    reg_nmitimen = state_buf[50];
    reg_rdnmi = state_buf[51];
    reg_hvbjoy = state_buf[52];
    input_mask = readU32LE(&state_buf, 56) & 0x0FFF;
    const cyc_lo = readU32LE(&state_buf, 60);
    const cyc_hi = readU32LE(&state_buf, 64);
    total_cycles = (@as(u64, cyc_hi) << 32) | @as(u64, cyc_lo);
    frame_count = readU32LE(&state_buf, 68);
    fuel_used = readU32LE(&state_buf, 72);
    budget_misses = readU32LE(&state_buf, 76);
    frame_dirty = state_buf[80] == 1;
    ppu_obsel = state_buf[81];
    ppu_oamadd_reload = readU16LE(&state_buf, 82) & 0x01FF;
    ppu_oamadd_internal = readU16LE(&state_buf, 84) & 0x03FF;
    ppu_oam_prio_rot = state_buf[86] == 1;
    ppu_oam_lsb = state_buf[87];
    ppu_bg34nba = state_buf[88];
    ppu_m7sel = state_buf[89];
    ppu_m7_latch = state_buf[90];
    ppu_bg_hofs[1] = readU16LE(&state_buf, 92) & 0x03FF;
    ppu_bg_hofs[2] = readU16LE(&state_buf, 94) & 0x03FF;
    ppu_bg_hofs[3] = readU16LE(&state_buf, 96) & 0x03FF;
    ppu_bg_vofs[1] = readU16LE(&state_buf, 98) & 0x03FF;
    ppu_bg_vofs[2] = readU16LE(&state_buf, 100) & 0x03FF;
    ppu_bg_vofs[3] = readU16LE(&state_buf, 102) & 0x03FF;
    ppu_m7a = @bitCast(readU16LE(&state_buf, 104));
    ppu_m7b = @bitCast(readU16LE(&state_buf, 106));
    ppu_m7c = @bitCast(readU16LE(&state_buf, 108));
    ppu_m7d = @bitCast(readU16LE(&state_buf, 110));
    ppu_m7x = @bitCast(readU16LE(&state_buf, 112));
    ppu_m7y = @bitCast(readU16LE(&state_buf, 114));
    ppu_m7_hofs = @bitCast(readU16LE(&state_buf, 116));
    ppu_m7_vofs = @bitCast(readU16LE(&state_buf, 118));
    ppu_mpy_result = @bitCast(readU32LE(&state_buf, 120));

    var off: usize = STATE_HEADER_LEN;
    @memcpy(&wram, state_buf[off .. off + WRAM_LEN]);
    off += WRAM_LEN;
    @memcpy(&vram, state_buf[off .. off + VRAM_LEN]);
    off += VRAM_LEN;
    @memcpy(&cgram, state_buf[off .. off + CGRAM_LEN]);
    off += CGRAM_LEN;
    @memcpy(&oam, state_buf[off .. off + OAM_LEN]);
    off += OAM_LEN;
    @memcpy(&sram, state_buf[off .. off + SRAM_LEN]);
    off += SRAM_LEN;
    @memcpy(&aram, state_buf[off .. off + ARAM_LEN]);
    off += ARAM_LEN;

    var aoff = off;
    @memcpy(&apu_in, state_buf[aoff .. aoff + 4]);
    aoff += 4;
    @memcpy(&apu_out, state_buf[aoff .. aoff + 4]);
    aoff += 4;
    apu_ipl_state = @min(state_buf[aoff], 2);
    apu_ipl_counter = state_buf[aoff + 1];
    apu_ipl_addr = readU16LE(&state_buf, aoff + 2);
    aoff += 4;
    spc_pc = readU16LE(&state_buf, aoff);
    spc_a = state_buf[aoff + 2];
    spc_x = state_buf[aoff + 3];
    aoff += 4;
    spc_y = state_buf[aoff];
    spc_dsp_addr = state_buf[aoff + 1];
    dsp_noise_lfsr = @bitCast(readU16LE(&state_buf, aoff + 2));
    aoff += 4;
    dsp_noise_cnt = readU16LE(&state_buf, aoff);
    aoff += 4;
    dsp_resample_phase = readU32LE(&state_buf, aoff);
    aoff += 4;
    dsp_prev_l = @bitCast(readU16LE(&state_buf, aoff));
    dsp_prev_r = @bitCast(readU16LE(&state_buf, aoff + 2));
    aoff += 4;
    dsp_cur_l = @bitCast(readU16LE(&state_buf, aoff));
    dsp_cur_r = @bitCast(readU16LE(&state_buf, aoff + 2));
    aoff += 4;
    @memcpy(&dsp_regs, state_buf[aoff .. aoff + 128]);
    aoff += 128;

    for (0..8) |vi| {
        var v = &dsp_voices[vi];
        v.brr_addr = readU16LE(&state_buf, aoff);
        v.sample_idx = @min(state_buf[aoff + 2], 16);
        v.env_mode = @min(state_buf[aoff + 3], 5);
        aoff += 4;
        v.pitch_counter = readU32LE(&state_buf, aoff) & 0x0FFF;
        aoff += 4;
        v.old1 = @bitCast(readU32LE(&state_buf, aoff));
        aoff += 4;
        v.old2 = @bitCast(readU32LE(&state_buf, aoff));
        aoff += 4;
        v.env = @max(0, @min(0x7FF, @as(i32, @bitCast(readU32LE(&state_buf, aoff)))));
        aoff += 4;
        v.env_cnt = readU16LE(&state_buf, aoff);
        v.active = state_buf[aoff + 2] != 0;
        aoff += 4;
        v.out_sample = @bitCast(readU16LE(&state_buf, aoff));
        aoff += 4;
        for (0..16) |si| {
            v.decoded[si] = @bitCast(readU16LE(&state_buf, aoff));
            aoff += 2;
        }
    }

    spc_sp = state_buf[aoff];
    spc_psw = state_buf[aoff + 1];
    spc_control = state_buf[aoff + 2];
    const spc_flags = state_buf[aoff + 3];
    spc_sleeping = (spc_flags & 1) != 0;
    spc_stopped = (spc_flags & 2) != 0;
    spc_executed_non_nop = (spc_flags & 4) != 0;
    aoff += 4;
    spc_cyc_accum = @bitCast(readU32LE(&state_buf, aoff));
    aoff += 4;
    spc_timer_target[0] = state_buf[aoff];
    spc_timer_target[1] = state_buf[aoff + 1];
    spc_timer_target[2] = state_buf[aoff + 2];
    aoff += 4;
    spc_timer_prescale[0] = readU16LE(&state_buf, aoff);
    spc_timer_prescale[1] = readU16LE(&state_buf, aoff + 2);
    aoff += 4;
    spc_timer_prescale[2] = readU16LE(&state_buf, aoff);
    spc_timer_stage2[0] = state_buf[aoff + 2];
    spc_timer_stage2[1] = state_buf[aoff + 3];
    aoff += 4;
    spc_timer_stage2[2] = state_buf[aoff];
    spc_timer_out[0] = state_buf[aoff + 1] & 0x0F;
    spc_timer_out[1] = state_buf[aoff + 2] & 0x0F;
    spc_timer_out[2] = state_buf[aoff + 3] & 0x0F;

    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;

    enforceModeInvariants();
    renderFrame();
    last_error = ERR_NONE;
    return 0;
}

// ---------- Debug / Telemetry Getters ----------

export fn snes_get_pc() u32 {
    return (@as(u32, reg_pbr) << 16) | @as(u32, reg_pc);
}

export fn snes_get_sp() u32 {
    return reg_sp;
}

export fn snes_get_flags() u32 {
    return (@as(u32, if (emu_mode) 1 else 0) << 8) | @as(u32, reg_p);
}

export fn snes_get_reg(idx: u32) u32 {
    return switch (idx) {
        0 => reg_a,
        1 => reg_x,
        2 => reg_y,
        3 => reg_sp,
        4 => reg_d,
        5 => reg_dbr,
        6 => reg_pbr,
        7 => reg_pc,
        8 => reg_p,
        9 => if (emu_mode) 1 else 0,
        else => 0,
    };
}

export fn snes_read_byte(addr: u32) u32 {
    const bank: u8 = @truncate(addr >> 16);
    const off: u16 = @truncate(addr);
    return readBus(bank, off);
}

export fn snes_get_cycles() u32 {
    return @truncate(total_cycles);
}

export fn snes_get_cycles_hi() u32 {
    return @truncate(total_cycles >> 32);
}

export fn snes_get_frame_count() u32 {
    return frame_count;
}

export fn snes_get_halted() u32 {
    return if (cpu_halted) 1 else 0;
}

export fn snes_get_last_error() u32 {
    return last_error;
}

export fn snes_get_fuel_used() u32 {
    return fuel_used;
}

export fn snes_get_budget_misses() u32 {
    return budget_misses;
}

export fn snes_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}

export fn snes_get_audio_ptr() u32 {
    return @intFromPtr(&audio_pcm);
}

export fn snes_get_audio_len() u32 {
    return audio_frames_ready;
}

export fn snes_get_audio_sample_rate() u32 {
    return AUDIO_SAMPLE_RATE;
}
