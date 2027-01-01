// Clean-room ZZT-OOP world engine core
// Compiled with Zig 0.16.0 to import-free wasm32-freestanding WebAssembly.
// Zero third-party code, zero host imports, zero heap allocator.
// SPDX-License-Identifier: MIT

const BOARD_W: u32 = 60;
const BOARD_H: u32 = 25;
const TILES_PER_BOARD: u32 = BOARD_W * BOARD_H; // 1500
const SCREEN_COLS: u32 = 80;
const SCREEN_ROWS: u32 = 25;
const SCREEN_CELLS: u32 = SCREEN_COLS * SCREEN_ROWS; // 2000
const CELL_W: u32 = 8;
const CELL_H: u32 = 16;
const WIDTH: u32 = SCREEN_COLS * CELL_W; // 640
const HEIGHT: u32 = SCREEN_ROWS * CELL_H; // 400
const FB_LEN: u32 = WIDTH * HEIGHT * 4; // 1,024,000
const HEADER_SIZE: u32 = 512;
const MAX_ROM_BYTES: u32 = 524_288; // 512 KiB
const MAX_BOARDS: u32 = 100;
const MAX_STATS: u32 = 151;
const MAX_CODE_BYTES: u32 = 32_768;
const MAX_FLAGS: u32 = 64;
const MAX_FLAG_LEN: u32 = 20;
const MAX_DIALOG: u32 = 12;
const MAX_DIALOG_LEN: u32 = 56;
const MAX_AUDIO_EVENTS: u32 = 256;
const MAX_MML_LEN: u32 = 64;
const MAX_SEND_DEPTH: u32 = 16;
const MAX_STAT_VALUE: i32 = 32_767;
const STATE_CAP: u32 = 1_572_864; // 1.5 MiB

const STATE_MAGIC: u32 = 0x5A5A5431; // "ZZT1"
const STATE_VERSION: u32 = 1;

// Error codes (positive for last_error; negated when returned as i32)
const ERR_NONE: u32 = 0;
const ERR_WORLD_TOO_LARGE: u32 = 1;
const ERR_TRUNCATED_HEADER: u32 = 2;
const ERR_BAD_MAGIC: u32 = 3;
const ERR_INVALID_BOARD_COUNT: u32 = 4;
const ERR_TRUNCATED_BOARD: u32 = 5;
const ERR_OOB_BOARD: u32 = 6;
const ERR_TRUNCATED_RLE: u32 = 7;
const ERR_RLE_BOMB: u32 = 8;
const ERR_INVALID_STAT_COUNT: u32 = 9;
const ERR_TRUNCATED_STAT: u32 = 10;
const ERR_OOB_STAT_CODE: u32 = 11;
const ERR_OOP_LOOP_LIMIT: u32 = 12;
const ERR_INVALID_STATE: u32 = 13;

// ZZT Element IDs
const ELEM_EMPTY: u8 = 0;
const ELEM_BOARD_EDGE: u8 = 1;
const ELEM_PLAYER: u8 = 4;
const ELEM_AMMO: u8 = 5;
const ELEM_TORCH: u8 = 6;
const ELEM_GEM: u8 = 7;
const ELEM_KEY: u8 = 8;
const ELEM_DOOR: u8 = 9;
const ELEM_SCROLL: u8 = 10;
const ELEM_PASSAGE: u8 = 11;
const ELEM_BOMB: u8 = 13;
const ELEM_ENERGIZER: u8 = 14;
const ELEM_BULLET: u8 = 18;
const ELEM_WATER: u8 = 19;
const ELEM_FOREST: u8 = 20;
const ELEM_SOLID: u8 = 21;
const ELEM_NORMAL: u8 = 22;
const ELEM_BREAKABLE: u8 = 23;
const ELEM_BOULDER: u8 = 24;
const ELEM_SLIDER_NS: u8 = 25;
const ELEM_SLIDER_EW: u8 = 26;
const ELEM_FAKE: u8 = 27;
const ELEM_INVISIBLE: u8 = 28;
const ELEM_LINE: u8 = 31;
const ELEM_RICOCHET: u8 = 32;
const ELEM_BEAR: u8 = 34;
const ELEM_RUFFIAN: u8 = 35;
const ELEM_OBJECT: u8 = 36;
const ELEM_SLIME: u8 = 37;
const ELEM_SHARK: u8 = 38;
const ELEM_PUSHER: u8 = 40;
const ELEM_LION: u8 = 41;
const ELEM_TIGER: u8 = 42;

const CGA_PALETTE = [16][3]u8{
    .{ 0x00, 0x00, 0x00 }, // 0 black
    .{ 0x00, 0x00, 0xaa }, // 1 blue
    .{ 0x00, 0xaa, 0x00 }, // 2 green
    .{ 0x00, 0xaa, 0xaa }, // 3 cyan
    .{ 0xaa, 0x00, 0x00 }, // 4 red
    .{ 0xaa, 0x00, 0xaa }, // 5 magenta
    .{ 0xaa, 0x55, 0x00 }, // 6 brown
    .{ 0xaa, 0xaa, 0xaa }, // 7 light gray
    .{ 0x55, 0x55, 0x55 }, // 8 dark gray
    .{ 0x55, 0x55, 0xff }, // 9 light blue
    .{ 0x55, 0xff, 0x55 }, // 10 light green
    .{ 0x55, 0xff, 0xff }, // 11 light cyan
    .{ 0xff, 0x55, 0x55 }, // 12 light red
    .{ 0xff, 0x55, 0xff }, // 13 light magenta
    .{ 0xff, 0xff, 0x55 }, // 14 yellow
    .{ 0xff, 0xff, 0xff }, // 15 white
};

const FONT_5X7: [128][7]u8 = blk: {
    var f: [128][7]u8 = [_][7]u8{[_]u8{0} ** 7} ** 128;
    f[0x20] = .{ 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00 };
    f[0x21] = .{ 0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04 };
    f[0x22] = .{ 0x0a, 0x0a, 0x00, 0x00, 0x00, 0x00, 0x00 };
    f[0x23] = .{ 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f, 0x1f };
    f[0x24] = .{ 0x04, 0x0f, 0x14, 0x0e, 0x05, 0x1e, 0x04 };
    f[0x25] = .{ 0x1a, 0x15, 0x0a, 0x15, 0x0a, 0x15, 0x0b };
    f[0x26] = .{ 0x0e, 0x1b, 0x1f, 0x11, 0x1f, 0x0e, 0x04 };
    f[0x27] = .{ 0x04, 0x04, 0x00, 0x00, 0x00, 0x00, 0x00 };
    f[0x28] = .{ 0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02 };
    f[0x29] = .{ 0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08 };
    f[0x2a] = .{ 0x04, 0x0e, 0x1f, 0x1f, 0x0e, 0x04, 0x00 };
    f[0x2b] = .{ 0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00 };
    f[0x2c] = .{ 0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08 };
    f[0x2d] = .{ 0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00 };
    f[0x2e] = .{ 0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c };
    f[0x2f] = .{ 0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x00 };
    f[0x30] = .{ 0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e };
    f[0x31] = .{ 0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e };
    f[0x32] = .{ 0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f };
    f[0x33] = .{ 0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e };
    f[0x34] = .{ 0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02 };
    f[0x35] = .{ 0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e };
    f[0x36] = .{ 0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e };
    f[0x37] = .{ 0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08 };
    f[0x38] = .{ 0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e };
    f[0x39] = .{ 0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c };
    f[0x3a] = .{ 0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00 };
    f[0x3b] = .{ 0x00, 0x0c, 0x0c, 0x00, 0x04, 0x04, 0x08 };
    f[0x3c] = .{ 0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02 };
    f[0x3d] = .{ 0x15, 0x0a, 0x15, 0x0a, 0x15, 0x0a, 0x15 };
    f[0x3e] = .{ 0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08 };
    f[0x3f] = .{ 0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04 };
    f[0x40] = .{ 0x0e, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0e };
    f[0x41] = .{ 0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11 };
    f[0x42] = .{ 0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e };
    f[0x43] = .{ 0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e };
    f[0x44] = .{ 0x1c, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1c };
    f[0x45] = .{ 0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f };
    f[0x46] = .{ 0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10 };
    f[0x47] = .{ 0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f };
    f[0x48] = .{ 0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11 };
    f[0x49] = .{ 0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e };
    f[0x4a] = .{ 0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c };
    f[0x4b] = .{ 0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11 };
    f[0x4c] = .{ 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f };
    f[0x4d] = .{ 0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11 };
    f[0x4e] = .{ 0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11 };
    f[0x4f] = .{ 0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e };
    f[0x50] = .{ 0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10 };
    f[0x51] = .{ 0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d };
    f[0x52] = .{ 0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11 };
    f[0x53] = .{ 0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e };
    f[0x54] = .{ 0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04 };
    f[0x55] = .{ 0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e };
    f[0x56] = .{ 0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04 };
    f[0x57] = .{ 0x11, 0x11, 0x11, 0x15, 0x15, 0x1b, 0x11 };
    f[0x58] = .{ 0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11 };
    f[0x59] = .{ 0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04 };
    f[0x5a] = .{ 0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f };
    f[0x5b] = .{ 0x0e, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0e };
    f[0x5d] = .{ 0x0e, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0e };
    f[0x5e] = .{ 0x04, 0x0a, 0x11, 0x00, 0x00, 0x00, 0x00 };
    f[0x5f] = .{ 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1f };
    f[0x61] = .{ 0x00, 0x00, 0x0e, 0x01, 0x0f, 0x11, 0x0f };
    f[0x62] = .{ 0x10, 0x10, 0x1e, 0x11, 0x11, 0x11, 0x1e };
    f[0x63] = .{ 0x00, 0x00, 0x0e, 0x10, 0x10, 0x10, 0x0e };
    f[0x64] = .{ 0x01, 0x01, 0x0f, 0x11, 0x11, 0x11, 0x0f };
    f[0x65] = .{ 0x00, 0x00, 0x0e, 0x11, 0x1f, 0x10, 0x0e };
    f[0x66] = .{ 0x06, 0x08, 0x1e, 0x08, 0x08, 0x08, 0x08 };
    f[0x67] = .{ 0x00, 0x00, 0x0f, 0x11, 0x0f, 0x01, 0x0e };
    f[0x68] = .{ 0x10, 0x10, 0x1e, 0x11, 0x11, 0x11, 0x11 };
    f[0x69] = .{ 0x04, 0x00, 0x0c, 0x04, 0x04, 0x04, 0x0e };
    f[0x6a] = .{ 0x02, 0x00, 0x06, 0x02, 0x02, 0x12, 0x0c };
    f[0x6b] = .{ 0x10, 0x10, 0x12, 0x14, 0x18, 0x14, 0x12 };
    f[0x6c] = .{ 0x0c, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e };
    f[0x6d] = .{ 0x00, 0x00, 0x1a, 0x15, 0x15, 0x11, 0x11 };
    f[0x6e] = .{ 0x00, 0x00, 0x1e, 0x11, 0x11, 0x11, 0x11 };
    f[0x6f] = .{ 0x00, 0x00, 0x0e, 0x11, 0x11, 0x11, 0x0e };
    f[0x70] = .{ 0x00, 0x00, 0x1e, 0x11, 0x1e, 0x10, 0x10 };
    f[0x71] = .{ 0x00, 0x00, 0x0f, 0x11, 0x0f, 0x01, 0x01 };
    f[0x72] = .{ 0x00, 0x00, 0x16, 0x19, 0x10, 0x10, 0x10 };
    f[0x73] = .{ 0x00, 0x00, 0x0f, 0x10, 0x0e, 0x01, 0x1e };
    f[0x74] = .{ 0x08, 0x08, 0x1e, 0x08, 0x08, 0x09, 0x06 };
    f[0x75] = .{ 0x00, 0x00, 0x11, 0x11, 0x11, 0x13, 0x0d };
    f[0x76] = .{ 0x00, 0x00, 0x11, 0x11, 0x11, 0x0a, 0x04 };
    f[0x77] = .{ 0x00, 0x00, 0x11, 0x11, 0x15, 0x15, 0x0a };
    f[0x78] = .{ 0x00, 0x00, 0x11, 0x0a, 0x04, 0x0a, 0x11 };
    f[0x79] = .{ 0x00, 0x00, 0x11, 0x11, 0x0f, 0x01, 0x0e };
    f[0x7a] = .{ 0x00, 0x00, 0x1f, 0x02, 0x04, 0x08, 0x1f };
    f[0x7c] = .{ 0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04 };
    f[0x7e] = .{ 0x00, 0x08, 0x15, 0x02, 0x00, 0x00, 0x00 };
    break :blk f;
};

