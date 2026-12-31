// Clean-room Nintendo 64 (MIPS R4300i Big-Endian) VM core (Zig 0.16.0).
// Targets wasm32-freestanding with ZERO imports, zero heap allocation, and
// bounded linear memory (<= 16 MiB).
//
// Firmware-free HLE boot: copies .z64 payload directly to RDRAM at header entry_pc
// with zero proprietary Nintendo IPL3 / CIC-NUS-6102 bytes.
//
// Hardware implemented:
// - MIPS R4300i big-endian 32-bit integer ISA (32 GPRs with R0=0, HI, LO, PC,
//   1-instruction branch delay slot, branch-likely ops, unaligned LWL/LWR/SWL/SWR)
// - Full CP0 + 32-entry R4300i TLB (Index, Random, EntryLo0/1, Context, PageMask,
//   Wired, BadVAddr, Count, EntryHi, Compare timer IRQ, Status, Cause, EPC, PRId,
//   Config, ErrorEPC; TLBR, TLBWI, TLBWR, TLBP, ERET; kuseg/kseg2 TLB translation)
// - COP1 FPU (32 FPRs supporting FR=0 paired doubles & FR=1 64-bit FPRs, FCR0/FCR31,
//   LWC1/SWC1/LDC1/SDC1/MFC1/MTC1/DMFC1/DMTC1/CFC1/CTC1/BC1F/BC1T/BC1FL/BC1TL,
//   .S/.D/.W/.L arithmetic, sqrt, abs, mov, neg, round/trunc/ceil/floor, cvt, C.cond)
// - RSP (4 KiB DMEM + 4 KiB IMEM, SP DMA RDRAM<->DMEM/IMEM with count/skip,
//   SP_STATUS/SP_PC/SP_SEMAPHORE, scalar MIPS + vector LWC2/SWC2/COP2 VU engine)
// - RDP (DP Command MMIO, 4 KiB TMEM, 8 tile descriptors, Set/Load Tile/Block/TLUT,
//   Set_Color/Depth/Texture_Image, Set_Scissor, Fill_Rectangle, Texture_Rectangle/Flip,
//   edge-walking shaded/textured/Z-buffered triangles 0x08..0x0F, Sync_Full DP IRQ)
// - PI (Peripheral Interface) DMA ROM<->RDRAM + MI interrupt controller
// - VI (Video Interface) RGBA5551/RGBA8888, AI 44.1 kHz stereo PCM DMA, SI/PIF Joybus
// - Atomic binary save/load state serializing all subsystems

pub const FB_WIDTH: u32 = 320;
pub const FB_HEIGHT: u32 = 240;
pub const FB_LEN: usize = @as(usize, FB_WIDTH) * @as(usize, FB_HEIGHT) * 4; // 307,200
pub const RDRAM_SIZE: usize = 4 * 1024 * 1024; // 4 MiB
pub const RDRAM_MASK: u32 = 0x003F_FFFF;
pub const ROM_CAP: usize = 1024 * 1024; // 1 MiB
pub const MIN_ROM_LEN: u32 = 4096;
pub const PIF_RAM_SIZE: usize = 64;
pub const SP_DMEM_SIZE: usize = 4096;
pub const SP_IMEM_SIZE: usize = 4096;
pub const RDP_TMEM_SIZE: usize = 4096;

pub const CYCLES_PER_FRAME: u32 = 300_000;
pub const MAX_ALLOWED_FUEL: u32 = 1_000_000;

pub const AUDIO_SAMPLE_RATE: u32 = 44_100;
pub const AUDIO_FRAMES_PER_FRAME: usize = 735;
pub const AI_NTSC_CLOCK: u64 = 48_681_812;

pub const STATE_MAGIC: u32 = 0x4E36_3431; // "N641"
pub const STATE_VERSION: u32 = 2;
pub const STATE_HEADER_LEN: usize = 4096;
pub const STATE_LEN: usize = STATE_HEADER_LEN + RDRAM_SIZE + PIF_RAM_SIZE + SP_DMEM_SIZE + SP_IMEM_SIZE + RDP_TMEM_SIZE;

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

// CP0 register indices
const CP0_INDEX: usize = 0;
const CP0_RANDOM: usize = 1;
const CP0_ENTRYLO0: usize = 2;
const CP0_ENTRYLO1: usize = 3;
const CP0_CONTEXT: usize = 4;
const CP0_PAGEMASK: usize = 5;
const CP0_WIRED: usize = 6;
const CP0_BADVADDR: usize = 8;
const CP0_COUNT: usize = 9;
const CP0_ENTRYHI: usize = 10;
const CP0_COMPARE: usize = 11;
const CP0_STATUS: usize = 12;
const CP0_CAUSE: usize = 13;
const CP0_EPC: usize = 14;
const CP0_PRID: usize = 15;
const CP0_CONFIG: usize = 16;
const CP0_ERROREPC: usize = 30;

const TlbEntry = struct {
    entry_hi: u32 = 0x8000_0000,
    entry_lo0: u32 = 0,
    entry_lo1: u32 = 0,
    page_mask: u32 = 0,
    global: bool = false,
};

const RdpTile = struct {
    format: u8 = 0,
    size: u8 = 0,
    line: u16 = 0,
    tmem: u16 = 0,
    palette: u8 = 0,
    ct: u8 = 0,
    mt: u8 = 0,
    mask_t: u8 = 0,
    shift_t: u8 = 0,
    cs: u8 = 0,
    ms: u8 = 0,
    mask_s: u8 = 0,
    shift_s: u8 = 0,
    sl: u16 = 0,
    tl: u16 = 0,
    sh: u16 = 0,
    th: u16 = 0,
};

// Static linear memory buffers (zero allocator)
var rom_buf: [ROM_CAP]u8 align(4) = [_]u8{0} ** ROM_CAP;
var rdram: [RDRAM_SIZE]u8 align(4) = [_]u8{0} ** RDRAM_SIZE;
var fb_rgba: [FB_LEN]u8 align(4) = [_]u8{0} ** FB_LEN;
var pif_ram: [PIF_RAM_SIZE]u8 align(4) = [_]u8{0} ** PIF_RAM_SIZE;
var sp_dmem: [SP_DMEM_SIZE]u8 align(4) = [_]u8{0} ** SP_DMEM_SIZE;
var sp_imem: [SP_IMEM_SIZE]u8 align(4) = [_]u8{0} ** SP_IMEM_SIZE;
var rdp_tmem: [RDP_TMEM_SIZE]u8 align(4) = [_]u8{0} ** RDP_TMEM_SIZE;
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
var in_delay_slot: bool = false;
var pending_exc: bool = false;
var pending_exc_code: u32 = 0;
var pending_exc_tlb_refill: bool = false;
var pending_exc_badvaddr: u32 = 0;

// CP0 + 32-entry TLB state
var cp0: [32]u32 = [_]u32{0} ** 32;
var tlb: [32]TlbEntry = [_]TlbEntry{.{}} ** 32;

// COP1 FPU state
var fpr: [32]u64 = [_]u64{0} ** 32;
const FCR0_VALUE: u32 = 0x0000_0B00;
var fcr31: u32 = 0;

// MI (MIPS Interface) state
var mi_mode: u32 = 0;
var mi_intr: u32 = 0;
var mi_intr_mask: u32 = 0;

// RSP (Reality Signal Processor) state
var sp_mem_addr: u32 = 0;
var sp_dram_addr: u32 = 0;
var sp_rd_len: u32 = 0;
var sp_wr_len: u32 = 0;
var sp_status: u32 = 1; // Halted on reset
var sp_semaphore: u32 = 0;
var sp_pc: u32 = 0;
var sp_next_pc: u32 = 4;
var rsp_gpr: [32]u32 = [_]u32{0} ** 32;
var rsp_vpr: [32][8]u16 = [_][8]u16{[_]u16{0} ** 8} ** 32;
var rsp_acc_hi: [8]u16 = [_]u16{0} ** 8;
var rsp_acc_md: [8]u16 = [_]u16{0} ** 8;
var rsp_acc_lo: [8]u16 = [_]u16{0} ** 8;
var rsp_vco: u16 = 0;
var rsp_vcc: u16 = 0;
var rsp_vce: u8 = 0;

// RDP (Reality Display Processor) state
var dpc_start: u32 = 0;
var dpc_end: u32 = 0;
var dpc_current: u32 = 0;
var dpc_status: u32 = 0x0000_0080; // CMD_READY
var dpc_start_pending: bool = false;
var dpc_clock: u32 = 0;
var dpc_bufbusy: u32 = 0;
var dpc_pipebusy: u32 = 0;
var dpc_tmem_ctr: u32 = 0;

var rdp_tiles: [8]RdpTile = [_]RdpTile{.{}} ** 8;
var rdp_ci_format: u8 = 0;
var rdp_ci_size: u8 = 2; // 16-bit default
var rdp_ci_width: u16 = FB_WIDTH;
var rdp_ci_addr: u32 = 0;
var rdp_zi_addr: u32 = 0;
var rdp_ti_format: u8 = 0;
var rdp_ti_size: u8 = 2;
var rdp_ti_width: u16 = 1;
var rdp_ti_addr: u32 = 0;
var rdp_scissor_xh: u16 = 0;
var rdp_scissor_yh: u16 = 0;
var rdp_scissor_xl: u16 = FB_WIDTH << 2;
var rdp_scissor_yl: u16 = FB_HEIGHT << 2;
var rdp_fill_color: u32 = 0;
var rdp_prim_color: u32 = 0xFFFF_FFFF;
var rdp_env_color: u32 = 0xFFFF_FFFF;
var rdp_blend_color: u32 = 0;
var rdp_fog_color: u32 = 0;
var rdp_combine_hi: u32 = 0;
var rdp_combine_lo: u32 = 0;
var rdp_other_hi: u32 = 0;
var rdp_other_lo: u32 = 0;

// PI (Peripheral Interface) state
var pi_dram_addr: u32 = 0;
var pi_cart_addr: u32 = 0;
var pi_rd_len: u32 = 0;
var pi_wr_len: u32 = 0;
var pi_status: u32 = 0;
var pi_bsd: [8]u32 = [_]u32{0} ** 8;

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

// ---------- Endian & State Serialization Helpers ----------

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

inline fn updateMiCauseIp2() void {
    if ((mi_intr & mi_intr_mask) != 0) {
        cp0[CP0_CAUSE] |= 0x0400; // IP2
    } else {
        cp0[CP0_CAUSE] &= ~@as(u32, 0x0400);
    }
}

// ---------- CP0 / TLB Address Translation ----------

const TranslateResult = struct {
    ok: bool,
    paddr: u32,
};

fn translateCpuAddr(vaddr: u32, is_write: bool) TranslateResult {
    // KSEG0 (0x80000000..0x9FFFFFFF) & KSEG1 (0xA0000000..0xBFFFFFFF): direct mapped
    if (vaddr >= 0x8000_0000 and vaddr < 0xC000_0000) {
        return .{ .ok = true, .paddr = vaddr & 0x1FFF_FFFF };
    }

    // Mapped segments: KUSEG (0x00000000..0x7FFFFFFF) & KSEG2 (0xC0000000..0xFFFFFFFF)
    const cur_asid: u32 = cp0[CP0_ENTRYHI] & 0xFF;
    var i: usize = 0;
    while (i < 32) : (i += 1) {
        const e = tlb[i];
        const mask: u32 = e.page_mask & 0x01FF_E000;
        const page_off_mask: u32 = (mask >> 1) | 0x0FFF;
        const odd_bit: u32 = page_off_mask + 1;
        const vpn2_mask: u32 = ~((odd_bit << 1) - 1);

        if ((vaddr & vpn2_mask) != (e.entry_hi & vpn2_mask)) continue;
        if (!e.global and (e.entry_hi & 0xFF) != cur_asid) continue;

        const lo_entry: u32 = if ((vaddr & odd_bit) != 0) e.entry_lo1 else e.entry_lo0;
        if ((lo_entry & 0x02) == 0) {
            // Valid bit V == 0 -> TLB Invalid exception
            pending_exc = true;
            pending_exc_code = if (is_write) 3 else 2;
            pending_exc_tlb_refill = false;
            pending_exc_badvaddr = vaddr;
            return .{ .ok = false, .paddr = 0 };
        }
        if (is_write and (lo_entry & 0x04) == 0) {
            // Dirty bit D == 0 on write -> TLB Modification exception
            pending_exc = true;
            pending_exc_code = 1;
            pending_exc_tlb_refill = false;
            pending_exc_badvaddr = vaddr;
            return .{ .ok = false, .paddr = 0 };
        }

        const pfn: u32 = (lo_entry >> 6) & 0x000F_FFFF;
        const pfn_base: u32 = (pfn << 12) & ~page_off_mask;
        return .{ .ok = true, .paddr = pfn_base | (vaddr & page_off_mask) };
    }

    // No TLB match -> TLB Refill exception
    pending_exc = true;
    pending_exc_code = if (is_write) 3 else 2;
    pending_exc_tlb_refill = true;
    pending_exc_badvaddr = vaddr;
    return .{ .ok = false, .paddr = 0 };
}

fn debugVirtToPhys(vaddr: u32) u32 {
    if (vaddr >= 0x8000_0000 and vaddr < 0xC000_0000) {
        return vaddr & 0x1FFF_FFFF;
    }
    const cur_asid: u32 = cp0[CP0_ENTRYHI] & 0xFF;
    var i: usize = 0;
    while (i < 32) : (i += 1) {
        const e = tlb[i];
        const mask: u32 = e.page_mask & 0x01FF_E000;
        const page_off_mask: u32 = (mask >> 1) | 0x0FFF;
        const odd_bit: u32 = page_off_mask + 1;
        const vpn2_mask: u32 = ~((odd_bit << 1) - 1);
        if ((vaddr & vpn2_mask) != (e.entry_hi & vpn2_mask)) continue;
        if (!e.global and (e.entry_hi & 0xFF) != cur_asid) continue;
        const lo_entry: u32 = if ((vaddr & odd_bit) != 0) e.entry_lo1 else e.entry_lo0;
        if ((lo_entry & 0x02) != 0) {
            const pfn: u32 = (lo_entry >> 6) & 0x000F_FFFF;
            return ((pfn << 12) & ~page_off_mask) | (vaddr & page_off_mask);
        }
    }
    return vaddr & 0x1FFF_FFFF;
}

fn dispatchException(exc_code: u32, is_tlb_refill: bool, bad_vaddr: u32, cur_pc: u32, bd: bool) void {
    const was_exl = (cp0[CP0_STATUS] & 0x02) != 0;
    if (!was_exl) {
        cp0[CP0_EPC] = if (bd) cur_pc -% 4 else cur_pc;
        if (bd) {
            cp0[CP0_CAUSE] |= 0x8000_0000;
        } else {
            cp0[CP0_CAUSE] &= ~@as(u32, 0x8000_0000);
        }
    }
    cp0[CP0_CAUSE] = (cp0[CP0_CAUSE] & ~@as(u32, 0x7C)) | ((exc_code & 0x1F) << 2);
    cp0[CP0_STATUS] |= 0x02; // Set EXL

    if (exc_code == 1 or exc_code == 2 or exc_code == 3) {
        cp0[CP0_BADVADDR] = bad_vaddr;
        cp0[CP0_ENTRYHI] = (bad_vaddr & 0xFFFF_E000) | (cp0[CP0_ENTRYHI] & 0xFF);
        cp0[CP0_CONTEXT] = (cp0[CP0_CONTEXT] & 0xFF80_0000) | ((bad_vaddr >> 9) & 0x007F_FFF0);
    }

    const bev = (cp0[CP0_STATUS] & 0x0040_0000) != 0;
    const base: u32 = if (bev) 0xBFC0_0200 else 0x8000_0000;
    const vec_off: u32 = if (is_tlb_refill and !was_exl) 0x000 else 0x180;
    pc = base +% vec_off;
    next_pc = pc +% 4;
    in_delay_slot = false;
}

// ---------- COP1 FPU Helpers ----------

inline fn fpuIsFr1() bool {
    return (cp0[CP0_STATUS] & 0x0400_0000) != 0;
}

inline fn readFpr32(idx: u5) u32 {
    return @truncate(fpr[idx]);
}

inline fn writeFpr32(idx: u5, val: u32) void {
    fpr[idx] = (fpr[idx] & 0xFFFF_FFFF_0000_0000) | @as(u64, val);
}

inline fn readFprS(idx: u5) f32 {
    return @bitCast(readFpr32(idx));
}

inline fn writeFprS(idx: u5, val: f32) void {
    writeFpr32(idx, @bitCast(val));
}

inline fn readFpr64(idx: u5) u64 {
    if (fpuIsFr1()) {
        return fpr[idx];
    }
    const even: usize = @as(usize, idx & 0x1E);
    const lo32: u64 = @as(u32, @truncate(fpr[even]));
    const hi32: u64 = @as(u32, @truncate(fpr[even + 1]));
    return (hi32 << 32) | lo32;
}

inline fn writeFpr64(idx: u5, val: u64) void {
    if (fpuIsFr1()) {
        fpr[idx] = val;
    } else {
        const even: usize = @as(usize, idx & 0x1E);
        fpr[even] = @as(u64, @as(u32, @truncate(val)));
        fpr[even + 1] = @as(u64, @as(u32, @truncate(val >> 32)));
    }
}

inline fn readFprD(idx: u5) f64 {
    return @bitCast(readFpr64(idx));
}

inline fn writeFprD(idx: u5, val: f64) void {
    writeFpr64(idx, @bitCast(val));
}

fn roundEvenF64(v: f64) f64 {
    const f = @floor(v);
    const diff = v - f;
    if (diff < 0.5) return f;
    if (diff > 0.5) return f + 1.0;
    const half = f * 0.5;
    if (@floor(half) == half) return f;
    return f + 1.0;
}

fn f64ToI32Safe(v: f64) i32 {
    if (v != v or v >= 2147483648.0 or v < -2147483648.0) {
        return 0x7FFF_FFFF;
    }
    return @intFromFloat(v);
}

