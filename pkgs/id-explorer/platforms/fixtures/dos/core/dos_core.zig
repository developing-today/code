// Clean-room Intel 8086 Real-Mode DOS (.COM) + VGA Mode 13h + BIOS/DOS HLE core
// Compiled with Zig 0.16.0 to import-free wasm32-freestanding WebAssembly.
// Zero LGPL SeaBIOS/VGABIOS, zero GPL FreeDOS, zero third-party code.
// SPDX-License-Identifier: MIT

const FB_WIDTH: u32 = 320;
const FB_HEIGHT: u32 = 200;
const FB_LEN: u32 = FB_WIDTH * FB_HEIGHT * 4; // 256,000 bytes (RGBA8888)
const VRAM_OFFSET: u32 = 0xA0000;
const VRAM_LEN: u32 = FB_WIDTH * FB_HEIGHT; // 64,000 bytes (Mode 13h 8bpp indexed)
const RAM_LEN: u32 = 1_048_576; // 1 MiB 8086 real-mode address space
const DAC_LEN: u32 = 256 * 3; // 768 bytes (256 x 6-bit RGB)
const ROM_CAP: u32 = 65_280; // 0xFF00 max .COM size (64 KiB - 256 B PSP)
const COM_SEG: u16 = 0x1000;
const COM_IP: u16 = 0x0100;
const COM_SP: u16 = 0xFFFE;

const CYCLES_PER_FRAME: u32 = 79_545; // 4.7727 MHz / 60 Hz
const VRETRACE_START_CYCLE: u32 = 75_000;
const MAX_ALLOWED_FUEL: u32 = 2_000_000;

const AUDIO_SAMPLE_RATE: u32 = 44100;
const AUDIO_FRAMES_PER_FRAME: usize = 735;
const PIT_CLOCK_HZ: u64 = 1_193_182;

const STATE_MAGIC: u32 = 0x444F5331; // "DOS1"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_LEN: u32 = 128;
const APU_STATE_LEN: u32 = @sizeOf(DosApuState);
const STATE_LEN: u32 = STATE_HEADER_LEN + RAM_LEN + DAC_LEN + APU_STATE_LEN;

// Error codes (returned negated by dos_load_rom / dos_load_state)
const ERR_NONE: u32 = 0;
const ERR_EMPTY_ROM: u32 = 1;
const ERR_ROM_TOO_LARGE: u32 = 2;
const ERR_UNSUPPORTED_MZ_EXE: u32 = 3;
const ERR_INVALID_FORMAT: u32 = 4;
const ERR_BAD_STATE_HEADER: u32 = 5;
const ERR_FUEL_EXHAUSTED: u32 = 6;
const ERR_INVALID_OPCODE: u32 = 7;
const ERR_DIV_BY_ZERO: u32 = 8;

// 8086 FLAGS bit masks
const FLAG_CF: u16 = 1 << 0;
const FLAG_FIXED: u16 = 1 << 1;
const FLAG_PF: u16 = 1 << 2;
const FLAG_AF: u16 = 1 << 4;
const FLAG_ZF: u16 = 1 << 6;
const FLAG_SF: u16 = 1 << 7;
const FLAG_IF: u16 = 1 << 9;
const FLAG_DF: u16 = 1 << 10;
const FLAG_OF: u16 = 1 << 11;

// Register indices (matches x86 encoding)
const REG_AX: usize = 0;
const REG_CX: usize = 1;
const REG_DX: usize = 2;
const REG_BX: usize = 3;
const REG_SP: usize = 4;
const REG_BP: usize = 5;
const REG_SI: usize = 6;
const REG_DI: usize = 7;

// Segment register indices (matches x86 encoding)
const SREG_ES: usize = 0;
const SREG_CS: usize = 1;
const SREG_SS: usize = 2;
const SREG_DS: usize = 3;

// Input bitmask (active-high)
const BTN_UP: u32 = 1 << 0;
const BTN_DOWN: u32 = 1 << 1;
const BTN_LEFT: u32 = 1 << 2;
const BTN_RIGHT: u32 = 1 << 3;
const BTN_A: u32 = 1 << 4;
const BTN_B: u32 = 1 << 5;
const BTN_START: u32 = 1 << 6;
const BTN_SELECT: u32 = 1 << 7;

// Static linear memory buffers (zero allocator, zero imports)
var rom_buf: [ROM_CAP]u8 align(4) = [_]u8{0} ** ROM_CAP;
var ram: [RAM_LEN]u8 align(4) = [_]u8{0} ** RAM_LEN;
var dac: [DAC_LEN]u8 align(4) = [_]u8{0} ** DAC_LEN;
var fb_rgba: [FB_LEN]u8 align(4) = [_]u8{0} ** FB_LEN;
var state_buf: [STATE_LEN]u8 align(4) = [_]u8{0} ** STATE_LEN;
var audio_pcm: [AUDIO_FRAMES_PER_FRAME * 2]i16 align(4) = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
var audio_len: u32 = 0;
var audio_write_idx: usize = 0;

// --- Clean-room PIT 8253/8254 Ch2 PC Speaker + AdLib / OPL2 YM3812 ---
const OPL_MOD_OFF: [9]u8 = .{ 0x00, 0x01, 0x02, 0x08, 0x09, 0x0A, 0x10, 0x11, 0x12 };
const OPL_CAR_OFF: [9]u8 = .{ 0x03, 0x04, 0x05, 0x0B, 0x0C, 0x0D, 0x13, 0x14, 0x15 };
const OPL_MULT_X2: [16]u8 = .{ 1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 20, 24, 24, 30, 30 };

const OPL_SIN_LUT: [1024]f32 = blk: {
    @setEvalBranchQuota(20000);
    var tbl: [1024]f32 = undefined;
    var i: usize = 0;
    while (i < 1024) : (i += 1) {
        const angle: f64 = (@as(f64, @floatFromInt(i)) / 1024.0) * 6.28318530717958647692;
        tbl[i] = @floatCast(@sin(angle));
    }
    break :blk tbl;
};

const OPL_TL_LUT: [64]f32 = blk: {
    @setEvalBranchQuota(10000);
    var tbl: [64]f32 = undefined;
    var i: usize = 0;
    while (i < 64) : (i += 1) {
        // 0.75 dB per step => 2^(-i * 0.75 / 6.0) = 2^(-i / 8.0)
        tbl[i] = @floatCast(@exp2(-@as(f64, @floatFromInt(i)) / 8.0));
    }
    break :blk tbl;
};

const OplOpState = extern struct {
    phase: f32 = 0.0,
    env: f32 = 0.0,
    prev_out: f32 = 0.0,
    env_state: u8 = 0, // 0=off, 1=attack, 2=decay, 3=sustain, 4=release
    _pad: [3]u8 = .{ 0, 0, 0 },
};

const DosApuState = extern struct {
    // PIT Ch2 & PC Speaker
    speaker_port_61: u8 = 0,
    pit_access: u8 = 3,
    pit_latch_lo: u8 = 0,
    pit_latch_hi: u8 = 0,
    pit_divisor: u16 = 0,
    _pad0: u16 = 0,
    spk_phase: u32 = 0,
    sample_acc: u32 = 0,
    // OPL2 YM3812
    opl_index: u8 = 0,
    opl_status: u8 = 0,
    _pad1: u16 = 0,
    opl_regs: [256]u8 = [_]u8{0} ** 256,
    opl_key_on: [9]u8 = [_]u8{0} ** 9,
    _pad2: [3]u8 = .{ 0, 0, 0 },
    opl_mod: [9]OplOpState = [_]OplOpState{.{}} ** 9,
    opl_car: [9]OplOpState = [_]OplOpState{.{}} ** 9,
};

var apu: DosApuState = .{};

fn apuReset() void {
    apu = .{};
    audio_pcm = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
    audio_len = 0;
    audio_write_idx = 0;
}

fn oplWaveform(phase: f32, ws: u8) f32 {
    const frac = phase - @floor(phase);
    const idx: usize = @intFromFloat(frac * 1024.0);
    const i = idx & 1023;
    return switch (ws & 3) {
        0 => OPL_SIN_LUT[i], // full sine
        1 => if (i < 512) OPL_SIN_LUT[i] else 0.0, // half sine
        2 => @abs(OPL_SIN_LUT[i]), // abs sine
        3 => if (i < 256 or (i >= 512 and i < 768)) @abs(OPL_SIN_LUT[i]) else 0.0, // quarter sine
        else => 0.0,
    };
}

fn oplRateStep(rate_nibble: u8, is_attack: bool) f32 {
    if (rate_nibble == 0) return 0.0;
    if (rate_nibble >= 15) return 1.0;
    const base: f32 = if (is_attack) 0.00018 else 0.00004;
    const shift: u5 = @intCast(rate_nibble);
    const mul: f32 = @floatFromInt(@as(u32, 1) << (shift >> 1));
    return base * mul * (if ((rate_nibble & 1) != 0) @as(f32, 1.414) else @as(f32, 1.0));
}

fn oplStepEnv(op: *OplOpState, reg_off: u8) f32 {
    const ad = apu.opl_regs[0x60 + reg_off];
    const sr = apu.opl_regs[0x80 + reg_off];
    const ar = (ad >> 4) & 0x0F;
    const dr = ad & 0x0F;
    const sl = (sr >> 4) & 0x0F;
    const rr = sr & 0x0F;
    const sustain_lvl: f32 = if (sl == 15) 0.0 else (1.0 - @as(f32, @floatFromInt(sl)) / 15.0);

    switch (op.env_state) {
        0 => op.env = 0.0,
        1 => { // Attack
            op.env += oplRateStep(ar, true);
            if (op.env >= 1.0) {
                op.env = 1.0;
                op.env_state = 2;
            }
        },
        2 => { // Decay
            op.env -= oplRateStep(dr, false);
            if (op.env <= sustain_lvl) {
                op.env = sustain_lvl;
                op.env_state = 3;
            }
        },
        3 => { // Sustain
            const egt = (apu.opl_regs[0x20 + reg_off] & 0x20) != 0;
            if (!egt) {
                op.env -= oplRateStep(rr, false);
                if (op.env <= 0.0001) {
                    op.env = 0.0;
                    op.env_state = 0;
                }
            }
        },
        4 => { // Release
            op.env -= oplRateStep(rr, false);
            if (op.env <= 0.0001) {
                op.env = 0.0;
                op.env_state = 0;
            }
        },
        else => op.env_state = 0,
    }
    return op.env;
}

