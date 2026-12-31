// Clean-room Nintendo 64 (MIPS R4300i Big-Endian) homebrew VM core (Zig 0.16.0).
// Targets wasm32-freestanding with ZERO imports, zero heap allocation, and
// bounded linear memory (<= 16 MiB).
//
// Firmware-free HLE boot: copies .z64 payload directly to RDRAM at header entry_pc
// with zero proprietary Nintendo IPL3 / CIC-NUS-6102 bytes.
//
// Hardware implemented:
// - MIPS R4300i big-endian 32-bit integer ISA (32 GPRs with R0=0, HI, LO, PC,
//   1-instruction branch delay slot, CP0 Count/Status/Cause/EPC)
// - 4 MiB RDRAM (KUSEG/KSEG0/KSEG1 mirrored)
// - Video Interface (VI) MMIO at 0xA4400000 (VI_CTRL, VI_ORIGIN, VI_WIDTH, VI_CURRENT)
//   rendering 320x240 RGBA5551 (mode 2) or RGBA8888 (mode 3) from RDRAM into RGBA8888 output
// - Serial Interface (SI) MMIO at 0xA4800000 + 64-byte PIF RAM at 0xBFC007C0
//   exposing Controller 1 16-bit button mask (both direct PIF read and SI Joybus DMA)
// - Atomic binary save/load state (magic "N641", version 1)

pub const FB_WIDTH: u32 = 320;
pub const FB_HEIGHT: u32 = 240;
pub const FB_LEN: usize = @as(usize, FB_WIDTH) * @as(usize, FB_HEIGHT) * 4; // 307,200
pub const RDRAM_SIZE: usize = 4 * 1024 * 1024; // 4 MiB
pub const RDRAM_MASK: u32 = 0x003F_FFFF;
pub const ROM_CAP: usize = 1024 * 1024; // 1 MiB
pub const MIN_ROM_LEN: u32 = 4096;
pub const PIF_RAM_SIZE: usize = 64;

pub const CYCLES_PER_FRAME: u32 = 300_000;
pub const MAX_ALLOWED_FUEL: u32 = 1_000_000;

pub const AUDIO_SAMPLE_RATE: u32 = 44_100;
pub const AUDIO_FRAMES_PER_FRAME: usize = 735;
pub const AI_NTSC_CLOCK: u64 = 48_681_812;

pub const STATE_MAGIC: u32 = 0x4E36_3431; // "N641"
pub const STATE_VERSION: u32 = 1;
pub const STATE_HEADER_LEN: usize = 320;
pub const STATE_LEN: usize = STATE_HEADER_LEN + RDRAM_SIZE + PIF_RAM_SIZE;

// Error codes (returned negated from i32 exports, stored positive in last_error)
pub const ERR_NONE: u32 = 0;
pub const ERR_EMPTY_ROM: u32 = 1;
pub const ERR_TRUNCATED_ROM: u32 = 2;
pub const ERR_ROM_TOO_LARGE: u32 = 3;
pub const ERR_MISALIGNED_ROM: u32 = 4;
pub const ERR_UNSUPPORTED_BYTE_ORDER: u32 = 5;
pub const ERR_BAD_MAGIC: u32 = 6;
pub const ERR_INVALID_ENTRY_POINT: u32 = 7;
pub const ERR_BAD_STATE_HEADER: u32 = 8;
pub const ERR_FUEL_EXHAUSTED: u32 = 9;
pub const ERR_UNIMPLEMENTED_OPCODE: u32 = 10;
pub const ERR_NO_ROM_LOADED: u32 = 11;

// Static linear memory buffers (zero allocator)
var rom_buf: [ROM_CAP]u8 align(4) = [_]u8{0} ** ROM_CAP;
var rdram: [RDRAM_SIZE]u8 align(4) = [_]u8{0} ** RDRAM_SIZE;
var fb_rgba: [FB_LEN]u8 align(4) = [_]u8{0} ** FB_LEN;
var pif_ram: [PIF_RAM_SIZE]u8 align(4) = [_]u8{0} ** PIF_RAM_SIZE;
var audio_pcm: [AUDIO_FRAMES_PER_FRAME * 2]i16 align(4) = [_]i16{0} ** (AUDIO_FRAMES_PER_FRAME * 2);
var audio_frames_ready: u32 = 0;
var state_buf: [STATE_LEN]u8 align(4) = [_]u8{0} ** STATE_LEN;

// Core machine state
var rom_loaded: bool = false;
var loaded_rom_len: u32 = 0;
var entry_pc: u32 = 0x8000_0400;

// MIPS R4300i CPU state
var gpr: [32]u32 = [_]u32{0} ** 32;
var hi: u32 = 0;
var lo: u32 = 0;
var pc: u32 = 0x8000_0400;
var next_pc: u32 = 0x8000_0404;

// CP0 state
var cp0_count: u32 = 0;
var cp0_status: u32 = 0x3400_0000;
var cp0_cause: u32 = 0;
var cp0_epc: u32 = 0;

// VI MMIO state
var vi_ctrl: u32 = 0;
var vi_origin: u32 = 0;
var vi_width: u32 = FB_WIDTH;
var vi_v_intr: u32 = 0x200;
var vi_current: u32 = 0;
var vi_regs_extra: [10]u32 = [_]u32{0} ** 10;

// SI MMIO & Controller 1 state
var si_dram_addr: u32 = 0;
var input_mask: u32 = 0;

// AI (Audio Interface) MMIO & 2-entry DMA FIFO state
var ai_dram_addr: u32 = 0;
var ai_control: u32 = 0;
var ai_dacrate: u32 = 0;
var ai_bitrate: u32 = 0;
var ai_irq: u32 = 0;
var ai_fifo_addr: [2]u32 = [_]u32{ 0, 0 };
var ai_fifo_len: [2]u32 = [_]u32{ 0, 0 };
var ai_fifo_count: u32 = 0;
var ai_phase_fp: u32 = 0;
var ai_cur_l: i16 = 0;
var ai_cur_r: i16 = 0;
var ai_next_l: i16 = 0;
var ai_next_r: i16 = 0;
var ai_has_sample: bool = false;

// Execution counters & status
var total_cycles: u64 = 0;
var frame_cycles: u32 = 0;
var frame_count: u32 = 0;
var fuel_used: u32 = 0;
var budget_misses: u32 = 0;
var halted: bool = false;
var frame_dirty: bool = false;
var last_error: u32 = ERR_NONE;

// ---------- Endian Helpers ----------

inline fn readBe16Slice(buf: []const u8, off: usize) u16 {
    return (@as(u16, buf[off]) << 8) | @as(u16, buf[off + 1]);
}

inline fn readBe32Slice(buf: []const u8, off: usize) u32 {
    return (@as(u32, buf[off]) << 24) |
        (@as(u32, buf[off + 1]) << 16) |
        (@as(u32, buf[off + 2]) << 8) |
        @as(u32, buf[off + 3]);
}

inline fn writeBe16Slice(buf: []u8, off: usize, val: u16) void {
    buf[off] = @truncate(val >> 8);
    buf[off + 1] = @truncate(val);
}