fn convertF64WithRm(v: f64) i32 {
    const rounded: f64 = switch (fcr31 & 3) {
        0 => roundEvenF64(v),
        1 => @trunc(v),
        2 => @ceil(v),
        else => @floor(v),
    };
    return f64ToI32Safe(rounded);
}

// ---------- PIF / SI Controller 1 HLE ----------

fn syncDirectPifInput() void {
    pif_ram[0] = @truncate((input_mask >> 8) & 0xFF);
    pif_ram[1] = @truncate(input_mask & 0xFF);
    pif_ram[2] = 0;
    pif_ram[3] = 0;
}

fn processPifJoybusCommands() void {
    if ((pif_ram[63] & 0x01) == 0) {
        syncDirectPifInput();
        return;
    }
    pif_ram[63] &= ~@as(u8, 0x01);

    var idx: usize = 0;
    var channel: u32 = 0;
    while (idx < 63 and channel < 4) {
        const tx = pif_ram[idx];
        if (tx == 0xFE) break;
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
                if (rx_len >= 3) {
                    pif_ram[rx_pos] = 0x05;
                    pif_ram[rx_pos + 1] = 0x00;
                    pif_ram[rx_pos + 2] = 0x01;
                }
            } else if (cmd == 0x01) {
                if (rx_len >= 4) {
                    pif_ram[rx_pos] = @truncate((input_mask >> 8) & 0xFF);
                    pif_ram[rx_pos + 1] = @truncate(input_mask & 0xFF);
                    pif_ram[rx_pos + 2] = 0;
                    pif_ram[rx_pos + 3] = 0;
                }
            } else {
                pif_ram[idx + 1] |= 0x80;
            }
        } else {
            pif_ram[idx + 1] |= 0x80;
        }

        idx = rx_pos + rx_len;
        channel += 1;
    }
}

// ---------- RDP (Reality Display Processor) ----------

fn rdpReset() void {
    @memset(&rdp_tmem, 0);
    for (&rdp_tiles) |*t| t.* = .{};
    dpc_start = 0;
    dpc_end = 0;
    dpc_current = 0;
    dpc_status = 0x0000_0080;
    dpc_start_pending = false;
    dpc_clock = 0;
    dpc_bufbusy = 0;
    dpc_pipebusy = 0;
    dpc_tmem_ctr = 0;
    rdp_ci_format = 0;
    rdp_ci_size = 2;
    rdp_ci_width = FB_WIDTH;
    rdp_ci_addr = 0;
    rdp_zi_addr = 0;
    rdp_ti_format = 0;
    rdp_ti_size = 2;
    rdp_ti_width = 1;
    rdp_ti_addr = 0;
    rdp_scissor_xh = 0;
    rdp_scissor_yh = 0;
    rdp_scissor_xl = FB_WIDTH << 2;
    rdp_scissor_yl = FB_HEIGHT << 2;
    rdp_fill_color = 0;
    rdp_prim_color = 0xFFFF_FFFF;
    rdp_env_color = 0xFFFF_FFFF;
    rdp_blend_color = 0;
    rdp_fog_color = 0;
    rdp_combine_hi = 0;
    rdp_combine_lo = 0;
    rdp_other_hi = 0;
    rdp_other_lo = 0;
}

inline fn rdpReadCmdWord(addr: u32) u64 {
    if ((dpc_status & 1) != 0) {
        // XBUS: read from RSP DMEM
        const off: usize = @intCast(addr & 0x0FF8);
        const hi32 = readBe32Slice(&sp_dmem, off);
        const lo32 = readBe32Slice(&sp_dmem, (off + 4) & 0x0FFC);
        return (@as(u64, hi32) << 32) | @as(u64, lo32);
    } else {
        const off: usize = @intCast(addr & 0x003F_FFF8);
        if (off + 7 < RDRAM_SIZE) {
            const hi32 = readBe32Slice(&rdram, off);
            const lo32 = readBe32Slice(&rdram, off + 4);
            return (@as(u64, hi32) << 32) | @as(u64, lo32);
        }
        return 0;
    }
}

inline fn rdpRgba8888To5551(r: u8, g: u8, b: u8, a: u8) u16 {
    const r5: u16 = @as(u16, r >> 3) & 0x1F;
    const g5: u16 = @as(u16, g >> 3) & 0x1F;
    const b5: u16 = @as(u16, b >> 3) & 0x1F;
    const a1: u16 = if (a != 0) 1 else 0;
    return (r5 << 11) | (g5 << 6) | (b5 << 1) | a1;
}

const RdpColor = struct { r: u8, g: u8, b: u8, a: u8 };

inline fn rdp5551ToRgba(px: u16) RdpColor {
    const r5: u8 = @truncate((px >> 11) & 0x1F);
    const g5: u8 = @truncate((px >> 6) & 0x1F);
    const b5: u8 = @truncate((px >> 1) & 0x1F);
    return .{
        .r = (r5 << 3) | (r5 >> 2),
        .g = (g5 << 3) | (g5 >> 2),
        .b = (b5 << 3) | (b5 >> 2),
        .a = if ((px & 1) != 0) 255 else 0,
    };
}

fn rdpWriteColorPixel(x: i32, y: i32, c: RdpColor) void {
    const sc_x0: i32 = @intCast(rdp_scissor_xh >> 2);
    const sc_y0: i32 = @intCast(rdp_scissor_yh >> 2);
    const sc_x1: i32 = @intCast(rdp_scissor_xl >> 2);
    const sc_y1: i32 = @intCast(rdp_scissor_yl >> 2);
    if (x < sc_x0 or x >= sc_x1 or y < sc_y0 or y >= sc_y1) return;
    if (x < 0 or y < 0) return;
    const ux: u32 = @intCast(x);
    const uy: u32 = @intCast(y);
    const width: u32 = if (rdp_ci_width == 0) FB_WIDTH else rdp_ci_width;
    const base: u32 = rdp_ci_addr & RDRAM_MASK;
    if (rdp_ci_size == 3) {
        const off: usize = @intCast((base +% (uy * width + ux) * 4) & 0x003F_FFFC);
        rdram[off] = c.r;
        rdram[off + 1] = c.g;
        rdram[off + 2] = c.b;
        rdram[off + 3] = c.a;
    } else if (rdp_ci_size == 2) {
        const off: usize = @intCast((base +% (uy * width + ux) * 2) & 0x003F_FFFE);
        writeBe16Slice(&rdram, off, rdpRgba8888To5551(c.r, c.g, c.b, c.a));
    }
}

fn rdpWriteFillPixel(x: i32, y: i32) void {
    const sc_x0: i32 = @intCast(rdp_scissor_xh >> 2);
    const sc_y0: i32 = @intCast(rdp_scissor_yh >> 2);
    const sc_x1: i32 = @intCast(rdp_scissor_xl >> 2);
    const sc_y1: i32 = @intCast(rdp_scissor_yl >> 2);
    if (x < sc_x0 or x >= sc_x1 or y < sc_y0 or y >= sc_y1) return;
    if (x < 0 or y < 0) return;
    const ux: u32 = @intCast(x);
    const uy: u32 = @intCast(y);
    const width: u32 = if (rdp_ci_width == 0) FB_WIDTH else rdp_ci_width;
    const base: u32 = rdp_ci_addr & RDRAM_MASK;
    if (rdp_ci_size == 3) {
        const off: usize = @intCast((base +% (uy * width + ux) * 4) & 0x003F_FFFC);
        writeBe32Slice(&rdram, off, rdp_fill_color);
    } else if (rdp_ci_size == 2) {
        const off: usize = @intCast((base +% (uy * width + ux) * 2) & 0x003F_FFFE);
        const px16: u16 = if ((ux & 1) == 0) @truncate(rdp_fill_color >> 16) else @truncate(rdp_fill_color);
        writeBe16Slice(&rdram, off, px16);
    }
}

fn rdpSampleTile(tile_idx: u3, raw_s: i32, raw_t: i32) RdpColor {
    const t = rdp_tiles[tile_idx];
    var s: i32 = raw_s - @as(i32, @intCast(t.sl >> 2));
    var tt: i32 = raw_t - @as(i32, @intCast(t.tl >> 2));

    // Apply shift
    if (t.shift_s >= 11) {
        s <<= @as(u5, @intCast(16 - t.shift_s));
    } else if (t.shift_s > 0) {
        s >>= @as(u5, @intCast(t.shift_s));
    }
    if (t.shift_t >= 11) {
        tt <<= @as(u5, @intCast(16 - t.shift_t));
    } else if (t.shift_t > 0) {
        tt >>= @as(u5, @intCast(t.shift_t));
    }

    // Clamp / wrap / mirror
    const max_s: i32 = @max(0, @as(i32, @intCast(t.sh >> 2)) - @as(i32, @intCast(t.sl >> 2)));
    const max_t: i32 = @max(0, @as(i32, @intCast(t.th >> 2)) - @as(i32, @intCast(t.tl >> 2)));
    if (t.cs != 0 or t.mask_s == 0) {
        if (s < 0) s = 0;
        if (t.cs != 0 and s > max_s) s = max_s;
    }
    if (t.ct != 0 or t.mask_t == 0) {
        if (tt < 0) tt = 0;
        if (t.ct != 0 and tt > max_t) tt = max_t;
    }
    if (t.mask_s != 0) {
        const m_bits: u5 = @intCast(@min(t.mask_s, 10));
        const m_mask: i32 = (@as(i32, 1) << m_bits) - 1;
        if (t.ms != 0 and ((s >> m_bits) & 1) != 0) {
            s = m_mask - (s & m_mask);
        } else {
            s &= m_mask;
        }
    }
    if (t.mask_t != 0) {
        const m_bits: u5 = @intCast(@min(t.mask_t, 10));
        const m_mask: i32 = (@as(i32, 1) << m_bits) - 1;
        if (t.mt != 0 and ((tt >> m_bits) & 1) != 0) {
            tt = m_mask - (tt & m_mask);
        } else {
            tt &= m_mask;
        }
    }

    const us: usize = @intCast(@max(0, s));
    const ut: usize = @intCast(@max(0, tt));
    const tmem_base: usize = @as(usize, t.tmem) * 8;
    const line_bytes: usize = @as(usize, t.line) * 8;

    switch (t.size) {
        3 => {
            // 32-bit RGBA8888 (interleaved or linear in TMEM; support linear 4B/texel)
            const off = (tmem_base + ut * line_bytes + us * 4) & (RDP_TMEM_SIZE - 4);
            return .{
                .r = rdp_tmem[off],
                .g = rdp_tmem[off + 1],
                .b = rdp_tmem[off + 2],
                .a = rdp_tmem[off + 3],
            };
        },
        2 => {
            // 16-bit RGBA5551 or IA16
            const off = (tmem_base + ut * line_bytes + us * 2) & (RDP_TMEM_SIZE - 2);
            const px = readBe16Slice(&rdp_tmem, off);
            if (t.format == 3) {
                // IA16
                const intensity: u8 = @truncate(px >> 8);
                const alpha: u8 = @truncate(px);
                return .{ .r = intensity, .g = intensity, .b = intensity, .a = alpha };
            }
            return rdp5551ToRgba(px);
        },
        1 => {
            // 8-bit CI8 / I8 / IA8
            const off = (tmem_base + ut * line_bytes + us) & (RDP_TMEM_SIZE - 1);
            const val = rdp_tmem[off];
            if (t.format == 2) {
                // CI8 -> lookup in upper TMEM TLUT (0x800 + idx*8)
                const tlut_off = (0x800 + @as(usize, val) * 8) & (RDP_TMEM_SIZE - 2);
                return rdp5551ToRgba(readBe16Slice(&rdp_tmem, tlut_off));
            } else if (t.format == 3) {
                // IA8
                const hi4 = (val >> 4) * 17;
                const lo4 = (val & 0x0F) * 17;
                return .{ .r = hi4, .g = hi4, .b = hi4, .a = lo4 };
            }
            // I8
            return .{ .r = val, .g = val, .b = val, .a = val };
        },
        else => {
            // 4-bit CI4 / I4 / IA4
            const off = (tmem_base + ut * line_bytes + (us >> 1)) & (RDP_TMEM_SIZE - 1);
            const byte = rdp_tmem[off];
            const nib: u8 = if ((us & 1) == 0) (byte >> 4) else (byte & 0x0F);
            if (t.format == 2) {
                const idx = (@as(usize, t.palette) << 4) | @as(usize, nib);
                const tlut_off = (0x800 + idx * 8) & (RDP_TMEM_SIZE - 2);
                return rdp5551ToRgba(readBe16Slice(&rdp_tmem, tlut_off));
            } else if (t.format == 3) {
                const int3 = (nib >> 1) * 36;
                const a1: u8 = if ((nib & 1) != 0) 255 else 0;
                return .{ .r = int3, .g = int3, .b = int3, .a = a1 };
            }
            const int4 = nib * 17;
            return .{ .r = int4, .g = int4, .b = int4, .a = int4 };
        },
    }
}

fn rdpExecLoadTile(w0: u64) void {
    const tile_idx: u3 = @truncate((w0 >> 24) & 7);
    const sl: u32 = @truncate((w0 >> 44) & 0xFFF);
    const tl: u32 = @truncate((w0 >> 32) & 0xFFF);
    const sh: u32 = @truncate((w0 >> 12) & 0xFFF);
    const th: u32 = @truncate(w0 & 0xFFF);

    var t = &rdp_tiles[tile_idx];
    t.sl = @truncate(sl);
    t.tl = @truncate(tl);
    t.sh = @truncate(sh);
    t.th = @truncate(th);

    const s0: u32 = sl >> 2;
    const t0: u32 = tl >> 2;
    const s1: u32 = sh >> 2;
    const t1: u32 = th >> 2;
    if (s1 < s0 or t1 < t0) return;

    const ti_w: u32 = if (rdp_ti_width == 0) 1 else rdp_ti_width;
    const base_dram: u32 = rdp_ti_addr & RDRAM_MASK;
    const tmem_base: usize = @as(usize, t.tmem) * 8;
    const line_bytes: usize = @as(usize, t.line) * 8;

    var y: u32 = t0;
    while (y <= t1 and (y - t0) < 256) : (y += 1) {
        const dst_row = tmem_base + @as(usize, y - t0) * line_bytes;
        var x: u32 = s0;
        while (x <= s1 and (x - s0) < 512) : (x += 1) {
            const dx: usize = @intCast(x - s0);
            const src_px = y * ti_w + x;
            switch (rdp_ti_size) {
                3 => {
                    const soff: usize = @intCast((base_dram +% src_px * 4) & 0x003F_FFFC);
                    const doff = (dst_row + dx * 4) & (RDP_TMEM_SIZE - 4);
                    rdp_tmem[doff] = rdram[soff];
                    rdp_tmem[doff + 1] = rdram[soff + 1];
                    rdp_tmem[doff + 2] = rdram[soff + 2];
                    rdp_tmem[doff + 3] = rdram[soff + 3];
                },
                2 => {
                    const soff: usize = @intCast((base_dram +% src_px * 2) & 0x003F_FFFE);
                    const doff = (dst_row + dx * 2) & (RDP_TMEM_SIZE - 2);
                    rdp_tmem[doff] = rdram[soff];
                    rdp_tmem[doff + 1] = rdram[soff + 1];
                },
                1 => {
                    const soff: usize = @intCast((base_dram +% src_px) & RDRAM_MASK);
                    const doff = (dst_row + dx) & (RDP_TMEM_SIZE - 1);
                    rdp_tmem[doff] = rdram[soff];
                },
                else => {
                    const soff: usize = @intCast((base_dram +% (src_px >> 1)) & RDRAM_MASK);
                    const nib: u8 = if ((src_px & 1) == 0) (rdram[soff] >> 4) else (rdram[soff] & 0x0F);
                    const doff = (dst_row + (dx >> 1)) & (RDP_TMEM_SIZE - 1);
                    if ((dx & 1) == 0) {
                        rdp_tmem[doff] = (rdp_tmem[doff] & 0x0F) | (nib << 4);
                    } else {
                        rdp_tmem[doff] = (rdp_tmem[doff] & 0xF0) | nib;
                    }
                },
            }
        }
    }
}

fn rdpExecLoadBlock(w0: u64) void {
    const tile_idx: u3 = @truncate((w0 >> 24) & 7);
    const sl: u32 = @truncate((w0 >> 44) & 0xFFF);
    const sh: u32 = @truncate((w0 >> 12) & 0xFFF);
    const t = rdp_tiles[tile_idx];
    const count: u32 = @min(sh + 1, 2048);
    const bpp_bytes: u32 = switch (rdp_ti_size) {
        3 => 4,
        2 => 2,
        1 => 1,
        else => 0,
    };
    const tmem_base: usize = @as(usize, t.tmem) * 8;
    const base_dram: u32 = rdp_ti_addr & RDRAM_MASK;
    if (bpp_bytes == 0) {
        const total_bytes = (count + 1) >> 1;
        var i: u32 = 0;
        while (i < total_bytes and i < RDP_TMEM_SIZE) : (i += 1) {
            const soff: usize = @intCast((base_dram +% (sl >> 1) +% i) & RDRAM_MASK);
            rdp_tmem[(tmem_base + i) & (RDP_TMEM_SIZE - 1)] = rdram[soff];
        }
    } else {
        const total_bytes = @min(count * bpp_bytes, RDP_TMEM_SIZE);
        var i: u32 = 0;
        while (i < total_bytes) : (i += 1) {
            const soff: usize = @intCast((base_dram +% sl * bpp_bytes +% i) & RDRAM_MASK);
            rdp_tmem[(tmem_base + i) & (RDP_TMEM_SIZE - 1)] = rdram[soff];
        }
    }
}

