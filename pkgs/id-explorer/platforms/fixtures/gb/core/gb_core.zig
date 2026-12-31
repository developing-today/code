// Clean-room Sharp SM83 (LR35902) Game Boy (DMG) & Game Boy Color (CGB) Emulator Core
// Compiled with Zig 0.16.0 to import-free wasm32-freestanding WebAssembly.
// License: MIT (matching repository NOTICE).
// Firmware-free post-boot hardware initialization — ZERO proprietary Nintendo boot ROM bytes.

const SCREEN_W: usize = 160;
const SCREEN_H: usize = 144;
const FB_LEN: usize = SCREEN_W * SCREEN_H * 4; // 92,160 bytes RGBA8888
const MAX_ROM_BYTES: usize = 2 * 1024 * 1024; // 2 MiB
const VRAM_SIZE: usize = 16 * 1024; // 2 banks x 8 KiB
const WRAM_SIZE: usize = 32 * 1024; // 8 banks x 4 KiB
const SRAM_SIZE: usize = 32 * 1024; // 4 banks x 8 KiB
const OAM_SIZE: usize = 160;
const IO_SIZE: usize = 128;
const HRAM_SIZE: usize = 127;
const CRAM_SIZE: usize = 64; // 8 palettes x 4 colors x 2 bytes (RGB555)
const T_CYCLES_PER_LINE: u32 = 456;
const T_CYCLES_PER_FRAME: u32 = 70224;

// Error codes (shared with gb.mjs adapter)
const ERR_OK: u32 = 0;
const ERR_TRUNCATED_ROM: u32 = 1;
const ERR_ROM_TOO_LARGE: u32 = 2;
const ERR_BAD_HEADER_CHECKSUM: u32 = 3;
const ERR_UNSUPPORTED_MAPPER: u32 = 4;
const ERR_INVALID_ROM_SIZE: u32 = 5;
const ERR_INVALID_RAM_SIZE: u32 = 6;
const ERR_PROFILE_MISMATCH: u32 = 7;
const ERR_NOT_LOADED: u32 = 8;
const ERR_BAD_STATE: u32 = 9;
const ERR_STATE_MODE_MISMATCH: u32 = 10;
const ERR_STATE_VERSION_MISMATCH: u32 = 11;
const ERR_INVALID_MODE: u32 = 12;
const ERR_FUEL_EXHAUSTED: u32 = 13;

// Hardware mode
const MODE_DMG: u32 = 0;
const MODE_CGB: u32 = 1;

// Snapshot header constants
const STATE_MAGIC_0: u8 = 'G';
const STATE_MAGIC_1: u8 = 'B';
const STATE_MAGIC_2: u8 = 'S';
const STATE_MAGIC_3: u8 = 'T';
const STATE_VERSION: u8 = 1;
// Fixed deterministic snapshot layout size:
// 16 header + 64 scalar/regs/mapper/ppu/timer + 16384 vram + 32768 wram + 32768 sram
// + 160 oam + 128 io + 127 hram + 64 bg_cram + 64 obj_cram + 92160 fb + 4 fnv1a = 174707
const STATE_HEADER_LEN: usize = 16;
const STATE_SCALARS_LEN: usize = 64;
const STATE_OFF_SCALARS: usize = STATE_HEADER_LEN;
const STATE_OFF_VRAM: usize = STATE_OFF_SCALARS + STATE_SCALARS_LEN;
const STATE_OFF_WRAM: usize = STATE_OFF_VRAM + VRAM_SIZE;
const STATE_OFF_SRAM: usize = STATE_OFF_WRAM + WRAM_SIZE;
const STATE_OFF_OAM: usize = STATE_OFF_SRAM + SRAM_SIZE;
const STATE_OFF_IO: usize = STATE_OFF_OAM + OAM_SIZE;
const STATE_OFF_HRAM: usize = STATE_OFF_IO + IO_SIZE;
const STATE_OFF_BG_CRAM: usize = STATE_OFF_HRAM + HRAM_SIZE;
const STATE_OFF_OBJ_CRAM: usize = STATE_OFF_BG_CRAM + CRAM_SIZE;
const STATE_OFF_FB: usize = STATE_OFF_OBJ_CRAM + CRAM_SIZE;
const STATE_OFF_CRC: usize = STATE_OFF_FB + FB_LEN;
const STATE_LEN: usize = STATE_OFF_CRC + 4;

// Classic DMG 4-shade RGBA palette (crisp olive-emerald Game Boy shades)
const DMG_PALETTE = [4][4]u8{
    .{ 0xE0, 0xF8, 0xD0, 0xFF }, // 0: lightest
    .{ 0x88, 0xC0, 0x70, 0xFF }, // 1: light
    .{ 0x34, 0x68, 0x56, 0xFF }, // 2: dark
    .{ 0x08, 0x18, 0x20, 0xFF }, // 3: darkest
};

// Equivalent RGB555 values for DMG-compat carts running on CGB
const DMG_COMPAT_RGB555 = [4]u16{
    rgb888To555(0xE0, 0xF8, 0xD0),
    rgb888To555(0x88, 0xC0, 0x70),
    rgb888To555(0x34, 0x68, 0x56),
    rgb888To555(0x08, 0x18, 0x20),
};

fn rgb888To555(r: u8, g: u8, b: u8) u16 {
    return @as(u16, r >> 3) | (@as(u16, g >> 3) << 5) | (@as(u16, b >> 3) << 10);
}

// Static bounded memory regions (zero heap allocation)
var rom: [MAX_ROM_BYTES]u8 = [_]u8{0} ** MAX_ROM_BYTES;
var vram: [VRAM_SIZE]u8 = [_]u8{0} ** VRAM_SIZE;
var wram: [WRAM_SIZE]u8 = [_]u8{0} ** WRAM_SIZE;
var sram: [SRAM_SIZE]u8 = [_]u8{0} ** SRAM_SIZE;
var oam: [OAM_SIZE]u8 = [_]u8{0} ** OAM_SIZE;
var io: [IO_SIZE]u8 = [_]u8{0} ** IO_SIZE;
var hram: [HRAM_SIZE]u8 = [_]u8{0} ** HRAM_SIZE;
var bg_cram: [CRAM_SIZE]u8 = [_]u8{0} ** CRAM_SIZE;
var obj_cram: [CRAM_SIZE]u8 = [_]u8{0} ** CRAM_SIZE;
var fb: [FB_LEN]u8 = [_]u8{0} ** FB_LEN;
var state_buf: [STATE_LEN]u8 = [_]u8{0} ** STATE_LEN;

// --- Clean-room Sharp SM83 4-channel Stereo APU ---
const AUDIO_SAMPLE_RATE: u32 = 44100;
const AUDIO_FRAMES_PER_FRAME: usize = 735;
const GB_CLOCK_HZ: u32 = 4194304;

var audio_pcm: [AUDIO_FRAMES_PER_FRAME * 2]i16 = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
var audio_len: u32 = 0;
var audio_write_idx: usize = 0;

const GB_DUTY_TABLE: [4][8]u8 = .{
    .{ 0, 0, 0, 0, 0, 0, 0, 1 }, // 12.5%
    .{ 1, 0, 0, 0, 0, 0, 0, 1 }, // 25%
    .{ 1, 0, 0, 0, 0, 1, 1, 1 }, // 50%
    .{ 0, 1, 1, 1, 1, 1, 1, 0 }, // 75%
};
const GB_NOISE_DIV: [8]u32 = .{ 8, 16, 32, 48, 64, 80, 96, 112 };

const GbApuState = struct {
    // CH1 Pulse + Sweep
    ch1_active: bool = false,
    ch1_duty_pos: u8 = 0,
    ch1_env_vol: u8 = 0,
    ch1_env_timer: u8 = 0,
    ch1_length: u8 = 0,
    ch1_timer: u16 = 0,
    ch1_sweep_timer: u8 = 0,
    ch1_sweep_shadow: u16 = 0,
    ch1_sweep_enabled: bool = false,
    // CH2 Pulse
    ch2_active: bool = false,
    ch2_duty_pos: u8 = 0,
    ch2_env_vol: u8 = 0,
    ch2_env_timer: u8 = 0,
    ch2_length: u8 = 0,
    ch2_timer: u16 = 0,
    // CH3 Wave
    ch3_active: bool = false,
    ch3_sample_pos: u8 = 0,
    ch3_length: u16 = 0,
    ch3_timer: u16 = 0,
    // CH4 Noise
    ch4_active: bool = false,
    ch4_env_vol: u8 = 0,
    ch4_env_timer: u8 = 0,
    ch4_length: u8 = 0,
    ch4_timer: u32 = 0,
    ch4_lfsr: u16 = 0x7FFF,
    // Frame sequencer & sample accumulator
    frame_seq_cycles: u16 = 0,
    frame_seq_step: u8 = 0,
    sample_acc: u32 = 0,
};

var apu: GbApuState = .{};

fn apuReset() void {
    apu = .{};
    audio_pcm = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
    audio_len = 0;
    audio_write_idx = 0;
}

fn apuCh1Freq() u16 {
    return @as(u16, io[0x13]) | (@as(u16, io[0x14] & 0x07) << 8);
}

fn apuCh2Freq() u16 {
    return @as(u16, io[0x18]) | (@as(u16, io[0x19] & 0x07) << 8);
}

fn apuCh3Freq() u16 {
    return @as(u16, io[0x1D]) | (@as(u16, io[0x1E] & 0x07) << 8);
}

fn apuCh4Period() u32 {
    const r = io[0x22] & 0x07;
    const s: u5 = @intCast((io[0x22] >> 4) & 0x0F);
    return GB_NOISE_DIV[r] << s;
}

fn apuCalcSweepFreq() u16 {
    const shift: u4 = @intCast(io[0x10] & 0x07);
    const delta = apu.ch1_sweep_shadow >> shift;
    if ((io[0x10] & 0x08) != 0) {
        return apu.ch1_sweep_shadow -% delta;
    }
    return apu.ch1_sweep_shadow +% delta;
}

fn apuClockLength() void {
    if ((io[0x14] & 0x40) != 0 and apu.ch1_length > 0) {
        apu.ch1_length -= 1;
        if (apu.ch1_length == 0) apu.ch1_active = false;
    }
    if ((io[0x19] & 0x40) != 0 and apu.ch2_length > 0) {
        apu.ch2_length -= 1;
        if (apu.ch2_length == 0) apu.ch2_active = false;
    }
    if ((io[0x1E] & 0x40) != 0 and apu.ch3_length > 0) {
        apu.ch3_length -= 1;
        if (apu.ch3_length == 0) apu.ch3_active = false;
    }
    if ((io[0x23] & 0x40) != 0 and apu.ch4_length > 0) {
        apu.ch4_length -= 1;
        if (apu.ch4_length == 0) apu.ch4_active = false;
    }
}

fn apuClockSweep() void {
    if (apu.ch1_sweep_timer > 0) apu.ch1_sweep_timer -= 1;
    if (apu.ch1_sweep_timer == 0) {
        const period = (io[0x10] >> 4) & 0x07;
        apu.ch1_sweep_timer = if (period != 0) period else 8;
        if (apu.ch1_sweep_enabled and period != 0) {
            const new_freq = apuCalcSweepFreq();
            if (new_freq > 2047) {
                apu.ch1_active = false;
            } else if ((io[0x10] & 0x07) != 0) {
                apu.ch1_sweep_shadow = new_freq;
                io[0x13] = @truncate(new_freq & 0xFF);
                io[0x14] = (io[0x14] & 0xF8) | @as(u8, @truncate((new_freq >> 8) & 0x07));
                if (apuCalcSweepFreq() > 2047) {
                    apu.ch1_active = false;
                }
            }
        }
    }
}

fn apuClockEnvelope() void {
    // CH1
    const p1 = io[0x12] & 0x07;
    if (p1 != 0) {
        if (apu.ch1_env_timer > 0) apu.ch1_env_timer -= 1;
        if (apu.ch1_env_timer == 0) {
            apu.ch1_env_timer = p1;
            if ((io[0x12] & 0x08) != 0) {
                if (apu.ch1_env_vol < 15) apu.ch1_env_vol += 1;
            } else {
                if (apu.ch1_env_vol > 0) apu.ch1_env_vol -= 1;
            }
        }
    }
    // CH2
    const p2 = io[0x17] & 0x07;
    if (p2 != 0) {
        if (apu.ch2_env_timer > 0) apu.ch2_env_timer -= 1;
        if (apu.ch2_env_timer == 0) {
            apu.ch2_env_timer = p2;
            if ((io[0x17] & 0x08) != 0) {
                if (apu.ch2_env_vol < 15) apu.ch2_env_vol += 1;
            } else {
                if (apu.ch2_env_vol > 0) apu.ch2_env_vol -= 1;
            }
        }
    }
    // CH4
    const p4 = io[0x21] & 0x07;
    if (p4 != 0) {
        if (apu.ch4_env_timer > 0) apu.ch4_env_timer -= 1;
        if (apu.ch4_env_timer == 0) {
            apu.ch4_env_timer = p4;
            if ((io[0x21] & 0x08) != 0) {
                if (apu.ch4_env_vol < 15) apu.ch4_env_vol += 1;
            } else {
                if (apu.ch4_env_vol > 0) apu.ch4_env_vol -= 1;
            }
        }
    }
}

