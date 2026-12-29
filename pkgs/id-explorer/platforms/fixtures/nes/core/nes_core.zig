// Clean-room NES (Ricoh 2A03 / MOS 6502 + 2C02 PPU) emulator core.
// Target: wasm32-freestanding, import-free, zero heap allocation, bounded memory.
// License: MIT (matches repository NOTICE; clean-room implementation).
//
// Supported cartridge formats: iNES 1.0 and NES 2.0 (no trainer, no VS/PlayChoice).
// Supported mapper allowlist:
//   - Mapper 0: NROM (16 KiB mirrored or 32 KiB PRG, CHR-ROM or 8 KiB CHR-RAM)
//   - Mapper 2: UxROM (16 KiB switchable $8000-$BFFF, fixed last bank $C000-$FFFF, CHR-RAM)
//   - Mapper 3: CNROM (16/32 KiB PRG, 8 KiB switchable CHR-ROM bank)
// Audio (APU) is explicitly omitted in v1.

pub const ROM_CAP: usize = 1024 * 1024; // 1 MiB max cartridge file
pub const MIN_ROM_LEN: usize = 16 + 16384; // 16-byte header + 16 KiB min PRG
pub const FB_WIDTH: usize = 256;
pub const FB_HEIGHT: usize = 240;
pub const FB_LEN: usize = FB_WIDTH * FB_HEIGHT * 4; // 245,760 bytes RGBA8888
pub const WRAM_LEN: usize = 2048; // $0000-$07FF mirrored to $1FFF
pub const SRAM_LEN: usize = 8192; // $6000-$7FFF battery-backed PRG RAM
pub const VRAM_LEN: usize = 2048; // PPU nametable RAM ($2000-$2FFF mirrored)
pub const CHR_RAM_LEN: usize = 8192; // 8 KiB CHR-RAM when cartridge has no CHR-ROM
pub const OAM_LEN: usize = 256; // 64 sprites * 4 bytes
pub const PAL_LEN: usize = 32; // $3F00-$3F1F palette RAM

pub const ERR_NONE: u32 = 0;
pub const ERR_INVALID_MAGIC: u32 = 1;
pub const ERR_TRUNCATED_ROM: u32 = 2;
pub const ERR_ROM_TOO_LARGE: u32 = 3;
pub const ERR_UNSUPPORTED_TRAINER: u32 = 4;
pub const ERR_UNSUPPORTED_FLAGS: u32 = 5;
pub const ERR_UNSUPPORTED_MAPPER: u32 = 6;
pub const ERR_NES2_UNSUPPORTED_SIZE: u32 = 7;
pub const ERR_ILLEGAL_OPCODE: u32 = 8;
pub const ERR_FUEL_EXHAUSTED: u32 = 9;
pub const ERR_NOT_LOADED: u32 = 10;
pub const ERR_INVALID_STATE: u32 = 11;
pub const ERR_INVALID_ARG: u32 = 12;

pub const STATE_MAGIC: [4]u8 = .{ 'N', 'E', 'S', 'S' };
pub const STATE_VERSION: u32 = 1;
pub const STATE_HEADER_LEN: usize = 128;
pub const STATE_CHECKSUM_OFF: usize = 72;
pub const STATE_LEN: usize = STATE_HEADER_LEN + WRAM_LEN + SRAM_LEN + VRAM_LEN + CHR_RAM_LEN + OAM_LEN + PAL_LEN + FB_LEN;
pub const MAX_FUEL_PER_FRAME: u32 = 1_000_000;

// Standard 2C02 NTSC 64-entry RGB palette (clean-room luminance/hue lookup).
const NTSC_PALETTE: [64][3]u8 = .{
    .{ 0x62, 0x62, 0x62 }, .{ 0x00, 0x1F, 0xB2 }, .{ 0x24, 0x04, 0xC8 }, .{ 0x52, 0x00, 0xB2 },
    .{ 0x73, 0x00, 0x76 }, .{ 0x80, 0x00, 0x24 }, .{ 0x73, 0x0B, 0x00 }, .{ 0x52, 0x28, 0x00 },
    .{ 0x24, 0x44, 0x00 }, .{ 0x00, 0x57, 0x00 }, .{ 0x00, 0x5C, 0x00 }, .{ 0x00, 0x53, 0x24 },
    .{ 0x00, 0x3C, 0x76 }, .{ 0x00, 0x00, 0x00 }, .{ 0x00, 0x00, 0x00 }, .{ 0x00, 0x00, 0x00 },
    .{ 0xAB, 0xAB, 0xAB }, .{ 0x0D, 0x57, 0xFF }, .{ 0x4B, 0x30, 0xFF }, .{ 0x8A, 0x13, 0xFF },
    .{ 0xBC, 0x08, 0xD6 }, .{ 0xD2, 0x12, 0x69 }, .{ 0xC7, 0x2E, 0x00 }, .{ 0x9D, 0x54, 0x00 },
    .{ 0x60, 0x7B, 0x00 }, .{ 0x20, 0x98, 0x00 }, .{ 0x00, 0xA3, 0x00 }, .{ 0x00, 0x99, 0x42 },
    .{ 0x00, 0x7D, 0xB4 }, .{ 0x00, 0x00, 0x00 }, .{ 0x00, 0x00, 0x00 }, .{ 0x00, 0x00, 0x00 },
    .{ 0xFF, 0xFF, 0xFF }, .{ 0x53, 0xAE, 0xFF }, .{ 0x90, 0x85, 0xFF }, .{ 0xD3, 0x65, 0xFF },
    .{ 0xFF, 0x57, 0xFF }, .{ 0xFF, 0x5D, 0xCF }, .{ 0xFF, 0x77, 0x57 }, .{ 0xFA, 0x9E, 0x00 },
    .{ 0xBD, 0xC7, 0x00 }, .{ 0x7A, 0xE7, 0x00 }, .{ 0x43, 0xF6, 0x11 }, .{ 0x26, 0xEF, 0x7E },
    .{ 0x2C, 0xD5, 0xF6 }, .{ 0x4E, 0x4E, 0x4E }, .{ 0x00, 0x00, 0x00 }, .{ 0x00, 0x00, 0x00 },
    .{ 0xFF, 0xFF, 0xFF }, .{ 0xB6, 0xE1, 0xFF }, .{ 0xCE, 0xD1, 0xFF }, .{ 0xE9, 0xC3, 0xFF },
    .{ 0xFF, 0xBC, 0xFF }, .{ 0xFF, 0xBF, 0xEA }, .{ 0xFF, 0xC9, 0xB8 }, .{ 0xFF, 0xDA, 0x94 },
    .{ 0xE5, 0xE9, 0x92 }, .{ 0xC9, 0xF4, 0x93 }, .{ 0xB3, 0xFB, 0x9B }, .{ 0xA6, 0xF8, 0xC9 },
    .{ 0xA8, 0xEF, 0xFA }, .{ 0xB8, 0xB8, 0xB8 }, .{ 0x00, 0x00, 0x00 }, .{ 0x00, 0x00, 0x00 },
};

// Static linear-memory buffers (no allocator, strictly bounded).
var rom_buf: [ROM_CAP]u8 = [_]u8{0} ** ROM_CAP;
var fb_buf: [FB_LEN]u8 = [_]u8{0} ** FB_LEN;
var wram: [WRAM_LEN]u8 = [_]u8{0} ** WRAM_LEN;
var sram: [SRAM_LEN]u8 = [_]u8{0} ** SRAM_LEN;
var vram: [VRAM_LEN]u8 = [_]u8{0} ** VRAM_LEN;
var chr_ram: [CHR_RAM_LEN]u8 = [_]u8{0} ** CHR_RAM_LEN;
var oam: [OAM_LEN]u8 = [_]u8{0} ** OAM_LEN;
var palette_ram: [PAL_LEN]u8 = [_]u8{0} ** PAL_LEN;
var state_buf: [STATE_LEN]u8 = [_]u8{0} ** STATE_LEN;

// Cartridge metadata
var loaded: bool = false;
var prg_offset: usize = 16;
var prg_len: usize = 0;
var chr_offset: usize = 16;
var chr_len: usize = 0;
var mapper_id: u16 = 0;
var mirroring_vertical: bool = false;
var has_battery: bool = false;
var is_nes2: bool = false;
var prg_bank: u8 = 0;
var chr_bank: u8 = 0;
var num_prg_16k: u32 = 0;
var num_chr_8k: u32 = 0;

// CPU (Ricoh 2A03 / MOS 6502) registers
var reg_a: u8 = 0;
var reg_x: u8 = 0;
var reg_y: u8 = 0;
var reg_sp: u8 = 0xFD;
var reg_p: u8 = 0x24;
var reg_pc: u16 = 0xC000;
var total_cycles: u64 = 0;
var stall_cycles: u32 = 0;
var nmi_pending: bool = false;
var irq_pending: bool = false;

// PPU (2C02) registers & timing
var ppu_ctrl: u8 = 0;
var ppu_mask: u8 = 0;
var ppu_status: u8 = 0;
var oam_addr: u8 = 0;
var ppu_scroll_x: u8 = 0;
var ppu_scroll_y: u8 = 0;
var ppu_addr: u16 = 0;
var ppu_w: u8 = 0;
var ppu_read_buf: u8 = 0;
var scanline: u32 = 0;
var scanline_dot: u32 = 0;