fn elemAscii(elem: u8) u8 {
    return switch (elem) {
        ELEM_EMPTY, ELEM_BOARD_EDGE, ELEM_INVISIBLE => ' ',
        ELEM_PLAYER => '@',
        ELEM_AMMO => 'a',
        ELEM_TORCH => 't',
        ELEM_GEM, ELEM_RICOCHET, ELEM_SLIME => '*',
        ELEM_KEY => 'k',
        ELEM_DOOR => 'D',
        ELEM_SCROLL => '?',
        ELEM_PASSAGE => 'P',
        ELEM_BOMB => 'o',
        ELEM_ENERGIZER => 'E',
        ELEM_BULLET => '.',
        ELEM_WATER => '~',
        ELEM_FOREST => '%',
        ELEM_SOLID => '#',
        ELEM_NORMAL, ELEM_FAKE => '=',
        ELEM_BREAKABLE => ':',
        ELEM_BOULDER => 'O',
        ELEM_SLIDER_NS => '|',
        ELEM_SLIDER_EW => '-',
        ELEM_LINE => '+',
        ELEM_OBJECT => '&',
        ELEM_BEAR => 'B',
        ELEM_RUFFIAN => 'R',
        ELEM_LION => 'L',
        ELEM_TIGER => 'T',
        ELEM_SHARK => '^',
        ELEM_PUSHER => 'X',
        else => ' ',
    };
}

const BoardMeta = struct {
    name: [50]u8,
    name_len: u8,
    message: [58]u8,
    message_len: u8,
    exits: [4]u8,
    max_shots: u8,
    is_dark: u8,
    restart_when_zapped: u8,
    enter_x: u8,
    enter_y: u8,
    time_limit: i16,
    stat_count: u16,
};

const Stat = struct {
    x: u8,
    y: u8,
    step_x: i16,
    step_y: i16,
    cycle: i16,
    p1: u8,
    p2: u8,
    p3: u8,
    follower: i16,
    leader: i16,
    under_elem: u8,
    under_color: u8,
    current_instruction: i16,
    code_off: u32,
    code_len: u16,
    bind_index: i16,
    locked: u8,
    ended: u8,
    walk_x: i16,
    walk_y: i16,
    name: [32]u8,
    name_len: u8,
};

const AudioEvent = extern struct {
    tick: u32,
    mml_len: u8,
    _pad0: u8,
    _pad1: u8,
    _pad2: u8,
    mml: [MAX_MML_LEN]u8,
};

comptime {
    if (@sizeOf(AudioEvent) != 72) {
        @compileError("AudioEvent must be exactly 72 bytes");
    }
}

// Static linear memory buffers (zero allocator).
var rom_buf: [MAX_ROM_BYTES]u8 = [_]u8{0} ** MAX_ROM_BYTES;
var fb_rgba: [FB_LEN]u8 = [_]u8{0} ** FB_LEN;
// Derived presentation state only, never part of the serialized guest.
// zzt_build_screen may rewrite the text buffers between render calls, so
// compare against the last cells actually painted into this instance's FB.
var painted_cells: [SCREEN_CELLS]u16 = undefined;
var painted_valid: bool = false;
var screen_chars: [SCREEN_CELLS]u8 = [_]u8{0} ** SCREEN_CELLS;
var screen_colors: [SCREEN_CELLS]u8 = [_]u8{0} ** SCREEN_CELLS;
var board_elems: [MAX_BOARDS][TILES_PER_BOARD]u8 = undefined;
var board_colors: [MAX_BOARDS][TILES_PER_BOARD]u8 = undefined;
var boards_meta: [MAX_BOARDS]BoardMeta = undefined;
var stats_arr: [MAX_BOARDS][MAX_STATS]Stat = undefined;
var code_pool: [MAX_ROM_BYTES]u8 = undefined;
var audio_ring: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var state_buf: [STATE_CAP]u8 = undefined;

var flags_buf: [MAX_FLAGS][MAX_FLAG_LEN]u8 = undefined;
var flag_lens: [MAX_FLAGS]u8 = [_]u8{0} ** MAX_FLAGS;
var flag_count: u32 = 0;

var dialog_buf: [MAX_DIALOG][MAX_DIALOG_LEN]u8 = undefined;
var dialog_lens: [MAX_DIALOG]u8 = [_]u8{0} ** MAX_DIALOG;
var dialog_count: u32 = 0;

var world_name: [20]u8 = [_]u8{0} ** 20;
var world_name_len: u8 = 0;
var status_message: [58]u8 = [_]u8{0} ** 58;
var status_message_len: u8 = 0;

var code_pool_used: u32 = 0;
var board_count: u32 = 0;
var current_board: u32 = 0;
var ammo: i32 = 0;
var gems: i32 = 0;
var keys: [7]u8 = [_]u8{0} ** 7;
var health: i32 = 0;
var torches: i32 = 0;
var torch_cycles: i32 = 0;
var energizer_cycles: i32 = 0;
var score: i32 = 0;
var rng: u32 = 0x1357_9bdf;
var tick: u32 = 0;
var frame_count: u32 = 0;
var fuel_used: u32 = 0;
var halted: bool = false;
var last_error: u32 = ERR_NONE;
var frame_dirty: bool = true;
var pending_dir: u8 = 0; // 0=none, 1=N(0,-1), 2=S(0,1), 3=W(-1,0), 4=E(1,0)
var audio_count: u32 = 0;
var loaded: bool = false;

// ---------------- Helpers ----------------

inline fn readU16LE(buf: []const u8, off: usize) u16 {
    return @as(u16, buf[off]) | (@as(u16, buf[off + 1]) << 8);
}

inline fn readI16LE(buf: []const u8, off: usize) i16 {
    return @bitCast(readU16LE(buf, off));
}

inline fn readU32LE(buf: []const u8, off: usize) u32 {
    return @as(u32, buf[off]) |
        (@as(u32, buf[off + 1]) << 8) |
        (@as(u32, buf[off + 2]) << 16) |
        (@as(u32, buf[off + 3]) << 24);
}

inline fn writeU16LE(buf: []u8, off: usize, v: u16) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
}

inline fn writeI16LE(buf: []u8, off: usize, v: i16) void {
    writeU16LE(buf, off, @bitCast(v));
}

inline fn writeU32LE(buf: []u8, off: usize, v: u32) void {
    buf[off] = @truncate(v);
    buf[off + 1] = @truncate(v >> 8);
    buf[off + 2] = @truncate(v >> 16);
    buf[off + 3] = @truncate(v >> 24);
}

inline fn writeI32LE(buf: []u8, off: usize, v: i32) void {
    writeU32LE(buf, off, @bitCast(v));
}

inline fn toLower(c: u8) u8 {
    return if (c >= 'A' and c <= 'Z') c + 32 else c;
}

inline fn isAsciiSpace(c: u8) bool {
    return c == ' ' or c == '\t' or c == '\n' or c == '\r' or c == 0x0b or c == 0x0c;
}

fn trimAscii(s: []const u8) []const u8 {
    var start: usize = 0;
    while (start < s.len and isAsciiSpace(s[start])) : (start += 1) {}
    var end: usize = s.len;
    while (end > start and isAsciiSpace(s[end - 1])) : (end -= 1) {}
    return s[start..end];
}

fn eqlIgnoreCase(a: []const u8, b: []const u8) bool {
    if (a.len != b.len) return false;
    for (a, b) |ca, cb| {
        if (toLower(ca) != toLower(cb)) return false;
    }
    return true;
}

fn nextToken(s: []const u8) struct { tok: []const u8, rest: []const u8 } {
    var i: usize = 0;
    while (i < s.len and isAsciiSpace(s[i])) : (i += 1) {}
    const start = i;
    while (i < s.len and !isAsciiSpace(s[i])) : (i += 1) {}
    const end = i;
    while (i < s.len and isAsciiSpace(s[i])) : (i += 1) {}
    return .{ .tok = s[start..end], .rest = s[i..] };
}

fn parseIntClamped(tok: []const u8) ?i32 {
    if (tok.len == 0) return null;
    var i: usize = 0;
    var neg = false;
    if (tok[0] == '-') {
        neg = true;
        i = 1;
    } else if (tok[0] == '+') {
        i = 1;
    }
    if (i >= tok.len or tok[i] < '0' or tok[i] > '9') return null;
    var val: i64 = 0;
    while (i < tok.len and tok[i] >= '0' and tok[i] <= '9') : (i += 1) {
        const d: i64 = @intCast(tok[i] - '0');
        if (val < 1_000_000_000) {
            val = val * 10 + d;
        }
    }
    if (neg) val = -val;
    if (val > 2_000_000_000) val = 2_000_000_000;
    if (val < -2_000_000_000) val = -2_000_000_000;
    return @intCast(val);
}

inline fn clampStatValue(n: i32) i32 {
    if (n < 0) return 0;
    if (n > MAX_STAT_VALUE) return MAX_STAT_VALUE;
    return n;
}

inline fn tileIdx(x: u32, y: u32) usize {
    return (y - 1) * BOARD_W + (x - 1);
}

inline fn isWalkable(elem: u8) bool {
    return elem == ELEM_EMPTY or elem == ELEM_FAKE or elem == ELEM_FOREST;
}

fn readPascalInto(src: []const u8, off: usize, dst: []u8) u8 {
    const raw_len: usize = src[off];
    const len: usize = @min(raw_len, dst.len);
    for (0..len) |i| {
        const c = src[off + 1 + i];
        dst[i] = if (c >= 0x20 and c <= 0x7e) c else ' ';
    }
    return @intCast(len);
}

fn sanitizeControlInto(src: []const u8, dst: []u8) u8 {
    var out_len: usize = 0;
    for (src) |c| {
        if (c <= 0x1f or (c >= 0x7f and c <= 0x9f)) continue;
        if (out_len >= dst.len) break;
        dst[out_len] = c;
        out_len += 1;
    }
    return @intCast(out_len);
}

fn setStatusMessage(src: []const u8) void {
    const len: usize = @min(src.len, status_message.len);
    @memcpy(status_message[0..len], src[0..len]);
    status_message_len = @intCast(len);
}

fn pushDialog(src: []const u8) void {
    var tmp: [MAX_DIALOG_LEN]u8 = undefined;
    const len = sanitizeControlInto(src, &tmp);
    if (dialog_count >= MAX_DIALOG) {
        var i: usize = 0;
        while (i + 1 < MAX_DIALOG) : (i += 1) {
            dialog_buf[i] = dialog_buf[i + 1];
            dialog_lens[i] = dialog_lens[i + 1];
        }
        dialog_count = MAX_DIALOG - 1;
    }
    const idx = dialog_count;
    @memcpy(dialog_buf[idx][0..len], tmp[0..len]);
    dialog_lens[idx] = len;
    dialog_count += 1;
    setStatusMessage(tmp[0..len]);
    frame_dirty = true;
}

fn hasFlag(name: []const u8) bool {
    if (name.len == 0 or name.len > MAX_FLAG_LEN) return false;
    var i: usize = 0;
    while (i < flag_count) : (i += 1) {
        const flen: usize = flag_lens[i];
        if (flen == name.len and eqlIgnoreCase(flags_buf[i][0..flen], name)) {
            return true;
        }
    }
    return false;
}