fn apuWriteReg(offset: u8, val: u8) void {
    if (offset == 0x26) {
        const was_on = (io[0x26] & 0x80) != 0;
        const now_on = (val & 0x80) != 0;
        if (was_on and !now_on) {
            var i: usize = 0x10;
            while (i <= 0x25) : (i += 1) io[i] = 0;
            apu.ch1_active = false;
            apu.ch2_active = false;
            apu.ch3_active = false;
            apu.ch4_active = false;
            apu.ch1_length = 0;
            apu.ch2_length = 0;
            apu.ch3_length = 0;
            apu.ch4_length = 0;
        } else if (!was_on and now_on) {
            apu.frame_seq_step = 0;
            apu.frame_seq_cycles = 0;
        }
        io[0x26] = if (now_on) 0x80 else 0x00;
        return;
    }
    if (offset >= 0x30 and offset <= 0x3F) {
        io[offset] = val;
        return;
    }
    if ((io[0x26] & 0x80) == 0) return;

    io[offset] = val;
    switch (offset) {
        0x11 => apu.ch1_length = 64 - (val & 0x3F),
        0x12 => {
            if ((val & 0xF8) == 0) apu.ch1_active = false;
        },
        0x14 => {
            if ((val & 0x80) != 0) {
                apu.ch1_active = (io[0x12] & 0xF8) != 0;
                if (apu.ch1_length == 0) apu.ch1_length = 64;
                apu.ch1_timer = (2048 - apuCh1Freq()) * 4;
                apu.ch1_env_vol = (io[0x12] >> 4) & 0x0F;
                const p = io[0x12] & 0x07;
                apu.ch1_env_timer = if (p != 0) p else 8;
                apu.ch1_sweep_shadow = apuCh1Freq();
                const sp = (io[0x10] >> 4) & 0x07;
                const ss = io[0x10] & 0x07;
                apu.ch1_sweep_timer = if (sp != 0) sp else 8;
                apu.ch1_sweep_enabled = (sp != 0 or ss != 0);
                if (ss != 0 and apuCalcSweepFreq() > 2047) {
                    apu.ch1_active = false;
                }
            }
        },
        0x16 => apu.ch2_length = 64 - (val & 0x3F),
        0x17 => {
            if ((val & 0xF8) == 0) apu.ch2_active = false;
        },
        0x19 => {
            if ((val & 0x80) != 0) {
                apu.ch2_active = (io[0x17] & 0xF8) != 0;
                if (apu.ch2_length == 0) apu.ch2_length = 64;
                apu.ch2_timer = (2048 - apuCh2Freq()) * 4;
                apu.ch2_env_vol = (io[0x17] >> 4) & 0x0F;
                const p = io[0x17] & 0x07;
                apu.ch2_env_timer = if (p != 0) p else 8;
            }
        },
        0x1A => {
            if ((val & 0x80) == 0) apu.ch3_active = false;
        },
        0x1B => apu.ch3_length = 256 - @as(u16, val),
        0x1E => {
            if ((val & 0x80) != 0) {
                apu.ch3_active = (io[0x1A] & 0x80) != 0;
                if (apu.ch3_length == 0) apu.ch3_length = 256;
                apu.ch3_timer = (2048 - apuCh3Freq()) * 2;
                apu.ch3_sample_pos = 0;
            }
        },
        0x20 => apu.ch4_length = 64 - (val & 0x3F),
        0x21 => {
            if ((val & 0xF8) == 0) apu.ch4_active = false;
        },
        0x23 => {
            if ((val & 0x80) != 0) {
                apu.ch4_active = (io[0x21] & 0xF8) != 0;
                if (apu.ch4_length == 0) apu.ch4_length = 64;
                apu.ch4_timer = apuCh4Period();
                apu.ch4_env_vol = (io[0x21] >> 4) & 0x0F;
                const p = io[0x21] & 0x07;
                apu.ch4_env_timer = if (p != 0) p else 8;
                apu.ch4_lfsr = 0x7FFF;
            }
        },
        else => {},
    }
}

fn apuReadNr52() u8 {
    var st: u8 = (io[0x26] & 0x80) | 0x70;
    if (apu.ch1_active) st |= 0x01;
    if (apu.ch2_active) st |= 0x02;
    if (apu.ch3_active) st |= 0x04;
    if (apu.ch4_active) st |= 0x08;
    return st;
}

fn apuEmitSample() void {
    if (audio_write_idx >= AUDIO_FRAMES_PER_FRAME) return;
    if ((io[0x26] & 0x80) == 0) {
        audio_pcm[audio_write_idx * 2] = 0;
        audio_pcm[audio_write_idx * 2 + 1] = 0;
        audio_write_idx += 1;
        return;
    }

    var c1: i32 = 0;
    if (apu.ch1_active and (io[0x12] & 0xF8) != 0) {
        const d = (io[0x11] >> 6) & 3;
        const v: i32 = @intCast(apu.ch1_env_vol);
        c1 = if (GB_DUTY_TABLE[d][apu.ch1_duty_pos & 7] != 0) v else -v;
    }

    var c2: i32 = 0;
    if (apu.ch2_active and (io[0x17] & 0xF8) != 0) {
        const d = (io[0x16] >> 6) & 3;
        const v: i32 = @intCast(apu.ch2_env_vol);
        c2 = if (GB_DUTY_TABLE[d][apu.ch2_duty_pos & 7] != 0) v else -v;
    }

    var c3: i32 = 0;
    if (apu.ch3_active and (io[0x1A] & 0x80) != 0) {
        const lvl = (io[0x1C] >> 5) & 3;
        if (lvl != 0) {
            const byte = io[0x30 + (apu.ch3_sample_pos >> 1)];
            const nib: u8 = if ((apu.ch3_sample_pos & 1) == 0) (byte >> 4) else (byte & 0x0F);
            const shifted: i32 = switch (lvl) {
                1 => (@as(i32, nib) * 2) - 15,
                2 => @as(i32, nib) - 8,
                3 => (@as(i32, nib) >> 1) - 4,
                else => 0,
            };
            c3 = shifted;
        }
    }

    var c4: i32 = 0;
    if (apu.ch4_active and (io[0x21] & 0xF8) != 0) {
        const v: i32 = @intCast(apu.ch4_env_vol);
        c4 = if ((apu.ch4_lfsr & 1) == 0) v else -v;
    }

    const nr51 = io[0x25];
    var left: i32 = 0;
    var right: i32 = 0;
    if ((nr51 & 0x10) != 0) left += c1;
    if ((nr51 & 0x20) != 0) left += c2;
    if ((nr51 & 0x40) != 0) left += c3;
    if ((nr51 & 0x80) != 0) left += c4;
    if ((nr51 & 0x01) != 0) right += c1;
    if ((nr51 & 0x02) != 0) right += c2;
    if ((nr51 & 0x04) != 0) right += c3;
    if ((nr51 & 0x08) != 0) right += c4;

    const nr50 = io[0x24];
    const vol_l: i32 = @as(i32, (nr50 >> 4) & 7) + 1;
    const vol_r: i32 = @as(i32, nr50 & 7) + 1;

    var out_l = left * vol_l * 64;
    var out_r = right * vol_r * 64;
    if (out_l > 32767) out_l = 32767 else if (out_l < -32767) out_l = -32767;
    if (out_r > 32767) out_r = 32767 else if (out_r < -32767) out_r = -32767;

    audio_pcm[audio_write_idx * 2] = @intCast(out_l);
    audio_pcm[audio_write_idx * 2 + 1] = @intCast(out_r);
    audio_write_idx += 1;
}

fn tickApu(t_cycles: u32) void {
    const apu_on = (io[0x26] & 0x80) != 0;
    if (apu_on) {
        // Frame sequencer (512 Hz = every 8192 T-cycles)
        apu.frame_seq_cycles += @intCast(t_cycles);
        while (apu.frame_seq_cycles >= 8192) {
            apu.frame_seq_cycles -= 8192;
            if ((apu.frame_seq_step & 1) == 0) apuClockLength();
            if (apu.frame_seq_step == 2 or apu.frame_seq_step == 6) apuClockSweep();
            if (apu.frame_seq_step == 7) apuClockEnvelope();
            apu.frame_seq_step = (apu.frame_seq_step + 1) & 7;
        }

        // CH1 timer
        if (apu.ch1_active) {
            var rem: u32 = t_cycles;
            while (rem > 0) {
                if (apu.ch1_timer > rem) {
                    apu.ch1_timer -= @intCast(rem);
                    break;
                }
                rem -= apu.ch1_timer;
                const p = (2048 - apuCh1Freq()) * 4;
                apu.ch1_timer = if (p > 0) p else 4;
                apu.ch1_duty_pos = (apu.ch1_duty_pos + 1) & 7;
            }
        }
        // CH2 timer
        if (apu.ch2_active) {
            var rem: u32 = t_cycles;
            while (rem > 0) {
                if (apu.ch2_timer > rem) {
                    apu.ch2_timer -= @intCast(rem);
                    break;
                }
                rem -= apu.ch2_timer;
                const p = (2048 - apuCh2Freq()) * 4;
                apu.ch2_timer = if (p > 0) p else 4;
                apu.ch2_duty_pos = (apu.ch2_duty_pos + 1) & 7;
            }
        }
        // CH3 timer
        if (apu.ch3_active) {
            var rem: u32 = t_cycles;
            while (rem > 0) {
                if (apu.ch3_timer > rem) {
                    apu.ch3_timer -= @intCast(rem);
                    break;
                }
                rem -= apu.ch3_timer;
                const p = (2048 - apuCh3Freq()) * 2;
                apu.ch3_timer = if (p > 0) p else 2;
                apu.ch3_sample_pos = (apu.ch3_sample_pos + 1) & 31;
            }
        }
        // CH4 timer
        if (apu.ch4_active) {
            var rem: u32 = t_cycles;
            while (rem > 0) {
                if (apu.ch4_timer > rem) {
                    apu.ch4_timer -= rem;
                    break;
                }
                rem -= apu.ch4_timer;
                const p = apuCh4Period();
                apu.ch4_timer = if (p > 0) p else 8;
                const xor_bit: u16 = (apu.ch4_lfsr & 1) ^ ((apu.ch4_lfsr >> 1) & 1);
                apu.ch4_lfsr = (apu.ch4_lfsr >> 1) | (xor_bit << 14);
                if ((io[0x22] & 0x08) != 0) {
                    apu.ch4_lfsr = (apu.ch4_lfsr & ~@as(u16, 1 << 6)) | (xor_bit << 6);
                }
            }
        }
    }

    // Sample emission at 44,100 Hz
    apu.sample_acc += t_cycles * AUDIO_SAMPLE_RATE;
    while (apu.sample_acc >= GB_CLOCK_HZ) {
        apu.sample_acc -= GB_CLOCK_HZ;
        apuEmitSample();
    }
}

fn apuPackIntoStateIo(dst_io: []u8) void {
    // Pack 32 bytes into completely unused IO register slots: 0x57..0x67 (17 B) and 0x71..0x7F (15 B).
    // Slot A: 0x57..0x67 (17 bytes)
    dst_io[0x57] = (if (apu.ch1_active) @as(u8, 0x80) else 0) | ((apu.ch1_duty_pos & 7) << 4) | (apu.ch1_env_vol & 0x0F);
    dst_io[0x58] = apu.ch1_length;
    dst_io[0x59] = ((apu.ch1_env_timer & 0x0F) << 4) | (apu.ch1_sweep_timer & 0x0F);
    dst_io[0x5A] = @truncate(apu.ch1_timer & 0xFF);
    dst_io[0x5B] = @truncate(apu.ch1_timer >> 8);
    dst_io[0x5C] = @truncate(apu.ch1_sweep_shadow & 0xFF);
    dst_io[0x5D] = @as(u8, @truncate((apu.ch1_sweep_shadow >> 8) & 0x07)) | (if (apu.ch1_sweep_enabled) @as(u8, 0x80) else 0);

    dst_io[0x5E] = (if (apu.ch2_active) @as(u8, 0x80) else 0) | ((apu.ch2_duty_pos & 7) << 4) | (apu.ch2_env_vol & 0x0F);
    dst_io[0x5F] = apu.ch2_length;
    dst_io[0x60] = apu.ch2_env_timer;
    dst_io[0x61] = @truncate(apu.ch2_timer & 0xFF);
    dst_io[0x62] = @truncate(apu.ch2_timer >> 8);

    dst_io[0x63] = (if (apu.ch3_active) @as(u8, 0x80) else 0) | (apu.ch3_sample_pos & 0x1F);
    dst_io[0x64] = @truncate(apu.ch3_length & 0xFF);
    dst_io[0x65] = @truncate(apu.ch3_length >> 8);
    dst_io[0x66] = @truncate(apu.ch3_timer & 0xFF);
    dst_io[0x67] = @truncate(apu.ch3_timer >> 8);

    // Slot B: 0x71..0x7F (15 bytes)
    dst_io[0x71] = (if (apu.ch4_active) @as(u8, 0x80) else 0) | ((apu.ch4_env_timer & 7) << 4) | (apu.ch4_env_vol & 0x0F);
    dst_io[0x72] = apu.ch4_length;
    dst_io[0x73] = @truncate(apu.ch4_timer & 0xFF);
    dst_io[0x74] = @truncate((apu.ch4_timer >> 8) & 0xFF);
    dst_io[0x75] = @truncate((apu.ch4_timer >> 16) & 0xFF);
    dst_io[0x76] = @truncate(apu.ch4_lfsr & 0xFF);
    dst_io[0x77] = @truncate(apu.ch4_lfsr >> 8);
    dst_io[0x78] = @truncate(apu.frame_seq_cycles & 0xFF);
    dst_io[0x79] = @truncate(apu.frame_seq_cycles >> 8);
    dst_io[0x7A] = apu.frame_seq_step;
    dst_io[0x7B] = @truncate(apu.sample_acc & 0xFF);
    dst_io[0x7C] = @truncate((apu.sample_acc >> 8) & 0xFF);
    dst_io[0x7D] = @truncate((apu.sample_acc >> 16) & 0xFF);
    dst_io[0x7E] = @truncate((apu.sample_acc >> 24) & 0xFF);
    dst_io[0x7F] = 0xA5; // marker
}