inline fn writeBe32Slice(buf: []u8, off: usize, val: u32) void {
    buf[off] = @truncate(val >> 24);
    buf[off + 1] = @truncate(val >> 16);
    buf[off + 2] = @truncate(val >> 8);
    buf[off + 3] = @truncate(val);
}

inline fn writeLe32State(off: usize, val: u32) void {
    state_buf[off] = @truncate(val);
    state_buf[off + 1] = @truncate(val >> 8);
    state_buf[off + 2] = @truncate(val >> 16);
    state_buf[off + 3] = @truncate(val >> 24);
}

inline fn readLe32State(off: usize) u32 {
    return @as(u32, state_buf[off]) |
        (@as(u32, state_buf[off + 1]) << 8) |
        (@as(u32, state_buf[off + 2]) << 16) |
        (@as(u32, state_buf[off + 3]) << 24);
}

// ---------- PIF / SI Controller 1 HLE ----------

fn syncDirectPifInput() void {
    // Keep direct-read controller state fresh at PIF RAM offset 0..3:
    // bytes 0..1 = 16-bit big-endian button mask, bytes 2..3 = stick X/Y (0, 0).
    pif_ram[0] = @truncate((input_mask >> 8) & 0xFF);
    pif_ram[1] = @truncate(input_mask & 0xFF);
    pif_ram[2] = 0;
    pif_ram[3] = 0;
}

fn processPifJoybusCommands() void {
    // Clean-room HLE for standard N64 PIF Joybus channel 0 (Controller 1)
    // when command byte at pif_ram[63] has bit 0 set.
    if ((pif_ram[63] & 0x01) == 0) {
        syncDirectPifInput();
        return;
    }
    pif_ram[63] &= ~@as(u8, 0x01);

    var idx: usize = 0;
    var channel: u32 = 0;
    while (idx < 63 and channel < 4) {
        const tx = pif_ram[idx];
        if (tx == 0xFE) break; // End of commands
        if (tx == 0x00 or tx == 0xFF) {
            idx += 1;
            if (tx == 0x00) channel += 1;
            continue;
        }
        if (idx + 1 >= 63) break;
        const rx = pif_ram[idx + 1];
        const tx_len: usize = tx & 0x3F;
        const rx_len: usize = rx & 0x3F;
        const cmd_pos = idx + 2;
        const rx_pos = cmd_pos + tx_len;
        if (rx_pos + rx_len > 63) break;

        if (channel == 0 and tx_len >= 1) {
            const cmd = pif_ram[cmd_pos];
            if (cmd == 0x00 or cmd == 0xFF) {
                // Controller 1 status/reset: standard N64 controller = 0x05, 0x00, 0x01
                if (rx_len >= 3) {
                    pif_ram[rx_pos] = 0x05;
                    pif_ram[rx_pos + 1] = 0x00;
                    pif_ram[rx_pos + 2] = 0x01;
                }
            } else if (cmd == 0x01) {
                // Controller 1 button/stick poll: 2-byte button mask + X + Y
                if (rx_len >= 4) {
                    pif_ram[rx_pos] = @truncate((input_mask >> 8) & 0xFF);
                    pif_ram[rx_pos + 1] = @truncate(input_mask & 0xFF);
                    pif_ram[rx_pos + 2] = 0;
                    pif_ram[rx_pos + 3] = 0;
                }
            } else {
                pif_ram[idx + 1] |= 0x80; // No response
            }
        } else {
            // Channels 1..3 disconnected
            pif_ram[idx + 1] |= 0x80;
        }

        idx = rx_pos + rx_len;
        channel += 1;
    }
}

// ---------- Memory Bus (Big-Endian) ----------

inline fn virtToPhys(vaddr: u32) u32 {
    return vaddr & 0x1FFF_FFFF;
}

fn busRead8(vaddr: u32) u8 {
    const paddr = virtToPhys(vaddr);
    if (paddr < RDRAM_SIZE) {
        return rdram[paddr];
    }
    if (paddr >= 0x1FC0_07C0 and paddr < 0x1FC0_0800) {
        return pif_ram[paddr - 0x1FC0_07C0];
    }
    if (paddr >= 0x1000_0000 and paddr < 0x1000_0000 + loaded_rom_len) {
        return rom_buf[paddr - 0x1000_0000];
    }
    return 0;
}

fn busRead16(vaddr: u32) u16 {
    const paddr = virtToPhys(vaddr) & ~@as(u32, 1);
    if (paddr + 1 < RDRAM_SIZE) {
        return readBe16Slice(&rdram, paddr);
    }
    if (paddr >= 0x1FC0_07C0 and paddr + 1 < 0x1FC0_0800) {
        return readBe16Slice(&pif_ram, paddr - 0x1FC0_07C0);
    }
    if (paddr >= 0x1000_0000 and paddr + 1 < 0x1000_0000 + loaded_rom_len) {
        return readBe16Slice(&rom_buf, paddr - 0x1000_0000);
    }
    return 0;
}

fn busRead32(vaddr: u32) u32 {
    const paddr = virtToPhys(vaddr) & ~@as(u32, 3);
    if (paddr + 3 < RDRAM_SIZE) {
        return readBe32Slice(&rdram, paddr);
    }
    // VI MMIO: 0x04400000..0x04400037
    if (paddr >= 0x0440_0000 and paddr < 0x0440_0038) {
        return switch (paddr - 0x0440_0000) {
            0x00 => vi_ctrl,
            0x04 => vi_origin,
            0x08 => vi_width,
            0x0C => vi_v_intr,
            0x10 => vi_current,
            else => |off| blk: {
                const idx = (off - 0x14) >> 2;
                break :blk if (idx < vi_regs_extra.len) vi_regs_extra[idx] else 0;
            },
        };
    }
    // AI (Audio Interface) MMIO: 0x04500000..0x04500017
    if (paddr >= 0x0450_0000 and paddr < 0x0450_0018) {
        return switch (paddr - 0x0450_0000) {
            0x00 => ai_dram_addr,
            0x04 => if (ai_fifo_count > 0) ai_fifo_len[0] else 0,
            0x08 => ai_control,
            0x0C => blk: {
                var status: u32 = 0;
                if (ai_fifo_count > 0) status |= 0x4000_0000; // AI_BUSY
                if (ai_fifo_count >= 2) status |= 0x8000_0001; // AI_FULL
                if ((ai_control & 1) != 0) status |= 0x0200_0000; // DMA enabled
                break :blk status;
            },
            0x10 => ai_dacrate,
            0x14 => ai_bitrate,
            else => 0,
        };
    }
    // SI MMIO: 0x04800000..0x0480001B
    if (paddr >= 0x0480_0000 and paddr < 0x0480_001C) {
        return switch (paddr - 0x0480_0000) {
            0x00 => si_dram_addr,
            0x18 => 0, // SI_STATUS: ready
            else => 0,
        };
    }
    // PIF RAM: 0x1FC007C0..0x1FC007FF
    if (paddr >= 0x1FC0_07C0 and paddr + 3 < 0x1FC0_0800) {
        return readBe32Slice(&pif_ram, paddr - 0x1FC0_07C0);
    }
    // Cartridge ROM direct window: 0x10000000..0x100FFFFF
    if (paddr >= 0x1000_0000 and paddr + 3 < 0x1000_0000 + loaded_rom_len) {
        return readBe32Slice(&rom_buf, paddr - 0x1000_0000);
    }
    return 0;
}