fn setFlag(name: []const u8) void {
    if (name.len == 0) return;
    const clen = @min(name.len, MAX_FLAG_LEN);
    const clipped = name[0..clen];
    if (hasFlag(clipped)) return;
    if (flag_count >= MAX_FLAGS) return;
    const idx = flag_count;
    for (0..clen) |i| {
        flags_buf[idx][i] = toLower(clipped[i]);
    }
    flag_lens[idx] = @intCast(clen);
    flag_count += 1;
}

fn clearFlag(name: []const u8) void {
    if (name.len == 0) return;
    var i: usize = 0;
    while (i < flag_count) : (i += 1) {
        const flen: usize = flag_lens[i];
        if (flen == name.len and eqlIgnoreCase(flags_buf[i][0..flen], name)) {
            var j = i;
            while (j + 1 < flag_count) : (j += 1) {
                flags_buf[j] = flags_buf[j + 1];
                flag_lens[j] = flag_lens[j + 1];
            }
            flag_count -= 1;
            return;
        }
    }
}

fn elemByName(tok: []const u8) ?u8 {
    if (eqlIgnoreCase(tok, "empty")) return ELEM_EMPTY;
    if (eqlIgnoreCase(tok, "boardedge")) return ELEM_BOARD_EDGE;
    if (eqlIgnoreCase(tok, "player")) return ELEM_PLAYER;
    if (eqlIgnoreCase(tok, "ammo")) return ELEM_AMMO;
    if (eqlIgnoreCase(tok, "torch")) return ELEM_TORCH;
    if (eqlIgnoreCase(tok, "gem")) return ELEM_GEM;
    if (eqlIgnoreCase(tok, "key")) return ELEM_KEY;
    if (eqlIgnoreCase(tok, "door")) return ELEM_DOOR;
    if (eqlIgnoreCase(tok, "scroll")) return ELEM_SCROLL;
    if (eqlIgnoreCase(tok, "passage")) return ELEM_PASSAGE;
    if (eqlIgnoreCase(tok, "bomb")) return ELEM_BOMB;
    if (eqlIgnoreCase(tok, "energizer")) return ELEM_ENERGIZER;
    if (eqlIgnoreCase(tok, "bullet")) return ELEM_BULLET;
    if (eqlIgnoreCase(tok, "water")) return ELEM_WATER;
    if (eqlIgnoreCase(tok, "forest")) return ELEM_FOREST;
    if (eqlIgnoreCase(tok, "solid")) return ELEM_SOLID;
    if (eqlIgnoreCase(tok, "normal")) return ELEM_NORMAL;
    if (eqlIgnoreCase(tok, "breakable")) return ELEM_BREAKABLE;
    if (eqlIgnoreCase(tok, "boulder")) return ELEM_BOULDER;
    if (eqlIgnoreCase(tok, "sliderns")) return ELEM_SLIDER_NS;
    if (eqlIgnoreCase(tok, "sliderew")) return ELEM_SLIDER_EW;
    if (eqlIgnoreCase(tok, "fake")) return ELEM_FAKE;
    if (eqlIgnoreCase(tok, "invisible")) return ELEM_INVISIBLE;
    if (eqlIgnoreCase(tok, "line")) return ELEM_LINE;
    if (eqlIgnoreCase(tok, "ricochet")) return ELEM_RICOCHET;
    if (eqlIgnoreCase(tok, "object")) return ELEM_OBJECT;
    if (eqlIgnoreCase(tok, "bear")) return ELEM_BEAR;
    if (eqlIgnoreCase(tok, "ruffian")) return ELEM_RUFFIAN;
    if (eqlIgnoreCase(tok, "lion")) return ELEM_LION;
    if (eqlIgnoreCase(tok, "tiger")) return ELEM_TIGER;
    if (eqlIgnoreCase(tok, "shark")) return ELEM_SHARK;
    if (eqlIgnoreCase(tok, "slime")) return ELEM_SLIME;
    if (eqlIgnoreCase(tok, "pusher")) return ELEM_PUSHER;
    return null;
}

fn colorByName(tok: []const u8) ?u8 {
    if (eqlIgnoreCase(tok, "blue")) return 9;
    if (eqlIgnoreCase(tok, "green")) return 10;
    if (eqlIgnoreCase(tok, "cyan")) return 11;
    if (eqlIgnoreCase(tok, "red")) return 12;
    if (eqlIgnoreCase(tok, "purple")) return 13;
    if (eqlIgnoreCase(tok, "yellow")) return 14;
    if (eqlIgnoreCase(tok, "white")) return 15;
    return null;
}

fn nextRand() u32 {
    var x: u32 = rng;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    rng = x;
    return x;
}

fn extractObjectName(code: []const u8, dst: *[32]u8) u8 {
    if (code.len == 0) return 0;
    var nl: usize = 0;
    while (nl < code.len and code[nl] != '\n') : (nl += 1) {}
    const first = trimAscii(code[0..nl]);
    if (first.len == 0 or first[0] != '@') return 0;
    const rest = trimAscii(first[1..]);
    const len = @min(rest.len, 32);
    for (0..len) |i| {
        dst[i] = toLower(rest[i]);
    }
    return @intCast(len);
}

fn getStatAt(b_idx: u32, x: u8, y: u8) i32 {
    const sc: usize = boards_meta[b_idx].stat_count;
    for (0..sc) |i| {
        if (stats_arr[b_idx][i].x == x and stats_arr[b_idx][i].y == y) {
            return @intCast(i);
        }
    }
    return -1;
}

fn getCodeSlice(b_idx: u32, stat_idx: usize) []const u8 {
    const s = &stats_arr[b_idx][stat_idx];
    if (s.code_len > 0) {
        return code_pool[s.code_off .. s.code_off + s.code_len];
    }
    if (s.bind_index >= 0) {
        const bi: usize = @intCast(s.bind_index);
        if (bi < boards_meta[b_idx].stat_count) {
            const bs = &stats_arr[b_idx][bi];
            if (bs.code_len > 0) {
                return code_pool[bs.code_off .. bs.code_off + bs.code_len];
            }
        }
    }
    return &[_]u8{};
}

fn getLineAt(code: []const u8, line_no: i32) ?[]const u8 {
    if (code.len == 0 or line_no < 0) return null;
    var cur_line: i32 = 0;
    var start: usize = 0;
    var i: usize = 0;
    while (i <= code.len) : (i += 1) {
        if (i == code.len or code[i] == '\n') {
            if (cur_line == line_no) {
                return code[start..i];
            }
            cur_line += 1;
            start = i + 1;
        }
    }
    return null;
}

fn findLabelLine(code: []const u8, label: []const u8) i32 {
    if (code.len == 0) return -1;
    var cur_line: i32 = 0;
    var start: usize = 0;
    var i: usize = 0;
    while (i <= code.len) : (i += 1) {
        if (i == code.len or code[i] == '\n') {
            const trimmed = trimAscii(code[start..i]);
            if (trimmed.len == 1 + label.len and trimmed[0] == ':' and eqlIgnoreCase(trimmed[1..], label)) {
                return cur_line + 1;
            }
            cur_line += 1;
            start = i + 1;
        }
    }
    return -1;
}

const Dir = struct { dx: i32, dy: i32 };

fn resolveDir(tok: []const u8, b_idx: u32, stat_idx: usize) Dir {
    const stat = &stats_arr[b_idx][stat_idx];
    if (eqlIgnoreCase(tok, "n") or eqlIgnoreCase(tok, "north")) return .{ .dx = 0, .dy = -1 };
    if (eqlIgnoreCase(tok, "s") or eqlIgnoreCase(tok, "south")) return .{ .dx = 0, .dy = 1 };
    if (eqlIgnoreCase(tok, "w") or eqlIgnoreCase(tok, "west")) return .{ .dx = -1, .dy = 0 };
    if (eqlIgnoreCase(tok, "e") or eqlIgnoreCase(tok, "east")) return .{ .dx = 1, .dy = 0 };
    if (eqlIgnoreCase(tok, "i") or eqlIgnoreCase(tok, "idle")) return .{ .dx = 0, .dy = 0 };
    if (eqlIgnoreCase(tok, "flow")) return .{ .dx = stat.step_x, .dy = stat.step_y };
    if (eqlIgnoreCase(tok, "opp")) return .{ .dx = -stat.step_x, .dy = -stat.step_y };
    if (eqlIgnoreCase(tok, "rnd")) {
        const dirs = [4]Dir{
            .{ .dx = 0, .dy = -1 },
            .{ .dx = 0, .dy = 1 },
            .{ .dx = -1, .dy = 0 },
            .{ .dx = 1, .dy = 0 },
        };
        return dirs[nextRand() % 4];
    }
    if (eqlIgnoreCase(tok, "seek") and boards_meta[b_idx].stat_count > 0) {
        const player = &stats_arr[b_idx][0];
        const dx: i32 = @as(i32, player.x) - @as(i32, stat.x);
        const dy: i32 = @as(i32, player.y) - @as(i32, stat.y);
        const adx: u32 = @abs(dx);
        const ady: u32 = @abs(dy);
        if (adx >= ady and dx != 0) return .{ .dx = if (dx > 0) 1 else -1, .dy = 0 };
        if (dy != 0) return .{ .dx = 0, .dy = if (dy > 0) 1 else -1 };
        return .{ .dx = 0, .dy = 0 };
    }
    return .{ .dx = 0, .dy = 0 };
}

fn moveStatTo(b_idx: u32, stat_idx: usize, nx: i32, ny: i32) bool {
    if (nx < 1 or nx > @as(i32, BOARD_W) or ny < 1 or ny > @as(i32, BOARD_H)) return false;
    const stat = &stats_arr[b_idx][stat_idx];
    const old_i = tileIdx(stat.x, stat.y);
    const new_i = tileIdx(@intCast(nx), @intCast(ny));
    const elem = board_elems[b_idx][old_i];
    const col = board_colors[b_idx][old_i];
    const dest_elem = board_elems[b_idx][new_i];
    const dest_col = board_colors[b_idx][new_i];
    board_elems[b_idx][old_i] = stat.under_elem;
    board_colors[b_idx][old_i] = stat.under_color;
    if (dest_elem == ELEM_FAKE or dest_elem == ELEM_WATER) {
        stat.under_elem = dest_elem;
        stat.under_color = dest_col;
    } else {
        stat.under_elem = ELEM_EMPTY;
        stat.under_color = 0;
    }
    board_elems[b_idx][new_i] = elem;
    board_colors[b_idx][new_i] = col;
    stat.x = @intCast(nx);
    stat.y = @intCast(ny);
    frame_dirty = true;
    return true;
}

const Budget = struct {
    used: u32,
    limit: u32,
};

const OopRes = struct {
    err: u32 = ERR_NONE,
    stop: bool = false,
};

fn executeOopSend(b_idx: u32, target: []const u8, label: []const u8, budget: *Budget, depth: u32) OopRes {
    if (depth > MAX_SEND_DEPTH) return .{ .err = ERR_OOP_LOOP_LIMIT };
    const is_all = eqlIgnoreCase(target, "all") or eqlIgnoreCase(target, "others");
    const sc: usize = boards_meta[b_idx].stat_count;
    var i: usize = 1;
    while (i < sc) : (i += 1) {
        const s = &stats_arr[b_idx][i];
        if (s.locked != 0) continue;
        if (is_all or eqlIgnoreCase(s.name[0..s.name_len], target)) {
            const code = getCodeSlice(b_idx, i);
            const line_no = findLabelLine(code, label);
            if (line_no >= 0) {
                s.current_instruction = @intCast(line_no);
                s.ended = 0;
                const r = runStatOop(b_idx, i, budget, depth + 1);
                if (r.err != ERR_NONE) return r;
            }
        }
    }
    return .{};
}