fn oplWriteData(val: u8) void {
    const reg = apu.opl_index;
    apu.opl_regs[reg] = val;
    if (reg == 0x04) {
        if ((val & 0x80) != 0) {
            apu.opl_status = 0x00;
        } else if ((val & 0x01) != 0) {
            apu.opl_status |= 0xC0; // Timer 1 expired flag for AdLib detection
        } else if ((val & 0x02) != 0) {
            apu.opl_status |= 0xA0; // Timer 2 expired flag
        }
    } else if (reg >= 0xB0 and reg <= 0xB8) {
        const ch = reg - 0xB0;
        const now_on: u8 = if ((val & 0x20) != 0) 1 else 0;
        const was_on = apu.opl_key_on[ch];
        apu.opl_key_on[ch] = now_on;
        if (was_on == 0 and now_on != 0) {
            apu.opl_mod[ch].phase = 0.0;
            apu.opl_mod[ch].env_state = 1;
            apu.opl_car[ch].phase = 0.0;
            apu.opl_car[ch].env_state = 1;
        } else if (was_on != 0 and now_on == 0) {
            if (apu.opl_mod[ch].env_state != 0) apu.opl_mod[ch].env_state = 4;
            if (apu.opl_car[ch].env_state != 0) apu.opl_car[ch].env_state = 4;
        }
    }
}

fn dosEmitSample() void {
    if (audio_write_idx >= AUDIO_FRAMES_PER_FRAME) return;

    var mix: f32 = 0.0;
    var any_active = false;

    // 1. PC Speaker (PIT Ch2)
    if ((apu.speaker_port_61 & 0x03) == 0x03 and apu.pit_divisor > 0) {
        any_active = true;
        const denom: u64 = @as(u64, apu.pit_divisor) * @as(u64, AUDIO_SAMPLE_RATE);
        const inc: u32 = @truncate((PIT_CLOCK_HZ << 32) / denom);
        const sq: f32 = if ((apu.spk_phase >> 31) != 0) 6000.0 else -6000.0;
        apu.spk_phase +%= inc;
        mix += sq;
    }

    // 2. AdLib / OPL2 9-channel 2-operator FM
    const ws_en = (apu.opl_regs[0x01] & 0x20) != 0;
    var ch: usize = 0;
    while (ch < 9) : (ch += 1) {
        if (apu.opl_car[ch].env_state == 0 and apu.opl_mod[ch].env_state == 0) continue;
        any_active = true;

        const mod_off = OPL_MOD_OFF[ch];
        const car_off = OPL_CAR_OFF[ch];
        const f_lo: u32 = apu.opl_regs[0xA0 + ch];
        const b0 = apu.opl_regs[0xB0 + ch];
        const f_num: u32 = f_lo | (@as(u32, b0 & 0x03) << 8);
        const block: u5 = @intCast((b0 >> 2) & 0x07);
        const base_freq: f32 = (@as(f32, @floatFromInt(f_num)) * 49716.0) / @as(f32, @floatFromInt(@as(u32, 1) << (20 - block)));
        const base_inc: f32 = base_freq / @as(f32, @floatFromInt(AUDIO_SAMPLE_RATE));

        const mod_mult = @as(f32, @floatFromInt(OPL_MULT_X2[apu.opl_regs[0x20 + mod_off] & 0x0F])) * 0.5;
        const car_mult = @as(f32, @floatFromInt(OPL_MULT_X2[apu.opl_regs[0x20 + car_off] & 0x0F])) * 0.5;

        const mod_tl = OPL_TL_LUT[apu.opl_regs[0x40 + mod_off] & 0x3F];
        const car_tl = OPL_TL_LUT[apu.opl_regs[0x40 + car_off] & 0x3F];
        const mod_ws: u8 = if (ws_en) (apu.opl_regs[0xE0 + mod_off] & 3) else 0;
        const car_ws: u8 = if (ws_en) (apu.opl_regs[0xE0 + car_off] & 3) else 0;

        const c0 = apu.opl_regs[0xC0 + ch];
        const fb_bits = (c0 >> 1) & 7;
        const additive = (c0 & 1) != 0;

        const mod_env = oplStepEnv(&apu.opl_mod[ch], mod_off);
        const car_env = oplStepEnv(&apu.opl_car[ch], car_off);

        const fb_mod: f32 = if (fb_bits == 0) 0.0 else apu.opl_mod[ch].prev_out * @as(f32, @floatFromInt(fb_bits)) * 0.15;
        const mod_out: f32 = oplWaveform(apu.opl_mod[ch].phase + fb_mod, mod_ws) * mod_env * mod_tl;
        apu.opl_mod[ch].prev_out = mod_out;
        apu.opl_mod[ch].phase += base_inc * mod_mult;
        if (apu.opl_mod[ch].phase >= 1.0) apu.opl_mod[ch].phase -= @floor(apu.opl_mod[ch].phase);

        const car_in_phase = if (additive) apu.opl_car[ch].phase else (apu.opl_car[ch].phase + mod_out * 1.5);
        const car_out: f32 = oplWaveform(car_in_phase, car_ws) * car_env * car_tl;
        apu.opl_car[ch].phase += base_inc * car_mult;
        if (apu.opl_car[ch].phase >= 1.0) apu.opl_car[ch].phase -= @floor(apu.opl_car[ch].phase);

        const ch_out: f32 = if (additive) (mod_out + car_out) * 0.5 else car_out;
        mix += ch_out * 3600.0;
    }

    var sample: i16 = 0;
    if (any_active) {
        if (mix >= 32767.0) {
            sample = 32767;
        } else if (mix <= -32767.0) {
            sample = -32767;
        } else {
            sample = @intFromFloat(mix);
        }
    }
    audio_pcm[audio_write_idx * 2] = sample;
    audio_pcm[audio_write_idx * 2 + 1] = sample;
    audio_write_idx += 1;
}

fn tickDosAudio(cyc: u32) void {
    apu.sample_acc += cyc * @as(u32, AUDIO_FRAMES_PER_FRAME);
    while (apu.sample_acc >= CYCLES_PER_FRAME) {
        apu.sample_acc -= CYCLES_PER_FRAME;
        dosEmitSample();
    }
}

// CPU & machine state
var regs: [8]u16 = [_]u16{0} ** 8;
var sregs: [4]u16 = [_]u16{0} ** 4;
var ip: u16 = COM_IP;
var flags: u16 = FLAG_FIXED | FLAG_IF;

var loaded_rom_len: u32 = 0;
var cycles: u64 = 0;
var frame_count: u32 = 0;
var fuel_used: u32 = 0;
var budget_misses: u32 = 0;
var halted: u8 = 0;
var last_error: u32 = ERR_NONE;
var frame_dirty: u8 = 0;

// Hardware & HLE state
var input_mask: u32 = 0;
var key_queue: [16]u16 = [_]u16{0} ** 16;
var key_head: u8 = 0;
var key_tail: u8 = 0;
var video_mode: u8 = 0x13;
var dac_write_idx: u8 = 0;
var dac_write_comp: u8 = 0;
var vga_status: u8 = 0;

// ---------------- Memory & Register Helpers ----------------

inline fn linAddr(seg: u16, off: u16) u32 {
    return ((@as(u32, seg) << 4) +% @as(u32, off)) & 0xFFFFF;
}

inline fn memRead8(addr: u32) u8 {
    return ram[addr & 0xFFFFF];
}

inline fn memWrite8(addr: u32, val: u8) void {
    const a = addr & 0xFFFFF;
    ram[a] = val;
    if (a >= VRAM_OFFSET and a < VRAM_OFFSET + VRAM_LEN) {
        frame_dirty = 1;
    }
}

inline fn memRead16(seg: u16, off: u16) u16 {
    const lo = memRead8(linAddr(seg, off));
    const hi = memRead8(linAddr(seg, off +% 1));
    return @as(u16, lo) | (@as(u16, hi) << 8);
}

inline fn memWrite16(seg: u16, off: u16, val: u16) void {
    memWrite8(linAddr(seg, off), @truncate(val));
    memWrite8(linAddr(seg, off +% 1), @truncate(val >> 8));
}

inline fn fetch8() u8 {
    const v = memRead8(linAddr(sregs[SREG_CS], ip));
    ip +%= 1;
    return v;
}

inline fn fetch16() u16 {
    const lo = fetch8();
    const hi = fetch8();
    return @as(u16, lo) | (@as(u16, hi) << 8);
}

inline fn getReg8(idx: u3) u8 {
    if (idx < 4) {
        return @truncate(regs[idx]);
    }
    return @truncate(regs[idx - 4] >> 8);
}

inline fn setReg8(idx: u3, val: u8) void {
    if (idx < 4) {
        regs[idx] = (regs[idx] & 0xFF00) | @as(u16, val);
    } else {
        regs[idx - 4] = (regs[idx - 4] & 0x00FF) | (@as(u16, val) << 8);
    }
}

inline fn push16(val: u16) void {
    regs[REG_SP] -%= 2;
    memWrite16(sregs[SREG_SS], regs[REG_SP], val);
}

inline fn pop16() u16 {
    const v = memRead16(sregs[SREG_SS], regs[REG_SP]);
    regs[REG_SP] +%= 2;
    return v;
}

// ---------------- Flags Helpers ----------------

inline fn parityEven(v: u8) bool {
    var x = v;
    x ^= x >> 4;
    x ^= x >> 2;
    x ^= x >> 1;
    return (x & 1) == 0;
}