fn apuUnpackFromStateIo(src_io: []const u8) void {
    apu = .{};
    if (src_io[0x7F] != 0xA5) return;
    apu.ch1_active = (src_io[0x57] & 0x80) != 0;
    apu.ch1_duty_pos = (src_io[0x57] >> 4) & 7;
    apu.ch1_env_vol = src_io[0x57] & 0x0F;
    apu.ch1_length = src_io[0x58];
    apu.ch1_env_timer = (src_io[0x59] >> 4) & 0x0F;
    apu.ch1_sweep_timer = src_io[0x59] & 0x0F;
    apu.ch1_timer = @as(u16, src_io[0x5A]) | (@as(u16, src_io[0x5B]) << 8);
    apu.ch1_sweep_shadow = @as(u16, src_io[0x5C]) | (@as(u16, src_io[0x5D] & 0x07) << 8);
    apu.ch1_sweep_enabled = (src_io[0x5D] & 0x80) != 0;

    apu.ch2_active = (src_io[0x5E] & 0x80) != 0;
    apu.ch2_duty_pos = (src_io[0x5E] >> 4) & 7;
    apu.ch2_env_vol = src_io[0x5E] & 0x0F;
    apu.ch2_length = src_io[0x5F];
    apu.ch2_env_timer = src_io[0x60];
    apu.ch2_timer = @as(u16, src_io[0x61]) | (@as(u16, src_io[0x62]) << 8);

    apu.ch3_active = (src_io[0x63] & 0x80) != 0;
    apu.ch3_sample_pos = src_io[0x63] & 0x1F;
    apu.ch3_length = @as(u16, src_io[0x64]) | (@as(u16, src_io[0x65]) << 8);
    apu.ch3_timer = @as(u16, src_io[0x66]) | (@as(u16, src_io[0x67]) << 8);

    apu.ch4_active = (src_io[0x71] & 0x80) != 0;
    apu.ch4_env_timer = (src_io[0x71] >> 4) & 7;
    apu.ch4_env_vol = src_io[0x71] & 0x0F;
    apu.ch4_length = src_io[0x72];
    apu.ch4_timer = @as(u32, src_io[0x73]) | (@as(u32, src_io[0x74]) << 8) | (@as(u32, src_io[0x75]) << 16);
    apu.ch4_lfsr = @as(u16, src_io[0x76]) | (@as(u16, src_io[0x77]) << 8);
    apu.frame_seq_cycles = @as(u16, src_io[0x78]) | (@as(u16, src_io[0x79]) << 8);
    apu.frame_seq_step = src_io[0x7A] & 7;
    apu.sample_acc = @as(u32, src_io[0x7B]) | (@as(u32, src_io[0x7C]) << 8) | (@as(u32, src_io[0x7D]) << 16) | (@as(u32, src_io[0x7E]) << 24);
    // Clear unused slots in live io[] so readIO stays clean
    var i: usize = 0x57;
    while (i <= 0x67) : (i += 1) io[i] = 0;
    i = 0x71;
    while (i <= 0x7F) : (i += 1) io[i] = 0;
}

// Cartridge / host metadata
var rom_loaded: bool = false;
var rom_len: u32 = 0;
var rom_banks: u32 = 2;
var sram_len: u32 = 0;
var ram_banks: u32 = 0;
var mapper_type: u8 = 0; // 0=ROM, 1=MBC1, 3=MBC3, 5=MBC5
var cart_has_ram: bool = false;
var cart_has_battery: bool = false;
var cart_cgb_flag: u8 = 0;
var profile_mode: u8 = 0; // 0=DMG, 1=CGB (immutable for session)
var cgb_mode_active: bool = false; // true iff profile_mode==1 && (cgb_flag==0x80 || cgb_flag==0xC0)
var last_error: u32 = ERR_OK;

// CPU registers (Sharp SM83)
var reg_a: u8 = 0x01;
var reg_f: u8 = 0xB0;
var reg_b: u8 = 0x00;
var reg_c: u8 = 0x13;
var reg_d: u8 = 0x00;
var reg_e: u8 = 0xD8;
var reg_h: u8 = 0x01;
var reg_l: u8 = 0x4D;
var reg_sp: u16 = 0xFFFE;
var reg_pc: u16 = 0x0100;

var ime: bool = false;
var ime_pending: bool = false;
var halted: bool = false;
var stopped: bool = false;
var cpu_locked: bool = false;
var halt_bug: bool = false;
var ie_reg: u8 = 0;
var if_reg: u8 = 0xE1;

// Input: active-high 8-bit mask:
// bit0=Right, bit1=Left, bit2=Up, bit3=Down, bit4=A, bit5=B, bit6=Select, bit7=Start
var joypad_state: u8 = 0;

// Mapper state
var ram_enabled: bool = false;
var rom_bank_low: u16 = 1; // MBC1: 5-bit, MBC3: 7-bit, MBC5: 9-bit
var bank_high: u8 = 0; // MBC1: 2-bit high/RAM, MBC3: RAM bank/RTC, MBC5: 4-bit RAM
var mbc1_mode: u8 = 0;

// CGB bank registers & speed / HDMA
var vram_bank: u8 = 0;
var wram_bank: u8 = 1;
var double_speed: bool = false;
var key1_prep: bool = false;
var bcps_reg: u8 = 0;
var ocps_reg: u8 = 0;
var hdma_src: u16 = 0;
var hdma_dst: u16 = 0;
var hdma_remaining: u16 = 0;
var hdma_active: bool = false;

// Timers
var div_counter: u16 = 0xABCC;
var tima_reg: u8 = 0;
var tma_reg: u8 = 0;
var tac_reg: u8 = 0;
var prev_timer_bit: bool = false;

// PPU timing & state
var ppu_dot: u32 = 0;
var ppu_ly: u8 = 0;
var ppu_mode: u8 = 0;
var stat_irq_line: bool = false;
var window_line: u8 = 0;
var window_triggered: bool = false;
var frame_complete: bool = false;
var frame_dirty: bool = false;
var prev_fb_hash: u32 = 0;
var cur_fb_hash: u32 = 2166136261;

// Counters
var total_cycles: u32 = 0;
var frame_count: u32 = 0;
var fuel_used: u32 = 0;

// --- Flag helpers ---
inline fn getZ() bool {
    return (reg_f & 0x80) != 0;
}
inline fn getN() bool {
    return (reg_f & 0x40) != 0;
}
inline fn getH() bool {
    return (reg_f & 0x20) != 0;
}
inline fn getC() bool {
    return (reg_f & 0x10) != 0;
}
inline fn setFlags(z: bool, n: bool, h: bool, c: bool) void {
    reg_f = (if (z) @as(u8, 0x80) else 0) |
        (if (n) @as(u8, 0x40) else 0) |
        (if (h) @as(u8, 0x20) else 0) |
        (if (c) @as(u8, 0x10) else 0);
}
inline fn getAF() u16 {
    return (@as(u16, reg_a) << 8) | @as(u16, reg_f & 0xF0);
}
inline fn setAF(v: u16) void {
    reg_a = @truncate(v >> 8);
    reg_f = @truncate(v & 0xF0);
}
inline fn getBC() u16 {
    return (@as(u16, reg_b) << 8) | @as(u16, reg_c);
}
inline fn setBC(v: u16) void {
    reg_b = @truncate(v >> 8);
    reg_c = @truncate(v);
}
inline fn getDE() u16 {
    return (@as(u16, reg_d) << 8) | @as(u16, reg_e);
}
inline fn setDE(v: u16) void {
    reg_d = @truncate(v >> 8);
    reg_e = @truncate(v);
}
inline fn getHL() u16 {
    return (@as(u16, reg_h) << 8) | @as(u16, reg_l);
}
inline fn setHL(v: u16) void {
    reg_h = @truncate(v >> 8);
    reg_l = @truncate(v);
}

// --- Header validation ---
fn romSizeFromCode(code: u8) u32 {
    return switch (code) {
        0x00 => 32 * 1024,
        0x01 => 64 * 1024,
        0x02 => 128 * 1024,
        0x03 => 256 * 1024,
        0x04 => 512 * 1024,
        0x05 => 1024 * 1024,
        0x06 => 2048 * 1024,
        else => 0,
    };
}

fn ramSizeFromCode(code: u8) i32 {
    return switch (code) {
        0x00 => 0,
        0x01 => 2048,
        0x02 => 8192,
        0x03 => 32768,
        else => -1, // unsupported or exceeds 32 KiB save slot
    };
}

fn mapperFromCartType(cart_type: u8) i32 {
    return switch (cart_type) {
        0x00 => 0, // ROM only
        0x01, 0x02, 0x03 => 1, // MBC1
        0x11, 0x12, 0x13 => 3, // MBC3 (deterministic zeroed RTC, no host clock leak)
        0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E => 5, // MBC5
        else => -1,
    };
}

fn cartTypeHasRam(cart_type: u8) bool {
    return switch (cart_type) {
        0x02, 0x03, 0x12, 0x13, 0x1A, 0x1B, 0x1D, 0x1E => true,
        else => false,
    };
}

fn cartTypeHasBattery(cart_type: u8) bool {
    return switch (cart_type) {
        0x03, 0x13, 0x1B, 0x1E => true,
        else => false,
    };
}

fn computeHeaderChecksum(data: [*]const u8) u8 {
    var x: u8 = 0;
    var i: usize = 0x0134;
    while (i <= 0x014C) : (i += 1) {
        x = x -% data[i] -% 1;
    }
    return x;
}

fn validateRomHeader(len: u32, mode: u32) u32 {
    if (mode != MODE_DMG and mode != MODE_CGB) return ERR_INVALID_MODE;
    if (len < 0x150 or len < 32768) return ERR_TRUNCATED_ROM;
    if (len > MAX_ROM_BYTES) return ERR_ROM_TOO_LARGE;

    const declared_rom = romSizeFromCode(rom[0x0148]);
    if (declared_rom == 0 or declared_rom != len) return ERR_INVALID_ROM_SIZE;

    const declared_ram = ramSizeFromCode(rom[0x0149]);
    if (declared_ram < 0) return ERR_INVALID_RAM_SIZE;

    const mapper = mapperFromCartType(rom[0x0147]);
    if (mapper < 0) return ERR_UNSUPPORTED_MAPPER;

    const expected_ck = computeHeaderChecksum(&rom);
    if (expected_ck != rom[0x014D]) return ERR_BAD_HEADER_CHECKSUM;

    const cgb_flag = rom[0x0143];
    if (mode == MODE_DMG and cgb_flag == 0xC0) return ERR_PROFILE_MISMATCH;

    return ERR_OK;
}