fn checkCondition(b_idx: u32, stat_idx: usize, negate: bool, cond: []const u8, arg_tok: []const u8) bool {
    const stat = &stats_arr[b_idx][stat_idx];
    const has_player = boards_meta[b_idx].stat_count > 0;
    var res = false;
    if (eqlIgnoreCase(cond, "alligned") or eqlIgnoreCase(cond, "aligned")) {
        if (has_player) {
            const p = &stats_arr[b_idx][0];
            res = (p.x == stat.x or p.y == stat.y);
        }
    } else if (eqlIgnoreCase(cond, "contact")) {
        if (has_player) {
            const p = &stats_arr[b_idx][0];
            const dx: u32 = @abs(@as(i32, p.x) - @as(i32, stat.x));
            const dy: u32 = @abs(@as(i32, p.y) - @as(i32, stat.y));
            res = (dx + dy == 1);
        }
    } else if (eqlIgnoreCase(cond, "blocked")) {
        const d = resolveDir(arg_tok, b_idx, stat_idx);
        const nx: i32 = @as(i32, stat.x) + d.dx;
        const ny: i32 = @as(i32, stat.y) + d.dy;
        if (nx < 1 or nx > @as(i32, BOARD_W) or ny < 1 or ny > @as(i32, BOARD_H)) {
            res = true;
        } else {
            res = !isWalkable(board_elems[b_idx][tileIdx(@intCast(nx), @intCast(ny))]);
        }
    } else if (eqlIgnoreCase(cond, "energized")) {
        res = energizer_cycles > 0;
    } else {
        res = hasFlag(cond);
    }
    return if (negate) !res else res;
}

fn execOopCommand(b_idx: u32, stat_idx: usize, raw_cmd: []const u8, budget: *Budget, depth: u32) OopRes {
    if (depth > MAX_SEND_DEPTH) return .{ .err = ERR_OOP_LOOP_LIMIT };
    if (budget.used >= budget.limit) return .{ .err = ERR_OOP_LOOP_LIMIT };
    budget.used += 1;

    var cmd = raw_cmd;
    while (cmd.len > 0 and cmd[0] == '#') {
        cmd = cmd[1..];
    }
    cmd = trimAscii(cmd);
    if (cmd.len == 0) return .{};

    const t0 = nextToken(cmd);
    const verb = t0.tok;
    const args = t0.rest;
    if (verb.len == 0) return .{};

    const stat = &stats_arr[b_idx][stat_idx];

    if (eqlIgnoreCase(verb, "end")) {
        stat.ended = 1;
        return .{ .stop = true };
    }
    if (eqlIgnoreCase(verb, "restart")) {
        stat.current_instruction = 0;
        return .{};
    }
    if (eqlIgnoreCase(verb, "idle")) {
        return .{ .stop = true };
    }
    if (eqlIgnoreCase(verb, "lock")) {
        stat.locked = 1;
        return .{};
    }
    if (eqlIgnoreCase(verb, "unlock")) {
        stat.locked = 0;
        return .{};
    }
    if (eqlIgnoreCase(verb, "set")) {
        const a1 = nextToken(args).tok;
        if (a1.len > 0) setFlag(a1);
        return .{};
    }
    if (eqlIgnoreCase(verb, "clear")) {
        const a1 = nextToken(args).tok;
        if (a1.len > 0) clearFlag(a1);
        return .{};
    }
    if (eqlIgnoreCase(verb, "char")) {
        const a1 = nextToken(args).tok;
        if (parseIntClamped(a1)) |n| {
            stat.p1 = @intCast(@as(u32, @bitCast(n)) & 0xff);
        }
        frame_dirty = true;
        return .{};
    }
    if (eqlIgnoreCase(verb, "color")) {
        const a1 = nextToken(args).tok;
        if (parseIntClamped(a1)) |n| {
            board_colors[b_idx][tileIdx(stat.x, stat.y)] = @intCast(@as(u32, @bitCast(n)) & 0xff);
        }
        frame_dirty = true;
        return .{};
    }
    if (eqlIgnoreCase(verb, "cycle")) {
        const a1 = nextToken(args).tok;
        if (parseIntClamped(a1)) |n| {
            if (n >= 0) {
                stat.cycle = @intCast(@min(255, n));
            }
        }
        return .{};
    }
    if (eqlIgnoreCase(verb, "walk")) {
        const a1 = nextToken(args).tok;
        const d = resolveDir(a1, b_idx, stat_idx);
        stat.walk_x = @intCast(d.dx);
        stat.walk_y = @intCast(d.dy);
        return .{};
    }
    if (eqlIgnoreCase(verb, "go") or eqlIgnoreCase(verb, "try")) {
        const is_try = eqlIgnoreCase(verb, "try");
        const p1 = nextToken(args);
        const d = resolveDir(p1.tok, b_idx, stat_idx);
        const nx: i32 = @as(i32, stat.x) + d.dx;
        const ny: i32 = @as(i32, stat.y) + d.dy;
        if (nx >= 1 and nx <= @as(i32, BOARD_W) and ny >= 1 and ny <= @as(i32, BOARD_H) and
            isWalkable(board_elems[b_idx][tileIdx(@intCast(nx), @intCast(ny))]))
        {
            _ = moveStatTo(b_idx, stat_idx, nx, ny);
            return .{ .stop = true };
        }
        if (is_try and p1.rest.len > 0) {
            var send_buf: [128]u8 = undefined;
            const prefix = "send ";
            const copy_len = @min(p1.rest.len, send_buf.len - prefix.len);
            @memcpy(send_buf[0..prefix.len], prefix);
            @memcpy(send_buf[prefix.len .. prefix.len + copy_len], p1.rest[0..copy_len]);
            return execOopCommand(b_idx, stat_idx, send_buf[0 .. prefix.len + copy_len], budget, depth + 1);
        }
        return .{ .stop = true };
    }
    if (eqlIgnoreCase(verb, "put")) {
        const p1 = nextToken(args);
        const d = resolveDir(p1.tok, b_idx, stat_idx);
        const p2 = nextToken(p1.rest);
        const p3 = nextToken(p2.rest);
        var col: u8 = 0x0f;
        var kind_tok = p2.tok;
        if (colorByName(p2.tok)) |c| {
            if (p3.tok.len > 0) {
                col = c;
                kind_tok = p3.tok;
            }
        }
        if (elemByName(kind_tok)) |elem| {
            const nx: i32 = @as(i32, stat.x) + d.dx;
            const ny: i32 = @as(i32, stat.y) + d.dy;
            if (nx >= 1 and nx <= @as(i32, BOARD_W) and ny >= 1 and ny <= @as(i32, BOARD_H)) {
                const ti = tileIdx(@intCast(nx), @intCast(ny));
                board_elems[b_idx][ti] = elem;
                board_colors[b_idx][ti] = col;
                frame_dirty = true;
            }
        }
        return .{};
    }
    if (eqlIgnoreCase(verb, "change")) {
        const p1 = nextToken(args);
        const p2 = nextToken(p1.rest);
        const from_e = elemByName(p1.tok);
        const to_e = elemByName(p2.tok);
        if (from_e != null and to_e != null) {
            for (0..TILES_PER_BOARD) |i| {
                if (board_elems[b_idx][i] == from_e.?) {
                    board_elems[b_idx][i] = to_e.?;
                }
            }
            frame_dirty = true;
        }
        return .{};
    }
    if (eqlIgnoreCase(verb, "give") or eqlIgnoreCase(verb, "take")) {
        const is_give = eqlIgnoreCase(verb, "give");
        const p1 = nextToken(args);
        const p2 = nextToken(p1.rest);
        const p3 = nextToken(p2.rest);
        const parsed = parseIntClamped(p2.tok) orelse 0;
        const amount: i32 = if (parsed > 0) parsed else 0;
        const sign: i32 = if (is_give) 1 else -1;
        var ok = true;
        if (eqlIgnoreCase(p1.tok, "health")) {
            if (sign < 0 and health < amount) {
                ok = false;
            } else {
                health = clampStatValue(health + sign * amount);
            }
        } else if (eqlIgnoreCase(p1.tok, "ammo")) {
            if (sign < 0 and ammo < amount) {
                ok = false;
            } else {
                ammo = clampStatValue(ammo + sign * amount);
            }
        } else if (eqlIgnoreCase(p1.tok, "gems")) {
            if (sign < 0 and gems < amount) {
                ok = false;
            } else {
                gems = clampStatValue(gems + sign * amount);
            }
        } else if (eqlIgnoreCase(p1.tok, "score")) {
            if (sign < 0 and score < amount) {
                ok = false;
            } else {
                score = clampStatValue(score + sign * amount);
            }
        } else if (eqlIgnoreCase(p1.tok, "torches")) {
            if (sign < 0 and torches < amount) {
                ok = false;
            } else {
                torches = clampStatValue(torches + sign * amount);
            }
        }
        if (!ok and p3.tok.len > 0) {
            var send_buf: [96]u8 = undefined;
            const prefix = "send ";
            const copy_len = @min(p3.tok.len, send_buf.len - prefix.len);
            @memcpy(send_buf[0..prefix.len], prefix);
            @memcpy(send_buf[prefix.len .. prefix.len + copy_len], p3.tok[0..copy_len]);
            return execOopCommand(b_idx, stat_idx, send_buf[0 .. prefix.len + copy_len], budget, depth + 1);
        }
        frame_dirty = true;
        return .{};
    }
    if (eqlIgnoreCase(verb, "play")) {
        if (audio_count >= MAX_AUDIO_EVENTS) {
            var i: usize = 0;
            while (i + 1 < MAX_AUDIO_EVENTS) : (i += 1) {
                audio_ring[i] = audio_ring[i + 1];
            }
            audio_count = MAX_AUDIO_EVENTS - 1;
        }
        const ev = &audio_ring[audio_count];
        ev.tick = tick;
        ev._pad0 = 0;
        ev._pad1 = 0;
        ev._pad2 = 0;
        var out_len: usize = 0;
        var rem = args;
        var first = true;
        while (rem.len > 0 and out_len < MAX_MML_LEN) {
            const nt = nextToken(rem);
            if (nt.tok.len == 0) break;
            if (!first and out_len < MAX_MML_LEN) {
                ev.mml[out_len] = ' ';
                out_len += 1;
            }
            first = false;
            const take = @min(nt.tok.len, MAX_MML_LEN - out_len);
            @memcpy(ev.mml[out_len .. out_len + take], nt.tok[0..take]);
            out_len += take;
            rem = nt.rest;
        }
        ev.mml_len = @intCast(out_len);
        audio_count += 1;
        return .{};
    }
    if (eqlIgnoreCase(verb, "die")) {
        const ti = tileIdx(stat.x, stat.y);
        board_elems[b_idx][ti] = stat.under_elem;
        board_colors[b_idx][ti] = stat.under_color;
        stat.ended = 1;
        frame_dirty = true;
        return .{ .stop = true };
    }
    if (eqlIgnoreCase(verb, "become")) {
        const a1 = nextToken(args).tok;
        if (elemByName(a1)) |elem| {
            board_elems[b_idx][tileIdx(stat.x, stat.y)] = elem;
            stat.ended = 1;
            frame_dirty = true;
        }
        return .{ .stop = true };
    }
    if (eqlIgnoreCase(verb, "bind")) {
        const a1 = nextToken(args).tok;
        const sc: usize = boards_meta[b_idx].stat_count;
        for (0..sc) |i| {
            const s = &stats_arr[b_idx][i];
            if (eqlIgnoreCase(s.name[0..s.name_len], a1)) {
                stat.bind_index = @intCast(i);
                stat.current_instruction = 0;
                break;
            }
        }
        return .{};
    }
    if (eqlIgnoreCase(verb, "if")) {
        var cur = args;
        var negate = false;
        const p1 = nextToken(cur);
        var kw = p1.tok;
        cur = p1.rest;
        if (eqlIgnoreCase(kw, "not")) {
            negate = true;
            const p2 = nextToken(cur);
            kw = p2.tok;
            cur = p2.rest;
        }
        var arg_tok: []const u8 = &[_]u8{};
        if (eqlIgnoreCase(kw, "blocked")) {
            const p3 = nextToken(cur);
            arg_tok = p3.tok;
            cur = p3.rest;
        }
        const rest_cmd = trimAscii(cur);
        if (checkCondition(b_idx, stat_idx, negate, kw, arg_tok) and rest_cmd.len > 0) {
            return execOopCommand(b_idx, stat_idx, rest_cmd, budget, depth + 1);
        }
        return .{};
    }
    if (eqlIgnoreCase(verb, "send")) {
        const spec = nextToken(args).tok;
        var colon_idx: ?usize = null;
        for (spec, 0..) |c, idx| {
            if (c == ':') {
                colon_idx = idx;
                break;
            }
        }
        if (colon_idx) |ci| {
            const target = spec[0..ci];
            const lbl = spec[ci + 1 ..];
            if (!eqlIgnoreCase(target, "self")) {
                return executeOopSend(b_idx, target, lbl, budget, depth + 1);
            }
            const code = getCodeSlice(b_idx, stat_idx);
            const line_no = findLabelLine(code, lbl);
            if (line_no >= 0) {
                stat.current_instruction = @intCast(line_no);
                stat.ended = 0;
            }
            return .{};
        }
        const code = getCodeSlice(b_idx, stat_idx);
        const line_no = findLabelLine(code, spec);
        if (line_no >= 0) {
            stat.current_instruction = @intCast(line_no);
            stat.ended = 0;
        }
        return .{};
    }

    // Shorthand `#label` jumps to local label.
    const code = getCodeSlice(b_idx, stat_idx);
    const line_no = findLabelLine(code, verb);
    if (line_no >= 0) {
        stat.current_instruction = @intCast(line_no);
        stat.ended = 0;
    }
    return .{};
}