// Controller state
var pad1_buttons: u8 = 0;
var pad2_buttons: u8 = 0;
var pad1_shift: u8 = 0;
var pad2_shift: u8 = 0;
var pad_strobe: bool = false;

// Runtime diagnostics / execution flags
var frame_count: u32 = 0;
var fuel_used: u32 = 0;
var halted: bool = false;
var frame_dirty: bool = false;
var last_error: u32 = ERR_NONE;

// Status flag bits
const FLAG_C: u8 = 0x01;
const FLAG_Z: u8 = 0x02;
const FLAG_I: u8 = 0x04;
const FLAG_D: u8 = 0x08;
const FLAG_B: u8 = 0x10;
const FLAG_U: u8 = 0x20;
const FLAG_V: u8 = 0x40;
const FLAG_N: u8 = 0x80;

inline fn setFlag(mask: u8, on: bool) void {
    if (on) {
        reg_p |= mask;
    } else {
        reg_p &= ~mask;
    }
}

inline fn getFlag(mask: u8) bool {
    return (reg_p & mask) != 0;
}

inline fn setZN(val: u8) void {
    setFlag(FLAG_Z, val == 0);
    setFlag(FLAG_N, (val & 0x80) != 0);
}

inline fn mirrorNametableAddr(addr: u16) usize {
    const offset: usize = @as(usize, addr - 0x2000) & 0x0FFF;
    const table = offset >> 10; // 0..3
    const inner = offset & 0x03FF;
    const phys_table: usize = if (mirroring_vertical)
        table & 1 // 0,1,0,1
    else
        table >> 1; // 0,0,1,1
    return (phys_table << 10) | inner;
}

inline fn mirrorPaletteAddr(addr: u16) usize {
    var idx: usize = @as(usize, addr) & 0x1F;
    if (idx >= 0x10 and (idx & 0x03) == 0) {
        idx -= 0x10;
    }
    return idx;
}

fn ppuReadMem(addr_in: u16) u8 {
    const addr = addr_in & 0x3FFF;
    if (addr < 0x2000) {
        if (chr_len > 0) {
            const bank_offset: usize = if (mapper_id == 3 and num_chr_8k > 0)
                (@as(usize, chr_bank) % @as(usize, num_chr_8k)) * 8192
            else
                0;
            const idx = bank_offset + @as(usize, addr);
            if (idx < chr_len) {
                return rom_buf[chr_offset + idx];
            }
            return 0;
        }
        return chr_ram[@as(usize, addr)];
    } else if (addr < 0x3F00) {
        return vram[mirrorNametableAddr(addr)];
    } else {
        return palette_ram[mirrorPaletteAddr(addr)];
    }
}

fn ppuWriteMem(addr_in: u16, val: u8) void {
    const addr = addr_in & 0x3FFF;
    if (addr < 0x2000) {
        if (chr_len == 0) {
            chr_ram[@as(usize, addr)] = val;
        }
    } else if (addr < 0x3F00) {
        vram[mirrorNametableAddr(addr)] = val;
    } else {
        palette_ram[mirrorPaletteAddr(addr)] = val;
    }
}

fn cpuReadPrg(addr: u16) u8 {
    if (prg_len == 0) return 0;
    if (mapper_id == 2) {
        const banks = if (num_prg_16k > 0) num_prg_16k else 1;
        if (addr < 0xC000) {
            const bank: usize = @as(usize, prg_bank) % @as(usize, banks);
            const idx = bank * 16384 + @as(usize, addr - 0x8000);
            return if (idx < prg_len) rom_buf[prg_offset + idx] else 0;
        } else {
            const last_bank: usize = @as(usize, banks - 1);
            const idx = last_bank * 16384 + @as(usize, addr - 0xC000);
            return if (idx < prg_len) rom_buf[prg_offset + idx] else 0;
        }
    }
    // Mapper 0 (NROM) and Mapper 3 (CNROM)
    const idx: usize = @as(usize, addr - 0x8000) % prg_len;
    return rom_buf[prg_offset + idx];
}

fn cpuWriteMapper(addr: u16, val: u8) void {
    _ = addr;
    if (mapper_id == 2 and num_prg_16k > 0) {
        prg_bank = @truncate(@as(u32, val) % num_prg_16k);
    } else if (mapper_id == 3 and num_chr_8k > 0) {
        chr_bank = @truncate(@as(u32, val) % num_chr_8k);
    }
}

fn cpuRead(addr: u16) u8 {
    if (addr < 0x2000) {
        return wram[@as(usize, addr) & 0x07FF];
    } else if (addr < 0x4000) {
        switch (addr & 0x0007) {
            2 => {
                const st = ppu_status;
                ppu_status &= ~@as(u8, 0x80);
                ppu_w = 0;
                return st;
            },
            4 => return oam[@as(usize, oam_addr)],
            7 => {
                const a = ppu_addr & 0x3FFF;
                const inc: u16 = if ((ppu_ctrl & 0x04) != 0) 32 else 1;
                ppu_addr = (ppu_addr +% inc) & 0x3FFF;
                if (a >= 0x3F00) {
                    const pal = palette_ram[mirrorPaletteAddr(a)];
                    // Underlying nametable mirror fills the read buffer on real 2C02.
                    ppu_read_buf = vram[mirrorNametableAddr(a - 0x1000)];
                    return pal;
                }
                const prev = ppu_read_buf;
                ppu_read_buf = ppuReadMem(a);
                return prev;
            },
            else => return 0,
        }
    } else if (addr == 0x4016) {
        if (pad_strobe) {
            return pad1_buttons & 0x01;
        }
        const bit = pad1_shift & 0x01;
        pad1_shift = (pad1_shift >> 1) | 0x80;
        return bit;
    } else if (addr == 0x4017) {
        if (pad_strobe) {
            return pad2_buttons & 0x01;
        }
        const bit = pad2_shift & 0x01;
        pad2_shift = (pad2_shift >> 1) | 0x80;
        return bit;
    } else if (addr < 0x6000) {
        return 0; // APU / I/O omitted in v1
    } else if (addr < 0x8000) {
        return sram[@as(usize, addr - 0x6000)];
    } else {
        return cpuReadPrg(addr);
    }
}

// Side-effect-free memory peek matching cpuRead for exact cycle-cost prediction.
fn cpuPeek(addr: u16) u8 {
    if (addr < 0x2000) {
        return wram[@as(usize, addr) & 0x07FF];
    } else if (addr < 0x4000) {
        switch (addr & 0x0007) {
            2 => return ppu_status,
            4 => return oam[@as(usize, oam_addr)],
            7 => {
                const a = ppu_addr & 0x3FFF;
                if (a >= 0x3F00) {
                    return palette_ram[mirrorPaletteAddr(a)];
                }
                return ppu_read_buf;
            },
            else => return 0,
        }
    } else if (addr == 0x4016) {
        return if (pad_strobe) (pad1_buttons & 0x01) else (pad1_shift & 0x01);
    } else if (addr == 0x4017) {
        return if (pad_strobe) (pad2_buttons & 0x01) else (pad2_shift & 0x01);
    } else if (addr < 0x6000) {
        return 0;
    } else if (addr < 0x8000) {
        return sram[@as(usize, addr - 0x6000)];
    } else {
        return cpuReadPrg(addr);
    }
}

fn cpuWrite(addr: u16, val: u8) void {
    if (addr < 0x2000) {
        wram[@as(usize, addr) & 0x07FF] = val;
    } else if (addr < 0x4000) {
        switch (addr & 0x0007) {
            0 => {
                const prev_nmi = (ppu_ctrl & 0x80) != 0;
                ppu_ctrl = val;
                const now_nmi = (ppu_ctrl & 0x80) != 0;
                if (!prev_nmi and now_nmi and (ppu_status & 0x80) != 0) {
                    nmi_pending = true;
                }
            },
            1 => ppu_mask = val,
            3 => oam_addr = val,
            4 => {
                oam[@as(usize, oam_addr)] = val;
                oam_addr = oam_addr +% 1;
            },
            5 => {
                if (ppu_w == 0) {
                    ppu_scroll_x = val;
                    ppu_w = 1;
                } else {
                    ppu_scroll_y = val;
                    ppu_w = 0;
                }
            },
            6 => {
                if (ppu_w == 0) {
                    ppu_addr = (ppu_addr & 0x00FF) | (@as(u16, val & 0x3F) << 8);
                    ppu_w = 1;
                } else {
                    ppu_addr = (ppu_addr & 0xFF00) | @as(u16, val);
                    ppu_w = 0;
                }
            },
            7 => {
                ppuWriteMem(ppu_addr & 0x3FFF, val);
                const inc: u16 = if ((ppu_ctrl & 0x04) != 0) 32 else 1;
                ppu_addr = (ppu_addr +% inc) & 0x3FFF;
            },
            else => {},
        }
    } else if (addr == 0x4014) {
        const base: u16 = @as(u16, val) << 8;
        var i: u16 = 0;
        while (i < 256) : (i += 1) {
            oam[@as(usize, oam_addr)] = cpuRead(base +% i);
            oam_addr = oam_addr +% 1;
        }
        stall_cycles += 513 + @as(u32, @truncate(total_cycles & 1));
    } else if (addr == 0x4016) {
        const new_strobe = (val & 0x01) != 0;
        if (new_strobe or (pad_strobe and !new_strobe)) {
            pad1_shift = pad1_buttons;
            pad2_shift = pad2_buttons;
        }
        pad_strobe = new_strobe;
    } else if (addr < 0x6000) {
        // APU / unused I/O ignored in v1.
    } else if (addr < 0x8000) {
        sram[@as(usize, addr - 0x6000)] = val;
    } else {
        cpuWriteMapper(addr, val);
    }
}

