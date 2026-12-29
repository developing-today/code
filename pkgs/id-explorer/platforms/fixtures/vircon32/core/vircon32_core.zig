// Clean-room Vircon32 virtual console CPU + mediated GPU + memcard + SPU core
// Compiled with Zig 0.16.0 to import-free wasm32-freestanding WebAssembly.
// Zero third-party code, zero host imports, zero heap allocator.
// SPDX-License-Identifier: MIT

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;
const PIXELS: u32 = WIDTH * HEIGHT; // 230,400
const FB_BYTES: u32 = PIXELS * 4; // 921,600
const RAM_WORDS: u32 = 262_144; // 1 MiB
const RAM_BYTES: u32 = RAM_WORDS * 4;
const MAX_ROM_WORDS: u32 = 262_144; // 1 MiB
const MAX_ROM_BYTES: u32 = MAX_ROM_WORDS * 4;
const MAX_TEX_PIXELS: u32 = 524_288; // 2 MiB
const MAX_TEX_BYTES: u32 = MAX_TEX_PIXELS * 4;
const MAX_TEXTURES: u32 = 64;
const MEMCARD_WORDS: u32 = 16_384; // 64 KiB
const MEMCARD_BYTES: u32 = MEMCARD_WORDS * 4;
const ROM_BASE_ADDR: u32 = 0x2000_0000;
const MAX_AUDIO_EVENTS: u32 = 256;
const AUDIO_EVENT_BYTES: u32 = 16;
const AUDIO_RING_BYTES: u32 = MAX_AUDIO_EVENTS * AUDIO_EVENT_BYTES; // 4,096

const FUEL_CLEAR: u32 = 28_800; // ceil(640*360 / 8)
const FUEL_PIXEL: u32 = 2;

const STATE_MAGIC: u32 = 0x56333231; // "V321"
const STATE_VERSION: u32 = 1;
const STATE_HEADER_LEN: u32 = 256;
const STATE_LEN: u32 =
    STATE_HEADER_LEN +
    RAM_BYTES +
    MEMCARD_BYTES +
    FB_BYTES +
    AUDIO_RING_BYTES; // 2,040,064

// Error codes (returned negated by v32_run_frame / v32_step_instruction / v32_load_state)
const ERR_NONE: u32 = 0;
const ERR_FUEL_EXHAUSTED: u32 = 1;
const ERR_OOB_ROM_FETCH: u32 = 2;
const ERR_MISALIGNED_IP: u32 = 3;
const ERR_STACK_OVERFLOW: u32 = 4;
const ERR_STACK_UNDERFLOW: u32 = 5;
const ERR_OOB_MEMORY_READ: u32 = 6;
const ERR_OOB_MEMORY_WRITE: u32 = 7;
const ERR_ROM_WRITE_FAULT: u32 = 8;
const ERR_DIV_BY_ZERO: u32 = 9;
const ERR_INVALID_PORT: u32 = 10;
const ERR_OOB_MEMCARD: u32 = 11;
const ERR_INVALID_TEXTURE: u32 = 12;
const ERR_INVALID_OPCODE: u32 = 13;
const ERR_INVALID_PAYLOAD: u32 = 14;

// Opcodes
const OP_HLT: u32 = 0x00;
const OP_WAIT: u32 = 0x01;
const OP_NOP: u32 = 0x02;
const OP_JMP: u32 = 0x03;
const OP_JT: u32 = 0x04;
const OP_JF: u32 = 0x05;
const OP_CALL: u32 = 0x06;
const OP_RET: u32 = 0x07;
const OP_PUSH: u32 = 0x08;
const OP_POP: u32 = 0x09;
const OP_MOV: u32 = 0x0a;
const OP_LEA: u32 = 0x0b;
const OP_LOAD: u32 = 0x0c;
const OP_STORE: u32 = 0x0d;
const OP_ADD: u32 = 0x10;
const OP_SUB: u32 = 0x11;
const OP_MUL: u32 = 0x12;
const OP_IDIV: u32 = 0x13;
const OP_MOD: u32 = 0x14;
const OP_NEG: u32 = 0x15;
const OP_ABS: u32 = 0x16;
const OP_AND: u32 = 0x18;
const OP_OR: u32 = 0x19;
const OP_XOR: u32 = 0x1a;
const OP_NOT: u32 = 0x1b;
const OP_SHL: u32 = 0x1c;
const OP_SHR: u32 = 0x1d;
const OP_IEQ: u32 = 0x20;
const OP_INE: u32 = 0x21;
const OP_IGT: u32 = 0x22;
const OP_IGE: u32 = 0x23;
const OP_ILT: u32 = 0x24;
const OP_ILE: u32 = 0x25;
const OP_IN: u32 = 0x30;
const OP_OUT: u32 = 0x31;

// Ports
const PORT_GPU_COLOR: u32 = 0x00;
const PORT_GPU_X0: u32 = 0x01;
const PORT_GPU_Y0: u32 = 0x02;
const PORT_GPU_X1: u32 = 0x03;
const PORT_GPU_Y1: u32 = 0x04;
const PORT_GPU_W: u32 = 0x05;
const PORT_GPU_H: u32 = 0x06;
const PORT_GPU_TEX_ID: u32 = 0x07;
const PORT_GPU_CMD: u32 = 0x08;
const PORT_PAD_BUTTONS: u32 = 0x10;
const PORT_FRAME_COUNT: u32 = 0x11;
const PORT_MEMCARD_ADDR: u32 = 0x20;
const PORT_MEMCARD_DATA: u32 = 0x21;
const PORT_MEMCARD_STATUS: u32 = 0x22;
const PORT_SPU_CHANNEL: u32 = 0x30;
const PORT_SPU_SOUND_ID: u32 = 0x31;
const PORT_SPU_TRIGGER: u32 = 0x32;