inline fn setFlag(mask: u16, cond: bool) void {
    if (cond) {
        flags |= mask;
    } else {
        flags &= ~mask;
    }
}

inline fn getFlag(mask: u16) bool {
    return (flags & mask) != 0;
}

fn updateSZP8(res: u8) void {
    setFlag(FLAG_ZF, res == 0);
    setFlag(FLAG_SF, (res & 0x80) != 0);
    setFlag(FLAG_PF, parityEven(res));
}

fn updateSZP16(res: u16) void {
    setFlag(FLAG_ZF, res == 0);
    setFlag(FLAG_SF, (res & 0x8000) != 0);
    setFlag(FLAG_PF, parityEven(@truncate(res)));
}

fn aluAdd8(a: u8, b: u8, carry_in: u8) u8 {
    const sum: u16 = @as(u16, a) + @as(u16, b) + @as(u16, carry_in);
    const res: u8 = @truncate(sum);
    setFlag(FLAG_CF, sum > 0xFF);
    setFlag(FLAG_AF, ((a ^ b ^ res) & 0x10) != 0);
    setFlag(FLAG_OF, (((a ^ res) & (b ^ res)) & 0x80) != 0);
    updateSZP8(res);
    return res;
}

fn aluAdd16(a: u16, b: u16, carry_in: u16) u16 {
    const sum: u32 = @as(u32, a) + @as(u32, b) + @as(u32, carry_in);
    const res: u16 = @truncate(sum);
    setFlag(FLAG_CF, sum > 0xFFFF);
    setFlag(FLAG_AF, ((a ^ b ^ res) & 0x10) != 0);
    setFlag(FLAG_OF, (((a ^ res) & (b ^ res)) & 0x8000) != 0);
    updateSZP16(res);
    return res;
}

fn aluSub8(a: u8, b: u8, borrow_in: u8) u8 {
    const diff: i32 = @as(i32, a) - @as(i32, b) - @as(i32, borrow_in);
    const res: u8 = @truncate(@as(u32, @bitCast(diff)));
    setFlag(FLAG_CF, diff < 0);
    setFlag(FLAG_AF, ((a ^ b ^ res) & 0x10) != 0);
    setFlag(FLAG_OF, (((a ^ b) & (a ^ res)) & 0x80) != 0);
    updateSZP8(res);
    return res;
}

fn aluSub16(a: u16, b: u16, borrow_in: u16) u16 {
    const diff: i32 = @as(i32, a) - @as(i32, b) - @as(i32, borrow_in);
    const res: u16 = @truncate(@as(u32, @bitCast(diff)));
    setFlag(FLAG_CF, diff < 0);
    setFlag(FLAG_AF, ((a ^ b ^ res) & 0x10) != 0);
    setFlag(FLAG_OF, (((a ^ b) & (a ^ res)) & 0x8000) != 0);
    updateSZP16(res);
    return res;
}

fn aluLogic8(res: u8) u8 {
    setFlag(FLAG_CF, false);
    setFlag(FLAG_OF, false);
    setFlag(FLAG_AF, false);
    updateSZP8(res);
    return res;
}

fn aluLogic16(res: u16) u16 {
    setFlag(FLAG_CF, false);
    setFlag(FLAG_OF, false);
    setFlag(FLAG_AF, false);
    updateSZP16(res);
    return res;
}

fn evalAlu8(op: u3, a: u8, b: u8) u8 {
    return switch (op) {
        0 => aluAdd8(a, b, 0),
        1 => aluLogic8(a | b),
        2 => aluAdd8(a, b, if (getFlag(FLAG_CF)) 1 else 0),
        3 => aluSub8(a, b, if (getFlag(FLAG_CF)) 1 else 0),
        4 => aluLogic8(a & b),
        5 => aluSub8(a, b, 0),
        6 => aluLogic8(a ^ b),
        7 => blk: {
            _ = aluSub8(a, b, 0);
            break :blk a;
        },
    };
}

fn evalAlu16(op: u3, a: u16, b: u16) u16 {
    return switch (op) {
        0 => aluAdd16(a, b, 0),
        1 => aluLogic16(a | b),
        2 => aluAdd16(a, b, if (getFlag(FLAG_CF)) 1 else 0),
        3 => aluSub16(a, b, if (getFlag(FLAG_CF)) 1 else 0),
        4 => aluLogic16(a & b),
        5 => aluSub16(a, b, 0),
        6 => aluLogic16(a ^ b),
        7 => blk: {
            _ = aluSub16(a, b, 0);
            break :blk a;
        },
    };
}

fn evalCond(cc: u4) bool {
    return switch (cc) {
        0x0 => getFlag(FLAG_OF),
        0x1 => !getFlag(FLAG_OF),
        0x2 => getFlag(FLAG_CF),
        0x3 => !getFlag(FLAG_CF),
        0x4 => getFlag(FLAG_ZF),
        0x5 => !getFlag(FLAG_ZF),
        0x6 => getFlag(FLAG_CF) or getFlag(FLAG_ZF),
        0x7 => !getFlag(FLAG_CF) and !getFlag(FLAG_ZF),
        0x8 => getFlag(FLAG_SF),
        0x9 => !getFlag(FLAG_SF),
        0xA => getFlag(FLAG_PF),
        0xB => !getFlag(FLAG_PF),
        0xC => getFlag(FLAG_SF) != getFlag(FLAG_OF),
        0xD => getFlag(FLAG_SF) == getFlag(FLAG_OF),
        0xE => getFlag(FLAG_ZF) or (getFlag(FLAG_SF) != getFlag(FLAG_OF)),
        0xF => !getFlag(FLAG_ZF) and (getFlag(FLAG_SF) == getFlag(FLAG_OF)),
    };
}

// ---------------- ModR/M Effective Address ----------------

const EA = struct {
    is_reg: bool,
    reg_idx: u3,
    seg: u16,
    off: u16,
};

fn decodeEA(modrm: u8, seg_override: ?usize) EA {
    const mod: u2 = @truncate(modrm >> 6);
    const rm: u3 = @truncate(modrm & 7);
    if (mod == 3) {
        return .{ .is_reg = true, .reg_idx = rm, .seg = 0, .off = 0 };
    }
    var default_seg: usize = SREG_DS;
    var off: u16 = 0;
    if (mod == 0 and rm == 6) {
        off = fetch16();
    } else {
        off = switch (rm) {
            0 => regs[REG_BX] +% regs[REG_SI],
            1 => regs[REG_BX] +% regs[REG_DI],
            2 => blk: {
                default_seg = SREG_SS;
                break :blk regs[REG_BP] +% regs[REG_SI];
            },
            3 => blk: {
                default_seg = SREG_SS;
                break :blk regs[REG_BP] +% regs[REG_DI];
            },
            4 => regs[REG_SI],
            5 => regs[REG_DI],
            6 => blk: {
                default_seg = SREG_SS;
                break :blk regs[REG_BP];
            },
            7 => regs[REG_BX],
        };
        if (mod == 1) {
            const d8: i8 = @bitCast(fetch8());
            off +%= @bitCast(@as(i16, d8));
        } else if (mod == 2) {
            off +%= fetch16();
        }
    }
    const seg_idx = seg_override orelse default_seg;
    return .{ .is_reg = false, .reg_idx = 0, .seg = sregs[seg_idx], .off = off };
}

fn readEA8(ea: EA) u8 {
    if (ea.is_reg) return getReg8(ea.reg_idx);
    return memRead8(linAddr(ea.seg, ea.off));
}

fn writeEA8(ea: EA, val: u8) void {
    if (ea.is_reg) {
        setReg8(ea.reg_idx, val);
    } else {
        memWrite8(linAddr(ea.seg, ea.off), val);
    }
}

fn readEA16(ea: EA) u16 {
    if (ea.is_reg) return regs[ea.reg_idx];
    return memRead16(ea.seg, ea.off);
}

fn writeEA16(ea: EA, val: u16) void {
    if (ea.is_reg) {
        regs[ea.reg_idx] = val;
    } else {
        memWrite16(ea.seg, ea.off, val);
    }
}

// ---------------- Shift & Rotate Helpers ----------------

fn evalShift8(op: u3, val: u8, count_in: u8) u8 {
    const count = count_in & 0x1F;
    if (count == 0) return val;
    var res = val;
    var cf = getFlag(FLAG_CF);
    var i: u8 = 0;
    while (i < count) : (i += 1) {
        switch (op) {
            0 => { // ROL
                cf = (res & 0x80) != 0;
                res = (res << 1) | (if (cf) @as(u8, 1) else 0);
            },
            1 => { // ROR
                cf = (res & 1) != 0;
                res = (res >> 1) | (if (cf) @as(u8, 0x80) else 0);
            },
            2 => { // RCL
                const new_cf = (res & 0x80) != 0;
                res = (res << 1) | (if (cf) @as(u8, 1) else 0);
                cf = new_cf;
            },
            3 => { // RCR
                const new_cf = (res & 1) != 0;
                res = (res >> 1) | (if (cf) @as(u8, 0x80) else 0);
                cf = new_cf;
            },
            4, 6 => { // SHL/SAL
                cf = (res & 0x80) != 0;
                res <<= 1;
            },
            5 => { // SHR
                cf = (res & 1) != 0;
                res >>= 1;
            },
            7 => { // SAR
                cf = (res & 1) != 0;
                res = (res >> 1) | (res & 0x80);
            },
        }
    }
    setFlag(FLAG_CF, cf);
    if (op >= 4) {
        updateSZP8(res);
    }
    if (count == 1) {
        switch (op) {
            0, 2, 4, 6 => setFlag(FLAG_OF, ((res & 0x80) != 0) != cf),
            1, 3 => setFlag(FLAG_OF, (((res >> 7) ^ (res >> 6)) & 1) != 0),
            5 => setFlag(FLAG_OF, (val & 0x80) != 0),
            7 => setFlag(FLAG_OF, false),
        }
    }
    return res;
}

