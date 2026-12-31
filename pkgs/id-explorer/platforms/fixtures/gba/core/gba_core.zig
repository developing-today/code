// Clean-room MIT Game Boy Advance ARM7TDMI + PPU + HLE BIOS core (Epic #31813, #31718).
// Target: Zig 0.16.0 wasm32-freestanding, strictly import-free.
// Zero proprietary Nintendo BIOS bytes; zero vendored third-party code.

const EWRAM_LEN: usize = 256 * 1024;
const IWRAM_LEN: usize = 32 * 1024;
const IO_LEN: usize = 1024;
const PAL_LEN: usize = 1024;
const VRAM_LEN: usize = 96 * 1024;
const OAM_LEN: usize = 1024;
const SRAM_LEN: usize = 64 * 1024;
const ROM_CAP: usize = 1024 * 1024;
const FB_W: usize = 240;
const FB_H: usize = 160;
const FB_LEN: usize = FB_W * FB_H * 4;

const AUDIO_SAMPLE_RATE: u32 = 44100;
const AUDIO_FRAMES_PER_FRAME: usize = 735;
const GBA_CLOCK_HZ: u32 = 16_777_216;

const STATE_HEADER_LEN: usize = 320;
const STATE_MAGIC: u32 = 0x47424131; // "GBA1"
const STATE_VERSION: u32 = 1;
const APU_RAW_LEN: usize = @sizeOf(GbaApuState);
const APU_STATE_LEN: usize = ((APU_RAW_LEN + 2) / 3) * 3;
const STATE_LEN: usize = STATE_HEADER_LEN + EWRAM_LEN + IWRAM_LEN + IO_LEN + PAL_LEN + VRAM_LEN + OAM_LEN + SRAM_LEN + APU_STATE_LEN;

const ROM_BASE: u32 = 0x08000000;
const HLE_IRQ_RETURN_ADDR: u32 = 0x00000138;
const BIOS_INTR_CHECK_ADDR: u32 = 0x03007FF8;
const BIOS_IRQ_HANDLER_ADDR: u32 = 0x03007FFC;

const CYCLES_PER_HBLANK: u32 = 960;
const CYCLES_PER_LINE: u32 = 1232;
const LINES_VISIBLE: u32 = 160;
const LINES_TOTAL: u32 = 228;
const CYCLES_PER_FRAME: u32 = CYCLES_PER_LINE * LINES_TOTAL; // 280,896

// CPSR flags
const FLAG_N: u32 = 1 << 31;
const FLAG_Z: u32 = 1 << 30;
const FLAG_C: u32 = 1 << 29;
const FLAG_V: u32 = 1 << 28;
const FLAG_I: u32 = 1 << 7;
const FLAG_F: u32 = 1 << 6;
const FLAG_T: u32 = 1 << 5;
const MODE_MASK: u32 = 0x1F;
const MODE_USR: u32 = 0x10;
const MODE_FIQ: u32 = 0x11;
const MODE_IRQ: u32 = 0x12;
const MODE_SVC: u32 = 0x13;
const MODE_ABT: u32 = 0x17;
const MODE_UND: u32 = 0x1B;
const MODE_SYS: u32 = 0x1F;

// Error codes (shared with gba.mjs)
const ERR_OK: u32 = 0;
const ERR_TRUNCATED_ROM: u32 = 1;
const ERR_ROM_TOO_LARGE: u32 = 2;
const ERR_BAD_FIXED_BYTE: u32 = 3;
const ERR_BAD_HEADER_CHECKSUM: u32 = 4;
const ERR_INVALID_ENTRY_BRANCH: u32 = 5;
const ERR_ENTRY_OUT_OF_BOUNDS: u32 = 6;
const ERR_UNIMPLEMENTED_SWI: u32 = 7;
const ERR_BAD_STATE_HEADER: u32 = 8;
const ERR_FUEL_EXHAUSTED: u32 = 9;
const ERR_INVALID_INSTRUCTION: u32 = 10;

// IO Register offsets
const IO_DISPCNT: usize = 0x000;
const IO_DISPSTAT: usize = 0x004;
const IO_VCOUNT: usize = 0x006;
const IO_BG0CNT: usize = 0x008;
const IO_BG0HOFS: usize = 0x010;
const IO_BG2PA: usize = 0x020;
const IO_BG2X: usize = 0x028;
const IO_BG2Y: usize = 0x02C;
const IO_BG3PA: usize = 0x030;
const IO_BG3X: usize = 0x038;
const IO_BG3Y: usize = 0x03C;
const IO_KEYINPUT: usize = 0x130;
const IO_IE: usize = 0x200;
const IO_IF: usize = 0x202;
const IO_IME: usize = 0x208;
const IO_DMA0SAD: usize = 0x0B0;

// Static linear memory buffers (no heap allocation, strictly bounded).
var ewram: [EWRAM_LEN]u8 align(4) = [_]u8{0} ** EWRAM_LEN;
var iwram: [IWRAM_LEN]u8 align(4) = [_]u8{0} ** IWRAM_LEN;
var io_regs: [IO_LEN]u8 align(4) = [_]u8{0} ** IO_LEN;
var pal_ram: [PAL_LEN]u8 align(4) = [_]u8{0} ** PAL_LEN;
var vram: [VRAM_LEN]u8 align(4) = [_]u8{0} ** VRAM_LEN;
var oam: [OAM_LEN]u8 align(4) = [_]u8{0} ** OAM_LEN;
var sram: [SRAM_LEN]u8 align(4) = [_]u8{0} ** SRAM_LEN;
var rom_buf: [ROM_CAP]u8 align(4) = [_]u8{0} ** ROM_CAP;
var fb_rgba: [FB_LEN]u8 align(4) = [_]u8{0} ** FB_LEN;
var state_buf: [STATE_LEN]u8 align(4) = [_]u8{0} ** STATE_LEN;
var audio_pcm: [AUDIO_FRAMES_PER_FRAME * 2]i16 align(4) = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
var audio_len: u32 = 0;
var audio_write_idx: usize = 0;

// --- Clean-room GBA Sound (4 PSG + 2 DirectSound FIFOs + Timer 0/1) ---
const GBA_DUTY_TABLE: [4][8]u8 = .{
    .{ 0, 0, 0, 0, 0, 0, 0, 1 },
    .{ 1, 0, 0, 0, 0, 0, 0, 1 },
    .{ 1, 0, 0, 0, 0, 1, 1, 1 },
    .{ 0, 1, 1, 1, 1, 1, 1, 0 },
};
const GBA_NOISE_DIV: [8]u32 = .{ 8, 16, 32, 48, 64, 80, 96, 112 };
const GBA_TMR_PRESCALE: [4]u32 = .{ 1, 64, 256, 1024 };

const GbaApuState = extern struct {
    // CH1
    ch1_active: u8 = 0,
    ch1_duty_pos: u8 = 0,
    ch1_env_vol: u8 = 0,
    ch1_env_timer: u8 = 0,
    ch1_length: u8 = 0,
    ch1_sweep_timer: u8 = 0,
    ch1_sweep_enabled: u8 = 0,
    _p1: u8 = 0,
    ch1_timer: u16 = 0,
    ch1_sweep_shadow: u16 = 0,
    // CH2
    ch2_active: u8 = 0,
    ch2_duty_pos: u8 = 0,
    ch2_env_vol: u8 = 0,
    ch2_env_timer: u8 = 0,
    ch2_length: u8 = 0,
    _p2: u8 = 0,
    ch2_timer: u16 = 0,
    // CH3
    ch3_active: u8 = 0,
    ch3_sample_pos: u8 = 0,
    ch3_length: u16 = 0,
    ch3_timer: u16 = 0,
    // CH4
    ch4_active: u8 = 0,
    ch4_env_vol: u8 = 0,
    ch4_env_timer: u8 = 0,
    ch4_length: u8 = 0,
    ch4_lfsr: u16 = 0x7FFF,
    ch4_timer: u32 = 0,
    // Frame sequencer & clocks
    frame_seq_cycles: u16 = 0,
    frame_seq_step: u8 = 0,
    psg_sub_cyc: u8 = 0,
    sample_acc: u64 = 0,
    // DirectSound FIFO A & B (32-byte ring buffers)
    fifo_a: [32]i8 = [_]i8{0} ** 32,
    fifo_b: [32]i8 = [_]i8{0} ** 32,
    fifo_a_read: u8 = 0,
    fifo_a_write: u8 = 0,
    fifo_a_len: u8 = 0,
    fifo_a_latched: i8 = 0,
    fifo_b_read: u8 = 0,
    fifo_b_write: u8 = 0,
    fifo_b_len: u8 = 0,
    fifo_b_latched: i8 = 0,
    // Timers 0 & 1
    tm_reload: [2]u16 = .{ 0, 0 },
    tm_counter: [2]u16 = .{ 0, 0 },
    tm_ctrl: [2]u16 = .{ 0, 0 },
    tm_sub: [2]u32 = .{ 0, 0 },
};

var apu: GbaApuState = .{};

fn apuReset() void {
    apu = .{};
    audio_pcm = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
    audio_len = 0;
    audio_write_idx = 0;
}

fn apuSyncSoundcntX() void {
    var v: u8 = io_regs[0x084] & 0x80;
    if (apu.ch1_active != 0) v |= 0x01;
    if (apu.ch2_active != 0) v |= 0x02;
    if (apu.ch3_active != 0) v |= 0x04;
    if (apu.ch4_active != 0) v |= 0x08;
    io_regs[0x084] = v;
}

fn apuCh1Freq() u16 {
    return le16(&io_regs, 0x064) & 0x07FF;
}
fn apuCh2Freq() u16 {
    return le16(&io_regs, 0x06C) & 0x07FF;
}
fn apuCh3Freq() u16 {
    return le16(&io_regs, 0x074) & 0x07FF;
}
fn apuCh4Period() u32 {
    const r = io_regs[0x07C] & 0x07;
    const s: u5 = @intCast((io_regs[0x07C] >> 4) & 0x0F);
    return GBA_NOISE_DIV[r] << s;
}
fn apuCalcSweepFreq() u16 {
    const nr10 = io_regs[0x060];
    const shift: u4 = @intCast(nr10 & 0x07);
    const delta = apu.ch1_sweep_shadow >> shift;
    return if ((nr10 & 0x08) != 0) apu.ch1_sweep_shadow -% delta else apu.ch1_sweep_shadow +% delta;
}

fn apuClockLength() void {
    if ((le16(&io_regs, 0x064) & 0x4000) != 0 and apu.ch1_length > 0) {
        apu.ch1_length -= 1;
        if (apu.ch1_length == 0) apu.ch1_active = 0;
    }
    if ((le16(&io_regs, 0x06C) & 0x4000) != 0 and apu.ch2_length > 0) {
        apu.ch2_length -= 1;
        if (apu.ch2_length == 0) apu.ch2_active = 0;
    }
    if ((le16(&io_regs, 0x074) & 0x4000) != 0 and apu.ch3_length > 0) {
        apu.ch3_length -= 1;
        if (apu.ch3_length == 0) apu.ch3_active = 0;
    }
    if ((le16(&io_regs, 0x07C) & 0x4000) != 0 and apu.ch4_length > 0) {
        apu.ch4_length -= 1;
        if (apu.ch4_length == 0) apu.ch4_active = 0;
    }
    apuSyncSoundcntX();
}

fn apuClockSweep() void {
    if (apu.ch1_sweep_timer > 0) apu.ch1_sweep_timer -= 1;
    if (apu.ch1_sweep_timer == 0) {
        const nr10 = io_regs[0x060];
        const period = (nr10 >> 4) & 7;
        apu.ch1_sweep_timer = if (period != 0) period else 8;
        if (apu.ch1_sweep_enabled != 0 and period != 0) {
            const nf = apuCalcSweepFreq();
            if (nf > 2047) {
                apu.ch1_active = 0;
            } else if ((nr10 & 7) != 0) {
                apu.ch1_sweep_shadow = nf;
                const old = le16(&io_regs, 0x064);
                putLe16(&io_regs, 0x064, (old & 0xF800) | (nf & 0x07FF));
                if (apuCalcSweepFreq() > 2047) apu.ch1_active = 0;
            }
        }
    }
}

fn apuClockEnvelope() void {
    const e1 = io_regs[0x063];
    if ((e1 & 7) != 0) {
        if (apu.ch1_env_timer > 0) apu.ch1_env_timer -= 1;
        if (apu.ch1_env_timer == 0) {
            apu.ch1_env_timer = e1 & 7;
            if ((e1 & 8) != 0) {
                if (apu.ch1_env_vol < 15) apu.ch1_env_vol += 1;
            } else if (apu.ch1_env_vol > 0) {
                apu.ch1_env_vol -= 1;
            }
        }
    }
    const e2 = io_regs[0x069];
    if ((e2 & 7) != 0) {
        if (apu.ch2_env_timer > 0) apu.ch2_env_timer -= 1;
        if (apu.ch2_env_timer == 0) {
            apu.ch2_env_timer = e2 & 7;
            if ((e2 & 8) != 0) {
                if (apu.ch2_env_vol < 15) apu.ch2_env_vol += 1;
            } else if (apu.ch2_env_vol > 0) {
                apu.ch2_env_vol -= 1;
            }
        }
    }
    const e4 = io_regs[0x079];
    if ((e4 & 7) != 0) {
        if (apu.ch4_env_timer > 0) apu.ch4_env_timer -= 1;
        if (apu.ch4_env_timer == 0) {
            apu.ch4_env_timer = e4 & 7;
            if ((e4 & 8) != 0) {
                if (apu.ch4_env_vol < 15) apu.ch4_env_vol += 1;
            } else if (apu.ch4_env_vol > 0) {
                apu.ch4_env_vol -= 1;
            }
        }
    }
}

fn fifoPushByte(which: u1, byte: u8) void {
    const s: i8 = @bitCast(byte);
    if (which == 0) {
        if (apu.fifo_a_len < 32) {
            apu.fifo_a[apu.fifo_a_write & 31] = s;
            apu.fifo_a_write = (apu.fifo_a_write + 1) & 31;
            apu.fifo_a_len += 1;
        }
    } else {
        if (apu.fifo_b_len < 32) {
            apu.fifo_b[apu.fifo_b_write & 31] = s;
            apu.fifo_b_write = (apu.fifo_b_write + 1) & 31;
            apu.fifo_b_len += 1;
        }
    }
}

fn triggerSoundDma(fifo_addr: u32, which: u1) void {
    if (dma_in_progress) return;
    var ch: usize = 1;
    while (ch <= 2) : (ch += 1) {
        const ctrl = dma_cnt_h[ch];
        if ((ctrl & 0x8000) == 0) continue;
        const timing = (ctrl >> 12) & 3;
        if (timing != 3) continue;
        if ((dma_dad[ch] & ~@as(u32, 3)) != fifo_addr) continue;

        dma_in_progress = true;
        defer dma_in_progress = false;
        const src_ctl = (ctrl >> 7) & 3;
        var src = dma_sad[ch] & ~@as(u32, 3);
        var w: usize = 0;
        while (w < 4) : (w += 1) {
            const word = read32Raw(src);
            fifoPushByte(which, @truncate(word));
            fifoPushByte(which, @truncate(word >> 8));
            fifoPushByte(which, @truncate(word >> 16));
            fifoPushByte(which, @truncate(word >> 24));
            switch (src_ctl) {
                0 => src +%= 4,
                1 => src -%= 4,
                else => {},
            }
        }
        dma_sad[ch] = src;
        if ((ctrl & 0x4000) != 0) {
            raiseIrq(@as(u16, 1) << @intCast(8 + ch));
        }
    }
}

fn onTimerOverflow(t: usize) void {
    if ((apu.tm_ctrl[t] & 0x0040) != 0) {
        raiseIrq(@as(u16, 1) << @intCast(3 + t));
    }
    if ((io_regs[0x084] & 0x80) == 0) return;
    const scnt_h = le16(&io_regs, 0x082);
    const fifo_a_tmr: usize = @intCast((scnt_h >> 10) & 1);
    const fifo_b_tmr: usize = @intCast((scnt_h >> 14) & 1);
    if (fifo_a_tmr == t) {
        if (apu.fifo_a_len > 0) {
            apu.fifo_a_latched = apu.fifo_a[apu.fifo_a_read & 31];
            apu.fifo_a_read = (apu.fifo_a_read + 1) & 31;
            apu.fifo_a_len -= 1;
        }
        if (apu.fifo_a_len <= 16) {
            triggerSoundDma(0x040000A0, 0);
        }
    }
    if (fifo_b_tmr == t) {
        if (apu.fifo_b_len > 0) {
            apu.fifo_b_latched = apu.fifo_b[apu.fifo_b_read & 31];
            apu.fifo_b_read = (apu.fifo_b_read + 1) & 31;
            apu.fifo_b_len -= 1;
        }
        if (apu.fifo_b_len <= 16) {
            triggerSoundDma(0x040000A4, 1);
        }
    }
}