inline fn cpuRead16(addr: u16) u16 {
    const lo: u16 = cpuRead(addr);
    const hi: u16 = cpuRead(addr +% 1);
    return lo | (hi << 8);
}

inline fn cpuRead16PageWrap(addr: u16) u16 {
    const lo: u16 = cpuRead(addr);
    const hi_addr: u16 = (addr & 0xFF00) | ((addr +% 1) & 0x00FF);
    const hi: u16 = cpuRead(hi_addr);
    return lo | (hi << 8);
}

inline fn cpuRead16Zp(addr: u8) u16 {
    const lo: u16 = cpuRead(addr);
    const hi: u16 = cpuRead(addr +% 1);
    return lo | (hi << 8);
}

inline fn push8(val: u8) void {
    cpuWrite(0x0100 | @as(u16, reg_sp), val);
    reg_sp = reg_sp -% 1;
}

inline fn pop8() u8 {
    reg_sp = reg_sp +% 1;
    return cpuRead(0x0100 | @as(u16, reg_sp));
}

inline fn push16(val: u16) void {
    push8(@truncate(val >> 8));
    push8(@truncate(val & 0xFF));
}

inline fn pop16() u16 {
    const lo: u16 = pop8();
    const hi: u16 = pop8();
    return lo | (hi << 8);
}

inline fn fetch8() u8 {
    const v = cpuRead(reg_pc);
    reg_pc = reg_pc +% 1;
    return v;
}

inline fn fetch16() u16 {
    const lo: u16 = fetch8();
    const hi: u16 = fetch8();
    return lo | (hi << 8);
}

// Ricoh 2A03 binary ADC/SBC (decimal mode D flag intentionally ignored!).
fn opAdc(val: u8) void {
    const carry: u16 = if (getFlag(FLAG_C)) 1 else 0;
    const sum: u16 = @as(u16, reg_a) + @as(u16, val) + carry;
    const res: u8 = @truncate(sum);
    setFlag(FLAG_C, sum > 0xFF);
    setFlag(FLAG_V, ((~(reg_a ^ val)) & (reg_a ^ res) & 0x80) != 0);
    reg_a = res;
    setZN(res);
}

inline fn opSbc(val: u8) void {
    opAdc(val ^ 0xFF);
}

inline fn opCmp(reg_val: u8, mem_val: u8) void {
    setFlag(FLAG_C, reg_val >= mem_val);
    setZN(reg_val -% mem_val);
}

inline fn opAslVal(val: u8) u8 {
    setFlag(FLAG_C, (val & 0x80) != 0);
    const res = val << 1;
    setZN(res);
    return res;
}

inline fn opLsrVal(val: u8) u8 {
    setFlag(FLAG_C, (val & 0x01) != 0);
    const res = val >> 1;
    setZN(res);
    return res;
}

inline fn opRolVal(val: u8) u8 {
    const c: u8 = if (getFlag(FLAG_C)) 1 else 0;
    setFlag(FLAG_C, (val & 0x80) != 0);
    const res = (val << 1) | c;
    setZN(res);
    return res;
}

inline fn opRorVal(val: u8) u8 {
    const c: u8 = if (getFlag(FLAG_C)) 0x80 else 0;
    setFlag(FLAG_C, (val & 0x01) != 0);
    const res = (val >> 1) | c;
    setZN(res);
    return res;
}

inline fn opBit(val: u8) void {
    setFlag(FLAG_Z, (reg_a & val) == 0);
    setFlag(FLAG_N, (val & 0x80) != 0);
    setFlag(FLAG_V, (val & 0x40) != 0);
}

inline fn opBranch(cond: bool) u32 {
    const rel: i8 = @bitCast(fetch8());
    if (!cond) return 2;
    const old_pc = reg_pc;
    const target: u16 = @bitCast(@as(i16, @bitCast(old_pc)) +% @as(i16, rel));
    reg_pc = target;
    return if ((old_pc & 0xFF00) != (target & 0xFF00)) 4 else 3;
}

inline fn addrZp() u16 {
    return @as(u16, fetch8());
}

inline fn addrZpX() u16 {
    return @as(u16, fetch8() +% reg_x);
}

inline fn addrZpY() u16 {
    return @as(u16, fetch8() +% reg_y);
}

inline fn addrAbs() u16 {
    return fetch16();
}

const AddrResult = struct { addr: u16, crossed: bool };

inline fn addrAbsX() AddrResult {
    const base = fetch16();
    const addr = base +% @as(u16, reg_x);
    return .{ .addr = addr, .crossed = (base & 0xFF00) != (addr & 0xFF00) };
}

inline fn addrAbsY() AddrResult {
    const base = fetch16();
    const addr = base +% @as(u16, reg_y);
    return .{ .addr = addr, .crossed = (base & 0xFF00) != (addr & 0xFF00) };
}

inline fn addrIzX() u16 {
    const zp = fetch8() +% reg_x;
    return cpuRead16Zp(zp);
}

inline fn addrIzY() AddrResult {
    const zp = fetch8();
    const base = cpuRead16Zp(zp);
    const addr = base +% @as(u16, reg_y);
    return .{ .addr = addr, .crossed = (base & 0xFF00) != (addr & 0xFF00) };
}

fn serviceNmi() u32 {
    nmi_pending = false;
    push16(reg_pc);
    push8((reg_p & ~FLAG_B) | FLAG_U);
    setFlag(FLAG_I, true);
    reg_pc = cpuRead16(0xFFFA);
    return 7;
}

fn serviceIrq() u32 {
    irq_pending = false;
    push16(reg_pc);
    push8((reg_p & ~FLAG_B) | FLAG_U);
    setFlag(FLAG_I, true);
    reg_pc = cpuRead16(0xFFFE);
    return 7;
}

inline fn peekBranchCycles(cond: bool) u32 {
    if (!cond) return 2;
    const rel: i8 = @bitCast(cpuPeek(reg_pc +% 1));
    const old_pc: u16 = reg_pc +% 2;
    const target: u16 = @bitCast(@as(i16, @bitCast(old_pc)) +% @as(i16, rel));
    return if ((old_pc & 0xFF00) != (target & 0xFF00)) 4 else 3;
}

inline fn peekAbsIndexedCrossed(idx: u8) bool {
    const lo: u16 = cpuPeek(reg_pc +% 1);
    const hi: u16 = cpuPeek(reg_pc +% 2);
    const base: u16 = lo | (hi << 8);
    const addr: u16 = base +% @as(u16, idx);
    return (base & 0xFF00) != (addr & 0xFF00);
}

inline fn peekIzYCrossed() bool {
    const zp: u8 = cpuPeek(reg_pc +% 1);
    const lo: u16 = cpuPeek(zp);
    const hi: u16 = cpuPeek(zp +% 1);
    const base: u16 = lo | (hi << 8);
    const addr: u16 = base +% @as(u16, reg_y);
    return (base & 0xFF00) != (addr & 0xFF00);
}

// Predict exact cycle cost of the next execOneInstruction() call with zero side effects.
fn peekNextStepCycles() u32 {
    if (nmi_pending) return 7;
    if (irq_pending and !getFlag(FLAG_I)) return 7;
    const op = cpuPeek(reg_pc);
    return switch (op) {
        // 7 cycles
        0x00, 0x1E, 0x5E, 0x3E, 0x7E, 0xFE, 0xDE => 7,
        // 6 cycles
        0x20, 0x40, 0x60,
        0x01, 0x21, 0x41, 0x61, 0xE1, 0xC1, 0xA1, 0x81, 0x91,
        0x16, 0x56, 0x36, 0x76, 0xF6, 0xD6,
        0x0E, 0x4E, 0x2E, 0x6E, 0xEE, 0xCE,
        => 6,
        // 5 cycles
        0x6C,
        0x06, 0x46, 0x26, 0x66, 0xE6, 0xC6,
        0x9D, 0x99,
        => 5,
        // 4 cycles
        0x15, 0x35, 0x55, 0x75, 0xF5, 0xD5, 0xB5, 0x95, 0xB6, 0xB4, 0x96, 0x94,
        0x0D, 0x2D, 0x4D, 0x6D, 0xED, 0xCD, 0xEC, 0xCC, 0x2C, 0xAD, 0xAE, 0xAC, 0x8D, 0x8E, 0x8C,
        0x68, 0x28,
        => 4,
        // 3 cycles
        0x4C,
        0x05, 0x25, 0x45, 0x65, 0xE5, 0xC5, 0xE4, 0xC4, 0x24, 0xA5, 0xA6, 0xA4, 0x85, 0x86, 0x84,
        0x48, 0x08,
        => 3,
        // 2 cycles
        0x09, 0x29, 0x49, 0x69, 0xE9, 0xC9, 0xE0, 0xC0, 0xA9, 0xA2, 0xA0,
        0x0A, 0x4A, 0x2A, 0x6A,
        0xE8, 0xC8, 0xCA, 0x88,
        0xAA, 0xA8, 0x8A, 0x98, 0xBA, 0x9A,
        0x18, 0x38, 0x58, 0x78, 0xB8, 0xD8, 0xF8,
        0xEA,
        => 2,
        // Page-cross 4/5 cycles (abs,X)
        0x1D, 0x3D, 0x5D, 0x7D, 0xFD, 0xDD, 0xBD, 0xBC => if (peekAbsIndexedCrossed(reg_x)) 5 else 4,
        // Page-cross 4/5 cycles (abs,Y)
        0x19, 0x39, 0x59, 0x79, 0xF9, 0xD9, 0xB9, 0xBE => if (peekAbsIndexedCrossed(reg_y)) 5 else 4,
        // Page-cross 5/6 cycles ((ind),Y)
        0x11, 0x31, 0x51, 0x71, 0xF1, 0xD1, 0xB1 => if (peekIzYCrossed()) 6 else 5,
        // Branches 2/3/4 cycles
        0x10 => peekBranchCycles(!getFlag(FLAG_N)),
        0x30 => peekBranchCycles(getFlag(FLAG_N)),
        0x50 => peekBranchCycles(!getFlag(FLAG_V)),
        0x70 => peekBranchCycles(getFlag(FLAG_V)),
        0x90 => peekBranchCycles(!getFlag(FLAG_C)),
        0xB0 => peekBranchCycles(getFlag(FLAG_C)),
        0xD0 => peekBranchCycles(!getFlag(FLAG_Z)),
        0xF0 => peekBranchCycles(getFlag(FLAG_Z)),
        // Illegal opcode halts with 0 cycles
        else => 0,
    };
}