fn evalShift16(op: u3, val: u16, count_in: u8) u16 {
    const count = count_in & 0x1F;
    if (count == 0) return val;
    var res = val;
    var cf = getFlag(FLAG_CF);
    var i: u8 = 0;
    while (i < count) : (i += 1) {
        switch (op) {
            0 => { // ROL
                cf = (res & 0x8000) != 0;
                res = (res << 1) | (if (cf) @as(u16, 1) else 0);
            },
            1 => { // ROR
                cf = (res & 1) != 0;
                res = (res >> 1) | (if (cf) @as(u16, 0x8000) else 0);
            },
            2 => { // RCL
                const new_cf = (res & 0x8000) != 0;
                res = (res << 1) | (if (cf) @as(u16, 1) else 0);
                cf = new_cf;
            },
            3 => { // RCR
                const new_cf = (res & 1) != 0;
                res = (res >> 1) | (if (cf) @as(u16, 0x8000) else 0);
                cf = new_cf;
            },
            4, 6 => { // SHL/SAL
                cf = (res & 0x8000) != 0;
                res <<= 1;
            },
            5 => { // SHR
                cf = (res & 1) != 0;
                res >>= 1;
            },
            7 => { // SAR
                cf = (res & 1) != 0;
                res = (res >> 1) | (res & 0x8000);
            },
        }
    }
    setFlag(FLAG_CF, cf);
    if (op >= 4) {
        updateSZP16(res);
    }
    if (count == 1) {
        switch (op) {
            0, 2, 4, 6 => setFlag(FLAG_OF, ((res & 0x8000) != 0) != cf),
            1, 3 => setFlag(FLAG_OF, (((res >> 15) ^ (res >> 14)) & 1) != 0),
            5 => setFlag(FLAG_OF, (val & 0x8000) != 0),
            7 => setFlag(FLAG_OF, false),
        }
    }
    return res;
}

// ---------------- VGA DAC & Renderer ----------------

fn initDefaultVgaPalette() void {
    // Standard 16 EGA/VGA colors (6-bit RGB 0..63)
    const ega16 = [16][3]u8{
        .{ 0, 0, 0 }, // 0 black
        .{ 0, 0, 42 }, // 1 blue
        .{ 0, 42, 0 }, // 2 green
        .{ 0, 42, 42 }, // 3 cyan
        .{ 42, 0, 0 }, // 4 red
        .{ 42, 0, 42 }, // 5 magenta
        .{ 42, 21, 0 }, // 6 brown
        .{ 42, 42, 42 }, // 7 light gray
        .{ 21, 21, 21 }, // 8 dark gray
        .{ 21, 21, 63 }, // 9 bright blue
        .{ 21, 63, 21 }, // 10 bright green
        .{ 21, 63, 63 }, // 11 bright cyan
        .{ 63, 21, 21 }, // 12 bright red
        .{ 63, 21, 63 }, // 13 bright magenta
        .{ 63, 63, 21 }, // 14 yellow
        .{ 63, 63, 63 }, // 15 white
    };
    var i: usize = 0;
    while (i < 16) : (i += 1) {
        dac[i * 3 + 0] = ega16[i][0];
        dac[i * 3 + 1] = ega16[i][1];
        dac[i * 3 + 2] = ega16[i][2];
    }
    // 16..31 grayscale ramp
    while (i < 32) : (i += 1) {
        const g: u8 = @intCast(((i - 16) * 63) / 15);
        dac[i * 3 + 0] = g;
        dac[i * 3 + 1] = g;
        dac[i * 3 + 2] = g;
    }
    // 32..255 deterministic 6x6x6 RGB cube + tail
    while (i < 256) : (i += 1) {
        const idx = i - 32;
        if (idx < 216) {
            const r: u8 = @intCast(((idx / 36) * 63) / 5);
            const g: u8 = @intCast((((idx / 6) % 6) * 63) / 5);
            const b: u8 = @intCast(((idx % 6) * 63) / 5);
            dac[i * 3 + 0] = r;
            dac[i * 3 + 1] = g;
            dac[i * 3 + 2] = b;
        } else {
            const t: u8 = @intCast(((idx - 216) * 63) / 7);
            dac[i * 3 + 0] = t;
            dac[i * 3 + 1] = 63 - t;
            dac[i * 3 + 2] = 63;
        }
    }
}

fn renderVgaMode13h() void {
    var i: usize = 0;
    while (i < VRAM_LEN) : (i += 1) {
        const c = @as(usize, ram[VRAM_OFFSET + i]);
        const r6 = dac[c * 3 + 0] & 0x3F;
        const g6 = dac[c * 3 + 1] & 0x3F;
        const b6 = dac[c * 3 + 2] & 0x3F;
        const dst = i * 4;
        fb_rgba[dst + 0] = (r6 << 2) | (r6 >> 4);
        fb_rgba[dst + 1] = (g6 << 2) | (g6 >> 4);
        fb_rgba[dst + 2] = (b6 << 2) | (b6 >> 4);
        fb_rgba[dst + 3] = 255;
    }
}

// ---------------- Keyboard & Port I/O + BIOS/DOS HLE ----------------

fn inputMaskToKey() u16 {
    if ((input_mask & BTN_UP) != 0) return 0x4800; // Up arrow
    if ((input_mask & BTN_DOWN) != 0) return 0x5000; // Down arrow
    if ((input_mask & BTN_LEFT) != 0) return 0x4B00; // Left arrow
    if ((input_mask & BTN_RIGHT) != 0) return 0x4D00; // Right arrow
    if ((input_mask & BTN_A) != 0) return 0x3920; // Space
    if ((input_mask & BTN_B) != 0) return 0x2D78; // 'x'
    if ((input_mask & BTN_START) != 0) return 0x1C0D; // Enter
    if ((input_mask & BTN_SELECT) != 0) return 0x011B; // Esc
    return 0;
}

fn peekKey() u16 {
    if (key_head != key_tail) {
        return key_queue[key_head & 15];
    }
    return inputMaskToKey();
}

fn popKey() u16 {
    if (key_head != key_tail) {
        const k = key_queue[key_head & 15];
        key_head = (key_head +% 1) & 15;
        return k;
    }
    return inputMaskToKey();
}

fn portIn8(port: u16) u8 {
    return switch (port) {
        0x60 => @truncate(peekKey() >> 8), // PC XT scancode
        0x61 => @truncate(input_mask), // Active-high button mask (preserved for existing DOS fixtures)
        0x388 => apu.opl_status, // AdLib / OPL2 status register
        0x3DA => vga_status, // VGA Input Status 1 (bit 3 = VRetrace)
        else => 0,
    };
}

fn portOut8(port: u16, val: u8) void {
    switch (port) {
        0x42 => { // PIT 8253/8254 Channel 2 divisor
            if (apu.pit_access == 1) {
                apu.pit_divisor = @as(u16, val);
            } else if (apu.pit_access == 2) {
                apu.pit_divisor = @as(u16, val) << 8;
            } else {
                if (apu.pit_latch_hi == 0) {
                    apu.pit_latch_lo = val;
                    apu.pit_latch_hi = 1;
                } else {
                    apu.pit_divisor = @as(u16, apu.pit_latch_lo) | (@as(u16, val) << 8);
                    apu.pit_latch_hi = 0;
                }
            }
        },
        0x43 => { // PIT 8253/8254 mode/command
            if ((val >> 6) == 2) {
                const access = (val >> 4) & 3;
                if (access != 0) apu.pit_access = access;
                apu.pit_latch_hi = 0;
            }
        },
        0x61 => { // PC Speaker gate & enable (bits 0..1)
            apu.speaker_port_61 = val;
        },
        0x388 => { // AdLib / OPL2 register index
            apu.opl_index = val;
        },
        0x389 => { // AdLib / OPL2 register data
            oplWriteData(val);
        },
        0x3C8 => {
            dac_write_idx = val;
            dac_write_comp = 0;
        },
        0x3C9 => {
            const idx = @as(usize, dac_write_idx) * 3 + @as(usize, dac_write_comp);
            dac[idx] = val & 0x3F;
            dac_write_comp += 1;
            if (dac_write_comp >= 3) {
                dac_write_comp = 0;
                dac_write_idx +%= 1;
            }
            frame_dirty = 1;
        },
        else => {},
    }
}