// --- Post-boot hardware reset (firmware-free, zero Nintendo boot ROM) ---
fn initHardwareState(clear_sram: bool) void {
    @memset(&vram, 0);
    @memset(&wram, 0);
    if (clear_sram) {
        @memset(&sram, 0);
    }
    @memset(&oam, 0);
    @memset(&io, 0);
    @memset(&hram, 0);
    @memset(&bg_cram, 0);
    @memset(&obj_cram, 0);
    apuReset();

    // Fill framebuffer with DMG lightest shade or white initially
    var px: usize = 0;
    while (px < FB_LEN) : (px += 4) {
        fb[px + 0] = DMG_PALETTE[0][0];
        fb[px + 1] = DMG_PALETTE[0][1];
        fb[px + 2] = DMG_PALETTE[0][2];
        fb[px + 3] = 0xFF;
    }

    if (profile_mode == MODE_CGB) {
        // Pan Docs CGB post-boot registers
        reg_a = 0x11;
        reg_f = 0x80;
        reg_b = 0x00;
        reg_c = 0x00;
        reg_d = 0xFF;
        reg_e = 0x56;
        reg_h = 0x00;
        reg_l = 0x0D;
        cgb_mode_active = (cart_cgb_flag == 0x80 or cart_cgb_flag == 0xC0);
        // Initialize RGB555 palette RAM cleanly (white background / DMG compat shades)
        var p: usize = 0;
        while (p < 8) : (p += 1) {
            var c_idx: usize = 0;
            while (c_idx < 4) : (c_idx += 1) {
                const col = if (cgb_mode_active) @as(u16, 0x7FFF) else DMG_COMPAT_RGB555[c_idx];
                const off = p * 8 + c_idx * 2;
                bg_cram[off] = @truncate(col);
                bg_cram[off + 1] = @truncate(col >> 8);
                obj_cram[off] = @truncate(col);
                obj_cram[off + 1] = @truncate(col >> 8);
            }
        }
    } else {
        // Pan Docs DMG post-boot registers
        reg_a = 0x01;
        reg_f = 0xB0;
        reg_b = 0x00;
        reg_c = 0x13;
        reg_d = 0x00;
        reg_e = 0xD8;
        reg_h = 0x01;
        reg_l = 0x4D;
        cgb_mode_active = false;
    }
    reg_sp = 0xFFFE;
    reg_pc = 0x0100;

    ime = false;
    ime_pending = false;
    halted = false;
    stopped = false;
    cpu_locked = false;
    halt_bug = false;
    ie_reg = 0x00;
    if_reg = 0xE1;

    // Post-boot IO register values (Pan Docs)
    io[0x00] = 0xCF; // P1
    io[0x40] = 0x91; // LCDC
    io[0x41] = 0x81; // STAT
    io[0x42] = 0x00; // SCY
    io[0x43] = 0x00; // SCX
    io[0x44] = 0x00; // LY
    io[0x45] = 0x00; // LYC
    io[0x47] = 0xFC; // BGP
    io[0x48] = 0xFF; // OBP0
    io[0x49] = 0xFF; // OBP1
    io[0x4A] = 0x00; // WY
    io[0x4B] = 0x00; // WX

    ram_enabled = false;
    rom_bank_low = 1;
    bank_high = 0;
    mbc1_mode = 0;

    vram_bank = 0;
    wram_bank = 1;
    double_speed = false;
    key1_prep = false;
    bcps_reg = 0;
    ocps_reg = 0;
    hdma_src = 0;
    hdma_dst = 0;
    hdma_remaining = 0;
    hdma_active = false;

    div_counter = if (profile_mode == MODE_CGB) 0x267C else 0xABCC;
    tima_reg = 0;
    tma_reg = 0;
    tac_reg = 0xF8;
    prev_timer_bit = false;

    ppu_dot = 0;
    ppu_ly = 0;
    ppu_mode = 2;
    stat_irq_line = false;
    window_line = 0;
    window_triggered = false;
    frame_complete = false;
    frame_dirty = true;
    prev_fb_hash = 0;
    cur_fb_hash = 2166136261;

    total_cycles = 0;
    frame_count = 0;
    fuel_used = 0;
    joypad_state = 0;
    last_error = ERR_OK;
}

// --- Memory Bus ---
fn computeRomBank0() u32 {
    if (mapper_type == 1 and mbc1_mode == 1) {
        return (@as(u32, bank_high) << 5) % rom_banks;
    }
    return 0;
}

fn computeRomBank1() u32 {
    const raw: u32 = switch (mapper_type) {
        0 => 1,
        1 => (@as(u32, bank_high) << 5) | (@as(u32, rom_bank_low) & 0x1F),
        3 => @as(u32, rom_bank_low) & 0x7F,
        5 => @as(u32, rom_bank_low) & 0x1FF,
        else => 1,
    };
    return raw % rom_banks;
}

fn readJoypad() u8 {
    const sel = io[0x00] & 0x30;
    var res: u8 = 0xC0 | sel | 0x0F;
    if ((sel & 0x10) == 0) {
        // Direction pad: Right=bit0, Left=bit1, Up=bit2, Down=bit3
        res &= ~(joypad_state & 0x0F);
    }
    if ((sel & 0x20) == 0) {
        // Action buttons: A=bit4->0, B=bit5->1, Select=bit6->2, Start=bit7->3
        res &= ~((joypad_state >> 4) & 0x0F);
    }
    return res;
}

fn readIO(offset: u8) u8 {
    return switch (offset) {
        0x00 => readJoypad(),
        0x04 => @truncate(div_counter >> 8),
        0x05 => tima_reg,
        0x06 => tma_reg,
        0x07 => tac_reg | 0xF8,
        0x0F => if_reg | 0xE0,
        0x26 => apuReadNr52(),
        0x41 => (io[0x41] & 0x78) | (if (ppu_ly == io[0x45]) @as(u8, 0x04) else 0) | (ppu_mode & 0x03) | 0x80,
        0x44 => ppu_ly,
        0x4D => if (cgb_mode_active) ((if (double_speed) @as(u8, 0x80) else 0) | (if (key1_prep) @as(u8, 0x01) else 0) | 0x7E) else 0xFF,
        0x4F => if (cgb_mode_active) (vram_bank | 0xFE) else 0xFF,
        0x55 => if (cgb_mode_active) (if (hdma_active) @truncate((hdma_remaining >> 4) -% 1) else 0xFF) else 0xFF,
        0x68 => if (cgb_mode_active) (bcps_reg | 0x40) else 0xFF,
        0x69 => if (cgb_mode_active) bg_cram[bcps_reg & 0x3F] else 0xFF,
        0x6A => if (cgb_mode_active) (ocps_reg | 0x40) else 0xFF,
        0x6B => if (cgb_mode_active) obj_cram[ocps_reg & 0x3F] else 0xFF,
        0x70 => if (cgb_mode_active) (wram_bank | 0xF8) else 0xFF,
        else => io[offset],
    };
}

fn readMem(addr: u16) u8 {
    return switch (addr) {
        0x0000...0x3FFF => {
            const bank = computeRomBank0();
            const off = bank * 0x4000 + @as(u32, addr);
            return if (off < rom_len) rom[off] else 0xFF;
        },
        0x4000...0x7FFF => {
            const bank = computeRomBank1();
            const off = bank * 0x4000 + @as(u32, addr - 0x4000);
            return if (off < rom_len) rom[off] else 0xFF;
        },
        0x8000...0x9FFF => {
            const bank_off: usize = if (cgb_mode_active) @as(usize, vram_bank & 1) * 0x2000 else 0;
            return vram[bank_off + @as(usize, addr - 0x8000)];
        },
        0xA000...0xBFFF => {
            if (!ram_enabled or !cart_has_ram or sram_len == 0) return 0xFF;
            if (mapper_type == 3 and bank_high >= 0x08 and bank_high <= 0x0C) {
                return 0x00; // Deterministic zeroed RTC registers (zero host clock leak)
            }
            const rbank: u32 = switch (mapper_type) {
                1 => if (mbc1_mode == 1 and ram_banks > 0) (@as(u32, bank_high) % ram_banks) else 0,
                3 => if (ram_banks > 0) (@as(u32, bank_high & 0x03) % ram_banks) else 0,
                5 => if (ram_banks > 0) (@as(u32, bank_high & 0x0F) % ram_banks) else 0,
                else => 0,
            };
            const off = rbank * 0x2000 + @as(u32, addr - 0xA000);
            return if (off < sram_len) sram[off] else 0xFF;
        },
        0xC000...0xCFFF => wram[@as(usize, addr - 0xC000)],
        0xD000...0xDFFF => {
            const bank: usize = if (cgb_mode_active) @as(usize, wram_bank) else 1;
            return wram[bank * 0x1000 + @as(usize, addr - 0xD000)];
        },
        0xE000...0xEFFF => wram[@as(usize, addr - 0xE000)],
        0xF000...0xFDFF => {
            const bank: usize = if (cgb_mode_active) @as(usize, wram_bank) else 1;
            return wram[bank * 0x1000 + @as(usize, addr - 0xF000)];
        },
        0xFE00...0xFE9F => oam[@as(usize, addr - 0xFE00)],
        0xFEA0...0xFEFF => 0x00,
        0xFF00...0xFF7F => readIO(@truncate(addr - 0xFF00)),
        0xFF80...0xFFFE => hram[@as(usize, addr - 0xFF80)],
        0xFFFF => ie_reg,
    };
}

fn doOamDma(page: u8) void {
    const base: u16 = @as(u16, page) << 8;
    var i: u16 = 0;
    while (i < OAM_SIZE) : (i += 1) {
        oam[i] = readMem(base +% i);
    }
}

fn doHdmaBlock() void {
    var i: u16 = 0;
    const bank_off: usize = @as(usize, vram_bank & 1) * 0x2000;
    while (i < 16) : (i += 1) {
        const b = readMem(hdma_src);
        vram[bank_off + (@as(usize, hdma_dst) & 0x1FFF)] = b;
        hdma_src +%= 1;
        hdma_dst = (hdma_dst +% 1) & 0x1FFF;
    }
    if (hdma_remaining >= 16) {
        hdma_remaining -= 16;
    } else {
        hdma_remaining = 0;
    }
    if (hdma_remaining == 0) hdma_active = false;
}

fn writeIO(offset: u8, val: u8) void {
    switch (offset) {
        0x00 => io[0x00] = (val & 0x30) | 0xCF,
        0x04 => {
            div_counter = 0;
            updateTimerEdge();
        },
        0x05 => tima_reg = val,
        0x06 => tma_reg = val,
        0x07 => {
            tac_reg = val & 0x07;
            updateTimerEdge();
        },
        0x0F => if_reg = (val & 0x1F) | 0xE0,
        0x10...0x26, 0x30...0x3F => apuWriteReg(offset, val),
        0x40 => {
            const was_on = (io[0x40] & 0x80) != 0;
            const now_on = (val & 0x80) != 0;
            io[0x40] = val;
            if (was_on and !now_on) {
                ppu_ly = 0;
                ppu_dot = 0;
                ppu_mode = 0;
                window_line = 0;
                window_triggered = false;
            }
        },
        0x41 => {
            io[0x41] = (io[0x41] & 0x07) | (val & 0x78) | 0x80;
            updateStatIrq();
        },
        0x45 => {
            io[0x45] = val;
            updateStatIrq();
        },
        0x46 => {
            io[0x46] = val;
            doOamDma(val);
        },
        0x4D => {
            if (cgb_mode_active) {
                key1_prep = (val & 0x01) != 0;
            }
        },
        0x4F => {
            if (cgb_mode_active) {
                vram_bank = val & 0x01;
            }
        },
        0x51 => {
            if (cgb_mode_active) hdma_src = (hdma_src & 0x00FF) | (@as(u16, val) << 8);
        },
        0x52 => {
            if (cgb_mode_active) hdma_src = (hdma_src & 0xFF00) | (@as(u16, val) & 0xF0);
        },
        0x53 => {
            if (cgb_mode_active) hdma_dst = (hdma_dst & 0x00FF) | ((@as(u16, val) & 0x1F) << 8);
        },
        0x54 => {
            if (cgb_mode_active) hdma_dst = (hdma_dst & 0xFF00) | (@as(u16, val) & 0xF0);
        },
        0x55 => {
            if (cgb_mode_active) {
                const blocks: u16 = (@as(u16, val & 0x7F) + 1) * 16;
                if ((val & 0x80) == 0) {
                    if (hdma_active) {
                        hdma_active = false;
                    } else {
                        hdma_remaining = blocks;
                        while (hdma_remaining > 0) {
                            doHdmaBlock();
                        }
                    }
                } else {
                    hdma_remaining = blocks;
                    hdma_active = true;
                }
            }
        },
        0x68 => {
            if (cgb_mode_active) bcps_reg = val & 0xBF;
        },
        0x69 => {
            if (cgb_mode_active) {
                bg_cram[bcps_reg & 0x3F] = val;
                if ((bcps_reg & 0x80) != 0) {
                    bcps_reg = 0x80 | ((bcps_reg +% 1) & 0x3F);
                }
            }
        },
        0x6A => {
            if (cgb_mode_active) ocps_reg = val & 0xBF;
        },
        0x6B => {
            if (cgb_mode_active) {
                obj_cram[ocps_reg & 0x3F] = val;
                if ((ocps_reg & 0x80) != 0) {
                    ocps_reg = 0x80 | ((ocps_reg +% 1) & 0x3F);
                }
            }
        },
        0x70 => {
            if (cgb_mode_active) {
                const b = val & 0x07;
                wram_bank = if (b == 0) 1 else b;
            }
        },
        else => io[offset] = val,
    }
}