fn runStatOop(b_idx: u32, stat_idx: usize, budget: *Budget, depth: u32) OopRes {
    if (depth > MAX_SEND_DEPTH) return .{ .err = ERR_OOP_LOOP_LIMIT };
    const stat = &stats_arr[b_idx][stat_idx];
    if (stat.ended != 0) return .{};
    const code = getCodeSlice(b_idx, stat_idx);
    if (code.len == 0) return .{};
    if (stat.current_instruction < 0) stat.current_instruction = 0;

    while (true) {
        const line_opt = getLineAt(code, stat.current_instruction);
        if (line_opt == null) break;
        if (budget.used >= budget.limit) return .{ .err = ERR_OOP_LOOP_LIMIT };
        budget.used += 1;

        const raw = trimAscii(line_opt.?);
        stat.current_instruction += 1;
        if (raw.len == 0 or raw[0] == '@' or raw[0] == ':' or raw[0] == '\'') {
            continue;
        }
        if (raw[0] == '#') {
            const res = execOopCommand(b_idx, stat_idx, trimAscii(raw[1..]), budget, depth);
            if (res.err != ERR_NONE) return res;
            if (res.stop) break;
        } else if (raw[0] == '/') {
            const d = resolveDir(trimAscii(raw[1..]), b_idx, stat_idx);
            const nx: i32 = @as(i32, stat.x) + d.dx;
            const ny: i32 = @as(i32, stat.y) + d.dy;
            if (nx >= 1 and nx <= @as(i32, BOARD_W) and ny >= 1 and ny <= @as(i32, BOARD_H) and
                isWalkable(board_elems[b_idx][tileIdx(@intCast(nx), @intCast(ny))]))
            {
                _ = moveStatTo(b_idx, stat_idx, nx, ny);
            }
            break;
        } else {
            pushDialog(raw);
        }
    }
    return .{};
}

fn transitionBoard(target_idx: u32, entry_x: u8, entry_y: u8) void {
    if (target_idx >= board_count) return;
    current_board = target_idx;
    const nb = &boards_meta[target_idx];
    if (nb.stat_count > 0) {
        const p = &stats_arr[target_idx][0];
        const old_ti = tileIdx(p.x, p.y);
        board_elems[target_idx][old_ti] = p.under_elem;
        board_colors[target_idx][old_ti] = p.under_color;
        const raw_x = if (entry_x != 0) entry_x else nb.enter_x;
        const raw_y = if (entry_y != 0) entry_y else nb.enter_y;
        const nx: u8 = @min(@as(u8, BOARD_W), @max(@as(u8, 1), raw_x));
        const ny: u8 = @min(@as(u8, BOARD_H), @max(@as(u8, 1), raw_y));
        const new_ti = tileIdx(nx, ny);
        p.under_elem = if (isWalkable(board_elems[target_idx][new_ti])) board_elems[target_idx][new_ti] else ELEM_EMPTY;
        p.under_color = board_colors[target_idx][new_ti];
        board_elems[target_idx][new_ti] = ELEM_PLAYER;
        board_colors[target_idx][new_ti] = 0x1f;
        p.x = nx;
        p.y = ny;
    }
    if (nb.message_len > 0) {
        setStatusMessage(nb.message[0..nb.message_len]);
    } else {
        setStatusMessage(nb.name[0..nb.name_len]);
    }
    frame_dirty = true;
}

fn movePlayer(dx: i32, dy: i32, budget: *Budget) u32 {
    const b_idx = current_board;
    const b = &boards_meta[b_idx];
    if (b.stat_count == 0) return ERR_NONE;
    const p = &stats_arr[b_idx][0];
    const nx: i32 = @as(i32, p.x) + dx;
    const ny: i32 = @as(i32, p.y) + dy;

    if (nx < 1) {
        if (b.exits[2] > 0 and b.exits[2] < board_count) {
            transitionBoard(b.exits[2], BOARD_W, p.y);
        }
        return ERR_NONE;
    }
    if (nx > @as(i32, BOARD_W)) {
        if (b.exits[3] > 0 and b.exits[3] < board_count) {
            transitionBoard(b.exits[3], 1, p.y);
        }
        return ERR_NONE;
    }
    if (ny < 1) {
        if (b.exits[0] > 0 and b.exits[0] < board_count) {
            transitionBoard(b.exits[0], p.x, BOARD_H);
        }
        return ERR_NONE;
    }
    if (ny > @as(i32, BOARD_H)) {
        if (b.exits[1] > 0 and b.exits[1] < board_count) {
            transitionBoard(b.exits[1], p.x, 1);
        }
        return ERR_NONE;
    }

    const ti = tileIdx(@intCast(nx), @intCast(ny));
    const elem = board_elems[b_idx][ti];
    const col = board_colors[b_idx][ti];

    if (isWalkable(elem)) {
        _ = moveStatTo(b_idx, 0, nx, ny);
        return ERR_NONE;
    }
    if (elem == ELEM_GEM) {
        board_elems[b_idx][ti] = ELEM_EMPTY;
        gems = clampStatValue(gems + 1);
        health = clampStatValue(health + 1);
        score = clampStatValue(score + 10);
        _ = moveStatTo(b_idx, 0, nx, ny);
        return ERR_NONE;
    }
    if (elem == ELEM_AMMO) {
        board_elems[b_idx][ti] = ELEM_EMPTY;
        ammo = clampStatValue(ammo + 5);
        _ = moveStatTo(b_idx, 0, nx, ny);
        return ERR_NONE;
    }
    if (elem == ELEM_TORCH) {
        board_elems[b_idx][ti] = ELEM_EMPTY;
        torches = clampStatValue(torches + 1);
        _ = moveStatTo(b_idx, 0, nx, ny);
        return ERR_NONE;
    }
    if (elem == ELEM_KEY) {
        const raw_k: i32 = @as(i32, col & 0x0f) - 9;
        if (raw_k >= 0 and raw_k < 7) {
            keys[@intCast(raw_k)] = 1;
            board_elems[b_idx][ti] = ELEM_EMPTY;
            setStatusMessage("Collected key!");
            _ = moveStatTo(b_idx, 0, nx, ny);
        }
        return ERR_NONE;
    }
    if (elem == ELEM_DOOR) {
        const raw_k: i32 = @as(i32, (col >> 4) & 0x07) - 1;
        if (raw_k >= 0 and raw_k < 7 and keys[@intCast(raw_k)] != 0) {
            keys[@intCast(raw_k)] = 0;
            board_elems[b_idx][ti] = ELEM_EMPTY;
            setStatusMessage("Door unlocked!");
            _ = moveStatTo(b_idx, 0, nx, ny);
        } else {
            setStatusMessage("Door is locked.");
        }
        return ERR_NONE;
    }
    if (elem == ELEM_PASSAGE) {
        const si = getStatAt(b_idx, @intCast(nx), @intCast(ny));
        if (si >= 0) {
            const dest = stats_arr[b_idx][@intCast(si)].p3;
            if (dest > 0 and dest < board_count) {
                transitionBoard(dest, boards_meta[dest].enter_x, boards_meta[dest].enter_y);
            }
        }
        return ERR_NONE;
    }
    if (elem == ELEM_OBJECT) {
        const si = getStatAt(b_idx, @intCast(nx), @intCast(ny));
        if (si >= 1) {
            const su: usize = @intCast(si);
            const s = &stats_arr[b_idx][su];
            const code = getCodeSlice(b_idx, su);
            const touch_line = findLabelLine(code, "touch");
            if (touch_line >= 0) {
                s.current_instruction = @intCast(touch_line);
                s.ended = 0;
            }
            const res = runStatOop(b_idx, su, budget, 0);
            return res.err;
        }
    }
    return ERR_NONE;
}

// ---------------- Dual Rendering (80x25 Text + 640x400 RGBA) ----------------

fn writeHud(row: usize, text: []const u8, attr: u8) void {
    const len = @min(text.len, 20);
    const base = row * SCREEN_COLS + BOARD_W;
    for (0..len) |i| {
        screen_chars[base + i] = text[i];
        screen_colors[base + i] = attr;
    }
}

fn formatUint(v: u32, buf: []u8) []const u8 {
    if (v == 0) {
        buf[0] = '0';
        return buf[0..1];
    }
    var tmp: [12]u8 = undefined;
    var n = v;
    var k: usize = 0;
    while (n > 0) : (k += 1) {
        tmp[k] = @intCast('0' + (n % 10));
        n /= 10;
    }
    for (0..k) |i| {
        buf[i] = tmp[k - 1 - i];
    }
    return buf[0..k];
}

fn writeHudLabelVal(row: usize, label: []const u8, val: i32, attr: u8) void {
    var line: [24]u8 = undefined;
    var num_buf: [12]u8 = undefined;
    const uval: u32 = if (val < 0) 0 else @intCast(val);
    const num_s = formatUint(uval, &num_buf);
    const l_len = @min(label.len, 20);
    @memcpy(line[0..l_len], label[0..l_len]);
    const n_len = @min(num_s.len, 20 - l_len);
    @memcpy(line[l_len .. l_len + n_len], num_s[0..n_len]);
    writeHud(row, line[0 .. l_len + n_len], attr);
}

fn buildScreenCells() void {
    @memset(&screen_chars, ' ');
    @memset(&screen_colors, 0x1f);
    if (!loaded or current_board >= board_count) return;

    const b_idx = current_board;
    const b = &boards_meta[b_idx];

    for (0..BOARD_H) |y| {
        for (0..BOARD_W) |x| {
            const ti = y * BOARD_W + x;
            const elem = board_elems[b_idx][ti];
            const col = board_colors[b_idx][ti];
            var ch = elemAscii(elem);
            if (elem == ELEM_OBJECT) {
                const si = getStatAt(b_idx, @intCast(x + 1), @intCast(y + 1));
                if (si >= 0) {
                    const p1 = stats_arr[b_idx][@intCast(si)].p1;
                    if (p1 >= 0x20 and p1 <= 0x7e) {
                        ch = p1;
                    }
                }
            }
            const ci = y * SCREEN_COLS + x;
            screen_chars[ci] = ch;
            screen_colors[ci] = if (elem == ELEM_EMPTY) 0x00 else col;
        }
    }

    writeHud(0, " - - - - - - - - - ", 0x1e);
    writeHud(1, "   ZZT-OOP CLASSIC  ", 0x1f);
    writeHud(2, " - - - - - - - - - ", 0x1e);

    // Row 4: " World: " + (worldName || "Untitled").slice(0, 11)
    {
        var line: [20]u8 = undefined;
        const prefix = " World: ";
        @memcpy(line[0..prefix.len], prefix);
        const wsrc: []const u8 = if (world_name_len > 0) world_name[0..world_name_len] else "Untitled";
        const wlen = @min(wsrc.len, 11);
        @memcpy(line[prefix.len .. prefix.len + wlen], wsrc[0..wlen]);
        writeHud(4, line[0 .. prefix.len + wlen], 0x1b);
    }

    // Row 5: " Board: " + b.name.slice(0, 11)
    {
        var line: [20]u8 = undefined;
        const prefix = " Board: ";
        @memcpy(line[0..prefix.len], prefix);
        const blen = @min(@as(usize, b.name_len), 11);
        @memcpy(line[prefix.len .. prefix.len + blen], b.name[0..blen]);
        writeHud(5, line[0 .. prefix.len + blen], 0x1f);
    }

    writeHudLabelVal(7, " Health: ", health, 0x1e);
    writeHudLabelVal(8, "   Ammo: ", ammo, 0x1b);
    writeHudLabelVal(9, "Torches: ", torches, 0x16);
    writeHudLabelVal(10, "   Gems: ", gems, 0x1b);
    writeHudLabelVal(11, "  Score: ", score, 0x1f);

    // Row 12: "   Keys: " + 7 chars
    {
        var line: [16]u8 = undefined;
        const prefix = "   Keys: ";
        @memcpy(line[0..prefix.len], prefix);
        for (0..7) |i| {
            line[prefix.len + i] = if (keys[i] != 0) @intCast('1' + i) else '.';
        }
        writeHud(12, line[0..16], 0x1e);
    }

    writeHud(14, " Arrows: Move", 0x17);
    writeHudLabelVal(15, " Turn: ", @intCast(tick), 0x17);

    if (status_message_len > 0) {
        const slen = @min(@as(usize, status_message_len), 20);
        writeHud(20, status_message[0..slen], 0x1e);
    }
}