fn busWrite8(vaddr: u32, val: u8) void {
    const paddr = virtToPhys(vaddr);
    if (paddr < RDRAM_SIZE) {
        rdram[paddr] = val;
        return;
    }
    if (paddr >= 0x1FC0_07C0 and paddr < 0x1FC0_0800) {
        pif_ram[paddr - 0x1FC0_07C0] = val;
        if (paddr == 0x1FC0_07FF) processPifJoybusCommands();
    }
}

fn busWrite16(vaddr: u32, val: u16) void {
    const paddr = virtToPhys(vaddr) & ~@as(u32, 1);
    if (paddr + 1 < RDRAM_SIZE) {
        writeBe16Slice(&rdram, paddr, val);
        return;
    }
    if (paddr >= 0x1FC0_07C0 and paddr + 1 < 0x1FC0_0800) {
        writeBe16Slice(&pif_ram, paddr - 0x1FC0_07C0, val);
    }
}

fn busWrite32(vaddr: u32, val: u32) void {
    const paddr = virtToPhys(vaddr) & ~@as(u32, 3);
    if (paddr + 3 < RDRAM_SIZE) {
        writeBe32Slice(&rdram, paddr, val);
        return;
    }
    // VI MMIO
    if (paddr >= 0x0440_0000 and paddr < 0x0440_0038) {
        switch (paddr - 0x0440_0000) {
            0x00 => vi_ctrl = val,
            0x04 => vi_origin = val & 0x00FF_FFFF,
            0x08 => vi_width = val & 0x0000_0FFF,
            0x0C => vi_v_intr = val & 0x0000_03FF,
            0x10 => {}, // Writing VI_CURRENT acknowledges VI interrupt
            else => |off| {
                const idx = (off - 0x14) >> 2;
                if (idx < vi_regs_extra.len) vi_regs_extra[idx] = val;
            },
        }
        return;
    }
    // AI (Audio Interface) MMIO: 0x04500000..0x04500017
    if (paddr >= 0x0450_0000 and paddr < 0x0450_0018) {
        switch (paddr - 0x0450_0000) {
            0x00 => ai_dram_addr = val & 0x00FF_FFFC,
            0x04 => {
                const len_bytes = val & 0x0003_FFFC;
                if (len_bytes > 0 and ai_fifo_count < 2) {
                    ai_fifo_addr[ai_fifo_count] = ai_dram_addr;
                    ai_fifo_len[ai_fifo_count] = len_bytes;
                    ai_fifo_count += 1;
                }
            },
            0x08 => ai_control = val & 1,
            0x0C => ai_irq = 0, // Writing AI_STATUS clears AI interrupt
            0x10 => ai_dacrate = val & 0x3FFF,
            0x14 => ai_bitrate = val & 0x0F,
            else => {},
        }
        return;
    }
    // SI MMIO
    if (paddr >= 0x0480_0000 and paddr < 0x0480_001C) {
        switch (paddr - 0x0480_0000) {
            0x00 => si_dram_addr = val & 0x00FF_FFFC,
            0x04 => {
                // SI_PIF_ADDR_RD64B: PIF RAM -> RDRAM (64 bytes)
                processPifJoybusCommands();
                const dram_off: usize = @intCast(si_dram_addr & RDRAM_MASK);
                if (dram_off + PIF_RAM_SIZE <= RDRAM_SIZE) {
                    @memcpy(rdram[dram_off .. dram_off + PIF_RAM_SIZE], &pif_ram);
                }
            },
            0x10 => {
                // SI_PIF_ADDR_WR64B: RDRAM -> PIF RAM (64 bytes)
                const dram_off: usize = @intCast(si_dram_addr & RDRAM_MASK);
                if (dram_off + PIF_RAM_SIZE <= RDRAM_SIZE) {
                    @memcpy(&pif_ram, rdram[dram_off .. dram_off + PIF_RAM_SIZE]);
                    processPifJoybusCommands();
                }
            },
            else => {},
        }
        return;
    }
    // PIF RAM
    if (paddr >= 0x1FC0_07C0 and paddr + 3 < 0x1FC0_0800) {
        writeBe32Slice(&pif_ram, paddr - 0x1FC0_07C0, val);
        if (paddr == 0x1FC0_07FC) processPifJoybusCommands();
    }
}

// ---------- VI Framebuffer Rendering ----------

fn renderViFramebuffer() void {
    const mode = vi_ctrl & 0x03;
    const stride: u32 = if (vi_width == 0) FB_WIDTH else vi_width;
    const base_origin: u32 = vi_origin & 0x003F_FFFC;
    var changed = false;

    if (mode == 2) {
        // 16-bit RGBA5551 big-endian (RRRRR_GGGGG_BBBBB_A)
        var y: u32 = 0;
        while (y < FB_HEIGHT) : (y += 1) {
            const row_px = y * stride;
            var x: u32 = 0;
            while (x < FB_WIDTH) : (x += 1) {
                const rdram_off: usize = @intCast((base_origin +% ((row_px + x) * 2)) & 0x003F_FFFE);
                const px = readBe16Slice(&rdram, rdram_off);
                const r5: u8 = @truncate((px >> 11) & 0x1F);
                const g5: u8 = @truncate((px >> 6) & 0x1F);
                const b5: u8 = @truncate((px >> 1) & 0x1F);
                const r8: u8 = (r5 << 3) | (r5 >> 2);
                const g8: u8 = (g5 << 3) | (g5 >> 2);
                const b8: u8 = (b5 << 3) | (b5 >> 2);

                const fb_off: usize = @intCast((y * FB_WIDTH + x) * 4);
                if (fb_rgba[fb_off] != r8 or fb_rgba[fb_off + 1] != g8 or fb_rgba[fb_off + 2] != b8 or fb_rgba[fb_off + 3] != 255) {
                    changed = true;
                }
                fb_rgba[fb_off] = r8;
                fb_rgba[fb_off + 1] = g8;
                fb_rgba[fb_off + 2] = b8;
                fb_rgba[fb_off + 3] = 255;
            }
        }
    } else if (mode == 3) {
        // 32-bit RGBA8888 big-endian
        var y: u32 = 0;
        while (y < FB_HEIGHT) : (y += 1) {
            const row_px = y * stride;
            var x: u32 = 0;
            while (x < FB_WIDTH) : (x += 1) {
                const rdram_off: usize = @intCast((base_origin +% ((row_px + x) * 4)) & 0x003F_FFFC);
                const r8 = rdram[rdram_off];
                const g8 = rdram[rdram_off + 1];
                const b8 = rdram[rdram_off + 2];

                const fb_off: usize = @intCast((y * FB_WIDTH + x) * 4);
                if (fb_rgba[fb_off] != r8 or fb_rgba[fb_off + 1] != g8 or fb_rgba[fb_off + 2] != b8 or fb_rgba[fb_off + 3] != 255) {
                    changed = true;
                }
                fb_rgba[fb_off] = r8;
                fb_rgba[fb_off + 1] = g8;
                fb_rgba[fb_off + 2] = b8;
                fb_rgba[fb_off + 3] = 255;
            }
        }
    } else {
        // Blank display -> opaque black
        var i: usize = 0;
        while (i < FB_LEN) : (i += 4) {
            if (fb_rgba[i] != 0 or fb_rgba[i + 1] != 0 or fb_rgba[i + 2] != 0 or fb_rgba[i + 3] != 255) {
                changed = true;
            }
            fb_rgba[i] = 0;
            fb_rgba[i + 1] = 0;
            fb_rgba[i + 2] = 0;
            fb_rgba[i + 3] = 255;
        }
    }

    if (changed) frame_dirty = true;
}