fn rdpExecLoadTlut(w0: u64) void {
    const tile_idx: u3 = @truncate((w0 >> 24) & 7);
    const sl: u32 = @truncate((w0 >> 44) & 0xFFF);
    const sh: u32 = @truncate((w0 >> 12) & 0xFFF);
    const t = rdp_tiles[tile_idx];
    const start_idx: u32 = sl >> 2;
    const end_idx: u32 = sh >> 2;
    if (end_idx < start_idx) return;
    const count: u32 = @min(end_idx - start_idx + 1, 256);
    const tmem_base: usize = @as(usize, t.tmem) * 8;
    const base_dram: u32 = rdp_ti_addr & RDRAM_MASK;
    var i: u32 = 0;
    while (i < count) : (i += 1) {
        const soff: usize = @intCast((base_dram +% (start_idx + i) * 2) & 0x003F_FFFE);
        const entry = readBe16Slice(&rdram, soff);
        const qoff = (tmem_base + @as(usize, i) * 8) & (RDP_TMEM_SIZE - 8);
        // Replicate across 64-bit TMEM quadword per real N64 RDP hardware
        writeBe16Slice(&rdp_tmem, qoff, entry);
        writeBe16Slice(&rdp_tmem, qoff + 2, entry);
        writeBe16Slice(&rdp_tmem, qoff + 4, entry);
        writeBe16Slice(&rdp_tmem, qoff + 6, entry);
    }
}

fn rdpExecFillRect(w0: u64) void {
    const xl: i32 = @intCast((w0 >> 44) & 0xFFF);
    const yl: i32 = @intCast((w0 >> 32) & 0xFFF);
    const xh: i32 = @intCast((w0 >> 12) & 0xFFF);
    const yh: i32 = @intCast(w0 & 0xFFF);

    const cycle_type: u32 = (rdp_other_hi >> 20) & 3;
    const x0: i32 = xh >> 2;
    const y0: i32 = yh >> 2;
    var x1: i32 = xl >> 2;
    var y1: i32 = yl >> 2;
    if (cycle_type >= 2) {
        // Fill / Copy mode: xl, yl inclusive
        x1 += 1;
        y1 += 1;
    }

    const sc_x0: i32 = @intCast(rdp_scissor_xh >> 2);
    const sc_y0: i32 = @intCast(rdp_scissor_yh >> 2);
    const sc_x1: i32 = @intCast(rdp_scissor_xl >> 2);
    const sc_y1: i32 = @intCast(rdp_scissor_yl >> 2);

    const cx0 = @max(x0, sc_x0);
    const cy0 = @max(y0, sc_y0);
    const cx1 = @min(x1, sc_x1);
    const cy1 = @min(y1, sc_y1);
    if (cx0 >= cx1 or cy0 >= cy1) return;

    const prim = RdpColor{
        .r = @truncate(rdp_prim_color >> 24),
        .g = @truncate(rdp_prim_color >> 16),
        .b = @truncate(rdp_prim_color >> 8),
        .a = @truncate(rdp_prim_color),
    };

    var y: i32 = cy0;
    while (y < cy1) : (y += 1) {
        var x: i32 = cx0;
        while (x < cx1) : (x += 1) {
            if (cycle_type == 3) {
                rdpWriteFillPixel(x, y);
            } else {
                rdpWriteColorPixel(x, y, prim);
            }
        }
    }
}

fn rdpExecTexRect(w0: u64, w1: u64, flip: bool) void {
    const xl: i32 = @intCast((w0 >> 44) & 0xFFF);
    const yl: i32 = @intCast((w0 >> 32) & 0xFFF);
    const tile_idx: u3 = @truncate((w0 >> 24) & 7);
    const xh: i32 = @intCast((w0 >> 12) & 0xFFF);
    const yh: i32 = @intCast(w0 & 0xFFF);

    const s_init: i32 = @as(i32, @as(i16, @bitCast(@as(u16, @truncate(w1 >> 48))))) << 5; // S10.10
    const t_init: i32 = @as(i32, @as(i16, @bitCast(@as(u16, @truncate(w1 >> 32))))) << 5; // S10.10
    var dsdx: i32 = @as(i32, @as(i16, @bitCast(@as(u16, @truncate(w1 >> 16))))); // S5.10
    const dtdy: i32 = @as(i32, @as(i16, @bitCast(@as(u16, @truncate(w1))))); // S5.10

    const cycle_type: u32 = (rdp_other_hi >> 20) & 3;
    const x0: i32 = xh >> 2;
    const y0: i32 = yh >> 2;
    var x1: i32 = xl >> 2;
    var y1: i32 = yl >> 2;
    if (cycle_type == 2) {
        // COPY mode: inclusive bounds & 4 pixels per cycle -> dsdx >> 2
        x1 += 1;
        y1 += 1;
        dsdx >>= 2;
    }

    const sc_x0: i32 = @intCast(rdp_scissor_xh >> 2);
    const sc_y0: i32 = @intCast(rdp_scissor_yh >> 2);
    const sc_x1: i32 = @intCast(rdp_scissor_xl >> 2);
    const sc_y1: i32 = @intCast(rdp_scissor_yl >> 2);

    const cx0 = @max(x0, sc_x0);
    const cy0 = @max(y0, sc_y0);
    const cx1 = @min(x1, sc_x1);
    const cy1 = @min(y1, sc_y1);
    if (cx0 >= cx1 or cy0 >= cy1) return;

    var y: i32 = cy0;
    while (y < cy1) : (y += 1) {
        const dy = y - y0;
        var x: i32 = cx0;
        while (x < cx1) : (x += 1) {
            const dx = x - x0;
            const s_val = if (!flip) (s_init + dx * dsdx) else (s_init + dy * dsdx);
            const t_val = if (!flip) (t_init + dy * dtdy) else (t_init + dx * dtdy);
            const col = rdpSampleTile(tile_idx, s_val >> 10, t_val >> 10);
            if (col.a != 0 or cycle_type == 2) {
                rdpWriteColorPixel(x, y, col);
            }
        }
    }
}

inline fn signExt12(v: u32) i32 {
    const m = v & 0xFFF;
    if ((m & 0x800) != 0) return @bitCast(m | 0xFFFF_F000);
    return @bitCast(m);
}

inline fn combineIntFrac(int_part: u16, frac_part: u16) i32 {
    return @bitCast((@as(u32, int_part) << 16) | @as(u32, frac_part));
}

inline fn clampU8FromFp16(v: i32) u8 {
    const iv = v >> 16;
    if (iv <= 0) return 0;
    if (iv >= 255) return 255;
    return @intCast(iv);
}

fn rdpExecTriangle(cmd: u8, base_addr: u32) void {
    const has_z = (cmd & 0x01) != 0;
    const has_tex = (cmd & 0x02) != 0;
    const has_shade = (cmd & 0x04) != 0;

    const w0 = rdpReadCmdWord(base_addr);
    const w1 = rdpReadCmdWord(base_addr +% 8);
    const w2 = rdpReadCmdWord(base_addr +% 16);
    const w3 = rdpReadCmdWord(base_addr +% 24);

    const lft = ((w0 >> 55) & 1) != 0;
    const tile_idx: u3 = @truncate((w0 >> 45) & 7);
    const yl_fp: i32 = signExt12(@truncate((w0 >> 32) & 0xFFF));
    const ym_fp: i32 = signExt12(@truncate((w0 >> 16) & 0xFFF));
    const yh_fp: i32 = signExt12(@truncate(w0 & 0xFFF));

    var xl: i32 = @bitCast(@as(u32, @truncate(w1 >> 32)));
    const dxldy: i32 = @bitCast(@as(u32, @truncate(w1)));
    var xh: i32 = @bitCast(@as(u32, @truncate(w2 >> 32)));
    const dxhdy: i32 = @bitCast(@as(u32, @truncate(w2)));
    var xm: i32 = @bitCast(@as(u32, @truncate(w3 >> 32)));
    const dxmdy: i32 = @bitCast(@as(u32, @truncate(w3)));

    var next_off: u32 = 32;

    // Shade coefficients (R, G, B, A in S15.16)
    var r_cur: i32 = @as(i32, @intCast((rdp_prim_color >> 24) & 0xFF)) << 16;
    var g_cur: i32 = @as(i32, @intCast((rdp_prim_color >> 16) & 0xFF)) << 16;
    var b_cur: i32 = @as(i32, @intCast((rdp_prim_color >> 8) & 0xFF)) << 16;
    var a_cur: i32 = @as(i32, @intCast(rdp_prim_color & 0xFF)) << 16;
    var drdx: i32 = 0;
    var dgdx: i32 = 0;
    var dbdx: i32 = 0;
    var dadx: i32 = 0;
    var drde: i32 = 0;
    var dgde: i32 = 0;
    var dbde: i32 = 0;
    var dade: i32 = 0;

    if (has_shade) {
        const s0 = rdpReadCmdWord(base_addr +% next_off);
        const s1 = rdpReadCmdWord(base_addr +% next_off +% 8);
        const s2 = rdpReadCmdWord(base_addr +% next_off +% 16);
        const s3 = rdpReadCmdWord(base_addr +% next_off +% 24);
        const s4 = rdpReadCmdWord(base_addr +% next_off +% 32);
        const s6 = rdpReadCmdWord(base_addr +% next_off +% 48);
        next_off += 64;

        r_cur = combineIntFrac(@truncate(s0 >> 48), @truncate(s2 >> 48));
        g_cur = combineIntFrac(@truncate(s0 >> 32), @truncate(s2 >> 32));
        b_cur = combineIntFrac(@truncate(s0 >> 16), @truncate(s2 >> 16));
        a_cur = combineIntFrac(@truncate(s0), @truncate(s2));

        drdx = combineIntFrac(@truncate(s1 >> 48), @truncate(s3 >> 48));
        dgdx = combineIntFrac(@truncate(s1 >> 32), @truncate(s3 >> 32));
        dbdx = combineIntFrac(@truncate(s1 >> 16), @truncate(s3 >> 16));
        dadx = combineIntFrac(@truncate(s1), @truncate(s3));

        drde = combineIntFrac(@truncate(s4 >> 48), @truncate(s6 >> 48));
        dgde = combineIntFrac(@truncate(s4 >> 32), @truncate(s6 >> 32));
        dbde = combineIntFrac(@truncate(s4 >> 16), @truncate(s6 >> 16));
        dade = combineIntFrac(@truncate(s4), @truncate(s6));
    }

    // Texture coefficients (S, T, W in S10.5.16 -> integer texel = val >> 21)
    var s_cur: i32 = 0;
    var t_cur: i32 = 0;
    var dsdx: i32 = 0;
    var dtdx: i32 = 0;
    var dsde: i32 = 0;
    var dtde: i32 = 0;
    if (has_tex) {
        const t0 = rdpReadCmdWord(base_addr +% next_off);
        const t1 = rdpReadCmdWord(base_addr +% next_off +% 8);
        const t2 = rdpReadCmdWord(base_addr +% next_off +% 16);
        const t3 = rdpReadCmdWord(base_addr +% next_off +% 24);
        const t4 = rdpReadCmdWord(base_addr +% next_off +% 32);
        const t6 = rdpReadCmdWord(base_addr +% next_off +% 48);
        next_off += 64;

        s_cur = combineIntFrac(@truncate(t0 >> 48), @truncate(t2 >> 48));
        t_cur = combineIntFrac(@truncate(t0 >> 32), @truncate(t2 >> 32));
        dsdx = combineIntFrac(@truncate(t1 >> 48), @truncate(t3 >> 48));
        dtdx = combineIntFrac(@truncate(t1 >> 32), @truncate(t3 >> 32));
        dsde = combineIntFrac(@truncate(t4 >> 48), @truncate(t6 >> 48));
        dtde = combineIntFrac(@truncate(t4 >> 32), @truncate(t6 >> 32));
    }

    // Z coefficients
    var z_cur: i32 = 0;
    var dzdx: i32 = 0;
    var dzde: i32 = 0;
    if (has_z) {
        const z0 = rdpReadCmdWord(base_addr +% next_off);
        const z1 = rdpReadCmdWord(base_addr +% next_off +% 8);
        z_cur = @bitCast(@as(u32, @truncate(z0 >> 32)));
        dzdx = @bitCast(@as(u32, @truncate(z0)));
        dzde = @bitCast(@as(u32, @truncate(z1 >> 32)));
    }

    const y_start: i32 = yh_fp >> 2;
    const y_mid: i32 = ym_fp >> 2;
    const y_end: i32 = yl_fp >> 2;
    if (y_end <= y_start or (y_end - y_start) > 1024) return;

    const sc_x0: i32 = @intCast(rdp_scissor_xh >> 2);
    const sc_y0: i32 = @intCast(rdp_scissor_yh >> 2);
    const sc_x1: i32 = @intCast(rdp_scissor_xl >> 2);
    const sc_y1: i32 = @intCast(rdp_scissor_yl >> 2);
    const z_cmp = has_z and ((rdp_other_lo & 0x10) != 0);
    const z_upd = has_z and ((rdp_other_lo & 0x20) != 0);
    const width: u32 = if (rdp_ci_width == 0) FB_WIDTH else rdp_ci_width;

    var y: i32 = y_start;
    while (y < y_end) : (y += 1) {
        const x_major_fp = xh;
        const x_minor_fp = if (y < y_mid) xm else xl;

        if (y >= sc_y0 and y < sc_y1) {
            const x_major = x_major_fp >> 16;
            const x_minor = x_minor_fp >> 16;
            const span_l = if (lft) x_major else x_minor;
            const span_r = if (lft) x_minor else x_major;

            const cx0 = @max(span_l, sc_x0);
            const cx1 = @min(span_r, sc_x1 - 1);
            if (cx0 <= cx1) {
                var x: i32 = cx0;
                while (x <= cx1) : (x += 1) {
                    const dx = x - x_major;
                    if (z_cmp or z_upd) {
                        const z_val = z_cur +% dzdx *% dx;
                        const z16: u16 = @intCast(@max(0, @min(0xFFFF, z_val >> 16)));
                        const zoff: usize = @intCast(((rdp_zi_addr & RDRAM_MASK) +% (@as(u32, @intCast(y)) * width + @as(u32, @intCast(x))) * 2) & 0x003F_FFFE);
                        const old_z = readBe16Slice(&rdram, zoff);
                        if (z_cmp and z16 >= old_z) continue;
                        if (z_upd) writeBe16Slice(&rdram, zoff, z16);
                    }

                    const shade_col = RdpColor{
                        .r = clampU8FromFp16(r_cur +% drdx *% dx),
                        .g = clampU8FromFp16(g_cur +% dgdx *% dx),
                        .b = clampU8FromFp16(b_cur +% dbdx *% dx),
                        .a = clampU8FromFp16(a_cur +% dadx *% dx),
                    };

                    var out_col = shade_col;
                    if (has_tex) {
                        const s_val = s_cur +% dsdx *% dx;
                        const t_val = t_cur +% dtdx *% dx;
                        const tex_col = rdpSampleTile(tile_idx, s_val >> 21, t_val >> 21);
                        if (has_shade) {
                            out_col = .{
                                .r = @intCast((@as(u32, tex_col.r) * @as(u32, shade_col.r)) >> 8),
                                .g = @intCast((@as(u32, tex_col.g) * @as(u32, shade_col.g)) >> 8),
                                .b = @intCast((@as(u32, tex_col.b) * @as(u32, shade_col.b)) >> 8),
                                .a = tex_col.a,
                            };
                        } else {
                            out_col = tex_col;
                        }
                    }
                    rdpWriteColorPixel(x, y, out_col);
                }
            }
        }

        xh +%= dxhdy;
        if (y < y_mid) {
            xm +%= dxmdy;
        } else {
            xl +%= dxldy;
        }
        r_cur +%= drde;
        g_cur +%= dgde;
        b_cur +%= dbde;
        a_cur +%= dade;
        s_cur +%= dsde;
        t_cur +%= dtde;
        z_cur +%= dzde;
    }
}

fn rdpCmdWordLen(cmd: u8) u32 {
    return switch (cmd) {
        0x08 => 4,
        0x09 => 6,
        0x0A, 0x0C => 12,
        0x0B, 0x0D => 14,
        0x0E => 20,
        0x0F => 22,
        0x24, 0x25 => 2,
        else => 1,
    };
}