fn renderRgbaInternal() void {
    buildScreenCells();
    if (!loaded) {
        painted_valid = false;
        @memset(&fb_rgba, 0);
        return;
    }
    const fb_u32: [*]u32 = @ptrCast(@alignCast(&fb_rgba));
    var pal_u32: [16]u32 = undefined;
    for (0..16) |i| {
        const c = CGA_PALETTE[i];
        pal_u32[i] = @as(u32, c[0]) | (@as(u32, c[1]) << 8) | (@as(u32, c[2]) << 16) | (0xff000000);
    }

    for (0..SCREEN_ROWS) |row| {
        const base_y = row * CELL_H;
        for (0..SCREEN_COLS) |col| {
            const ci = row * SCREEN_COLS + col;
            const ch = screen_chars[ci];
            const attr = screen_colors[ci];
            // The glyph, fixed CGA palette and fg/bg colors depend only
            // on this character and attribute. Unchanged cells retain all
            // 128 of their RGBA pixels in the private WASM framebuffer.
            const cell = @as(u16, ch) | (@as(u16, attr) << 8);
            if (painted_valid and painted_cells[ci] == cell) continue;
            painted_cells[ci] = cell;
            const fg_px = pal_u32[attr & 0x0f];
            const bg_px = pal_u32[(attr >> 4) & 0x07];
            const glyph = if (ch < 128) &FONT_5X7[ch] else &FONT_5X7[0x20];
            const base_x = col * CELL_W;

            for (0..CELL_H) |gy| {
                const row_bits: u8 = if (gy >= 2) glyph[(gy - 2) >> 1] else 0;
                const row_off = (base_y + gy) * WIDTH + base_x;
                fb_u32[row_off + 0] = bg_px;
                fb_u32[row_off + 1] = if ((row_bits & 0x10) != 0) fg_px else bg_px;
                fb_u32[row_off + 2] = if ((row_bits & 0x08) != 0) fg_px else bg_px;
                fb_u32[row_off + 3] = if ((row_bits & 0x04) != 0) fg_px else bg_px;
                fb_u32[row_off + 4] = if ((row_bits & 0x02) != 0) fg_px else bg_px;
                fb_u32[row_off + 5] = if ((row_bits & 0x01) != 0) fg_px else bg_px;
                fb_u32[row_off + 6] = bg_px;
                fb_u32[row_off + 7] = bg_px;
            }
        }
    }
    painted_valid = true;
}

// ---------------- Exported Plaza ABI v1 ----------------

export fn plaza_abi_version() u32 {
    return 1;
}

export fn zzt_reset() void {
    board_count = 0;
    current_board = 0;
    code_pool_used = 0;
    ammo = 0;
    gems = 0;
    @memset(&keys, 0);
    health = 0;
    torches = 0;
    torch_cycles = 0;
    energizer_cycles = 0;
    score = 0;
    flag_count = 0;
    dialog_count = 0;
    world_name_len = 0;
    status_message_len = 0;
    audio_count = 0;
    rng = 0x1357_9bdf;
    tick = 0;
    frame_count = 0;
    fuel_used = 0;
    halted = false;
    last_error = ERR_NONE;
    frame_dirty = true;
    pending_dir = 0;
    loaded = false;
    painted_valid = false;
    @memset(&fb_rgba, 0);
    @memset(&screen_chars, ' ');
    @memset(&screen_colors, 0x1f);
}

export fn zzt_load_rom(rom_len_in: u32) i32 {
    if (rom_len_in > MAX_ROM_BYTES) {
        return -@as(i32, ERR_WORLD_TOO_LARGE);
    }
    if (rom_len_in < HEADER_SIZE) {
        return -@as(i32, ERR_TRUNCATED_HEADER);
    }
    const bytes = rom_buf[0..rom_len_in];

    const world_type = readI16LE(bytes, 0);
    if (world_type != -1) {
        return -@as(i32, ERR_BAD_MAGIC);
    }
    const num_boards_minus1 = readI16LE(bytes, 2);
    const total_boards_i32: i32 = @as(i32, num_boards_minus1) + 1;
    if (num_boards_minus1 < 0 or total_boards_i32 > @as(i32, MAX_BOARDS)) {
        return -@as(i32, ERR_INVALID_BOARD_COUNT);
    }
    const total_boards: u32 = @intCast(total_boards_i32);

    // Pre-validate all boards & RLE & stat counts before mutating live state.
    {
        var cursor: usize = HEADER_SIZE;
        var b: u32 = 0;
        while (b < total_boards) : (b += 1) {
            if (cursor + 2 > bytes.len) return -@as(i32, ERR_TRUNCATED_BOARD);
            const bsize: usize = readU16LE(bytes, cursor);
            cursor += 2;
            if (bsize == 0 or bsize > bytes.len - cursor) return -@as(i32, ERR_OOB_BOARD);
            const bend = cursor + bsize;
            var p = cursor;
            if (p + 51 > bend) return -@as(i32, ERR_TRUNCATED_BOARD);
            p += 51;
            var tile_idx: u32 = 0;
            while (tile_idx < TILES_PER_BOARD) {
                if (p + 3 > bend) return -@as(i32, ERR_TRUNCATED_RLE);
                const raw_c = bytes[p];
                const cnt: u32 = if (raw_c == 0) 256 else raw_c;
                p += 3;
                if (cnt > TILES_PER_BOARD - tile_idx) return -@as(i32, ERR_RLE_BOMB);
                tile_idx += cnt;
            }
            if (p + 88 > bend) return -@as(i32, ERR_TRUNCATED_BOARD);
            const num_stats_m1 = readI16LE(bytes, p + 86);
            p += 88;
            if (p > bend) return -@as(i32, ERR_TRUNCATED_BOARD);
            const total_stats_i32: i32 = @as(i32, num_stats_m1) + 1;
            if (num_stats_m1 < 0 or total_stats_i32 > @as(i32, MAX_STATS)) {
                return -@as(i32, ERR_INVALID_STAT_COUNT);
            }
            const total_stats: u32 = @intCast(total_stats_i32);
            var s: u32 = 0;
            while (s < total_stats) : (s += 1) {
                if (p + 33 > bend) return -@as(i32, ERR_TRUNCATED_STAT);
                const clen = readI16LE(bytes, p + 23);
                p += 33;
                if (clen > 0) {
                    const clenu: usize = @intCast(clen);
                    if (clenu > MAX_CODE_BYTES or clenu > bend - p) {
                        return -@as(i32, ERR_OOB_STAT_CODE);
                    }
                    p += clenu;
                }
            }
            cursor = bend;
        }
    }

    // Commit parsed world into static state.
    zzt_reset();
    board_count = total_boards;
    ammo = @max(@as(i32, 0), @as(i32, readI16LE(bytes, 4)));
    gems = @max(@as(i32, 0), @as(i32, readI16LE(bytes, 6)));
    for (0..7) |i| {
        keys[i] = if (bytes[8 + i] != 0) 1 else 0;
    }
    health = @max(@as(i32, 0), @as(i32, readI16LE(bytes, 15)));
    const raw_sb: i32 = readI16LE(bytes, 17);
    current_board = @intCast(@max(@as(i32, 0), @min(@as(i32, @intCast(total_boards - 1)), raw_sb)));
    torches = @max(@as(i32, 0), @as(i32, readI16LE(bytes, 19)));
    torch_cycles = @max(@as(i32, 0), @as(i32, readI16LE(bytes, 21)));
    energizer_cycles = @max(@as(i32, 0), @as(i32, readI16LE(bytes, 23)));
    score = @max(@as(i32, 0), @as(i32, readI16LE(bytes, 27)));
    world_name_len = readPascalInto(bytes, 29, &world_name);

    for (0..10) |i| {
        var ftmp: [20]u8 = undefined;
        const flen = readPascalInto(bytes, 50 + i * 21, &ftmp);
        const trimmed = trimAscii(ftmp[0..flen]);
        if (trimmed.len > 0) {
            setFlag(trimmed);
        }
    }

    var cursor: usize = HEADER_SIZE;
    var b: u32 = 0;
    while (b < total_boards) : (b += 1) {
        const bsize: usize = readU16LE(bytes, cursor);
        cursor += 2;
        const bend = cursor + bsize;
        var p = cursor;

        const bm = &boards_meta[b];
        bm.name_len = readPascalInto(bytes, p, &bm.name);
        p += 51;

        var tile_idx: usize = 0;
        while (tile_idx < TILES_PER_BOARD) {
            const raw_c = bytes[p];
            const cnt: usize = if (raw_c == 0) 256 else raw_c;
            const elem = bytes[p + 1];
            const col = bytes[p + 2];
            p += 3;
            @memset(board_elems[b][tile_idx .. tile_idx + cnt], elem);
            @memset(board_colors[b][tile_idx .. tile_idx + cnt], col);
            tile_idx += cnt;
        }

        bm.max_shots = bytes[p];
        bm.is_dark = if (bytes[p + 1] != 0) 1 else 0;
        bm.exits = .{ bytes[p + 2], bytes[p + 3], bytes[p + 4], bytes[p + 5] };
        bm.restart_when_zapped = if (bytes[p + 6] != 0) 1 else 0;
        bm.message_len = readPascalInto(bytes, p + 7, &bm.message);
        const ex = if (bytes[p + 66] == 0) 1 else bytes[p + 66];
        const ey = if (bytes[p + 67] == 0) 1 else bytes[p + 67];
        bm.enter_x = @min(@as(u8, BOARD_W), @max(@as(u8, 1), ex));
        bm.enter_y = @min(@as(u8, BOARD_H), @max(@as(u8, 1), ey));
        bm.time_limit = readI16LE(bytes, p + 68);
        const total_stats: u16 = @intCast(@as(i32, readI16LE(bytes, p + 86)) + 1);
        bm.stat_count = total_stats;
        p += 88;

        for (0..total_stats) |s| {
            const st = &stats_arr[b][s];
            const sx = if (bytes[p] == 0) 1 else bytes[p];
            const sy = if (bytes[p + 1] == 0) 1 else bytes[p + 1];
            st.x = @min(@as(u8, BOARD_W), @max(@as(u8, 1), sx));
            st.y = @min(@as(u8, BOARD_H), @max(@as(u8, 1), sy));
            st.step_x = readI16LE(bytes, p + 2);
            st.step_y = readI16LE(bytes, p + 4);
            st.cycle = readI16LE(bytes, p + 6);
            st.p1 = bytes[p + 8];
            st.p2 = bytes[p + 9];
            st.p3 = bytes[p + 10];
            st.follower = readI16LE(bytes, p + 11);
            st.leader = readI16LE(bytes, p + 13);
            st.under_elem = bytes[p + 15];
            st.under_color = bytes[p + 16];
            st.current_instruction = readI16LE(bytes, p + 21);
            const clen = readI16LE(bytes, p + 23);
            p += 33;

            st.code_off = 0;
            st.code_len = 0;
            st.bind_index = -1;
            st.locked = 0;
            st.ended = 0;
            st.walk_x = 0;
            st.walk_y = 0;
            st.name_len = 0;

            if (clen > 0) {
                const clenu: u32 = @intCast(clen);
                if (code_pool_used + clenu <= code_pool.len) {
                    st.code_off = code_pool_used;
                    st.code_len = @intCast(clenu);
                    for (0..clenu) |ci| {
                        const ch = bytes[p + ci];
                        code_pool[code_pool_used + ci] = if (ch == 0x0d)
                            '\n'
                        else if (ch == 0x0a or (ch >= 0x20 and ch <= 0x7e))
                            ch
                        else
                            ' ';
                    }
                    code_pool_used += clenu;
                    st.name_len = extractObjectName(code_pool[st.code_off .. st.code_off + st.code_len], &st.name);
                }
                p += clenu;
            } else if (clen < 0 and clen > -32768) {
                st.bind_index = -clen;
            }
        }
        cursor = bend;
    }

    const sb = &boards_meta[current_board];
    setStatusMessage(sb.message[0..sb.message_len]);
    loaded = true;
    frame_dirty = true;
    return 0;
}