fn writeMem(addr: u16, val: u8) void {
    switch (addr) {
        0x0000...0x1FFF => {
            if (mapper_type != 0) {
                ram_enabled = (val & 0x0F) == 0x0A;
            }
        },
        0x2000...0x2FFF => {
            switch (mapper_type) {
                1 => {
                    var b: u16 = val & 0x1F;
                    if (b == 0) b = 1;
                    rom_bank_low = b;
                },
                3 => {
                    var b: u16 = val & 0x7F;
                    if (b == 0) b = 1;
                    rom_bank_low = b;
                },
                5 => {
                    rom_bank_low = (rom_bank_low & 0x100) | @as(u16, val);
                },
                else => {},
            }
        },
        0x3000...0x3FFF => {
            switch (mapper_type) {
                1 => {
                    var b: u16 = val & 0x1F;
                    if (b == 0) b = 1;
                    rom_bank_low = b;
                },
                3 => {
                    var b: u16 = val & 0x7F;
                    if (b == 0) b = 1;
                    rom_bank_low = b;
                },
                5 => {
                    rom_bank_low = (rom_bank_low & 0x0FF) | (@as(u16, val & 0x01) << 8);
                },
                else => {},
            }
        },
        0x4000...0x5FFF => {
            switch (mapper_type) {
                1 => bank_high = val & 0x03,
                3 => bank_high = val & 0x0F,
                5 => bank_high = val & 0x0F,
                else => {},
            }
        },
        0x6000...0x7FFF => {
            if (mapper_type == 1) {
                mbc1_mode = val & 0x01;
            }
        },
        0x8000...0x9FFF => {
            const bank_off: usize = if (cgb_mode_active) @as(usize, vram_bank & 1) * 0x2000 else 0;
            vram[bank_off + @as(usize, addr - 0x8000)] = val;
        },
        0xA000...0xBFFF => {
            if (!ram_enabled or !cart_has_ram or sram_len == 0) return;
            if (mapper_type == 3 and bank_high >= 0x08 and bank_high <= 0x0C) {
                return; // Deterministic RTC ignores writes
            }
            const rbank: u32 = switch (mapper_type) {
                1 => if (mbc1_mode == 1 and ram_banks > 0) (@as(u32, bank_high) % ram_banks) else 0,
                3 => if (ram_banks > 0) (@as(u32, bank_high & 0x03) % ram_banks) else 0,
                5 => if (ram_banks > 0) (@as(u32, bank_high & 0x0F) % ram_banks) else 0,
                else => 0,
            };
            const off = rbank * 0x2000 + @as(u32, addr - 0xA000);
            if (off < sram_len) sram[off] = val;
        },
        0xC000...0xCFFF => wram[@as(usize, addr - 0xC000)] = val,
        0xD000...0xDFFF => {
            const bank: usize = if (cgb_mode_active) @as(usize, wram_bank) else 1;
            wram[bank * 0x1000 + @as(usize, addr - 0xD000)] = val;
        },
        0xE000...0xEFFF => wram[@as(usize, addr - 0xE000)] = val,
        0xF000...0xFDFF => {
            const bank: usize = if (cgb_mode_active) @as(usize, wram_bank) else 1;
            wram[bank * 0x1000 + @as(usize, addr - 0xF000)] = val;
        },
        0xFE00...0xFE9F => oam[@as(usize, addr - 0xFE00)] = val,
        0xFEA0...0xFEFF => {},
        0xFF00...0xFF7F => writeIO(@truncate(addr - 0xFF00), val),
        0xFF80...0xFFFE => hram[@as(usize, addr - 0xFF80)] = val,
        0xFFFF => ie_reg = val,
    }
}

// --- Timers ---
fn timerBitState() bool {
    if ((tac_reg & 0x04) == 0) return false;
    const shift: u4 = switch (tac_reg & 0x03) {
        0 => 9,
        1 => 3,
        2 => 5,
        3 => 7,
        else => 9,
    };
    return ((div_counter >> shift) & 1) != 0;
}

fn updateTimerEdge() void {
    const cur = timerBitState();
    if (prev_timer_bit and !cur) {
        if (tima_reg == 0xFF) {
            tima_reg = tma_reg;
            if_reg |= 0x04; // Timer interrupt
        } else {
            tima_reg +%= 1;
        }
    }
    prev_timer_bit = cur;
}

fn tickTimers(t_cycles: u32) void {
    var i: u32 = 0;
    while (i < t_cycles) : (i += 1) {
        div_counter +%= 1;
        updateTimerEdge();
    }
}

// --- PPU ---
fn updateStatIrq() void {
    const stat = io[0x41];
    var line = false;
    if ((stat & 0x40) != 0 and ppu_ly == io[0x45]) line = true;
    if ((stat & 0x20) != 0 and ppu_mode == 2) line = true;
    if ((stat & 0x10) != 0 and ppu_mode == 1) line = true;
    if ((stat & 0x08) != 0 and ppu_mode == 0) line = true;
    if (line and !stat_irq_line) {
        if_reg |= 0x02;
    }
    stat_irq_line = line;
}

inline fn expandRgb555(lo: u8, hi: u8) [4]u8 {
    const c: u16 = @as(u16, lo) | (@as(u16, hi) << 8);
    const r5: u8 = @truncate(c & 0x1F);
    const g5: u8 = @truncate((c >> 5) & 0x1F);
    const b5: u8 = @truncate((c >> 10) & 0x1F);
    return .{
        (r5 << 3) | (r5 >> 2),
        (g5 << 3) | (g5 >> 2),
        (b5 << 3) | (b5 >> 2),
        0xFF,
    };
}

inline fn dmgColorFromPal(pal_reg: u8, idx: u2) [4]u8 {
    const shift: u3 = @as(u3, idx) * 2;
    const shade: u2 = @truncate((pal_reg >> shift) & 0x03);
    return DMG_PALETTE[shade];
}

inline fn cgbColorFromCram(cram: *const [CRAM_SIZE]u8, pal_idx: u3, col_idx: u2) [4]u8 {
    const off: usize = @as(usize, pal_idx) * 8 + @as(usize, col_idx) * 2;
    return expandRgb555(cram[off], cram[off + 1]);
}

inline fn writePixel(x: usize, y: usize, rgba: [4]u8) void {
    const off = (y * SCREEN_W + x) * 4;
    fb[off + 0] = rgba[0];
    fb[off + 1] = rgba[1];
    fb[off + 2] = rgba[2];
    fb[off + 3] = rgba[3];
    // Rolling FNV-1a hash for dirty frame tracking
    cur_fb_hash = (cur_fb_hash ^ rgba[0]) *% 16777619;
    cur_fb_hash = (cur_fb_hash ^ rgba[1]) *% 16777619;
    cur_fb_hash = (cur_fb_hash ^ rgba[2]) *% 16777619;
}

fn tileDataAddr(tile_idx: u8, unsigned_mode: bool, bank_sel: u8) usize {
    const bank_off: usize = if (bank_sel != 0) 0x2000 else 0;
    if (unsigned_mode) {
        return bank_off + @as(usize, tile_idx) * 16;
    } else {
        const signed_idx: i32 = @as(i8, @bitCast(tile_idx));
        const base: i32 = 0x1000 + signed_idx * 16;
        return bank_off + @as(usize, @intCast(base));
    }
}

fn renderScanline() void {
    const lcdc = io[0x40];
    const y: usize = ppu_ly;
    if (y >= SCREEN_H) return;

    const scy = io[0x42];
    const scx = io[0x43];
    const bgp = io[0x47];
    const obp0 = io[0x48];
    const obp1 = io[0x49];
    const wy = io[0x4A];
    const wx_raw = io[0x4B];
    const bg_enabled = (lcdc & 0x01) != 0;
    const win_enabled = (lcdc & 0x20) != 0 and ppu_ly >= wy and wx_raw <= 166;
    const obj_enabled = (lcdc & 0x02) != 0;
    const unsigned_tiles = (lcdc & 0x10) != 0;
    const bg_map_base: usize = if ((lcdc & 0x08) != 0) 0x1C00 else 0x1800;
    const win_map_base: usize = if ((lcdc & 0x40) != 0) 0x1C00 else 0x1800;

    var bg_color_idx: [SCREEN_W]u2 = [_]u2{0} ** SCREEN_W;
    var bg_prio: [SCREEN_W]bool = [_]bool{false} ** SCREEN_W;
    var drew_window = false;

    var x: usize = 0;
    while (x < SCREEN_W) : (x += 1) {
        const in_win = win_enabled and (@as(i32, @intCast(x)) >= @as(i32, @intCast(wx_raw)) - 7);
        if (bg_enabled or cgb_mode_active) {
            var map_base = bg_map_base;
            var tx: usize = 0;
            var ty: usize = 0;
            var px_in_tile: u3 = 0;
            var py_in_tile: u3 = 0;

            if (in_win) {
                drew_window = true;
                map_base = win_map_base;
                const wx_pos: usize = @intCast(@as(i32, @intCast(x)) - (@as(i32, @intCast(wx_raw)) - 7));
                const wy_pos: usize = window_line;
                tx = (wx_pos / 8) & 31;
                ty = (wy_pos / 8) & 31;
                px_in_tile = @truncate(wx_pos & 7);
                py_in_tile = @truncate(wy_pos & 7);
            } else {
                const bx: usize = (@as(usize, x) + @as(usize, scx)) & 0xFF;
                const by: usize = (y + @as(usize, scy)) & 0xFF;
                tx = bx / 8;
                ty = by / 8;
                px_in_tile = @truncate(bx & 7);
                py_in_tile = @truncate(by & 7);
            }

            const map_off = map_base + ty * 32 + tx;
            const tile_idx = vram[map_off];
            if (cgb_mode_active) {
                const attr = vram[0x2000 + map_off];
                const pal_idx: u3 = @truncate(attr & 0x07);
                const bank_sel: u8 = if ((attr & 0x08) != 0) 1 else 0;
                const x_flip = (attr & 0x20) != 0;
                const y_flip = (attr & 0x40) != 0;
                bg_prio[x] = (attr & 0x80) != 0;

                const row: usize = if (y_flip) (7 - @as(usize, py_in_tile)) else @as(usize, py_in_tile);
                const bit_idx: u3 = if (x_flip) px_in_tile else (7 - px_in_tile);
                const taddr = tileDataAddr(tile_idx, unsigned_tiles, bank_sel) + row * 2;
                const lo = (vram[taddr] >> bit_idx) & 1;
                const hi = (vram[taddr + 1] >> bit_idx) & 1;
                const cidx: u2 = @truncate((hi << 1) | lo);
                bg_color_idx[x] = cidx;
                writePixel(x, y, cgbColorFromCram(&bg_cram, pal_idx, cidx));
            } else {
                const row: usize = py_in_tile;
                const bit_idx: u3 = 7 - px_in_tile;
                const taddr = tileDataAddr(tile_idx, unsigned_tiles, 0) + row * 2;
                const lo = (vram[taddr] >> bit_idx) & 1;
                const hi = (vram[taddr + 1] >> bit_idx) & 1;
                const cidx: u2 = @truncate((hi << 1) | lo);
                bg_color_idx[x] = cidx;
                if (profile_mode == MODE_CGB) {
                    const shade: u2 = @truncate((bgp >> (@as(u3, cidx) * 2)) & 0x03);
                    writePixel(x, y, cgbColorFromCram(&bg_cram, 0, shade));
                } else {
                    writePixel(x, y, dmgColorFromPal(bgp, cidx));
                }
            }
        } else {
            bg_color_idx[x] = 0;
            writePixel(x, y, if (cgb_mode_active) cgbColorFromCram(&bg_cram, 0, 0) else DMG_PALETTE[0]);
        }
    }

    if (drew_window) {
        window_line +%= 1;
        window_triggered = true;
    }

    // Sprites (max 10 per scanline)
    if (obj_enabled) {
        const sprite_h: i32 = if ((lcdc & 0x04) != 0) 16 else 8;
        var line_sprites: [10]u8 = [_]u8{0} ** 10;
        var count: usize = 0;
        var si: usize = 0;
        while (si < 40 and count < 10) : (si += 1) {
            const sy: i32 = @as(i32, oam[si * 4]) - 16;
            const ly_i: i32 = @intCast(ppu_ly);
            if (ly_i >= sy and ly_i < sy + sprite_h) {
                line_sprites[count] = @truncate(si);
                count += 1;
            }
        }

        // Draw in reverse priority order so highest priority sprite wins
        // (On DMG, lower X then lower OAM index; on CGB, lower OAM index.)
        if (!cgb_mode_active and count > 1) {
            var a_idx: usize = 1;
            while (a_idx < count) : (a_idx += 1) {
                const key = line_sprites[a_idx];
                const key_x = oam[@as(usize, key) * 4 + 1];
                var j: usize = a_idx;
                while (j > 0) {
                    const prev = line_sprites[j - 1];
                    const prev_x = oam[@as(usize, prev) * 4 + 1];
                    if (prev_x > key_x or (prev_x == key_x and prev > key)) {
                        line_sprites[j] = prev;
                        j -= 1;
                    } else {
                        break;
                    }
                }
                line_sprites[j] = key;
            }
        }

        var idx: usize = count;
        while (idx > 0) {
            idx -= 1;
            const oam_i: usize = line_sprites[idx];
            const sy: i32 = @as(i32, oam[oam_i * 4]) - 16;
            const sx: i32 = @as(i32, oam[oam_i * 4 + 1]) - 8;
            var tile_id: u8 = oam[oam_i * 4 + 2];
            const attr: u8 = oam[oam_i * 4 + 3];
            const y_flip = (attr & 0x40) != 0;
            const x_flip = (attr & 0x20) != 0;
            const obj_behind_bg = (attr & 0x80) != 0;
            const bank_sel: u8 = if (cgb_mode_active and (attr & 0x08) != 0) 1 else 0;

            var line_in_spr: i32 = @as(i32, @intCast(ppu_ly)) - sy;
            if (y_flip) line_in_spr = (sprite_h - 1) - line_in_spr;
            if (sprite_h == 16) {
                tile_id &= 0xFE;
            }
            const taddr: usize = @as(usize, bank_sel) * 0x2000 + @as(usize, tile_id) * 16 + @as(usize, @intCast(line_in_spr)) * 2;
            const p0 = vram[taddr];
            const p1 = vram[taddr + 1];

            var px: i32 = 0;
            while (px < 8) : (px += 1) {
                const screen_x = sx + px;
                if (screen_x < 0 or screen_x >= @as(i32, @intCast(SCREEN_W))) continue;
                const ux: usize = @intCast(screen_x);
                const bit_idx: u3 = if (x_flip) @truncate(@as(u32, @intCast(px))) else @truncate(@as(u32, @intCast(7 - px)));
                const lo = (p0 >> bit_idx) & 1;
                const hi = (p1 >> bit_idx) & 1;
                const cidx: u2 = @truncate((hi << 1) | lo);
                if (cidx == 0) continue; // transparent

                // Priority checks
                if (cgb_mode_active) {
                    if (bg_enabled and bg_color_idx[ux] != 0 and (obj_behind_bg or bg_prio[ux])) {
                        continue;
                    }
                    const pal_idx: u3 = @truncate(attr & 0x07);
                    writePixel(ux, y, cgbColorFromCram(&obj_cram, pal_idx, cidx));
                } else {
                    if (obj_behind_bg and bg_color_idx[ux] != 0) continue;
                    const pal_reg = if ((attr & 0x10) != 0) obp1 else obp0;
                    if (profile_mode == MODE_CGB) {
                        const pal_idx: u3 = if ((attr & 0x10) != 0) 1 else 0;
                        const shade: u2 = @truncate((pal_reg >> (@as(u3, cidx) * 2)) & 0x03);
                        writePixel(ux, y, cgbColorFromCram(&obj_cram, pal_idx, shade));
                    } else {
                        writePixel(ux, y, dmgColorFromPal(pal_reg, cidx));
                    }
                }
            }
        }
    }
}