fn rdpProcessCommandList() void {
    if ((dpc_status & 0x02) != 0) return; // Frozen
    var steps: u32 = 0;
    while (dpc_current < dpc_end and steps < 16384) : (steps += 1) {
        const cur_addr = dpc_current;
        const w0 = rdpReadCmdWord(cur_addr);
        const cmd: u8 = @truncate((w0 >> 56) & 0x3F);
        const word_len = rdpCmdWordLen(cmd);
        const byte_len = word_len * 8;
        if (cur_addr +% byte_len > dpc_end) {
            // Incomplete command at tail; wait for more data
            break;
        }
        dpc_current = cur_addr +% byte_len;
        dpc_clock +%= word_len;

        switch (cmd) {
            0x00, 0x26, 0x27, 0x28 => {}, // NOP, Sync_Load, Sync_Pipe, Sync_Tile
            0x08...0x0F => rdpExecTriangle(cmd, cur_addr),
            0x24 => rdpExecTexRect(w0, rdpReadCmdWord(cur_addr +% 8), false),
            0x25 => rdpExecTexRect(w0, rdpReadCmdWord(cur_addr +% 8), true),
            0x29 => {
                // Sync_Full: signal MI DP interrupt (bit 5)
                mi_intr |= 0x20;
                updateMiCauseIp2();
            },
            0x2D => {
                // Set_Scissor
                rdp_scissor_xh = @truncate((w0 >> 44) & 0xFFF);
                rdp_scissor_yh = @truncate((w0 >> 32) & 0xFFF);
                rdp_scissor_xl = @truncate((w0 >> 12) & 0xFFF);
                rdp_scissor_yl = @truncate(w0 & 0xFFF);
            },
            0x2F => {
                // Set_Other_Modes
                rdp_other_hi = @truncate(w0 >> 32);
                rdp_other_lo = @truncate(w0);
            },
            0x30 => rdpExecLoadTlut(w0),
            0x32 => {
                // Set_Tile_Size
                const ti: u3 = @truncate((w0 >> 24) & 7);
                rdp_tiles[ti].sl = @truncate((w0 >> 44) & 0xFFF);
                rdp_tiles[ti].tl = @truncate((w0 >> 32) & 0xFFF);
                rdp_tiles[ti].sh = @truncate((w0 >> 12) & 0xFFF);
                rdp_tiles[ti].th = @truncate(w0 & 0xFFF);
            },
            0x33 => rdpExecLoadBlock(w0),
            0x34 => rdpExecLoadTile(w0),
            0x35 => {
                // Set_Tile
                const ti: u3 = @truncate((w0 >> 24) & 7);
                rdp_tiles[ti].format = @truncate((w0 >> 53) & 7);
                rdp_tiles[ti].size = @truncate((w0 >> 51) & 3);
                rdp_tiles[ti].line = @truncate((w0 >> 41) & 0x1FF);
                rdp_tiles[ti].tmem = @truncate((w0 >> 32) & 0x1FF);
                rdp_tiles[ti].palette = @truncate((w0 >> 20) & 0xF);
                rdp_tiles[ti].ct = @truncate((w0 >> 19) & 1);
                rdp_tiles[ti].mt = @truncate((w0 >> 18) & 1);
                rdp_tiles[ti].mask_t = @truncate((w0 >> 14) & 0xF);
                rdp_tiles[ti].shift_t = @truncate((w0 >> 10) & 0xF);
                rdp_tiles[ti].cs = @truncate((w0 >> 9) & 1);
                rdp_tiles[ti].ms = @truncate((w0 >> 8) & 1);
                rdp_tiles[ti].mask_s = @truncate((w0 >> 4) & 0xF);
                rdp_tiles[ti].shift_s = @truncate(w0 & 0xF);
            },
            0x36 => rdpExecFillRect(w0),
            0x37 => rdp_fill_color = @truncate(w0),
            0x38 => rdp_fog_color = @truncate(w0),
            0x39 => rdp_blend_color = @truncate(w0),
            0x3A => rdp_prim_color = @truncate(w0),
            0x3B => rdp_env_color = @truncate(w0),
            0x3C => {
                rdp_combine_hi = @truncate(w0 >> 32);
                rdp_combine_lo = @truncate(w0);
            },
            0x3D => {
                // Set_Texture_Image
                rdp_ti_format = @truncate((w0 >> 53) & 7);
                rdp_ti_size = @truncate((w0 >> 51) & 3);
                rdp_ti_width = @as(u16, @truncate((w0 >> 32) & 0x3FF)) + 1;
                rdp_ti_addr = @truncate(w0 & 0x03FF_FFFF);
            },
            0x3E => rdp_zi_addr = @truncate(w0 & 0x03FF_FFFF),
            0x3F => {
                // Set_Color_Image
                rdp_ci_format = @truncate((w0 >> 53) & 7);
                rdp_ci_size = @truncate((w0 >> 51) & 3);
                rdp_ci_width = @as(u16, @truncate((w0 >> 32) & 0x3FF)) + 1;
                rdp_ci_addr = @truncate(w0 & 0x03FF_FFFF);
            },
            else => {},
        }
    }
}

fn dpcWriteReg(off: u32, val: u32) void {
    switch (off) {
        0x00 => {
            dpc_start = val & 0x00FF_FFF8;
            dpc_start_pending = true;
        },
        0x04 => {
            dpc_end = val & 0x00FF_FFF8;
            if (dpc_start_pending) {
                dpc_current = dpc_start;
                dpc_start_pending = false;
            }
            rdpProcessCommandList();
        },
        0x0C => {
            if ((val & 0x0001) != 0) dpc_status &= ~@as(u32, 0x01); // clr XBUS
            if ((val & 0x0002) != 0) dpc_status |= 0x01; // set XBUS
            if ((val & 0x0004) != 0) dpc_status &= ~@as(u32, 0x02); // clr FREEZE
            if ((val & 0x0008) != 0) dpc_status |= 0x02; // set FREEZE
            if ((val & 0x0010) != 0) dpc_status &= ~@as(u32, 0x04); // clr FLUSH
            if ((val & 0x0020) != 0) dpc_status |= 0x04; // set FLUSH
            if ((val & 0x0040) != 0) dpc_tmem_ctr = 0;
            if ((val & 0x0080) != 0) dpc_pipebusy = 0;
            if ((val & 0x0100) != 0) dpc_bufbusy = 0;
            if ((val & 0x0200) != 0) dpc_clock = 0;
            if ((dpc_status & 0x02) == 0 and dpc_current < dpc_end) {
                rdpProcessCommandList();
            }
        },
        else => {},
    }
}

fn dpcReadReg(off: u32) u32 {
    return switch (off) {
        0x00 => dpc_start,
        0x04 => dpc_end,
        0x08 => dpc_current,
        0x0C => (dpc_status & 0x07) | 0x80 | (if (dpc_start_pending) @as(u32, 0x400) else 0),
        0x10 => dpc_clock,
        0x14 => dpc_bufbusy,
        0x18 => dpc_pipebusy,
        0x1C => dpc_tmem_ctr,
        else => 0,
    };
}

// ---------- RSP (Reality Signal Processor) ----------

fn rspReset() void {
    @memset(&sp_dmem, 0);
    @memset(&sp_imem, 0);
    @memset(&rsp_gpr, 0);
    for (&rsp_vpr) |*v| @memset(v, 0);
    @memset(&rsp_acc_hi, 0);
    @memset(&rsp_acc_md, 0);
    @memset(&rsp_acc_lo, 0);
    rsp_vco = 0;
    rsp_vcc = 0;
    rsp_vce = 0;
    sp_mem_addr = 0;
    sp_dram_addr = 0;
    sp_rd_len = 0;
    sp_wr_len = 0;
    sp_status = 1; // Halted
    sp_semaphore = 0;
    sp_pc = 0;
    sp_next_pc = 4;
}

fn spExecuteDma(len_reg: u32, to_rdram: bool) void {
    const row_len: u32 = (len_reg & 0x0FFF) + 1;
    const count: u32 = ((len_reg >> 12) & 0xFF) + 1;
    const skip: u32 = (len_reg >> 20) & 0x0FFF;

    const is_imem = (sp_mem_addr & 0x1000) != 0;
    var mem_off: u32 = sp_mem_addr & 0x0FFF;
    var dram_off: u32 = sp_dram_addr & RDRAM_MASK;

    var row: u32 = 0;
    while (row < count) : (row += 1) {
        var i: u32 = 0;
        while (i < row_len) : (i += 1) {
            const mo: usize = @intCast((mem_off + i) & 0x0FFF);
            const do: usize = @intCast((dram_off + i) & RDRAM_MASK);
            if (to_rdram) {
                rdram[do] = if (is_imem) sp_imem[mo] else sp_dmem[mo];
            } else {
                if (is_imem) {
                    sp_imem[mo] = rdram[do];
                } else {
                    sp_dmem[mo] = rdram[do];
                }
            }
        }
        mem_off = (mem_off + row_len) & 0x0FFF;
        dram_off = (dram_off + row_len + skip) & RDRAM_MASK;
    }

    sp_mem_addr = (if (is_imem) @as(u32, 0x1000) else 0) | mem_off;
    sp_dram_addr = dram_off;
}

fn spWriteStatus(val: u32) void {
    if ((val & 0x0000_0001) != 0) sp_status &= ~@as(u32, 0x0001); // Clear HALT
    if ((val & 0x0000_0002) != 0) sp_status |= 0x0001; // Set HALT
    if ((val & 0x0000_0004) != 0) sp_status &= ~@as(u32, 0x0002); // Clear BROKE
    if ((val & 0x0000_0008) != 0) {
        mi_intr &= ~@as(u32, 0x01); // Clear SP INTR
        updateMiCauseIp2();
    }
    if ((val & 0x0000_0010) != 0) {
        mi_intr |= 0x01; // Set SP INTR
        updateMiCauseIp2();
    }
    if ((val & 0x0000_0020) != 0) sp_status &= ~@as(u32, 0x0020); // Clear SSTEP
    if ((val & 0x0000_0040) != 0) sp_status |= 0x0020; // Set SSTEP
    if ((val & 0x0000_0080) != 0) sp_status &= ~@as(u32, 0x0040); // Clear INTR_ON_BREAK
    if ((val & 0x0000_0100) != 0) sp_status |= 0x0040; // Set INTR_ON_BREAK

    // SIG0..SIG7 at status bits 7..14 controlled by write bits 9..24
    var sig: u5 = 0;
    while (sig < 8) : (sig += 1) {
        const clr_bit: u32 = @as(u32, 1) << @as(u5, @intCast(9 + @as(u32, sig) * 2));
        const set_bit: u32 = @as(u32, 1) << @as(u5, @intCast(10 + @as(u32, sig) * 2));
        const st_bit: u32 = @as(u32, 1) << @as(u5, @intCast(7 + @as(u32, sig)));
        if ((val & clr_bit) != 0) sp_status &= ~st_bit;
        if ((val & set_bit) != 0) sp_status |= st_bit;
    }

    // If unhalted, step RSP immediately (1 step if SSTEP, else up to 64 bounded steps)
    if ((sp_status & 0x01) == 0) {
        const burst: u32 = if ((sp_status & 0x20) != 0) 1 else 64;
        rspRunSteps(burst);
    }
}

fn spReadReg(off: u32) u32 {
    return switch (off) {
        0x00 => sp_mem_addr,
        0x04 => sp_dram_addr,
        0x08 => sp_rd_len,
        0x0C => sp_wr_len,
        0x10 => sp_status,
        0x14 => 0, // SP_DMA_FULL
        0x18 => 0, // SP_DMA_BUSY
        0x1C => blk: {
            const prev = sp_semaphore;
            sp_semaphore = 1;
            break :blk prev;
        },
        else => 0,
    };
}

fn spWriteReg(off: u32, val: u32) void {
    switch (off) {
        0x00 => sp_mem_addr = val & 0x1FFF,
        0x04 => sp_dram_addr = val & 0x00FF_FFFF,
        0x08 => {
            sp_rd_len = val;
            spExecuteDma(val, false);
        },
        0x0C => {
            sp_wr_len = val;
            spExecuteDma(val, true);
        },
        0x10 => spWriteStatus(val),
        0x1C => sp_semaphore = 0,
        else => {},
    }
}

inline fn rspDmemRead8(addr: u32) u8 {
    return sp_dmem[addr & 0x0FFF];
}

inline fn rspDmemWrite8(addr: u32, val: u8) void {
    sp_dmem[addr & 0x0FFF] = val;
}

inline fn rspDmemRead16(addr: u32) u16 {
    const a0 = addr & 0x0FFF;
    const a1 = (addr + 1) & 0x0FFF;
    return (@as(u16, sp_dmem[a0]) << 8) | @as(u16, sp_dmem[a1]);
}

inline fn rspDmemWrite16(addr: u32, val: u16) void {
    sp_dmem[addr & 0x0FFF] = @truncate(val >> 8);
    sp_dmem[(addr + 1) & 0x0FFF] = @truncate(val);
}

inline fn rspDmemRead32(addr: u32) u32 {
    return (@as(u32, sp_dmem[addr & 0x0FFF]) << 24) |
        (@as(u32, sp_dmem[(addr + 1) & 0x0FFF]) << 16) |
        (@as(u32, sp_dmem[(addr + 2) & 0x0FFF]) << 8) |
        @as(u32, sp_dmem[(addr + 3) & 0x0FFF]);
}

inline fn rspDmemWrite32(addr: u32, val: u32) void {
    sp_dmem[addr & 0x0FFF] = @truncate(val >> 24);
    sp_dmem[(addr + 1) & 0x0FFF] = @truncate(val >> 16);
    sp_dmem[(addr + 2) & 0x0FFF] = @truncate(val >> 8);
    sp_dmem[(addr + 3) & 0x0FFF] = @truncate(val);
}

inline fn rspSetGpr(idx: u5, val: u32) void {
    if (idx != 0) rsp_gpr[idx] = val;
}

inline fn rspVprReadByte(vt: u5, elem: usize) u8 {
    const e = elem & 15;
    const word = rsp_vpr[vt][e >> 1];
    return if ((e & 1) == 0) @truncate(word >> 8) else @truncate(word);
}

inline fn rspVprWriteByte(vt: u5, elem: usize, val: u8) void {
    const e = elem & 15;
    const lane = e >> 1;
    if ((e & 1) == 0) {
        rsp_vpr[vt][lane] = (rsp_vpr[vt][lane] & 0x00FF) | (@as(u16, val) << 8);
    } else {
        rsp_vpr[vt][lane] = (rsp_vpr[vt][lane] & 0xFF00) | @as(u16, val);
    }
}

inline fn rspVecLane(vt: u5, e: u4, lane: usize) u16 {
    if (e < 2) return rsp_vpr[vt][lane];
    if (e < 4) return rsp_vpr[vt][(lane & 6) | @as(usize, e & 1)];
    if (e < 8) return rsp_vpr[vt][(lane & 4) | @as(usize, e & 3)];
    return rsp_vpr[vt][@as(usize, e & 7)];
}

inline fn clampS16(v: i32) u16 {
    if (v > 32767) return @bitCast(@as(i16, 32767));
    if (v < -32768) return @bitCast(@as(i16, -32768));
    return @bitCast(@as(i16, @intCast(v)));
}

inline fn clampU16Signed(v: i64) u16 {
    if (v < 0) return 0;
    if (v > 32767) return 0xFFFF;
    return @intCast(v);
}

fn rspExecLwc2(instr: u32) void {
    const base: u5 = @truncate((instr >> 21) & 0x1F);
    const vt: u5 = @truncate((instr >> 16) & 0x1F);
    const subop: u5 = @truncate((instr >> 11) & 0x1F);
    const elem: usize = @intCast((instr >> 7) & 0x0F);
    const off7: i32 = @as(i32, @as(i7, @bitCast(@as(u7, @truncate(instr & 0x7F)))));

    switch (subop) {
        0x00 => { // LBV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7));
            rspVprWriteByte(vt, elem, rspDmemRead8(addr));
        },
        0x01 => { // LSV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 1));
            var i: usize = 0;
            while (i < 2 and elem + i < 16) : (i += 1) {
                rspVprWriteByte(vt, elem + i, rspDmemRead8(addr +% @as(u32, @intCast(i))));
            }
        },
        0x02 => { // LLV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 2));
            var i: usize = 0;
            while (i < 4 and elem + i < 16) : (i += 1) {
                rspVprWriteByte(vt, elem + i, rspDmemRead8(addr +% @as(u32, @intCast(i))));
            }
        },
        0x03 => { // LDV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 3));
            var i: usize = 0;
            while (i < 8 and elem + i < 16) : (i += 1) {
                rspVprWriteByte(vt, elem + i, rspDmemRead8(addr +% @as(u32, @intCast(i))));
            }
        },
        0x04 => { // LQV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 4));
            const end_addr = (addr & ~@as(u32, 15)) + 16;
            var a = addr;
            var e = elem;
            while (a < end_addr and e < 16) : ({
                a += 1;
                e += 1;
            }) {
                rspVprWriteByte(vt, e, rspDmemRead8(a));
            }
        },
        0x05 => { // LRV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 4));
            const start = 16 - (addr & 15);
            var a = addr & ~@as(u32, 15);
            var e: usize = @intCast(start);
            while (e < 16) : ({
                e += 1;
                a += 1;
            }) {
                rspVprWriteByte(vt, e, rspDmemRead8(a));
            }
        },
        else => {},
    }
}

fn rspExecSwc2(instr: u32) void {
    const base: u5 = @truncate((instr >> 21) & 0x1F);
    const vt: u5 = @truncate((instr >> 16) & 0x1F);
    const subop: u5 = @truncate((instr >> 11) & 0x1F);
    const elem: usize = @intCast((instr >> 7) & 0x0F);
    const off7: i32 = @as(i32, @as(i7, @bitCast(@as(u7, @truncate(instr & 0x7F)))));

    switch (subop) {
        0x00 => { // SBV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7));
            rspDmemWrite8(addr, rspVprReadByte(vt, elem));
        },
        0x01 => { // SSV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 1));
            var i: usize = 0;
            while (i < 2) : (i += 1) {
                rspDmemWrite8(addr +% @as(u32, @intCast(i)), rspVprReadByte(vt, (elem + i) & 15));
            }
        },
        0x02 => { // SLV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 2));
            var i: usize = 0;
            while (i < 4) : (i += 1) {
                rspDmemWrite8(addr +% @as(u32, @intCast(i)), rspVprReadByte(vt, (elem + i) & 15));
            }
        },
        0x03 => { // SDV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 3));
            var i: usize = 0;
            while (i < 8) : (i += 1) {
                rspDmemWrite8(addr +% @as(u32, @intCast(i)), rspVprReadByte(vt, (elem + i) & 15));
            }
        },
        0x04 => { // SQV
            const addr = rsp_gpr[base] +% @as(u32, @bitCast(off7 << 4));
            const end_addr = (addr & ~@as(u32, 15)) + 16;
            var a = addr;
            var e = elem;
            while (a < end_addr) : ({
                a += 1;
                e = (e + 1) & 15;
            }) {
                rspDmemWrite8(a, rspVprReadByte(vt, e));
            }
        },
        else => {},
    }
}