fn execOneInstruction() u32 {
    if (nmi_pending) {
        return serviceNmi();
    }
    if (irq_pending and !getFlag(FLAG_I)) {
        return serviceIrq();
    }

    const op_pc = reg_pc;
    const op = fetch8();
    switch (op) {
        // --- BRK / RTI / RTS / JSR / JMP ---
        0x00 => { // BRK
            reg_pc = reg_pc +% 1;
            push16(reg_pc);
            push8(reg_p | FLAG_B | FLAG_U);
            setFlag(FLAG_I, true);
            reg_pc = cpuRead16(0xFFFE);
            return 7;
        },
        0x20 => { // JSR abs
            const target = fetch16();
            push16(reg_pc -% 1);
            reg_pc = target;
            return 6;
        },
        0x40 => { // RTI
            reg_p = (pop8() & ~FLAG_B) | FLAG_U;
            reg_pc = pop16();
            return 6;
        },
        0x60 => { // RTS
            reg_pc = pop16() +% 1;
            return 6;
        },
        0x4C => { // JMP abs
            reg_pc = fetch16();
            return 3;
        },
        0x6C => { // JMP (ind) with authentic NMOS 6502 page-wrap bug
            const ptr = fetch16();
            reg_pc = cpuRead16PageWrap(ptr);
            return 5;
        },

        // --- ORA ---
        0x09 => { reg_a |= fetch8(); setZN(reg_a); return 2; },
        0x05 => { reg_a |= cpuRead(addrZp()); setZN(reg_a); return 3; },
        0x15 => { reg_a |= cpuRead(addrZpX()); setZN(reg_a); return 4; },
        0x0D => { reg_a |= cpuRead(addrAbs()); setZN(reg_a); return 4; },
        0x1D => { const r = addrAbsX(); reg_a |= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 5 else 4; },
        0x19 => { const r = addrAbsY(); reg_a |= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 5 else 4; },
        0x01 => { reg_a |= cpuRead(addrIzX()); setZN(reg_a); return 6; },
        0x11 => { const r = addrIzY(); reg_a |= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 6 else 5; },

        // --- AND ---
        0x29 => { reg_a &= fetch8(); setZN(reg_a); return 2; },
        0x25 => { reg_a &= cpuRead(addrZp()); setZN(reg_a); return 3; },
        0x35 => { reg_a &= cpuRead(addrZpX()); setZN(reg_a); return 4; },
        0x2D => { reg_a &= cpuRead(addrAbs()); setZN(reg_a); return 4; },
        0x3D => { const r = addrAbsX(); reg_a &= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 5 else 4; },
        0x39 => { const r = addrAbsY(); reg_a &= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 5 else 4; },
        0x21 => { reg_a &= cpuRead(addrIzX()); setZN(reg_a); return 6; },
        0x31 => { const r = addrIzY(); reg_a &= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 6 else 5; },

        // --- EOR ---
        0x49 => { reg_a ^= fetch8(); setZN(reg_a); return 2; },
        0x45 => { reg_a ^= cpuRead(addrZp()); setZN(reg_a); return 3; },
        0x55 => { reg_a ^= cpuRead(addrZpX()); setZN(reg_a); return 4; },
        0x4D => { reg_a ^= cpuRead(addrAbs()); setZN(reg_a); return 4; },
        0x5D => { const r = addrAbsX(); reg_a ^= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 5 else 4; },
        0x59 => { const r = addrAbsY(); reg_a ^= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 5 else 4; },
        0x41 => { reg_a ^= cpuRead(addrIzX()); setZN(reg_a); return 6; },
        0x51 => { const r = addrIzY(); reg_a ^= cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 6 else 5; },

        // --- ADC ---
        0x69 => { opAdc(fetch8()); return 2; },
        0x65 => { opAdc(cpuRead(addrZp())); return 3; },
        0x75 => { opAdc(cpuRead(addrZpX())); return 4; },
        0x6D => { opAdc(cpuRead(addrAbs())); return 4; },
        0x7D => { const r = addrAbsX(); opAdc(cpuRead(r.addr)); return if (r.crossed) 5 else 4; },
        0x79 => { const r = addrAbsY(); opAdc(cpuRead(r.addr)); return if (r.crossed) 5 else 4; },
        0x61 => { opAdc(cpuRead(addrIzX())); return 6; },
        0x71 => { const r = addrIzY(); opAdc(cpuRead(r.addr)); return if (r.crossed) 6 else 5; },

        // --- SBC ---
        0xE9 => { opSbc(fetch8()); return 2; },
        0xE5 => { opSbc(cpuRead(addrZp())); return 3; },
        0xF5 => { opSbc(cpuRead(addrZpX())); return 4; },
        0xED => { opSbc(cpuRead(addrAbs())); return 4; },
        0xFD => { const r = addrAbsX(); opSbc(cpuRead(r.addr)); return if (r.crossed) 5 else 4; },
        0xF9 => { const r = addrAbsY(); opSbc(cpuRead(r.addr)); return if (r.crossed) 5 else 4; },
        0xE1 => { opSbc(cpuRead(addrIzX())); return 6; },
        0xF1 => { const r = addrIzY(); opSbc(cpuRead(r.addr)); return if (r.crossed) 6 else 5; },

        // --- CMP ---
        0xC9 => { opCmp(reg_a, fetch8()); return 2; },
        0xC5 => { opCmp(reg_a, cpuRead(addrZp())); return 3; },
        0xD5 => { opCmp(reg_a, cpuRead(addrZpX())); return 4; },
        0xCD => { opCmp(reg_a, cpuRead(addrAbs())); return 4; },
        0xDD => { const r = addrAbsX(); opCmp(reg_a, cpuRead(r.addr)); return if (r.crossed) 5 else 4; },
        0xD9 => { const r = addrAbsY(); opCmp(reg_a, cpuRead(r.addr)); return if (r.crossed) 5 else 4; },
        0xC1 => { opCmp(reg_a, cpuRead(addrIzX())); return 6; },
        0xD1 => { const r = addrIzY(); opCmp(reg_a, cpuRead(r.addr)); return if (r.crossed) 6 else 5; },

        // --- CPX / CPY ---
        0xE0 => { opCmp(reg_x, fetch8()); return 2; },
        0xE4 => { opCmp(reg_x, cpuRead(addrZp())); return 3; },
        0xEC => { opCmp(reg_x, cpuRead(addrAbs())); return 4; },
        0xC0 => { opCmp(reg_y, fetch8()); return 2; },
        0xC4 => { opCmp(reg_y, cpuRead(addrZp())); return 3; },
        0xCC => { opCmp(reg_y, cpuRead(addrAbs())); return 4; },

        // --- BIT ---
        0x24 => { opBit(cpuRead(addrZp())); return 3; },
        0x2C => { opBit(cpuRead(addrAbs())); return 4; },

        // --- ASL ---
        0x0A => { reg_a = opAslVal(reg_a); return 2; },
        0x06 => { const a = addrZp(); cpuWrite(a, opAslVal(cpuRead(a))); return 5; },
        0x16 => { const a = addrZpX(); cpuWrite(a, opAslVal(cpuRead(a))); return 6; },
        0x0E => { const a = addrAbs(); cpuWrite(a, opAslVal(cpuRead(a))); return 6; },
        0x1E => { const r = addrAbsX(); cpuWrite(r.addr, opAslVal(cpuRead(r.addr))); return 7; },

        // --- LSR ---
        0x4A => { reg_a = opLsrVal(reg_a); return 2; },
        0x46 => { const a = addrZp(); cpuWrite(a, opLsrVal(cpuRead(a))); return 5; },
        0x56 => { const a = addrZpX(); cpuWrite(a, opLsrVal(cpuRead(a))); return 6; },
        0x4E => { const a = addrAbs(); cpuWrite(a, opLsrVal(cpuRead(a))); return 6; },
        0x5E => { const r = addrAbsX(); cpuWrite(r.addr, opLsrVal(cpuRead(r.addr))); return 7; },

        // --- ROL ---
        0x2A => { reg_a = opRolVal(reg_a); return 2; },
        0x26 => { const a = addrZp(); cpuWrite(a, opRolVal(cpuRead(a))); return 5; },
        0x36 => { const a = addrZpX(); cpuWrite(a, opRolVal(cpuRead(a))); return 6; },
        0x2E => { const a = addrAbs(); cpuWrite(a, opRolVal(cpuRead(a))); return 6; },
        0x3E => { const r = addrAbsX(); cpuWrite(r.addr, opRolVal(cpuRead(r.addr))); return 7; },

        // --- ROR ---
        0x6A => { reg_a = opRorVal(reg_a); return 2; },
        0x66 => { const a = addrZp(); cpuWrite(a, opRorVal(cpuRead(a))); return 5; },
        0x76 => { const a = addrZpX(); cpuWrite(a, opRorVal(cpuRead(a))); return 6; },
        0x6E => { const a = addrAbs(); cpuWrite(a, opRorVal(cpuRead(a))); return 6; },
        0x7E => { const r = addrAbsX(); cpuWrite(r.addr, opRorVal(cpuRead(r.addr))); return 7; },

        // --- LDA ---
        0xA9 => { reg_a = fetch8(); setZN(reg_a); return 2; },
        0xA5 => { reg_a = cpuRead(addrZp()); setZN(reg_a); return 3; },
        0xB5 => { reg_a = cpuRead(addrZpX()); setZN(reg_a); return 4; },
        0xAD => { reg_a = cpuRead(addrAbs()); setZN(reg_a); return 4; },
        0xBD => { const r = addrAbsX(); reg_a = cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 5 else 4; },
        0xB9 => { const r = addrAbsY(); reg_a = cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 5 else 4; },
        0xA1 => { reg_a = cpuRead(addrIzX()); setZN(reg_a); return 6; },
        0xB1 => { const r = addrIzY(); reg_a = cpuRead(r.addr); setZN(reg_a); return if (r.crossed) 6 else 5; },

        // --- LDX ---
        0xA2 => { reg_x = fetch8(); setZN(reg_x); return 2; },
        0xA6 => { reg_x = cpuRead(addrZp()); setZN(reg_x); return 3; },
        0xB6 => { reg_x = cpuRead(addrZpY()); setZN(reg_x); return 4; },
        0xAE => { reg_x = cpuRead(addrAbs()); setZN(reg_x); return 4; },
        0xBE => { const r = addrAbsY(); reg_x = cpuRead(r.addr); setZN(reg_x); return if (r.crossed) 5 else 4; },

        // --- LDY ---
        0xA0 => { reg_y = fetch8(); setZN(reg_y); return 2; },
        0xA4 => { reg_y = cpuRead(addrZp()); setZN(reg_y); return 3; },
        0xB4 => { reg_y = cpuRead(addrZpX()); setZN(reg_y); return 4; },
        0xAC => { reg_y = cpuRead(addrAbs()); setZN(reg_y); return 4; },
        0xBC => { const r = addrAbsX(); reg_y = cpuRead(r.addr); setZN(reg_y); return if (r.crossed) 5 else 4; },

        // --- STA ---
        0x85 => { cpuWrite(addrZp(), reg_a); return 3; },
        0x95 => { cpuWrite(addrZpX(), reg_a); return 4; },
        0x8D => { cpuWrite(addrAbs(), reg_a); return 4; },
        0x9D => { const r = addrAbsX(); cpuWrite(r.addr, reg_a); return 5; },
        0x99 => { const r = addrAbsY(); cpuWrite(r.addr, reg_a); return 5; },
        0x81 => { cpuWrite(addrIzX(), reg_a); return 6; },
        0x91 => { const r = addrIzY(); cpuWrite(r.addr, reg_a); return 6; },

        // --- STX ---
        0x86 => { cpuWrite(addrZp(), reg_x); return 3; },
        0x96 => { cpuWrite(addrZpY(), reg_x); return 4; },
        0x8E => { cpuWrite(addrAbs(), reg_x); return 4; },

        // --- STY ---
        0x84 => { cpuWrite(addrZp(), reg_y); return 3; },
        0x94 => { cpuWrite(addrZpX(), reg_y); return 4; },
        0x8C => { cpuWrite(addrAbs(), reg_y); return 4; },

        // --- INC / DEC ---
        0xE6 => { const a = addrZp(); const v = cpuRead(a) +% 1; cpuWrite(a, v); setZN(v); return 5; },
        0xF6 => { const a = addrZpX(); const v = cpuRead(a) +% 1; cpuWrite(a, v); setZN(v); return 6; },
        0xEE => { const a = addrAbs(); const v = cpuRead(a) +% 1; cpuWrite(a, v); setZN(v); return 6; },
        0xFE => { const r = addrAbsX(); const v = cpuRead(r.addr) +% 1; cpuWrite(r.addr, v); setZN(v); return 7; },
        0xC6 => { const a = addrZp(); const v = cpuRead(a) -% 1; cpuWrite(a, v); setZN(v); return 5; },
        0xD6 => { const a = addrZpX(); const v = cpuRead(a) -% 1; cpuWrite(a, v); setZN(v); return 6; },
        0xCE => { const a = addrAbs(); const v = cpuRead(a) -% 1; cpuWrite(a, v); setZN(v); return 6; },
        0xDE => { const r = addrAbsX(); const v = cpuRead(r.addr) -% 1; cpuWrite(r.addr, v); setZN(v); return 7; },

        // --- Register Inc/Dec ---
        0xE8 => { reg_x = reg_x +% 1; setZN(reg_x); return 2; }, // INX
        0xC8 => { reg_y = reg_y +% 1; setZN(reg_y); return 2; }, // INY
        0xCA => { reg_x = reg_x -% 1; setZN(reg_x); return 2; }, // DEX
        0x88 => { reg_y = reg_y -% 1; setZN(reg_y); return 2; }, // DEY

        // --- Transfers ---
        0xAA => { reg_x = reg_a; setZN(reg_x); return 2; }, // TAX
        0xA8 => { reg_y = reg_a; setZN(reg_y); return 2; }, // TAY
        0x8A => { reg_a = reg_x; setZN(reg_a); return 2; }, // TXA
        0x98 => { reg_a = reg_y; setZN(reg_a); return 2; }, // TYA
        0xBA => { reg_x = reg_sp; setZN(reg_x); return 2; }, // TSX
        0x9A => { reg_sp = reg_x; return 2; }, // TXS

        // --- Stack ---
        0x48 => { push8(reg_a); return 3; }, // PHA
        0x08 => { push8(reg_p | FLAG_B | FLAG_U); return 3; }, // PHP
        0x68 => { reg_a = pop8(); setZN(reg_a); return 4; }, // PLA
        0x28 => { reg_p = (pop8() & ~FLAG_B) | FLAG_U; return 4; }, // PLP

        // --- Branches ---
        0x10 => return opBranch(!getFlag(FLAG_N)), // BPL
        0x30 => return opBranch(getFlag(FLAG_N)), // BMI
        0x50 => return opBranch(!getFlag(FLAG_V)), // BVC
        0x70 => return opBranch(getFlag(FLAG_V)), // BVS
        0x90 => return opBranch(!getFlag(FLAG_C)), // BCC
        0xB0 => return opBranch(getFlag(FLAG_C)), // BCS
        0xD0 => return opBranch(!getFlag(FLAG_Z)), // BNE
        0xF0 => return opBranch(getFlag(FLAG_Z)), // BEQ

        // --- Flags ---
        0x18 => { setFlag(FLAG_C, false); return 2; }, // CLC
        0x38 => { setFlag(FLAG_C, true); return 2; }, // SEC
        0x58 => { setFlag(FLAG_I, false); return 2; }, // CLI
        0x78 => { setFlag(FLAG_I, true); return 2; }, // SEI
        0xB8 => { setFlag(FLAG_V, false); return 2; }, // CLV
        0xD8 => { setFlag(FLAG_D, false); return 2; }, // CLD
        0xF8 => { setFlag(FLAG_D, true); return 2; }, // SED

        // --- NOP ---
        0xEA => return 2,

        // Illegal/unofficial opcodes halt deterministically with exact PC reported.
        else => {
            reg_pc = op_pc;
            halted = true;
            last_error = ERR_ILLEGAL_OPCODE;
            return 0;
        },
    }
}