fn tickPpu(t_cycles: u32) void {
    if ((io[0x40] & 0x80) == 0) {
        return; // LCD disabled
    }
    var remaining = t_cycles;
    while (remaining > 0) {
        const step: u32 = if (remaining > 4) 4 else remaining;
        remaining -= step;
        const prev_dot = ppu_dot;
        ppu_dot += step;

        if (ppu_ly < 144) {
            if (ppu_dot < 80) {
                ppu_mode = 2;
            } else if (ppu_dot < 252) {
                ppu_mode = 3;
            } else if (ppu_dot < T_CYCLES_PER_LINE) {
                if (prev_dot < 252) {
                    renderScanline();
                    if (cgb_mode_active and hdma_active) {
                        doHdmaBlock();
                    }
                }
                ppu_mode = 0;
            }
        } else {
            ppu_mode = 1;
        }

        if (ppu_dot >= T_CYCLES_PER_LINE) {
            ppu_dot -= T_CYCLES_PER_LINE;
            ppu_ly +%= 1;
            if (ppu_ly == 144) {
                ppu_mode = 1;
                if_reg |= 0x01; // VBlank interrupt
                frame_complete = true;
                frame_count +%= 1;
                frame_dirty = (cur_fb_hash != prev_fb_hash);
                prev_fb_hash = cur_fb_hash;
                cur_fb_hash = 2166136261;
            } else if (ppu_ly >= 154) {
                ppu_ly = 0;
                ppu_mode = 2;
                window_line = 0;
                window_triggered = false;
            }
        }
        updateStatIrq();
    }
}

// --- CPU Helpers ---
inline fn fetch8() u8 {
    const v = readMem(reg_pc);
    if (halt_bug) {
        halt_bug = false;
    } else {
        reg_pc +%= 1;
    }
    return v;
}

inline fn fetch16() u16 {
    const lo: u16 = fetch8();
    const hi: u16 = fetch8();
    return lo | (hi << 8);
}

inline fn push16(v: u16) void {
    reg_sp -%= 1;
    writeMem(reg_sp, @truncate(v >> 8));
    reg_sp -%= 1;
    writeMem(reg_sp, @truncate(v));
}

inline fn pop16() u16 {
    const lo: u16 = readMem(reg_sp);
    reg_sp +%= 1;
    const hi: u16 = readMem(reg_sp);
    reg_sp +%= 1;
    return lo | (hi << 8);
}

fn readReg8(idx: u3) u8 {
    return switch (idx) {
        0 => reg_b,
        1 => reg_c,
        2 => reg_d,
        3 => reg_e,
        4 => reg_h,
        5 => reg_l,
        6 => readMem(getHL()),
        7 => reg_a,
    };
}

fn writeReg8(idx: u3, val: u8) void {
    switch (idx) {
        0 => reg_b = val,
        1 => reg_c = val,
        2 => reg_d = val,
        3 => reg_e = val,
        4 => reg_h = val,
        5 => reg_l = val,
        6 => writeMem(getHL(), val),
        7 => reg_a = val,
    }
}

fn checkCond(cc: u2) bool {
    return switch (cc) {
        0 => !getZ(),
        1 => getZ(),
        2 => !getC(),
        3 => getC(),
    };
}

fn aluAdd(val: u8, carry_in: u8) void {
    const a16: u16 = reg_a;
    const v16: u16 = val;
    const c16: u16 = carry_in;
    const res = a16 + v16 + c16;
    const h = ((a16 & 0x0F) + (v16 & 0x0F) + c16) > 0x0F;
    reg_a = @truncate(res);
    setFlags(reg_a == 0, false, h, res > 0xFF);
}

fn aluSub(val: u8, carry_in: u8, write_back: bool) void {
    const a_i: i32 = reg_a;
    const v_i: i32 = val;
    const c_i: i32 = carry_in;
    const res = a_i - v_i - c_i;
    const h = ((a_i & 0x0F) - (v_i & 0x0F) - c_i) < 0;
    const out: u8 = @truncate(@as(u32, @bitCast(res)));
    if (write_back) reg_a = out;
    setFlags(out == 0, true, h, res < 0);
}

fn execAlu(op: u3, val: u8) void {
    switch (op) {
        0 => aluAdd(val, 0),
        1 => aluAdd(val, if (getC()) 1 else 0),
        2 => aluSub(val, 0, true),
        3 => aluSub(val, if (getC()) 1 else 0, true),
        4 => {
            reg_a &= val;
            setFlags(reg_a == 0, false, true, false);
        },
        5 => {
            reg_a ^= val;
            setFlags(reg_a == 0, false, false, false);
        },
        6 => {
            reg_a |= val;
            setFlags(reg_a == 0, false, false, false);
        },
        7 => aluSub(val, 0, false),
    }
}

fn addHl(val: u16) void {
    const hl: u32 = getHL();
    const v: u32 = val;
    const res = hl + v;
    const h = ((hl & 0x0FFF) + (v & 0x0FFF)) > 0x0FFF;
    setHL(@truncate(res));
    setFlags(getZ(), false, h, res > 0xFFFF);
}

fn addSpSigned(e_u8: u8) u16 {
    const e_i8: i8 = @bitCast(e_u8);
    const h = ((reg_sp & 0x0F) + (@as(u16, e_u8) & 0x0F)) > 0x0F;
    const c = ((reg_sp & 0xFF) + @as(u16, e_u8)) > 0xFF;
    setFlags(false, false, h, c);
    return reg_sp +% @as(u16, @bitCast(@as(i16, e_i8)));
}

fn execCb() u32 {
    const op = fetch8();
    const reg_idx: u3 = @truncate(op & 0x07);
    const is_hl = reg_idx == 6;
    const sub: u3 = @truncate((op >> 3) & 0x07);
    const group: u2 = @truncate(op >> 6);
    var v = readReg8(reg_idx);

    switch (group) {
        0 => {
            const out: u8 = switch (sub) {
                0 => blk: { // RLC
                    const c = (v & 0x80) != 0;
                    const r = (v << 1) | @as(u8, if (c) 1 else 0);
                    setFlags(r == 0, false, false, c);
                    break :blk r;
                },
                1 => blk: { // RRC
                    const c = (v & 0x01) != 0;
                    const r = (v >> 1) | @as(u8, if (c) 0x80 else 0);
                    setFlags(r == 0, false, false, c);
                    break :blk r;
                },
                2 => blk: { // RL
                    const c = (v & 0x80) != 0;
                    const r = (v << 1) | @as(u8, if (getC()) 1 else 0);
                    setFlags(r == 0, false, false, c);
                    break :blk r;
                },
                3 => blk: { // RR
                    const c = (v & 0x01) != 0;
                    const r = (v >> 1) | @as(u8, if (getC()) 0x80 else 0);
                    setFlags(r == 0, false, false, c);
                    break :blk r;
                },
                4 => blk: { // SLA
                    const c = (v & 0x80) != 0;
                    const r = v << 1;
                    setFlags(r == 0, false, false, c);
                    break :blk r;
                },
                5 => blk: { // SRA
                    const c = (v & 0x01) != 0;
                    const r = (v >> 1) | (v & 0x80);
                    setFlags(r == 0, false, false, c);
                    break :blk r;
                },
                6 => blk: { // SWAP
                    const r = (v << 4) | (v >> 4);
                    setFlags(r == 0, false, false, false);
                    break :blk r;
                },
                7 => blk: { // SRL
                    const c = (v & 0x01) != 0;
                    const r = v >> 1;
                    setFlags(r == 0, false, false, c);
                    break :blk r;
                },
            };
            writeReg8(reg_idx, out);
            return if (is_hl) 16 else 8;
        },
        1 => { // BIT
            const z = ((v >> sub) & 1) == 0;
            setFlags(z, false, true, getC());
            return if (is_hl) 12 else 8;
        },
        2 => { // RES
            v &= ~(@as(u8, 1) << sub);
            writeReg8(reg_idx, v);
            return if (is_hl) 16 else 8;
        },
        3 => { // SET
            v |= (@as(u8, 1) << sub);
            writeReg8(reg_idx, v);
            return if (is_hl) 16 else 8;
        },
    }
}

fn checkInterrupts() u32 {
    const pending = ie_reg & if_reg & 0x1F;
    if (pending == 0) return 0;
    halted = false;
    if (!ime) return 0;

    ime = false;
    ime_pending = false;
    halt_bug = false;
    var bit: u3 = 0;
    while (bit < 5) : (bit += 1) {
        const mask: u8 = @as(u8, 1) << bit;
        if ((pending & mask) != 0) {
            if_reg &= ~mask;
            push16(reg_pc);
            reg_pc = 0x0040 + @as(u16, bit) * 8;
            return 20;
        }
    }
    return 0;
}