fn rspExecCop2(instr: u32) void {
    if ((instr & 0x0200_0000) == 0) {
        // Move to/from COP2
        const rs: u5 = @truncate((instr >> 21) & 0x1F);
        const rt: u5 = @truncate((instr >> 16) & 0x1F);
        const rd: u5 = @truncate((instr >> 11) & 0x1F);
        const elem: usize = @intCast((instr >> 7) & 0x0F);
        switch (rs) {
            0x00 => { // MFC2
                const b0 = rspVprReadByte(rd, elem);
                const b1 = rspVprReadByte(rd, (elem + 1) & 15);
                const hw: u16 = (@as(u16, b0) << 8) | @as(u16, b1);
                rspSetGpr(rt, signExt16(hw));
            },
            0x02 => { // CFC2
                const val: u16 = switch (rd & 3) {
                    0 => rsp_vco,
                    1 => rsp_vcc,
                    else => @as(u16, rsp_vce),
                };
                rspSetGpr(rt, signExt16(val));
            },
            0x04 => { // MTC2
                const v = rsp_gpr[rt];
                rspVprWriteByte(rd, elem, @truncate((v >> 8) & 0xFF));
                if (elem + 1 < 16) rspVprWriteByte(rd, elem + 1, @truncate(v & 0xFF));
            },
            0x06 => { // CTC2
                switch (rd & 3) {
                    0 => rsp_vco = @truncate(rsp_gpr[rt]),
                    1 => rsp_vcc = @truncate(rsp_gpr[rt]),
                    else => rsp_vce = @truncate(rsp_gpr[rt] & 0xFF),
                }
            },
            else => {},
        }
        return;
    }

    const e: u4 = @truncate((instr >> 21) & 0x0F);
    const vt: u5 = @truncate((instr >> 16) & 0x1F);
    const vs: u5 = @truncate((instr >> 11) & 0x1F);
    const vd: u5 = @truncate((instr >> 6) & 0x1F);
    const funct: u6 = @truncate(instr & 0x3F);

    var out: [8]u16 = [_]u16{0} ** 8;
    var i: usize = 0;
    while (i < 8) : (i += 1) {
        const s_u = rsp_vpr[vs][i];
        const t_u = rspVecLane(vt, e, i);
        const s_s: i32 = @as(i16, @bitCast(s_u));
        const t_s: i32 = @as(i16, @bitCast(t_u));
        const acc48: i64 = (@as(i64, @as(i16, @bitCast(rsp_acc_hi[i]))) << 32) |
            (@as(i64, rsp_acc_md[i]) << 16) |
            @as(i64, rsp_acc_lo[i]);

        switch (funct) {
            0x00 => { // VMULF
                const prod: i64 = @as(i64, s_s) * @as(i64, t_s) * 2 + 0x8000;
                rsp_acc_lo[i] = @truncate(@as(u64, @bitCast(prod)));
                rsp_acc_md[i] = @truncate(@as(u64, @bitCast(prod)) >> 16);
                rsp_acc_hi[i] = @truncate(@as(u64, @bitCast(prod)) >> 32);
                out[i] = clampS16(@intCast(prod >> 16));
            },
            0x01 => { // VMULU
                const prod: i64 = @as(i64, s_s) * @as(i64, t_s) * 2 + 0x8000;
                rsp_acc_lo[i] = @truncate(@as(u64, @bitCast(prod)));
                rsp_acc_md[i] = @truncate(@as(u64, @bitCast(prod)) >> 16);
                rsp_acc_hi[i] = @truncate(@as(u64, @bitCast(prod)) >> 32);
                out[i] = clampU16Signed(prod >> 16);
            },
            0x06 => { // VMUDN
                const prod: i64 = @as(i64, s_u) * @as(i64, t_s);
                rsp_acc_lo[i] = @truncate(@as(u64, @bitCast(prod)));
                rsp_acc_md[i] = @truncate(@as(u64, @bitCast(prod)) >> 16);
                rsp_acc_hi[i] = @truncate(@as(u64, @bitCast(prod)) >> 32);
                out[i] = rsp_acc_lo[i];
            },
            0x07 => { // VMUDH
                const prod: i64 = (@as(i64, s_s) * @as(i64, t_s)) << 16;
                rsp_acc_lo[i] = 0;
                rsp_acc_md[i] = @truncate(@as(u64, @bitCast(prod)) >> 16);
                rsp_acc_hi[i] = @truncate(@as(u64, @bitCast(prod)) >> 32);
                out[i] = clampS16(@intCast(prod >> 16));
            },
            0x08 => { // VMACF
                const prod: i64 = acc48 + @as(i64, s_s) * @as(i64, t_s) * 2;
                rsp_acc_lo[i] = @truncate(@as(u64, @bitCast(prod)));
                rsp_acc_md[i] = @truncate(@as(u64, @bitCast(prod)) >> 16);
                rsp_acc_hi[i] = @truncate(@as(u64, @bitCast(prod)) >> 32);
                out[i] = clampS16(@intCast(prod >> 16));
            },
            0x0F => { // VMADH
                const prod: i64 = acc48 + ((@as(i64, s_s) * @as(i64, t_s)) << 16);
                rsp_acc_lo[i] = @truncate(@as(u64, @bitCast(prod)));
                rsp_acc_md[i] = @truncate(@as(u64, @bitCast(prod)) >> 16);
                rsp_acc_hi[i] = @truncate(@as(u64, @bitCast(prod)) >> 32);
                out[i] = clampS16(@intCast(prod >> 16));
            },
            0x10 => { // VADD
                const carry: i32 = @intCast((rsp_vco >> @as(u4, @intCast(i))) & 1);
                const sum: i32 = s_s + t_s + carry;
                rsp_acc_lo[i] = @truncate(@as(u32, @bitCast(sum)));
                out[i] = clampS16(sum);
            },
            0x11 => { // VSUB
                const borrow: i32 = @intCast((rsp_vco >> @as(u4, @intCast(i))) & 1);
                const diff: i32 = s_s - t_s - borrow;
                rsp_acc_lo[i] = @truncate(@as(u32, @bitCast(diff)));
                out[i] = clampS16(diff);
            },
            0x13 => { // VABS
                const res: i32 = if (s_s < 0) -t_s else if (s_s == 0) 0 else t_s;
                rsp_acc_lo[i] = @truncate(@as(u32, @bitCast(res)));
                out[i] = clampS16(res);
            },
            0x14 => { // VADDC
                const sum: u32 = @as(u32, s_u) + @as(u32, t_u);
                rsp_acc_lo[i] = @truncate(sum);
                out[i] = @truncate(sum);
                if (sum > 0xFFFF) rsp_vco |= (@as(u16, 1) << @as(u4, @intCast(i))) else rsp_vco &= ~(@as(u16, 1) << @as(u4, @intCast(i)));
            },
            0x15 => { // VSUBC
                const diff: i32 = @as(i32, s_u) - @as(i32, t_u);
                rsp_acc_lo[i] = @truncate(@as(u32, @bitCast(diff)));
                out[i] = @truncate(@as(u32, @bitCast(diff)));
                if (diff < 0) rsp_vco |= (@as(u16, 1) << @as(u4, @intCast(i))) else rsp_vco &= ~(@as(u16, 1) << @as(u4, @intCast(i)));
            },
            0x1D => { // VSAR
                out[i] = switch (e) {
                    8 => rsp_acc_hi[i],
                    9 => rsp_acc_md[i],
                    10 => rsp_acc_lo[i],
                    else => 0,
                };
            },
            0x28 => { // VAND
                out[i] = s_u & t_u;
                rsp_acc_lo[i] = out[i];
            },
            0x29 => { // VNAND
                out[i] = ~(s_u & t_u);
                rsp_acc_lo[i] = out[i];
            },
            0x2A => { // VOR
                out[i] = s_u | t_u;
                rsp_acc_lo[i] = out[i];
            },
            0x2B => { // VNOR
                out[i] = ~(s_u | t_u);
                rsp_acc_lo[i] = out[i];
            },
            0x2C => { // VXOR
                out[i] = s_u ^ t_u;
                rsp_acc_lo[i] = out[i];
            },
            0x2D => { // VNXOR
                out[i] = ~(s_u ^ t_u);
                rsp_acc_lo[i] = out[i];
            },
            0x33 => { // VMOV
                out[i] = t_u;
                rsp_acc_lo[i] = t_u;
            },
            else => {
                out[i] = rsp_vpr[vd][i];
            },
        }
    }

    if (funct == 0x10 or funct == 0x11) {
        rsp_vco = 0;
    }
    if (funct != 0x37) { // Not VNOP
        rsp_vpr[vd] = out;
    }
}

fn rspStepOne() void {
    if ((sp_status & 0x01) != 0) return;

    const cur_pc = sp_pc & 0x0FFC;
    const instr = readBe32Slice(&sp_imem, cur_pc);
    const delay_pc = sp_next_pc & 0x0FFC;
    var target_pc = (delay_pc +% 4) & 0x0FFC;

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
        0x00 => switch (funct) {
            0x00 => rspSetGpr(rd, rsp_gpr[rt] << shamt),
            0x02 => rspSetGpr(rd, rsp_gpr[rt] >> shamt),
            0x03 => rspSetGpr(rd, @bitCast(@as(i32, @bitCast(rsp_gpr[rt])) >> shamt)),
            0x04 => rspSetGpr(rd, rsp_gpr[rt] << @as(u5, @truncate(rsp_gpr[rs]))),
            0x06 => rspSetGpr(rd, rsp_gpr[rt] >> @as(u5, @truncate(rsp_gpr[rs]))),
            0x07 => rspSetGpr(rd, @bitCast(@as(i32, @bitCast(rsp_gpr[rt])) >> @as(u5, @truncate(rsp_gpr[rs])))),
            0x08 => target_pc = rsp_gpr[rs] & 0x0FFC,
            0x09 => {
                const link = (cur_pc +% 8) & 0x0FFC;
                target_pc = rsp_gpr[rs] & 0x0FFC;
                rspSetGpr(rd, link);
            },
            0x0D => {
                // BREAK: set HALT + BROKE, optionally raise MI SP interrupt
                sp_status |= 0x03;
                if ((sp_status & 0x40) != 0) {
                    mi_intr |= 0x01;
                    updateMiCauseIp2();
                }
            },
            0x20, 0x21 => rspSetGpr(rd, rsp_gpr[rs] +% rsp_gpr[rt]),
            0x22, 0x23 => rspSetGpr(rd, rsp_gpr[rs] -% rsp_gpr[rt]),
            0x24 => rspSetGpr(rd, rsp_gpr[rs] & rsp_gpr[rt]),
            0x25 => rspSetGpr(rd, rsp_gpr[rs] | rsp_gpr[rt]),
            0x26 => rspSetGpr(rd, rsp_gpr[rs] ^ rsp_gpr[rt]),
            0x27 => rspSetGpr(rd, ~(rsp_gpr[rs] | rsp_gpr[rt])),
            0x2A => rspSetGpr(rd, if (@as(i32, @bitCast(rsp_gpr[rs])) < @as(i32, @bitCast(rsp_gpr[rt]))) 1 else 0),
            0x2B => rspSetGpr(rd, if (rsp_gpr[rs] < rsp_gpr[rt]) 1 else 0),
            else => {},
        },
        0x01 => {
            const s: i32 = @bitCast(rsp_gpr[rs]);
            switch (rt) {
                0x00 => if (s < 0) {
                    target_pc = (delay_pc +% branch_offset) & 0x0FFC;
                },
                0x01 => if (s >= 0) {
                    target_pc = (delay_pc +% branch_offset) & 0x0FFC;
                },
                0x10 => {
                    rspSetGpr(31, (cur_pc +% 8) & 0x0FFC);
                    if (s < 0) target_pc = (delay_pc +% branch_offset) & 0x0FFC;
                },
                0x11 => {
                    rspSetGpr(31, (cur_pc +% 8) & 0x0FFC);
                    if (s >= 0) target_pc = (delay_pc +% branch_offset) & 0x0FFC;
                },
                else => {},
            }
        },
        0x02 => target_pc = ((instr & 0x03FF_FFFF) << 2) & 0x0FFC,
        0x03 => {
            rspSetGpr(31, (cur_pc +% 8) & 0x0FFC);
            target_pc = ((instr & 0x03FF_FFFF) << 2) & 0x0FFC;
        },
        0x04 => if (rsp_gpr[rs] == rsp_gpr[rt]) {
            target_pc = (delay_pc +% branch_offset) & 0x0FFC;
        },
        0x05 => if (rsp_gpr[rs] != rsp_gpr[rt]) {
            target_pc = (delay_pc +% branch_offset) & 0x0FFC;
        },
        0x06 => if (@as(i32, @bitCast(rsp_gpr[rs])) <= 0) {
            target_pc = (delay_pc +% branch_offset) & 0x0FFC;
        },
        0x07 => if (@as(i32, @bitCast(rsp_gpr[rs])) > 0) {
            target_pc = (delay_pc +% branch_offset) & 0x0FFC;
        },
        0x08, 0x09 => rspSetGpr(rt, rsp_gpr[rs] +% imm_sext),
        0x0A => rspSetGpr(rt, if (@as(i32, @bitCast(rsp_gpr[rs])) < @as(i32, @bitCast(imm_sext))) 1 else 0),
        0x0B => rspSetGpr(rt, if (rsp_gpr[rs] < imm_sext) 1 else 0),
        0x0C => rspSetGpr(rt, rsp_gpr[rs] & imm_zext),
        0x0D => rspSetGpr(rt, rsp_gpr[rs] | imm_zext),
        0x0E => rspSetGpr(rt, rsp_gpr[rs] ^ imm_zext),
        0x0F => rspSetGpr(rt, imm_zext << 16),
        0x10 => {
            // RSP COP0 -> SP/DP MMIO regs
            if (rs == 0x00) {
                const v: u32 = if (rd < 8) spReadReg(@as(u32, rd) * 4) else if (rd < 16) dpcReadReg(@as(u32, rd - 8) * 4) else 0;
                rspSetGpr(rt, v);
            } else if (rs == 0x04) {
                if (rd < 8) spWriteReg(@as(u32, rd) * 4, rsp_gpr[rt]) else if (rd < 16) dpcWriteReg(@as(u32, rd - 8) * 4, rsp_gpr[rt]);
            }
        },
        0x12 => rspExecCop2(instr),
        0x20 => rspSetGpr(rt, signExt8(rspDmemRead8(rsp_gpr[rs] +% imm_sext))),
        0x21 => rspSetGpr(rt, signExt16(rspDmemRead16(rsp_gpr[rs] +% imm_sext))),
        0x23 => rspSetGpr(rt, rspDmemRead32(rsp_gpr[rs] +% imm_sext)),
        0x24 => rspSetGpr(rt, @as(u32, rspDmemRead8(rsp_gpr[rs] +% imm_sext))),
        0x25 => rspSetGpr(rt, @as(u32, rspDmemRead16(rsp_gpr[rs] +% imm_sext))),
        0x28 => rspDmemWrite8(rsp_gpr[rs] +% imm_sext, @truncate(rsp_gpr[rt])),
        0x29 => rspDmemWrite16(rsp_gpr[rs] +% imm_sext, @truncate(rsp_gpr[rt])),
        0x2B => rspDmemWrite32(rsp_gpr[rs] +% imm_sext, rsp_gpr[rt]),
        0x32 => rspExecLwc2(instr),
        0x3A => rspExecSwc2(instr),
        else => {},
    }

    rsp_gpr[0] = 0;
    sp_pc = delay_pc;
    sp_next_pc = target_pc;

    if ((sp_status & 0x20) != 0) {
        // Single-step mode re-halts after 1 instruction
        sp_status |= 0x01;
    }
}

fn rspRunSteps(max_steps: u32) void {
    var i: u32 = 0;
    while (i < max_steps and (sp_status & 0x01) == 0) : (i += 1) {
        rspStepOne();
    }
}

// ---------- Physical Memory Bus (Big-Endian) ----------

fn physRead8(paddr: u32) u8 {
    if (paddr < RDRAM_SIZE) {
        return rdram[paddr];
    }
    if (paddr >= 0x0400_0000 and paddr < 0x0400_1000) {
        return sp_dmem[paddr - 0x0400_0000];
    }
    if (paddr >= 0x0400_1000 and paddr < 0x0400_2000) {
        return sp_imem[paddr - 0x0400_1000];
    }
    if (paddr >= 0x1FC0_07C0 and paddr < 0x1FC0_0800) {
        return pif_ram[paddr - 0x1FC0_07C0];
    }
    if (paddr >= 0x1000_0000 and paddr < 0x1000_0000 + loaded_rom_len) {
        return rom_buf[paddr - 0x1000_0000];
    }
    return 0;
}

fn physRead16(paddr_in: u32) u16 {
    const paddr = paddr_in & ~@as(u32, 1);
    if (paddr + 1 < RDRAM_SIZE) {
        return readBe16Slice(&rdram, paddr);
    }
    if (paddr >= 0x0400_0000 and paddr + 1 < 0x0400_1000) {
        return readBe16Slice(&sp_dmem, paddr - 0x0400_0000);
    }
    if (paddr >= 0x0400_1000 and paddr + 1 < 0x0400_2000) {
        return readBe16Slice(&sp_imem, paddr - 0x0400_1000);
    }
    if (paddr >= 0x1FC0_07C0 and paddr + 1 < 0x1FC0_0800) {
        return readBe16Slice(&pif_ram, paddr - 0x1FC0_07C0);
    }
    if (paddr >= 0x1000_0000 and paddr + 1 < 0x1000_0000 + loaded_rom_len) {
        return readBe16Slice(&rom_buf, paddr - 0x1000_0000);
    }
    return 0;
}