fn renderScanline(y: u32) void {
    if (y >= FB_HEIGHT) return;

    const show_bg = (ppu_mask & 0x08) != 0;
    const show_sprites = (ppu_mask & 0x10) != 0;
    const show_bg_left = (ppu_mask & 0x02) != 0;
    const show_sprites_left = (ppu_mask & 0x04) != 0;
    const grey_mask: u8 = if ((ppu_mask & 0x01) != 0) 0x30 else 0x3F;
    const bg_table: u16 = if ((ppu_ctrl & 0x10) != 0) 0x1000 else 0x0000;
    const spr_table_8x8: u16 = if ((ppu_ctrl & 0x08) != 0) 0x1000 else 0x0000;
    const tall_sprites = (ppu_ctrl & 0x20) != 0;
    const spr_height: u32 = if (tall_sprites) 16 else 8;

    const universal_bg = palette_ram[0] & grey_mask;
    const base_nt_x: u32 = if ((ppu_ctrl & 0x01) != 0) 256 else 0;
    const base_nt_y: u32 = if ((ppu_ctrl & 0x02) != 0) 240 else 0;
    const total_y: u32 = (base_nt_y + @as(u32, ppu_scroll_y) + y) % 480;
    const nt_y: u16 = @truncate(total_y / 240);
    const local_y: u32 = total_y % 240;
    const tile_y: u16 = @truncate(local_y >> 3);
    const fine_y: u16 = @truncate(local_y & 7);

    var bg_opaque: [FB_WIDTH]bool = [_]bool{false} ** FB_WIDTH;
    var row_colors: [FB_WIDTH]u8 = [_]u8{universal_bg} ** FB_WIDTH;

    if (show_bg) {
        var x: u32 = 0;
        while (x < FB_WIDTH) : (x += 1) {
            if (x < 8 and !show_bg_left) continue;
            const total_x: u32 = (base_nt_x + @as(u32, ppu_scroll_x) + x) & 511;
            const nt_x: u16 = @truncate(total_x >> 8);
            const local_x: u32 = total_x & 255;
            const tile_x: u16 = @truncate(local_x >> 3);
            const fine_x: u3 = @truncate(local_x & 7);

            const nt_idx: u16 = (nt_y << 1) | nt_x;
            const nt_base: u16 = 0x2000 + nt_idx * 0x0400;
            const tile_id: u16 = ppuReadMem(nt_base + tile_y * 32 + tile_x);
            const attr_addr: u16 = nt_base + 0x03C0 + ((tile_y >> 2) * 8) + (tile_x >> 2);
            const attr_byte: u8 = ppuReadMem(attr_addr);
            const shift: u3 = @truncate(((tile_y & 2) << 1) | (tile_x & 2));
            const pal_idx: u16 = (attr_byte >> shift) & 0x03;

            const pat_addr: u16 = bg_table + tile_id * 16 + fine_y;
            const p_lo: u8 = ppuReadMem(pat_addr);
            const p_hi: u8 = ppuReadMem(pat_addr + 8);
            const bit: u3 = 7 - fine_x;
            const color_idx: u16 = ((@as(u16, (p_hi >> bit) & 1)) << 1) | @as(u16, (p_lo >> bit) & 1);
            if (color_idx != 0) {
                bg_opaque[x] = true;
                row_colors[x] = palette_ram[mirrorPaletteAddr(0x3F00 + (pal_idx << 2) + color_idx)] & grey_mask;
            }
        }
    }

    if (show_sprites) {
        var found: [8]usize = undefined;
        var count: usize = 0;
        var idx: usize = 0;
        while (idx < 64) : (idx += 1) {
            const spr_y: u32 = @as(u32, oam[idx * 4]) + 1;
            if (y >= spr_y and y < spr_y + spr_height) {
                if (count < 8) {
                    found[count] = idx;
                    count += 1;
                } else {
                    ppu_status |= 0x20; // sprite overflow
                    break;
                }
            }
        }

        // Draw in reverse priority order so lower OAM index wins.
        var k: usize = count;
        while (k > 0) {
            k -= 1;
            const spr_idx = found[k];
            const spr_y: u32 = @as(u32, oam[spr_idx * 4]) + 1;
            const tile_raw: u8 = oam[spr_idx * 4 + 1];
            const attr: u8 = oam[spr_idx * 4 + 2];
            const spr_x: u32 = oam[spr_idx * 4 + 3];

            const pal_idx: u16 = @as(u16, attr & 0x03);
            const behind_bg = (attr & 0x20) != 0;
            const flip_h = (attr & 0x40) != 0;
            const flip_v = (attr & 0x80) != 0;

            var sy: u32 = y - spr_y;
            if (flip_v) sy = (spr_height - 1) - sy;

            var pat_addr: u16 = 0;
            if (tall_sprites) {
                const table: u16 = if ((tile_raw & 0x01) != 0) 0x1000 else 0x0000;
                const base_tile: u16 = @as(u16, tile_raw & 0xFE) + @as(u16, if (sy >= 8) 1 else 0);
                pat_addr = table + base_tile * 16 + @as(u16, @truncate(sy & 7));
            } else {
                pat_addr = spr_table_8x8 + @as(u16, tile_raw) * 16 + @as(u16, @truncate(sy));
            }
            const p_lo: u8 = ppuReadMem(pat_addr);
            const p_hi: u8 = ppuReadMem(pat_addr + 8);

            var sx: u32 = 0;
            while (sx < 8) : (sx += 1) {
                const px: u32 = spr_x + sx;
                if (px >= FB_WIDTH) continue;
                if (px < 8 and !show_sprites_left) continue;
                const col: u3 = if (flip_h) @truncate(sx) else @truncate(7 - sx);
                const color_idx: u16 = ((@as(u16, (p_hi >> col) & 1)) << 1) | @as(u16, (p_lo >> col) & 1);
                if (color_idx == 0) continue;

                // Sprite 0 hit check (authentic left/x=255 guards)
                if (spr_idx == 0 and show_bg and bg_opaque[px] and px < 255) {
                    if (px >= 8 or (show_bg_left and show_sprites_left)) {
                        ppu_status |= 0x40;
                    }
                }
                if (!behind_bg or !bg_opaque[px]) {
                    row_colors[px] = palette_ram[mirrorPaletteAddr(0x3F10 + (pal_idx << 2) + color_idx)] & grey_mask;
                }
            }
        }
    }

    var out_idx: usize = @as(usize, y) * FB_WIDTH * 4;
    var x: usize = 0;
    while (x < FB_WIDTH) : (x += 1) {
        const rgb = NTSC_PALETTE[row_colors[x] & 0x3F];
        if (fb_buf[out_idx] != rgb[0] or fb_buf[out_idx + 1] != rgb[1] or fb_buf[out_idx + 2] != rgb[2] or fb_buf[out_idx + 3] != 0xFF) {
            fb_buf[out_idx] = rgb[0];
            fb_buf[out_idx + 1] = rgb[1];
            fb_buf[out_idx + 2] = rgb[2];
            fb_buf[out_idx + 3] = 0xFF;
            frame_dirty = true;
        }
        out_idx += 4;
    }
}