fn handleInterrupt(vec: u8) void {
    switch (vec) {
        0x10 => { // Video BIOS HLE
            const ah: u8 = @truncate(regs[REG_AX] >> 8);
            const al: u8 = @truncate(regs[REG_AX]);
            switch (ah) {
                0x00 => { // Set Video Mode
                    video_mode = al & 0x7F;
                    if (video_mode == 0x13) {
                        @memset(ram[VRAM_OFFSET .. VRAM_OFFSET + VRAM_LEN], 0);
                        frame_dirty = 1;
                    }
                },
                0x0C => { // Write Graphics Pixel: AL=color, CX=x, DX=y
                    const x = regs[REG_CX];
                    const y = regs[REG_DX];
                    if (x < FB_WIDTH and y < FB_HEIGHT) {
                        ram[VRAM_OFFSET + @as(u32, y) * FB_WIDTH + @as(u32, x)] = al;
                        frame_dirty = 1;
                    }
                },
                0x0F => { // Get Video Mode
                    regs[REG_AX] = (@as(u16, 40) << 8) | @as(u16, video_mode);
                    regs[REG_BX] &= 0x00FF;
                },
                0x10 => { // Palette DAC control
                    if (al == 0x10) { // Set individual DAC register: BX=idx, DH=R, CH=G, CL=B
                        const idx = @as(usize, regs[REG_BX] & 0xFF) * 3;
                        dac[idx + 0] = @truncate((regs[REG_DX] >> 8) & 0x3F);
                        dac[idx + 1] = @truncate((regs[REG_CX] >> 8) & 0x3F);
                        dac[idx + 2] = @truncate(regs[REG_CX] & 0x3F);
                        frame_dirty = 1;
                    }
                },
                else => {},
            }
        },
        0x16 => { // Keyboard BIOS HLE
            const ah: u8 = @truncate(regs[REG_AX] >> 8);
            switch (ah) {
                0x00, 0x10 => { // Read keystroke
                    regs[REG_AX] = popKey();
                },
                0x01, 0x11 => { // Check keystroke status
                    const k = peekKey();
                    if (k != 0) {
                        regs[REG_AX] = k;
                        setFlag(FLAG_ZF, false);
                    } else {
                        regs[REG_AX] = 0;
                        setFlag(FLAG_ZF, true);
                    }
                },
                0x02, 0x12 => { // Shift / button flags
                    setReg8(0, @truncate(input_mask));
                },
                else => {},
            }
        },
        0x20 => { // DOS 1.0 Terminate
            halted = 1;
        },
        0x21 => { // DOS API HLE
            const ah: u8 = @truncate(regs[REG_AX] >> 8);
            switch (ah) {
                0x06 => { // Direct console I/O
                    const dl: u8 = @truncate(regs[REG_DX]);
                    if (dl == 0xFF) {
                        const k = popKey();
                        if (k != 0) {
                            setReg8(0, @truncate(k));
                            setFlag(FLAG_ZF, false);
                        } else {
                            setReg8(0, 0);
                            setFlag(FLAG_ZF, true);
                        }
                    }
                },
                0x0B => { // Check STDIN status
                    setReg8(0, if (peekKey() != 0) 0xFF else 0x00);
                },
                0x2C => { // Get deterministic time derived from frame_count
                    const total_cs: u32 = (frame_count *% 100) / 60;
                    const cs: u8 = @intCast(total_cs % 100);
                    const total_s: u32 = total_cs / 100;
                    const sec: u8 = @intCast(total_s % 60);
                    const total_m: u32 = total_s / 60;
                    const min: u8 = @intCast(total_m % 60);
                    const hr: u8 = @intCast((total_m / 60) % 24);
                    regs[REG_CX] = (@as(u16, hr) << 8) | @as(u16, min);
                    regs[REG_DX] = (@as(u16, sec) << 8) | @as(u16, cs);
                },
                0x4C => { // Exit with return code in AL
                    halted = 1;
                },
                else => {},
            }
        },
        else => {},
    }
}

// ---------------- 8086 Instruction Execution ----------------