fn tickTimersAndApu(cyc: u32) void {
    // Timers 0 and 1
    var t0_overflows: u32 = 0;
    if ((apu.tm_ctrl[0] & 0x0080) != 0) {
        const pre = GBA_TMR_PRESCALE[apu.tm_ctrl[0] & 3];
        apu.tm_sub[0] += cyc;
        const ticks = apu.tm_sub[0] / pre;
        apu.tm_sub[0] %= pre;
        var rem = ticks;
        while (rem > 0) {
            const to_ovf: u32 = 65536 - @as(u32, apu.tm_counter[0]);
            if (rem < to_ovf) {
                apu.tm_counter[0] += @intCast(rem);
                break;
            }
            rem -= to_ovf;
            apu.tm_counter[0] = apu.tm_reload[0];
            t0_overflows += 1;
            onTimerOverflow(0);
        }
    }
    if ((apu.tm_ctrl[1] & 0x0080) != 0) {
        var ticks: u32 = 0;
        if ((apu.tm_ctrl[1] & 0x0004) != 0) {
            ticks = t0_overflows;
        } else {
            const pre = GBA_TMR_PRESCALE[apu.tm_ctrl[1] & 3];
            apu.tm_sub[1] += cyc;
            ticks = apu.tm_sub[1] / pre;
            apu.tm_sub[1] %= pre;
        }
        var rem = ticks;
        while (rem > 0) {
            const to_ovf: u32 = 65536 - @as(u32, apu.tm_counter[1]);
            if (rem < to_ovf) {
                apu.tm_counter[1] += @intCast(rem);
                break;
            }
            rem -= to_ovf;
            apu.tm_counter[1] = apu.tm_reload[1];
            onTimerOverflow(1);
        }
    }

    // PSG at 4,194,304 Hz (cpu_cyc / 4)
    const total_sub: u32 = @as(u32, apu.psg_sub_cyc) + cyc;
    const psg_t: u32 = total_sub >> 2;
    apu.psg_sub_cyc = @truncate(total_sub & 3);

    if (psg_t > 0 and (io_regs[0x084] & 0x80) != 0) {
        apu.frame_seq_cycles +%= @truncate(psg_t);
        if (apu.frame_seq_cycles >= 8192) {
            apu.frame_seq_cycles -= 8192;
            if ((apu.frame_seq_step & 1) == 0) apuClockLength();
            if (apu.frame_seq_step == 2 or apu.frame_seq_step == 6) apuClockSweep();
            if (apu.frame_seq_step == 7) apuClockEnvelope();
            apu.frame_seq_step = (apu.frame_seq_step + 1) & 7;
        }
        if (apu.ch1_active != 0) {
            var rem = psg_t;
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
        if (apu.ch2_active != 0) {
            var rem = psg_t;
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
        if (apu.ch3_active != 0) {
            var rem = psg_t;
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
        if (apu.ch4_active != 0) {
            var rem = psg_t;
            while (rem > 0) {
                if (apu.ch4_timer > rem) {
                    apu.ch4_timer -= rem;
                    break;
                }
                rem -= apu.ch4_timer;
                const p = apuCh4Period();
                apu.ch4_timer = if (p > 0) p else 8;
                const xb: u16 = (apu.ch4_lfsr & 1) ^ ((apu.ch4_lfsr >> 1) & 1);
                apu.ch4_lfsr = (apu.ch4_lfsr >> 1) | (xb << 14);
                if ((io_regs[0x07C] & 0x08) != 0) {
                    apu.ch4_lfsr = (apu.ch4_lfsr & ~@as(u16, 1 << 6)) | (xb << 6);
                }
            }
        }
    }

    // Emit 44.1 kHz samples
    apu.sample_acc += @as(u64, cyc) * @as(u64, AUDIO_SAMPLE_RATE);
    while (apu.sample_acc >= GBA_CLOCK_HZ) {
        apu.sample_acc -= GBA_CLOCK_HZ;
        gbaEmitSample();
    }
}

fn gbaEmitSample() void {
    if (audio_write_idx >= AUDIO_FRAMES_PER_FRAME) return;
    if ((io_regs[0x084] & 0x80) == 0) {
        audio_pcm[audio_write_idx * 2] = 0;
        audio_pcm[audio_write_idx * 2 + 1] = 0;
        audio_write_idx += 1;
        return;
    }

    var c1: i32 = 0;
    if (apu.ch1_active != 0 and (io_regs[0x063] & 0xF8) != 0) {
        const d = (io_regs[0x062] >> 6) & 3;
        const v: i32 = @intCast(apu.ch1_env_vol);
        c1 = if (GBA_DUTY_TABLE[d][apu.ch1_duty_pos & 7] != 0) v else -v;
    }
    var c2: i32 = 0;
    if (apu.ch2_active != 0 and (io_regs[0x069] & 0xF8) != 0) {
        const d = (io_regs[0x068] >> 6) & 3;
        const v: i32 = @intCast(apu.ch2_env_vol);
        c2 = if (GBA_DUTY_TABLE[d][apu.ch2_duty_pos & 7] != 0) v else -v;
    }
    var c3: i32 = 0;
    if (apu.ch3_active != 0 and (io_regs[0x070] & 0x80) != 0) {
        const vol_bits = (io_regs[0x073] >> 5) & 3;
        const force75 = (io_regs[0x073] & 0x80) != 0;
        if (vol_bits != 0 or force75) {
            const byte = io_regs[0x090 + (apu.ch3_sample_pos >> 1)];
            const nib: u8 = if ((apu.ch3_sample_pos & 1) == 0) (byte >> 4) else (byte & 0x0F);
            const centered: i32 = (@as(i32, nib) * 2) - 15;
            if (force75) {
                c3 = @divTrunc(centered * 3, 4);
            } else {
                c3 = switch (vol_bits) {
                    1 => centered,
                    2 => @divTrunc(centered, 2),
                    3 => @divTrunc(centered, 4),
                    else => 0,
                };
            }
        }
    }
    var c4: i32 = 0;
    if (apu.ch4_active != 0 and (io_regs[0x079] & 0xF8) != 0) {
        const v: i32 = @intCast(apu.ch4_env_vol);
        c4 = if ((apu.ch4_lfsr & 1) == 0) v else -v;
    }

    const scnt_l = le16(&io_regs, 0x080);
    const scnt_h = le16(&io_regs, 0x082);
    var psg_l: i32 = 0;
    var psg_r: i32 = 0;
    if ((scnt_l & 0x1000) != 0) psg_l += c1;
    if ((scnt_l & 0x2000) != 0) psg_l += c2;
    if ((scnt_l & 0x4000) != 0) psg_l += c3;
    if ((scnt_l & 0x8000) != 0) psg_l += c4;
    if ((scnt_l & 0x0100) != 0) psg_r += c1;
    if ((scnt_l & 0x0200) != 0) psg_r += c2;
    if ((scnt_l & 0x0400) != 0) psg_r += c3;
    if ((scnt_l & 0x0800) != 0) psg_r += c4;

    const vol_l: i32 = @as(i32, (scnt_l >> 4) & 7) + 1;
    const vol_r: i32 = @as(i32, scnt_l & 7) + 1;
    const psg_mul: i32 = switch (scnt_h & 3) {
        0 => 16, // 25%
        1 => 32, // 50%
        2 => 64, // 100%
        else => 64,
    };

    var out_l: i32 = psg_l * vol_l * psg_mul;
    var out_r: i32 = psg_r * vol_r * psg_mul;

    // DirectSound A & B (8-bit signed PCM)
    const ds_a: i32 = @as(i32, apu.fifo_a_latched) * (if ((scnt_h & 0x0004) != 0) @as(i32, 128) else @as(i32, 64));
    const ds_b: i32 = @as(i32, apu.fifo_b_latched) * (if ((scnt_h & 0x0008) != 0) @as(i32, 128) else @as(i32, 64));
    if ((scnt_h & 0x0200) != 0) out_l += ds_a;
    if ((scnt_h & 0x0100) != 0) out_r += ds_a;
    if ((scnt_h & 0x2000) != 0) out_l += ds_b;
    if ((scnt_h & 0x1000) != 0) out_r += ds_b;

    if (out_l > 32767) out_l = 32767 else if (out_l < -32767) out_l = -32767;
    if (out_r > 32767) out_r = 32767 else if (out_r < -32767) out_r = -32767;

    audio_pcm[audio_write_idx * 2] = @intCast(out_l);
    audio_pcm[audio_write_idx * 2 + 1] = @intCast(out_r);
    audio_write_idx += 1;
}

fn apuWriteIo16(off: usize, val: u16) void {
    switch (off) {
        0x084 => { // SOUNDCNT_X
            const was_on = (io_regs[0x084] & 0x80) != 0;
            const now_on = (val & 0x0080) != 0;
            if (was_on and !now_on) {
                var i: usize = 0x060;
                while (i < 0x082) : (i += 1) io_regs[i] = 0;
                apu.ch1_active = 0;
                apu.ch2_active = 0;
                apu.ch3_active = 0;
                apu.ch4_active = 0;
                apu.fifo_a_latched = 0;
                apu.fifo_b_latched = 0;
            }
            io_regs[0x084] = if (now_on) 0x80 else 0x00;
            io_regs[0x085] = 0;
            apuSyncSoundcntX();
        },
        0x082 => { // SOUNDCNT_H
            putLe16(&io_regs, 0x082, val & ~@as(u16, 0x8800));
            if ((val & 0x0800) != 0) {
                apu.fifo_a_read = 0;
                apu.fifo_a_write = 0;
                apu.fifo_a_len = 0;
                apu.fifo_a_latched = 0;
            }
            if ((val & 0x8000) != 0) {
                apu.fifo_b_read = 0;
                apu.fifo_b_write = 0;
                apu.fifo_b_len = 0;
                apu.fifo_b_latched = 0;
            }
        },
        0x0A0, 0x0A2 => { // FIFO_A
            putLe16(&io_regs, off, val);
            fifoPushByte(0, @truncate(val));
            fifoPushByte(0, @truncate(val >> 8));
        },
        0x0A4, 0x0A6 => { // FIFO_B
            putLe16(&io_regs, off, val);
            fifoPushByte(1, @truncate(val));
            fifoPushByte(1, @truncate(val >> 8));
        },
        0x062 => { // SOUND1CNT_H
            putLe16(&io_regs, off, val);
            apu.ch1_length = 64 - @as(u8, @truncate(val & 0x3F));
            if ((val & 0xF800) == 0) apu.ch1_active = 0;
            apuSyncSoundcntX();
        },
        0x064 => { // SOUND1CNT_X
            putLe16(&io_regs, off, val);
            if ((val & 0x8000) != 0 and (io_regs[0x084] & 0x80) != 0) {
                apu.ch1_active = if ((io_regs[0x063] & 0xF8) != 0) 1 else 0;
                if (apu.ch1_length == 0) apu.ch1_length = 64;
                apu.ch1_timer = (2048 - apuCh1Freq()) * 4;
                apu.ch1_env_vol = (io_regs[0x063] >> 4) & 0x0F;
                const p = io_regs[0x063] & 7;
                apu.ch1_env_timer = if (p != 0) p else 8;
                apu.ch1_sweep_shadow = apuCh1Freq();
                const sp = (io_regs[0x060] >> 4) & 7;
                const ss = io_regs[0x060] & 7;
                apu.ch1_sweep_timer = if (sp != 0) sp else 8;
                apu.ch1_sweep_enabled = if (sp != 0 or ss != 0) 1 else 0;
                if (ss != 0 and apuCalcSweepFreq() > 2047) apu.ch1_active = 0;
                apuSyncSoundcntX();
            }
        },
        0x068 => { // SOUND2CNT_L
            putLe16(&io_regs, off, val);
            apu.ch2_length = 64 - @as(u8, @truncate(val & 0x3F));
            if ((val & 0xF800) == 0) apu.ch2_active = 0;
            apuSyncSoundcntX();
        },
        0x06C => { // SOUND2CNT_H
            putLe16(&io_regs, off, val);
            if ((val & 0x8000) != 0 and (io_regs[0x084] & 0x80) != 0) {
                apu.ch2_active = if ((io_regs[0x069] & 0xF8) != 0) 1 else 0;
                if (apu.ch2_length == 0) apu.ch2_length = 64;
                apu.ch2_timer = (2048 - apuCh2Freq()) * 4;
                apu.ch2_env_vol = (io_regs[0x069] >> 4) & 0x0F;
                const p = io_regs[0x069] & 7;
                apu.ch2_env_timer = if (p != 0) p else 8;
                apuSyncSoundcntX();
            }
        },
        0x070 => { // SOUND3CNT_L
            putLe16(&io_regs, off, val);
            if ((val & 0x0080) == 0) apu.ch3_active = 0;
            apuSyncSoundcntX();
        },
        0x072 => { // SOUND3CNT_H
            putLe16(&io_regs, off, val);
            apu.ch3_length = 256 - @as(u16, @truncate(val & 0xFF));
        },
        0x074 => { // SOUND3CNT_X
            putLe16(&io_regs, off, val);
            if ((val & 0x8000) != 0 and (io_regs[0x084] & 0x80) != 0) {
                apu.ch3_active = if ((io_regs[0x070] & 0x80) != 0) 1 else 0;
                if (apu.ch3_length == 0) apu.ch3_length = 256;
                apu.ch3_timer = (2048 - apuCh3Freq()) * 2;
                apu.ch3_sample_pos = 0;
                apuSyncSoundcntX();
            }
        },
        0x078 => { // SOUND4CNT_L
            putLe16(&io_regs, off, val);
            apu.ch4_length = 64 - @as(u8, @truncate(val & 0x3F));
            if ((val & 0xF800) == 0) apu.ch4_active = 0;
            apuSyncSoundcntX();
        },
        0x07C => { // SOUND4CNT_H
            putLe16(&io_regs, off, val);
            if ((val & 0x8000) != 0 and (io_regs[0x084] & 0x80) != 0) {
                apu.ch4_active = if ((io_regs[0x079] & 0xF8) != 0) 1 else 0;
                if (apu.ch4_length == 0) apu.ch4_length = 64;
                apu.ch4_timer = apuCh4Period();
                apu.ch4_env_vol = (io_regs[0x079] >> 4) & 0x0F;
                const p = io_regs[0x079] & 7;
                apu.ch4_env_timer = if (p != 0) p else 8;
                apu.ch4_lfsr = 0x7FFF;
                apuSyncSoundcntX();
            }
        },
        else => {
            if (off + 1 < IO_LEN) putLe16(&io_regs, off, val);
        },
    }
}

fn timerWriteIo16(off: usize, val: u16) void {
    putLe16(&io_regs, off, val);
    switch (off) {
        0x100 => apu.tm_reload[0] = val,
        0x102 => {
            const was_en = (apu.tm_ctrl[0] & 0x0080) != 0;
            const now_en = (val & 0x0080) != 0;
            apu.tm_ctrl[0] = val;
            if (!was_en and now_en) {
                apu.tm_counter[0] = apu.tm_reload[0];
                apu.tm_sub[0] = 0;
            }
        },
        0x104 => apu.tm_reload[1] = val,
        0x106 => {
            const was_en = (apu.tm_ctrl[1] & 0x0080) != 0;
            const now_en = (val & 0x0080) != 0;
            apu.tm_ctrl[1] = val;
            if (!was_en and now_en) {
                apu.tm_counter[1] = apu.tm_reload[1];
                apu.tm_sub[1] = 0;
            }
        },
        else => {},
    }
}

// CPU state
var regs: [16]u32 = [_]u32{0} ** 16;
var cpsr: u32 = MODE_SYS;

// Banked registers
var sp_usr: u32 = 0x03007F00;
var lr_usr: u32 = 0;
var sp_irq: u32 = 0x03007FA0;
var lr_irq: u32 = 0;
var spsr_irq: u32 = MODE_SYS;
var sp_svc: u32 = 0x03007FE0;
var lr_svc: u32 = 0;
var spsr_svc: u32 = MODE_SYS;
var sp_fiq: u32 = 0x03007F00;
var lr_fiq: u32 = 0;
var spsr_fiq: u32 = MODE_SYS;
var sp_abt: u32 = 0x03007F00;
var lr_abt: u32 = 0;
var spsr_abt: u32 = MODE_SYS;
var sp_und: u32 = 0x03007F00;
var lr_und: u32 = 0;
var spsr_und: u32 = MODE_SYS;
var fiq_r8_12: [5]u32 = [_]u32{0} ** 5;
var usr_r8_12: [5]u32 = [_]u32{0} ** 5;

// Emulation state
var rom_len: u32 = 0;
var rom_loaded: bool = false;
var halted: bool = false;
var waiting_irq: bool = false;
var resume_irq_wait: bool = false;
var irq_wait_halt_only: bool = false;
var irq_wait_mask: u16 = 0;
var irq_hle_depth: u32 = 0;
var hblank_irq_fired: bool = false;
var rendered_this_frame: bool = false;
var vcount: u32 = 0;
var line_cycles: u32 = 0;
var frame_count: u32 = 0;
var total_cycles: u64 = 0;
var fuel_used: u32 = 0;
var budget_misses: u32 = 0;
var frame_dirty: bool = false;
var last_error: u32 = ERR_OK;
var key_state_active_low: u16 = 0x03FF;

// DMA shadow registers (addresses & counts)
var dma_sad: [4]u32 = [_]u32{0} ** 4;
var dma_dad: [4]u32 = [_]u32{0} ** 4;
var dma_cnt_l: [4]u16 = [_]u16{0} ** 4;
var dma_cnt_h: [4]u16 = [_]u16{0} ** 4;
var dma_in_progress: bool = false;

// Mode-0/1/2 line composition helper buffers (static, zero stack bloat)
var bg_prio_buf: [FB_W]u8 = [_]u8{4} ** FB_W;
var obj_line_color: [FB_W]u16 = [_]u16{0} ** FB_W;
var obj_line_prio: [FB_W]u8 = [_]u8{4} ** FB_W;

// Latched 28-bit signed internal reference point registers for affine BG2 & BG3 (19.8 fixed-point)
var bg2x_int: i32 = 0;
var bg2y_int: i32 = 0;
var bg3x_int: i32 = 0;
var bg3y_int: i32 = 0;

// ---------- Helpers ----------

inline fn le16(buf: []const u8, off: usize) u16 {
    return @as(u16, buf[off]) | (@as(u16, buf[off + 1]) << 8);
}

inline fn le32(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

inline fn putLe16(buf: []u8, off: usize, val: u16) void {
    buf[off] = @truncate(val);
    buf[off + 1] = @truncate(val >> 8);
}

inline fn putLe32(buf: []u8, off: usize, val: u32) void {
    buf[off] = @truncate(val);
    buf[off + 1] = @truncate(val >> 8);
    buf[off + 2] = @truncate(val >> 16);
    buf[off + 3] = @truncate(val >> 24);
}

inline fn rotr32(v: u32, n: u5) u32 {
    if (n == 0) return v;
    const inv: u5 = @intCast(32 - @as(u6, n));
    return (v >> n) | (v << inv);
}

inline fn isThumb() bool {
    return (cpsr & FLAG_T) != 0;
}

inline fn currentMode() u32 {
    return cpsr & MODE_MASK;
}

fn saveBank(mode: u32) void {
    switch (mode) {
        MODE_IRQ => {
            sp_irq = regs[13];
            lr_irq = regs[14];
        },
        MODE_SVC => {
            sp_svc = regs[13];
            lr_svc = regs[14];
        },
        MODE_FIQ => {
            var i: usize = 0;
            while (i < 5) : (i += 1) fiq_r8_12[i] = regs[8 + i];
            sp_fiq = regs[13];
            lr_fiq = regs[14];
        },
        MODE_ABT => {
            sp_abt = regs[13];
            lr_abt = regs[14];
        },
        MODE_UND => {
            sp_und = regs[13];
            lr_und = regs[14];
        },
        else => {
            sp_usr = regs[13];
            lr_usr = regs[14];
        },
    }
    if (mode != MODE_FIQ) {
        var i: usize = 0;
        while (i < 5) : (i += 1) usr_r8_12[i] = regs[8 + i];
    }
}

fn loadBank(mode: u32) void {
    if (mode == MODE_FIQ) {
        var i: usize = 0;
        while (i < 5) : (i += 1) regs[8 + i] = fiq_r8_12[i];
    } else {
        var i: usize = 0;
        while (i < 5) : (i += 1) regs[8 + i] = usr_r8_12[i];
    }
    switch (mode) {
        MODE_IRQ => {
            regs[13] = sp_irq;
            regs[14] = lr_irq;
        },
        MODE_SVC => {
            regs[13] = sp_svc;
            regs[14] = lr_svc;
        },
        MODE_FIQ => {
            regs[13] = sp_fiq;
            regs[14] = lr_fiq;
        },
        MODE_ABT => {
            regs[13] = sp_abt;
            regs[14] = lr_abt;
        },
        MODE_UND => {
            regs[13] = sp_und;
            regs[14] = lr_und;
        },
        else => {
            regs[13] = sp_usr;
            regs[14] = lr_usr;
        },
    }
}

fn switchMode(new_mode: u32) void {
    const old_mode = currentMode();
    if (old_mode == new_mode) return;
    saveBank(old_mode);
    cpsr = (cpsr & ~MODE_MASK) | (new_mode & MODE_MASK);
    loadBank(new_mode & MODE_MASK);
}

fn getSpsr() u32 {
    return switch (currentMode()) {
        MODE_IRQ => spsr_irq,
        MODE_SVC => spsr_svc,
        MODE_FIQ => spsr_fiq,
        MODE_ABT => spsr_abt,
        MODE_UND => spsr_und,
        else => cpsr,
    };
}

fn setSpsr(val: u32) void {
    switch (currentMode()) {
        MODE_IRQ => spsr_irq = val,
        MODE_SVC => spsr_svc = val,
        MODE_FIQ => spsr_fiq = val,
        MODE_ABT => spsr_abt = val,
        MODE_UND => spsr_und = val,
        else => {},
    }
}

inline fn isValidArmMode(mode: u32) bool {
    return switch (mode) {
        MODE_USR, MODE_FIQ, MODE_IRQ, MODE_SVC, MODE_ABT, MODE_UND, MODE_SYS => true,
        else => false,
    };
}

inline fn sanitizePsrMode(next_psr: u32, fallback_psr: u32) u32 {
    if (isValidArmMode(next_psr & MODE_MASK)) return next_psr;
    const keep_mode = if (isValidArmMode(fallback_psr & MODE_MASK)) (fallback_psr & MODE_MASK) else MODE_SYS;
    return (next_psr & ~MODE_MASK) | keep_mode;
}

fn restoreCpsrFromSpsr() void {
    const mode = currentMode();
    if (mode == MODE_USR or mode == MODE_SYS) return;
    const saved = sanitizePsrMode(getSpsr(), cpsr);
    switchMode(saved & MODE_MASK);
    cpsr = saved;
}

fn readUserReg(r: u32) u32 {
    const mode = currentMode();
    if (r >= 8 and r <= 12) {
        return if (mode == MODE_FIQ) usr_r8_12[r - 8] else regs[r];
    }
    if (r == 13) {
        return if (mode == MODE_USR or mode == MODE_SYS) regs[13] else sp_usr;
    }
    if (r == 14) {
        return if (mode == MODE_USR or mode == MODE_SYS) regs[14] else lr_usr;
    }
    return regs[r & 15];
}

fn writeUserReg(r: u32, val: u32) void {
    const mode = currentMode();
    if (r >= 8 and r <= 12) {
        if (mode == MODE_FIQ) {
            usr_r8_12[r - 8] = val;
        } else {
            regs[r] = val;
        }
        return;
    }
    if (r == 13) {
        if (mode == MODE_USR or mode == MODE_SYS) {
            regs[13] = val;
        } else {
            sp_usr = val;
        }
        return;
    }
    if (r == 14) {
        if (mode == MODE_USR or mode == MODE_SYS) {
            regs[14] = val;
        } else {
            lr_usr = val;
        }
        return;
    }
    regs[r & 15] = val;
}

fn isValidExecAddr(pc: u32, is_thumb: bool) bool {
    if (is_thumb) {
        if ((pc & 1) != 0) return false;
    } else {
        if ((pc & 3) != 0) return false;
    }
    const instr_size: u32 = if (is_thumb) 2 else 4;
    const region = pc >> 24;
    return switch (region) {
        0x02, 0x03 => true,
        0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D => blk: {
            if (rom_len == 0) break :blk false;
            const rel: u32 = pc & 0x01FFFFFF;
            break :blk rel < rom_len and (rom_len - rel) >= instr_size;
        },
        else => false,
    };
}

fn isValidStatePc(pc: u32, is_thumb: bool, mode: u32, hle_depth: u32) bool {
    if (pc == HLE_IRQ_RETURN_ADDR) {
        return hle_depth > 0 and !is_thumb and mode == MODE_IRQ;
    }
    return isValidExecAddr(pc, is_thumb);
}

inline fn readReg(r: u32) u32 {
    if (r == 15) {
        return if (isThumb()) regs[15] +% 4 else regs[15] +% 8;
    }
    return regs[r & 15];
}

inline fn writePcAligned(val: u32) void {
    if (isThumb()) {
        regs[15] = val & ~@as(u32, 1);
    } else {
        regs[15] = val & ~@as(u32, 3);
    }
}

// ---------- Memory Bus ----------

fn read8(addr: u32) u8 {
    const region = addr >> 24;
    return switch (region) {
        0x02 => ewram[addr & (EWRAM_LEN - 1)],
        0x03 => iwram[addr & (IWRAM_LEN - 1)],
        0x04 => blk: {
            const rel: u32 = addr & 0x00FFFFFF;
            if (rel >= IO_LEN) break :blk 0;
            const off: usize = @intCast(rel);
            if (off == IO_KEYINPUT) break :blk @truncate(key_state_active_low);
            if (off == IO_KEYINPUT + 1) break :blk @truncate(key_state_active_low >> 8);
            if (off == IO_VCOUNT) break :blk @truncate(vcount);
            if (off == IO_VCOUNT + 1) break :blk 0;
            break :blk io_regs[off];
        },
        0x05 => pal_ram[addr & (PAL_LEN - 1)],
        0x06 => blk: {
            var off: usize = @intCast(addr & 0x1FFFF);
            if (off >= VRAM_LEN) off -= 0x8000; // 32 KiB mirror at 0x18000..0x1FFFF
            break :blk vram[off];
        },
        0x07 => oam[addr & (OAM_LEN - 1)],
        0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D => blk: {
            const off: u32 = addr & 0x01FFFFFF;
            if (off < rom_len) break :blk rom_buf[off];
            break :blk @truncate((off >> 1) & 0xFF);
        },
        0x0E, 0x0F => sram[addr & (SRAM_LEN - 1)],
        else => 0,
    };
}

fn read16Raw(addr: u32) u16 {
    const a = addr & ~@as(u32, 1);
    const region = a >> 24;
    return switch (region) {
        0x02 => le16(&ewram, a & (EWRAM_LEN - 1)),
        0x03 => le16(&iwram, a & (IWRAM_LEN - 1)),
        0x04 => blk: {
            const rel: u32 = a & 0x00FFFFFF;
            if (rel >= IO_LEN) break :blk 0;
            const off: usize = @intCast(rel);
            if (off == IO_KEYINPUT) break :blk key_state_active_low;
            if (off == IO_VCOUNT) break :blk @truncate(vcount);
            if (off + 1 < IO_LEN) break :blk le16(&io_regs, off);
            break :blk 0;
        },
        0x05 => le16(&pal_ram, a & (PAL_LEN - 1)),
        0x06 => blk: {
            var off: usize = @intCast(a & 0x1FFFE);
            if (off >= VRAM_LEN) off -= 0x8000;
            break :blk le16(&vram, off);
        },
        0x07 => le16(&oam, a & (OAM_LEN - 1)),
        0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D => blk: {
            const off: u32 = a & 0x01FFFFFF;
            if (off + 1 < rom_len) break :blk le16(&rom_buf, off);
            break :blk @truncate(off >> 1);
        },
        0x0E, 0x0F => blk: {
            const b = sram[a & (SRAM_LEN - 1)];
            break :blk @as(u16, b) | (@as(u16, b) << 8);
        },
        else => 0,
    };
}

fn read32Raw(addr: u32) u32 {
    const a = addr & ~@as(u32, 3);
    const region = a >> 24;
    return switch (region) {
        0x02 => le32(&ewram, a & (EWRAM_LEN - 1)),
        0x03 => le32(&iwram, a & (IWRAM_LEN - 1)),
        0x04 => blk: {
            const rel: u32 = a & 0x00FFFFFF;
            if (rel >= IO_LEN) break :blk 0;
            break :blk @as(u32, read16Raw(a)) | (@as(u32, read16Raw(a +% 2)) << 16);
        },
        0x05 => le32(&pal_ram, a & (PAL_LEN - 1)),
        0x06 => blk: {
            var off: usize = @intCast(a & 0x1FFFC);
            if (off >= VRAM_LEN) off -= 0x8000;
            break :blk le32(&vram, off);
        },
        0x07 => le32(&oam, a & (OAM_LEN - 1)),
        0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D => blk: {
            const off: u32 = a & 0x01FFFFFF;
            if (off + 3 < rom_len) break :blk le32(&rom_buf, off);
            const lo: u32 = @truncate((off >> 1) & 0xFFFF);
            const hi: u32 = @truncate(((off + 2) >> 1) & 0xFFFF);
            break :blk lo | (hi << 16);
        },
        0x0E, 0x0F => blk: {
            const b: u32 = sram[a & (SRAM_LEN - 1)];
            break :blk b * 0x01010101;
        },
        else => 0,
    };
}

// ARMv4T unaligned read rotation semantics
fn read16(addr: u32) u16 {
    return read16Raw(addr);
}

fn read16Rot(addr: u32) u32 {
    const val: u32 = read16Raw(addr);
    return if ((addr & 1) != 0) rotr32(val, 8) else val;
}

fn read32(addr: u32) u32 {
    const raw = read32Raw(addr);
    const mis: u5 = @intCast((addr & 3) * 8);
    return if (mis != 0) rotr32(raw, mis) else raw;
}

fn runDma(ch: usize) void {
    if (dma_in_progress) return;
    const ctrl = dma_cnt_h[ch];
    if ((ctrl & 0x8000) == 0) return;
    const timing = (ctrl >> 12) & 3;
    if (timing != 0) return; // immediate DMA only for now

    dma_in_progress = true;
    defer dma_in_progress = false;

    const word32 = (ctrl & 0x0400) != 0;
    const dst_ctl = (ctrl >> 5) & 3;
    const src_ctl = (ctrl >> 7) & 3;
    const repeat = (ctrl & 0x0200) != 0;
    const count_mask: u32 = if (ch == 3) 0xFFFF else 0x3FFF;
    const max_cnt: u32 = if (ch == 3) 0x10000 else 0x4000;
    const raw_cnt: u32 = @as(u32, dma_cnt_l[ch]) & count_mask;
    const count: u32 = if (raw_cnt == 0) max_cnt else raw_cnt;

    const step: u32 = if (word32) 4 else 2;
    var src = dma_sad[ch] & (if (word32) ~@as(u32, 3) else ~@as(u32, 1));
    var dst = dma_dad[ch] & (if (word32) ~@as(u32, 3) else ~@as(u32, 1));

    var i: u32 = 0;
    while (i < count) : (i += 1) {
        if (word32) {
            write32(dst, read32Raw(src));
        } else {
            write16(dst, read16Raw(src));
        }
        switch (src_ctl) {
            0 => src +%= step,
            1 => src -%= step,
            else => {},
        }
        switch (dst_ctl) {
            0, 3 => dst +%= step,
            1 => dst -%= step,
            else => {},
        }
    }
    dma_sad[ch] = src;
    if (dst_ctl != 3) dma_dad[ch] = dst;
    const dma_cyc: u64 = @as(u64, count) * 2;
    total_cycles +%= dma_cyc;
    const next_lc: u64 = @as(u64, line_cycles) + @min(dma_cyc, @as(u64, CYCLES_PER_FRAME));
    line_cycles = @intCast(@min(next_lc, @as(u64, CYCLES_PER_FRAME) * 2));

    if (!repeat or timing == 0) {
        dma_cnt_h[ch] &= 0x7FFF;
        putLe16(&io_regs, IO_DMA0SAD + ch * 12 + 10, dma_cnt_h[ch]);
    }
    if ((ctrl & 0x4000) != 0) {
        raiseIrq(@as(u16, 1) << @intCast(8 + ch));
    }
}

fn readRefPoint28(off: usize) i32 {
    const raw: u32 = le32(&io_regs, off) & 0x0FFF_FFFF;
    if ((raw & 0x0800_0000) != 0) {
        return @bitCast(raw | 0xF000_0000);
    }
    return @bitCast(raw);
}

fn reloadAffineRefs() void {
    bg2x_int = readRefPoint28(IO_BG2X);
    bg2y_int = readRefPoint28(IO_BG2Y);
    bg3x_int = readRefPoint28(IO_BG3X);
    bg3y_int = readRefPoint28(IO_BG3Y);
}

fn writeIo16(off: usize, val: u16) void {
    switch (off) {
        IO_DISPSTAT => {
            // Bits 0..2 are read-only hardware status flags.
            const cur = le16(&io_regs, IO_DISPSTAT) & 0x0007;
            putLe16(&io_regs, IO_DISPSTAT, cur | (val & 0xFFF8));
        },
        IO_VCOUNT => {}, // read-only
        IO_KEYINPUT => {}, // read-only
        IO_BG2X, IO_BG2X + 2 => {
            putLe16(&io_regs, off, val);
            bg2x_int = readRefPoint28(IO_BG2X);
        },
        IO_BG2Y, IO_BG2Y + 2 => {
            putLe16(&io_regs, off, val);
            bg2y_int = readRefPoint28(IO_BG2Y);
        },
        IO_BG3X, IO_BG3X + 2 => {
            putLe16(&io_regs, off, val);
            bg3x_int = readRefPoint28(IO_BG3X);
        },
        IO_BG3Y, IO_BG3Y + 2 => {
            putLe16(&io_regs, off, val);
            bg3y_int = readRefPoint28(IO_BG3Y);
        },
        IO_IF => {
            // Write-1-to-clear!
            const cur = le16(&io_regs, IO_IF);
            putLe16(&io_regs, IO_IF, cur & ~val);
        },
        IO_DMA0SAD...IO_DMA0SAD + 47 => {
            const rel = off - IO_DMA0SAD;
            const ch = rel / 12;
            const reg = rel % 12;
            putLe16(&io_regs, off, val);
            switch (reg) {
                0 => dma_sad[ch] = (dma_sad[ch] & 0xFFFF0000) | val,
                2 => dma_sad[ch] = (dma_sad[ch] & 0x0000FFFF) | (@as(u32, val) << 16),
                4 => dma_dad[ch] = (dma_dad[ch] & 0xFFFF0000) | val,
                6 => dma_dad[ch] = (dma_dad[ch] & 0x0000FFFF) | (@as(u32, val) << 16),
                8 => dma_cnt_l[ch] = val,
                10 => {
                    dma_cnt_h[ch] = val;
                    runDma(ch);
                },
                else => {},
            }
        },
        0x060...0x0A7 => apuWriteIo16(off, val),
        0x100...0x107 => timerWriteIo16(off, val),
        else => {
            if (off + 1 < IO_LEN) {
                putLe16(&io_regs, off, val);
            }
        },
    }
}

fn write8(addr: u32, val: u8) void {
    const region = addr >> 24;
    switch (region) {
        0x02 => ewram[addr & (EWRAM_LEN - 1)] = val,
        0x03 => iwram[addr & (IWRAM_LEN - 1)] = val,
        0x04 => {
            const rel: u32 = addr & 0x00FFFFFF;
            if (rel >= IO_LEN) return;
            const off: usize = @intCast(rel & ~@as(u32, 1));
            if (off == IO_IF) {
                // Write-1-to-clear ONLY the written byte so the untouched byte is preserved.
                const cur = le16(&io_regs, IO_IF);
                const mask: u16 = if ((addr & 1) == 0) val else @as(u16, val) << 8;
                putLe16(&io_regs, IO_IF, cur & ~mask);
            } else if (off + 1 < IO_LEN) {
                const cur = le16(&io_regs, off);
                const next = if ((addr & 1) == 0) (cur & 0xFF00) | val else (cur & 0x00FF) | (@as(u16, val) << 8);
                writeIo16(off, next);
            }
        },
        0x05 => {
            // Authentic GBA quirk: 8-bit writes duplicate byte across aligned halfword.
            const off: usize = @intCast(addr & (PAL_LEN - 2));
            pal_ram[off] = val;
            pal_ram[off + 1] = val;
        },
        0x06 => {
            var off: usize = @intCast(addr & 0x1FFFE);
            if (off >= VRAM_LEN) off -= 0x8000;
            const mode = le16(&io_regs, IO_DISPCNT) & 7;
            const bg_limit: usize = if (mode >= 3) 0x14000 else 0x10000;
            if (off < bg_limit) {
                vram[off] = val;
                vram[off + 1] = val;
            }
        },
        0x07 => {}, // GBA ignores 8-bit writes to OAM
        0x0E, 0x0F => sram[addr & (SRAM_LEN - 1)] = val,
        else => {},
    }
}

fn write16(addr: u32, val: u16) void {
    const a = addr & ~@as(u32, 1);
    const region = a >> 24;
    switch (region) {
        0x02 => putLe16(&ewram, a & (EWRAM_LEN - 1), val),
        0x03 => putLe16(&iwram, a & (IWRAM_LEN - 1), val),
        0x04 => {
            const rel: u32 = a & 0x00FFFFFF;
            if (rel >= IO_LEN) return;
            writeIo16(@intCast(rel), val);
        },
        0x05 => putLe16(&pal_ram, a & (PAL_LEN - 1), val),
        0x06 => {
            var off: usize = @intCast(a & 0x1FFFE);
            if (off >= VRAM_LEN) off -= 0x8000;
            putLe16(&vram, off, val);
        },
        0x07 => putLe16(&oam, a & (OAM_LEN - 1), val),
        0x0E, 0x0F => sram[a & (SRAM_LEN - 1)] = @truncate(val),
        else => {},
    }
}

fn write32(addr: u32, val: u32) void {
    const a = addr & ~@as(u32, 3);
    const region = a >> 24;
    switch (region) {
        0x02 => putLe32(&ewram, a & (EWRAM_LEN - 1), val),
        0x03 => putLe32(&iwram, a & (IWRAM_LEN - 1), val),
        0x04 => {
            const rel: u32 = a & 0x00FFFFFF;
            if (rel >= IO_LEN) return;
            const off: usize = @intCast(rel);
            writeIo16(off, @truncate(val));
            if (off + 2 < IO_LEN) {
                writeIo16(off + 2, @truncate(val >> 16));
            }
        },
        0x05 => putLe32(&pal_ram, a & (PAL_LEN - 1), val),
        0x06 => {
            var off: usize = @intCast(a & 0x1FFFC);
            if (off >= VRAM_LEN) off -= 0x8000;
            putLe32(&vram, off, val);
        },
        0x07 => putLe32(&oam, a & (OAM_LEN - 1), val),
        0x0E, 0x0F => sram[a & (SRAM_LEN - 1)] = @truncate(val),
        else => {},
    }
}

// ---------- Interrupts & PPU ----------

fn raiseIrq(bit: u16) void {
    const cur_if = le16(&io_regs, IO_IF);
    putLe16(&io_regs, IO_IF, cur_if | bit);
}

fn checkIrqWakeAndDispatch() void {
    const ie = le16(&io_regs, IO_IE);
    const if_reg = le16(&io_regs, IO_IF);
    const ime = le16(&io_regs, IO_IME);
    const pending = ie & if_reg;
    if (pending == 0) return;

    if (waiting_irq and irq_wait_halt_only) {
        waiting_irq = false;
    }

    if ((ime & 1) != 0 and (cpsr & FLAG_I) == 0) {
        const handler = read32Raw(BIOS_IRQ_HANDLER_ADDR);
        const handler_thumb = (handler & 1) != 0;
        const handler_pc = if (handler_thumb) (handler & ~@as(u32, 1)) else (handler & ~@as(u32, 3));
        if (handler != 0 and isValidExecAddr(handler_pc, handler_thumb) and irq_hle_depth < 16) {
            const old_cpsr = cpsr;
            const ret_addr = regs[15] +% 4;
            switchMode(MODE_IRQ);
            spsr_irq = old_cpsr;
            cpsr = (cpsr | FLAG_I) & ~FLAG_T;
            // Authentic GBA BIOS IRQ prologue: push {r0-r3, r12, lr}
            regs[13] -%= 24;
            {
                const prev_dma = dma_in_progress;
                dma_in_progress = true;
                defer dma_in_progress = prev_dma;
                write32(regs[13] +% 0, regs[0]);
                write32(regs[13] +% 4, regs[1]);
                write32(regs[13] +% 8, regs[2]);
                write32(regs[13] +% 12, regs[3]);
                write32(regs[13] +% 16, regs[12]);
                write32(regs[13] +% 20, ret_addr);
            }
            regs[0] = 0x04000000;
            regs[14] = HLE_IRQ_RETURN_ADDR;
            if (handler_thumb) {
                cpsr |= FLAG_T;
            }
            regs[15] = handler_pc;
            irq_hle_depth += 1;
            if (waiting_irq and !irq_wait_halt_only) {
                resume_irq_wait = true;
            }
            waiting_irq = false;
        } else if (waiting_irq and !irq_wait_halt_only and (pending & irq_wait_mask) != 0) {
            // Firmware-free fallback when ROM calls VBlankIntrWait without installing a user handler.
            const prev_chk = read16Raw(BIOS_INTR_CHECK_ADDR);
            write16(BIOS_INTR_CHECK_ADDR, prev_chk | (pending & irq_wait_mask));
            putLe16(&io_regs, IO_IF, if_reg & ~(pending & irq_wait_mask));
            waiting_irq = false;
        }
    } else if (waiting_irq and !irq_wait_halt_only and (pending & irq_wait_mask) != 0) {
        // Also wake minimal homebrew calling SWI 0x05 without enabling IME/user handler.
        const handler = read32Raw(BIOS_IRQ_HANDLER_ADDR);
        if (handler == 0 or (ime & 1) == 0) {
            const prev_chk = read16Raw(BIOS_INTR_CHECK_ADDR);
            write16(BIOS_INTR_CHECK_ADDR, prev_chk | (pending & irq_wait_mask));
            putLe16(&io_regs, IO_IF, if_reg & ~(pending & irq_wait_mask));
            waiting_irq = false;
        }
    }

    if (waiting_irq and !irq_wait_halt_only) {
        const chk = read16Raw(BIOS_INTR_CHECK_ADDR);
        if ((chk & irq_wait_mask) != 0) {
            write16(BIOS_INTR_CHECK_ADDR, chk & ~irq_wait_mask);
            waiting_irq = false;
        }
    }
}

inline fn bgr555ToRgba(c: u16, out: *[4]u8) void {
    const r5: u8 = @truncate(c & 0x1F);
    const g5: u8 = @truncate((c >> 5) & 0x1F);
    const b5: u8 = @truncate((c >> 10) & 0x1F);
    out[0] = (r5 << 3) | (r5 >> 2);
    out[1] = (g5 << 3) | (g5 >> 2);
    out[2] = (b5 << 3) | (b5 >> 2);
    out[3] = 255;
}

inline fn writePixel(idx: usize, rgba: [4]u8, changed: *bool) void {
    if (fb_rgba[idx] != rgba[0] or fb_rgba[idx + 1] != rgba[1] or fb_rgba[idx + 2] != rgba[2] or fb_rgba[idx + 3] != rgba[3]) {
        fb_rgba[idx] = rgba[0];
        fb_rgba[idx + 1] = rgba[1];
        fb_rgba[idx + 2] = rgba[2];
        fb_rgba[idx + 3] = rgba[3];
        changed.* = true;
    }
}

inline fn sampleObjPixel(
    mapping_1d: bool,
    is_8bpp: bool,
    base_tile: usize,
    pal_bank: usize,
    tiles_w: usize,
    tx: usize,
    ty: usize,
    px: usize,
    py: usize,
) usize {
    const bt: usize = if (is_8bpp and !mapping_1d) (base_tile & 0x3FE) else base_tile;
    const tile_num: usize = if (mapping_1d)
        bt + (ty * tiles_w + tx) * (if (is_8bpp) @as(usize, 2) else @as(usize, 1))
    else
        bt + ty * 32 + tx * (if (is_8bpp) @as(usize, 2) else @as(usize, 1));

    if (is_8bpp) {
        const off = 0x10000 + tile_num * 32 + py * 8 + px;
        if (off >= VRAM_LEN) return 0;
        return vram[off];
    }
    const off = 0x10000 + tile_num * 32 + py * 4 + px / 2;
    if (off >= VRAM_LEN) return 0;
    const b = vram[off];
    const n: usize = if ((px & 1) == 0) (b & 0x0F) else (b >> 4);
    return if (n == 0) 0 else pal_bank * 16 + n;
}

fn renderObjLine(y: usize, dispcnt: u16) void {
    @memset(&obj_line_prio, 4);
    if ((dispcnt & 0x1000) == 0) return;

    const mapping_1d = (dispcnt & 0x0040) != 0;
    const sizes_w = [3][4]u16{
        .{ 8, 16, 32, 64 }, // square
        .{ 16, 32, 32, 64 }, // horizontal
        .{ 8, 8, 16, 32 }, // vertical
    };
    const sizes_h = [3][4]u16{
        .{ 8, 16, 32, 64 }, // square
        .{ 8, 8, 16, 32 }, // horizontal
        .{ 16, 32, 32, 64 }, // vertical
    };

    var i: usize = 0;
    while (i < 128) : (i += 1) {
        const attr0 = le16(&oam, i * 8);
        const attr1 = le16(&oam, i * 8 + 2);
        const attr2 = le16(&oam, i * 8 + 4);
        // Attribute 0 bits 8..9: 0=regular, 1=affine, 2=disabled, 3=affine double-size
        if ((attr0 & 0x0300) == 0x0200) continue;
        const obj_mode = (attr0 >> 10) & 3;
        if (obj_mode >= 2) continue; // OBJ window / prohibited

        const shape = (attr0 >> 14) & 3;
        const size_idx = (attr1 >> 14) & 3;
        if (shape == 3) continue;
        const sw = sizes_w[shape][size_idx];
        const sh = sizes_h[shape][size_idx];

        const is_affine = (attr0 & 0x0100) != 0;
        const is_double = is_affine and ((attr0 & 0x0200) != 0);
        const box_w: i32 = if (is_double) @as(i32, sw) * 2 else @as(i32, sw);
        const box_h: i32 = if (is_double) @as(i32, sh) * 2 else @as(i32, sh);

        var oy: i32 = @intCast(attr0 & 0xFF);
        if (oy >= 160) oy -= 256;
        const yi: i32 = @intCast(y);
        if (yi < oy or yi >= oy + box_h) continue;

        var ox: i32 = @intCast(attr1 & 0x1FF);
        if (ox >= 240) ox -= 512;

        const prio: u8 = @intCast((attr2 >> 10) & 3);
        const is_8bpp = (attr0 & 0x2000) != 0;
        const base_tile: usize = attr2 & 0x03FF;
        const pal_bank: usize = (attr2 >> 12) & 0x0F;
        const tiles_w: usize = sw / 8;

        if (is_affine) {
            const group: usize = (attr1 >> 9) & 0x1F;
            const pa: i32 = @as(i16, @bitCast(le16(&oam, group * 32 + 6)));
            const pb: i32 = @as(i16, @bitCast(le16(&oam, group * 32 + 14)));
            const pc: i32 = @as(i16, @bitCast(le16(&oam, group * 32 + 22)));
            const pd: i32 = @as(i16, @bitCast(le16(&oam, group * 32 + 30)));

            const half_bw: i32 = box_w >> 1;
            const half_bh: i32 = box_h >> 1;
            const half_sw: i32 = @as(i32, sw) >> 1;
            const half_sh: i32 = @as(i32, sh) >> 1;
            const dy: i32 = (yi - oy) - half_bh;

            var lx: i32 = 0;
            while (lx < box_w) : (lx += 1) {
                const screen_x = ox + lx;
                if (screen_x < 0 or screen_x >= FB_W) continue;
                const sx_u: usize = @intCast(screen_x);
                if (prio >= obj_line_prio[sx_u]) continue;

                const dx: i32 = lx - half_bw;
                const tex_x: i32 = ((pa * dx + pb * dy) >> 8) + half_sw;
                const tex_y: i32 = ((pc * dx + pd * dy) >> 8) + half_sh;
                if (tex_x < 0 or tex_x >= @as(i32, sw) or tex_y < 0 or tex_y >= @as(i32, sh)) continue;

                const tx: usize = @as(usize, @intCast(tex_x)) >> 3;
                const px: usize = @as(usize, @intCast(tex_x)) & 7;
                const ty: usize = @as(usize, @intCast(tex_y)) >> 3;
                const py: usize = @as(usize, @intCast(tex_y)) & 7;

                const color_idx = sampleObjPixel(mapping_1d, is_8bpp, base_tile, pal_bank, tiles_w, tx, ty, px, py);
                if (color_idx == 0) continue;
                obj_line_prio[sx_u] = prio;
                obj_line_color[sx_u] = le16(&pal_ram, 0x200 + color_idx * 2);
            }
        } else {
            const hflip = (attr1 & 0x1000) != 0;
            const vflip = (attr1 & 0x2000) != 0;
            const ly: u16 = @intCast(yi - oy);
            const sy: u16 = if (vflip) (sh - 1 - ly) else ly;
            const ty: usize = sy / 8;
            const py: usize = sy % 8;

            var lx: u16 = 0;
            while (lx < sw) : (lx += 1) {
                const screen_x = ox + @as(i32, lx);
                if (screen_x < 0 or screen_x >= FB_W) continue;
                const sx_u: usize = @intCast(screen_x);
                if (prio >= obj_line_prio[sx_u]) continue;

                const sxl = if (hflip) (sw - 1 - lx) else lx;
                const tx: usize = sxl / 8;
                const px: usize = sxl % 8;

                const color_idx = sampleObjPixel(mapping_1d, is_8bpp, base_tile, pal_bank, tiles_w, tx, ty, px, py);
                if (color_idx == 0) continue;
                obj_line_prio[sx_u] = prio;
                obj_line_color[sx_u] = le16(&pal_ram, 0x200 + color_idx * 2);
            }
        }
    }
}

fn renderRegularBgLine(y: usize, bidx: usize, cnt: u16, hofs: u32, vofs: u32, prio_level: u8, row_col: *[FB_W]u16) void {
    const char_base: usize = @as(usize, (cnt >> 2) & 3) * 0x4000;
    const is_8bpp = (cnt & 0x0080) != 0;
    const screen_base: usize = @as(usize, (cnt >> 8) & 0x1F) * 0x0800;
    const screen_size = (cnt >> 14) & 3;
    const map_w: usize = if ((screen_size & 1) != 0) 512 else 256;
    const map_h: usize = if ((screen_size & 2) != 0) 512 else 256;
    _ = bidx;

    const wy = (y + vofs) % map_h;
    const ty = wy / 8;
    const py = wy % 8;

    var x: usize = 0;
    while (x < FB_W) : (x += 1) {
        const wx = (x + hofs) % map_w;
        const tx = wx / 8;
        const px = wx % 8;

        var sblock: usize = 0;
        if (tx >= 32) sblock += 1;
        if (ty >= 32) sblock += if (screen_size == 3) @as(usize, 2) else @as(usize, 1);

        const entry_off = screen_base + sblock * 0x800 + ((ty & 31) * 32 + (tx & 31)) * 2;
        if (entry_off + 1 >= VRAM_LEN) continue;
        const entry = le16(&vram, entry_off);
        const tile_num: usize = entry & 0x03FF;
        const hflip = (entry & 0x0400) != 0;
        const vflip = (entry & 0x0800) != 0;
        const pal_bank: usize = (entry >> 12) & 0x0F;

        const fpx = if (hflip) (7 - px) else px;
        const fpy = if (vflip) (7 - py) else py;

        const cidx: usize = if (is_8bpp) blk: {
            const off = char_base + tile_num * 64 + fpy * 8 + fpx;
            if (off >= VRAM_LEN) break :blk 0;
            break :blk vram[off];
        } else blk: {
            const off = char_base + tile_num * 32 + fpy * 4 + fpx / 2;
            if (off >= VRAM_LEN) break :blk 0;
            const bv = vram[off];
            const n: usize = if ((fpx & 1) == 0) (bv & 0x0F) else (bv >> 4);
            break :blk if (n == 0) 0 else pal_bank * 16 + n;
        };
        if (cidx == 0) continue;
        row_col[x] = le16(&pal_ram, cidx * 2);
        bg_prio_buf[x] = prio_level;
    }
}

fn renderAffineBgLine(
    cnt: u16,
    ref_x: i32,
    ref_y: i32,
    pa: i32,
    pc: i32,
    prio_level: u8,
    row_col: *[FB_W]u16,
) void {
    const char_base: usize = @as(usize, (cnt >> 2) & 3) * 0x4000;
    const screen_base: usize = @as(usize, (cnt >> 8) & 0x1F) * 0x0800;
    const wrap = (cnt & 0x2000) != 0;
    const screen_size: u5 = @intCast((cnt >> 14) & 3);
    const map_tiles: i32 = @as(i32, 16) << screen_size; // 16, 32, 64, 128
    const map_px: i32 = map_tiles * 8; // 128, 256, 512, 1024
    const map_mask: i32 = map_px - 1;
    const map_tiles_u: usize = @intCast(map_tiles);

    var cur_x: i32 = ref_x;
    var cur_y: i32 = ref_y;
    var x: usize = 0;
    while (x < FB_W) : (x += 1) {
        var tex_x: i32 = cur_x >> 8;
        var tex_y: i32 = cur_y >> 8;
        cur_x +%= pa;
        cur_y +%= pc;

        if (wrap) {
            tex_x &= map_mask;
            tex_y &= map_mask;
        } else if (tex_x < 0 or tex_x >= map_px or tex_y < 0 or tex_y >= map_px) {
            continue;
        }

        const tx: usize = @as(usize, @intCast(tex_x)) >> 3;
        const ty: usize = @as(usize, @intCast(tex_y)) >> 3;
        const px: usize = @as(usize, @intCast(tex_x)) & 7;
        const py: usize = @as(usize, @intCast(tex_y)) & 7;

        const map_off = screen_base + ty * map_tiles_u + tx;
        if (map_off >= VRAM_LEN) continue;
        const tile_num: usize = vram[map_off];
        const pix_off = char_base + tile_num * 64 + py * 8 + px;
        if (pix_off >= VRAM_LEN) continue;
        const cidx: usize = vram[pix_off];
        if (cidx == 0) continue;
        row_col[x] = le16(&pal_ram, cidx * 2);
        bg_prio_buf[x] = prio_level;
    }
}

fn renderFrame() void {
    const dispcnt = le16(&io_regs, IO_DISPCNT);
    var changed = false;

    if ((dispcnt & 0x0080) != 0) {
        // Forced blank -> solid white (authentic GBA behavior)
        const white = [4]u8{ 255, 255, 255, 255 };
        var i: usize = 0;
        while (i < FB_LEN) : (i += 4) {
            writePixel(i, white, &changed);
        }
        frame_dirty = frame_dirty or changed;
        return;
    }

    const mode = dispcnt & 7;
    var rgba: [4]u8 = undefined;

    switch (mode) {
        3 => {
            // Mode 3: 240x160 direct 15-bit BGR555 bitmap at VRAM 0x00000
            var p: usize = 0;
            while (p < FB_W * FB_H) : (p += 1) {
                const c = le16(&vram, p * 2);
                bgr555ToRgba(c, &rgba);
                writePixel(p * 4, rgba, &changed);
            }
            if ((dispcnt & 0x1000) != 0) {
                var y: usize = 0;
                while (y < FB_H) : (y += 1) {
                    renderObjLine(y, dispcnt);
                    var x: usize = 0;
                    while (x < FB_W) : (x += 1) {
                        if (obj_line_prio[x] < 4) {
                            bgr555ToRgba(obj_line_color[x], &rgba);
                            writePixel((y * FB_W + x) * 4, rgba, &changed);
                        }
                    }
                }
            }
        },
        4 => {
            // Mode 4: 240x160 8-bit paletted bitmap (page 0 at 0x00000, page 1 at 0x0A000)
            const page_off: usize = if ((dispcnt & 0x0010) != 0) 0xA000 else 0;
            var y: usize = 0;
            while (y < FB_H) : (y += 1) {
                if ((dispcnt & 0x1000) != 0) renderObjLine(y, dispcnt);
                var x: usize = 0;
                while (x < FB_W) : (x += 1) {
                    const idx = y * FB_W + x;
                    if ((dispcnt & 0x1000) != 0 and obj_line_prio[x] < 4) {
                        bgr555ToRgba(obj_line_color[x], &rgba);
                    } else {
                        const pi: usize = vram[page_off + idx];
                        bgr555ToRgba(le16(&pal_ram, pi * 2), &rgba);
                    }
                    writePixel(idx * 4, rgba, &changed);
                }
            }
        },
        5 => {
            // Mode 5: 160x128 direct 15-bit BGR555 double-buffered bitmap (page 0 0x00000, page 1 0x0A000)
            const page_off: usize = if ((dispcnt & 0x0010) != 0) 0xA000 else 0;
            const bg2_enabled = (dispcnt & 0x0400) != 0;
            const obj_enabled = (dispcnt & 0x1000) != 0;
            const bg2_prio: u8 = @intCast(le16(&io_regs, IO_BG0CNT + 4) & 3);
            const backdrop = le16(&pal_ram, 0);

            var y: usize = 0;
            while (y < FB_H) : (y += 1) {
                if (obj_enabled) renderObjLine(y, dispcnt);
                var x: usize = 0;
                while (x < FB_W) : (x += 1) {
                    const in_bmp = bg2_enabled and x < 160 and y < 128;
                    const bg_col: u16 = if (in_bmp) le16(&vram, page_off + (y * 160 + x) * 2) else backdrop;
                    const bg_p: u8 = if (in_bmp) bg2_prio else 4;
                    const c: u16 = if (obj_enabled and obj_line_prio[x] < 4 and obj_line_prio[x] <= bg_p)
                        obj_line_color[x]
                    else
                        bg_col;
                    bgr555ToRgba(c, &rgba);
                    writePixel((y * FB_W + x) * 4, rgba, &changed);
                }
            }
        },
        else => {
            // Modes 0, 1, 2: Tiled & Affine BG0..BG3 + OBJ
            // Mode 0: BG0-3 regular; Mode 1: BG0-1 regular, BG2 affine; Mode 2: BG2-3 affine
            const backdrop = le16(&pal_ram, 0);

            var bg_cnt: [4]u16 = undefined;
            var bg_hofs: [4]u32 = undefined;
            var bg_vofs: [4]u32 = undefined;
            var b: usize = 0;
            while (b < 4) : (b += 1) {
                bg_cnt[b] = le16(&io_regs, IO_BG0CNT + b * 2);
                bg_hofs[b] = le16(&io_regs, IO_BG0HOFS + b * 4) & 0x1FF;
                bg_vofs[b] = le16(&io_regs, IO_BG0HOFS + b * 4 + 2) & 0x1FF;
            }

            const pa2: i32 = @as(i16, @bitCast(le16(&io_regs, IO_BG2PA + 0)));
            const pb2: i32 = @as(i16, @bitCast(le16(&io_regs, IO_BG2PA + 2)));
            const pc2: i32 = @as(i16, @bitCast(le16(&io_regs, IO_BG2PA + 4)));
            const pd2: i32 = @as(i16, @bitCast(le16(&io_regs, IO_BG2PA + 6)));
            const pa3: i32 = @as(i16, @bitCast(le16(&io_regs, IO_BG3PA + 0)));
            const pb3: i32 = @as(i16, @bitCast(le16(&io_regs, IO_BG3PA + 2)));
            const pc3: i32 = @as(i16, @bitCast(le16(&io_regs, IO_BG3PA + 4)));
            const pd3: i32 = @as(i16, @bitCast(le16(&io_regs, IO_BG3PA + 6)));

            var rx2: i32 = bg2x_int;
            var ry2: i32 = bg2y_int;
            var rx3: i32 = bg3x_int;
            var ry3: i32 = bg3y_int;

            var y: usize = 0;
            while (y < FB_H) : (y += 1) {
                @memset(&bg_prio_buf, 4);
                var row_col: [FB_W]u16 = [_]u16{backdrop} ** FB_W;

                var prio_level: i32 = 3;
                while (prio_level >= 0) : (prio_level -= 1) {
                    const p_u8: u8 = @intCast(prio_level);
                    var bi: i32 = 3;
                    while (bi >= 0) : (bi -= 1) {
                        const bidx: usize = @intCast(bi);
                        if ((dispcnt & (@as(u16, 1) << @intCast(8 + bidx))) == 0) continue;
                        if (@as(i32, bg_cnt[bidx] & 3) != prio_level) continue;

                        if (mode == 1) {
                            if (bidx == 3) continue;
                            if (bidx == 2) {
                                renderAffineBgLine(bg_cnt[2], rx2, ry2, pa2, pc2, p_u8, &row_col);
                            } else {
                                renderRegularBgLine(y, bidx, bg_cnt[bidx], bg_hofs[bidx], bg_vofs[bidx], p_u8, &row_col);
                            }
                        } else if (mode == 2) {
                            if (bidx < 2) continue;
                            if (bidx == 2) {
                                renderAffineBgLine(bg_cnt[2], rx2, ry2, pa2, pc2, p_u8, &row_col);
                            } else {
                                renderAffineBgLine(bg_cnt[3], rx3, ry3, pa3, pc3, p_u8, &row_col);
                            }
                        } else {
                            renderRegularBgLine(y, bidx, bg_cnt[bidx], bg_hofs[bidx], bg_vofs[bidx], p_u8, &row_col);
                        }
                    }
                }

                rx2 +%= pb2;
                ry2 +%= pd2;
                rx3 +%= pb3;
                ry3 +%= pd3;

                renderObjLine(y, dispcnt);
                var x: usize = 0;
                while (x < FB_W) : (x += 1) {
                    const c = if (obj_line_prio[x] <= bg_prio_buf[x] and obj_line_prio[x] < 4)
                        obj_line_color[x]
                    else
                        row_col[x];
                    bgr555ToRgba(c, &rgba);
                    writePixel((y * FB_W + x) * 4, rgba, &changed);
                }
            }
        },
    }

    frame_dirty = frame_dirty or changed;
}

fn advanceCycles(cyc: u32) void {
    total_cycles +%= cyc;
    tickTimersAndApu(cyc);
    const next_lc: u64 = @as(u64, line_cycles) + @as(u64, cyc);
    line_cycles = @intCast(@min(next_lc, @as(u64, CYCLES_PER_FRAME) * 2));

    if (!hblank_irq_fired and line_cycles >= CYCLES_PER_HBLANK) {
        hblank_irq_fired = true;
        var stat = le16(&io_regs, IO_DISPSTAT);
        stat |= 0x0002; // HBlank flag
        putLe16(&io_regs, IO_DISPSTAT, stat);
        if ((stat & 0x0010) != 0) raiseIrq(0x0002);
    }

    var rendered_in_call = false;
    while (line_cycles >= CYCLES_PER_LINE) {
        line_cycles -= CYCLES_PER_LINE;
        hblank_irq_fired = false;
        vcount += 1;
        if (vcount >= LINES_TOTAL) {
            vcount = 0;
            rendered_this_frame = false;
        }
        var stat = le16(&io_regs, IO_DISPSTAT);
        // Clear HBlank flag
        stat &= ~@as(u16, 0x0002);
        // VBlank flag
        if (vcount == LINES_VISIBLE) {
            stat |= 0x0001;
            if ((stat & 0x0008) != 0) raiseIrq(0x0001);
            if (!rendered_in_call) {
                renderFrame();
                rendered_in_call = true;
            }
            rendered_this_frame = true;
        } else if (vcount == 0) {
            stat &= ~@as(u16, 0x0001);
            reloadAffineRefs();
        }
        // V-Count match
        const lyc = (stat >> 8) & 0xFF;
        if (vcount == lyc) {
            stat |= 0x0004;
            if ((stat & 0x0020) != 0) raiseIrq(0x0004);
        } else {
            stat &= ~@as(u16, 0x0004);
        }
        putLe16(&io_regs, IO_DISPSTAT, stat);
    }
}

// ---------- ALU / Condition / Shifter ----------

fn checkCond(cond: u32) bool {
    const n = (cpsr & FLAG_N) != 0;
    const z = (cpsr & FLAG_Z) != 0;
    const c = (cpsr & FLAG_C) != 0;
    const v = (cpsr & FLAG_V) != 0;
    return switch (cond & 0xF) {
        0 => z,
        1 => !z,
        2 => c,
        3 => !c,
        4 => n,
        5 => !n,
        6 => v,
        7 => !v,
        8 => c and !z,
        9 => !c or z,
        10 => n == v,
        11 => n != v,
        12 => !z and (n == v),
        13 => z or (n != v),
        14 => true,
        else => false, // NV
    };
}

inline fn setNZ(val: u32) void {
    cpsr &= ~(FLAG_N | FLAG_Z);
    if ((val & 0x80000000) != 0) cpsr |= FLAG_N;
    if (val == 0) cpsr |= FLAG_Z;
}

inline fn setFlag(flag: u32, on: bool) void {
    if (on) cpsr |= flag else cpsr &= ~flag;
}

fn addWithFlags(a: u32, b: u32, set_flags: bool) u32 {
    const wide: u64 = @as(u64, a) + @as(u64, b);
    const res: u32 = @truncate(wide);
    if (set_flags) {
        setNZ(res);
        setFlag(FLAG_C, wide > 0xFFFFFFFF);
        setFlag(FLAG_V, ((~(a ^ b)) & (a ^ res) & 0x80000000) != 0);
    }
    return res;
}

fn adcWithFlags(a: u32, b: u32, cin: u32, set_flags: bool) u32 {
    const wide: u64 = @as(u64, a) + @as(u64, b) + @as(u64, cin);
    const res: u32 = @truncate(wide);
    if (set_flags) {
        setNZ(res);
        setFlag(FLAG_C, wide > 0xFFFFFFFF);
        setFlag(FLAG_V, ((~(a ^ b)) & (a ^ res) & 0x80000000) != 0);
    }
    return res;
}

fn subWithFlags(a: u32, b: u32, set_flags: bool) u32 {
    const res = a -% b;
    if (set_flags) {
        setNZ(res);
        setFlag(FLAG_C, a >= b);
        setFlag(FLAG_V, (((a ^ b) & (a ^ res)) & 0x80000000) != 0);
    }
    return res;
}

fn sbcWithFlags(a: u32, b: u32, cin: u32, set_flags: bool) u32 {
    // a - b - (1 - cin) == a + ~b + cin
    return adcWithFlags(a, ~b, cin, set_flags);
}

const ShiftResult = struct { val: u32, carry: bool };

fn barrelShift(val: u32, shift_type: u32, amount: u32, is_reg: bool, old_carry: bool) ShiftResult {
    return switch (shift_type & 3) {
        0 => { // LSL
            if (amount == 0) return .{ .val = val, .carry = old_carry };
            if (amount < 32) {
                const s: u5 = @intCast(amount);
                const cbit: u5 = @intCast(32 - amount);
                return .{ .val = val << s, .carry = ((val >> cbit) & 1) != 0 };
            }
            if (amount == 32) return .{ .val = 0, .carry = (val & 1) != 0 };
            return .{ .val = 0, .carry = false };
        },
        1 => { // LSR
            const amt = if (!is_reg and amount == 0) 32 else amount;
            if (amt == 0) return .{ .val = val, .carry = old_carry };
            if (amt < 32) {
                const s: u5 = @intCast(amt);
                const cbit: u5 = @intCast(amt - 1);
                return .{ .val = val >> s, .carry = ((val >> cbit) & 1) != 0 };
            }
            if (amt == 32) return .{ .val = 0, .carry = (val & 0x80000000) != 0 };
            return .{ .val = 0, .carry = false };
        },
        2 => { // ASR
            const amt = if (!is_reg and amount == 0) 32 else amount;
            if (amt == 0) return .{ .val = val, .carry = old_carry };
            const sign = (val & 0x80000000) != 0;
            if (amt < 32) {
                const s: u5 = @intCast(amt);
                const cbit: u5 = @intCast(amt - 1);
                const sval: i32 = @bitCast(val);
                return .{ .val = @bitCast(sval >> s), .carry = ((val >> cbit) & 1) != 0 };
            }
            return .{ .val = if (sign) 0xFFFFFFFF else 0, .carry = sign };
        },
        else => { // ROR / RRX
            if (!is_reg and amount == 0) {
                const cin: u32 = if (old_carry) 0x80000000 else 0;
                return .{ .val = cin | (val >> 1), .carry = (val & 1) != 0 };
            }
            if (amount == 0) return .{ .val = val, .carry = old_carry };
            const s: u5 = @intCast(amount & 31);
            if (s == 0) return .{ .val = val, .carry = (val & 0x80000000) != 0 };
            const res = rotr32(val, s);
            return .{ .val = res, .carry = (res & 0x80000000) != 0 };
        },
    };
}

// ---------- HLE SWI ----------

fn intSqrt(n: u32) u32 {
    if (n == 0) return 0;
    var bit: u32 = 1 << 30;
    var num = n;
    var res: u32 = 0;
    while (bit > num) bit >>= 2;
    while (bit != 0) {
        if (num >= res + bit) {
            num -= res + bit;
            res = (res >> 1) + bit;
        } else {
            res >>= 1;
        }
        bit >>= 2;
    }
    return res;
}

fn hleDiv(num_u: u32, den_u: u32) void {
    const num: i32 = @bitCast(num_u);
    const den: i32 = @bitCast(den_u);
    if (den == 0) {
        // Avoid trap: deterministic HLE safe result
        regs[0] = if (num < 0) 1 else 0xFFFFFFFF;
        regs[1] = num_u;
        regs[3] = 1;
        return;
    }
    if (num == -2147483648 and den == -1) {
        regs[0] = 0x80000000;
        regs[1] = 0;
        regs[3] = 0x80000000;
        return;
    }
    const q: i32 = @divTrunc(num, den);
    const r: i32 = @rem(num, den);
    regs[0] = @bitCast(q);
    regs[1] = @bitCast(r);
    const abs_q: u32 = if (q < 0) @bitCast(-%q) else @bitCast(q);
    regs[3] = abs_q;
}

fn hleSwi(comment: u32) u32 {
    switch (comment & 0xFF) {
        0x00 => { // SoftReset
            const flag = read8(0x03007FFA);
            @memset(iwram[IWRAM_LEN - 0x200 .. IWRAM_LEN], 0);
            sp_usr = 0x03007F00;
            sp_irq = 0x03007FA0;
            sp_svc = 0x03007FE0;
            lr_usr = 0;
            lr_irq = 0;
            lr_svc = 0;
            var i: usize = 0;
            while (i < 13) : (i += 1) regs[i] = 0;
            cpsr = MODE_SYS;
            regs[13] = sp_usr;
            regs[14] = 0;
            regs[15] = if (flag != 0) 0x02000000 else ROM_BASE;
            waiting_irq = false;
            resume_irq_wait = false;
            irq_wait_halt_only = false;
            irq_wait_mask = 0;
            irq_hle_depth = 0;
            return 16;
        },
        0x01 => { // RegisterRamReset
            const flags = regs[0];
            if ((flags & 0x01) != 0) @memset(&ewram, 0);
            if ((flags & 0x02) != 0) @memset(iwram[0 .. IWRAM_LEN - 0x200], 0);
            if ((flags & 0x04) != 0) @memset(&pal_ram, 0);
            if ((flags & 0x08) != 0) @memset(&vram, 0);
            if ((flags & 0x10) != 0) @memset(&oam, 0);
            return 16;
        },
        0x02 => { // Halt
            waiting_irq = true;
            irq_wait_halt_only = true;
            irq_wait_mask = 0xFFFF;
            return 4;
        },
        0x04 => { // IntrWait(discardOld, flags)
            const discard = regs[0] != 0;
            const mask: u16 = @truncate(regs[1]);
            if (discard) {
                const chk = read16Raw(BIOS_INTR_CHECK_ADDR);
                write16(BIOS_INTR_CHECK_ADDR, chk & ~mask);
            }
            const cur_chk = read16Raw(BIOS_INTR_CHECK_ADDR);
            if ((cur_chk & mask) != 0) {
                write16(BIOS_INTR_CHECK_ADDR, cur_chk & ~mask);
            } else {
                waiting_irq = true;
                irq_wait_halt_only = false;
                irq_wait_mask = mask;
            }
            return 16;
        },
        0x05 => { // VBlankIntrWait
            const chk = read16Raw(BIOS_INTR_CHECK_ADDR);
            write16(BIOS_INTR_CHECK_ADDR, chk & ~@as(u16, 1));
            waiting_irq = true;
            irq_wait_halt_only = false;
            irq_wait_mask = 1;
            return 16;
        },
        0x06 => { // Div
            hleDiv(regs[0], regs[1]);
            return 32;
        },
        0x07 => { // DivArm
            hleDiv(regs[1], regs[0]);
            return 32;
        },
        0x08 => { // Sqrt
            regs[0] = intSqrt(regs[0]);
            return 24;
        },
        0x0B => { // CpuSet(src, dst, cnt)
            const prev_dma = dma_in_progress;
            dma_in_progress = true;
            defer dma_in_progress = prev_dma;

            var src = regs[0];
            var dst = regs[1];
            const cnt = regs[2];
            var count = cnt & 0x1FFFFF;
            if (count > 0x20000) count = 0x20000;
            const fill = (cnt & (1 << 24)) != 0;
            const word32 = (cnt & (1 << 26)) != 0;
            const fill32 = if (word32) read32Raw(src) else 0;
            const fill16 = if (!word32) read16Raw(src) else 0;
            var i: u32 = 0;
            while (i < count) : (i += 1) {
                if (word32) {
                    write32(dst, if (fill) fill32 else read32Raw(src));
                    dst +%= 4;
                    if (!fill) src +%= 4;
                } else {
                    write16(dst, if (fill) fill16 else read16Raw(src));
                    dst +%= 2;
                    if (!fill) src +%= 2;
                }
            }
            return @min(16 + count * 2, CYCLES_PER_FRAME);
        },
        0x0C => { // CpuFastSet(src, dst, cnt)
            const prev_dma = dma_in_progress;
            dma_in_progress = true;
            defer dma_in_progress = prev_dma;

            var src = regs[0] & ~@as(u32, 3);
            var dst = regs[1] & ~@as(u32, 3);
            const cnt = regs[2];
            var count = ((cnt & 0x1FFFFF) + 7) & ~@as(u32, 7);
            if (count > 0x20000) count = 0x20000;
            const fill = (cnt & (1 << 24)) != 0;
            const fill_val = read32Raw(src);
            var i: u32 = 0;
            while (i < count) : (i += 1) {
                write32(dst, if (fill) fill_val else read32Raw(src));
                dst +%= 4;
                if (!fill) src +%= 4;
            }
            return @min(16 + count, CYCLES_PER_FRAME);
        },
        else => {
            last_error = ERR_UNIMPLEMENTED_SWI;
            return 8;
        },
    }
}

// ---------- ARM Execution ----------

fn execArm(instr: u32) u32 {
    const cond = instr >> 28;
    const orig_pc = regs[15];
    const next_pc = orig_pc +% 4;

    if (!checkCond(cond)) {
        regs[15] = next_pc;
        return 1;
    }

    // BX
    if ((instr & 0x0FFFFFF0) == 0x012FFF10) {
        const rm = instr & 0xF;
        const target = readReg(rm);
        if ((target & 1) != 0) {
            cpsr |= FLAG_T;
            regs[15] = target & ~@as(u32, 1);
        } else {
            cpsr &= ~FLAG_T;
            regs[15] = target & ~@as(u32, 3);
        }
        return 3;
    }

    // B / BL
    if ((instr & 0x0E000000) == 0x0A000000) {
        const link = (instr & 0x01000000) != 0;
        var off: i32 = @bitCast(instr << 8);
        off >>= 6; // sign-extend 24-bit and shift left 2
        if (link) regs[14] = next_pc;
        regs[15] = (orig_pc +% 8 +% @as(u32, @bitCast(off))) & ~@as(u32, 3);
        return 3;
    }

    // SWI
    if ((instr & 0x0F000000) == 0x0F000000) {
        const comment = (instr & 0x00FFFFFF) >> 16;
        regs[15] = next_pc;
        return hleSwi(comment);
    }

    // MUL / MLA
    if ((instr & 0x0FC000F0) == 0x00000090) {
        const acc = (instr & 0x00200000) != 0;
        const set_f = (instr & 0x00100000) != 0;
        const rd = (instr >> 16) & 0xF;
        const rn = (instr >> 12) & 0xF;
        const rs = (instr >> 8) & 0xF;
        const rm = instr & 0xF;
        var res = regs[rm] *% regs[rs];
        if (acc) res +%= regs[rn];
        regs[rd] = res;
        if (set_f) setNZ(res);
        regs[15] = next_pc;
        return 3;
    }

    // UMULL / UMLAL / SMULL / SMLAL
    if ((instr & 0x0F8000F0) == 0x00800090) {
        const is_signed = (instr & 0x00400000) != 0;
        const acc = (instr & 0x00200000) != 0;
        const set_f = (instr & 0x00100000) != 0;
        const rd_hi = (instr >> 16) & 0xF;
        const rd_lo = (instr >> 12) & 0xF;
        const rs = (instr >> 8) & 0xF;
        const rm = instr & 0xF;
        var res: u64 = if (is_signed) blk: {
            const a: i64 = @as(i32, @bitCast(regs[rm]));
            const b: i64 = @as(i32, @bitCast(regs[rs]));
            break :blk @bitCast(a *% b);
        } else @as(u64, regs[rm]) *% @as(u64, regs[rs]);
        if (acc) {
            const addend = (@as(u64, regs[rd_hi]) << 32) | @as(u64, regs[rd_lo]);
            res +%= addend;
        }
        regs[rd_lo] = @truncate(res);
        regs[rd_hi] = @truncate(res >> 32);
        if (set_f) {
            setFlag(FLAG_N, (res >> 63) != 0);
            setFlag(FLAG_Z, res == 0);
        }
        regs[15] = next_pc;
        return 4;
    }

    // SWP / SWPB
    if ((instr & 0x0FB00FF0) == 0x01000090) {
        const is_byte = (instr & 0x00400000) != 0;
        const rn = (instr >> 16) & 0xF;
        const rd = (instr >> 12) & 0xF;
        const rm = instr & 0xF;
        const addr = readReg(rn);
        if (is_byte) {
            const tmp = read8(addr);
            write8(addr, @truncate(regs[rm]));
            regs[rd] = tmp;
        } else {
            const tmp = read32(addr);
            write32(addr, regs[rm]);
            regs[rd] = tmp;
        }
        regs[15] = next_pc;
        return 4;
    }

    // Halfword / Signed Data Transfer (ARMv4T: STRH/LDRH/LDRSB/LDRSH; exclude L=0 sh=2/3 and non-zero bits 11:8 when reg-offset)
    if ((instr & 0x0E000090) == 0x00000090 and (instr & 0x00000060) != 0 and ((instr & 0x00100000) != 0 or ((instr >> 5) & 3) == 1) and ((instr & 0x00400000) != 0 or (instr & 0x00000F00) == 0)) {
        const pre = (instr & 0x01000000) != 0;
        const up = (instr & 0x00800000) != 0;
        const imm_off = (instr & 0x00400000) != 0;
        const wb = (instr & 0x00200000) != 0;
        const is_load = (instr & 0x00100000) != 0;
        const rn = (instr >> 16) & 0xF;
        const rd = (instr >> 12) & 0xF;
        const sh = (instr >> 5) & 3;
        const off: u32 = if (imm_off) ((instr >> 4) & 0xF0) | (instr & 0xF) else regs[instr & 0xF];
        const base = readReg(rn);
        const eff = if (up) base +% off else base -% off;
        const addr = if (pre) eff else base;

        if (!pre or wb) {
            if (!(is_load and rd == rn)) regs[rn] = eff;
        }
        if (is_load) {
            const val: u32 = switch (sh) {
                1 => read16Rot(addr), // LDRH
                2 => @bitCast(@as(i32, @as(i8, @bitCast(read8(addr))))), // LDRSB
                else => blk: { // LDRSH
                    if ((addr & 1) != 0) {
                        break :blk @bitCast(@as(i32, @as(i8, @bitCast(read8(addr)))));
                    }
                    break :blk @bitCast(@as(i32, @as(i16, @bitCast(read16Raw(addr)))));
                },
            };
            if (rd == 15) {
                writePcAligned(val);
            } else {
                regs[rd] = val;
                regs[15] = next_pc;
            }
        } else {
            const val = if (rd == 15) orig_pc +% 12 else regs[rd];
            if (sh == 1) write16(addr, @truncate(val));
            regs[15] = next_pc;
        }
        return 3;
    }

    // MRS
    if ((instr & 0x0FBF0FFF) == 0x010F0000) {
        const use_spsr = (instr & 0x00400000) != 0;
        const rd = (instr >> 12) & 0xF;
        regs[rd] = if (use_spsr) getSpsr() else cpsr;
        regs[15] = next_pc;
        return 1;
    }

    // MSR (register)
    if ((instr & 0x0FB0FFF0) == 0x0120F000) {
        const use_spsr = (instr & 0x00400000) != 0;
        const val = regs[instr & 0xF];
        var mask: u32 = 0;
        if ((instr & (1 << 19)) != 0) mask |= 0xFF000000;
        if ((instr & (1 << 18)) != 0) mask |= 0x00FF0000;
        if ((instr & (1 << 17)) != 0) mask |= 0x0000FF00;
        if ((instr & (1 << 16)) != 0) mask |= 0x000000FF;
        if (currentMode() == MODE_USR) mask &= 0xFF000000;
        if (use_spsr) {
            const cur_spsr = getSpsr();
            setSpsr(sanitizePsrMode((cur_spsr & ~mask) | (val & mask), cur_spsr));
        } else {
            const next_cpsr = sanitizePsrMode((cpsr & ~mask) | (val & mask), cpsr);
            if ((mask & MODE_MASK) != 0) switchMode(next_cpsr & MODE_MASK);
            cpsr = next_cpsr;
        }
        regs[15] = next_pc;
        return 1;
    }

    // MSR (immediate)
    if ((instr & 0x0FB0F000) == 0x0320F000) {
        const use_spsr = (instr & 0x00400000) != 0;
        const rot: u5 = @intCast(((instr >> 8) & 0xF) * 2);
        const val = rotr32(instr & 0xFF, rot);
        var mask: u32 = 0;
        if ((instr & (1 << 19)) != 0) mask |= 0xFF000000;
        if ((instr & (1 << 18)) != 0) mask |= 0x00FF0000;
        if ((instr & (1 << 17)) != 0) mask |= 0x0000FF00;
        if ((instr & (1 << 16)) != 0) mask |= 0x000000FF;
        if (currentMode() == MODE_USR) mask &= 0xFF000000;
        if (use_spsr) {
            const cur_spsr = getSpsr();
            setSpsr(sanitizePsrMode((cur_spsr & ~mask) | (val & mask), cur_spsr));
        } else {
            const next_cpsr = sanitizePsrMode((cpsr & ~mask) | (val & mask), cpsr);
            if ((mask & MODE_MASK) != 0) switchMode(next_cpsr & MODE_MASK);
            cpsr = next_cpsr;
        }
        regs[15] = next_pc;
        return 1;
    }

    // Data Processing
    if ((instr & 0x0C000000) == 0x00000000) {
        const is_imm = (instr & 0x02000000) != 0;
        const opcode = (instr >> 21) & 0xF;
        const set_f = (instr & 0x00100000) != 0;
        if ((!is_imm and (instr & 0x90) == 0x90) or (opcode >= 8 and opcode <= 11 and !set_f)) {
            last_error = ERR_INVALID_INSTRUCTION;
            regs[15] = next_pc;
            return 1;
        }
        const rn = (instr >> 16) & 0xF;
        const rd = (instr >> 12) & 0xF;

        const old_carry = (cpsr & FLAG_C) != 0;
        const cin: u32 = if (old_carry) 1 else 0;
        var op1 = readReg(rn);
        var sr: ShiftResult = undefined;

        if (is_imm) {
            const imm8 = instr & 0xFF;
            const rot: u5 = @intCast(((instr >> 8) & 0xF) * 2);
            const val = rotr32(imm8, rot);
            sr = .{ .val = val, .carry = if (rot == 0) old_carry else (val & 0x80000000) != 0 };
        } else {
            const rm = instr & 0xF;
            const shift_type = (instr >> 5) & 3;
            const reg_shift = (instr & 0x10) != 0;
            var rm_val = readReg(rm);
            var amt: u32 = undefined;
            if (reg_shift) {
                const rs = (instr >> 8) & 0xF;
                amt = regs[rs] & 0xFF;
                if (rn == 15) op1 = orig_pc +% 12;
                if (rm == 15) rm_val = orig_pc +% 12;
            } else {
                amt = (instr >> 7) & 0x1F;
            }
            sr = barrelShift(rm_val, shift_type, amt, reg_shift, old_carry);
        }

        const op2 = sr.val;
        const update_cpsr = set_f and rd != 15;
        var write_res = true;
        var res: u32 = 0;

        switch (opcode) {
            0 => {
                res = op1 & op2;
                if (update_cpsr) {
                    setNZ(res);
                    setFlag(FLAG_C, sr.carry);
                }
            },
            1 => {
                res = op1 ^ op2;
                if (update_cpsr) {
                    setNZ(res);
                    setFlag(FLAG_C, sr.carry);
                }
            },
            2 => res = subWithFlags(op1, op2, update_cpsr),
            3 => res = subWithFlags(op2, op1, update_cpsr),
            4 => res = addWithFlags(op1, op2, update_cpsr),
            5 => res = adcWithFlags(op1, op2, cin, update_cpsr),
            6 => res = sbcWithFlags(op1, op2, cin, update_cpsr),
            7 => res = sbcWithFlags(op2, op1, cin, update_cpsr),
            8 => {
                write_res = false;
                res = op1 & op2;
                if (set_f) {
                    setNZ(res);
                    setFlag(FLAG_C, sr.carry);
                }
            },
            9 => {
                write_res = false;
                res = op1 ^ op2;
                if (set_f) {
                    setNZ(res);
                    setFlag(FLAG_C, sr.carry);
                }
            },
            10 => {
                write_res = false;
                _ = subWithFlags(op1, op2, set_f);
            },
            11 => {
                write_res = false;
                _ = addWithFlags(op1, op2, set_f);
            },
            12 => {
                res = op1 | op2;
                if (update_cpsr) {
                    setNZ(res);
                    setFlag(FLAG_C, sr.carry);
                }
            },
            13 => {
                res = op2;
                if (update_cpsr) {
                    setNZ(res);
                    setFlag(FLAG_C, sr.carry);
                }
            },
            14 => {
                res = op1 & ~op2;
                if (update_cpsr) {
                    setNZ(res);
                    setFlag(FLAG_C, sr.carry);
                }
            },
            else => {
                res = ~op2;
                if (update_cpsr) {
                    setNZ(res);
                    setFlag(FLAG_C, sr.carry);
                }
            },
        }

        if (write_res) {
            if (rd == 15) {
                if (set_f) restoreCpsrFromSpsr();
                writePcAligned(res);
                return 3;
            }
            regs[rd] = res;
        }
        regs[15] = next_pc;
        return 1;
    }

    // Single Data Transfer (LDR / STR / LDRB / STRB); exclude ARMv4T undefined space (bits 27:25=011, bit 4=1)
    if ((instr & 0x0C000000) == 0x04000000 and (instr & 0x0E000010) != 0x06000010) {
        const reg_off = (instr & 0x02000000) != 0;
        const pre = (instr & 0x01000000) != 0;
        const up = (instr & 0x00800000) != 0;
        const is_byte = (instr & 0x00400000) != 0;
        const wb = (instr & 0x00200000) != 0;
        const is_load = (instr & 0x00100000) != 0;
        const rn = (instr >> 16) & 0xF;
        const rd = (instr >> 12) & 0xF;

        const off: u32 = if (!reg_off)
            instr & 0xFFF
        else blk: {
            const rm = instr & 0xF;
            const shift_type = (instr >> 5) & 3;
            const amt = (instr >> 7) & 0x1F;
            break :blk barrelShift(regs[rm], shift_type, amt, false, (cpsr & FLAG_C) != 0).val;
        };

        const base = readReg(rn);
        const eff = if (up) base +% off else base -% off;
        const addr = if (pre) eff else base;

        if (!pre or wb) {
            if (!(is_load and rd == rn)) regs[rn] = eff;
        }
        if (is_load) {
            const val: u32 = if (is_byte) read8(addr) else read32(addr);
            if (rd == 15) {
                writePcAligned(val);
            } else {
                regs[rd] = val;
                regs[15] = next_pc;
            }
        } else {
            const val = if (rd == 15) orig_pc +% 12 else regs[rd];
            if (is_byte) write8(addr, @truncate(val)) else write32(addr, val);
            regs[15] = next_pc;
        }
        return 3;
    }

    // Block Data Transfer (LDM / STM)
    if ((instr & 0x0E000000) == 0x08000000) {
        const pre = (instr & 0x01000000) != 0;
        const up = (instr & 0x00800000) != 0;
        const s_bit = (instr & 0x00400000) != 0;
        const wb = (instr & 0x00200000) != 0;
        const is_load = (instr & 0x00100000) != 0;
        const rn = (instr >> 16) & 0xF;
        const rlist = instr & 0xFFFF;
        const base = regs[rn];

        if (rlist == 0) {
            // ARM7TDMI empty rlist quirk: transfer R15 and adjust base by ±0x40.
            const addr: u32 = if (up)
                (if (pre) base +% 4 else base)
            else
                (if (pre) base -% 0x40 else base -% 0x3C);
            const final_base: u32 = if (up) base +% 0x40 else base -% 0x40;
            if (is_load) {
                const v = read32Raw(addr);
                if (wb) regs[rn] = final_base;
                if (s_bit) restoreCpsrFromSpsr();
                writePcAligned(v);
                return 3;
            } else {
                write32(addr, orig_pc +% 12);
                if (wb) regs[rn] = final_base;
                regs[15] = next_pc;
                return 3;
            }
        }

        const count: u32 = @popCount(rlist);
        var addr: u32 = if (up)
            (if (pre) base +% 4 else base)
        else
            (if (pre) base -% count * 4 else base -% (count - 1) * 4);
        const final_base = if (up) base +% count * 4 else base -% count * 4;
        const rn_bit: u32 = @as(u32, 1) << @intCast(rn);
        const rn_is_lowest = (rlist & (rn_bit - 1)) == 0;
        const has_pc = (rlist & (1 << 15)) != 0;
        const user_bank = s_bit and (!is_load or !has_pc);

        var wrote_pc = false;
        var loaded_pc: u32 = 0;
        var r: u32 = 0;
        while (r < 16) : (r += 1) {
            if ((rlist & (@as(u32, 1) << @intCast(r))) == 0) continue;
            if (is_load) {
                const v = read32Raw(addr);
                if (r == 15) {
                    loaded_pc = v;
                    wrote_pc = true;
                } else if (user_bank) {
                    writeUserReg(r, v);
                } else {
                    regs[r] = v;
                }
            } else {
                const v = if (r == 15)
                    orig_pc +% 12
                else if (user_bank)
                    readUserReg(r)
                else if (r == rn and wb and !rn_is_lowest)
                    final_base
                else if (r == rn)
                    base
                else
                    regs[r];
                write32(addr, v);
            }
            addr +%= 4;
        }
        // Apply base writeback BEFORE restoring CPSR from SPSR so pre-switch mode's Rn (e.g. sp_irq) is updated.
        if (wb and !(is_load and (rlist & rn_bit) != 0)) {
            regs[rn] = final_base;
        }
        if (wrote_pc) {
            if (s_bit) restoreCpsrFromSpsr();
            writePcAligned(loaded_pc);
        } else {
            regs[15] = next_pc;
        }
        return 2 + count;
    }

    last_error = ERR_INVALID_INSTRUCTION;
    regs[15] = next_pc;
    return 1;
}

// ---------- Thumb Execution ----------

fn execThumb(instr: u16) u32 {
    const orig_pc = regs[15];
    const next_pc = orig_pc +% 2;
    const old_carry = (cpsr & FLAG_C) != 0;
    const cin: u32 = if (old_carry) 1 else 0;

    // Format 1: Move shifted register
    if ((instr & 0xF800) < 0x1800) {
        const op = (instr >> 11) & 3;
        const off = (instr >> 6) & 0x1F;
        const rs = (instr >> 3) & 7;
        const rd = instr & 7;
        const sr = barrelShift(regs[rs], op, off, false, old_carry);
        regs[rd] = sr.val;
        setNZ(sr.val);
        setFlag(FLAG_C, sr.carry);
        regs[15] = next_pc;
        return 1;
    }

    // Format 2: Add/subtract
    if ((instr & 0xF800) == 0x1800) {
        const is_imm = (instr & 0x0400) != 0;
        const is_sub = (instr & 0x0200) != 0;
        const rn_or_imm = (instr >> 6) & 7;
        const rs = (instr >> 3) & 7;
        const rd = instr & 7;
        const op2 = if (is_imm) rn_or_imm else regs[rn_or_imm];
        regs[rd] = if (is_sub) subWithFlags(regs[rs], op2, true) else addWithFlags(regs[rs], op2, true);
        regs[15] = next_pc;
        return 1;
    }

    // Format 3: Move/compare/add/subtract immediate
    if ((instr & 0xE000) == 0x2000) {
        const op = (instr >> 11) & 3;
        const rd = (instr >> 8) & 7;
        const imm = instr & 0xFF;
        switch (op) {
            0 => {
                regs[rd] = imm;
                setNZ(imm);
            },
            1 => _ = subWithFlags(regs[rd], imm, true),
            2 => regs[rd] = addWithFlags(regs[rd], imm, true),
            else => regs[rd] = subWithFlags(regs[rd], imm, true),
        }
        regs[15] = next_pc;
        return 1;
    }

    // Format 4: ALU operations
    if ((instr & 0xFC00) == 0x4000) {
        const op = (instr >> 6) & 0xF;
        const rs = (instr >> 3) & 7;
        const rd = instr & 7;
        const a = regs[rd];
        const b = regs[rs];
        switch (op) {
            0 => {
                regs[rd] = a & b;
                setNZ(regs[rd]);
            },
            1 => {
                regs[rd] = a ^ b;
                setNZ(regs[rd]);
            },
            2 => {
                const sr = barrelShift(a, 0, b & 0xFF, true, old_carry);
                regs[rd] = sr.val;
                setNZ(sr.val);
                setFlag(FLAG_C, sr.carry);
            },
            3 => {
                const sr = barrelShift(a, 1, b & 0xFF, true, old_carry);
                regs[rd] = sr.val;
                setNZ(sr.val);
                setFlag(FLAG_C, sr.carry);
            },
            4 => {
                const sr = barrelShift(a, 2, b & 0xFF, true, old_carry);
                regs[rd] = sr.val;
                setNZ(sr.val);
                setFlag(FLAG_C, sr.carry);
            },
            5 => regs[rd] = adcWithFlags(a, b, cin, true),
            6 => regs[rd] = sbcWithFlags(a, b, cin, true),
            7 => {
                const sr = barrelShift(a, 3, b & 0xFF, true, old_carry);
                regs[rd] = sr.val;
                setNZ(sr.val);
                setFlag(FLAG_C, sr.carry);
            },
            8 => setNZ(a & b),
            9 => regs[rd] = subWithFlags(0, b, true),
            10 => _ = subWithFlags(a, b, true),
            11 => _ = addWithFlags(a, b, true),
            12 => {
                regs[rd] = a | b;
                setNZ(regs[rd]);
            },
            13 => {
                regs[rd] = a *% b;
                setNZ(regs[rd]);
            },
            14 => {
                regs[rd] = a & ~b;
                setNZ(regs[rd]);
            },
            else => {
                regs[rd] = ~b;
                setNZ(regs[rd]);
            },
        }
        regs[15] = next_pc;
        return 1;
    }

    // Format 5: Hi register operations / branch exchange
    if ((instr & 0xFC00) == 0x4400) {
        const op = (instr >> 8) & 3;
        const h1 = (instr >> 7) & 1;
        const h2 = (instr >> 6) & 1;
        const rs = ((instr >> 3) & 7) | (h2 << 3);
        const rd = (instr & 7) | (h1 << 3);
        const rv = readReg(rs);
        switch (op) {
            0 => {
                const res = readReg(rd) +% rv;
                if (rd == 15) {
                    regs[15] = res & ~@as(u32, 1);
                    return 3;
                }
                regs[rd] = res;
            },
            1 => _ = subWithFlags(readReg(rd), rv, true),
            2 => {
                if (rd == 15) {
                    regs[15] = rv & ~@as(u32, 1);
                    return 3;
                }
                regs[rd] = rv;
            },
            else => { // BX (H1=1 is ARMv5 BLX Rm, undefined on ARMv4T)
                if (h1 != 0) {
                    last_error = ERR_INVALID_INSTRUCTION;
                    regs[15] = next_pc;
                    return 1;
                }
                if ((rv & 1) != 0) {
                    cpsr |= FLAG_T;
                    regs[15] = rv & ~@as(u32, 1);
                } else {
                    cpsr &= ~FLAG_T;
                    regs[15] = rv & ~@as(u32, 3);
                }
                return 3;
            },
        }
        regs[15] = next_pc;
        return 1;
    }

    // Format 6: PC-relative load
    if ((instr & 0xF800) == 0x4800) {
        const rd = (instr >> 8) & 7;
        const imm = @as(u32, instr & 0xFF) * 4;
        const addr = ((orig_pc +% 4) & ~@as(u32, 3)) +% imm;
        regs[rd] = read32Raw(addr);
        regs[15] = next_pc;
        return 3;
    }

    // Format 7 & 8: Load/store with register offset & sign-extended byte/halfword
    if ((instr & 0xF000) == 0x5000) {
        const ro = (instr >> 6) & 7;
        const rb = (instr >> 3) & 7;
        const rd = instr & 7;
        const addr = regs[rb] +% regs[ro];
        if ((instr & 0x0200) == 0) {
            const is_load = (instr & 0x0800) != 0;
            const is_byte = (instr & 0x0400) != 0;
            if (is_load) {
                regs[rd] = if (is_byte) read8(addr) else read32(addr);
            } else {
                if (is_byte) write8(addr, @truncate(regs[rd])) else write32(addr, regs[rd]);
            }
        } else {
            const hs = (instr >> 10) & 3;
            switch (hs) {
                0 => write16(addr, @truncate(regs[rd])), // STRH
                1 => regs[rd] = @bitCast(@as(i32, @as(i8, @bitCast(read8(addr))))), // LDSB
                2 => regs[rd] = read16Rot(addr), // LDRH
                else => { // LDSH
                    if ((addr & 1) != 0) {
                        regs[rd] = @bitCast(@as(i32, @as(i8, @bitCast(read8(addr)))));
                    } else {
                        regs[rd] = @bitCast(@as(i32, @as(i16, @bitCast(read16Raw(addr)))));
                    }
                },
            }
        }
        regs[15] = next_pc;
        return 3;
    }

    // Format 9: Load/store with immediate offset
    if ((instr & 0xE000) == 0x6000) {
        const is_byte = (instr & 0x1000) != 0;
        const is_load = (instr & 0x0800) != 0;
        const off: u32 = (instr >> 6) & 0x1F;
        const rb = (instr >> 3) & 7;
        const rd = instr & 7;
        const addr = regs[rb] +% (if (is_byte) off else off * 4);
        if (is_load) {
            regs[rd] = if (is_byte) read8(addr) else read32(addr);
        } else {
            if (is_byte) write8(addr, @truncate(regs[rd])) else write32(addr, regs[rd]);
        }
        regs[15] = next_pc;
        return 3;
    }

    // Format 10: Load/store halfword with immediate offset
    if ((instr & 0xF000) == 0x8000) {
        const is_load = (instr & 0x0800) != 0;
        const off: u32 = ((instr >> 6) & 0x1F) * 2;
        const rb = (instr >> 3) & 7;
        const rd = instr & 7;
        const addr = regs[rb] +% off;
        if (is_load) {
            regs[rd] = read16Rot(addr);
        } else {
            write16(addr, @truncate(regs[rd]));
        }
        regs[15] = next_pc;
        return 3;
    }

    // Format 11: SP-relative load/store
    if ((instr & 0xF000) == 0x9000) {
        const is_load = (instr & 0x0800) != 0;
        const rd = (instr >> 8) & 7;
        const off: u32 = @as(u32, instr & 0xFF) * 4;
        const addr = regs[13] +% off;
        if (is_load) regs[rd] = read32(addr) else write32(addr, regs[rd]);
        regs[15] = next_pc;
        return 3;
    }

    // Format 12: Load address (ADD Rd, PC/SP, #imm)
    if ((instr & 0xF000) == 0xA000) {
        const use_sp = (instr & 0x0800) != 0;
        const rd = (instr >> 8) & 7;
        const off: u32 = @as(u32, instr & 0xFF) * 4;
        const base = if (use_sp) regs[13] else ((orig_pc +% 4) & ~@as(u32, 3));
        regs[rd] = base +% off;
        regs[15] = next_pc;
        return 1;
    }

    // Format 13: Add offset to stack pointer
    if ((instr & 0xFF00) == 0xB000) {
        const off: u32 = @as(u32, instr & 0x7F) * 4;
        if ((instr & 0x0080) != 0) regs[13] -%= off else regs[13] +%= off;
        regs[15] = next_pc;
        return 1;
    }

    // Format 14: Push/pop registers
    if ((instr & 0xF600) == 0xB400) {
        const is_pop = (instr & 0x0800) != 0;
        const pclr = (instr & 0x0100) != 0;
        const rlist = instr & 0xFF;
        if (!is_pop) {
            const count: u32 = @popCount(rlist) + (if (pclr) @as(u32, 1) else @as(u32, 0));
            regs[13] -%= count * 4;
            var addr = regs[13];
            var r: u32 = 0;
            while (r < 8) : (r += 1) {
                if ((rlist & (@as(u32, 1) << @intCast(r))) != 0) {
                    write32(addr, regs[r]);
                    addr +%= 4;
                }
            }
            if (pclr) write32(addr, regs[14]);
            regs[15] = next_pc;
            return 2 + count;
        } else {
            var addr = regs[13];
            var count: u32 = 0;
            var r: u32 = 0;
            while (r < 8) : (r += 1) {
                if ((rlist & (@as(u32, 1) << @intCast(r))) != 0) {
                    regs[r] = read32Raw(addr);
                    addr +%= 4;
                    count += 1;
                }
            }
            if (pclr) {
                const target = read32Raw(addr);
                addr +%= 4;
                regs[13] = addr;
                regs[15] = target & ~@as(u32, 1);
                return 3 + count;
            }
            regs[13] = addr;
            regs[15] = next_pc;
            return 2 + count;
        }
    }

    // Format 15: Multiple load/store
    if ((instr & 0xF000) == 0xC000) {
        const is_load = (instr & 0x0800) != 0;
        const rb = (instr >> 8) & 7;
        const rlist = instr & 0xFF;
        var addr = regs[rb];
        var count: u32 = 0;
        var r: u32 = 0;
        while (r < 8) : (r += 1) {
            if ((rlist & (@as(u32, 1) << @intCast(r))) == 0) continue;
            if (is_load) regs[r] = read32Raw(addr) else write32(addr, regs[r]);
            addr +%= 4;
            count += 1;
        }
        if (!(is_load and (rlist & (@as(u32, 1) << @intCast(rb))) != 0)) {
            regs[rb] = addr;
        }
        regs[15] = next_pc;
        return 2 + count;
    }

    // Format 17: SWI
    if ((instr & 0xFF00) == 0xDF00) {
        regs[15] = next_pc;
        return hleSwi(instr & 0xFF);
    }

    // Format 16: Conditional branch (exclude cond == 0xE UDF 0xDE00..0xDEFF; 0xF is SWI above)
    if ((instr & 0xF000) == 0xD000 and ((instr >> 8) & 0xF) < 0xE) {
        const cond = (instr >> 8) & 0xF;
        if (checkCond(cond)) {
            const off: i32 = @as(i32, @as(i8, @bitCast(@as(u8, @truncate(instr))))) << 1;
            regs[15] = (orig_pc +% 4 +% @as(u32, @bitCast(off))) & ~@as(u32, 1);
            return 3;
        }
        regs[15] = next_pc;
        return 1;
    }

    // Format 18: Unconditional branch
    if ((instr & 0xF800) == 0xE000) {
        var off: i32 = @bitCast(@as(u32, instr & 0x7FF) << 21);
        off >>= 20;
        regs[15] = (orig_pc +% 4 +% @as(u32, @bitCast(off))) & ~@as(u32, 1);
        return 3;
    }

    // Format 19: Long branch with link (two-instruction BL)
    if ((instr & 0xF000) == 0xF000) {
        const high = (instr & 0x0800) == 0;
        if (high) {
            var off: i32 = @bitCast(@as(u32, instr & 0x7FF) << 21);
            off >>= 9; // sign-extend 11-bit and shift left 12
            regs[14] = (orig_pc +% 4) +% @as(u32, @bitCast(off));
            regs[15] = next_pc;
            return 1;
        } else {
            const target = (regs[14] +% (@as(u32, instr & 0x7FF) << 1)) & ~@as(u32, 1);
            regs[14] = next_pc | 1;
            regs[15] = target;
            return 3;
        }
    }

    last_error = ERR_INVALID_INSTRUCTION;
    regs[15] = next_pc;
    return 1;
}

// ---------- State Serialization ----------

fn saveStateInternal() u32 {
    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    putLe32(&state_buf, 0, STATE_MAGIC);
    putLe32(&state_buf, 4, STATE_VERSION);
    putLe32(&state_buf, 8, rom_len);
    putLe32(&state_buf, 12, cpsr);
    var i: usize = 0;
    while (i < 16) : (i += 1) {
        putLe32(&state_buf, 16 + i * 4, regs[i]);
    }
    putLe32(&state_buf, 80, sp_usr);
    putLe32(&state_buf, 84, lr_usr);
    putLe32(&state_buf, 88, sp_irq);
    putLe32(&state_buf, 92, lr_irq);
    putLe32(&state_buf, 96, spsr_irq);
    putLe32(&state_buf, 100, sp_svc);
    putLe32(&state_buf, 104, lr_svc);
    putLe32(&state_buf, 108, spsr_svc);
    putLe32(&state_buf, 112, vcount);
    putLe32(&state_buf, 116, line_cycles);
    putLe32(&state_buf, 120, frame_count);
    putLe32(&state_buf, 124, @truncate(total_cycles));
    putLe32(&state_buf, 128, @truncate(total_cycles >> 32));
    putLe32(&state_buf, 132, fuel_used);
    putLe32(&state_buf, 136, budget_misses);
    putLe32(&state_buf, 140, last_error);
    putLe16(&state_buf, 144, key_state_active_low);
    putLe16(&state_buf, 146, irq_wait_mask);
    state_buf[148] = if (halted) 1 else 0;
    state_buf[149] = if (waiting_irq) 1 else 0;
    state_buf[150] = if (irq_wait_halt_only) 1 else 0;
    state_buf[151] = if (hblank_irq_fired) 1 else 0;
    state_buf[152] = if (rendered_this_frame) 1 else 0;
    state_buf[153] = if (resume_irq_wait) 1 else 0;
    putLe32(&state_buf, 156, irq_hle_depth);
    var ch: usize = 0;
    while (ch < 4) : (ch += 1) {
        putLe32(&state_buf, 160 + ch * 12, dma_sad[ch]);
        putLe32(&state_buf, 164 + ch * 12, dma_dad[ch]);
        putLe16(&state_buf, 168 + ch * 12, dma_cnt_l[ch]);
        putLe16(&state_buf, 170 + ch * 12, dma_cnt_h[ch]);
    }
    putLe32(&state_buf, 208, sp_fiq);
    putLe32(&state_buf, 212, lr_fiq);
    putLe32(&state_buf, 216, spsr_fiq);
    putLe32(&state_buf, 220, sp_abt);
    putLe32(&state_buf, 224, lr_abt);
    putLe32(&state_buf, 228, spsr_abt);
    putLe32(&state_buf, 232, sp_und);
    putLe32(&state_buf, 236, lr_und);
    putLe32(&state_buf, 240, spsr_und);
    var bi: usize = 0;
    while (bi < 5) : (bi += 1) {
        putLe32(&state_buf, 244 + bi * 4, fiq_r8_12[bi]);
        putLe32(&state_buf, 264 + bi * 4, usr_r8_12[bi]);
    }
    putLe32(&state_buf, 284, @bitCast(bg2x_int));
    putLe32(&state_buf, 288, @bitCast(bg2y_int));
    putLe32(&state_buf, 292, @bitCast(bg3x_int));
    putLe32(&state_buf, 296, @bitCast(bg3y_int));

    var off: usize = STATE_HEADER_LEN;
    @memcpy(state_buf[off .. off + EWRAM_LEN], &ewram);
    off += EWRAM_LEN;
    @memcpy(state_buf[off .. off + IWRAM_LEN], &iwram);
    off += IWRAM_LEN;
    @memcpy(state_buf[off .. off + IO_LEN], &io_regs);
    off += IO_LEN;
    @memcpy(state_buf[off .. off + PAL_LEN], &pal_ram);
    off += PAL_LEN;
    @memcpy(state_buf[off .. off + VRAM_LEN], &vram);
    off += VRAM_LEN;
    @memcpy(state_buf[off .. off + OAM_LEN], &oam);
    off += OAM_LEN;
    const apu_bytes: *const [APU_RAW_LEN]u8 = @ptrCast(&apu);
    @memcpy(state_buf[off .. off + APU_RAW_LEN], apu_bytes);
    off += APU_STATE_LEN;
    @memcpy(state_buf[off .. off + SRAM_LEN], &sram);
    return STATE_LEN;
}

// ---------- ROM Validation ----------

fn validateRomHeader(len: u32) u32 {
    if (len < 0xC0) return ERR_TRUNCATED_ROM;
    if (len > ROM_CAP) return ERR_ROM_TOO_LARGE;
    if (rom_buf[0xB2] != 0x96) return ERR_BAD_FIXED_BYTE;

    var chk: u8 = 0;
    var i: usize = 0xA0;
    while (i <= 0xBC) : (i += 1) {
        chk -%= rom_buf[i];
    }
    chk -%= 0x19;
    if (chk != rom_buf[0xBD]) return ERR_BAD_HEADER_CHECKSUM;

    const entry = le32(&rom_buf, 0);
    if ((entry & 0xFF000000) != 0xEA000000) return ERR_INVALID_ENTRY_BRANCH;

    var off: i32 = @bitCast(entry << 8);
    off >>= 6;
    const target: u32 = (ROM_BASE +% 8) +% @as(u32, @bitCast(off));
    if (target < ROM_BASE) return ERR_ENTRY_OUT_OF_BOUNDS;
    const rel = target - ROM_BASE;
    if (rel >= len or (len - rel) < 4) return ERR_ENTRY_OUT_OF_BOUNDS;
    return ERR_OK;
}

// ---------- Exported ABI ----------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn gba_reset() void {
    @memset(&ewram, 0);
    @memset(&iwram, 0);
    @memset(&io_regs, 0);
    @memset(&pal_ram, 0);
    @memset(&vram, 0);
    @memset(&oam, 0);
    @memset(&sram, 0);
    @memset(&fb_rgba, 0);
    @memset(&regs, 0);
    @memset(&fiq_r8_12, 0);
    @memset(&usr_r8_12, 0);
    @memset(&dma_sad, 0);
    @memset(&dma_dad, 0);
    @memset(&dma_cnt_l, 0);
    @memset(&dma_cnt_h, 0);
    dma_in_progress = false;

    // Authentic post-boot HLE state (System mode, zero proprietary BIOS bytes).
    cpsr = MODE_SYS;
    sp_usr = 0x03007F00;
    lr_usr = 0;
    sp_irq = 0x03007FA0;
    lr_irq = 0;
    spsr_irq = MODE_SYS;
    sp_svc = 0x03007FE0;
    lr_svc = 0;
    spsr_svc = MODE_SYS;
    sp_fiq = 0x03007F00;
    lr_fiq = 0;
    spsr_fiq = MODE_SYS;
    sp_abt = 0x03007F00;
    lr_abt = 0;
    spsr_abt = MODE_SYS;
    sp_und = 0x03007F00;
    lr_und = 0;
    spsr_und = MODE_SYS;
    regs[13] = sp_usr;
    regs[14] = 0;
    regs[15] = ROM_BASE;

    // Post-boot IO defaults: DISPCNT forced blank (0x0080), identity affine matrices, KEYINPUT active-low (0x03FF).
    putLe16(&io_regs, IO_DISPCNT, 0x0080);
    putLe16(&io_regs, IO_BG2PA, 0x0100);
    putLe16(&io_regs, IO_BG2PA + 6, 0x0100);
    putLe16(&io_regs, IO_BG3PA, 0x0100);
    putLe16(&io_regs, IO_BG3PA + 6, 0x0100);
    bg2x_int = 0;
    bg2y_int = 0;
    bg3x_int = 0;
    bg3y_int = 0;
    key_state_active_low = 0x03FF;
    putLe16(&io_regs, IO_KEYINPUT, 0x03FF);

    halted = false;
    waiting_irq = false;
    resume_irq_wait = false;
    irq_wait_halt_only = false;
    irq_wait_mask = 0;
    irq_hle_depth = 0;
    hblank_irq_fired = false;
    rendered_this_frame = false;
    vcount = 0;
    line_cycles = 0;
    frame_count = 0;
    total_cycles = 0;
    fuel_used = 0;
    budget_misses = 0;
    frame_dirty = false;
    last_error = ERR_OK;
    apuReset();
}

export fn gba_load_rom(len: u32) i32 {
    const err = validateRomHeader(len);
    if (err != ERR_OK) {
        last_error = err;
        return -@as(i32, @intCast(err));
    }
    rom_len = len;
    rom_loaded = true;
    gba_reset();
    return 0;
}

export fn gba_step_instruction() i32 {
    if (!rom_loaded or halted) return 0;

    // HLE IRQ return trampoline?
    if (regs[15] == HLE_IRQ_RETURN_ADDR and irq_hle_depth > 0 and !isThumb() and currentMode() == MODE_IRQ) {
        regs[0] = read32Raw(regs[13] +% 0);
        regs[1] = read32Raw(regs[13] +% 4);
        regs[2] = read32Raw(regs[13] +% 8);
        regs[3] = read32Raw(regs[13] +% 12);
        regs[12] = read32Raw(regs[13] +% 16);
        const saved_lr = read32Raw(regs[13] +% 20);
        regs[13] +%= 24;
        restoreCpsrFromSpsr();
        if (isThumb()) {
            regs[15] = (saved_lr -% 4) & ~@as(u32, 1);
        } else {
            regs[15] = (saved_lr -% 4) & ~@as(u32, 3);
        }
        irq_hle_depth -= 1;
        advanceCycles(4);
        fuel_used +%= 1;
        if (resume_irq_wait and irq_hle_depth == 0) {
            resume_irq_wait = false;
            const chk = read16Raw(BIOS_INTR_CHECK_ADDR);
            if ((chk & irq_wait_mask) != 0) {
                write16(BIOS_INTR_CHECK_ADDR, chk & ~irq_wait_mask);
                waiting_irq = false;
            } else {
                waiting_irq = true;
            }
        }
        return 1;
    }

    checkIrqWakeAndDispatch();
    if (waiting_irq) {
        // Advance one step toward the next scanline event so single-step progresses deterministically.
        const to_hblank = if (line_cycles < CYCLES_PER_HBLANK) CYCLES_PER_HBLANK - line_cycles else CYCLES_PER_LINE - line_cycles;
        advanceCycles(@max(to_hblank, 1));
        checkIrqWakeAndDispatch();
        fuel_used +%= 1;
        return 1;
    }

    const cyc = if (isThumb())
        execThumb(read16Raw(regs[15]))
    else
        execArm(read32Raw(regs[15]));

    advanceCycles(cyc);
    fuel_used +%= 1;
    return 1;
}

export fn gba_run_frame(max_fuel_in: u32) i32 {
    if (!rom_loaded or halted) return 0;
    const MAX_ALLOWED_FUEL: u32 = 2_000_000;
    if (max_fuel_in == 0) {
        fuel_used = 0;
        budget_misses +%= 1;
        last_error = ERR_FUEL_EXHAUSTED;
        return 0;
    }
    const max_fuel: u32 = @min(max_fuel_in, MAX_ALLOWED_FUEL);
    const start_cycles = total_cycles;
    fuel_used = 0;
    frame_dirty = false;
    rendered_this_frame = false;
    last_error = ERR_OK;
    audio_write_idx = 0;

    while ((total_cycles -% start_cycles) < CYCLES_PER_FRAME) {
        if (fuel_used >= max_fuel) {
            budget_misses +%= 1;
            last_error = ERR_FUEL_EXHAUSTED;
            if (!rendered_this_frame) renderFrame();
            return 0;
        }
        if (waiting_irq) {
            checkIrqWakeAndDispatch();
            if (waiting_irq) {
                const elapsed_cycles: u64 = total_cycles -% start_cycles;
                const remaining_frame: u32 = @intCast(CYCLES_PER_FRAME - elapsed_cycles);
                const to_next_ev: u32 = if (line_cycles < CYCLES_PER_HBLANK)
                    CYCLES_PER_HBLANK - line_cycles
                else
                    CYCLES_PER_LINE - line_cycles;
                const jump = @min(@max(to_next_ev, 1), remaining_frame);
                advanceCycles(jump);
                checkIrqWakeAndDispatch();
                fuel_used +%= 1;
                continue;
            }
        }
        _ = gba_step_instruction();
    }

    if (!rendered_this_frame) renderFrame();
    while (audio_write_idx < AUDIO_FRAMES_PER_FRAME) {
        gbaEmitSample();
    }
    audio_len = AUDIO_FRAMES_PER_FRAME;
    frame_count +%= 1;
    return 1;
}

export fn gba_set_input(active_high_mask: u32) void {
    key_state_active_low = @truncate((~active_high_mask) & 0x03FF);
    putLe16(&io_regs, IO_KEYINPUT, key_state_active_low);
}

export fn gba_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba);
}

export fn gba_get_fb_len() u32 {
    return FB_LEN;
}

export fn gba_get_sram_ptr() u32 {
    return @intFromPtr(&sram);
}

export fn gba_get_sram_len() u32 {
    return SRAM_LEN;
}

export fn gba_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}