// Advances PPU by `cpu_cycles * 3` dots; returns true when a frame boundary completes.
fn advancePpu(cpu_cycles: u32) bool {
    var completed = false;
    var dots = cpu_cycles * 3;
    while (dots > 0) {
        const rem = 341 - scanline_dot;
        if (dots < rem) {
            scanline_dot += dots;
            break;
        }
        dots -= rem;
        scanline_dot = 0;
        if (scanline < 240) {
            renderScanline(scanline);
        }
        scanline += 1;
        if (scanline == 241) {
            ppu_status |= 0x80;
            if ((ppu_ctrl & 0x80) != 0) {
                nmi_pending = true;
            }
        } else if (scanline >= 262) {
            scanline = 0;
            ppu_status &= ~@as(u8, 0xC0); // clear VBlank + sprite 0 hit
            ppu_status &= ~@as(u8, 0x20); // clear sprite overflow
            frame_count +%= 1;
            completed = true;
        }
    }
    return completed;
}

fn resetMachine(preserve_sram: bool) void {
    wram = [_]u8{0} ** WRAM_LEN;
    if (!preserve_sram) {
        sram = [_]u8{0} ** SRAM_LEN;
    }
    vram = [_]u8{0} ** VRAM_LEN;
    chr_ram = [_]u8{0} ** CHR_RAM_LEN;
    oam = [_]u8{0} ** OAM_LEN;
    palette_ram = [_]u8{0} ** PAL_LEN;
    fb_buf = [_]u8{0} ** FB_LEN;

    prg_bank = 0;
    chr_bank = 0;

    reg_a = 0;
    reg_x = 0;
    reg_y = 0;
    reg_sp = 0xFD;
    reg_p = 0x24;
    reg_pc = if (loaded) cpuRead16(0xFFFC) else 0xC000;
    total_cycles = 0;
    stall_cycles = 0;
    nmi_pending = false;
    irq_pending = false;

    ppu_ctrl = 0;
    ppu_mask = 0;
    ppu_status = 0;
    oam_addr = 0;
    ppu_scroll_x = 0;
    ppu_scroll_y = 0;
    ppu_addr = 0;
    ppu_w = 0;
    ppu_read_buf = 0;
    scanline = 0;
    scanline_dot = 0;

    pad1_shift = 0;
    pad2_shift = 0;
    pad_strobe = false;

    frame_count = 0;
    fuel_used = 0;
    halted = false;
    frame_dirty = false;
    last_error = ERR_NONE;
}

fn writeU32Le(dst: []u8, off: usize, val: u32) void {
    dst[off] = @truncate(val & 0xFF);
    dst[off + 1] = @truncate((val >> 8) & 0xFF);
    dst[off + 2] = @truncate((val >> 16) & 0xFF);
    dst[off + 3] = @truncate((val >> 24) & 0xFF);
}

fn readU32Le(src: []const u8, off: usize) u32 {
    return @as(u32, src[off]) |
        (@as(u32, src[off + 1]) << 8) |
        (@as(u32, src[off + 2]) << 16) |
        (@as(u32, src[off + 3]) << 24);
}

fn writeU64Le(dst: []u8, off: usize, val: u64) void {
    writeU32Le(dst, off, @truncate(val & 0xFFFFFFFF));
    writeU32Le(dst, off + 4, @truncate(val >> 32));
}

fn readU64Le(src: []const u8, off: usize) u64 {
    return @as(u64, readU32Le(src, off)) | (@as(u64, readU32Le(src, off + 4)) << 32);
}