fn stepOneInstruction() i32 {
    if (halted != 0) return 0;

    var seg_override: ?usize = null;
    var rep_mode: u8 = 0; // 0=none, 1=REPNE(F2), 2=REP/REPE(F3)
    var op: u8 = 0;
    var prefixes: u8 = 0;
    while (prefixes < 4) : (prefixes += 1) {
        op = fetch8();
        switch (op) {
            0x26 => seg_override = SREG_ES,
            0x2E => seg_override = SREG_CS,
            0x36 => seg_override = SREG_SS,
            0x3E => seg_override = SREG_DS,
            0xF2 => rep_mode = 1,
            0xF3 => rep_mode = 2,
            else => break,
        }
    }

    var cyc: u32 = 4;

    // 0x00..0x3F: 8 ALU ops + segment PUSH/POP
    if (op < 0x40) {
        const alu_op: u3 = @truncate((op >> 3) & 7);
        const sub: u3 = @truncate(op & 7);
        switch (sub) {
            0 => { // ALU rm8, r8
                const modrm = fetch8();
                const reg: u3 = @truncate((modrm >> 3) & 7);
                const ea = decodeEA(modrm, seg_override);
                const res = evalAlu8(alu_op, readEA8(ea), getReg8(reg));
                if (alu_op != 7) writeEA8(ea, res);
            },
            1 => { // ALU rm16, r16
                const modrm = fetch8();
                const reg: u3 = @truncate((modrm >> 3) & 7);
                const ea = decodeEA(modrm, seg_override);
                const res = evalAlu16(alu_op, readEA16(ea), regs[reg]);
                if (alu_op != 7) writeEA16(ea, res);
            },
            2 => { // ALU r8, rm8
                const modrm = fetch8();
                const reg: u3 = @truncate((modrm >> 3) & 7);
                const ea = decodeEA(modrm, seg_override);
                const res = evalAlu8(alu_op, getReg8(reg), readEA8(ea));
                if (alu_op != 7) setReg8(reg, res);
            },
            3 => { // ALU r16, rm16
                const modrm = fetch8();
                const reg: u3 = @truncate((modrm >> 3) & 7);
                const ea = decodeEA(modrm, seg_override);
                const res = evalAlu16(alu_op, regs[reg], readEA16(ea));
                if (alu_op != 7) regs[reg] = res;
            },
            4 => { // ALU AL, imm8
                const imm = fetch8();
                const res = evalAlu8(alu_op, getReg8(0), imm);
                if (alu_op != 7) setReg8(0, res);
            },
            5 => { // ALU AX, imm16
                const imm = fetch16();
                const res = evalAlu16(alu_op, regs[REG_AX], imm);
                if (alu_op != 7) regs[REG_AX] = res;
            },
            6 => { // PUSH sreg (ES=06, CS=0E, SS=16, DS=1E)
                if (op <= 0x1E) {
                    push16(sregs[(op >> 3) & 3]);
                }
            },
            7 => { // POP sreg (ES=07, SS=17, DS=1F)
                if (op == 0x07 or op == 0x17 or op == 0x1F) {
                    sregs[(op >> 3) & 3] = pop16();
                }
            },
        }
    } else if (op >= 0x40 and op <= 0x47) { // INC r16
        const r = op & 7;
        const old_cf = getFlag(FLAG_CF);
        regs[r] = aluAdd16(regs[r], 1, 0);
        setFlag(FLAG_CF, old_cf);
        cyc = 3;
    } else if (op >= 0x48 and op <= 0x4F) { // DEC r16
        const r = op & 7;
        const old_cf = getFlag(FLAG_CF);
        regs[r] = aluSub16(regs[r], 1, 0);
        setFlag(FLAG_CF, old_cf);
        cyc = 3;
    } else if (op >= 0x50 and op <= 0x57) { // PUSH r16
        push16(regs[op & 7]);
        cyc = 11;
    } else if (op >= 0x58 and op <= 0x5F) { // POP r16
        regs[op & 7] = pop16();
        cyc = 8;
    } else if (op == 0x68) { // PUSH imm16 (80186)
        push16(fetch16());
        cyc = 10;
    } else if (op == 0x6A) { // PUSH imm8 sign-extended (80186)
        const s: i8 = @bitCast(fetch8());
        push16(@bitCast(@as(i16, s)));
        cyc = 10;
    } else if (op >= 0x70 and op <= 0x7F) { // Jcc rel8
        const rel: i8 = @bitCast(fetch8());
        if (evalCond(@truncate(op & 0xF))) {
            ip +%= @bitCast(@as(i16, rel));
            cyc = 16;
        } else {
            cyc = 4;
        }
    } else if (op >= 0x80 and op <= 0x83) { // ALU rm, imm
        const modrm = fetch8();
        const alu_op: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        if (op == 0x80 or op == 0x82) {
            const imm = fetch8();
            const res = evalAlu8(alu_op, readEA8(ea), imm);
            if (alu_op != 7) writeEA8(ea, res);
        } else {
            const imm: u16 = if (op == 0x81) fetch16() else blk: {
                const s: i8 = @bitCast(fetch8());
                break :blk @bitCast(@as(i16, s));
            };
            const res = evalAlu16(alu_op, readEA16(ea), imm);
            if (alu_op != 7) writeEA16(ea, res);
        }
    } else if (op == 0x84) { // TEST rm8, r8
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        _ = aluLogic8(readEA8(ea) & getReg8(reg));
    } else if (op == 0x85) { // TEST rm16, r16
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        _ = aluLogic16(readEA16(ea) & regs[reg]);
    } else if (op == 0x86) { // XCHG r8, rm8
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        const a = getReg8(reg);
        const b = readEA8(ea);
        setReg8(reg, b);
        writeEA8(ea, a);
    } else if (op == 0x87) { // XCHG r16, rm16
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        const a = regs[reg];
        const b = readEA16(ea);
        regs[reg] = b;
        writeEA16(ea, a);
    } else if (op == 0x88) { // MOV rm8, r8
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        writeEA8(ea, getReg8(reg));
    } else if (op == 0x89) { // MOV rm16, r16
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        writeEA16(ea, regs[reg]);
    } else if (op == 0x8A) { // MOV r8, rm8
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        setReg8(reg, readEA8(ea));
    } else if (op == 0x8B) { // MOV r16, rm16
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        regs[reg] = readEA16(ea);
    } else if (op == 0x8C) { // MOV rm16, sreg
        const modrm = fetch8();
        const sr: u2 = @truncate((modrm >> 3) & 3);
        const ea = decodeEA(modrm, seg_override);
        writeEA16(ea, sregs[sr]);
    } else if (op == 0x8D) { // LEA r16, m
        const modrm = fetch8();
        const reg: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        regs[reg] = ea.off;
    } else if (op == 0x8E) { // MOV sreg, rm16
        const modrm = fetch8();
        const sr: u2 = @truncate((modrm >> 3) & 3);
        const ea = decodeEA(modrm, seg_override);
        sregs[sr] = readEA16(ea);
    } else if (op == 0x8F) { // POP rm16
        const modrm = fetch8();
        const ea = decodeEA(modrm, seg_override);
        writeEA16(ea, pop16());
    } else if (op >= 0x90 and op <= 0x97) { // NOP / XCHG AX, r16
        const r = op & 7;
        if (r != 0) {
            const tmp = regs[REG_AX];
            regs[REG_AX] = regs[r];
            regs[r] = tmp;
        }
        cyc = 3;
    } else if (op == 0x98) { // CBW
        const al: i8 = @bitCast(getReg8(0));
        regs[REG_AX] = @bitCast(@as(i16, al));
        cyc = 2;
    } else if (op == 0x99) { // CWD
        regs[REG_DX] = if ((regs[REG_AX] & 0x8000) != 0) 0xFFFF else 0x0000;
        cyc = 5;
    } else if (op == 0x9C) { // PUSHF
        push16(flags | FLAG_FIXED);
        cyc = 10;
    } else if (op == 0x9D) { // POPF
        flags = (pop16() & 0x0FD5) | FLAG_FIXED;
        cyc = 8;
    } else if (op == 0xA0) { // MOV AL, moffs8
        const off = fetch16();
        const seg = sregs[seg_override orelse SREG_DS];
        setReg8(0, memRead8(linAddr(seg, off)));
    } else if (op == 0xA1) { // MOV AX, moffs16
        const off = fetch16();
        const seg = sregs[seg_override orelse SREG_DS];
        regs[REG_AX] = memRead16(seg, off);
    } else if (op == 0xA2) { // MOV moffs8, AL
        const off = fetch16();
        const seg = sregs[seg_override orelse SREG_DS];
        memWrite8(linAddr(seg, off), getReg8(0));
    } else if (op == 0xA3) { // MOV moffs16, AX
        const off = fetch16();
        const seg = sregs[seg_override orelse SREG_DS];
        memWrite16(seg, off, regs[REG_AX]);
    } else if (op == 0xA4 or op == 0xA5) { // MOVSB / MOVSW
        const is_word = (op == 0xA5);
        const step_val: u16 = if (is_word) 2 else 1;
        const src_seg = sregs[seg_override orelse SREG_DS];
        const count: u32 = if (rep_mode != 0) @as(u32, regs[REG_CX]) else 1;
        var i: u32 = 0;
        while (i < count) : (i += 1) {
            if (is_word) {
                memWrite16(sregs[SREG_ES], regs[REG_DI], memRead16(src_seg, regs[REG_SI]));
            } else {
                memWrite8(linAddr(sregs[SREG_ES], regs[REG_DI]), memRead8(linAddr(src_seg, regs[REG_SI])));
            }
            if (getFlag(FLAG_DF)) {
                regs[REG_SI] -%= step_val;
                regs[REG_DI] -%= step_val;
            } else {
                regs[REG_SI] +%= step_val;
                regs[REG_DI] +%= step_val;
            }
        }
        if (rep_mode != 0) regs[REG_CX] = 0;
        cyc = if (count > 0) count * 2 else 4;
    } else if (op == 0xA8) { // TEST AL, imm8
        _ = aluLogic8(getReg8(0) & fetch8());
    } else if (op == 0xA9) { // TEST AX, imm16
        _ = aluLogic16(regs[REG_AX] & fetch16());
    } else if (op == 0xAA or op == 0xAB) { // STOSB / STOSW
        const is_word = (op == 0xAB);
        const step_val: u16 = if (is_word) 2 else 1;
        const count: u32 = if (rep_mode != 0) @as(u32, regs[REG_CX]) else 1;
        var i: u32 = 0;
        while (i < count) : (i += 1) {
            if (is_word) {
                memWrite16(sregs[SREG_ES], regs[REG_DI], regs[REG_AX]);
            } else {
                memWrite8(linAddr(sregs[SREG_ES], regs[REG_DI]), getReg8(0));
            }
            if (getFlag(FLAG_DF)) {
                regs[REG_DI] -%= step_val;
            } else {
                regs[REG_DI] +%= step_val;
            }
        }
        if (rep_mode != 0) regs[REG_CX] = 0;
        cyc = if (count > 0) count else 4;
    } else if (op == 0xAC or op == 0xAD) { // LODSB / LODSW
        const is_word = (op == 0xAD);
        const step_val: u16 = if (is_word) 2 else 1;
        const src_seg = sregs[seg_override orelse SREG_DS];
        const count: u32 = if (rep_mode != 0) @as(u32, regs[REG_CX]) else 1;
        var i: u32 = 0;
        while (i < count) : (i += 1) {
            if (is_word) {
                regs[REG_AX] = memRead16(src_seg, regs[REG_SI]);
            } else {
                setReg8(0, memRead8(linAddr(src_seg, regs[REG_SI])));
            }
            if (getFlag(FLAG_DF)) {
                regs[REG_SI] -%= step_val;
            } else {
                regs[REG_SI] +%= step_val;
            }
        }
        if (rep_mode != 0) regs[REG_CX] = 0;
        cyc = if (count > 0) count else 4;
    } else if (op >= 0xB0 and op <= 0xB7) { // MOV r8, imm8
        setReg8(@truncate(op & 7), fetch8());
        cyc = 4;
    } else if (op >= 0xB8 and op <= 0xBF) { // MOV r16, imm16
        regs[op & 7] = fetch16();
        cyc = 4;
    } else if (op == 0xC0 or op == 0xC1) { // Shift/rotate by imm8 (80186)
        const modrm = fetch8();
        const sh_op: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        const cnt = fetch8();
        if (op == 0xC0) {
            writeEA8(ea, evalShift8(sh_op, readEA8(ea), cnt));
        } else {
            writeEA16(ea, evalShift16(sh_op, readEA16(ea), cnt));
        }
    } else if (op == 0xC2) { // RET imm16
        const pop_bytes = fetch16();
        ip = pop16();
        regs[REG_SP] +%= pop_bytes;
        cyc = 12;
    } else if (op == 0xC3) { // RET
        ip = pop16();
        cyc = 8;
    } else if (op == 0xC6) { // MOV rm8, imm8
        const modrm = fetch8();
        const ea = decodeEA(modrm, seg_override);
        writeEA8(ea, fetch8());
    } else if (op == 0xC7) { // MOV rm16, imm16
        const modrm = fetch8();
        const ea = decodeEA(modrm, seg_override);
        writeEA16(ea, fetch16());
    } else if (op == 0xCD) { // INT imm8
        const vec = fetch8();
        handleInterrupt(vec);
        cyc = 20;
    } else if (op == 0xCF) { // IRET
        ip = pop16();
        sregs[SREG_CS] = pop16();
        flags = (pop16() & 0x0FD5) | FLAG_FIXED;
        cyc = 24;
    } else if (op >= 0xD0 and op <= 0xD3) { // Shift/rotate by 1 or CL
        const modrm = fetch8();
        const sh_op: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        const cnt: u8 = if ((op & 2) != 0) getReg8(1) else 1;
        if ((op & 1) == 0) {
            writeEA8(ea, evalShift8(sh_op, readEA8(ea), cnt));
        } else {
            writeEA16(ea, evalShift16(sh_op, readEA16(ea), cnt));
        }
    } else if (op >= 0xE0 and op <= 0xE3) { // LOOPNE / LOOPE / LOOP / JCXZ
        const rel: i8 = @bitCast(fetch8());
        var take = false;
        if (op == 0xE3) {
            take = regs[REG_CX] == 0;
        } else {
            regs[REG_CX] -%= 1;
            take = regs[REG_CX] != 0;
            if (op == 0xE0) take = take and !getFlag(FLAG_ZF);
            if (op == 0xE1) take = take and getFlag(FLAG_ZF);
        }
        if (take) {
            ip +%= @bitCast(@as(i16, rel));
            cyc = 17;
        } else {
            cyc = 5;
        }
    } else if (op == 0xE4) { // IN AL, imm8
        setReg8(0, portIn8(fetch8()));
        cyc = 10;
    } else if (op == 0xE5) { // IN AX, imm8
        const p: u16 = fetch8();
        regs[REG_AX] = @as(u16, portIn8(p)) | (@as(u16, portIn8(p +% 1)) << 8);
        cyc = 10;
    } else if (op == 0xE6) { // OUT imm8, AL
        portOut8(fetch8(), getReg8(0));
        cyc = 10;
    } else if (op == 0xE7) { // OUT imm8, AX
        const p: u16 = fetch8();
        portOut8(p, @truncate(regs[REG_AX]));
        portOut8(p +% 1, @truncate(regs[REG_AX] >> 8));
        cyc = 10;
    } else if (op == 0xE8) { // CALL rel16
        const rel = fetch16();
        push16(ip);
        ip +%= rel;
        cyc = 19;
    } else if (op == 0xE9) { // JMP rel16
        const rel = fetch16();
        ip +%= rel;
        cyc = 15;
    } else if (op == 0xEB) { // JMP rel8
        const rel: i8 = @bitCast(fetch8());
        ip +%= @bitCast(@as(i16, rel));
        cyc = 15;
    } else if (op == 0xEC) { // IN AL, DX
        setReg8(0, portIn8(regs[REG_DX]));
        cyc = 8;
    } else if (op == 0xED) { // IN AX, DX
        const p = regs[REG_DX];
        regs[REG_AX] = @as(u16, portIn8(p)) | (@as(u16, portIn8(p +% 1)) << 8);
        cyc = 8;
    } else if (op == 0xEE) { // OUT DX, AL
        portOut8(regs[REG_DX], getReg8(0));
        cyc = 8;
    } else if (op == 0xEF) { // OUT DX, AX
        const p = regs[REG_DX];
        portOut8(p, @truncate(regs[REG_AX]));
        portOut8(p +% 1, @truncate(regs[REG_AX] >> 8));
        cyc = 8;
    } else if (op == 0xF4) { // HLT
        halted = 1;
        cyc = 2;
    } else if (op == 0xF5) { // CMC
        setFlag(FLAG_CF, !getFlag(FLAG_CF));
        cyc = 2;
    } else if (op == 0xF6) { // Unary group 8-bit
        const modrm = fetch8();
        const sub: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        const v = readEA8(ea);
        switch (sub) {
            0, 1 => _ = aluLogic8(v & fetch8()),
            2 => writeEA8(ea, ~v),
            3 => writeEA8(ea, aluSub8(0, v, 0)),
            4 => { // MUL rm8
                const prod: u16 = @as(u16, getReg8(0)) * @as(u16, v);
                regs[REG_AX] = prod;
                const hi_nz = (prod >> 8) != 0;
                setFlag(FLAG_CF, hi_nz);
                setFlag(FLAG_OF, hi_nz);
                cyc = 70;
            },
            5 => { // IMUL rm8
                const sa: i16 = @as(i8, @bitCast(getReg8(0)));
                const sb: i16 = @as(i8, @bitCast(v));
                const prod: i16 = sa * sb;
                regs[REG_AX] = @bitCast(prod);
                const ext: i16 = @as(i8, @truncate(prod));
                const ov = prod != ext;
                setFlag(FLAG_CF, ov);
                setFlag(FLAG_OF, ov);
                cyc = 80;
            },
            6 => { // DIV rm8
                if (v == 0) {
                    last_error = ERR_DIV_BY_ZERO;
                    halted = 1;
                    return -@as(i32, @intCast(ERR_DIV_BY_ZERO));
                }
                const q = regs[REG_AX] / @as(u16, v);
                const r = regs[REG_AX] % @as(u16, v);
                setReg8(0, @truncate(q));
                setReg8(4, @truncate(r));
                cyc = 80;
            },
            7 => { // IDIV rm8
                const sv: i8 = @bitCast(v);
                if (sv == 0) {
                    last_error = ERR_DIV_BY_ZERO;
                    halted = 1;
                    return -@as(i32, @intCast(ERR_DIV_BY_ZERO));
                }
                const sa: i16 = @bitCast(regs[REG_AX]);
                const q = @divTrunc(sa, @as(i16, sv));
                const r = @rem(sa, @as(i16, sv));
                setReg8(0, @truncate(@as(u16, @bitCast(q))));
                setReg8(4, @truncate(@as(u16, @bitCast(r))));
                cyc = 100;
            },
        }
    } else if (op == 0xF7) { // Unary group 16-bit
        const modrm = fetch8();
        const sub: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        const v = readEA16(ea);
        switch (sub) {
            0, 1 => _ = aluLogic16(v & fetch16()),
            2 => writeEA16(ea, ~v),
            3 => writeEA16(ea, aluSub16(0, v, 0)),
            4 => { // MUL rm16
                const prod: u32 = @as(u32, regs[REG_AX]) * @as(u32, v);
                regs[REG_AX] = @truncate(prod);
                regs[REG_DX] = @truncate(prod >> 16);
                const hi_nz = regs[REG_DX] != 0;
                setFlag(FLAG_CF, hi_nz);
                setFlag(FLAG_OF, hi_nz);
                cyc = 118;
            },
            5 => { // IMUL rm16
                const sa: i32 = @as(i16, @bitCast(regs[REG_AX]));
                const sb: i32 = @as(i16, @bitCast(v));
                const prod: i32 = sa * sb;
                const up: u32 = @bitCast(prod);
                regs[REG_AX] = @truncate(up);
                regs[REG_DX] = @truncate(up >> 16);
                const ext: i32 = @as(i16, @truncate(prod));
                const ov = prod != ext;
                setFlag(FLAG_CF, ov);
                setFlag(FLAG_OF, ov);
                cyc = 128;
            },
            6 => { // DIV rm16
                if (v == 0) {
                    last_error = ERR_DIV_BY_ZERO;
                    halted = 1;
                    return -@as(i32, @intCast(ERR_DIV_BY_ZERO));
                }
                const num: u32 = (@as(u32, regs[REG_DX]) << 16) | @as(u32, regs[REG_AX]);
                regs[REG_AX] = @truncate(num / @as(u32, v));
                regs[REG_DX] = @truncate(num % @as(u32, v));
                cyc = 144;
            },
            7 => { // IDIV rm16
                const sv: i16 = @bitCast(v);
                if (sv == 0) {
                    last_error = ERR_DIV_BY_ZERO;
                    halted = 1;
                    return -@as(i32, @intCast(ERR_DIV_BY_ZERO));
                }
                const num: i32 = @bitCast((@as(u32, regs[REG_DX]) << 16) | @as(u32, regs[REG_AX]));
                regs[REG_AX] = @truncate(@as(u32, @bitCast(@divTrunc(num, @as(i32, sv)))));
                regs[REG_DX] = @truncate(@as(u32, @bitCast(@rem(num, @as(i32, sv)))));
                cyc = 165;
            },
        }
    } else if (op == 0xF8) {
        setFlag(FLAG_CF, false);
        cyc = 2;
    } else if (op == 0xF9) {
        setFlag(FLAG_CF, true);
        cyc = 2;
    } else if (op == 0xFA) {
        setFlag(FLAG_IF, false);
        cyc = 2;
    } else if (op == 0xFB) {
        setFlag(FLAG_IF, true);
        cyc = 2;
    } else if (op == 0xFC) {
        setFlag(FLAG_DF, false);
        cyc = 2;
    } else if (op == 0xFD) {
        setFlag(FLAG_DF, true);
        cyc = 2;
    } else if (op == 0xFE) { // INC/DEC rm8
        const modrm = fetch8();
        const sub: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        const old_cf = getFlag(FLAG_CF);
        if (sub == 0) {
            writeEA8(ea, aluAdd8(readEA8(ea), 1, 0));
        } else if (sub == 1) {
            writeEA8(ea, aluSub8(readEA8(ea), 1, 0));
        }
        setFlag(FLAG_CF, old_cf);
    } else if (op == 0xFF) { // INC/DEC/CALL/JMP/PUSH rm16
        const modrm = fetch8();
        const sub: u3 = @truncate((modrm >> 3) & 7);
        const ea = decodeEA(modrm, seg_override);
        switch (sub) {
            0 => {
                const old_cf = getFlag(FLAG_CF);
                writeEA16(ea, aluAdd16(readEA16(ea), 1, 0));
                setFlag(FLAG_CF, old_cf);
            },
            1 => {
                const old_cf = getFlag(FLAG_CF);
                writeEA16(ea, aluSub16(readEA16(ea), 1, 0));
                setFlag(FLAG_CF, old_cf);
            },
            2 => {
                const target = readEA16(ea);
                push16(ip);
                ip = target;
            },
            4 => {
                ip = readEA16(ea);
            },
            6 => {
                push16(readEA16(ea));
            },
            else => {
                last_error = ERR_INVALID_OPCODE;
                halted = 1;
                return -@as(i32, @intCast(ERR_INVALID_OPCODE));
            },
        }
    } else {
        last_error = ERR_INVALID_OPCODE;
        halted = 1;
        return -@as(i32, @intCast(ERR_INVALID_OPCODE));
    }

    cycles +%= cyc;
    fuel_used +%= 1;
    return @intCast(cyc);
}