fn execInstruction() u32 {
    if (cpu_locked) return 4;
    if (stopped) return 4;
    const irq_cycles = checkInterrupts();
    if (irq_cycles > 0) return irq_cycles;
    if (halted) return 4;

    const enable_ime_after = ime_pending;
    ime_pending = false;

    const op = fetch8();
    const cycles: u32 = switch (op) {
        0x00 => 4, // NOP
        0x01 => blk: {
            setBC(fetch16());
            break :blk 12;
        },
        0x02 => blk: {
            writeMem(getBC(), reg_a);
            break :blk 8;
        },
        0x03 => blk: {
            setBC(getBC() +% 1);
            break :blk 8;
        },
        0x04, 0x0C, 0x14, 0x1C, 0x24, 0x2C, 0x34, 0x3C => blk: {
            const idx: u3 = @truncate(op >> 3);
            const v = readReg8(idx);
            const r = v +% 1;
            writeReg8(idx, r);
            setFlags(r == 0, false, (v & 0x0F) == 0x0F, getC());
            break :blk if (idx == 6) 12 else 4;
        },
        0x05, 0x0D, 0x15, 0x1D, 0x25, 0x2D, 0x35, 0x3D => blk: {
            const idx: u3 = @truncate(op >> 3);
            const v = readReg8(idx);
            const r = v -% 1;
            writeReg8(idx, r);
            setFlags(r == 0, true, (v & 0x0F) == 0x00, getC());
            break :blk if (idx == 6) 12 else 4;
        },
        0x06, 0x0E, 0x16, 0x1E, 0x26, 0x2E, 0x36, 0x3E => blk: {
            const idx: u3 = @truncate(op >> 3);
            writeReg8(idx, fetch8());
            break :blk if (idx == 6) 12 else 8;
        },
        0x07 => blk: { // RLCA
            const c = (reg_a & 0x80) != 0;
            reg_a = (reg_a << 1) | @as(u8, if (c) 1 else 0);
            setFlags(false, false, false, c);
            break :blk 4;
        },
        0x08 => blk: { // LD (u16), SP
            const a = fetch16();
            writeMem(a, @truncate(reg_sp));
            writeMem(a +% 1, @truncate(reg_sp >> 8));
            break :blk 20;
        },
        0x09 => blk: {
            addHl(getBC());
            break :blk 8;
        },
        0x0A => blk: {
            reg_a = readMem(getBC());
            break :blk 8;
        },
        0x0B => blk: {
            setBC(getBC() -% 1);
            break :blk 8;
        },
        0x0F => blk: { // RRCA
            const c = (reg_a & 0x01) != 0;
            reg_a = (reg_a >> 1) | @as(u8, if (c) 0x80 else 0);
            setFlags(false, false, false, c);
            break :blk 4;
        },
        0x10 => blk: { // STOP
            _ = fetch8();
            if (cgb_mode_active and key1_prep) {
                double_speed = !double_speed;
                key1_prep = false;
            } else {
                stopped = true;
            }
            break :blk 4;
        },
        0x11 => blk: {
            setDE(fetch16());
            break :blk 12;
        },
        0x12 => blk: {
            writeMem(getDE(), reg_a);
            break :blk 8;
        },
        0x13 => blk: {
            setDE(getDE() +% 1);
            break :blk 8;
        },
        0x17 => blk: { // RLA
            const c = (reg_a & 0x80) != 0;
            reg_a = (reg_a << 1) | @as(u8, if (getC()) 1 else 0);
            setFlags(false, false, false, c);
            break :blk 4;
        },
        0x18 => blk: { // JR e8
            const e: i8 = @bitCast(fetch8());
            reg_pc = reg_pc +% @as(u16, @bitCast(@as(i16, e)));
            break :blk 12;
        },
        0x19 => blk: {
            addHl(getDE());
            break :blk 8;
        },
        0x1A => blk: {
            reg_a = readMem(getDE());
            break :blk 8;
        },
        0x1B => blk: {
            setDE(getDE() -% 1);
            break :blk 8;
        },
        0x1F => blk: { // RRA
            const c = (reg_a & 0x01) != 0;
            reg_a = (reg_a >> 1) | @as(u8, if (getC()) 0x80 else 0);
            setFlags(false, false, false, c);
            break :blk 4;
        },
        0x20, 0x28, 0x30, 0x38 => blk: { // JR cc, e8
            const e: i8 = @bitCast(fetch8());
            const cc: u2 = @truncate((op >> 3) & 0x03);
            if (checkCond(cc)) {
                reg_pc = reg_pc +% @as(u16, @bitCast(@as(i16, e)));
                break :blk 12;
            }
            break :blk 8;
        },
        0x21 => blk: {
            setHL(fetch16());
            break :blk 12;
        },
        0x22 => blk: { // LD (HL+), A
            const hl = getHL();
            writeMem(hl, reg_a);
            setHL(hl +% 1);
            break :blk 8;
        },
        0x23 => blk: {
            setHL(getHL() +% 1);
            break :blk 8;
        },
        0x27 => blk: { // DAA
            var adjust: u8 = 0;
            var carry = getC();
            if (!getN()) {
                if (getH() or (reg_a & 0x0F) > 9) adjust |= 0x06;
                if (carry or reg_a > 0x99) {
                    adjust |= 0x60;
                    carry = true;
                }
                reg_a +%= adjust;
            } else {
                if (getH()) adjust |= 0x06;
                if (carry) adjust |= 0x60;
                reg_a -%= adjust;
            }
            setFlags(reg_a == 0, getN(), false, carry);
            break :blk 4;
        },
        0x29 => blk: {
            addHl(getHL());
            break :blk 8;
        },
        0x2A => blk: { // LD A, (HL+)
            const hl = getHL();
            reg_a = readMem(hl);
            setHL(hl +% 1);
            break :blk 8;
        },
        0x2B => blk: {
            setHL(getHL() -% 1);
            break :blk 8;
        },
        0x2F => blk: { // CPL
            reg_a = ~reg_a;
            setFlags(getZ(), true, true, getC());
            break :blk 4;
        },
        0x31 => blk: {
            reg_sp = fetch16();
            break :blk 12;
        },
        0x32 => blk: { // LD (HL-), A
            const hl = getHL();
            writeMem(hl, reg_a);
            setHL(hl -% 1);
            break :blk 8;
        },
        0x33 => blk: {
            reg_sp +%= 1;
            break :blk 8;
        },
        0x37 => blk: { // SCF
            setFlags(getZ(), false, false, true);
            break :blk 4;
        },
        0x39 => blk: {
            addHl(reg_sp);
            break :blk 8;
        },
        0x3A => blk: { // LD A, (HL-)
            const hl = getHL();
            reg_a = readMem(hl);
            setHL(hl -% 1);
            break :blk 8;
        },
        0x3B => blk: {
            reg_sp -%= 1;
            break :blk 8;
        },
        0x3F => blk: { // CCF
            setFlags(getZ(), false, false, !getC());
            break :blk 4;
        },
        0x76 => blk: { // HALT
            if (!ime and !enable_ime_after and (ie_reg & if_reg & 0x1F) != 0) {
                halt_bug = true;
            } else {
                halted = true;
            }
            break :blk 4;
        },
        0x40...0x75, 0x77...0x7F => blk: { // LD r, r
            const dst: u3 = @truncate((op >> 3) & 0x07);
            const src: u3 = @truncate(op & 0x07);
            writeReg8(dst, readReg8(src));
            break :blk if (dst == 6 or src == 6) 8 else 4;
        },
        0x80...0xBF => blk: { // ALU A, r
            const alu_op: u3 = @truncate((op >> 3) & 0x07);
            const src: u3 = @truncate(op & 0x07);
            execAlu(alu_op, readReg8(src));
            break :blk if (src == 6) 8 else 4;
        },
        0xC0, 0xC8, 0xD0, 0xD8 => blk: { // RET cc
            const cc: u2 = @truncate((op >> 3) & 0x03);
            if (checkCond(cc)) {
                reg_pc = pop16();
                break :blk 20;
            }
            break :blk 8;
        },
        0xC1 => blk: {
            setBC(pop16());
            break :blk 12;
        },
        0xC2, 0xCA, 0xD2, 0xDA => blk: { // JP cc, u16
            const a = fetch16();
            const cc: u2 = @truncate((op >> 3) & 0x03);
            if (checkCond(cc)) {
                reg_pc = a;
                break :blk 16;
            }
            break :blk 12;
        },
        0xC3 => blk: {
            reg_pc = fetch16();
            break :blk 16;
        },
        0xC4, 0xCC, 0xD4, 0xDC => blk: { // CALL cc, u16
            const a = fetch16();
            const cc: u2 = @truncate((op >> 3) & 0x03);
            if (checkCond(cc)) {
                push16(reg_pc);
                reg_pc = a;
                break :blk 24;
            }
            break :blk 12;
        },
        0xC5 => blk: {
            push16(getBC());
            break :blk 16;
        },
        0xC6, 0xCE, 0xD6, 0xDE, 0xE6, 0xEE, 0xF6, 0xFE => blk: { // ALU A, u8
            const alu_op: u3 = @truncate((op >> 3) & 0x07);
            execAlu(alu_op, fetch8());
            break :blk 8;
        },
        0xC7, 0xCF, 0xD7, 0xDF, 0xE7, 0xEF, 0xF7, 0xFF => blk: { // RST
            push16(reg_pc);
            reg_pc = op & 0x38;
            break :blk 16;
        },
        0xC9 => blk: {
            reg_pc = pop16();
            break :blk 16;
        },
        0xCB => execCb(),
        0xCD => blk: {
            const a = fetch16();
            push16(reg_pc);
            reg_pc = a;
            break :blk 24;
        },
        0xD1 => blk: {
            setDE(pop16());
            break :blk 12;
        },
        0xD5 => blk: {
            push16(getDE());
            break :blk 16;
        },
        0xD9 => blk: { // RETI
            reg_pc = pop16();
            ime = true;
            ime_pending = false;
            break :blk 16;
        },
        0xE0 => blk: { // LDH (u8), A
            writeMem(0xFF00 | @as(u16, fetch8()), reg_a);
            break :blk 12;
        },
        0xE1 => blk: {
            setHL(pop16());
            break :blk 12;
        },
        0xE2 => blk: { // LDH (C), A
            writeMem(0xFF00 | @as(u16, reg_c), reg_a);
            break :blk 8;
        },
        0xE5 => blk: {
            push16(getHL());
            break :blk 16;
        },
        0xE8 => blk: { // ADD SP, e8
            reg_sp = addSpSigned(fetch8());
            break :blk 16;
        },
        0xE9 => blk: { // JP HL
            reg_pc = getHL();
            break :blk 4;
        },
        0xEA => blk: { // LD (u16), A
            writeMem(fetch16(), reg_a);
            break :blk 16;
        },
        0xF0 => blk: { // LDH A, (u8)
            reg_a = readMem(0xFF00 | @as(u16, fetch8()));
            break :blk 12;
        },
        0xF1 => blk: {
            setAF(pop16());
            break :blk 12;
        },
        0xF2 => blk: { // LDH A, (C)
            reg_a = readMem(0xFF00 | @as(u16, reg_c));
            break :blk 8;
        },
        0xF3 => blk: { // DI
            ime = false;
            ime_pending = false;
            break :blk 4;
        },
        0xF5 => blk: {
            push16(getAF());
            break :blk 16;
        },
        0xF8 => blk: { // LD HL, SP+e8
            setHL(addSpSigned(fetch8()));
            break :blk 12;
        },
        0xF9 => blk: { // LD SP, HL
            reg_sp = getHL();
            break :blk 8;
        },
        0xFA => blk: { // LD A, (u16)
            reg_a = readMem(fetch16());
            break :blk 16;
        },
        0xFB => blk: { // EI (1-instruction delay)
            ime_pending = true;
            break :blk 4;
        },
        else => blk: { // Illegal SM83 opcode -> permanent CPU lock until hardware reset
            cpu_locked = true;
            break :blk 4;
        },
    };

    if (enable_ime_after and op != 0xF3 and !cpu_locked) {
        ime = true;
    }
    return cycles;
}

fn stepInternal() u32 {
    const cpu_t = execInstruction();
    tickTimers(cpu_t);
    const ppu_t: u32 = if (cgb_mode_active and double_speed) cpu_t / 2 else cpu_t;
    const base_t: u32 = if (ppu_t == 0) 1 else ppu_t;
    tickApu(base_t);
    tickPpu(base_t);
    total_cycles +%= cpu_t;
    return cpu_t;
}