export fn zzt_set_input(dir_code: u32) void {
    if (dir_code <= 4) {
        pending_dir = @intCast(dir_code);
    }
}

export fn zzt_run_frame(max_fuel: u32) i32 {
    if (!loaded or halted) return 0;
    tick += 1;
    var budget = Budget{ .used = 0, .limit = max_fuel };
    const b_idx = current_board;

    if (pending_dir != 0) {
        const d = pending_dir;
        pending_dir = 0;
        const dx: i32 = if (d == 3) -1 else if (d == 4) 1 else 0;
        const dy: i32 = if (d == 1) -1 else if (d == 2) 1 else 0;
        const err = movePlayer(dx, dy, &budget);
        if (err != ERR_NONE) {
            halted = true;
            last_error = err;
            fuel_used = budget.used;
            return -@as(i32, @intCast(err));
        }
    }

    // Re-read current board in case movePlayer transitioned boards.
    const cur_b = current_board;
    const sc: usize = boards_meta[cur_b].stat_count;
    var i: usize = 1;
    while (i < sc) : (i += 1) {
        const s = &stats_arr[cur_b][i];
        if (s.ended != 0 or s.cycle <= 0) continue;
        if ((tick % @as(u32, @intCast(s.cycle))) != 0) continue;
        if (s.walk_x != 0 or s.walk_y != 0) {
            const nx: i32 = @as(i32, s.x) + s.walk_x;
            const ny: i32 = @as(i32, s.y) + s.walk_y;
            if (nx >= 1 and nx <= @as(i32, BOARD_W) and ny >= 1 and ny <= @as(i32, BOARD_H) and
                isWalkable(board_elems[cur_b][tileIdx(@intCast(nx), @intCast(ny))]))
            {
                _ = moveStatTo(cur_b, i, nx, ny);
            }
        }
        const res = runStatOop(cur_b, i, &budget, 0);
        if (res.err != ERR_NONE) {
            halted = true;
            last_error = res.err;
            fuel_used = budget.used;
            return -@as(i32, @intCast(res.err));
        }
    }
    _ = b_idx;

    fuel_used = budget.used;
    frame_count += 1;
    return 0;
}

export fn zzt_step(max_fuel: u32) i32 {
    return zzt_run_frame(max_fuel);
}

export fn zzt_render_fb() void {
    renderRgbaInternal();
}

export fn zzt_build_screen() void {
    buildScreenCells();
}

// ---------------- State Serialization ----------------

export fn zzt_save_state() u32 {
    if (!loaded) return 0;
    var pos: usize = 0;

    // 64-byte header
    writeU32LE(&state_buf, 0, STATE_MAGIC);
    writeU32LE(&state_buf, 4, STATE_VERSION);
    writeU32LE(&state_buf, 8, board_count);
    writeU32LE(&state_buf, 12, current_board);
    writeI32LE(&state_buf, 16, ammo);
    writeI32LE(&state_buf, 20, gems);
    writeI32LE(&state_buf, 24, health);
    writeI32LE(&state_buf, 28, torches);
    writeI32LE(&state_buf, 32, torch_cycles);
    writeI32LE(&state_buf, 36, energizer_cycles);
    writeI32LE(&state_buf, 40, score);
    writeU32LE(&state_buf, 44, rng);
    writeU32LE(&state_buf, 48, tick);
    writeU32LE(&state_buf, 52, frame_count);
    writeU32LE(&state_buf, 56, fuel_used);
    state_buf[60] = if (halted) 1 else 0;
    state_buf[61] = @truncate(last_error);
    state_buf[62] = if (frame_dirty) 1 else 0;
    state_buf[63] = pending_dir;
    pos = 64;

    // Keys (7 bytes)
    @memcpy(state_buf[pos .. pos + 7], &keys);
    pos += 7;

    // World name
    state_buf[pos] = world_name_len;
    pos += 1;
    @memcpy(state_buf[pos .. pos + world_name_len], world_name[0..world_name_len]);
    pos += world_name_len;

    // Status message
    state_buf[pos] = status_message_len;
    pos += 1;
    @memcpy(state_buf[pos .. pos + status_message_len], status_message[0..status_message_len]);
    pos += status_message_len;

    // Flags
    state_buf[pos] = @truncate(flag_count);
    pos += 1;
    for (0..flag_count) |i| {
        const fl = flag_lens[i];
        state_buf[pos] = fl;
        pos += 1;
        @memcpy(state_buf[pos .. pos + fl], flags_buf[i][0..fl]);
        pos += fl;
    }

    // Dialog
    state_buf[pos] = @truncate(dialog_count);
    pos += 1;
    for (0..dialog_count) |i| {
        const dl = dialog_lens[i];
        state_buf[pos] = dl;
        pos += 1;
        @memcpy(state_buf[pos .. pos + dl], dialog_buf[i][0..dl]);
        pos += dl;
    }

    // Audio ring
    writeU16LE(&state_buf, pos, @intCast(audio_count));
    pos += 2;
    for (0..audio_count) |i| {
        const ev = &audio_ring[i];
        writeU32LE(&state_buf, pos, ev.tick);
        pos += 4;
        state_buf[pos] = ev.mml_len;
        pos += 1;
        @memcpy(state_buf[pos .. pos + ev.mml_len], ev.mml[0..ev.mml_len]);
        pos += ev.mml_len;
    }

    // Boards
    for (0..board_count) |b| {
        const bm = &boards_meta[b];
        if (pos + 128 + TILES_PER_BOARD * 2 > STATE_CAP) return 0;
        state_buf[pos] = bm.name_len;
        pos += 1;
        @memcpy(state_buf[pos .. pos + bm.name_len], bm.name[0..bm.name_len]);
        pos += bm.name_len;
        state_buf[pos] = bm.message_len;
        pos += 1;
        @memcpy(state_buf[pos .. pos + bm.message_len], bm.message[0..bm.message_len]);
        pos += bm.message_len;
        @memcpy(state_buf[pos .. pos + 4], &bm.exits);
        pos += 4;
        state_buf[pos] = bm.max_shots;
        state_buf[pos + 1] = bm.is_dark;
        state_buf[pos + 2] = bm.restart_when_zapped;
        state_buf[pos + 3] = bm.enter_x;
        state_buf[pos + 4] = bm.enter_y;
        pos += 5;
        writeI16LE(&state_buf, pos, bm.time_limit);
        pos += 2;
        writeU16LE(&state_buf, pos, bm.stat_count);
        pos += 2;

        @memcpy(state_buf[pos .. pos + TILES_PER_BOARD], &board_elems[b]);
        pos += TILES_PER_BOARD;
        @memcpy(state_buf[pos .. pos + TILES_PER_BOARD], &board_colors[b]);
        pos += TILES_PER_BOARD;

        for (0..bm.stat_count) |s| {
            const st = &stats_arr[b][s];
            if (pos + 66 > STATE_CAP) return 0;
            state_buf[pos] = st.x;
            state_buf[pos + 1] = st.y;
            pos += 2;
            writeI16LE(&state_buf, pos, st.step_x);
            writeI16LE(&state_buf, pos + 2, st.step_y);
            writeI16LE(&state_buf, pos + 4, st.cycle);
            pos += 6;
            state_buf[pos] = st.p1;
            state_buf[pos + 1] = st.p2;
            state_buf[pos + 2] = st.p3;
            pos += 3;
            writeI16LE(&state_buf, pos, st.follower);
            writeI16LE(&state_buf, pos + 2, st.leader);
            pos += 4;
            state_buf[pos] = st.under_elem;
            state_buf[pos + 1] = st.under_color;
            pos += 2;
            writeI16LE(&state_buf, pos, st.current_instruction);
            pos += 2;
            writeU32LE(&state_buf, pos, st.code_off);
            pos += 4;
            writeU16LE(&state_buf, pos, st.code_len);
            pos += 2;
            writeI16LE(&state_buf, pos, st.bind_index);
            pos += 2;
            state_buf[pos] = st.locked;
            state_buf[pos + 1] = st.ended;
            pos += 2;
            writeI16LE(&state_buf, pos, st.walk_x);
            writeI16LE(&state_buf, pos + 2, st.walk_y);
            pos += 4;
            state_buf[pos] = st.name_len;
            pos += 1;
            @memcpy(state_buf[pos .. pos + st.name_len], st.name[0..st.name_len]);
            pos += st.name_len;
        }
    }

    return @intCast(pos);
}

fn validateStateBuffer(buf: []const u8) bool {
    if (buf.len < 72 or buf.len > STATE_CAP) return false;
    if (readU32LE(buf, 0) != STATE_MAGIC) return false;
    if (readU32LE(buf, 4) != STATE_VERSION) return false;
    const bc = readU32LE(buf, 8);
    const cb = readU32LE(buf, 12);
    if (bc == 0 or bc > MAX_BOARDS or cb >= bc) return false;
    if (buf[63] > 4) return false;

    var pos: usize = 64 + 7;
    if (pos >= buf.len) return false;
    const wlen: usize = buf[pos];
    pos += 1;
    if (wlen > 20 or pos + wlen >= buf.len) return false;
    pos += wlen;

    const smlen: usize = buf[pos];
    pos += 1;
    if (smlen > 58 or pos + smlen >= buf.len) return false;
    pos += smlen;

    const fc: usize = buf[pos];
    pos += 1;
    if (fc > MAX_FLAGS) return false;
    for (0..fc) |_| {
        if (pos >= buf.len) return false;
        const fl: usize = buf[pos];
        pos += 1;
        if (fl > MAX_FLAG_LEN or pos + fl > buf.len) return false;
        pos += fl;
    }

    if (pos >= buf.len) return false;
    const dc: usize = buf[pos];
    pos += 1;
    if (dc > MAX_DIALOG) return false;
    for (0..dc) |_| {
        if (pos >= buf.len) return false;
        const dl: usize = buf[pos];
        pos += 1;
        if (dl > MAX_DIALOG_LEN or pos + dl > buf.len) return false;
        pos += dl;
    }

    if (pos + 2 > buf.len) return false;
    const ac: usize = readU16LE(buf, pos);
    pos += 2;
    if (ac > MAX_AUDIO_EVENTS) return false;
    for (0..ac) |_| {
        if (pos + 5 > buf.len) return false;
        const ml: usize = buf[pos + 4];
        pos += 5;
        if (ml > MAX_MML_LEN or pos + ml > buf.len) return false;
        pos += ml;
    }

    for (0..bc) |_| {
        if (pos >= buf.len) return false;
        const nlen: usize = buf[pos];
        pos += 1;
        if (nlen > 50 or pos + nlen >= buf.len) return false;
        pos += nlen;

        const mlen: usize = buf[pos];
        pos += 1;
        if (mlen > 58 or pos + mlen + 13 > buf.len) return false;
        pos += mlen;

        const ex = buf[pos + 7];
        const ey = buf[pos + 8];
        if (ex < 1 or ex > BOARD_W or ey < 1 or ey > BOARD_H) return false;
        const sc: usize = readU16LE(buf, pos + 11);
        pos += 13;
        if (sc == 0 or sc > MAX_STATS) return false;

        if (pos + TILES_PER_BOARD * 2 > buf.len) return false;
        pos += TILES_PER_BOARD * 2;

        for (0..sc) |_| {
            if (pos + 34 > buf.len) return false;
            const sx = buf[pos];
            const sy = buf[pos + 1];
            if (sx < 1 or sx > BOARD_W or sy < 1 or sy > BOARD_H) return false;
            const coff = readU32LE(buf, pos + 19);
            const clen: u32 = readU16LE(buf, pos + 23);
            if (clen > MAX_CODE_BYTES or coff > code_pool_used or clen > code_pool_used - coff) return false;
            const snlen: usize = buf[pos + 33];
            pos += 34;
            if (snlen > 32 or pos + snlen > buf.len) return false;
            pos += snlen;
        }
    }

    return pos == buf.len;
}