fn physRead32(paddr_in: u32) u32 {
    const paddr = paddr_in & ~@as(u32, 3);
    if (paddr + 3 < RDRAM_SIZE) {
        return readBe32Slice(&rdram, paddr);
    }
    // RSP DMEM / IMEM
    if (paddr >= 0x0400_0000 and paddr + 3 < 0x0400_1000) {
        return readBe32Slice(&sp_dmem, paddr - 0x0400_0000);
    }
    if (paddr >= 0x0400_1000 and paddr + 3 < 0x0400_2000) {
        return readBe32Slice(&sp_imem, paddr - 0x0400_1000);
    }
    // SP MMIO: 0x04040000..0x0404001F
    if (paddr >= 0x0404_0000 and paddr < 0x0404_0020) {
        return spReadReg(paddr - 0x0404_0000);
    }
    // SP PC: 0x04080000
    if (paddr == 0x0408_0000) {
        return sp_pc & 0x0FFC;
    }
    // DP Command MMIO: 0x04100000..0x0410001F
    if (paddr >= 0x0410_0000 and paddr < 0x0410_0020) {
        return dpcReadReg(paddr - 0x0410_0000);
    }
    // MI MMIO: 0x04300000..0x0430000F
    if (paddr >= 0x0430_0000 and paddr < 0x0430_0010) {
        return switch (paddr - 0x0430_0000) {
            0x00 => mi_mode,
            0x04 => 0x0202_0102, // MI_VERSION
            0x08 => mi_intr,
            0x0C => mi_intr_mask,
            else => 0,
        };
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
    // AI MMIO: 0x04500000..0x04500017
    if (paddr >= 0x0450_0000 and paddr < 0x0450_0018) {
        return switch (paddr - 0x0450_0000) {
            0x00 => ai_dram_addr,
            0x04 => if (ai_fifo_count > 0) ai_fifo_len[0] else 0,
            0x08 => ai_control,
            0x0C => blk: {
                var status: u32 = 0;
                if (ai_fifo_count > 0) status |= 0x4000_0000;
                if (ai_fifo_count >= 2) status |= 0x8000_0001;
                if ((ai_control & 1) != 0) status |= 0x0200_0000;
                break :blk status;
            },
            0x10 => ai_dacrate,
            0x14 => ai_bitrate,
            else => 0,
        };
    }
    // PI MMIO: 0x04600000..0x04600033
    if (paddr >= 0x0460_0000 and paddr < 0x0460_0034) {
        return switch (paddr - 0x0460_0000) {
            0x00 => pi_dram_addr,
            0x04 => pi_cart_addr,
            0x08 => pi_rd_len,
            0x0C => pi_wr_len,
            0x10 => pi_status,
            else => |off| blk: {
                const idx = (off - 0x14) >> 2;
                break :blk if (idx < pi_bsd.len) pi_bsd[idx] else 0;
            },
        };
    }
    // SI MMIO: 0x04800000..0x0480001B
    if (paddr >= 0x0480_0000 and paddr < 0x0480_001C) {
        return switch (paddr - 0x0480_0000) {
            0x00 => si_dram_addr,
            0x18 => 0,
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

fn physWrite8(paddr: u32, val: u8) void {
    if (paddr < RDRAM_SIZE) {
        rdram[paddr] = val;
        return;
    }
    if (paddr >= 0x0400_0000 and paddr < 0x0400_1000) {
        sp_dmem[paddr - 0x0400_0000] = val;
        return;
    }
    if (paddr >= 0x0400_1000 and paddr < 0x0400_2000) {
        sp_imem[paddr - 0x0400_1000] = val;
        return;
    }
    if (paddr >= 0x1FC0_07C0 and paddr < 0x1FC0_0800) {
        pif_ram[paddr - 0x1FC0_07C0] = val;
        if (paddr == 0x1FC0_07FF) processPifJoybusCommands();
    }
}

fn physWrite16(paddr_in: u32, val: u16) void {
    const paddr = paddr_in & ~@as(u32, 1);
    if (paddr + 1 < RDRAM_SIZE) {
        writeBe16Slice(&rdram, paddr, val);
        return;
    }
    if (paddr >= 0x0400_0000 and paddr + 1 < 0x0400_1000) {
        writeBe16Slice(&sp_dmem, paddr - 0x0400_0000, val);
        return;
    }
    if (paddr >= 0x0400_1000 and paddr + 1 < 0x0400_2000) {
        writeBe16Slice(&sp_imem, paddr - 0x0400_1000, val);
        return;
    }
    if (paddr >= 0x1FC0_07C0 and paddr + 1 < 0x1FC0_0800) {
        writeBe16Slice(&pif_ram, paddr - 0x1FC0_07C0, val);
    }
}

fn physWrite32(paddr_in: u32, val: u32) void {
    const paddr = paddr_in & ~@as(u32, 3);
    if (paddr + 3 < RDRAM_SIZE) {
        writeBe32Slice(&rdram, paddr, val);
        return;
    }
    // RSP DMEM / IMEM
    if (paddr >= 0x0400_0000 and paddr + 3 < 0x0400_1000) {
        writeBe32Slice(&sp_dmem, paddr - 0x0400_0000, val);
        return;
    }
    if (paddr >= 0x0400_1000 and paddr + 3 < 0x0400_2000) {
        writeBe32Slice(&sp_imem, paddr - 0x0400_1000, val);
        return;
    }
    // SP MMIO
    if (paddr >= 0x0404_0000 and paddr < 0x0404_0020) {
        spWriteReg(paddr - 0x0404_0000, val);
        return;
    }
    // SP PC
    if (paddr == 0x0408_0000) {
        sp_pc = val & 0x0FFC;
        sp_next_pc = (sp_pc +% 4) & 0x0FFC;
        return;
    }
    // DP Command MMIO
    if (paddr >= 0x0410_0000 and paddr < 0x0410_0020) {
        dpcWriteReg(paddr - 0x0410_0000, val);
        return;
    }
    // MI MMIO
    if (paddr >= 0x0430_0000 and paddr < 0x0430_0010) {
        switch (paddr - 0x0430_0000) {
            0x00 => {
                mi_mode = (mi_mode & ~@as(u32, 0x7F)) | (val & 0x7F);
                if ((val & 0x0080) != 0) mi_mode &= ~@as(u32, 0x0080);
                if ((val & 0x0100) != 0) mi_mode |= 0x0080;
                if ((val & 0x0200) != 0) mi_mode &= ~@as(u32, 0x0100);
                if ((val & 0x0400) != 0) mi_mode |= 0x0100;
                if ((val & 0x0800) != 0) {
                    mi_intr &= ~@as(u32, 0x20); // Clear DP interrupt
                    updateMiCauseIp2();
                }
                if ((val & 0x1000) != 0) mi_mode &= ~@as(u32, 0x0200);
                if ((val & 0x2000) != 0) mi_mode |= 0x0200;
            },
            0x0C => {
                var b: u5 = 0;
                while (b < 6) : (b += 1) {
                    const clr_mask: u32 = @as(u32, 1) << @as(u5, @intCast(@as(u32, b) * 2));
                    const set_mask: u32 = @as(u32, 1) << @as(u5, @intCast(@as(u32, b) * 2 + 1));
                    const bit_mask: u32 = @as(u32, 1) << b;
                    if ((val & clr_mask) != 0) mi_intr_mask &= ~bit_mask;
                    if ((val & set_mask) != 0) mi_intr_mask |= bit_mask;
                }
                updateMiCauseIp2();
            },
            else => {},
        }
        return;
    }
    // VI MMIO
    if (paddr >= 0x0440_0000 and paddr < 0x0440_0038) {
        switch (paddr - 0x0440_0000) {
            0x00 => vi_ctrl = val,
            0x04 => vi_origin = val & 0x00FF_FFFF,
            0x08 => vi_width = val & 0x0000_0FFF,
            0x0C => vi_v_intr = val & 0x0000_03FF,
            0x10 => {
                mi_intr &= ~@as(u32, 0x08);
                updateMiCauseIp2();
            },
            else => |off| {
                const idx = (off - 0x14) >> 2;
                if (idx < vi_regs_extra.len) vi_regs_extra[idx] = val;
            },
        }
        return;
    }
    // AI MMIO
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
            0x0C => {
                ai_irq = 0;
                mi_intr &= ~@as(u32, 0x04);
                updateMiCauseIp2();
            },
            0x10 => ai_dacrate = val & 0x3FFF,
            0x14 => ai_bitrate = val & 0x0F,
            else => {},
        }
        return;
    }
    // PI (Peripheral Interface) MMIO: 0x04600000..0x04600033
    if (paddr >= 0x0460_0000 and paddr < 0x0460_0034) {
        switch (paddr - 0x0460_0000) {
            0x00 => pi_dram_addr = val & 0x00FF_FFFE,
            0x04 => pi_cart_addr = val & 0xFFFF_FFFE,
            0x08 => {
                // PI_RD_LEN: RDRAM -> Cart/SRAM
                pi_rd_len = val & 0x00FF_FFFF;
                const copy_len: u32 = pi_rd_len + 1;
                pi_dram_addr = (pi_dram_addr +% copy_len) & 0x00FF_FFFE;
                pi_cart_addr = (pi_cart_addr +% copy_len) & 0xFFFF_FFFE;
                pi_status |= 0x08;
                mi_intr |= 0x10;
                updateMiCauseIp2();
            },
            0x0C => {
                // PI_WR_LEN: Cart ROM -> RDRAM DMA
                pi_wr_len = val & 0x00FF_FFFF;
                const copy_len: u32 = @min(pi_wr_len + 1, RDRAM_SIZE);
                const cart_off: u32 = pi_cart_addr & 0x0FFF_FFFF;
                const dram_off: u32 = pi_dram_addr & RDRAM_MASK;
                var i: u32 = 0;
                while (i < copy_len) : (i += 1) {
                    const dst: usize = @intCast((dram_off + i) & RDRAM_MASK);
                    const src = cart_off + i;
                    rdram[dst] = if (src < loaded_rom_len) rom_buf[src] else 0;
                }
                pi_dram_addr = (pi_dram_addr +% copy_len) & 0x00FF_FFFE;
                pi_cart_addr = (pi_cart_addr +% copy_len) & 0xFFFF_FFFE;
                pi_status |= 0x08;
                mi_intr |= 0x10;
                updateMiCauseIp2();
            },
            0x10 => {
                if ((val & 0x01) != 0) pi_status = 0;
                if ((val & 0x02) != 0) {
                    pi_status &= ~@as(u32, 0x08);
                    mi_intr &= ~@as(u32, 0x10);
                    updateMiCauseIp2();
                }
            },
            else => |off| {
                const idx = (off - 0x14) >> 2;
                if (idx < pi_bsd.len) pi_bsd[idx] = val;
            },
        }
        return;
    }
    // SI MMIO
    if (paddr >= 0x0480_0000 and paddr < 0x0480_001C) {
        switch (paddr - 0x0480_0000) {
            0x00 => si_dram_addr = val & 0x00FF_FFFC,
            0x04 => {
                processPifJoybusCommands();
                const dram_off: usize = @intCast(si_dram_addr & RDRAM_MASK);
                if (dram_off + PIF_RAM_SIZE <= RDRAM_SIZE) {
                    @memcpy(rdram[dram_off .. dram_off + PIF_RAM_SIZE], &pif_ram);
                }
            },
            0x10 => {
                const dram_off: usize = @intCast(si_dram_addr & RDRAM_MASK);
                if (dram_off + PIF_RAM_SIZE <= RDRAM_SIZE) {
                    @memcpy(&pif_ram, rdram[dram_off .. dram_off + PIF_RAM_SIZE]);
                    processPifJoybusCommands();
                }
            },
            0x18 => {
                mi_intr &= ~@as(u32, 0x02);
                updateMiCauseIp2();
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

fn cpuRead8(vaddr: u32) u8 {
    const tr = translateCpuAddr(vaddr, false);
    if (!tr.ok) return 0;
    return physRead8(tr.paddr);
}

fn cpuRead16(vaddr: u32) u16 {
    const tr = translateCpuAddr(vaddr, false);
    if (!tr.ok) return 0;
    return physRead16(tr.paddr);
}

fn cpuRead32(vaddr: u32) u32 {
    const tr = translateCpuAddr(vaddr, false);
    if (!tr.ok) return 0;
    return physRead32(tr.paddr);
}

fn cpuWrite8(vaddr: u32, val: u8) void {
    const tr = translateCpuAddr(vaddr, true);
    if (!tr.ok) return;
    physWrite8(tr.paddr, val);
}

fn cpuWrite16(vaddr: u32, val: u16) void {
    const tr = translateCpuAddr(vaddr, true);
    if (!tr.ok) return;
    physWrite16(tr.paddr, val);
}

fn cpuWrite32(vaddr: u32, val: u32) void {
    const tr = translateCpuAddr(vaddr, true);
    if (!tr.ok) return;
    physWrite32(tr.paddr, val);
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
        mi_intr |= 0x04;
        updateMiCauseIp2();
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

fn execCop0(rs: u5, rt: u5, rd: u5, funct: u6) bool {
    // Returns true if ERET directly set pc/next_pc
    if (rs == 0x00) {
        // MFC0
        const val: u32 = switch (rd) {
            CP0_RANDOM => blk: {
                const wired = cp0[CP0_WIRED] & 31;
                const span: u32 = 32 - wired;
                const r: u32 = if (span == 0) 31 else wired + @as(u32, @intCast(total_cycles % span));
                cp0[CP0_RANDOM] = r;
                break :blk r;
            },
            else => cp0[rd],
        };
        setGpr(rt, val);
    } else if (rs == 0x04) {
        // MTC0
        const v = gpr[rt];
        switch (rd) {
            CP0_INDEX => cp0[CP0_INDEX] = v & 0x8000_003F,
            CP0_RANDOM, CP0_BADVADDR, CP0_PRID => {}, // Read-only
            CP0_ENTRYLO0 => cp0[CP0_ENTRYLO0] = v & 0x3FFF_FFFF,
            CP0_ENTRYLO1 => cp0[CP0_ENTRYLO1] = v & 0x3FFF_FFFF,
            CP0_CONTEXT => cp0[CP0_CONTEXT] = (cp0[CP0_CONTEXT] & 0x007F_FFF0) | (v & 0xFF80_0000),
            CP0_PAGEMASK => cp0[CP0_PAGEMASK] = v & 0x01FF_E000,
            CP0_WIRED => {
                cp0[CP0_WIRED] = v & 0x1F;
                cp0[CP0_RANDOM] = 31;
            },
            CP0_COUNT => cp0[CP0_COUNT] = v,
            CP0_ENTRYHI => cp0[CP0_ENTRYHI] = v & 0xFFFF_E0FF,
            CP0_COMPARE => {
                cp0[CP0_COMPARE] = v;
                cp0[CP0_CAUSE] &= ~@as(u32, 0x8000); // Writing Compare clears IP7
            },
            CP0_STATUS => cp0[CP0_STATUS] = v,
            CP0_CAUSE => {
                // Only software interrupt bits IP0/IP1 (bits 8..9) are writable
                cp0[CP0_CAUSE] = (cp0[CP0_CAUSE] & ~@as(u32, 0x0300)) | (v & 0x0300);
            },
            CP0_EPC => cp0[CP0_EPC] = v,
            CP0_CONFIG => cp0[CP0_CONFIG] = v,
            CP0_ERROREPC => cp0[CP0_ERROREPC] = v,
            else => cp0[rd] = v,
        }
    } else if ((rs & 0x10) != 0) {
        // CO=1 TLB & ERET operations
        switch (funct) {
            0x01 => {
                // TLBR
                const idx: usize = cp0[CP0_INDEX] & 31;
                const e = tlb[idx];
                cp0[CP0_PAGEMASK] = e.page_mask;
                cp0[CP0_ENTRYHI] = e.entry_hi;
                const gbit: u32 = if (e.global) 1 else 0;
                cp0[CP0_ENTRYLO0] = (e.entry_lo0 & ~@as(u32, 1)) | gbit;
                cp0[CP0_ENTRYLO1] = (e.entry_lo1 & ~@as(u32, 1)) | gbit;
            },
            0x02 => {
                // TLBWI
                const idx: usize = cp0[CP0_INDEX] & 31;
                const g = ((cp0[CP0_ENTRYLO0] & 1) != 0) and ((cp0[CP0_ENTRYLO1] & 1) != 0);
                tlb[idx] = .{
                    .entry_hi = cp0[CP0_ENTRYHI] & ~cp0[CP0_PAGEMASK],
                    .entry_lo0 = cp0[CP0_ENTRYLO0] & ~@as(u32, 1),
                    .entry_lo1 = cp0[CP0_ENTRYLO1] & ~@as(u32, 1),
                    .page_mask = cp0[CP0_PAGEMASK] & 0x01FF_E000,
                    .global = g,
                };
            },
            0x06 => {
                // TLBWR
                const wired = cp0[CP0_WIRED] & 31;
                const span: u32 = 32 - wired;
                const idx: usize = if (span == 0) 31 else @intCast(wired + @as(u32, @intCast(total_cycles % span)));
                cp0[CP0_RANDOM] = @intCast(idx);
                const g = ((cp0[CP0_ENTRYLO0] & 1) != 0) and ((cp0[CP0_ENTRYLO1] & 1) != 0);
                tlb[idx] = .{
                    .entry_hi = cp0[CP0_ENTRYHI] & ~cp0[CP0_PAGEMASK],
                    .entry_lo0 = cp0[CP0_ENTRYLO0] & ~@as(u32, 1),
                    .entry_lo1 = cp0[CP0_ENTRYLO1] & ~@as(u32, 1),
                    .page_mask = cp0[CP0_PAGEMASK] & 0x01FF_E000,
                    .global = g,
                };
            },
            0x08 => {
                // TLBP
                const hi_reg = cp0[CP0_ENTRYHI];
                const cur_asid = hi_reg & 0xFF;
                cp0[CP0_INDEX] = 0x8000_0000; // Probe failure by default
                var i: usize = 0;
                while (i < 32) : (i += 1) {
                    const e = tlb[i];
                    const mask = e.page_mask & 0x01FF_E000;
                    const vpn2_mask = ~(mask | 0x1FFF);
                    if ((e.entry_hi & vpn2_mask) == (hi_reg & vpn2_mask) and
                        (e.global or (e.entry_hi & 0xFF) == cur_asid))
                    {
                        cp0[CP0_INDEX] = @intCast(i);
                        break;
                    }
                }
            },
            0x18 => {
                // ERET (no branch delay slot)
                if ((cp0[CP0_STATUS] & 0x04) != 0) {
                    pc = cp0[CP0_ERROREPC];
                    cp0[CP0_STATUS] &= ~@as(u32, 0x04);
                } else {
                    pc = cp0[CP0_EPC];
                    cp0[CP0_STATUS] &= ~@as(u32, 0x02);
                }
                next_pc = pc +% 4;
                in_delay_slot = false;
                return true;
            },
            else => {},
        }
    }
    return false;
}

fn execCop1(rs: u5, rt: u5, rd: u5, shamt: u5, funct: u6, delay_pc: u32, branch_offset: u32, target_pc: *u32, nullify_delay: *bool, next_is_delay: *bool) void {
    const fs = rd;
    const ft = rt;
    const fd = shamt;

    switch (rs) {
        0x00 => setGpr(rt, readFpr32(fs)), // MFC1
        0x01 => setGpr(rt, @truncate(readFpr64(fs))), // DMFC1
        0x02 => { // CFC1
            const v: u32 = if (fs == 0) FCR0_VALUE else if (fs == 31) fcr31 else 0;
            setGpr(rt, v);
        },
        0x04 => writeFpr32(fs, gpr[rt]), // MTC1
        0x05 => writeFpr64(fs, @as(u64, gpr[rt])), // DMTC1
        0x06 => { // CTC1
            if (fs == 31) fcr31 = gpr[rt] & 0x0183_FFFF;
        },
        0x08 => {
            // BC1F / BC1T / BC1FL / BC1TL
            next_is_delay.* = true;
            const cond = (fcr31 & 0x0080_0000) != 0;
            switch (rt & 3) {
                0 => if (!cond) {
                    target_pc.* = delay_pc +% branch_offset;
                },
                1 => if (cond) {
                    target_pc.* = delay_pc +% branch_offset;
                },
                2 => if (!cond) {
                    target_pc.* = delay_pc +% branch_offset;
                } else {
                    nullify_delay.* = true;
                },
                else => if (cond) {
                    target_pc.* = delay_pc +% branch_offset;
                } else {
                    nullify_delay.* = true;
                },
            }
        },
        0x10 => {
            // Single-precision (.S)
            const a = readFprS(fs);
            const b = readFprS(ft);
            switch (funct) {
                0x00 => writeFprS(fd, a + b), // ADD.S
                0x01 => writeFprS(fd, a - b), // SUB.S
                0x02 => writeFprS(fd, a * b), // MUL.S
                0x03 => writeFprS(fd, a / b), // DIV.S
                0x04 => writeFprS(fd, @sqrt(a)), // SQRT.S
                0x05 => writeFprS(fd, @abs(a)), // ABS.S
                0x06 => writeFpr32(fd, readFpr32(fs)), // MOV.S
                0x07 => writeFprS(fd, -a), // NEG.S
                0x0C => writeFpr32(fd, @bitCast(f64ToI32Safe(roundEvenF64(@as(f64, a))))), // ROUND.W.S
                0x0D => writeFpr32(fd, @bitCast(f64ToI32Safe(@trunc(@as(f64, a))))), // TRUNC.W.S
                0x0E => writeFpr32(fd, @bitCast(f64ToI32Safe(@ceil(@as(f64, a))))), // CEIL.W.S
                0x0F => writeFpr32(fd, @bitCast(f64ToI32Safe(@floor(@as(f64, a))))), // FLOOR.W.S
                0x21 => writeFprD(fd, @as(f64, a)), // CVT.D.S
                0x24 => writeFpr32(fd, @bitCast(convertF64WithRm(@as(f64, a)))), // CVT.W.S
                0x30...0x3F => {
                    const un = (a != a) or (b != b);
                    const eq = (!un) and (a == b);
                    const lt = (!un) and (a < b);
                    const res = (((funct & 1) != 0) and un) or (((funct & 2) != 0) and eq) or (((funct & 4) != 0) and lt);
                    if (res) {
                        fcr31 |= 0x0080_0000;
                    } else {
                        fcr31 &= ~@as(u32, 0x0080_0000);
                    }
                },
                else => {},
            }
        },
        0x11 => {
            // Double-precision (.D)
            const a = readFprD(fs);
            const b = readFprD(ft);
            switch (funct) {
                0x00 => writeFprD(fd, a + b), // ADD.D
                0x01 => writeFprD(fd, a - b), // SUB.D
                0x02 => writeFprD(fd, a * b), // MUL.D
                0x03 => writeFprD(fd, a / b), // DIV.D
                0x04 => writeFprD(fd, @sqrt(a)), // SQRT.D
                0x05 => writeFprD(fd, @abs(a)), // ABS.D
                0x06 => writeFpr64(fd, readFpr64(fs)), // MOV.D
                0x07 => writeFprD(fd, -a), // NEG.D
                0x0C => writeFpr32(fd, @bitCast(f64ToI32Safe(roundEvenF64(a)))), // ROUND.W.D
                0x0D => writeFpr32(fd, @bitCast(f64ToI32Safe(@trunc(a)))), // TRUNC.W.D
                0x0E => writeFpr32(fd, @bitCast(f64ToI32Safe(@ceil(a)))), // CEIL.W.D
                0x0F => writeFpr32(fd, @bitCast(f64ToI32Safe(@floor(a)))), // FLOOR.W.D
                0x20 => writeFprS(fd, @floatCast(a)), // CVT.S.D
                0x24 => writeFpr32(fd, @bitCast(convertF64WithRm(a))), // CVT.W.D
                0x30...0x3F => {
                    const un = (a != a) or (b != b);
                    const eq = (!un) and (a == b);
                    const lt = (!un) and (a < b);
                    const res = (((funct & 1) != 0) and un) or (((funct & 2) != 0) and eq) or (((funct & 4) != 0) and lt);
                    if (res) {
                        fcr31 |= 0x0080_0000;
                    } else {
                        fcr31 &= ~@as(u32, 0x0080_0000);
                    }
                },
                else => {},
            }
        },
        0x14 => {
            // Fixed-point Word (.W)
            const w: i32 = @bitCast(readFpr32(fs));
            switch (funct) {
                0x20 => writeFprS(fd, @floatFromInt(w)), // CVT.S.W
                0x21 => writeFprD(fd, @floatFromInt(w)), // CVT.D.W
                else => {},
            }
        },
        0x15 => {
            // Fixed-point Long (.L)
            const w: i64 = @bitCast(readFpr64(fs));
            switch (funct) {
                0x20 => writeFprS(fd, @floatFromInt(w)), // CVT.S.L
                0x21 => writeFprD(fd, @floatFromInt(w)), // CVT.D.L
                else => {},
            }
        },
        else => {},
    }
}

fn stepOneInstruction() i32 {
    if (!rom_loaded) {
        last_error = ERR_NO_ROM_LOADED;
        return -@as(i32, @intCast(ERR_NO_ROM_LOADED));
    }
    if (halted) {
        return 0;
    }

    // Check pending interrupts (Compare IP7, MI IP2, software IP0/IP1)
    updateMiCauseIp2();
    const status = cp0[CP0_STATUS];
    if ((status & 0x01) != 0 and (status & 0x06) == 0 and (status & cp0[CP0_CAUSE] & 0xFF00) != 0) {
        dispatchException(0, false, 0, pc, in_delay_slot);
    }

    pending_exc = false;
    const cur_pc = pc;
    const cur_bd = in_delay_slot;
    const instr = cpuRead32(cur_pc);
    if (pending_exc) {
        dispatchException(pending_exc_code, pending_exc_tlb_refill, pending_exc_badvaddr, cur_pc, cur_bd);
        total_cycles +%= 1;
        frame_cycles +%= 1;
        fuel_used +%= 1;
        return 1;
    }

    const delay_pc = next_pc;
    var target_pc = delay_pc +% 4;
    var nullify_delay = false;
    var next_is_delay = false;
    var eret_executed = false;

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
            switch (funct) {
                0x00 => setGpr(rd, gpr[rt] << shamt),
                0x02 => setGpr(rd, gpr[rt] >> shamt),
                0x03 => {
                    const s: i32 = @bitCast(gpr[rt]);
                    setGpr(rd, @bitCast(s >> shamt));
                },
                0x04 => {
                    const s: u5 = @truncate(gpr[rs] & 0x1F);
                    setGpr(rd, gpr[rt] << s);
                },
                0x06 => {
                    const s: u5 = @truncate(gpr[rs] & 0x1F);
                    setGpr(rd, gpr[rt] >> s);
                },
                0x07 => {
                    const s: u5 = @truncate(gpr[rs] & 0x1F);
                    const v: i32 = @bitCast(gpr[rt]);
                    setGpr(rd, @bitCast(v >> s));
                },
                0x08 => {
                    target_pc = gpr[rs];
                    next_is_delay = true;
                },
                0x09 => {
                    const link = cur_pc +% 8;
                    target_pc = gpr[rs];
                    setGpr(rd, link);
                    next_is_delay = true;
                },
                0x0C, 0x0D => {
                    cp0[CP0_EPC] = cur_pc;
                    halted = true;
                },
                0x0F => {}, // SYNC
                0x10 => setGpr(rd, hi),
                0x11 => hi = gpr[rs],
                0x12 => setGpr(rd, lo),
                0x13 => lo = gpr[rs],
                0x18 => {
                    const a: i64 = @as(i32, @bitCast(gpr[rs]));
                    const b: i64 = @as(i32, @bitCast(gpr[rt]));
                    const prod: u64 = @bitCast(a *% b);
                    lo = @truncate(prod);
                    hi = @truncate(prod >> 32);
                },
                0x19 => {
                    const prod: u64 = @as(u64, gpr[rs]) *% @as(u64, gpr[rt]);
                    lo = @truncate(prod);
                    hi = @truncate(prod >> 32);
                },
                0x1A => {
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
                    const denom = gpr[rt];
                    if (denom != 0) {
                        lo = gpr[rs] / denom;
                        hi = gpr[rs] % denom;
                    }
                },
                0x20, 0x21, 0x2D => setGpr(rd, gpr[rs] +% gpr[rt]),
                0x22, 0x23, 0x2F => setGpr(rd, gpr[rs] -% gpr[rt]),
                0x24 => setGpr(rd, gpr[rs] & gpr[rt]),
                0x25 => setGpr(rd, gpr[rs] | gpr[rt]),
                0x26 => setGpr(rd, gpr[rs] ^ gpr[rt]),
                0x27 => setGpr(rd, ~(gpr[rs] | gpr[rt])),
                0x2A => {
                    const a: i32 = @bitCast(gpr[rs]);
                    const b: i32 = @bitCast(gpr[rt]);
                    setGpr(rd, if (a < b) 1 else 0);
                },
                0x2B => setGpr(rd, if (gpr[rs] < gpr[rt]) 1 else 0),
                else => {
                    last_error = ERR_UNIMPLEMENTED_OPCODE;
                    halted = true;
                    return -@as(i32, @intCast(ERR_UNIMPLEMENTED_OPCODE));
                },
            }
        },
        0x01 => {
            const s: i32 = @bitCast(gpr[rs]);
            next_is_delay = true;
            switch (rt) {
                0x00 => if (s < 0) {
                    target_pc = delay_pc +% branch_offset;
                },
                0x01 => if (s >= 0) {
                    target_pc = delay_pc +% branch_offset;
                },
                0x02 => if (s < 0) {
                    target_pc = delay_pc +% branch_offset;
                } else {
                    nullify_delay = true;
                },
                0x03 => if (s >= 0) {
                    target_pc = delay_pc +% branch_offset;
                } else {
                    nullify_delay = true;
                },
                0x10 => {
                    setGpr(31, cur_pc +% 8);
                    if (s < 0) target_pc = delay_pc +% branch_offset;
                },
                0x11 => {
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
            target_pc = (delay_pc & 0xF000_0000) | ((instr & 0x03FF_FFFF) << 2);
            next_is_delay = true;
        },
        0x03 => {
            setGpr(31, cur_pc +% 8);
            target_pc = (delay_pc & 0xF000_0000) | ((instr & 0x03FF_FFFF) << 2);
            next_is_delay = true;
        },
        0x04 => {
            next_is_delay = true;
            if (gpr[rs] == gpr[rt]) target_pc = delay_pc +% branch_offset;
        },
        0x05 => {
            next_is_delay = true;
            if (gpr[rs] != gpr[rt]) target_pc = delay_pc +% branch_offset;
        },
        0x06 => {
            next_is_delay = true;
            const s: i32 = @bitCast(gpr[rs]);
            if (s <= 0) target_pc = delay_pc +% branch_offset;
        },
        0x07 => {
            next_is_delay = true;
            const s: i32 = @bitCast(gpr[rs]);
            if (s > 0) target_pc = delay_pc +% branch_offset;
        },
        0x08, 0x09, 0x19 => setGpr(rt, gpr[rs] +% imm_sext),
        0x0A => {
            const a: i32 = @bitCast(gpr[rs]);
            const b: i32 = @bitCast(imm_sext);
            setGpr(rt, if (a < b) 1 else 0);
        },
        0x0B => setGpr(rt, if (gpr[rs] < imm_sext) 1 else 0),
        0x0C => setGpr(rt, gpr[rs] & imm_zext),
        0x0D => setGpr(rt, gpr[rs] | imm_zext),
        0x0E => setGpr(rt, gpr[rs] ^ imm_zext),
        0x0F => setGpr(rt, imm_zext << 16),
        0x10 => {
            eret_executed = execCop0(rs, rt, rd, funct);
        },
        0x11 => {
            execCop1(rs, rt, rd, shamt, funct, delay_pc, branch_offset, &target_pc, &nullify_delay, &next_is_delay);
        },
        0x14 => {
            next_is_delay = true;
            if (gpr[rs] == gpr[rt]) {
                target_pc = delay_pc +% branch_offset;
            } else {
                nullify_delay = true;
            }
        },
        0x15 => {
            next_is_delay = true;
            if (gpr[rs] != gpr[rt]) {
                target_pc = delay_pc +% branch_offset;
            } else {
                nullify_delay = true;
            }
        },
        0x16 => {
            next_is_delay = true;
            if (@as(i32, @bitCast(gpr[rs])) <= 0) {
                target_pc = delay_pc +% branch_offset;
            } else {
                nullify_delay = true;
            }
        },
        0x17 => {
            next_is_delay = true;
            if (@as(i32, @bitCast(gpr[rs])) > 0) {
                target_pc = delay_pc +% branch_offset;
            } else {
                nullify_delay = true;
            }
        },
        0x20 => {
            const val = cpuRead8(gpr[rs] +% imm_sext);
            if (!pending_exc) setGpr(rt, signExt8(val));
        },
        0x21 => {
            const val = cpuRead16(gpr[rs] +% imm_sext);
            if (!pending_exc) setGpr(rt, signExt16(val));
        },
        0x22 => {
            // LWL (big-endian)
            const addr = gpr[rs] +% imm_sext;
            const aligned = cpuRead32(addr & ~@as(u32, 3));
            if (!pending_exc) {
                const cur = gpr[rt];
                const res = switch (addr & 3) {
                    0 => aligned,
                    1 => (cur & 0x0000_00FF) | (aligned << 8),
                    2 => (cur & 0x0000_FFFF) | (aligned << 16),
                    else => (cur & 0x00FF_FFFF) | (aligned << 24),
                };
                setGpr(rt, res);
            }
        },
        0x23 => {
            const val = cpuRead32(gpr[rs] +% imm_sext);
            if (!pending_exc) setGpr(rt, val);
        },
        0x24 => {
            const val = cpuRead8(gpr[rs] +% imm_sext);
            if (!pending_exc) setGpr(rt, @as(u32, val));
        },
        0x25 => {
            const val = cpuRead16(gpr[rs] +% imm_sext);
            if (!pending_exc) setGpr(rt, @as(u32, val));
        },
        0x26 => {
            // LWR (big-endian)
            const addr = gpr[rs] +% imm_sext;
            const aligned = cpuRead32(addr & ~@as(u32, 3));
            if (!pending_exc) {
                const cur = gpr[rt];
                const res = switch (addr & 3) {
                    0 => (cur & 0xFFFF_FF00) | (aligned >> 24),
                    1 => (cur & 0xFFFF_0000) | (aligned >> 16),
                    2 => (cur & 0xFF00_0000) | (aligned >> 8),
                    else => aligned,
                };
                setGpr(rt, res);
            }
        },
        0x28 => cpuWrite8(gpr[rs] +% imm_sext, @truncate(gpr[rt] & 0xFF)),
        0x29 => cpuWrite16(gpr[rs] +% imm_sext, @truncate(gpr[rt] & 0xFFFF)),
        0x2A => {
            // SWL (big-endian)
            const addr = gpr[rs] +% imm_sext;
            const aligned_addr = addr & ~@as(u32, 3);
            const cur = cpuRead32(aligned_addr);
            if (!pending_exc) {
                const v = gpr[rt];
                const out = switch (addr & 3) {
                    0 => v,
                    1 => (cur & 0xFF00_0000) | (v >> 8),
                    2 => (cur & 0xFFFF_0000) | (v >> 16),
                    else => (cur & 0xFFFF_FF00) | (v >> 24),
                };
                cpuWrite32(aligned_addr, out);
            }
        },
        0x2B => cpuWrite32(gpr[rs] +% imm_sext, gpr[rt]),
        0x2E => {
            // SWR (big-endian)
            const addr = gpr[rs] +% imm_sext;
            const aligned_addr = addr & ~@as(u32, 3);
            const cur = cpuRead32(aligned_addr);
            if (!pending_exc) {
                const v = gpr[rt];
                const out = switch (addr & 3) {
                    0 => (cur & 0x00FF_FFFF) | (v << 24),
                    1 => (cur & 0x0000_FFFF) | (v << 16),
                    2 => (cur & 0x0000_00FF) | (v << 8),
                    else => v,
                };
                cpuWrite32(aligned_addr, out);
            }
        },
        0x2F => {}, // CACHE
        0x31 => {
            // LWC1
            const val = cpuRead32(gpr[rs] +% imm_sext);
            if (!pending_exc) writeFpr32(rt, val);
        },
        0x35 => {
            // LDC1 (big-endian 64-bit)
            const addr = gpr[rs] +% imm_sext;
            const hi32 = cpuRead32(addr);
            const lo32 = if (!pending_exc) cpuRead32(addr +% 4) else 0;
            if (!pending_exc) writeFpr64(rt, (@as(u64, hi32) << 32) | @as(u64, lo32));
        },
        0x39 => {
            // SWC1
            cpuWrite32(gpr[rs] +% imm_sext, readFpr32(rt));
        },
        0x3D => {
            // SDC1 (big-endian 64-bit)
            const addr = gpr[rs] +% imm_sext;
            const v = readFpr64(rt);
            cpuWrite32(addr, @truncate(v >> 32));
            if (!pending_exc) cpuWrite32(addr +% 4, @truncate(v));
        },
        else => {
            last_error = ERR_UNIMPLEMENTED_OPCODE;
            halted = true;
            return -@as(i32, @intCast(ERR_UNIMPLEMENTED_OPCODE));
        },
    }

    gpr[0] = 0;

    if (pending_exc) {
        dispatchException(pending_exc_code, pending_exc_tlb_refill, pending_exc_badvaddr, cur_pc, cur_bd);
    } else if (!halted and !eret_executed) {
        if (nullify_delay) {
            pc = delay_pc +% 4;
            next_pc = pc +% 4;
            in_delay_slot = false;
        } else {
            pc = delay_pc;
            next_pc = target_pc;
            in_delay_slot = next_is_delay;
        }
    }

    const cycles: u32 = 1;
    total_cycles +%= cycles;
    frame_cycles +%= cycles;
    fuel_used +%= 1;

    // Increment CP0 Count & check Compare timer interrupt (IP7 = 0x8000)
    const old_count = cp0[CP0_COUNT];
    const new_count = old_count +% cycles;
    cp0[CP0_COUNT] = new_count;
    if (new_count == cp0[CP0_COMPARE]) {
        cp0[CP0_CAUSE] |= 0x8000;
    }

    // Step RSP if running
    if ((sp_status & 0x01) == 0) {
        rspRunSteps(8);
    }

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
    in_delay_slot = false;
    pending_exc = false;
    gpr[29] = 0x803F_FFF0; // $sp
    gpr[31] = entry_pc; // $ra

    @memset(&cp0, 0);
    cp0[CP0_RANDOM] = 31;
    cp0[CP0_STATUS] = 0x3400_0000; // CU1 | CU0 | FR
    cp0[CP0_PRID] = 0x0000_0B22;
    cp0[CP0_CONFIG] = 0x7006_E463;
    for (&tlb) |*e| e.* = .{};

    @memset(&fpr, 0);
    fcr31 = 0;

    mi_mode = 0;
    mi_intr = 0;
    mi_intr_mask = 0;

    rspReset();
    rdpReset();

    pi_dram_addr = 0;
    pi_cart_addr = 0;
    pi_rd_len = 0;
    pi_wr_len = 0;
    pi_status = 0;
    @memset(&pi_bsd, 0);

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

    if ((b0 == 0x37 and b1 == 0x80 and b2 == 0x40 and b3 == 0x12) or
        (b0 == 0x40 and b1 == 0x12 and b2 == 0x37 and b3 == 0x80))
    {
        last_error = ERR_UNSUPPORTED_BYTE_ORDER;
        return -@as(i32, @intCast(ERR_UNSUPPORTED_BYTE_ORDER));
    }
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

    entry_pc = hdr_entry;
    loaded_rom_len = len;
    rom_loaded = true;
    input_mask = 0;
    resetMachineState();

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

// ---------- Save / Load State (Atomic, Complete) ----------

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

    // 32 GPRs (128 bytes)
    var i: usize = 0;
    while (i < 32) : (i += 1) {
        writeLe32State(off, gpr[i]);
        off += 4;
    }

    // Core VI/SI/AI/timing fields
    writeLe32State(off, if (in_delay_slot) 1 else 0);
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

    // AI state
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
    off += 4;

    // 32 CP0 registers (128 bytes)
    i = 0;
    while (i < 32) : (i += 1) {
        writeLe32State(off, cp0[i]);
        off += 4;
    }

    // 32 TLB entries (32 * 20 = 640 bytes)
    i = 0;
    while (i < 32) : (i += 1) {
        writeLe32State(off, tlb[i].entry_hi);
        off += 4;
        writeLe32State(off, tlb[i].entry_lo0);
        off += 4;
        writeLe32State(off, tlb[i].entry_lo1);
        off += 4;
        writeLe32State(off, tlb[i].page_mask);
        off += 4;
        writeLe32State(off, if (tlb[i].global) 1 else 0);
        off += 4;
    }

    // COP1 FPU (32 * 8 + 4 = 260 bytes)
    i = 0;
    while (i < 32) : (i += 1) {
        writeLe32State(off, @truncate(fpr[i]));
        off += 4;
        writeLe32State(off, @truncate(fpr[i] >> 32));
        off += 4;
    }
    writeLe32State(off, fcr31);
    off += 4;

    // MI + PI state (12 + 52 = 64 bytes)
    writeLe32State(off, mi_mode);
    off += 4;
    writeLe32State(off, mi_intr);
    off += 4;
    writeLe32State(off, mi_intr_mask);
    off += 4;
    writeLe32State(off, pi_dram_addr);
    off += 4;
    writeLe32State(off, pi_cart_addr);
    off += 4;
    writeLe32State(off, pi_rd_len);
    off += 4;
    writeLe32State(off, pi_wr_len);
    off += 4;
    writeLe32State(off, pi_status);
    off += 4;
    i = 0;
    while (i < 8) : (i += 1) {
        writeLe32State(off, pi_bsd[i]);
        off += 4;
    }

    // RSP state (regs + VPRs + accumulators)
    writeLe32State(off, sp_mem_addr);
    off += 4;
    writeLe32State(off, sp_dram_addr);
    off += 4;
    writeLe32State(off, sp_rd_len);
    off += 4;
    writeLe32State(off, sp_wr_len);
    off += 4;
    writeLe32State(off, sp_status);
    off += 4;
    writeLe32State(off, sp_semaphore);
    off += 4;
    writeLe32State(off, sp_pc);
    off += 4;
    writeLe32State(off, sp_next_pc);
    off += 4;
    writeLe32State(off, (@as(u32, rsp_vco) << 16) | @as(u32, rsp_vcc));
    off += 4;
    writeLe32State(off, rsp_vce);
    off += 4;
    i = 0;
    while (i < 32) : (i += 1) {
        writeLe32State(off, rsp_gpr[i]);
        off += 4;
    }
    i = 0;
    while (i < 32) : (i += 1) {
        var l: usize = 0;
        while (l < 8) : (l += 2) {
            writeLe32State(off, (@as(u32, rsp_vpr[i][l]) << 16) | @as(u32, rsp_vpr[i][l + 1]));
            off += 4;
        }
    }
    i = 0;
    while (i < 8) : (i += 1) {
        writeLe32State(off, (@as(u32, rsp_acc_hi[i]) << 16) | @as(u32, rsp_acc_md[i]));
        off += 4;
        writeLe32State(off, rsp_acc_lo[i]);
        off += 4;
    }

    // RDP state
    writeLe32State(off, dpc_start);
    off += 4;
    writeLe32State(off, dpc_end);
    off += 4;
    writeLe32State(off, dpc_current);
    off += 4;
    writeLe32State(off, dpc_status);
    off += 4;
    writeLe32State(off, if (dpc_start_pending) 1 else 0);
    off += 4;
    writeLe32State(off, dpc_clock);
    off += 4;
    writeLe32State(off, (@as(u32, rdp_ci_format) << 24) | (@as(u32, rdp_ci_size) << 16) | @as(u32, rdp_ci_width));
    off += 4;
    writeLe32State(off, rdp_ci_addr);
    off += 4;
    writeLe32State(off, rdp_zi_addr);
    off += 4;
    writeLe32State(off, (@as(u32, rdp_ti_format) << 24) | (@as(u32, rdp_ti_size) << 16) | @as(u32, rdp_ti_width));
    off += 4;
    writeLe32State(off, rdp_ti_addr);
    off += 4;
    writeLe32State(off, (@as(u32, rdp_scissor_xh) << 16) | @as(u32, rdp_scissor_yh));
    off += 4;
    writeLe32State(off, (@as(u32, rdp_scissor_xl) << 16) | @as(u32, rdp_scissor_yl));
    off += 4;
    writeLe32State(off, rdp_fill_color);
    off += 4;
    writeLe32State(off, rdp_prim_color);
    off += 4;
    writeLe32State(off, rdp_env_color);
    off += 4;
    writeLe32State(off, rdp_blend_color);
    off += 4;
    writeLe32State(off, rdp_fog_color);
    off += 4;
    writeLe32State(off, rdp_combine_hi);
    off += 4;
    writeLe32State(off, rdp_combine_lo);
    off += 4;
    writeLe32State(off, rdp_other_hi);
    off += 4;
    writeLe32State(off, rdp_other_lo);
    off += 4;

    // 8 RDP tile descriptors (8 * 20 = 160 bytes)
    i = 0;
    while (i < 8) : (i += 1) {
        const t = rdp_tiles[i];
        writeLe32State(off, (@as(u32, t.format) << 24) | (@as(u32, t.size) << 16) | @as(u32, t.line));
        off += 4;
        writeLe32State(off, (@as(u32, t.tmem) << 16) | (@as(u32, t.palette) << 8) | (@as(u32, t.ct) << 4) | @as(u32, t.mt));
        off += 4;
        writeLe32State(off, (@as(u32, t.mask_t) << 24) | (@as(u32, t.shift_t) << 16) | (@as(u32, t.cs) << 12) | (@as(u32, t.ms) << 8) | (@as(u32, t.mask_s) << 4) | @as(u32, t.shift_s));
        off += 4;
        writeLe32State(off, (@as(u32, t.sl) << 16) | @as(u32, t.tl));
        off += 4;
        writeLe32State(off, (@as(u32, t.sh) << 16) | @as(u32, t.th));
        off += 4;
    }

    var blk_off: usize = STATE_HEADER_LEN;
    @memcpy(state_buf[blk_off .. blk_off + RDRAM_SIZE], &rdram);
    blk_off += RDRAM_SIZE;
    @memcpy(state_buf[blk_off .. blk_off + PIF_RAM_SIZE], &pif_ram);
    blk_off += PIF_RAM_SIZE;
    @memcpy(state_buf[blk_off .. blk_off + SP_DMEM_SIZE], &sp_dmem);
    blk_off += SP_DMEM_SIZE;
    @memcpy(state_buf[blk_off .. blk_off + SP_IMEM_SIZE], &sp_imem);
    blk_off += SP_IMEM_SIZE;
    @memcpy(state_buf[blk_off .. blk_off + RDP_TMEM_SIZE], &rdp_tmem);
    return @intCast(STATE_LEN);
}

export fn n64_load_state(len: u32) i32 {
    if (!rom_loaded or len != STATE_LEN) {
        last_error = ERR_BAD_STATE_HEADER;
        return -@as(i32, @intCast(ERR_BAD_STATE_HEADER));
    }

    // Validate header invariants BEFORE mutating live state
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
    const s_delay_raw = readLe32State(post_gpr_off);
    const s_vi_width = readLe32State(post_gpr_off + 12);
    const s_halted_raw = readLe32State(post_gpr_off + 56);
    if (s_delay_raw > 1 or s_vi_width > 4096 or s_halted_raw > 1) {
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

    in_delay_slot = readLe32State(off) != 0;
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
    off += 4;

    i = 0;
    while (i < 32) : (i += 1) {
        cp0[i] = readLe32State(off);
        off += 4;
    }

    i = 0;
    while (i < 32) : (i += 1) {
        tlb[i].entry_hi = readLe32State(off);
        off += 4;
        tlb[i].entry_lo0 = readLe32State(off);
        off += 4;
        tlb[i].entry_lo1 = readLe32State(off);
        off += 4;
        tlb[i].page_mask = readLe32State(off) & 0x01FF_E000;
        off += 4;
        tlb[i].global = readLe32State(off) != 0;
        off += 4;
    }

    i = 0;
    while (i < 32) : (i += 1) {
        const fl = readLe32State(off);
        off += 4;
        const fh = readLe32State(off);
        off += 4;
        fpr[i] = @as(u64, fl) | (@as(u64, fh) << 32);
    }
    fcr31 = readLe32State(off);
    off += 4;

    mi_mode = readLe32State(off);
    off += 4;
    mi_intr = readLe32State(off);
    off += 4;
    mi_intr_mask = readLe32State(off);
    off += 4;
    pi_dram_addr = readLe32State(off) & 0x00FF_FFFE;
    off += 4;
    pi_cart_addr = readLe32State(off) & 0xFFFF_FFFE;
    off += 4;
    pi_rd_len = readLe32State(off);
    off += 4;
    pi_wr_len = readLe32State(off);
    off += 4;
    pi_status = readLe32State(off);
    off += 4;
    i = 0;
    while (i < 8) : (i += 1) {
        pi_bsd[i] = readLe32State(off);
        off += 4;
    }

    sp_mem_addr = readLe32State(off) & 0x1FFF;
    off += 4;
    sp_dram_addr = readLe32State(off) & 0x00FF_FFFF;
    off += 4;
    sp_rd_len = readLe32State(off);
    off += 4;
    sp_wr_len = readLe32State(off);
    off += 4;
    sp_status = readLe32State(off);
    off += 4;
    sp_semaphore = readLe32State(off) & 1;
    off += 4;
    sp_pc = readLe32State(off) & 0x0FFC;
    off += 4;
    sp_next_pc = readLe32State(off) & 0x0FFC;
    off += 4;
    const vcc_pack = readLe32State(off);
    off += 4;
    rsp_vco = @truncate(vcc_pack >> 16);
    rsp_vcc = @truncate(vcc_pack);
    rsp_vce = @truncate(readLe32State(off));
    off += 4;
    i = 0;
    while (i < 32) : (i += 1) {
        rsp_gpr[i] = readLe32State(off);
        off += 4;
    }
    rsp_gpr[0] = 0;
    i = 0;
    while (i < 32) : (i += 1) {
        var l: usize = 0;
        while (l < 8) : (l += 2) {
            const p = readLe32State(off);
            off += 4;
            rsp_vpr[i][l] = @truncate(p >> 16);
            rsp_vpr[i][l + 1] = @truncate(p);
        }
    }
    i = 0;
    while (i < 8) : (i += 1) {
        const hm = readLe32State(off);
        off += 4;
        rsp_acc_hi[i] = @truncate(hm >> 16);
        rsp_acc_md[i] = @truncate(hm);
        rsp_acc_lo[i] = @truncate(readLe32State(off));
        off += 4;
    }

    dpc_start = readLe32State(off) & 0x00FF_FFF8;
    off += 4;
    dpc_end = readLe32State(off) & 0x00FF_FFF8;
    off += 4;
    dpc_current = readLe32State(off) & 0x00FF_FFF8;
    off += 4;
    dpc_status = readLe32State(off);
    off += 4;
    dpc_start_pending = readLe32State(off) != 0;
    off += 4;
    dpc_clock = readLe32State(off);
    off += 4;
    const ci_pack = readLe32State(off);
    off += 4;
    rdp_ci_format = @truncate(ci_pack >> 24);
    rdp_ci_size = @truncate((ci_pack >> 16) & 3);
    rdp_ci_width = @truncate(ci_pack);
    rdp_ci_addr = readLe32State(off) & 0x03FF_FFFF;
    off += 4;
    rdp_zi_addr = readLe32State(off) & 0x03FF_FFFF;
    off += 4;
    const ti_pack = readLe32State(off);
    off += 4;
    rdp_ti_format = @truncate(ti_pack >> 24);
    rdp_ti_size = @truncate((ti_pack >> 16) & 3);
    rdp_ti_width = @truncate(ti_pack);
    rdp_ti_addr = readLe32State(off) & 0x03FF_FFFF;
    off += 4;
    const sc_h = readLe32State(off);
    off += 4;
    rdp_scissor_xh = @truncate(sc_h >> 16);
    rdp_scissor_yh = @truncate(sc_h);
    const sc_l = readLe32State(off);
    off += 4;
    rdp_scissor_xl = @truncate(sc_l >> 16);
    rdp_scissor_yl = @truncate(sc_l);
    rdp_fill_color = readLe32State(off);
    off += 4;
    rdp_prim_color = readLe32State(off);
    off += 4;
    rdp_env_color = readLe32State(off);
    off += 4;
    rdp_blend_color = readLe32State(off);
    off += 4;
    rdp_fog_color = readLe32State(off);
    off += 4;
    rdp_combine_hi = readLe32State(off);
    off += 4;
    rdp_combine_lo = readLe32State(off);
    off += 4;
    rdp_other_hi = readLe32State(off);
    off += 4;
    rdp_other_lo = readLe32State(off);
    off += 4;

    i = 0;
    while (i < 8) : (i += 1) {
        const w0 = readLe32State(off);
        off += 4;
        const w1 = readLe32State(off);
        off += 4;
        const w2 = readLe32State(off);
        off += 4;
        const w3 = readLe32State(off);
        off += 4;
        const w4 = readLe32State(off);
        off += 4;
        rdp_tiles[i] = .{
            .format = @truncate(w0 >> 24),
            .size = @truncate((w0 >> 16) & 3),
            .line = @truncate(w0),
            .tmem = @truncate(w1 >> 16),
            .palette = @truncate((w1 >> 8) & 0xF),
            .ct = @truncate((w1 >> 4) & 1),
            .mt = @truncate(w1 & 1),
            .mask_t = @truncate(w2 >> 24),
            .shift_t = @truncate((w2 >> 16) & 0xF),
            .cs = @truncate((w2 >> 12) & 1),
            .ms = @truncate((w2 >> 8) & 1),
            .mask_s = @truncate((w2 >> 4) & 0xF),
            .shift_s = @truncate(w2 & 0xF),
            .sl = @truncate(w3 >> 16),
            .tl = @truncate(w3),
            .sh = @truncate(w4 >> 16),
            .th = @truncate(w4),
        };
    }

    @memset(&audio_pcm, 0);
    audio_frames_ready = 0;

    var blk_off: usize = STATE_HEADER_LEN;
    @memcpy(&rdram, state_buf[blk_off .. blk_off + RDRAM_SIZE]);
    blk_off += RDRAM_SIZE;
    @memcpy(&pif_ram, state_buf[blk_off .. blk_off + PIF_RAM_SIZE]);
    blk_off += PIF_RAM_SIZE;
    @memcpy(&sp_dmem, state_buf[blk_off .. blk_off + SP_DMEM_SIZE]);
    blk_off += SP_DMEM_SIZE;
    @memcpy(&sp_imem, state_buf[blk_off .. blk_off + SP_IMEM_SIZE]);
    blk_off += SP_IMEM_SIZE;
    @memcpy(&rdp_tmem, state_buf[blk_off .. blk_off + RDP_TMEM_SIZE]);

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

export fn n64_get_dmem_ptr() u32 {
    return @intCast(@intFromPtr(&sp_dmem));
}

export fn n64_get_imem_ptr() u32 {
    return @intCast(@intFromPtr(&sp_imem));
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
    return @as(u32, physRead8(debugVirtToPhys(addr)));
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