// ---------- AI (Audio Interface) Synthesis ----------

const StereoSample = struct { l: i16, r: i16 };

fn aiPopStereoSample() ?StereoSample {
    while (ai_fifo_count > 0 and ai_fifo_len[0] < 4) {
        if (ai_fifo_count == 2) {
            ai_fifo_addr[0] = ai_fifo_addr[1];
            ai_fifo_len[0] = ai_fifo_len[1];
            ai_fifo_addr[1] = 0;
            ai_fifo_len[1] = 0;
            ai_fifo_count = 1;
        } else {
            ai_fifo_addr[0] = 0;
            ai_fifo_len[0] = 0;
            ai_fifo_count = 0;
        }
    }
    if (ai_fifo_count == 0) return null;

    const phys: usize = @intCast(ai_fifo_addr[0] & RDRAM_MASK);
    var l: i16 = 0;
    var r: i16 = 0;
    if (phys + 3 < RDRAM_SIZE) {
        l = @bitCast(readBe16Slice(&rdram, phys));
        r = @bitCast(readBe16Slice(&rdram, phys + 2));
    }

    ai_fifo_addr[0] = (ai_fifo_addr[0] +% 4) & 0x00FF_FFFF;
    ai_fifo_len[0] -= 4;
    if (ai_fifo_len[0] < 4) {
        ai_irq = 1;
        if (ai_fifo_count == 2) {
            ai_fifo_addr[0] = ai_fifo_addr[1];
            ai_fifo_len[0] = ai_fifo_len[1];
            ai_fifo_addr[1] = 0;
            ai_fifo_len[1] = 0;
            ai_fifo_count = 1;
        } else {
            ai_fifo_addr[0] = 0;
            ai_fifo_len[0] = 0;
            ai_fifo_count = 0;
        }
    }
    return StereoSample{ .l = l, .r = r };
}

fn synthesizeAudioFrame() void {
    audio_frames_ready = @intCast(AUDIO_FRAMES_PER_FRAME);

    if ((ai_control & 1) == 0 or (ai_fifo_count == 0 and !ai_has_sample) or ai_dacrate == 0) {
        @memset(&audio_pcm, 0);
        return;
    }

    var src_rate: u64 = AI_NTSC_CLOCK / (@as(u64, ai_dacrate) + 1);
    if (src_rate < 1000) src_rate = 1000;
    if (src_rate > 192_000) src_rate = 192_000;
    const step_fp: u32 = @intCast((src_rate << 16) / @as(u64, AUDIO_SAMPLE_RATE));

    var i: usize = 0;
    while (i < AUDIO_FRAMES_PER_FRAME) : (i += 1) {
        if (!ai_has_sample) {
            if (aiPopStereoSample()) |first| {
                ai_cur_l = first.l;
                ai_cur_r = first.r;
                if (aiPopStereoSample()) |second| {
                    ai_next_l = second.l;
                    ai_next_r = second.r;
                } else {
                    ai_next_l = first.l;
                    ai_next_r = first.r;
                }
                ai_has_sample = true;
                ai_phase_fp = 0;
            } else {
                audio_pcm[i * 2] = 0;
                audio_pcm[i * 2 + 1] = 0;
                continue;
            }
        }

        const frac: i32 = @intCast(ai_phase_fp & 0xFFFF);
        const dl: i32 = @as(i32, ai_next_l) - @as(i32, ai_cur_l);
        const dr: i32 = @as(i32, ai_next_r) - @as(i32, ai_cur_r);
        const out_l: i32 = @as(i32, ai_cur_l) + ((dl * frac) >> 16);
        const out_r: i32 = @as(i32, ai_cur_r) + ((dr * frac) >> 16);
        audio_pcm[i * 2] = @intCast(@max(-32768, @min(32767, out_l)));
        audio_pcm[i * 2 + 1] = @intCast(@max(-32768, @min(32767, out_r)));

        ai_phase_fp +%= step_fp;
        while (ai_phase_fp >= 0x10000) {
            ai_phase_fp -= 0x10000;
            ai_cur_l = ai_next_l;
            ai_cur_r = ai_next_r;
            if (aiPopStereoSample()) |next_s| {
                ai_next_l = next_s.l;
                ai_next_r = next_s.r;
            } else {
                ai_has_sample = false;
                ai_phase_fp = 0;
                break;
            }
        }
    }
}

// ---------- MIPS R4300i CPU Execution ----------

inline fn setGpr(idx: u5, val: u32) void {
    if (idx != 0) gpr[idx] = val;
}

inline fn signExt16(v: u16) u32 {
    return @bitCast(@as(i32, @as(i16, @bitCast(v))));
}

inline fn signExt8(v: u8) u32 {
    return @bitCast(@as(i32, @as(i8, @bitCast(v))));
}