export fn zzt_load_state(len_in: u32) i32 {
    if (!loaded or len_in > STATE_CAP) return -@as(i32, ERR_INVALID_STATE);
    const buf = state_buf[0..len_in];
    if (!validateStateBuffer(buf)) return -@as(i32, ERR_INVALID_STATE);

    board_count = readU32LE(buf, 8);
    current_board = readU32LE(buf, 12);
    ammo = clampStatValue(@bitCast(readU32LE(buf, 16)));
    gems = clampStatValue(@bitCast(readU32LE(buf, 20)));
    health = clampStatValue(@bitCast(readU32LE(buf, 24)));
    torches = clampStatValue(@bitCast(readU32LE(buf, 28)));
    torch_cycles = @max(@as(i32, 0), @as(i32, @bitCast(readU32LE(buf, 32))));
    energizer_cycles = @max(@as(i32, 0), @as(i32, @bitCast(readU32LE(buf, 36))));
    score = clampStatValue(@bitCast(readU32LE(buf, 40)));
    const raw_rng = readU32LE(buf, 44);
    rng = if (raw_rng == 0) 1 else raw_rng;
    tick = readU32LE(buf, 48);
    frame_count = readU32LE(buf, 52);
    fuel_used = readU32LE(buf, 56);
    halted = buf[60] != 0;
    last_error = buf[61];
    frame_dirty = true;
    pending_dir = buf[63];

    var pos: usize = 64;
    for (0..7) |i| {
        keys[i] = if (buf[pos + i] != 0) 1 else 0;
    }
    pos += 7;

    const wlen: usize = buf[pos];
    pos += 1;
    world_name_len = sanitizeControlInto(buf[pos .. pos + wlen], &world_name);
    pos += wlen;

    const smlen: usize = buf[pos];
    pos += 1;
    status_message_len = sanitizeControlInto(buf[pos .. pos + smlen], &status_message);
    pos += smlen;

    const fc: usize = buf[pos];
    pos += 1;
    flag_count = 0;
    for (0..fc) |_| {
        const fl: usize = buf[pos];
        pos += 1;
        var tmp: [MAX_FLAG_LEN]u8 = undefined;
        const sl = sanitizeControlInto(buf[pos .. pos + fl], &tmp);
        if (sl > 0) setFlag(tmp[0..sl]);
        pos += fl;
    }

    const dc: usize = buf[pos];
    pos += 1;
    dialog_count = 0;
    for (0..dc) |_| {
        const dl: usize = buf[pos];
        pos += 1;
        const sl = sanitizeControlInto(buf[pos .. pos + dl], &dialog_buf[dialog_count]);
        dialog_lens[dialog_count] = sl;
        dialog_count += 1;
        pos += dl;
    }

    const ac: usize = readU16LE(buf, pos);
    pos += 2;
    audio_count = @intCast(ac);
    for (0..ac) |i| {
        const ev = &audio_ring[i];
        ev.tick = readU32LE(buf, pos);
        pos += 4;
        const ml: usize = buf[pos];
        pos += 1;
        ev.mml_len = @intCast(ml);
        @memcpy(ev.mml[0..ml], buf[pos .. pos + ml]);
        pos += ml;
    }

    for (0..board_count) |b| {
        const bm = &boards_meta[b];
        const nlen: usize = buf[pos];
        pos += 1;
        bm.name_len = sanitizeControlInto(buf[pos .. pos + nlen], &bm.name);
        pos += nlen;
        const mlen: usize = buf[pos];
        pos += 1;
        bm.message_len = sanitizeControlInto(buf[pos .. pos + mlen], &bm.message);
        pos += mlen;
        @memcpy(&bm.exits, buf[pos .. pos + 4]);
        pos += 4;
        bm.max_shots = buf[pos];
        bm.is_dark = if (buf[pos + 1] != 0) 1 else 0;
        bm.restart_when_zapped = if (buf[pos + 2] != 0) 1 else 0;
        bm.enter_x = buf[pos + 3];
        bm.enter_y = buf[pos + 4];
        pos += 5;
        bm.time_limit = readI16LE(buf, pos);
        pos += 2;
        bm.stat_count = readU16LE(buf, pos);
        pos += 2;

        @memcpy(&board_elems[b], buf[pos .. pos + TILES_PER_BOARD]);
        pos += TILES_PER_BOARD;
        @memcpy(&board_colors[b], buf[pos .. pos + TILES_PER_BOARD]);
        pos += TILES_PER_BOARD;

        for (0..bm.stat_count) |s| {
            const st = &stats_arr[b][s];
            st.x = buf[pos];
            st.y = buf[pos + 1];
            pos += 2;
            st.step_x = readI16LE(buf, pos);
            st.step_y = readI16LE(buf, pos + 2);
            st.cycle = readI16LE(buf, pos + 4);
            pos += 6;
            st.p1 = buf[pos];
            st.p2 = buf[pos + 1];
            st.p3 = buf[pos + 2];
            pos += 3;
            st.follower = readI16LE(buf, pos);
            st.leader = readI16LE(buf, pos + 2);
            pos += 4;
            st.under_elem = buf[pos];
            st.under_color = buf[pos + 1];
            pos += 2;
            st.current_instruction = readI16LE(buf, pos);
            pos += 2;
            st.code_off = readU32LE(buf, pos);
            pos += 4;
            st.code_len = readU16LE(buf, pos);
            pos += 2;
            st.bind_index = readI16LE(buf, pos);
            pos += 2;
            st.locked = if (buf[pos] != 0) 1 else 0;
            st.ended = if (buf[pos + 1] != 0) 1 else 0;
            pos += 2;
            st.walk_x = readI16LE(buf, pos);
            st.walk_y = readI16LE(buf, pos + 2);
            pos += 4;
            const snlen: usize = buf[pos];
            pos += 1;
            st.name_len = sanitizeControlInto(buf[pos .. pos + snlen], &st.name);
            for (0..st.name_len) |ni| {
                st.name[ni] = toLower(st.name[ni]);
            }
            pos += snlen;
        }
    }

    return 0;
}

// ---------------- Pointer & Debugger Getters ----------------

export fn zzt_get_rom_ptr() u32 {
    return @intFromPtr(&rom_buf);
}
export fn zzt_get_rom_cap() u32 {
    return MAX_ROM_BYTES;
}
export fn zzt_get_fb_ptr() u32 {
    return @intFromPtr(&fb_rgba);
}
export fn zzt_get_fb_len() u32 {
    return FB_LEN;
}
export fn zzt_get_state_ptr() u32 {
    return @intFromPtr(&state_buf);
}
export fn zzt_get_state_len() u32 {
    return STATE_CAP;
}
export fn zzt_get_screen_chars_ptr() u32 {
    return @intFromPtr(&screen_chars);
}
export fn zzt_get_screen_colors_ptr() u32 {
    return @intFromPtr(&screen_colors);
}
export fn zzt_get_audio_ptr() u32 {
    return @intFromPtr(&audio_ring);
}
export fn zzt_get_audio_count() u32 {
    return audio_count;
}

// World / Board / Player / HUD getters
export fn zzt_get_pc() u32 {
    return current_board;
}
export fn zzt_get_board_count() u32 {
    return board_count;
}
export fn zzt_get_health() i32 {
    return health;
}
export fn zzt_get_ammo() i32 {
    return ammo;
}
export fn zzt_get_gems() i32 {
    return gems;
}
export fn zzt_get_torches() i32 {
    return torches;
}
export fn zzt_get_score() i32 {
    return score;
}
export fn zzt_get_rng() u32 {
    return rng;
}
export fn zzt_get_tick() u32 {
    return tick;
}
export fn zzt_get_frame_count() u32 {
    return frame_count;
}
export fn zzt_get_fuel_used() u32 {
    return fuel_used;
}
export fn zzt_get_halted() u32 {
    return if (halted) 1 else 0;
}
export fn zzt_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}
export fn zzt_get_last_error() u32 {
    return last_error;
}
export fn zzt_get_is_dark() u32 {
    if (!loaded or current_board >= board_count) return 0;
    return boards_meta[current_board].is_dark;
}
export fn zzt_get_player_x() u32 {
    if (!loaded or current_board >= board_count or boards_meta[current_board].stat_count == 0) return 0;
    return stats_arr[current_board][0].x;
}
export fn zzt_get_player_y() u32 {
    if (!loaded or current_board >= board_count or boards_meta[current_board].stat_count == 0) return 0;
    return stats_arr[current_board][0].y;
}
export fn zzt_get_keys_mask() u32 {
    var m: u32 = 0;
    for (0..7) |i| {
        if (keys[i] != 0) m |= (@as(u32, 1) << @intCast(i));
    }
    return m;
}
export fn zzt_get_world_name_ptr() u32 {
    return @intFromPtr(&world_name);
}
export fn zzt_get_world_name_len() u32 {
    return world_name_len;
}
export fn zzt_get_board_name_ptr() u32 {
    if (!loaded or current_board >= board_count) return @intFromPtr(&boards_meta[0].name);
    return @intFromPtr(&boards_meta[current_board].name);
}
export fn zzt_get_board_name_len() u32 {
    if (!loaded or current_board >= board_count) return 0;
    return boards_meta[current_board].name_len;
}
export fn zzt_get_flag_count() u32 {
    return flag_count;
}
export fn zzt_get_flag_ptr(idx: u32) u32 {
    if (idx >= flag_count) return @intFromPtr(&flags_buf[0]);
    return @intFromPtr(&flags_buf[idx]);
}
export fn zzt_get_flag_len(idx: u32) u32 {
    if (idx >= flag_count) return 0;
    return flag_lens[idx];
}
export fn zzt_get_dialog_count() u32 {
    return dialog_count;
}
export fn zzt_get_dialog_ptr(idx: u32) u32 {
    if (idx >= dialog_count) return @intFromPtr(&dialog_buf[0]);
    return @intFromPtr(&dialog_buf[idx]);
}
export fn zzt_get_dialog_len(idx: u32) u32 {
    if (idx >= dialog_count) return 0;
    return dialog_lens[idx];
}

// Contract #4 virtual contiguous memory space:
// For each board b: [b*3000 .. b*3000+1499] = elems, [b*3000+1500 .. b*3000+2999] = colors
export fn zzt_read_byte(addr: u32) u32 {
    if (!loaded or board_count == 0) return 0;
    const board_bytes: u32 = TILES_PER_BOARD * 2;
    const total: u32 = board_count * board_bytes;
    if (addr >= total) return 0;
    const b_idx = addr / board_bytes;
    const within = addr % board_bytes;
    if (within < TILES_PER_BOARD) {
        return board_elems[b_idx][within];
    }
    return board_colors[b_idx][within - TILES_PER_BOARD];
}