fn computeStateChecksum(buf: []const u8) u32 {
    var hash: u32 = 0x811c9dc5;
    var i: usize = 0;
    while (i < buf.len) : (i += 1) {
        const b: u8 = if (i >= STATE_CHECKSUM_OFF and i < STATE_CHECKSUM_OFF + 4) 0 else buf[i];
        hash ^= @as(u32, b);
        hash *%= 0x01000193;
    }
    return hash;
}

inline fn failRomLoad(code: u32) u32 {
    if (!loaded) {
        last_error = code;
    }
    return code;
}

fn parseAndApplyRom(len: u32) u32 {
    if (len > ROM_CAP) {
        return failRomLoad(ERR_ROM_TOO_LARGE);
    }
    if (len < MIN_ROM_LEN) {
        if (len >= 4 and (rom_buf[0] != 0x4E or rom_buf[1] != 0x45 or rom_buf[2] != 0x53 or rom_buf[3] != 0x1A)) {
            return failRomLoad(ERR_INVALID_MAGIC);
        }
        return failRomLoad(ERR_TRUNCATED_ROM);
    }
    if (rom_buf[0] != 0x4E or rom_buf[1] != 0x45 or rom_buf[2] != 0x53 or rom_buf[3] != 0x1A) {
        return failRomLoad(ERR_INVALID_MAGIC);
    }

    const flags6 = rom_buf[6];
    const flags7 = rom_buf[7];
    const nes2 = (flags7 & 0x0C) == 0x08;

    if ((flags6 & 0x04) != 0) {
        return failRomLoad(ERR_UNSUPPORTED_TRAINER);
    }
    if ((flags6 & 0x08) != 0) {
        return failRomLoad(ERR_UNSUPPORTED_FLAGS);
    }
    if ((flags7 & 0x03) != 0) {
        return failRomLoad(ERR_UNSUPPORTED_FLAGS);
    }

    var mapper: u16 = @as(u16, flags6 >> 4) | @as(u16, flags7 & 0xF0);
    if (nes2) {
        mapper |= @as(u16, rom_buf[8] & 0x0F) << 8;
    }
    if (mapper != 0 and mapper != 2 and mapper != 3) {
        return failRomLoad(ERR_UNSUPPORTED_MAPPER);
    }

    var prg_bytes: u64 = 0;
    var chr_bytes: u64 = 0;
    if (nes2) {
        const prg_msb = rom_buf[9] & 0x0F;
        if (prg_msb == 0x0F) {
            const exp: u6 = @truncate((rom_buf[4] >> 2) & 0x3F);
            const mult: u64 = @as(u64, rom_buf[4] & 0x03) * 2 + 1;
            if (exp > 19) {
                return failRomLoad(ERR_NES2_UNSUPPORTED_SIZE);
            }
            prg_bytes = (@as(u64, 1) << exp) * mult;
        } else {
            const banks: u64 = (@as(u64, prg_msb) << 8) | @as(u64, rom_buf[4]);
            prg_bytes = banks * 16384;
        }

        const chr_msb = (rom_buf[9] >> 4) & 0x0F;
        if (chr_msb == 0x0F) {
            const exp: u6 = @truncate((rom_buf[5] >> 2) & 0x3F);
            const mult: u64 = @as(u64, rom_buf[5] & 0x03) * 2 + 1;
            if (exp > 19) {
                return failRomLoad(ERR_NES2_UNSUPPORTED_SIZE);
            }
            chr_bytes = (@as(u64, 1) << exp) * mult;
        } else {
            const banks: u64 = (@as(u64, chr_msb) << 8) | @as(u64, rom_buf[5]);
            chr_bytes = banks * 8192;
        }
    } else {
        prg_bytes = @as(u64, rom_buf[4]) * 16384;
        chr_bytes = @as(u64, rom_buf[5]) * 8192;
    }

    if (prg_bytes == 0) {
        return failRomLoad(ERR_TRUNCATED_ROM);
    }
    if (prg_bytes > ROM_CAP or chr_bytes > ROM_CAP) {
        return failRomLoad(ERR_ROM_TOO_LARGE);
    }
    if (prg_bytes < 16384 or (prg_bytes % 16384) != 0) {
        return failRomLoad(ERR_NES2_UNSUPPORTED_SIZE);
    }
    if (chr_bytes != 0 and (chr_bytes % 8192) != 0) {
        return failRomLoad(ERR_NES2_UNSUPPORTED_SIZE);
    }
    const required: u64 = 16 + prg_bytes + chr_bytes;
    if (required > @as(u64, len)) {
        return failRomLoad(ERR_TRUNCATED_ROM);
    }

    prg_offset = 16;
    prg_len = @intCast(prg_bytes);
    chr_offset = 16 + prg_len;
    chr_len = @intCast(chr_bytes);
    mapper_id = mapper;
    mirroring_vertical = (flags6 & 0x01) != 0;
    has_battery = (flags6 & 0x02) != 0;
    is_nes2 = nes2;
    num_prg_16k = @intCast(prg_bytes / 16384);
    num_chr_8k = @intCast(chr_bytes / 8192);
    loaded = true;
    resetMachine(false);
    return ERR_NONE;
}

// --- Plaza ABI v1 metadata export ---
export fn plaza_abi_version() u32 {
    return 1;
}

// --- NES core exports ---
export fn nes_get_rom_ptr() usize {
    return @intFromPtr(&rom_buf);
}

export fn nes_get_rom_cap() u32 {
    return @intCast(ROM_CAP);
}

export fn nes_get_fb_ptr() usize {
    return @intFromPtr(&fb_buf);
}

export fn nes_get_fb_len() u32 {
    return @intCast(FB_LEN);
}

export fn nes_get_sram_ptr() usize {
    return @intFromPtr(&sram);
}

export fn nes_get_sram_len() u32 {
    return @intCast(SRAM_LEN);
}

export fn nes_get_state_ptr() usize {
    return @intFromPtr(&state_buf);
}

export fn nes_get_state_len() u32 {
    return @intCast(STATE_LEN);
}

export fn nes_load_rom(len: u32) u32 {
    return parseAndApplyRom(len);
}

export fn nes_reset(preserve_sram: u32) void {
    if (!loaded) {
        last_error = ERR_NOT_LOADED;
        return;
    }
    resetMachine(preserve_sram != 0);
}

export fn nes_step_instruction() u32 {
    if (!loaded) {
        last_error = ERR_NOT_LOADED;
        return 0;
    }
    if (halted) {
        fuel_used = 0;
        frame_dirty = false;
        return 0;
    }
    last_error = ERR_NONE;
    frame_dirty = false;
    if (stall_cycles > 0) {
        stall_cycles -= 1;
        total_cycles +%= 1;
        fuel_used = 1;
        _ = advancePpu(1);
        return 1;
    }
    const cyc = execOneInstruction();
    if (cyc == 0) {
        fuel_used = 0;
        return 0;
    }
    total_cycles +%= cyc;
    fuel_used = cyc;
    _ = advancePpu(cyc);
    return cyc;
}

export fn nes_run_frame(max_fuel: u32) u32 {
    if (!loaded) {
        last_error = ERR_NOT_LOADED;
        return 0;
    }
    if (halted) {
        fuel_used = 0;
        frame_dirty = false;
        return 0;
    }

    if (max_fuel == 0) {
        fuel_used = 0;
        frame_dirty = false;
        last_error = ERR_FUEL_EXHAUSTED;
        return 0;
    }
    const budget: u32 = if (max_fuel > MAX_FUEL_PER_FRAME) MAX_FUEL_PER_FRAME else max_fuel;
    var used: u32 = 0;
    frame_dirty = false;
    last_error = ERR_NONE;

    while (true) {
        if (halted) break;
        if (used >= budget) {
            fuel_used = used;
            last_error = ERR_FUEL_EXHAUSTED;
            return 0;
        }
        if (stall_cycles > 0) {
            stall_cycles -= 1;
            used += 1;
            total_cycles +%= 1;
            if (advancePpu(1)) {
                fuel_used = used;
                last_error = ERR_NONE;
                return 1;
            }
            continue;
        }
        const next_cost = peekNextStepCycles();
        if (budget - used < next_cost) {
            fuel_used = used;
            last_error = ERR_FUEL_EXHAUSTED;
            return 0;
        }
        const cyc = execOneInstruction();
        if (cyc == 0) {
            fuel_used = used;
            return 0;
        }
        used += cyc;
        total_cycles +%= cyc;
        if (advancePpu(cyc)) {
            fuel_used = used;
            last_error = ERR_NONE;
            return 1;
        }
    }
    fuel_used = used;
    return 0;
}

export fn nes_set_input(pad1: u32, pad2: u32) void {
    pad1_buttons = @truncate(pad1 & 0xFF);
    pad2_buttons = @truncate(pad2 & 0xFF);
}

