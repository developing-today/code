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

const STATE_MAGIC: u32 = 0x534E4531; // "SNE1"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_LEN: usize = 256;
const STATE_LEN: usize = STATE_HEADER_LEN + WRAM_LEN + VRAM_LEN + CGRAM_LEN + OAM_LEN + SRAM_LEN;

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
var ppu_bgmode: u8 = 0x01;
var ppu_bg1sc: u8 = 0;
var ppu_bg2sc: u8 = 0;
var ppu_bg12nba: u8 = 0;
var ppu_bg1_hofs: u16 = 0;
var ppu_bg1_vofs: u16 = 0;
var ppu_bg1_hofs_latch: u8 = 0;
var ppu_bg1_vofs_latch: u8 = 0;
var ppu_vmain: u8 = 0x80;
var ppu_vmadd: u16 = 0;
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
                0x2139 => vram[@as(usize, ppu_vmadd & 0x7FFF) * 2],
                0x213A => vram[@as(usize, ppu_vmadd & 0x7FFF) * 2 + 1],
                0x213E => 0x01,
                0x213F => 0x01,
                else => 0,
            };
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
                0x2105 => ppu_bgmode = val,
                0x2107 => ppu_bg1sc = val,
                0x2108 => ppu_bg2sc = val,
                0x210B => ppu_bg12nba = val,
                0x210D => {
                    if (ppu_bg1_hofs_latch == 0) {
                        ppu_bg1_hofs = (ppu_bg1_hofs & 0xFF00) | val;
                        ppu_bg1_hofs_latch = 1;
                    } else {
                        ppu_bg1_hofs = (ppu_bg1_hofs & 0x00FF) | (@as(u16, val & 0x03) << 8);
                        ppu_bg1_hofs_latch = 0;
                    }
                },
                0x210E => {
                    if (ppu_bg1_vofs_latch == 0) {
                        ppu_bg1_vofs = (ppu_bg1_vofs & 0xFF00) | val;
                        ppu_bg1_vofs_latch = 1;
                    } else {
                        ppu_bg1_vofs = (ppu_bg1_vofs & 0x00FF) | (@as(u16, val & 0x03) << 8);
                        ppu_bg1_vofs_latch = 0;
                    }
                },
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
    const bg1_enabled = (ppu_tm & 0x01) != 0;
    const mode = ppu_bgmode & 0x07;
    const bpp: u32 = switch (mode) {
        0 => 2,
        3, 4 => 8,
        else => 4,
    };
    const bytes_per_tile: usize = @as(usize, bpp) * 8;
    const map_base: usize = @as(usize, ppu_bg1sc & 0xFC) << 9; // byte offset in 64 KiB VRAM
    const chr_base: usize = @as(usize, ppu_bg12nba & 0x0F) << 13; // byte offset in 64 KiB VRAM

    var y: u32 = 0;
    while (y < FB_HEIGHT) : (y += 1) {
        const sy: u32 = (y + @as(u32, ppu_bg1_vofs)) & 0xFF;
        const ty: usize = sy >> 3;
        const py_in_tile: u32 = sy & 7;

        var x: u32 = 0;
        while (x < FB_WIDTH) : (x += 1) {
            var c15: u16 = backdrop_c15;

            if (bg1_enabled) {
                const sx: u32 = (x + @as(u32, ppu_bg1_hofs)) & 0xFF;
                const tx: usize = sx >> 3;
                const px_in_tile: u32 = sx & 7;

                const entry_off = (map_base + (ty * 32 + tx) * 2) & 0xFFFE;
                const entry = readU16LE(&vram, entry_off);
                const tile_idx: usize = entry & 0x03FF;
                const pal_idx: usize = (entry >> 10) & 0x07;
                const h_flip = (entry & 0x4000) != 0;
                const v_flip = (entry & 0x8000) != 0;

                const row: usize = if (v_flip) (7 - py_in_tile) else py_in_tile;
                const bit: u3 = @intCast(if (h_flip) px_in_tile else (7 - px_in_tile));
                const tile_off = (chr_base + tile_idx * bytes_per_tile) & 0xFFFF;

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
                        ((pal_idx * 4 + color_idx) & 0xFF);
                    c15 = readU16LE(&cgram, cgram_idx * 2) & 0x7FFF;
                }
            }

            const out_off = (@as(usize, y) * @as(usize, FB_WIDTH) + @as(usize, x)) * 4;
            bgr555ToRgba(c15, brightness, &fb_rgba, out_off);
        }
    }
    frame_dirty = true;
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
    ppu_bgmode = 0x01;
    ppu_bg1sc = 0;
    ppu_bg2sc = 0;
    ppu_bg12nba = 0;
    ppu_bg1_hofs = 0;
    ppu_bg1_vofs = 0;
    ppu_bg1_hofs_latch = 0;
    ppu_bg1_vofs_latch = 0;
    ppu_vmain = 0x80;
    ppu_vmadd = 0;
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
            frame_count += 1;
            return 0;
        }
        if (cpu_halted) {
            renderFrame();
            frame_count += 1;
            return 0;
        }
        if (cpu_waiting) {
            // Advance directly to VBlank
            const rem = CYCLES_PER_FRAME - frame_cyc;
            total_cycles += rem;
            frame_cyc = CYCLES_PER_FRAME;
            break;
        }
        const c = stepOneCpu();
        if (c < 0) {
            renderFrame();
            return c;
        }
        fuel_used += 1;
        frame_cyc += @intCast(c);
    }

    // Enter VBlank & dispatch NMI if enabled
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
                return c;
            }
            fuel_used += 1;
            vblank_cyc += @intCast(c);
        }
    }

    renderFrame();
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
    state_buf[32] = ppu_bg1sc;
    state_buf[33] = ppu_bg2sc;
    state_buf[34] = ppu_bg12nba;
    writeU16LE(&state_buf, 36, ppu_bg1_hofs);
    writeU16LE(&state_buf, 38, ppu_bg1_vofs);
    state_buf[40] = ppu_bg1_hofs_latch;
    state_buf[41] = ppu_bg1_vofs_latch;
    state_buf[42] = ppu_vmain;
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
        state_buf[40] > 1 or state_buf[41] > 1 or state_buf[47] > 1 or state_buf[80] > 1)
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
    ppu_bg1sc = state_buf[32];
    ppu_bg2sc = state_buf[33];
    ppu_bg12nba = state_buf[34];
    ppu_bg1_hofs = readU16LE(&state_buf, 36);
    ppu_bg1_vofs = readU16LE(&state_buf, 38);
    ppu_bg1_hofs_latch = state_buf[40];
    ppu_bg1_vofs_latch = state_buf[41];
    ppu_vmain = state_buf[42];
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