// GPU Commands
const GPU_CMD_CLEAR: i32 = 1;
const GPU_CMD_PIXEL: i32 = 2;
const GPU_CMD_FILL_RECT: i32 = 3;
const GPU_CMD_LINE: i32 = 4;
const GPU_CMD_BLIT_TEX: i32 = 5;

const TexMeta = struct {
    width: u32,
    height: u32,
    offset: u32,
};

const AudioEvent = extern struct {
    frame: u32,
    channel: u32,
    sound_id: u32,
    volume: u32,
};

comptime {
    if (@sizeOf(AudioEvent) != AUDIO_EVENT_BYTES) {
        @compileError("AudioEvent must be exactly 16 bytes");
    }
}

// Static linear memory buffers (zero allocator).
var ram: [RAM_WORDS]u32 = [_]u32{0} ** RAM_WORDS;
var rom_words: [MAX_ROM_WORDS]u32 = [_]u32{0} ** MAX_ROM_WORDS;
var tex_pool: [MAX_TEX_PIXELS]u32 = [_]u32{0} ** MAX_TEX_PIXELS;
var tex_meta: [MAX_TEXTURES]TexMeta = [_]TexMeta{.{ .width = 0, .height = 0, .offset = 0 }} ** MAX_TEXTURES;
var memcard: [MEMCARD_WORDS]u32 = [_]u32{0} ** MEMCARD_WORDS;
// Stored as little-endian RGBA8888 (i.e. @byteSwap(0xRRGGBBAA)) so JS can read RGBA bytes directly.
var fb_rgba: [PIXELS]u32 align(8) = [_]u32{0} ** PIXELS;
var regs: [16]u32 = [_]u32{0} ** 16;
var audio_ring: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var state_buf: [STATE_LEN]u8 = [_]u8{0} ** STATE_LEN;

var rom_word_count: u32 = 0;
var num_textures: u32 = 0;
var ip: u32 = 0;
var sp: u32 = RAM_WORDS;
var bp: u32 = RAM_WORDS;
var gpu_color: u32 = 0xFFFF_FFFF;
var gpu_x0: i32 = 0;
var gpu_y0: i32 = 0;
var gpu_x1: i32 = 0;
var gpu_y1: i32 = 0;
var gpu_w: i32 = 0;
var gpu_h: i32 = 0;
var gpu_tex_id: i32 = 0;
var pad_buttons: u32 = 0;
var memcard_addr: u32 = 0;
var spu_channel: u32 = 0;
var spu_sound_id: u32 = 0;
var audio_count: u32 = 0;
var waiting_for_frame: bool = false;
var halted: bool = false;
var last_error: u32 = ERR_NONE;
var frame_count: u32 = 0;
var cycles: u64 = 0;
var fuel_used: u32 = 0;
var frame_dirty: bool = true;

inline fn setPixel(x: i32, y: i32, color_rgba_le: u32) void {
    if (x < 0 or x >= @as(i32, WIDTH) or y < 0 or y >= @as(i32, HEIGHT)) return;
    const idx: usize = @intCast(@as(u32, @intCast(y)) * WIDTH + @as(u32, @intCast(x)));
    fb_rgba[idx] = color_rgba_le;
    frame_dirty = true;
}