export fn gba_get_rom_cap() u32 {
    return ROM_CAP;
}

export fn gba_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}

export fn gba_get_state_len() u32 {
    return STATE_LEN;
}

export fn gba_save_state() u32 {
    return saveStateInternal();
}

export fn gba_load_state(len: u32) i32 {
    if (!rom_loaded or rom_len == 0 or len != STATE_LEN) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    if (le32(&state_buf, 0) != STATE_MAGIC or le32(&state_buf, 4) != STATE_VERSION) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const next_rom_len = le32(&state_buf, 8);
    if (next_rom_len == 0 or next_rom_len != rom_len) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const next_cpsr = le32(&state_buf, 12);
    if (!isValidArmMode(next_cpsr & MODE_MASK)) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const next_spsr_irq = le32(&state_buf, 96);
    const next_spsr_svc = le32(&state_buf, 108);
    const next_spsr_fiq = le32(&state_buf, 216);
    const next_spsr_abt = le32(&state_buf, 228);
    const next_spsr_und = le32(&state_buf, 240);
    if (!isValidArmMode(next_spsr_irq & MODE_MASK) or
        !isValidArmMode(next_spsr_svc & MODE_MASK) or
        !isValidArmMode(next_spsr_fiq & MODE_MASK) or
        !isValidArmMode(next_spsr_abt & MODE_MASK) or
        !isValidArmMode(next_spsr_und & MODE_MASK))
    {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const next_vcount = le32(&state_buf, 112);
    const next_line_cycles = le32(&state_buf, 116);
    if (next_vcount >= LINES_TOTAL or next_line_cycles >= CYCLES_PER_LINE) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const next_last_error = le32(&state_buf, 140);
    if (next_last_error > ERR_INVALID_INSTRUCTION) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const next_key_state = le16(&state_buf, 144);
    if (next_key_state > 0x03FF) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    var fi: usize = 148;
    while (fi <= 153) : (fi += 1) {
        if (state_buf[fi] > 1) {
            return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
        }
    }
    const next_irq_hle_depth = le32(&state_buf, 156);
    if (next_irq_hle_depth > 16) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    const next_pc = le32(&state_buf, 16 + 15 * 4);
    if (!isValidStatePc(next_pc, (next_cpsr & FLAG_T) != 0, next_cpsr & MODE_MASK, next_irq_hle_depth)) {
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    // Atomic restore after all header invariants succeed.
    cpsr = next_cpsr;
    var i: usize = 0;
    while (i < 16) : (i += 1) {
        regs[i] = le32(&state_buf, 16 + i * 4);
    }
    sp_usr = le32(&state_buf, 80);
    lr_usr = le32(&state_buf, 84);
    sp_irq = le32(&state_buf, 88);
    lr_irq = le32(&state_buf, 92);
    spsr_irq = next_spsr_irq;
    sp_svc = le32(&state_buf, 100);
    lr_svc = le32(&state_buf, 104);
    spsr_svc = next_spsr_svc;
    vcount = next_vcount;
    line_cycles = next_line_cycles;
    frame_count = le32(&state_buf, 120);
    total_cycles = @as(u64, le32(&state_buf, 124)) | (@as(u64, le32(&state_buf, 128)) << 32);
    fuel_used = le32(&state_buf, 132);
    budget_misses = le32(&state_buf, 136);
    last_error = next_last_error;
    key_state_active_low = next_key_state;
    irq_wait_mask = le16(&state_buf, 146);
    halted = state_buf[148] != 0;
    waiting_irq = state_buf[149] != 0;
    irq_wait_halt_only = state_buf[150] != 0;
    hblank_irq_fired = state_buf[151] != 0;
    rendered_this_frame = state_buf[152] != 0;
    resume_irq_wait = state_buf[153] != 0;
    irq_hle_depth = next_irq_hle_depth;
    var ch: usize = 0;
    while (ch < 4) : (ch += 1) {
        dma_sad[ch] = le32(&state_buf, 160 + ch * 12);
        dma_dad[ch] = le32(&state_buf, 164 + ch * 12);
        dma_cnt_l[ch] = le16(&state_buf, 168 + ch * 12);
        dma_cnt_h[ch] = le16(&state_buf, 170 + ch * 12);
    }
    sp_fiq = le32(&state_buf, 208);
    lr_fiq = le32(&state_buf, 212);
    spsr_fiq = next_spsr_fiq;
    sp_abt = le32(&state_buf, 220);
    lr_abt = le32(&state_buf, 224);
    spsr_abt = next_spsr_abt;
    sp_und = le32(&state_buf, 232);
    lr_und = le32(&state_buf, 236);
    spsr_und = next_spsr_und;
    var bi: usize = 0;
    while (bi < 5) : (bi += 1) {
        fiq_r8_12[bi] = le32(&state_buf, 244 + bi * 4);
        usr_r8_12[bi] = le32(&state_buf, 264 + bi * 4);
    }
    bg2x_int = @bitCast(le32(&state_buf, 284));
    bg2y_int = @bitCast(le32(&state_buf, 288));
    bg3x_int = @bitCast(le32(&state_buf, 292));
    bg3y_int = @bitCast(le32(&state_buf, 296));

    var off: usize = STATE_HEADER_LEN;
    @memcpy(&ewram, state_buf[off .. off + EWRAM_LEN]);
    off += EWRAM_LEN;
    @memcpy(&iwram, state_buf[off .. off + IWRAM_LEN]);
    off += IWRAM_LEN;
    @memcpy(&io_regs, state_buf[off .. off + IO_LEN]);
    off += IO_LEN;
    @memcpy(&pal_ram, state_buf[off .. off + PAL_LEN]);
    off += PAL_LEN;
    @memcpy(&vram, state_buf[off .. off + VRAM_LEN]);
    off += VRAM_LEN;
    @memcpy(&oam, state_buf[off .. off + OAM_LEN]);
    off += OAM_LEN;
    const apu_dst: *[APU_RAW_LEN]u8 = @ptrCast(&apu);
    @memcpy(apu_dst, state_buf[off .. off + APU_RAW_LEN]);
    off += APU_STATE_LEN;
    @memcpy(&sram, state_buf[off .. off + SRAM_LEN]);
    audio_len = 0;
    audio_write_idx = 0;

    renderFrame();
    frame_dirty = true;
    return 0;
}

export fn gba_get_pc() u32 {
    return regs[15];
}

export fn gba_get_cpsr() u32 {
    return cpsr;
}

export fn gba_get_reg(idx: u32) u32 {
    return regs[idx & 15];
}

export fn gba_get_cycles() u32 {
    return @truncate(total_cycles);
}

export fn gba_get_cycles_hi() u32 {
    return @truncate(total_cycles >> 32);
}

export fn gba_get_frame_count() u32 {
    return frame_count;
}

export fn gba_get_vcount() u32 {
    return vcount;
}

export fn gba_get_halted() u32 {
    return if (halted) 1 else 0;
}

export fn gba_get_last_error() u32 {
    return last_error;
}

export fn gba_get_fuel_used() u32 {
    return fuel_used;
}

export fn gba_get_budget_misses() u32 {
    return budget_misses;
}

export fn gba_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}

export fn gba_get_ewram_ptr() u32 {
    return @intFromPtr(&ewram);
}

export fn gba_get_ewram_len() u32 {
    return EWRAM_LEN;
}

export fn gba_get_iwram_ptr() u32 {
    return @intFromPtr(&iwram);
}

export fn gba_get_iwram_len() u32 {
    return IWRAM_LEN;
}

export fn gba_read_byte(addr: u32) u32 {
    if (!rom_loaded) return 0;
    return read8(addr);
}
export fn gba_get_audio_ptr() u32 {
    return @intCast(@intFromPtr(&audio_pcm[0]));
}
export fn gba_get_audio_len() u32 {
    return audio_len;
}
export fn gba_get_audio_sample_rate() u32 {
    return AUDIO_SAMPLE_RATE;
}

