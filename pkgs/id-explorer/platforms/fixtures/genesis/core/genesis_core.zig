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

// Save state constants
const STATE_MAGIC: u32 = 0x47454E31; // "GEN1"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_LEN: usize = 256;
pub const STATE_LEN: usize = STATE_HEADER_LEN + RAM_LEN + VRAM_LEN + CRAM_LEN + VSRAM_LEN; // 131,536 bytes

// Static linear memory buffers (zero allocator)
var rom_buf: [ROM_CAP]u8 align(4) = [_]u8{0} ** ROM_CAP;
var fb_rgba: [FB_LEN]u8 align(4) = [_]u8{0} ** FB_LEN;
var ram: [RAM_LEN]u8 align(4) = [_]u8{0} ** RAM_LEN;
var vram: [VRAM_LEN]u8 align(4) = [_]u8{0} ** VRAM_LEN;
var cram: [CRAM_LEN]u8 align(4) = [_]u8{0} ** CRAM_LEN;
var vsram: [VSRAM_LEN]u8 align(4) = [_]u8{0} ** VSRAM_LEN;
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
var vblank_flag: bool = false;
var vint_pending: bool = false;

// I/O & Joypad 1 State
// Active-high host bitmask:
// bit 0: Up, bit 1: Down, bit 2: Left, bit 3: Right, bit 4: B, bit 5: C, bit 6: A, bit 7: Start
var input_mask: u32 = 0;
var io_data1: u8 = 0x40; // TH high by default
var io_ctrl1: u8 = 0x40;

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

fn vdpWriteControl16(val: u16) void {
    if (!vdp_cmd_pending and (val & 0xC000) == 0x8000) {
        const reg_idx: usize = @intCast((val >> 8) & 0x1F);
        if (reg_idx < 24) {
            vdp_regs[reg_idx] = @truncate(val & 0xFF);
        }
        vdp_code = 0;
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
    }
}