fn stepOneInstruction() i32 {
    if (!rom_loaded) {
        last_error = ERR_NO_ROM_LOADED;
        return -@as(i32, @intCast(ERR_NO_ROM_LOADED));
    }
    if (halted) {
        return 0;
    }

    const cur_pc = pc;
    const instr = busRead32(cur_pc);
    const delay_pc = next_pc;
    var target_pc = delay_pc +% 4;
    var nullify_delay = false;

    const op: u6 = @truncate(instr >> 26);
    const rs: u5 = @truncate((instr >> 21) & 0x1F);
    const rt: u5 = @truncate((instr >> 16) & 0x1F);
    const rd: u5 = @truncate((instr >> 11) & 0x1F);
    const shamt: u5 = @truncate((instr >> 6) & 0x1F);
    const funct: u6 = @truncate(instr & 0x3F);
    const imm16: u16 = @truncate(instr & 0xFFFF);
    const imm_sext: u32 = signExt16(imm16);
    const imm_zext: u32 = @as(u32, imm16);
    const branch_offset: u32 = imm_sext << 2;

    switch (op) {
        0x00 => {
            // SPECIAL (R-type)
            switch (funct) {
                0x00 => setGpr(rd, gpr[rt] << shamt), // SLL (NOP when instr == 0)
                0x02 => setGpr(rd, gpr[rt] >> shamt), // SRL
                0x03 => {
                    // SRA
                    const s: i32 = @bitCast(gpr[rt]);
                    setGpr(rd, @bitCast(s >> shamt));
                },
                0x04 => {
                    // SLLV
                    const s: u5 = @truncate(gpr[rs] & 0x1F);
                    setGpr(rd, gpr[rt] << s);
                },
                0x06 => {
                    // SRLV
                    const s: u5 = @truncate(gpr[rs] & 0x1F);
                    setGpr(rd, gpr[rt] >> s);
                },
                0x07 => {
                    // SRAV
                    const s: u5 = @truncate(gpr[rs] & 0x1F);
                    const v: i32 = @bitCast(gpr[rt]);
                    setGpr(rd, @bitCast(v >> s));
                },
                0x08 => {
                    // JR
                    target_pc = gpr[rs];
                },
                0x09 => {
                    // JALR
                    const link = cur_pc +% 8;
                    target_pc = gpr[rs];
                    setGpr(rd, link);
                },
                0x0C, 0x0D => {
                    // SYSCALL / BREAK -> clean halt
                    cp0_epc = cur_pc;
                    halted = true;
                },
                0x0F => {}, // SYNC (NOP)
                0x10 => setGpr(rd, hi), // MFHI
                0x11 => hi = gpr[rs], // MTHI
                0x12 => setGpr(rd, lo), // MFLO
                0x13 => lo = gpr[rs], // MTLO
                0x18 => {
                    // MULT
                    const a: i64 = @as(i32, @bitCast(gpr[rs]));
                    const b: i64 = @as(i32, @bitCast(gpr[rt]));
                    const prod: u64 = @bitCast(a *% b);
                    lo = @truncate(prod);
                    hi = @truncate(prod >> 32);
                },
                0x19 => {
                    // MULTU
                    const prod: u64 = @as(u64, gpr[rs]) *% @as(u64, gpr[rt]);
                    lo = @truncate(prod);
                    hi = @truncate(prod >> 32);
                },
                0x1A => {
                    // DIV
                    const denom: i32 = @bitCast(gpr[rt]);
                    if (denom != 0) {
                        const num: i32 = @bitCast(gpr[rs]);
                        if (num == -2147483648 and denom == -1) {
                            lo = 0x8000_0000;
                            hi = 0;
                        } else {
                            lo = @bitCast(@divTrunc(num, denom));
                            hi = @bitCast(@rem(num, denom));
                        }
                    }
                },
                0x1B => {
                    // DIVU
                    const denom = gpr[rt];
                    if (denom != 0) {
                        lo = gpr[rs] / denom;
                        hi = gpr[rs] % denom;
                    }
                },
                0x20, 0x21, 0x2D => setGpr(rd, gpr[rs] +% gpr[rt]), // ADD / ADDU / DADDU
                0x22, 0x23, 0x2F => setGpr(rd, gpr[rs] -% gpr[rt]), // SUB / SUBU / DSUBU
                0x24 => setGpr(rd, gpr[rs] & gpr[rt]), // AND
                0x25 => setGpr(rd, gpr[rs] | gpr[rt]), // OR
                0x26 => setGpr(rd, gpr[rs] ^ gpr[rt]), // XOR
                0x27 => setGpr(rd, ~(gpr[rs] | gpr[rt])), // NOR
                0x2A => {
                    // SLT
                    const a: i32 = @bitCast(gpr[rs]);
                    const b: i32 = @bitCast(gpr[rt]);
                    setGpr(rd, if (a < b) 1 else 0);
                },
                0x2B => setGpr(rd, if (gpr[rs] < gpr[rt]) 1 else 0), // SLTU
                else => {
                    last_error = ERR_UNIMPLEMENTED_OPCODE;
                    halted = true;
                    return -@as(i32, @intCast(ERR_UNIMPLEMENTED_OPCODE));
                },
            }
        },
        0x01 => {
            // REGIMM
            const s: i32 = @bitCast(gpr[rs]);
            switch (rt) {
                0x00 => {
                    // BLTZ
                    if (s < 0) target_pc = delay_pc +% branch_offset;
                },
                0x01 => {
                    // BGEZ
                    if (s >= 0) target_pc = delay_pc +% branch_offset;
                },
                0x10 => {
                    // BLTZAL
                    setGpr(31, cur_pc +% 8);
                    if (s < 0) target_pc = delay_pc +% branch_offset;
                },
                0x11 => {
                    // BGEZAL
                    setGpr(31, cur_pc +% 8);
                    if (s >= 0) target_pc = delay_pc +% branch_offset;
                },
                else => {
                    last_error = ERR_UNIMPLEMENTED_OPCODE;
                    halted = true;
                    return -@as(i32, @intCast(ERR_UNIMPLEMENTED_OPCODE));
                },
            }
        },
        0x02 => {
            // J
            target_pc = (delay_pc & 0xF000_0000) | ((instr & 0x03FF_FFFF) << 2);
        },
        0x03 => {
            // JAL
            setGpr(31, cur_pc +% 8);
            target_pc = (delay_pc & 0xF000_0000) | ((instr & 0x03FF_FFFF) << 2);
        },
        0x04 => {
            // BEQ
            if (gpr[rs] == gpr[rt]) target_pc = delay_pc +% branch_offset;
        },
        0x05 => {
            // BNE
            if (gpr[rs] != gpr[rt]) target_pc = delay_pc +% branch_offset;
        },
        0x06 => {
            // BLEZ
            const s: i32 = @bitCast(gpr[rs]);
            if (s <= 0) target_pc = delay_pc +% branch_offset;
        },
        0x07 => {
            // BGTZ
            const s: i32 = @bitCast(gpr[rs]);
            if (s > 0) target_pc = delay_pc +% branch_offset;
        },
        0x08, 0x09, 0x19 => setGpr(rt, gpr[rs] +% imm_sext), // ADDI / ADDIU / DADDIU
        0x0A => {
            // SLTI
            const a: i32 = @bitCast(gpr[rs]);
            const b: i32 = @bitCast(imm_sext);
            setGpr(rt, if (a < b) 1 else 0);
        },
        0x0B => setGpr(rt, if (gpr[rs] < imm_sext) 1 else 0), // SLTIU
        0x0C => setGpr(rt, gpr[rs] & imm_zext), // ANDI
        0x0D => setGpr(rt, gpr[rs] | imm_zext), // ORI
        0x0E => setGpr(rt, gpr[rs] ^ imm_zext), // XORI
        0x0F => setGpr(rt, imm_zext << 16), // LUI
        0x10 => {
            // COP0
            if (rs == 0x00) {
                // MFC0
                const val: u32 = switch (rd) {
                    9 => cp0_count,
                    12 => cp0_status,
                    13 => cp0_cause,
                    14 => cp0_epc,
                    else => 0,
                };
                setGpr(rt, val);
            } else if (rs == 0x04) {
                // MTC0
                switch (rd) {
                    9 => cp0_count = gpr[rt],
                    12 => cp0_status = gpr[rt],
                    13 => cp0_cause = gpr[rt],
                    14 => cp0_epc = gpr[rt],
                    else => {},
                }
            }
        },
        0x14 => {
            // BEQL
            if (gpr[rs] == gpr[rt]) {
                target_pc = delay_pc +% branch_offset;
            } else {
                nullify_delay = true;
            }
        },
        0x15 => {
            // BNEL
            if (gpr[rs] != gpr[rt]) {
                target_pc = delay_pc +% branch_offset;
            } else {
                nullify_delay = true;
            }
        },
        0x20 => {
            // LB
            const addr = gpr[rs] +% imm_sext;
            setGpr(rt, signExt8(busRead8(addr)));
        },
        0x21 => {
            // LH
            const addr = gpr[rs] +% imm_sext;
            setGpr(rt, signExt16(busRead16(addr)));
        },
        0x23 => {
            // LW
            const addr = gpr[rs] +% imm_sext;
            setGpr(rt, busRead32(addr));
        },
        0x24 => {
            // LBU
            const addr = gpr[rs] +% imm_sext;
            setGpr(rt, @as(u32, busRead8(addr)));
        },
        0x25 => {
            // LHU
            const addr = gpr[rs] +% imm_sext;
            setGpr(rt, @as(u32, busRead16(addr)));
        },
        0x28 => {
            // SB
            const addr = gpr[rs] +% imm_sext;
            busWrite8(addr, @truncate(gpr[rt] & 0xFF));
        },
        0x29 => {
            // SH
            const addr = gpr[rs] +% imm_sext;
            busWrite16(addr, @truncate(gpr[rt] & 0xFFFF));
        },
        0x2B => {
            // SW
            const addr = gpr[rs] +% imm_sext;
            busWrite32(addr, gpr[rt]);
        },
        0x2F => {}, // CACHE (NOP)
        else => {
            last_error = ERR_UNIMPLEMENTED_OPCODE;
            halted = true;
            return -@as(i32, @intCast(ERR_UNIMPLEMENTED_OPCODE));
        },
    }

    // Enforce R0 == 0 invariant
    gpr[0] = 0;

    if (!halted) {
        if (nullify_delay) {
            pc = delay_pc +% 4;
            next_pc = pc +% 4;
        } else {
            pc = delay_pc;
            next_pc = target_pc;
        }
    }

    const cycles: u32 = 1;
    total_cycles +%= cycles;
    frame_cycles +%= cycles;
    cp0_count +%= cycles;
    fuel_used +%= 1;

    // Update VI_CURRENT scanline deterministically (0..524 per frame)
    if (frame_cycles >= CYCLES_PER_FRAME) {
        frame_cycles %= CYCLES_PER_FRAME;
    }
    vi_current = @intCast((@as(u64, frame_cycles) * 525) / CYCLES_PER_FRAME);

    return @intCast(cycles);
}