// ---------------- State Serialization ----------------

inline fn writeU32Le(buf: []u8, off: usize, v: u32) void {
    buf[off + 0] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
    buf[off + 2] = @truncate(v >> 16);
    buf[off + 3] = @truncate(v >> 24);
}

inline fn readU32Le(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off + 0]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

inline fn writeU16Le(buf: []u8, off: usize, v: u16) void {
    buf[off + 0] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
}

inline fn readU16Le(buf: []const u8, off: usize) u16 {
    return @as(u16, buf[off + 0]) | (@as(u16, buf[off + 1]) << 8);
}

// ---------------- Reset & Load ----------------

fn resetCpuAndMemory() void {
    @memset(&ram, 0);
    @memset(&fb_rgba, 0);
    initDefaultVgaPalette();

    @memset(&regs, 0);
    regs[REG_SP] = COM_SP;
    sregs[SREG_CS] = COM_SEG;
    sregs[SREG_DS] = COM_SEG;
    sregs[SREG_ES] = COM_SEG;
    sregs[SREG_SS] = COM_SEG;
    ip = COM_IP;
    flags = FLAG_FIXED | FLAG_IF;

    cycles = 0;
    frame_count = 0;
    fuel_used = 0;
    budget_misses = 0;
    halted = 0;
    last_error = ERR_NONE;
    frame_dirty = 0;

    input_mask = 0;
    @memset(&key_queue, 0);
    key_head = 0;
    key_tail = 0;
    video_mode = 0x13;
    dac_write_idx = 0;
    dac_write_comp = 0;
    vga_status = 0;

    // Minimal DOS PSP at CS:0000h: INT 20h (0xCD 0x20) so RET at top-level exits cleanly
    const psp_base = linAddr(COM_SEG, 0x0000);
    ram[psp_base + 0] = 0xCD;
    ram[psp_base + 1] = 0x20;
    // Push 0x0000 return address on stack at CS:FFFEh
    memWrite16(COM_SEG, COM_SP, 0x0000);

    if (loaded_rom_len > 0) {
        const com_base = linAddr(COM_SEG, COM_IP);
        @memcpy(ram[com_base .. com_base + loaded_rom_len], rom_buf[0..loaded_rom_len]);
    }
    apuReset();
    renderVgaMode13h();
}

// ---------------- Plaza ABI v1 Exports ----------------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn dos_reset() void {
    resetCpuAndMemory();
}

export fn dos_load_rom(len: u32) i32 {
    if (len == 0) {
        last_error = ERR_EMPTY_ROM;
        return -@as(i32, @intCast(ERR_EMPTY_ROM));
    }
    if (len > ROM_CAP) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, @intCast(ERR_ROM_TOO_LARGE));
    }
    if (len >= 2 and ((rom_buf[0] == 0x4D and rom_buf[1] == 0x5A) or (rom_buf[0] == 0x5A and rom_buf[1] == 0x4D))) {
        last_error = ERR_UNSUPPORTED_MZ_EXE;
        return -@as(i32, @intCast(ERR_UNSUPPORTED_MZ_EXE));
    }
    if (len >= 4 and ((rom_buf[0] == 0x7F and rom_buf[1] == 'E' and rom_buf[2] == 'L' and rom_buf[3] == 'F') or
        (rom_buf[0] == 0x00 and rom_buf[1] == 'a' and rom_buf[2] == 's' and rom_buf[3] == 'm')))
    {
        last_error = ERR_INVALID_FORMAT;
        return -@as(i32, @intCast(ERR_INVALID_FORMAT));
    }

    loaded_rom_len = len;
    resetCpuAndMemory();
    return 0;
}