fn vdpWriteData16(val: u16) void {
    vdp_cmd_pending = false;
    const mode = vdp_code & 0x0F;
    switch (mode) {
        1 => { // VRAM write
            const a: usize = @intCast(vdp_addr & 0xFFFE);
            vram[a] = @truncate((val >> 8) & 0xFF);
            vram[a + 1] = @truncate(val & 0xFF);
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

fn renderPlane(plane_base: usize, is_plane_a: bool, want_high_prio: bool) void {
    const map_w = planeDimTiles(vdp_regs[16] & 0x03);
    const map_h = planeDimTiles((vdp_regs[16] >> 4) & 0x03);
    const map_w_px = map_w * 8;
    const map_h_px = map_h * 8;

    const hscroll_base: usize = (@as(usize, vdp_regs[13] & 0x3F)) << 10;
    const hscroll_mode: u8 = vdp_regs[11] & 0x03;

    const vscroll_off: usize = if (is_plane_a) 0 else 2;
    const vscroll: u32 = @as(u32, readBe16Slice(&vsram, vscroll_off) & 0x03FF);

    var y: u32 = 0;
    while (y < HEIGHT) : (y += 1) {
        const hs_entry_off: usize = switch (hscroll_mode) {
            0 => hscroll_base + (if (is_plane_a) @as(usize, 0) else @as(usize, 2)),
            2 => hscroll_base + (@as(usize, y >> 3) * 32) + (if (is_plane_a) @as(usize, 0) else @as(usize, 2)),
            3 => hscroll_base + (@as(usize, y) * 4) + (if (is_plane_a) @as(usize, 0) else @as(usize, 2)),
            else => hscroll_base + (if (is_plane_a) @as(usize, 0) else @as(usize, 2)),
        };
        const hscroll_raw: u32 = @as(u32, readBe16Slice(&vram, hs_entry_off & 0xFFFE) & 0x03FF);

        const world_y = (y +% vscroll) % map_h_px;
        const tile_y = world_y >> 3;
        const fine_y_base = world_y & 7;

        var x: u32 = 0;
        while (x < WIDTH) : (x += 1) {
            const world_x = (x +% (map_w_px -% (hscroll_raw % map_w_px))) % map_w_px;
            const tile_x = world_x >> 3;
            const fine_x_base = world_x & 7;

            const nt_addr = (plane_base + ((tile_y * map_w + tile_x) * 2)) & 0xFFFE;
            const entry = readBe16Slice(&vram, nt_addr);
            const high_prio = (entry & 0x8000) != 0;
            if (high_prio != want_high_prio) continue;

            const pal_line: usize = @intCast((entry >> 13) & 0x03);
            const vflip = (entry & 0x1000) != 0;
            const hflip = (entry & 0x0800) != 0;
            const tile_idx: usize = @intCast(entry & 0x07FF);

            const ty = if (vflip) (7 - fine_y_base) else fine_y_base;
            const tx = if (hflip) (7 - fine_x_base) else fine_x_base;

            const pat_addr = (tile_idx * 32 + ty * 4 + (tx >> 1)) & 0xFFFF;
            const byte_val = vram[pat_addr];
            const color_idx: usize = if ((tx & 1) == 0)
                @intCast((byte_val >> 4) & 0x0F)
            else
                @intCast(byte_val & 0x0F);

            if (color_idx == 0) continue;

            const rgba = getCramRgba(pal_line * 16 + color_idx);
            const fb_off = (@as(usize, y) * WIDTH + @as(usize, x)) * 4;
            fb_rgba[fb_off] = rgba[0];
            fb_rgba[fb_off + 1] = rgba[1];
            fb_rgba[fb_off + 2] = rgba[2];
            fb_rgba[fb_off + 3] = 255;
        }
    }
}

fn renderFrame() void {
    const bg_idx: usize = @intCast(vdp_regs[7] & 0x3F);
    const bg = getCramRgba(bg_idx);
    var i: usize = 0;
    while (i < FB_LEN) : (i += 4) {
        fb_rgba[i] = bg[0];
        fb_rgba[i + 1] = bg[1];
        fb_rgba[i + 2] = bg[2];
        fb_rgba[i + 3] = 255;
    }

    // If display enable bit (R1 bit 6) is set, render Plane B and Plane A
    if ((vdp_regs[1] & 0x40) != 0) {
        const plane_a_base: usize = (@as(usize, vdp_regs[2] & 0x38)) << 10;
        const plane_b_base: usize = (@as(usize, vdp_regs[4] & 0x07)) << 13;
        renderPlane(plane_b_base, false, false);
        renderPlane(plane_a_base, true, false);
        renderPlane(plane_b_base, false, true);
        renderPlane(plane_a_base, true, true);
    }
    frame_dirty = true;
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
    if (addr >= 0xA11100 and addr < 0xA11300) {
        return 0x00; // Z80 bus granted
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
    if (addr >= 0xA10000 and addr < 0xA10020) {
        const reg = addr & 0x1F;
        if (reg == 0x02 or reg == 0x03) {
            io_data1 = val;
        } else if (reg == 0x08 or reg == 0x09) {
            io_ctrl1 = val;
        }
        return;
    }
    if (addr >= 0xC00000 and addr < 0xC00100) {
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
            checkVBlankIrq();
        }
    }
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
    vdp_regs[15] = 2; // Default auto-increment = 2 bytes

    vdp_addr = 0;
    vdp_code = 0;
    vdp_cmd_hi = 0;
    vdp_cmd_pending = false;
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
            return 0;
        }
        const rc = execOneInstruction();
        fuel_used +%= 1;
        if (rc < 0) {
            renderFrame();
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
    writeLe32(&state_buf, off, @as(u32, @intFromBool(stopped)) | (@as(u32, @intFromBool(halted)) << 1) | (@as(u32, @intFromBool(vdp_cmd_pending)) << 2) | (@as(u32, @intFromBool(vblank_flag)) << 3) | (@as(u32, @intFromBool(vint_pending)) << 4));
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