fn resetMachineState() void {
    @memset(&rdram, 0);
    @memset(&pif_ram, 0);
    var i: usize = 0;
    while (i < FB_LEN) : (i += 4) {
        fb_rgba[i] = 0;
        fb_rgba[i + 1] = 0;
        fb_rgba[i + 2] = 0;
        fb_rgba[i + 3] = 255;
    }

    @memset(&gpr, 0);
    hi = 0;
    lo = 0;
    pc = entry_pc;
    next_pc = entry_pc +% 4;
    gpr[29] = 0x803F_FFF0; // $sp
    gpr[31] = entry_pc; // $ra

    cp0_count = 0;
    cp0_status = 0x3400_0000;
    cp0_cause = 0;
    cp0_epc = 0;

    vi_ctrl = 0;
    vi_origin = 0;
    vi_width = FB_WIDTH;
    vi_v_intr = 0x200;
    vi_current = 0;
    @memset(&vi_regs_extra, 0);

    si_dram_addr = 0;
    ai_dram_addr = 0;
    ai_control = 0;
    ai_dacrate = 0;
    ai_bitrate = 0;
    ai_irq = 0;
    ai_fifo_addr = [_]u32{ 0, 0 };
    ai_fifo_len = [_]u32{ 0, 0 };
    ai_fifo_count = 0;
    ai_phase_fp = 0;
    ai_cur_l = 0;
    ai_cur_r = 0;
    ai_next_l = 0;
    ai_next_r = 0;
    ai_has_sample = false;
    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;

    total_cycles = 0;
    frame_cycles = 0;
    frame_count = 0;
    fuel_used = 0;
    budget_misses = 0;
    halted = false;
    frame_dirty = true;
    last_error = ERR_NONE;
    syncDirectPifInput();
}

// ---------- Plaza ABI v1 Exports ----------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn n64_reset() void {
    resetMachineState();
    if (rom_loaded and loaded_rom_len >= MIN_ROM_LEN) {
        // Re-copy header & payload into RDRAM
        @memcpy(rdram[0..64], rom_buf[0..64]);
        const entry_phys: usize = @intCast(entry_pc & RDRAM_MASK);
        const payload_len: usize = @intCast(loaded_rom_len - MIN_ROM_LEN);
        if (payload_len > 0 and entry_phys + payload_len <= RDRAM_SIZE) {
            @memcpy(rdram[entry_phys .. entry_phys + payload_len], rom_buf[MIN_ROM_LEN .. MIN_ROM_LEN + payload_len]);
        }
    }
}

export fn n64_load_rom(len: u32) i32 {
    if (len == 0) {
        last_error = ERR_EMPTY_ROM;
        return -@as(i32, @intCast(ERR_EMPTY_ROM));
    }
    if (len < MIN_ROM_LEN) {
        last_error = ERR_TRUNCATED_ROM;
        return -@as(i32, @intCast(ERR_TRUNCATED_ROM));
    }
    if (len > ROM_CAP) {
        last_error = ERR_ROM_TOO_LARGE;
        return -@as(i32, @intCast(ERR_ROM_TOO_LARGE));
    }
    if ((len & 3) != 0) {
        last_error = ERR_MISALIGNED_ROM;
        return -@as(i32, @intCast(ERR_MISALIGNED_ROM));
    }

    const b0 = rom_buf[0];
    const b1 = rom_buf[1];
    const b2 = rom_buf[2];
    const b3 = rom_buf[3];

    // Explicitly reject .v64 byte-swapped (37 80 40 12) and .n64 little-endian (40 12 37 80)
    if ((b0 == 0x37 and b1 == 0x80 and b2 == 0x40 and b3 == 0x12) or
        (b0 == 0x40 and b1 == 0x12 and b2 == 0x37 and b3 == 0x80))
    {
        last_error = ERR_UNSUPPORTED_BYTE_ORDER;
        return -@as(i32, @intCast(ERR_UNSUPPORTED_BYTE_ORDER));
    }
    // Require big-endian .z64 magic (80 37 12 40)
    if (b0 != 0x80 or b1 != 0x37 or b2 != 0x12 or b3 != 0x40) {
        last_error = ERR_BAD_MAGIC;
        return -@as(i32, @intCast(ERR_BAD_MAGIC));
    }

    const hdr_entry = readBe32Slice(&rom_buf, 8);
    if ((hdr_entry & 3) != 0 or hdr_entry < 0x8000_0400 or hdr_entry > 0x803F_FFFC) {
        last_error = ERR_INVALID_ENTRY_POINT;
        return -@as(i32, @intCast(ERR_INVALID_ENTRY_POINT));
    }

    const entry_phys: usize = @intCast(hdr_entry & RDRAM_MASK);
    const payload_len: usize = @intCast(len - MIN_ROM_LEN);
    if (entry_phys + payload_len > RDRAM_SIZE) {
        last_error = ERR_INVALID_ENTRY_POINT;
        return -@as(i32, @intCast(ERR_INVALID_ENTRY_POINT));
    }

    // Commit load atomically
    entry_pc = hdr_entry;
    loaded_rom_len = len;
    rom_loaded = true;
    input_mask = 0;
    resetMachineState();

    // Copy 64-byte ROM header to RDRAM 0x0000 and payload (0x1000..len) to entry_phys
    @memcpy(rdram[0..64], rom_buf[0..64]);
    if (payload_len > 0) {
        @memcpy(rdram[entry_phys .. entry_phys + payload_len], rom_buf[MIN_ROM_LEN .. MIN_ROM_LEN + payload_len]);
    }
    return 0;
}