export fn dos_step_instruction() i32 {
    if (loaded_rom_len == 0 or halted != 0) return 0;
    const rc = stepOneInstruction();
    if (frame_dirty != 0) {
        renderVgaMode13h();
    }
    return rc;
}

export fn dos_run_frame(max_fuel_in: u32) i32 {
    if (loaded_rom_len == 0) return 0;
    const max_fuel = @min(@max(max_fuel_in, 1), MAX_ALLOWED_FUEL);
    fuel_used = 0;
    vga_status = 0x00; // Start of active display
    audio_write_idx = 0;

    var frame_cycles: u32 = 0;
    while (frame_cycles < CYCLES_PER_FRAME) {
        if (halted != 0) break;
        if (fuel_used >= max_fuel) {
            budget_misses +%= 1;
            last_error = ERR_FUEL_EXHAUSTED;
            while (audio_write_idx < AUDIO_FRAMES_PER_FRAME) {
                dosEmitSample();
            }
            audio_len = AUDIO_FRAMES_PER_FRAME;
            renderVgaMode13h();
            frame_count +%= 1;
            return 0;
        }
        if (frame_cycles >= VRETRACE_START_CYCLE) {
            vga_status = 0x08; // VRetrace active
        }
        const rc = stepOneInstruction();
        if (rc < 0) {
            renderVgaMode13h();
            return rc;
        }
        const step_cyc: u32 = @intCast(rc);
        frame_cycles +%= step_cyc;
        tickDosAudio(step_cyc);
    }

    while (audio_write_idx < AUDIO_FRAMES_PER_FRAME) {
        dosEmitSample();
    }
    audio_len = AUDIO_FRAMES_PER_FRAME;
    renderVgaMode13h();
    frame_count +%= 1;
    return 1;
}

export fn dos_set_input(mask: u32) void {
    input_mask = mask & 0xFF;
}

export fn dos_push_key(scancode: u32, ascii: u32) void {
    const next_tail: u8 = (key_tail +% 1) & 15;
    if (next_tail == key_head) return; // queue full
    key_queue[key_tail & 15] = (@as(u16, @truncate(scancode)) << 8) | @as(u16, @truncate(ascii));
    key_tail = next_tail;
}

export fn dos_save_state() u32 {
    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    writeU32Le(&state_buf, 0, STATE_MAGIC);
    writeU32Le(&state_buf, 4, STATE_VERSION);
    writeU32Le(&state_buf, 8, loaded_rom_len);
    writeU32Le(&state_buf, 12, frame_count);
    writeU32Le(&state_buf, 16, @truncate(cycles));
    writeU32Le(&state_buf, 20, @truncate(cycles >> 32));
    writeU32Le(&state_buf, 24, input_mask);
    writeU32Le(&state_buf, 28, budget_misses);

    var i: usize = 0;
    while (i < 8) : (i += 1) {
        writeU16Le(&state_buf, 32 + i * 2, regs[i]);
    }
    i = 0;
    while (i < 4) : (i += 1) {
        writeU16Le(&state_buf, 48 + i * 2, sregs[i]);
    }
    writeU16Le(&state_buf, 56, ip);
    writeU16Le(&state_buf, 58, flags);
    state_buf[60] = halted;
    state_buf[61] = video_mode;
    state_buf[62] = dac_write_idx;
    state_buf[63] = dac_write_comp;
    state_buf[64] = vga_status;
    state_buf[65] = key_head;
    state_buf[66] = key_tail;
    state_buf[67] = frame_dirty;
    writeU32Le(&state_buf, 68, last_error);
    i = 0;
    while (i < 16) : (i += 1) {
        writeU16Le(&state_buf, 72 + i * 2, key_queue[i]);
    }

    @memcpy(state_buf[STATE_HEADER_LEN .. STATE_HEADER_LEN + RAM_LEN], &ram);
    @memcpy(state_buf[STATE_HEADER_LEN + RAM_LEN .. STATE_HEADER_LEN + RAM_LEN + DAC_LEN], &dac);
    const apu_off = STATE_HEADER_LEN + RAM_LEN + DAC_LEN;
    const apu_bytes: *const [APU_STATE_LEN]u8 = @ptrCast(&apu);
    @memcpy(state_buf[apu_off .. apu_off + APU_STATE_LEN], apu_bytes);
    return STATE_LEN;
}

export fn dos_load_state(len: u32) i32 {
    // Validate ALL invariants before mutating any live state (atomic)
    if (len != STATE_LEN) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const magic = readU32Le(&state_buf, 0);
    const ver = readU32Le(&state_buf, 4);
    const saved_rom_len = readU32Le(&state_buf, 8);
    if (magic != STATE_MAGIC or ver != STATE_VERSION or saved_rom_len != loaded_rom_len or saved_rom_len == 0) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const saved_halted = state_buf[60];
    const saved_dac_comp = state_buf[63];
    const saved_khead = state_buf[65];
    const saved_ktail = state_buf[66];
    const saved_frame_dirty = state_buf[67];
    if (saved_halted > 1 or saved_dac_comp >= 3 or saved_khead >= 16 or saved_ktail >= 16 or saved_frame_dirty > 1) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    // Commit atomically
    frame_count = readU32Le(&state_buf, 12);
    const cyc_lo = readU32Le(&state_buf, 16);
    const cyc_hi = readU32Le(&state_buf, 20);
    cycles = (@as(u64, cyc_hi) << 32) | @as(u64, cyc_lo);
    input_mask = readU32Le(&state_buf, 24) & 0xFF;
    budget_misses = readU32Le(&state_buf, 28);

    var i: usize = 0;
    while (i < 8) : (i += 1) {
        regs[i] = readU16Le(&state_buf, 32 + i * 2);
    }
    i = 0;
    while (i < 4) : (i += 1) {
        sregs[i] = readU16Le(&state_buf, 48 + i * 2);
    }
    ip = readU16Le(&state_buf, 56);
    flags = (readU16Le(&state_buf, 58) & 0x0FD5) | FLAG_FIXED;
    halted = saved_halted;
    video_mode = state_buf[61];
    dac_write_idx = state_buf[62];
    dac_write_comp = saved_dac_comp;
    vga_status = state_buf[64];
    key_head = saved_khead;
    key_tail = saved_ktail;
    frame_dirty = saved_frame_dirty;
    last_error = readU32Le(&state_buf, 68);
    i = 0;
    while (i < 16) : (i += 1) {
        key_queue[i] = readU16Le(&state_buf, 72 + i * 2);
    }

    @memcpy(&ram, state_buf[STATE_HEADER_LEN .. STATE_HEADER_LEN + RAM_LEN]);
    @memcpy(&dac, state_buf[STATE_HEADER_LEN + RAM_LEN .. STATE_HEADER_LEN + RAM_LEN + DAC_LEN]);
    const apu_off = STATE_HEADER_LEN + RAM_LEN + DAC_LEN;
    const apu_dst: *[APU_STATE_LEN]u8 = @ptrCast(&apu);
    @memcpy(apu_dst, state_buf[apu_off .. apu_off + APU_STATE_LEN]);
    audio_len = 0;
    audio_write_idx = 0;
    renderVgaMode13h();
    return 0;
}

// ---------------- Pointer, Length & Debug Getters ----------------

export fn dos_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba);
}

export fn dos_get_fb_len() u32 {
    return FB_LEN;
}

export fn dos_get_ram_ptr() u32 {
    return @intFromPtr(&ram);
}

export fn dos_get_ram_len() u32 {
    return RAM_LEN;
}

export fn dos_get_vram_ptr() u32 {
    return @intFromPtr(&ram) + VRAM_OFFSET;
}

export fn dos_get_vram_len() u32 {
    return VRAM_LEN;
}

export fn dos_get_dac_ptr() u32 {
    return @intFromPtr(&dac);
}

export fn dos_get_dac_len() u32 {
    return DAC_LEN;
}

export fn dos_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}

export fn dos_get_rom_cap() u32 {
    return ROM_CAP;
}

export fn dos_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}

export fn dos_get_state_len() u32 {
    return STATE_LEN;
}

export fn dos_get_pc() u32 {
    return @as(u32, ip);
}

export fn dos_get_sp() u32 {
    return @as(u32, regs[REG_SP]);
}

export fn dos_get_flags() u32 {
    return @as(u32, flags);
}

export fn dos_get_reg(idx: u32) u32 {
    if (idx < 8) return @as(u32, regs[idx]);
    return 0;
}

export fn dos_get_sreg(idx: u32) u32 {
    if (idx < 4) return @as(u32, sregs[idx]);
    return 0;
}

export fn dos_read_byte(addr: u32) u32 {
    return @as(u32, ram[addr & 0xFFFFF]);
}

export fn dos_get_cycles() u32 {
    return @truncate(cycles);
}

export fn dos_get_cycles_hi() u32 {
    return @truncate(cycles >> 32);
}

export fn dos_get_frame_count() u32 {
    return frame_count;
}

export fn dos_get_halted() u32 {
    return @as(u32, halted);
}

export fn dos_get_last_error() u32 {
    return last_error;
}

export fn dos_get_fuel_used() u32 {
    return fuel_used;
}

export fn dos_get_budget_misses() u32 {
    return budget_misses;
}

export fn dos_get_frame_dirty() u32 {
    return @as(u32, frame_dirty);
}

export fn dos_get_audio_ptr() u32 {
    return @intCast(@intFromPtr(&audio_pcm[0]));
}

export fn dos_get_audio_len() u32 {
    return audio_len;
}

export fn dos_get_audio_sample_rate() u32 {
    return AUDIO_SAMPLE_RATE;
}