fn execGpuCmd(cmd: i32, use_budget: bool, max_fuel: u32) u32 {
    const color_le: u32 = @byteSwap(gpu_color);
    switch (cmd) {
        GPU_CMD_CLEAR => {
            if (use_budget) {
                if (fuel_used + FUEL_CLEAR > max_fuel) return ERR_FUEL_EXHAUSTED;
                fuel_used += FUEL_CLEAR;
            }
            const pair: u64 = @as(u64, color_le) | (@as(u64, color_le) << 32);
            const fb64: [*]u64 = @ptrCast(@alignCast(&fb_rgba));
            const n64: usize = PIXELS / 2; // 115,200 (divisible by 4)
            var i: usize = 0;
            while (i < n64) : (i += 4) {
                fb64[i] = pair;
                fb64[i + 1] = pair;
                fb64[i + 2] = pair;
                fb64[i + 3] = pair;
            }
            frame_dirty = true;
            return ERR_NONE;
        },
        GPU_CMD_PIXEL => {
            if (use_budget) {
                if (fuel_used + FUEL_PIXEL > max_fuel) return ERR_FUEL_EXHAUSTED;
                fuel_used += FUEL_PIXEL;
            }
            setPixel(gpu_x0, gpu_y0, color_le);
            return ERR_NONE;
        },
        GPU_CMD_FILL_RECT => {
            const x0_i64: i64 = @max(@as(i64, 0), @as(i64, gpu_x0));
            const y0_i64: i64 = @max(@as(i64, 0), @as(i64, gpu_y0));
            const w_pos: i64 = @max(@as(i64, 0), @as(i64, gpu_w));
            const h_pos: i64 = @max(@as(i64, 0), @as(i64, gpu_h));
            const x1_i64: i64 = @min(@as(i64, WIDTH), @as(i64, gpu_x0) + w_pos);
            const y1_i64: i64 = @min(@as(i64, HEIGHT), @as(i64, gpu_y0) + h_pos);
            const span_x: u64 = if (x1_i64 > x0_i64) @intCast(x1_i64 - x0_i64) else 0;
            const span_y: u64 = if (y1_i64 > y0_i64) @intCast(y1_i64 - y0_i64) else 0;
            const area: u64 = span_x * span_y;
            if (use_budget) {
                const cost: u32 = if (area > 0) @intCast((area + 7) / 8) else 2;
                if (fuel_used + cost > max_fuel) return ERR_FUEL_EXHAUSTED;
                fuel_used += cost;
            }
            if (area > 0) {
                const px0: usize = @intCast(x0_i64);
                const px1: usize = @intCast(x1_i64);
                var py: usize = @intCast(y0_i64);
                const py1: usize = @intCast(y1_i64);
                while (py < py1) : (py += 1) {
                    const row = py * WIDTH;
                    @memset(fb_rgba[row + px0 .. row + px1], color_le);
                }
            }
            frame_dirty = true;
            return ERR_NONE;
        },
        GPU_CMD_LINE => {
            var x0: i64 = gpu_x0;
            var y0: i64 = gpu_y0;
            const x1: i64 = gpu_x1;
            const y1: i64 = gpu_y1;
            const dx_raw = x1 - x0;
            const dy_raw = y1 - y0;
            const dx: i64 = if (dx_raw < 0) -dx_raw else dx_raw;
            const dy: i64 = -(if (dy_raw < 0) -dy_raw else dy_raw);
            const sx: i64 = if (x0 < x1) 1 else -1;
            const sy: i64 = if (y0 < y1) 1 else -1;
            var err: i64 = dx + dy;
            const max_steps: i64 = @as(i64, WIDTH) + @as(i64, HEIGHT) + 4;
            const est_steps: i64 = @min(max_steps, @max(dx, -dy) + 1);
            if (use_budget) {
                const cost: u32 = @intCast(@max(@as(i64, 4), est_steps * 4));
                if (fuel_used + cost > max_fuel) return ERR_FUEL_EXHAUSTED;
                fuel_used += cost;
            }
            var steps: i64 = 0;
            var dirty: bool = false;
            while (steps < max_steps) : (steps += 1) {
                if (x0 >= 0 and x0 < @as(i64, WIDTH) and y0 >= 0 and y0 < @as(i64, HEIGHT)) {
                    const idx: usize = @intCast(@as(u64, @intCast(y0)) * WIDTH + @as(u64, @intCast(x0)));
                    fb_rgba[idx] = color_le;
                    dirty = true;
                }
                if (x0 == x1 and y0 == y1) break;
                const e2 = err * 2;
                if (e2 >= dy) {
                    err += dy;
                    x0 += sx;
                }
                if (e2 <= dx) {
                    err += dx;
                    y0 += sy;
                }
            }
            if (dirty) frame_dirty = true;
            return ERR_NONE;
        },
        GPU_CMD_BLIT_TEX => {
            if (gpu_tex_id < 0 or @as(u32, @intCast(gpu_tex_id)) >= num_textures) {
                return ERR_INVALID_TEXTURE;
            }
            const meta = tex_meta[@intCast(gpu_tex_id)];
            const bx: i64 = gpu_x0;
            const by: i64 = gpu_y0;
            const tex_w: i64 = meta.width;
            const tex_h: i64 = meta.height;
            const cx0: i64 = @max(@as(i64, 0), bx);
            const cy0: i64 = @max(@as(i64, 0), by);
            const cx1: i64 = @min(@as(i64, WIDTH), bx + tex_w);
            const cy1: i64 = @min(@as(i64, HEIGHT), by + tex_h);
            const span_x: u64 = if (cx1 > cx0) @intCast(cx1 - cx0) else 0;
            const span_y: u64 = if (cy1 > cy0) @intCast(cy1 - cy0) else 0;
            const area: u64 = span_x * span_y;
            if (use_budget and area > 0) {
                const cost: u32 = @intCast((area + 7) / 8);
                if (fuel_used + cost > max_fuel) return ERR_FUEL_EXHAUSTED;
                fuel_used += cost;
            }
            if (area > 0) {
                const base_off: usize = meta.offset;
                const tw: usize = meta.width;
                var py: i64 = cy0;
                while (py < cy1) : (py += 1) {
                    const ty: usize = @intCast(py - by);
                    const fb_row: usize = @intCast(@as(u64, @intCast(py)) * WIDTH);
                    const tex_row: usize = base_off + ty * tw;
                    var px: i64 = cx0;
                    while (px < cx1) : (px += 1) {
                        const tx: usize = @intCast(px - bx);
                        const c = tex_pool[tex_row + tx];
                        if ((c & 0xff) == 0) continue;
                        fb_rgba[fb_row + @as(usize, @intCast(px))] = @byteSwap(c);
                    }
                }
            }
            frame_dirty = true;
            return ERR_NONE;
        },
        else => return ERR_INVALID_PORT,
    }
}