// --- Save state serialization helpers ---
fn writeU16LE(buf: []u8, off: usize, v: u16) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
}
fn readU16LE(buf: []const u8, off: usize) u16 {
    return @as(u16, buf[off]) | (@as(u16, buf[off + 1]) << 8);
}
fn writeU32LE(buf: []u8, off: usize, v: u32) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
    buf[off + 2] = @truncate(v >> 16);
    buf[off + 3] = @truncate(v >> 24);
}
fn readU32LE(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

fn fnv1a(data: []const u8) u32 {
    var h: u32 = 2166136261;
    for (data) |b| {
        h = (h ^ b) *% 16777619;
    }
    return h;
}

// --- Exported WASM API (Plaza ABI v1 metadata + GB core exports) ---
export fn plaza_abi_version() u32 {
    return 1;
}

export fn gb_get_fb_ptr() [*]const u8 {
    return &fb;
}

export fn gb_get_fb_len() u32 {
    return FB_LEN;
}

export fn gb_get_sram_ptr() [*]u8 {
    return &sram;
}

export fn gb_get_sram_len() u32 {
    return sram_len;
}

export fn gb_get_rom_ptr() [*]u8 {
    return &rom;
}

export fn gb_get_rom_cap() u32 {
    return MAX_ROM_BYTES;
}

export fn gb_get_state_ptr() [*]u8 {
    return &state_buf;
}

export fn gb_get_state_len() u32 {
    return STATE_LEN;
}

export fn gb_load_rom(len: u32, mode: u32) u32 {
    const err = validateRomHeader(len, mode);
    if (err != ERR_OK) {
        last_error = err;
        return err;
    }
    rom_len = len;
    rom_banks = len / 0x4000;
    const ram_bytes = ramSizeFromCode(rom[0x0149]);
    mapper_type = @intCast(mapperFromCartType(rom[0x0147]));
    cart_has_ram = cartTypeHasRam(rom[0x0147]);
    cart_has_battery = cartTypeHasBattery(rom[0x0147]);
    sram_len = if (cart_has_ram) @intCast(ram_bytes) else 0;
    ram_banks = sram_len / 0x2000;
    cart_cgb_flag = rom[0x0143];
    profile_mode = @intCast(mode);
    rom_loaded = true;
    initHardwareState(true);
    return ERR_OK;
}

export fn gb_reset(mode: u32) u32 {
    if (!rom_loaded) {
        last_error = ERR_NOT_LOADED;
        return ERR_NOT_LOADED;
    }
    if (mode != MODE_DMG and mode != MODE_CGB) {
        last_error = ERR_INVALID_MODE;
        return ERR_INVALID_MODE;
    }
    if (mode != @as(u32, profile_mode)) {
        last_error = ERR_STATE_MODE_MISMATCH;
        return ERR_STATE_MODE_MISMATCH;
    }
    // Preserve battery-backed SRAM across soft reset; clear volatile non-battery SRAM.
    initHardwareState(!cart_has_battery);
    return ERR_OK;
}

export fn gb_step_instruction() u32 {
    if (!rom_loaded) {
        last_error = ERR_NOT_LOADED;
        return 0;
    }
    const c = stepInternal();
    fuel_used = c;
    return c;
}

const MAX_RUN_FRAME_FUEL: u32 = 2_000_000;

export fn gb_run_frame(fuel_budget: u32) u32 {
    if (!rom_loaded) {
        last_error = ERR_NOT_LOADED;
        return 0;
    }
    if (fuel_budget == 0) {
        fuel_used = 0;
        last_error = ERR_FUEL_EXHAUSTED;
        return 0;
    }
    const budget: u32 = if (fuel_budget > MAX_RUN_FRAME_FUEL) MAX_RUN_FRAME_FUEL else fuel_budget;
    frame_complete = false;
    audio_write_idx = 0;
    var used: u32 = 0;
    while (!frame_complete and used < budget) {
        const c = stepInternal();
        used += c;
    }
    fuel_used = used;
    while (audio_write_idx < AUDIO_FRAMES_PER_FRAME) {
        apuEmitSample();
    }
    audio_len = AUDIO_FRAMES_PER_FRAME;
    if (!frame_complete) {
        last_error = ERR_FUEL_EXHAUSTED;
        return 0;
    }
    last_error = ERR_OK;
    return 1;
}

export fn gb_set_input(buttons: u32) void {
    const next: u8 = @truncate(buttons & 0xFF);
    const newly_pressed = next & ~joypad_state;
    joypad_state = next;
    if (newly_pressed != 0) {
        const sel = io[0x00] & 0x30;
        const dir_irq = ((sel & 0x10) == 0) and ((newly_pressed & 0x0F) != 0);
        const act_irq = ((sel & 0x20) == 0) and ((newly_pressed & 0xF0) != 0);
        if (dir_irq or act_irq) {
            if_reg |= 0x10;
            if (!cpu_locked) {
                stopped = false;
            }
        }
    }
}

export fn gb_save_state() u32 {
    if (!rom_loaded) {
        last_error = ERR_NOT_LOADED;
        return 0;
    }
    @memset(&state_buf, 0);
    // Header (16 bytes)
    state_buf[0] = STATE_MAGIC_0;
    state_buf[1] = STATE_MAGIC_1;
    state_buf[2] = STATE_MAGIC_2;
    state_buf[3] = STATE_MAGIC_3;
    state_buf[4] = STATE_VERSION;
    state_buf[5] = profile_mode;
    state_buf[6] = if (cgb_mode_active) 1 else 0;
    state_buf[7] = mapper_type;
    writeU32LE(&state_buf, 8, rom_len);
    writeU32LE(&state_buf, 12, sram_len);

    // Scalars (64 bytes)
    const s = state_buf[STATE_OFF_SCALARS..];
    s[0] = reg_a;
    s[1] = reg_f;
    s[2] = reg_b;
    s[3] = reg_c;
    s[4] = reg_d;
    s[5] = reg_e;
    s[6] = reg_h;
    s[7] = reg_l;
    writeU16LE(s, 8, reg_sp);
    writeU16LE(s, 10, reg_pc);
    s[12] = (if (ime) @as(u8, 1) else 0) |
        (if (ime_pending) @as(u8, 2) else 0) |
        (if (halted) @as(u8, 4) else 0) |
        (if (stopped) @as(u8, 8) else 0) |
        (if (halt_bug) @as(u8, 16) else 0) |
        (if (ram_enabled) @as(u8, 32) else 0) |
        (if (double_speed) @as(u8, 64) else 0) |
        (if (key1_prep) @as(u8, 128) else 0);
    s[13] = ie_reg;
    s[14] = if_reg;
    s[15] = joypad_state;
    writeU16LE(s, 16, rom_bank_low);
    s[18] = bank_high;
    s[19] = mbc1_mode;
    s[20] = vram_bank;
    s[21] = wram_bank;
    s[22] = bcps_reg;
    s[23] = ocps_reg;
    writeU16LE(s, 24, hdma_src);
    writeU16LE(s, 26, hdma_dst);
    writeU16LE(s, 28, hdma_remaining);
    s[30] = (if (hdma_active) @as(u8, 1) else 0) |
        (if (prev_timer_bit) @as(u8, 2) else 0) |
        (if (stat_irq_line) @as(u8, 4) else 0) |
        (if (window_triggered) @as(u8, 8) else 0) |
        (if (cpu_locked) @as(u8, 16) else 0);
    writeU16LE(s, 32, div_counter);
    s[34] = tima_reg;
    s[35] = tma_reg;
    s[36] = tac_reg;
    s[37] = ppu_ly;
    s[38] = ppu_mode;
    s[39] = window_line;
    writeU32LE(s, 40, ppu_dot);
    writeU32LE(s, 44, total_cycles);
    writeU32LE(s, 48, frame_count);
    writeU32LE(s, 52, prev_fb_hash);
    writeU32LE(s, 56, cur_fb_hash);

    @memcpy(state_buf[STATE_OFF_VRAM .. STATE_OFF_VRAM + VRAM_SIZE], &vram);
    @memcpy(state_buf[STATE_OFF_WRAM .. STATE_OFF_WRAM + WRAM_SIZE], &wram);
    @memcpy(state_buf[STATE_OFF_SRAM .. STATE_OFF_SRAM + SRAM_SIZE], &sram);
    @memcpy(state_buf[STATE_OFF_OAM .. STATE_OFF_OAM + OAM_SIZE], &oam);
    @memcpy(state_buf[STATE_OFF_IO .. STATE_OFF_IO + IO_SIZE], &io);
    apuPackIntoStateIo(state_buf[STATE_OFF_IO .. STATE_OFF_IO + IO_SIZE]);
    @memcpy(state_buf[STATE_OFF_HRAM .. STATE_OFF_HRAM + HRAM_SIZE], &hram);
    @memcpy(state_buf[STATE_OFF_BG_CRAM .. STATE_OFF_BG_CRAM + CRAM_SIZE], &bg_cram);
    @memcpy(state_buf[STATE_OFF_OBJ_CRAM .. STATE_OFF_OBJ_CRAM + CRAM_SIZE], &obj_cram);
    @memcpy(state_buf[STATE_OFF_FB .. STATE_OFF_FB + FB_LEN], &fb);

    const crc = fnv1a(state_buf[0..STATE_OFF_CRC]);
    writeU32LE(&state_buf, STATE_OFF_CRC, crc);
    return STATE_LEN;
}

export fn gb_load_state(len: u32, expected_mode: u32) u32 {
    if (!rom_loaded) {
        last_error = ERR_NOT_LOADED;
        return ERR_NOT_LOADED;
    }
    if (len != STATE_LEN) {
        last_error = ERR_BAD_STATE;
        return ERR_BAD_STATE;
    }
    if (state_buf[0] != STATE_MAGIC_0 or state_buf[1] != STATE_MAGIC_1 or
        state_buf[2] != STATE_MAGIC_2 or state_buf[3] != STATE_MAGIC_3)
    {
        last_error = ERR_BAD_STATE;
        return ERR_BAD_STATE;
    }
    if (state_buf[4] != STATE_VERSION) {
        last_error = ERR_STATE_VERSION_MISMATCH;
        return ERR_STATE_VERSION_MISMATCH;
    }
    if (expected_mode != MODE_DMG and expected_mode != MODE_CGB) {
        last_error = ERR_INVALID_MODE;
        return ERR_INVALID_MODE;
    }
    if (@as(u32, state_buf[5]) != expected_mode or state_buf[5] != profile_mode) {
        last_error = ERR_STATE_MODE_MISMATCH;
        return ERR_STATE_MODE_MISMATCH;
    }
    const stored_crc = readU32LE(&state_buf, STATE_OFF_CRC);
    const actual_crc = fnv1a(state_buf[0..STATE_OFF_CRC]);
    if (stored_crc != actual_crc) {
        last_error = ERR_BAD_STATE;
        return ERR_BAD_STATE;
    }
    if (state_buf[6] > 1) {
        last_error = ERR_BAD_STATE;
        return ERR_BAD_STATE;
    }
    const expected_cgb_active: u8 = if (profile_mode == MODE_CGB and (cart_cgb_flag == 0x80 or cart_cgb_flag == 0xC0)) 1 else 0;
    if ((profile_mode == MODE_DMG and state_buf[6] != 0) or state_buf[6] != expected_cgb_active) {
        last_error = ERR_STATE_MODE_MISMATCH;
        return ERR_STATE_MODE_MISMATCH;
    }
    if (state_buf[7] != mapper_type) {
        last_error = ERR_BAD_STATE;
        return ERR_BAD_STATE;
    }
    if (readU32LE(&state_buf, 8) != rom_len or readU32LE(&state_buf, 12) != sram_len) {
        last_error = ERR_BAD_STATE;
        return ERR_BAD_STATE;
    }

    const s = state_buf[STATE_OFF_SCALARS..];
    const flags = s[12];
    const flags2 = s[30];
    const next_hdma_remaining = readU16LE(s, 28);
    // Strict scalar range & reserved-bit validation before committing any state
    if ((flags2 & 0xE0) != 0 or
        s[19] > 1 or
        s[20] > 1 or
        s[21] == 0 or s[21] > 7 or
        next_hdma_remaining > 2048 or
        (next_hdma_remaining & 0x0F) != 0 or
        s[37] >= 154 or
        s[38] > 3 or
        readU32LE(s, 40) >= T_CYCLES_PER_LINE)
    {
        last_error = ERR_BAD_STATE;
        return ERR_BAD_STATE;
    }
    // Reject CGB-only flags and bank registers in DMG or DMG-compat mode
    if (expected_cgb_active == 0 and
        ((flags & 0xC0) != 0 or (flags2 & 0x01) != 0 or s[20] != 0 or s[21] != 1))
    {
        last_error = ERR_STATE_MODE_MISMATCH;
        return ERR_STATE_MODE_MISMATCH;
    }
    if ((flags2 & 0x01) != 0 and next_hdma_remaining == 0) {
        last_error = ERR_BAD_STATE;
        return ERR_BAD_STATE;
    }

    // All checks passed — now commit state
    cgb_mode_active = expected_cgb_active != 0;
    reg_a = s[0];
    reg_f = s[1] & 0xF0;
    reg_b = s[2];
    reg_c = s[3];
    reg_d = s[4];
    reg_e = s[5];
    reg_h = s[6];
    reg_l = s[7];
    reg_sp = readU16LE(s, 8);
    reg_pc = readU16LE(s, 10);
    ime = (flags & 1) != 0;
    ime_pending = (flags & 2) != 0;
    halted = (flags & 4) != 0;
    stopped = (flags & 8) != 0;
    halt_bug = (flags & 16) != 0;
    ram_enabled = (flags & 32) != 0;
    double_speed = (flags & 64) != 0;
    key1_prep = (flags & 128) != 0;
    ie_reg = s[13];
    if_reg = s[14];
    joypad_state = s[15];
    rom_bank_low = readU16LE(s, 16);
    bank_high = s[18];
    mbc1_mode = s[19];
    vram_bank = s[20];
    wram_bank = s[21];
    bcps_reg = s[22] & 0xBF;
    ocps_reg = s[23] & 0xBF;
    hdma_src = readU16LE(s, 24);
    hdma_dst = readU16LE(s, 26);
    hdma_remaining = next_hdma_remaining;
    hdma_active = (flags2 & 1) != 0;
    prev_timer_bit = (flags2 & 2) != 0;
    stat_irq_line = (flags2 & 4) != 0;
    window_triggered = (flags2 & 8) != 0;
    cpu_locked = (flags2 & 16) != 0;
    div_counter = readU16LE(s, 32);
    tima_reg = s[34];
    tma_reg = s[35];
    tac_reg = s[36];
    ppu_ly = s[37];
    ppu_mode = s[38];
    window_line = s[39];
    ppu_dot = readU32LE(s, 40);
    total_cycles = readU32LE(s, 44);
    frame_count = readU32LE(s, 48);
    prev_fb_hash = readU32LE(s, 52);
    cur_fb_hash = readU32LE(s, 56);

    @memcpy(&vram, state_buf[STATE_OFF_VRAM .. STATE_OFF_VRAM + VRAM_SIZE]);
    @memcpy(&wram, state_buf[STATE_OFF_WRAM .. STATE_OFF_WRAM + WRAM_SIZE]);
    @memcpy(&sram, state_buf[STATE_OFF_SRAM .. STATE_OFF_SRAM + SRAM_SIZE]);
    @memcpy(&oam, state_buf[STATE_OFF_OAM .. STATE_OFF_OAM + OAM_SIZE]);
    @memcpy(&io, state_buf[STATE_OFF_IO .. STATE_OFF_IO + IO_SIZE]);
    apuUnpackFromStateIo(state_buf[STATE_OFF_IO .. STATE_OFF_IO + IO_SIZE]);
    audio_len = 0;
    audio_write_idx = 0;
    @memcpy(&hram, state_buf[STATE_OFF_HRAM .. STATE_OFF_HRAM + HRAM_SIZE]);
    @memcpy(&bg_cram, state_buf[STATE_OFF_BG_CRAM .. STATE_OFF_BG_CRAM + CRAM_SIZE]);
    @memcpy(&obj_cram, state_buf[STATE_OFF_OBJ_CRAM .. STATE_OFF_OBJ_CRAM + CRAM_SIZE]);
    @memcpy(&fb, state_buf[STATE_OFF_FB .. STATE_OFF_FB + FB_LEN]);

    frame_dirty = true;
    last_error = ERR_OK;
    return ERR_OK;
}

export fn gb_get_pc() u32 {
    return reg_pc;
}
export fn gb_get_sp() u32 {
    return reg_sp;
}
export fn gb_get_af() u32 {
    return getAF();
}
export fn gb_get_bc() u32 {
    return getBC();
}
export fn gb_get_de() u32 {
    return getDE();
}
export fn gb_get_hl() u32 {
    return getHL();
}
export fn gb_get_cycles() u32 {
    return total_cycles;
}
export fn gb_get_frame_count() u32 {
    return frame_count;
}
export fn gb_get_halted() u32 {
    return if (halted or stopped or cpu_locked) 1 else 0;
}
export fn gb_get_last_error() u32 {
    return last_error;
}
export fn gb_get_fuel_used() u32 {
    return fuel_used;
}
export fn gb_get_mode() u32 {
    return profile_mode;
}
export fn gb_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}
export fn gb_get_ly() u32 {
    return ppu_ly;
}
export fn gb_get_mapper() u32 {
    return mapper_type;
}
export fn gb_read_byte(addr: u32) u32 {
    return readMem(@truncate(addr & 0xFFFF));
}
export fn gb_get_audio_ptr() u32 {
    return @intCast(@intFromPtr(&audio_pcm[0]));
}
export fn gb_get_audio_len() u32 {
    return audio_len;
}
export fn gb_get_audio_sample_rate() u32 {
    return AUDIO_SAMPLE_RATE;
}