export fn nes_save_state() u32 {
    if (!loaded) {
        last_error = ERR_NOT_LOADED;
        return 0;
    }
    state_buf = [_]u8{0} ** STATE_LEN;
    @memcpy(state_buf[0..4], &STATE_MAGIC);
    writeU32Le(&state_buf, 4, STATE_VERSION);
    writeU32Le(&state_buf, 8, @intCast(STATE_LEN));

    state_buf[12] = reg_a;
    state_buf[13] = reg_x;
    state_buf[14] = reg_y;
    state_buf[15] = reg_sp;
    state_buf[16] = reg_p;
    state_buf[17] = @truncate(reg_pc & 0xFF);
    state_buf[18] = @truncate(reg_pc >> 8);
    state_buf[19] = prg_bank;
    state_buf[20] = chr_bank;
    state_buf[21] = ppu_ctrl;
    state_buf[22] = ppu_mask;
    state_buf[23] = ppu_status;
    state_buf[24] = oam_addr;
    state_buf[25] = ppu_scroll_x;
    state_buf[26] = ppu_scroll_y;
    state_buf[27] = @truncate(ppu_addr & 0xFF);
    state_buf[28] = @truncate(ppu_addr >> 8);
    state_buf[29] = ppu_w;
    state_buf[30] = ppu_read_buf;
    state_buf[31] = pad1_buttons;
    state_buf[32] = pad2_buttons;
    state_buf[33] = pad1_shift;
    state_buf[34] = pad2_shift;
    state_buf[35] = if (pad_strobe) 1 else 0;
    state_buf[36] = if (nmi_pending) 1 else 0;
    state_buf[37] = if (irq_pending) 1 else 0;
    state_buf[38] = if (halted) 1 else 0;
    state_buf[39] = if (frame_dirty) 1 else 0;

    writeU64Le(&state_buf, 40, total_cycles);
    writeU32Le(&state_buf, 48, stall_cycles);
    writeU32Le(&state_buf, 52, scanline);
    writeU32Le(&state_buf, 56, scanline_dot);
    writeU32Le(&state_buf, 60, frame_count);
    writeU32Le(&state_buf, 64, fuel_used);
    writeU32Le(&state_buf, 68, last_error);

    var off: usize = STATE_HEADER_LEN;
    @memcpy(state_buf[off .. off + WRAM_LEN], &wram);
    off += WRAM_LEN;
    @memcpy(state_buf[off .. off + SRAM_LEN], &sram);
    off += SRAM_LEN;
    @memcpy(state_buf[off .. off + VRAM_LEN], &vram);
    off += VRAM_LEN;
    @memcpy(state_buf[off .. off + CHR_RAM_LEN], &chr_ram);
    off += CHR_RAM_LEN;
    @memcpy(state_buf[off .. off + OAM_LEN], &oam);
    off += OAM_LEN;
    @memcpy(state_buf[off .. off + PAL_LEN], &palette_ram);
    off += PAL_LEN;
    @memcpy(state_buf[off .. off + FB_LEN], &fb_buf);
    writeU32Le(&state_buf, STATE_CHECKSUM_OFF, computeStateChecksum(&state_buf));
    return @intCast(STATE_LEN);
}

export fn nes_load_state(len: u32) u32 {
    if (!loaded) {
        return ERR_NOT_LOADED;
    }
    if (len != STATE_LEN) {
        return ERR_INVALID_STATE;
    }
    if (state_buf[0] != STATE_MAGIC[0] or state_buf[1] != STATE_MAGIC[1] or state_buf[2] != STATE_MAGIC[2] or state_buf[3] != STATE_MAGIC[3]) {
        return ERR_INVALID_STATE;
    }
    if (readU32Le(&state_buf, 4) != STATE_VERSION or readU32Le(&state_buf, 8) != STATE_LEN) {
        return ERR_INVALID_STATE;
    }
    const expected_sum = readU32Le(&state_buf, STATE_CHECKSUM_OFF);
    if (computeStateChecksum(&state_buf) != expected_sum) {
        return ERR_INVALID_STATE;
    }
    const next_scanline = readU32Le(&state_buf, 52);
    const next_dot = readU32Le(&state_buf, 56);
    if (next_scanline >= 262 or next_dot >= 341) {
        return ERR_INVALID_STATE;
    }
    const next_ppu_addr: u16 = @as(u16, state_buf[27]) | (@as(u16, state_buf[28]) << 8);
    if (next_ppu_addr > 0x3FFF) {
        return ERR_INVALID_STATE;
    }
    if (state_buf[29] > 1 or state_buf[35] > 1 or state_buf[36] > 1 or state_buf[37] > 1 or state_buf[38] > 1 or state_buf[39] > 1) {
        return ERR_INVALID_STATE;
    }
    const next_stall_cycles = readU32Le(&state_buf, 48);
    if (next_stall_cycles > 514) {
        return ERR_INVALID_STATE;
    }
    const next_fuel_used = readU32Le(&state_buf, 64);
    if (next_fuel_used > MAX_FUEL_PER_FRAME) {
        return ERR_INVALID_STATE;
    }
    const next_last_error = readU32Le(&state_buf, 68);
    if (next_last_error > ERR_INVALID_ARG) {
        return ERR_INVALID_STATE;
    }
    const next_prg_bank = state_buf[19];
    if (mapper_id == 2) {
        if (@as(u32, next_prg_bank) >= num_prg_16k) {
            return ERR_INVALID_STATE;
        }
    } else if (next_prg_bank != 0) {
        return ERR_INVALID_STATE;
    }
    const next_chr_bank = state_buf[20];
    if (mapper_id == 3 and num_chr_8k > 0) {
        if (@as(u32, next_chr_bank) >= num_chr_8k) {
            return ERR_INVALID_STATE;
        }
    } else if (next_chr_bank != 0) {
        return ERR_INVALID_STATE;
    }
    var r_i: usize = 76;
    while (r_i < STATE_HEADER_LEN) : (r_i += 1) {
        if (state_buf[r_i] != 0) {
            return ERR_INVALID_STATE;
        }
    }

    reg_a = state_buf[12];
    reg_x = state_buf[13];
    reg_y = state_buf[14];
    reg_sp = state_buf[15];
    reg_p = state_buf[16];
    reg_pc = @as(u16, state_buf[17]) | (@as(u16, state_buf[18]) << 8);
    prg_bank = next_prg_bank;
    chr_bank = next_chr_bank;
    ppu_ctrl = state_buf[21];
    ppu_mask = state_buf[22];
    ppu_status = state_buf[23];
    oam_addr = state_buf[24];
    ppu_scroll_x = state_buf[25];
    ppu_scroll_y = state_buf[26];
    ppu_addr = next_ppu_addr;
    ppu_w = state_buf[29];
    ppu_read_buf = state_buf[30];
    pad1_buttons = state_buf[31];
    pad2_buttons = state_buf[32];
    pad1_shift = state_buf[33];
    pad2_shift = state_buf[34];
    pad_strobe = state_buf[35] != 0;
    nmi_pending = state_buf[36] != 0;
    irq_pending = state_buf[37] != 0;
    halted = state_buf[38] != 0;
    frame_dirty = state_buf[39] != 0;

    total_cycles = readU64Le(&state_buf, 40);
    stall_cycles = next_stall_cycles;
    scanline = next_scanline;
    scanline_dot = next_dot;
    frame_count = readU32Le(&state_buf, 60);
    fuel_used = next_fuel_used;
    last_error = next_last_error;

    var off: usize = STATE_HEADER_LEN;
    @memcpy(&wram, state_buf[off .. off + WRAM_LEN]);
    off += WRAM_LEN;
    @memcpy(&sram, state_buf[off .. off + SRAM_LEN]);
    off += SRAM_LEN;
    @memcpy(&vram, state_buf[off .. off + VRAM_LEN]);
    off += VRAM_LEN;
    @memcpy(&chr_ram, state_buf[off .. off + CHR_RAM_LEN]);
    off += CHR_RAM_LEN;
    @memcpy(&oam, state_buf[off .. off + OAM_LEN]);
    off += OAM_LEN;
    @memcpy(&palette_ram, state_buf[off .. off + PAL_LEN]);
    off += PAL_LEN;
    @memcpy(&fb_buf, state_buf[off .. off + FB_LEN]);
    return ERR_NONE;
}

export fn nes_get_pc() u32 { return reg_pc; }
export fn nes_get_a() u32 { return reg_a; }
export fn nes_get_x() u32 { return reg_x; }
export fn nes_get_y() u32 { return reg_y; }
export fn nes_get_sp() u32 { return reg_sp; }
export fn nes_get_p() u32 { return reg_p; }
export fn nes_get_cycles() u32 { return @truncate(total_cycles & 0xFFFFFFFF); }
export fn nes_get_frame_count() u32 { return frame_count; }
export fn nes_get_halted() u32 { return if (halted) 1 else 0; }
export fn nes_get_frame_dirty() u32 { return if (frame_dirty) 1 else 0; }
export fn nes_get_last_error() u32 { return last_error; }
export fn nes_get_fuel_used() u32 { return fuel_used; }
export fn nes_get_mapper() u32 { return mapper_id; }
export fn nes_get_has_battery() u32 { return if (has_battery) 1 else 0; }
export fn nes_get_is_nes2() u32 { return if (is_nes2) 1 else 0; }
export fn nes_get_scanline() u32 { return scanline; }
export fn nes_eject() void {
    loaded = false;
    resetMachine(false);
    prg_len = 0;
    chr_len = 0;
    @memset(&rom_buf, 0);
    @memset(&state_buf, 0);
}

export fn nes_get_wram_ptr() u32 {
    return @intFromPtr(&wram);
}
export fn nes_get_wram_len() u32 {
    return @intCast(WRAM_LEN);
}
export fn nes_read_byte(addr: u32) u32 {
    if (!loaded or addr > 0xFFFF) return 0;
    return cpuPeek(@truncate(addr));
}