const MemReadResult = struct {
    err: u32,
    val: u32,
};

inline fn readMem(addr: u32) MemReadResult {
    if (addr < RAM_WORDS) {
        return .{ .err = ERR_NONE, .val = ram[addr] };
    }
    if (addr >= ROM_BASE_ADDR and addr - ROM_BASE_ADDR < rom_word_count) {
        return .{ .err = ERR_NONE, .val = rom_words[addr - ROM_BASE_ADDR] };
    }
    return .{ .err = ERR_OOB_MEMORY_READ, .val = 0 };
}

inline fn writeMem(addr: u32, val: u32) u32 {
    if (addr < RAM_WORDS) {
        ram[addr] = val;
        return ERR_NONE;
    }
    if (addr >= ROM_BASE_ADDR and addr - ROM_BASE_ADDR < rom_word_count) {
        return ERR_ROM_WRITE_FAULT;
    }
    return ERR_OOB_MEMORY_WRITE;
}

fn readPort(port: u32) MemReadResult {
    return switch (port) {
        PORT_GPU_COLOR => .{ .err = ERR_NONE, .val = gpu_color },
        PORT_GPU_X0 => .{ .err = ERR_NONE, .val = @bitCast(gpu_x0) },
        PORT_GPU_Y0 => .{ .err = ERR_NONE, .val = @bitCast(gpu_y0) },
        PORT_GPU_X1 => .{ .err = ERR_NONE, .val = @bitCast(gpu_x1) },
        PORT_GPU_Y1 => .{ .err = ERR_NONE, .val = @bitCast(gpu_y1) },
        PORT_GPU_W => .{ .err = ERR_NONE, .val = @bitCast(gpu_w) },
        PORT_GPU_H => .{ .err = ERR_NONE, .val = @bitCast(gpu_h) },
        PORT_GPU_TEX_ID => .{ .err = ERR_NONE, .val = @bitCast(gpu_tex_id) },
        PORT_PAD_BUTTONS => .{ .err = ERR_NONE, .val = pad_buttons },
        PORT_FRAME_COUNT => .{ .err = ERR_NONE, .val = frame_count },
        PORT_MEMCARD_ADDR => .{ .err = ERR_NONE, .val = memcard_addr },
        PORT_MEMCARD_DATA => blk: {
            if (memcard_addr >= MEMCARD_WORDS) break :blk .{ .err = ERR_OOB_MEMCARD, .val = 0 };
            break :blk .{ .err = ERR_NONE, .val = memcard[memcard_addr] };
        },
        PORT_MEMCARD_STATUS => .{ .err = ERR_NONE, .val = 1 },
        PORT_SPU_CHANNEL => .{ .err = ERR_NONE, .val = spu_channel },
        PORT_SPU_SOUND_ID => .{ .err = ERR_NONE, .val = spu_sound_id },
        else => .{ .err = ERR_INVALID_PORT, .val = 0 },
    };
}

fn writePort(port: u32, val: u32, use_budget: bool, max_fuel: u32) u32 {
    const v: i32 = @bitCast(val);
    return switch (port) {
        PORT_GPU_COLOR => blk: {
            gpu_color = val;
            break :blk ERR_NONE;
        },
        PORT_GPU_X0 => blk: {
            gpu_x0 = v;
            break :blk ERR_NONE;
        },
        PORT_GPU_Y0 => blk: {
            gpu_y0 = v;
            break :blk ERR_NONE;
        },
        PORT_GPU_X1 => blk: {
            gpu_x1 = v;
            break :blk ERR_NONE;
        },
        PORT_GPU_Y1 => blk: {
            gpu_y1 = v;
            break :blk ERR_NONE;
        },
        PORT_GPU_W => blk: {
            gpu_w = v;
            break :blk ERR_NONE;
        },
        PORT_GPU_H => blk: {
            gpu_h = v;
            break :blk ERR_NONE;
        },
        PORT_GPU_TEX_ID => blk: {
            gpu_tex_id = v;
            break :blk ERR_NONE;
        },
        PORT_GPU_CMD => execGpuCmd(v, use_budget, max_fuel),
        PORT_MEMCARD_ADDR => blk: {
            if (val >= MEMCARD_WORDS) break :blk ERR_OOB_MEMCARD;
            memcard_addr = val;
            break :blk ERR_NONE;
        },
        PORT_MEMCARD_DATA => blk: {
            if (memcard_addr >= MEMCARD_WORDS) break :blk ERR_OOB_MEMCARD;
            memcard[memcard_addr] = val;
            break :blk ERR_NONE;
        },
        PORT_SPU_CHANNEL => blk: {
            spu_channel = val & 0x0f;
            break :blk ERR_NONE;
        },
        PORT_SPU_SOUND_ID => blk: {
            spu_sound_id = val;
            break :blk ERR_NONE;
        },
        PORT_SPU_TRIGGER => blk: {
            const ev = AudioEvent{
                .frame = frame_count,
                .channel = spu_channel,
                .sound_id = spu_sound_id,
                .volume = val & 0xff,
            };
            if (audio_count >= MAX_AUDIO_EVENTS) {
                var j: usize = 0;
                while (j + 1 < MAX_AUDIO_EVENTS) : (j += 1) {
                    audio_ring[j] = audio_ring[j + 1];
                }
                audio_ring[MAX_AUDIO_EVENTS - 1] = ev;
            } else {
                audio_ring[audio_count] = ev;
                audio_count += 1;
            }
            break :blk ERR_NONE;
        },
        else => ERR_INVALID_PORT,
    };
}