export fn n64_step_instruction() i32 {
    fuel_used = 0;
    frame_dirty = false;
    const rc = stepOneInstruction();
    if (rc < 0) return rc;
    renderViFramebuffer();
    return rc;
}

export fn n64_run_frame(max_fuel_in: u32) i32 {
    if (!rom_loaded) {
        last_error = ERR_NO_ROM_LOADED;
        return -@as(i32, @intCast(ERR_NO_ROM_LOADED));
    }
    const max_fuel = @min(if (max_fuel_in == 0) CYCLES_PER_FRAME else max_fuel_in, MAX_ALLOWED_FUEL);
    fuel_used = 0;
    frame_dirty = false;
    syncDirectPifInput();

    if (halted) {
        renderViFramebuffer();
        synthesizeAudioFrame();
        frame_count +%= 1;
        return 0;
    }

    var executed_cycles: u32 = 0;
    while (executed_cycles < CYCLES_PER_FRAME and fuel_used < max_fuel and !halted) {
        const rc = stepOneInstruction();
        if (rc < 0) {
            renderViFramebuffer();
            synthesizeAudioFrame();
            return rc;
        }
        executed_cycles +%= @intCast(rc);
    }

    if (executed_cycles < CYCLES_PER_FRAME and !halted and fuel_used >= max_fuel) {
        budget_misses +%= 1;
    }

    renderViFramebuffer();
    synthesizeAudioFrame();
    frame_count +%= 1;
    return 0;
}

export fn n64_set_input(active_high_mask: u32) void {
    input_mask = active_high_mask & 0xFFFF;
    syncDirectPifInput();
}

// ---------- Save / Load State (Atomic) ----------

export fn n64_save_state() u32 {
    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    var off: usize = 0;
    writeLe32State(off, STATE_MAGIC);
    off += 4;
    writeLe32State(off, STATE_VERSION);
    off += 4;
    writeLe32State(off, loaded_rom_len);
    off += 4;
    writeLe32State(off, entry_pc);
    off += 4;
    writeLe32State(off, pc);
    off += 4;
    writeLe32State(off, next_pc);
    off += 4;
    writeLe32State(off, hi);
    off += 4;
    writeLe32State(off, lo);
    off += 4;

    var i: usize = 0;
    while (i < 32) : (i += 1) {
        writeLe32State(off, gpr[i]);
        off += 4;
    }

    writeLe32State(off, cp0_count);
    off += 4;
    writeLe32State(off, cp0_status);
    off += 4;
    writeLe32State(off, cp0_cause);
    off += 4;
    writeLe32State(off, cp0_epc);
    off += 4;
    writeLe32State(off, vi_ctrl);
    off += 4;
    writeLe32State(off, vi_origin);
    off += 4;
    writeLe32State(off, vi_width);
    off += 4;
    writeLe32State(off, vi_v_intr);
    off += 4;
    writeLe32State(off, vi_current);
    off += 4;
    writeLe32State(off, si_dram_addr);
    off += 4;
    writeLe32State(off, input_mask);
    off += 4;
    writeLe32State(off, @truncate(total_cycles));
    off += 4;
    writeLe32State(off, @truncate(total_cycles >> 32));
    off += 4;
    writeLe32State(off, frame_cycles);
    off += 4;
    writeLe32State(off, frame_count);
    off += 4;
    writeLe32State(off, fuel_used);
    off += 4;
    writeLe32State(off, budget_misses);
    off += 4;
    writeLe32State(off, if (halted) 1 else 0);
    off += 4;
    writeLe32State(off, last_error);
    off += 4;
    writeLe32State(off, ai_dram_addr);
    off += 4;
    writeLe32State(off, ai_control);
    off += 4;
    writeLe32State(off, ai_dacrate);
    off += 4;
    writeLe32State(off, ai_bitrate);
    off += 4;
    writeLe32State(off, ai_irq);
    off += 4;
    writeLe32State(off, ai_fifo_count);
    off += 4;
    writeLe32State(off, ai_fifo_addr[0]);
    off += 4;
    writeLe32State(off, ai_fifo_addr[1]);
    off += 4;
    writeLe32State(off, ai_fifo_len[0]);
    off += 4;
    writeLe32State(off, ai_fifo_len[1]);
    off += 4;
    writeLe32State(off, ai_phase_fp);
    off += 4;
    writeLe32State(off, (@as(u32, @as(u16, @bitCast(ai_cur_l))) << 16) | @as(u32, @as(u16, @bitCast(ai_cur_r))));
    off += 4;
    writeLe32State(off, (@as(u32, @as(u16, @bitCast(ai_next_l))) << 16) | @as(u32, @as(u16, @bitCast(ai_next_r))));
    off += 4;
    writeLe32State(off, if (ai_has_sample) 1 else 0);

    @memcpy(state_buf[STATE_HEADER_LEN .. STATE_HEADER_LEN + RDRAM_SIZE], &rdram);
    @memcpy(state_buf[STATE_HEADER_LEN + RDRAM_SIZE .. STATE_LEN], &pif_ram);
    return @intCast(STATE_LEN);
}

export fn n64_load_state(len: u32) i32 {
    if (!rom_loaded or len != STATE_LEN) {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    // Validate every header invariant BEFORE mutating any live state
    var off: usize = 0;
    const magic = readLe32State(off);
    off += 4;
    const version = readLe32State(off);
    off += 4;
    const s_rom_len = readLe32State(off);
    off += 4;
    const s_entry_pc = readLe32State(off);
    off += 4;
    const s_pc = readLe32State(off);
    off += 4;
    const s_next_pc = readLe32State(off);
    off += 4;
    const s_hi = readLe32State(off);
    off += 4;
    const s_lo = readLe32State(off);
    off += 4;

    if (magic != STATE_MAGIC or version != STATE_VERSION or s_rom_len != loaded_rom_len) {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    if ((s_entry_pc & 3) != 0 or s_entry_pc < 0x8000_0400 or s_entry_pc > 0x803F_FFFC) {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }
    if ((s_pc & 3) != 0 or (s_next_pc & 3) != 0) {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    const s_r0 = readLe32State(off);
    if (s_r0 != 0) {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    const post_gpr_off = off + 32 * 4;
    const s_vi_width = readLe32State(post_gpr_off + 24);
    const s_halted_raw = readLe32State(post_gpr_off + 68);
    if (s_vi_width > 4096 or s_halted_raw > 1) {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    // All invariants verified — commit atomically
    entry_pc = s_entry_pc;
    pc = s_pc;
    next_pc = s_next_pc;
    hi = s_hi;
    lo = s_lo;

    var i: usize = 0;
    while (i < 32) : (i += 1) {
        gpr[i] = readLe32State(off);
        off += 4;
    }
    gpr[0] = 0;

    cp0_count = readLe32State(off);
    off += 4;
    cp0_status = readLe32State(off);
    off += 4;
    cp0_cause = readLe32State(off);
    off += 4;
    cp0_epc = readLe32State(off);
    off += 4;
    vi_ctrl = readLe32State(off);
    off += 4;
    vi_origin = readLe32State(off) & 0x00FF_FFFF;
    off += 4;
    vi_width = s_vi_width;
    off += 4;
    vi_v_intr = readLe32State(off) & 0x0000_03FF;
    off += 4;
    vi_current = readLe32State(off) % 525;
    off += 4;
    si_dram_addr = readLe32State(off) & 0x00FF_FFFC;
    off += 4;
    input_mask = readLe32State(off) & 0xFFFF;
    off += 4;
    const cyc_lo = readLe32State(off);
    off += 4;
    const cyc_hi = readLe32State(off);
    off += 4;
    total_cycles = @as(u64, cyc_lo) | (@as(u64, cyc_hi) << 32);
    frame_cycles = readLe32State(off) % CYCLES_PER_FRAME;
    off += 4;
    frame_count = readLe32State(off);
    off += 4;
    fuel_used = readLe32State(off);
    off += 4;
    budget_misses = readLe32State(off);
    off += 4;
    halted = s_halted_raw != 0;
    off += 4;
    last_error = readLe32State(off);
    off += 4;
    ai_dram_addr = readLe32State(off) & 0x00FF_FFFC;
    off += 4;
    ai_control = readLe32State(off) & 1;
    off += 4;
    ai_dacrate = readLe32State(off) & 0x3FFF;
    off += 4;
    ai_bitrate = readLe32State(off) & 0x0F;
    off += 4;
    ai_irq = readLe32State(off) & 1;
    off += 4;
    ai_fifo_count = @min(readLe32State(off), 2);
    off += 4;
    ai_fifo_addr[0] = readLe32State(off) & 0x00FF_FFFC;
    off += 4;
    ai_fifo_addr[1] = readLe32State(off) & 0x00FF_FFFC;
    off += 4;
    ai_fifo_len[0] = readLe32State(off) & 0x0003_FFFC;
    off += 4;
    ai_fifo_len[1] = readLe32State(off) & 0x0003_FFFC;
    off += 4;
    ai_phase_fp = readLe32State(off);
    off += 4;
    const cur_packed = readLe32State(off);
    off += 4;
    ai_cur_l = @bitCast(@as(u16, @truncate(cur_packed >> 16)));
    ai_cur_r = @bitCast(@as(u16, @truncate(cur_packed)));
    const next_packed = readLe32State(off);
    off += 4;
    ai_next_l = @bitCast(@as(u16, @truncate(next_packed >> 16)));
    ai_next_r = @bitCast(@as(u16, @truncate(next_packed)));
    ai_has_sample = readLe32State(off) != 0;
    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;

    @memcpy(&rdram, state_buf[STATE_HEADER_LEN .. STATE_HEADER_LEN + RDRAM_SIZE]);
    @memcpy(&pif_ram, state_buf[STATE_HEADER_LEN + RDRAM_SIZE .. STATE_LEN]);
    frame_dirty = true;
    renderViFramebuffer();
    return 0;
}

// ---------- Buffer & Debug / Telemetry Getters ----------

export fn n64_get_fb_ptr() u32 {
    return @intCast(@intFromPtr(&fb_rgba));
}

export fn n64_get_fb_len() u32 {
    return @intCast(FB_LEN);
}

export fn n64_get_rdram_ptr() u32 {
    return @intCast(@intFromPtr(&rdram));
}

export fn n64_get_rdram_len() u32 {
    return @intCast(RDRAM_SIZE);
}

export fn n64_get_ram_ptr() u32 {
    return @intCast(@intFromPtr(&rdram));
}

export fn n64_get_ram_len() u32 {
    return @intCast(RDRAM_SIZE);
}

export fn n64_get_rom_ptr() u32 {
    return @intCast(@intFromPtr(&rom_buf));
}

export fn n64_get_rom_cap() u32 {
    return @intCast(ROM_CAP);
}

export fn n64_get_state_ptr() u32 {
    return @intCast(@intFromPtr(&state_buf));
}

export fn n64_get_state_len() u32 {
    return @intCast(STATE_LEN);
}

export fn n64_read_byte(addr: u32) u32 {
    return @as(u32, busRead8(addr));
}

export fn n64_get_pc() u32 {
    return pc;
}

export fn n64_get_sp() u32 {
    return gpr[29];
}

export fn n64_get_hi() u32 {
    return hi;
}

export fn n64_get_lo() u32 {
    return lo;
}

export fn n64_get_reg(idx: u32) u32 {
    if (idx >= 32) return 0;
    return gpr[idx];
}

export fn n64_get_vi_ctrl() u32 {
    return vi_ctrl;
}

export fn n64_get_vi_origin() u32 {
    return vi_origin;
}

export fn n64_get_vi_width() u32 {
    return vi_width;
}

export fn n64_get_vi_current() u32 {
    return vi_current;
}

export fn n64_get_cycles() u32 {
    return @truncate(total_cycles);
}

export fn n64_get_cycles_hi() u32 {
    return @truncate(total_cycles >> 32);
}

export fn n64_get_frame_count() u32 {
    return frame_count;
}

export fn n64_get_halted() u32 {
    return if (halted) 1 else 0;
}

export fn n64_get_last_error() u32 {
    return last_error;
}

export fn n64_get_fuel_used() u32 {
    return fuel_used;
}

export fn n64_get_budget_misses() u32 {
    return budget_misses;
}

export fn n64_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}

export fn n64_get_audio_ptr() u32 {
    return @intCast(@intFromPtr(&audio_pcm));
}

export fn n64_get_audio_len() u32 {
    return audio_frames_ready;
}

export fn n64_get_audio_sample_rate() u32 {
    return AUDIO_SAMPLE_RATE;
}