inline fn fault(code: u32) i32 {
    halted = true;
    last_error = code;
    return -@as(i32, @intCast(code));
}

// Return values:
//   > 0: 1 = ran normal, 2 = halted cleanly (HLT), 3 = waited (WAIT)
//   0: already halted cleanly (no error)
//   < 0: -ERR_* fault
fn stepOne(use_budget: bool, max_fuel: u32) i32 {
    if (halted) {
        if (last_error != ERR_NONE) return -@as(i32, @intCast(last_error));
        return 0;
    }
    if (ip + 1 >= rom_word_count) {
        return fault(ERR_OOB_ROM_FETCH);
    }
    if ((ip & 1) != 0) {
        return fault(ERR_MISALIGNED_IP);
    }

    const w0 = rom_words[ip];
    const w1 = rom_words[ip + 1];
    const op = (w0 >> 26) & 0x3f;
    const dst: usize = (w0 >> 22) & 0x0f;
    const src: usize = (w0 >> 18) & 0x0f;
    const uses_imm = ((w0 >> 17) & 1) == 1;
    const rhs_u: u32 = if (uses_imm) w1 else regs[src];
    const rhs: i32 = @bitCast(rhs_u);
    const next_ip = ip + 2;

    ip = next_ip;
    cycles += 1;

    switch (op) {
        OP_NOP => {},
        OP_HLT => {
            halted = true;
            return 2;
        },
        OP_WAIT => {
            waiting_for_frame = true;
            return 3;
        },
        OP_JMP => {
            if (rhs_u >= rom_word_count) return fault(ERR_OOB_ROM_FETCH);
            if ((rhs_u & 1) != 0) return fault(ERR_MISALIGNED_IP);
            ip = rhs_u;
        },
        OP_JT => {
            if (@as(i32, @bitCast(regs[dst])) != 0) {
                if (rhs_u >= rom_word_count) return fault(ERR_OOB_ROM_FETCH);
                if ((rhs_u & 1) != 0) return fault(ERR_MISALIGNED_IP);
                ip = rhs_u;
            }
        },
        OP_JF => {
            if (@as(i32, @bitCast(regs[dst])) == 0) {
                if (rhs_u >= rom_word_count) return fault(ERR_OOB_ROM_FETCH);
                if ((rhs_u & 1) != 0) return fault(ERR_MISALIGNED_IP);
                ip = rhs_u;
            }
        },
        OP_CALL => {
            if (sp == 0) return fault(ERR_STACK_OVERFLOW);
            if (rhs_u >= rom_word_count) return fault(ERR_OOB_ROM_FETCH);
            if ((rhs_u & 1) != 0) return fault(ERR_MISALIGNED_IP);
            sp -= 1;
            ram[sp] = next_ip;
            ip = rhs_u;
        },
        OP_RET => {
            if (sp >= RAM_WORDS) return fault(ERR_STACK_UNDERFLOW);
            const target = ram[sp];
            sp += 1;
            if (target >= rom_word_count) return fault(ERR_OOB_ROM_FETCH);
            if ((target & 1) != 0) return fault(ERR_MISALIGNED_IP);
            ip = target;
        },
        OP_PUSH => {
            if (sp == 0) return fault(ERR_STACK_OVERFLOW);
            sp -= 1;
            ram[sp] = rhs_u;
        },
        OP_POP => {
            if (sp >= RAM_WORDS) return fault(ERR_STACK_UNDERFLOW);
            regs[dst] = ram[sp];
            sp += 1;
        },
        OP_MOV => {
            regs[dst] = rhs_u;
        },
        OP_LEA => {
            regs[dst] = regs[src] +% w1;
        },
        OP_LOAD => {
            const r = readMem(rhs_u);
            if (r.err != ERR_NONE) return fault(r.err);
            regs[dst] = r.val;
        },
        OP_STORE => {
            const addr = if (uses_imm) w1 else regs[dst];
            const val = if (uses_imm) regs[dst] else regs[src];
            const err = writeMem(addr, val);
            if (err != ERR_NONE) return fault(err);
        },
        OP_ADD => {
            regs[dst] = regs[dst] +% rhs_u;
        },
        OP_SUB => {
            regs[dst] = regs[dst] -% rhs_u;
        },
        OP_MUL => {
            regs[dst] = regs[dst] *% rhs_u;
        },
        OP_IDIV => {
            if (rhs == 0) return fault(ERR_DIV_BY_ZERO);
            const lhs: i32 = @bitCast(regs[dst]);
            if (lhs == -2147483648 and rhs == -1) {
                regs[dst] = 0x8000_0000;
            } else {
                regs[dst] = @bitCast(@divTrunc(lhs, rhs));
            }
        },
        OP_MOD => {
            if (rhs == 0) return fault(ERR_DIV_BY_ZERO);
            const lhs: i32 = @bitCast(regs[dst]);
            if (lhs == -2147483648 and rhs == -1) {
                regs[dst] = 0;
            } else {
                regs[dst] = @bitCast(@rem(lhs, rhs));
            }
        },
        OP_NEG => {
            regs[dst] = 0 -% rhs_u;
        },
        OP_ABS => {
            if (rhs == -2147483648) {
                regs[dst] = 0x8000_0000;
            } else {
                regs[dst] = @bitCast(if (rhs < 0) -rhs else rhs);
            }
        },
        OP_AND => {
            regs[dst] = regs[dst] & rhs_u;
        },
        OP_OR => {
            regs[dst] = regs[dst] | rhs_u;
        },
        OP_XOR => {
            regs[dst] = regs[dst] ^ rhs_u;
        },
        OP_NOT => {
            regs[dst] = ~rhs_u;
        },
        OP_SHL => {
            const shift: u5 = @truncate(rhs_u);
            regs[dst] = regs[dst] << shift;
        },
        OP_SHR => {
            const shift: u5 = @truncate(rhs_u);
            regs[dst] = regs[dst] >> shift;
        },
        OP_IEQ => {
            const lhs: i32 = @bitCast(regs[dst]);
            regs[dst] = if (lhs == rhs) 1 else 0;
        },
        OP_INE => {
            const lhs: i32 = @bitCast(regs[dst]);
            regs[dst] = if (lhs != rhs) 1 else 0;
        },
        OP_IGT => {
            const lhs: i32 = @bitCast(regs[dst]);
            regs[dst] = if (lhs > rhs) 1 else 0;
        },
        OP_IGE => {
            const lhs: i32 = @bitCast(regs[dst]);
            regs[dst] = if (lhs >= rhs) 1 else 0;
        },
        OP_ILT => {
            const lhs: i32 = @bitCast(regs[dst]);
            regs[dst] = if (lhs < rhs) 1 else 0;
        },
        OP_ILE => {
            const lhs: i32 = @bitCast(regs[dst]);
            regs[dst] = if (lhs <= rhs) 1 else 0;
        },
        OP_IN => {
            const port = if (uses_imm) w1 else regs[src];
            const r = readPort(port);
            if (r.err != ERR_NONE) return fault(r.err);
            regs[dst] = r.val;
        },
        OP_OUT => {
            const port = w0 & 0x1ffff;
            const err = writePort(port, rhs_u, use_budget, max_fuel);
            if (err != ERR_NONE) return fault(err);
        },
        else => return fault(ERR_INVALID_OPCODE),
    }
    return 1;
}

fn writeU32LE(buf: []u8, off: usize, val: u32) void {
    buf[off] = @truncate(val);
    buf[off + 1] = @truncate(val >> 8);
    buf[off + 2] = @truncate(val >> 16);
    buf[off + 3] = @truncate(val >> 24);
}

fn readU32LE(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

// ---------------- Exported Plaza ABI ----------------

export fn plaza_abi_version() callconv(.c) u32 {
    return 1;
}

export fn v32_reset() callconv(.c) void {
    @memset(&ram, 0);
    @memset(&memcard, 0);
    @memset(&fb_rgba, 0);
    @memset(&regs, 0);
    ip = 0;
    sp = RAM_WORDS;
    bp = RAM_WORDS;
    gpu_color = 0xFFFF_FFFF;
    gpu_x0 = 0;
    gpu_y0 = 0;
    gpu_x1 = 0;
    gpu_y1 = 0;
    gpu_w = 0;
    gpu_h = 0;
    gpu_tex_id = 0;
    pad_buttons = 0;
    memcard_addr = 0;
    spu_channel = 0;
    spu_sound_id = 0;
    audio_count = 0;
    waiting_for_frame = false;
    halted = false;
    last_error = ERR_NONE;
    frame_count = 0;
    cycles = 0;
    fuel_used = 0;
    frame_dirty = true;
}

export fn v32_load_program(word_count: u32, tex_count: u32) callconv(.c) i32 {
    if (word_count == 0 or word_count > MAX_ROM_WORDS or (word_count & 1) != 0) {
        return -@as(i32, ERR_INVALID_PAYLOAD);
    }
    if (tex_count > MAX_TEXTURES) {
        return -@as(i32, ERR_INVALID_TEXTURE);
    }
    rom_word_count = word_count;
    num_textures = tex_count;
    v32_reset();
    return 0;
}

export fn v32_register_texture(idx: u32, w: u32, h: u32, pixel_offset: u32) callconv(.c) i32 {
    if (idx >= MAX_TEXTURES or w == 0 or h == 0 or w > 256 or h > 256) {
        return -@as(i32, ERR_INVALID_TEXTURE);
    }
    const pixels = w * h;
    if (pixel_offset > MAX_TEX_PIXELS or pixels > MAX_TEX_PIXELS - pixel_offset) {
        return -@as(i32, ERR_INVALID_TEXTURE);
    }
    tex_meta[idx] = .{ .width = w, .height = h, .offset = pixel_offset };
    return 0;
}

export fn v32_step_instruction() callconv(.c) i32 {
    const rc = stepOne(false, 0);
    if (rc > 0) fuel_used = 1;
    return rc;
}

export fn v32_run_frame(max_fuel: u32) callconv(.c) i32 {
    if (halted) {
        if (last_error != ERR_NONE) return -@as(i32, @intCast(last_error));
        return 0;
    }
    waiting_for_frame = false;
    fuel_used = 0;
    while (fuel_used < max_fuel) {
        fuel_used += 1;
        const rc = stepOne(true, max_fuel);
        if (rc < 0) return rc;
        if (waiting_for_frame or halted) break;
    }
    if (!waiting_for_frame and !halted and fuel_used >= max_fuel) {
        return fault(ERR_FUEL_EXHAUSTED);
    }
    frame_count += 1;
    return 0;
}

export fn v32_set_input(buttons: u32) callconv(.c) void {
    pad_buttons = buttons & 0x3ff;
}

export fn v32_key_down(mask: u32) callconv(.c) void {
    pad_buttons = (pad_buttons | mask) & 0x3ff;
}

export fn v32_key_up(mask: u32) callconv(.c) void {
    pad_buttons = (pad_buttons & ~mask) & 0x3ff;
}

export fn v32_save_state() callconv(.c) u32 {
    @memset(state_buf[0..STATE_HEADER_LEN], 0);
    writeU32LE(&state_buf, 0, STATE_MAGIC);
    writeU32LE(&state_buf, 4, STATE_VERSION);
    writeU32LE(&state_buf, 8, ip);
    writeU32LE(&state_buf, 12, sp);
    writeU32LE(&state_buf, 16, bp);
    writeU32LE(&state_buf, 20, gpu_color);
    writeU32LE(&state_buf, 24, @bitCast(gpu_x0));
    writeU32LE(&state_buf, 28, @bitCast(gpu_y0));
    writeU32LE(&state_buf, 32, @bitCast(gpu_x1));
    writeU32LE(&state_buf, 36, @bitCast(gpu_y1));
    writeU32LE(&state_buf, 40, @bitCast(gpu_w));
    writeU32LE(&state_buf, 44, @bitCast(gpu_h));
    writeU32LE(&state_buf, 48, @bitCast(gpu_tex_id));
    writeU32LE(&state_buf, 52, pad_buttons);
    writeU32LE(&state_buf, 56, memcard_addr);
    writeU32LE(&state_buf, 60, spu_channel);
    writeU32LE(&state_buf, 64, spu_sound_id);
    const flags: u32 =
        (@as(u32, @intFromBool(waiting_for_frame)) << 0) |
        (@as(u32, @intFromBool(halted)) << 1) |
        (@as(u32, @intFromBool(frame_dirty)) << 2);
    writeU32LE(&state_buf, 68, flags);
    writeU32LE(&state_buf, 72, last_error);
    writeU32LE(&state_buf, 76, frame_count);
    writeU32LE(&state_buf, 80, @truncate(cycles));
    writeU32LE(&state_buf, 84, @truncate(cycles >> 32));
    writeU32LE(&state_buf, 88, fuel_used);
    writeU32LE(&state_buf, 92, audio_count);
    for (0..16) |i| {
        writeU32LE(&state_buf, 96 + i * 4, regs[i]);
    }

    var off: usize = STATE_HEADER_LEN;
    const ram_bytes: [*]const u8 = @ptrCast(&ram);
    @memcpy(state_buf[off .. off + RAM_BYTES], ram_bytes[0..RAM_BYTES]);
    off += RAM_BYTES;
    const mc_bytes: [*]const u8 = @ptrCast(&memcard);
    @memcpy(state_buf[off .. off + MEMCARD_BYTES], mc_bytes[0..MEMCARD_BYTES]);
    off += MEMCARD_BYTES;
    const fb_bytes: [*]const u8 = @ptrCast(&fb_rgba);
    @memcpy(state_buf[off .. off + FB_BYTES], fb_bytes[0..FB_BYTES]);
    off += FB_BYTES;
    const audio_bytes: [*]const u8 = @ptrCast(&audio_ring);
    @memcpy(state_buf[off .. off + AUDIO_RING_BYTES], audio_bytes[0..AUDIO_RING_BYTES]);
    return STATE_LEN;
}

export fn v32_load_state(len: u32) callconv(.c) i32 {
    if (len != STATE_LEN) return -@as(i32, ERR_INVALID_PAYLOAD);
    const magic = readU32LE(&state_buf, 0);
    const ver = readU32LE(&state_buf, 4);
    if (magic != STATE_MAGIC or ver != STATE_VERSION) return -@as(i32, ERR_INVALID_PAYLOAD);

    const next_ip = readU32LE(&state_buf, 8);
    const next_sp = readU32LE(&state_buf, 12);
    const next_bp = readU32LE(&state_buf, 16);
    const next_mc_addr = readU32LE(&state_buf, 56);
    const next_err = readU32LE(&state_buf, 72);
    const next_audio_count = readU32LE(&state_buf, 92);

    if (next_ip > rom_word_count or (next_ip & 1) != 0 or
        next_sp > RAM_WORDS or next_bp > RAM_WORDS or
        next_mc_addr >= MEMCARD_WORDS or
        next_err > ERR_INVALID_PAYLOAD or
        next_audio_count > MAX_AUDIO_EVENTS)
    {
        return -@as(i32, ERR_INVALID_PAYLOAD);
    }

    ip = next_ip;
    sp = next_sp;
    bp = next_bp;
    gpu_color = readU32LE(&state_buf, 20);
    gpu_x0 = @bitCast(readU32LE(&state_buf, 24));
    gpu_y0 = @bitCast(readU32LE(&state_buf, 28));
    gpu_x1 = @bitCast(readU32LE(&state_buf, 32));
    gpu_y1 = @bitCast(readU32LE(&state_buf, 36));
    gpu_w = @bitCast(readU32LE(&state_buf, 40));
    gpu_h = @bitCast(readU32LE(&state_buf, 44));
    gpu_tex_id = @bitCast(readU32LE(&state_buf, 48));
    pad_buttons = readU32LE(&state_buf, 52) & 0x3ff;
    memcard_addr = next_mc_addr;
    spu_channel = readU32LE(&state_buf, 60) & 0x0f;
    spu_sound_id = readU32LE(&state_buf, 64);
    const flags = readU32LE(&state_buf, 68);
    waiting_for_frame = (flags & 1) != 0;
    halted = (flags & 2) != 0;
    frame_dirty = true;
    last_error = next_err;
    frame_count = readU32LE(&state_buf, 76);
    const cyc_lo = readU32LE(&state_buf, 80);
    const cyc_hi = readU32LE(&state_buf, 84);
    cycles = (@as(u64, cyc_hi) << 32) | @as(u64, cyc_lo);
    fuel_used = readU32LE(&state_buf, 88);
    audio_count = next_audio_count;
    for (0..16) |i| {
        regs[i] = readU32LE(&state_buf, 96 + i * 4);
    }

    var off: usize = STATE_HEADER_LEN;
    const ram_bytes: [*]u8 = @ptrCast(&ram);
    @memcpy(ram_bytes[0..RAM_BYTES], state_buf[off .. off + RAM_BYTES]);
    off += RAM_BYTES;
    const mc_bytes: [*]u8 = @ptrCast(&memcard);
    @memcpy(mc_bytes[0..MEMCARD_BYTES], state_buf[off .. off + MEMCARD_BYTES]);
    off += MEMCARD_BYTES;
    const fb_bytes: [*]u8 = @ptrCast(&fb_rgba);
    @memcpy(fb_bytes[0..FB_BYTES], state_buf[off .. off + FB_BYTES]);
    off += FB_BYTES;
    const audio_bytes: [*]u8 = @ptrCast(&audio_ring);
    @memcpy(audio_bytes[0..AUDIO_RING_BYTES], state_buf[off .. off + AUDIO_RING_BYTES]);
    return 0;
}

// Buffer pointers and lengths.
export fn v32_get_fb_ptr() callconv(.c) u32 {
    return @intFromPtr(&fb_rgba);
}
export fn v32_get_fb_len() callconv(.c) u32 {
    return FB_BYTES;
}
export fn v32_get_ram_ptr() callconv(.c) u32 {
    return @intFromPtr(&ram);
}
export fn v32_get_ram_len() callconv(.c) u32 {
    return RAM_BYTES;
}
export fn v32_get_rom_ptr() callconv(.c) u32 {
    return @intFromPtr(&rom_words);
}
export fn v32_get_rom_cap() callconv(.c) u32 {
    return MAX_ROM_BYTES;
}
export fn v32_get_tex_ptr() callconv(.c) u32 {
    return @intFromPtr(&tex_pool);
}
export fn v32_get_tex_cap() callconv(.c) u32 {
    return MAX_TEX_BYTES;
}
export fn v32_get_memcard_ptr() callconv(.c) u32 {
    return @intFromPtr(&memcard);
}
export fn v32_get_memcard_len() callconv(.c) u32 {
    return MEMCARD_BYTES;
}
export fn v32_get_regs_ptr() callconv(.c) u32 {
    return @intFromPtr(&regs);
}
export fn v32_get_regs_len() callconv(.c) u32 {
    return 64;
}
export fn v32_get_state_ptr() callconv(.c) u32 {
    return @intFromPtr(&state_buf);
}
export fn v32_get_state_len() callconv(.c) u32 {
    return STATE_LEN;
}
export fn v32_get_audio_ptr() callconv(.c) u32 {
    return @intFromPtr(&audio_ring);
}
export fn v32_get_audio_count() callconv(.c) u32 {
    return audio_count;
}

// Diagnostics / Contract #4 getters.
export fn v32_get_ip() callconv(.c) u32 {
    return ip;
}
export fn v32_get_sp() callconv(.c) u32 {
    return sp;
}
export fn v32_get_bp() callconv(.c) u32 {
    return bp;
}
export fn v32_get_gpu_color() callconv(.c) u32 {
    return gpu_color;
}
export fn v32_get_cycles() callconv(.c) u32 {
    return @truncate(cycles);
}
export fn v32_get_cycles_hi() callconv(.c) u32 {
    return @truncate(cycles >> 32);
}
export fn v32_get_frame_count() callconv(.c) u32 {
    return frame_count;
}
export fn v32_get_fuel_used() callconv(.c) u32 {
    return fuel_used;
}
export fn v32_get_frame_dirty() callconv(.c) u32 {
    return @intFromBool(frame_dirty);
}
export fn v32_get_halted() callconv(.c) u32 {
    return @intFromBool(halted);
}
export fn v32_get_waiting() callconv(.c) u32 {
    return @intFromBool(waiting_for_frame);
}
export fn v32_get_last_error() callconv(.c) u32 {
    return last_error;
}
export fn v32_read_byte(addr: u32) callconv(.c) u32 {
    if (addr >= RAM_BYTES) return 0;
    const ram_bytes: [*]const u8 = @ptrCast(&ram);
    return ram_bytes[addr];
}
