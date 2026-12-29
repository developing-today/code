// Clean-room bounded LowRes NX structured BASIC VM core in Zig 0.16.0 -> wasm32-freestanding.
// Zero imports, zero allocator, static linear memory (8 MiB), plaza_abi_version() == 1.
// Authored 100% clean-room under MIT (repo NOTICE) with zero upstream C/ObjC code.

const std = @import("std");
const math = std.math;

const WIDTH: usize = 160;
const HEIGHT: usize = 128;
const FB_PIXELS: usize = WIDTH * HEIGHT; // 20,480
const FB_RGBA_BYTES: usize = FB_PIXELS * 4; // 81,920
const PALETTE_BYTES: usize = 48;
const STORAGE_BYTES: usize = 4096;
const MAX_ROM_BYTES: usize = 524_288;
const MAX_LINES: usize = 4096;
const MAX_LABELS: usize = 512;
const MAX_GOSUB_DEPTH: usize = 64;
const MAX_LOOP_DEPTH: usize = 32;
const MAX_TOTAL_ARRAY_ELEMS: usize = 16_384;
const MAX_STRING_LEN: u32 = 4096;
const MAX_IDENT_LEN: usize = 256;
const MAX_TOKENS_PER_LINE: usize = 512;
const MAX_AUDIO_EVENTS: usize = 128;
const MAX_VARS: usize = 512;
const MAX_VAR_STR_BYTES: usize = 65_536;
const MAX_ARRAY_STR_BYTES: usize = 131_072;
const MAX_CURSOR_X: i32 = WIDTH / 4; // 40
const MAX_CURSOR_Y: i32 = HEIGHT / 6; // 21
const MAX_WAIT_FRAMES: u32 = 600;
const MAX_EXPR_DEPTH: u32 = 48;

const MAX_STMTS: usize = 8192;
const MAX_INLINE_STMTS: usize = 1024;
const MAX_EXPRS: usize = 32_768;
const MAX_ARG_POOL: usize = 32_768;
const MAX_DIM_DECLS: usize = 1024;
const MAX_ARRAYS: usize = 128;
const MAX_BLOCK_STACK: usize = 256;
const NONE_U16: u16 = 0xFFFF;
const NONE_U32: u32 = 0xFFFFFFFF;

const BTN_UP: u32 = 1;
const BTN_DOWN: u32 = 2;
const BTN_LEFT: u32 = 4;
const BTN_RIGHT: u32 = 8;
const BTN_A: u32 = 16;
const BTN_B: u32 = 32;

const DEFAULT_PALETTE: [48]u8 = .{
    0x0a, 0x0e, 0x1a, // 0
    0x1d, 0x2b, 0x53, // 1
    0x7e, 0x25, 0x53, // 2
    0x00, 0x87, 0x51, // 3
    0xab, 0x52, 0x36, // 4
    0x5f, 0x57, 0x4f, // 5
    0xc2, 0xc3, 0xc7, // 6
    0xff, 0xf1, 0xe8, // 7
    0xff, 0x00, 0x4d, // 8
    0xff, 0xa3, 0x00, // 9
    0xff, 0xec, 0x27, // 10
    0x00, 0xe4, 0x36, // 11
    0x29, 0xad, 0xff, // 12
    0x83, 0x76, 0x9c, // 13
    0xff, 0x77, 0xa8, // 14
    0xff, 0xcc, 0xaa, // 15
};

const FONT_4X6: [64][6]u8 = .{
    .{ 0, 0, 0, 0, 0, 0 }, // 0x20 ' '
    .{ 2, 2, 2, 0, 2, 0 }, // 0x21 '!'
    .{ 5, 5, 0, 0, 0, 0 }, // 0x22 '"'
    .{ 5, 7, 5, 7, 5, 0 }, // 0x23 '#'
    .{ 3, 6, 2, 3, 6, 0 }, // 0x24 '$'
    .{ 5, 1, 2, 4, 5, 0 }, // 0x25 '%'
    .{ 2, 5, 2, 5, 3, 0 }, // 0x26 '&'
    .{ 2, 2, 0, 0, 0, 0 }, // 0x27 '''
    .{ 1, 2, 2, 2, 1, 0 }, // 0x28 '('
    .{ 4, 2, 2, 2, 4, 0 }, // 0x29 ')'
    .{ 0, 5, 2, 5, 0, 0 }, // 0x2a '*'
    .{ 0, 2, 7, 2, 0, 0 }, // 0x2b '+'
    .{ 0, 0, 0, 2, 4, 0 }, // 0x2c ','
    .{ 0, 0, 7, 0, 0, 0 }, // 0x2d '-'
    .{ 0, 0, 0, 0, 2, 0 }, // 0x2e '.'
    .{ 1, 1, 2, 4, 4, 0 }, // 0x2f '/'
    .{ 7, 5, 5, 5, 7, 0 }, // 0x30 '0'
    .{ 2, 6, 2, 2, 7, 0 }, // 0x31 '1'
    .{ 7, 1, 7, 4, 7, 0 }, // 0x32 '2'
    .{ 7, 1, 7, 1, 7, 0 }, // 0x33 '3'
    .{ 5, 5, 7, 1, 1, 0 }, // 0x34 '4'
    .{ 7, 4, 7, 1, 7, 0 }, // 0x35 '5'
    .{ 7, 4, 7, 5, 7, 0 }, // 0x36 '6'
    .{ 7, 1, 1, 2, 2, 0 }, // 0x37 '7'
    .{ 7, 5, 7, 5, 7, 0 }, // 0x38 '8'
    .{ 7, 5, 7, 1, 7, 0 }, // 0x39 '9'
    .{ 0, 2, 0, 2, 0, 0 }, // 0x3a ':'
    .{ 0, 2, 0, 2, 4, 0 }, // 0x3b ';'
    .{ 1, 2, 4, 2, 1, 0 }, // 0x3c '<'
    .{ 0, 7, 0, 7, 0, 0 }, // 0x3d '='
    .{ 4, 2, 1, 2, 4, 0 }, // 0x3e '>'
    .{ 7, 1, 2, 0, 2, 0 }, // 0x3f '?'
    .{ 7, 5, 7, 4, 7, 0 }, // 0x40 '@'
    .{ 2, 5, 7, 5, 5, 0 }, // 0x41 'A'
    .{ 6, 5, 6, 5, 6, 0 }, // 0x42 'B'
    .{ 7, 4, 4, 4, 7, 0 }, // 0x43 'C'
    .{ 6, 5, 5, 5, 6, 0 }, // 0x44 'D'
    .{ 7, 4, 6, 4, 7, 0 }, // 0x45 'E'
    .{ 7, 4, 6, 4, 4, 0 }, // 0x46 'F'
    .{ 7, 4, 5, 5, 7, 0 }, // 0x47 'G'
    .{ 5, 5, 7, 5, 5, 0 }, // 0x48 'H'
    .{ 7, 2, 2, 2, 7, 0 }, // 0x49 'I'
    .{ 1, 1, 1, 5, 7, 0 }, // 0x4a 'J'
    .{ 5, 5, 6, 5, 5, 0 }, // 0x4b 'K'
    .{ 4, 4, 4, 4, 7, 0 }, // 0x4c 'L'
    .{ 5, 7, 7, 5, 5, 0 }, // 0x4d 'M'
    .{ 7, 5, 5, 5, 5, 0 }, // 0x4e 'N'
    .{ 7, 5, 5, 5, 7, 0 }, // 0x4f 'O'
    .{ 7, 5, 7, 4, 4, 0 }, // 0x50 'P'
    .{ 7, 5, 5, 7, 1, 0 }, // 0x51 'Q'
    .{ 6, 5, 6, 5, 5, 0 }, // 0x52 'R'
    .{ 7, 4, 7, 1, 7, 0 }, // 0x53 'S'
    .{ 7, 2, 2, 2, 2, 0 }, // 0x54 'T'
    .{ 5, 5, 5, 5, 7, 0 }, // 0x55 'U'
    .{ 5, 5, 5, 5, 2, 0 }, // 0x56 'V'
    .{ 5, 5, 7, 7, 5, 0 }, // 0x57 'W'
    .{ 5, 5, 2, 5, 5, 0 }, // 0x58 'X'
    .{ 5, 5, 2, 2, 2, 0 }, // 0x59 'Y'
    .{ 7, 1, 2, 4, 7, 0 }, // 0x5a 'Z'
    .{ 6, 4, 4, 4, 6, 0 }, // 0x5b '['
    .{ 4, 4, 2, 1, 1, 0 }, // 0x5c '\'
    .{ 3, 1, 1, 1, 3, 0 }, // 0x5d ']'
    .{ 2, 5, 0, 0, 0, 0 }, // 0x5e '^'
    .{ 0, 0, 0, 0, 7, 0 }, // 0x5f '_'
};

const ErrCode = enum(u32) {
    none = 0,
    invalid_input = 1,
    empty_cartridge = 2,
    oversized_cartridge = 3,
    binary_or_null = 4,
    invalid_utf8 = 5,
    too_many_lines = 6,
    too_many_labels = 7,
    empty_program = 8,
    missing_label = 9,
    forbidden_command = 10,
    syntax_error = 11,
    value_error = 12,
    memory_limit = 13,
    fuel_exhausted = 14,
    stack_overflow = 15,
    stack_underflow = 16,
    division_by_zero = 17,
    math_error = 18,
    index_error = 19,
    type_error = 20,
    undefined_symbol = 21,
    next_mismatch = 22,
    runtime_error = 23,
    halted = 24,
    invalid_payload = 25,
};

const VmError = error{
    InvalidInput,
    EmptyCartridge,
    OversizedCartridge,
    BinaryOrNull,
    InvalidUtf8,
    TooManyLines,
    TooManyLabels,
    EmptyProgram,
    MissingLabel,
    ForbiddenCommand,
    SyntaxError,
    ValueError,
    MemoryLimit,
    FuelExhausted,
    StackOverflow,
    StackUnderflow,
    DivisionByZero,
    MathError,
    IndexError,
    TypeError,
    UndefinedSymbol,
    NextMismatch,
    RuntimeError,
    InvalidPayload,
};

fn errToCode(err: VmError) u32 {
    return @intFromEnum(switch (err) {
        error.InvalidInput => ErrCode.invalid_input,
        error.EmptyCartridge => ErrCode.empty_cartridge,
        error.OversizedCartridge => ErrCode.oversized_cartridge,
        error.BinaryOrNull => ErrCode.binary_or_null,
        error.InvalidUtf8 => ErrCode.invalid_utf8,
        error.TooManyLines => ErrCode.too_many_lines,
        error.TooManyLabels => ErrCode.too_many_labels,
        error.EmptyProgram => ErrCode.empty_program,
        error.MissingLabel => ErrCode.missing_label,
        error.ForbiddenCommand => ErrCode.forbidden_command,
        error.SyntaxError => ErrCode.syntax_error,
        error.ValueError => ErrCode.value_error,
        error.MemoryLimit => ErrCode.memory_limit,
        error.FuelExhausted => ErrCode.fuel_exhausted,
        error.StackOverflow => ErrCode.stack_overflow,
        error.StackUnderflow => ErrCode.stack_underflow,
        error.DivisionByZero => ErrCode.division_by_zero,
        error.MathError => ErrCode.math_error,
        error.IndexError => ErrCode.index_error,
        error.TypeError => ErrCode.type_error,
        error.UndefinedSymbol => ErrCode.undefined_symbol,
        error.NextMismatch => ErrCode.next_mismatch,
        error.RuntimeError => ErrCode.runtime_error,
        error.InvalidPayload => ErrCode.invalid_payload,
    });
}

// ---------- IR Types ----------

const TokKind = enum(u8) {
    id,
    num,
    str,
    op,
    punct,
};

const Token = struct {
    kind: TokKind = .id,
    str_off: u32 = 0,
    str_len: u16 = 0,
    utf16_len: u16 = 0,
    num_val: f64 = 0,
};

const BuiltinId = enum(u8) {
    none = 0,
    joy,
    up,
    down,
    left,
    right,
    button,
    button_tap,
    peek,
    abs,
    int_fn,
    sgn,
    sqr,
    sin,
    cos,
    tan,
    min_fn,
    max_fn,
    len_fn,
    mid_s,
    left_s,
    right_s,
    str_s,
    val_fn,
    asc_fn,
    chr_s,
    timer_fn,
    rnd_fn,
};

const ExprKind = enum(u8) {
    lit_num,
    lit_str,
    const_timer,
    var_ref,
    unary_neg,
    unary_pos,
    unary_not,
    bin_add,
    bin_sub,
    bin_mul,
    bin_div,
    bin_idiv,
    bin_mod,
    bin_pow,
    bin_eq,
    bin_neq,
    bin_lt,
    bin_lte,
    bin_gt,
    bin_gte,
    bin_and,
    bin_or,
    bin_xor,
    call,
};

const Expr = struct {
    kind: ExprKind = .lit_num,
    builtin: BuiltinId = .none,
    arg_count: u16 = 0,
    a: u16 = 0, // left expr / unary arg / arg_start
    b: u16 = 0, // right expr
    str_off: u32 = 0,
    str_len: u16 = 0,
    utf16_len: u16 = 0,
    hash: u32 = 0,
    num: f64 = 0,
};

const StmtOp = enum(u8) {
    cls,
    pal,
    ink,
    plot,
    line,
    box,
    boxf,
    text,
    locate,
    print,
    poke,
    play,
    wait_vbl,
    end_stmt,
    goto_stmt,
    gosub_stmt,
    return_stmt,
    dim_stmt,
    assign_stmt,
    if_inline,
    if_block,
    elseif_stmt,
    else_stmt,
    endif_stmt,
    for_stmt,
    next_stmt,
    while_stmt,
    wend_stmt,
    do_stmt,
    loop_stmt,
    exit_stmt,
};

const LoopMod = enum(u8) {
    plain = 0,
    while_mod = 1,
    until_mod = 2,
};

const ExitTarget = enum(u8) {
    for_t = 0,
    while_t = 1,
    do_t = 2,
};

const Stmt = struct {
    op: StmtOp = .end_stmt,
    flags: u8 = 0, // LoopMod / ExitTarget / has_indices (1)
    arg_start: u16 = 0,
    arg_count: u16 = 0,
    expr0: u16 = NONE_U16, // cond / assign rhs / for start
    expr1: u16 = NONE_U16, // for stop / inline then_idx
    expr2: u16 = NONE_U16, // for step / inline else_idx
    str_off: u32 = 0, // var name / label name
    str_len: u16 = 0,
    hash: u32 = 0,
    jump0: u32 = NONE_U32, // target_pc / falseJump / endIdx / startIdx / wait frames
    jump1: u32 = NONE_U32, // endJump
};

const DimDecl = struct {
    name_off: u32 = 0,
    name_len: u16 = 0,
    ndims: u8 = 1,
    is_str: bool = false,
    name_hash: u32 = 0,
    dim0_expr: u16 = NONE_U16,
    dim1_expr: u16 = NONE_U16,
};

const Label = struct {
    name_off: u32 = 0,
    name_len: u16 = 0,
    hash: u32 = 0,
    stmt_idx: u32 = 0,
};

const BlockKind = enum(u8) { if_b, while_b, do_b, for_b };

const BlockEntry = struct {
    kind: BlockKind = .if_b,
    start_idx: u32 = 0,
    else_idx: u32 = NONE_U32,
    branch_start: u16 = 0,
    branch_count: u16 = 0,
};

// ---------- Runtime Value & Storage Types ----------

const StrRef = struct {
    off: u32 = 0,
    len: u16 = 0,
    utf16_len: u16 = 0,
};

const ValTag = enum(u8) { num = 0, str = 1 };

const Value = struct {
    tag: ValTag = .num,
    num: f64 = 0,
    str_ptr: [*]const u8 = undefined,
    str_len: u32 = 0,
    utf16_len: u32 = 0,

    fn fromNum(v: f64) Value {
        return .{ .tag = .num, .num = v };
    }
    fn fromSlice(s: []const u8, u16_len: u32) Value {
        return .{ .tag = .str, .str_ptr = s.ptr, .str_len = @intCast(s.len), .utf16_len = u16_len };
    }
    fn slice(self: Value) []const u8 {
        return self.str_ptr[0..self.str_len];
    }
};

const VarSlot = struct {
    name_off: u32 = 0,
    name_len: u16 = 0,
    tag: ValTag = .num,
    hash: u32 = 0,
    num: f64 = 0,
    str: StrRef = .{},
};

const ArrayMeta = struct {
    name_off: u32 = 0,
    name_len: u16 = 0,
    ndims: u8 = 1,
    is_str: bool = false,
    hash: u32 = 0,
    dim0: u32 = 0,
    dim1: u32 = 0,
    total_elems: u32 = 0,
    data_off: u32 = 0, // offset in arr_num_pool or arr_str_elems
    str_bytes: u32 = 0,
};

const ForFrame = struct {
    var_name: [MAX_IDENT_LEN]u8 = undefined,
    var_name_len: u16 = 0,
    var_hash: u32 = 0,
    stop: f64 = 0,
    step: f64 = 1,
    start_idx: u32 = 0,
    end_idx: u32 = 0,
};

const LoopFrame = struct {
    start_idx: u32 = 0,
    end_idx: u32 = 0,
};

const AudioEvent = extern struct {
    voice: i32 = 0,
    pitch: i32 = 0,
    frame: u32 = 0,
    flags: u32 = 1, // bit 0 = muted
};

// ---------- Static Buffers (~3.9 MiB total, inside 8 MiB linear memory) ----------

var rom_buf: [MAX_ROM_BYTES]u8 = undefined;
var rom_len: usize = 0;

var fb_idx: [FB_PIXELS]u8 = [_]u8{0} ** FB_PIXELS;
var fb_rgba: [FB_RGBA_BYTES]u8 = [_]u8{0} ** FB_RGBA_BYTES;
var palette: [PALETTE_BYTES]u8 = DEFAULT_PALETTE;
var storage: [STORAGE_BYTES]u8 = [_]u8{0} ** STORAGE_BYTES;
var audio_events: [MAX_AUDIO_EVENTS]AudioEvent = undefined;
var audio_count: u32 = 0;

var src_str_pool: [524_288]u8 = undefined;
var src_str_pos: usize = 0;

var stmts: [MAX_STMTS]Stmt = undefined;
var stmt_count: u32 = 0;
var inline_stmts: [MAX_INLINE_STMTS]Stmt = undefined;
var inline_stmt_count: u16 = 0;
var exprs: [MAX_EXPRS]Expr = undefined;
var expr_count: u16 = 0;
var arg_pool: [MAX_ARG_POOL]u16 = undefined;
var arg_pos: u16 = 0;
var dim_decls: [MAX_DIM_DECLS]DimDecl = undefined;
var dim_decl_count: u16 = 0;
var labels: [MAX_LABELS]Label = undefined;
var label_count: u16 = 0;

var tokens_buf: [MAX_TOKENS_PER_LINE + 4]Token = undefined;
var block_stack: [MAX_BLOCK_STACK]BlockEntry = undefined;
var if_branch_pool: [2048]u32 = undefined;

var vars: [MAX_VARS]VarSlot = undefined;
var var_count: u32 = 0;
var var_name_pool: [131_072]u8 = undefined;
var var_name_pos: usize = 0;
var var_str_pool: [131_072]u8 = undefined;
var var_str_pos: usize = 0;
var total_var_str_bytes: usize = 0;

var arrays: [MAX_ARRAYS]ArrayMeta = undefined;
var array_count: u32 = 0;
var arr_name_pool: [32_768]u8 = undefined;
var arr_name_pos: usize = 0;
var arr_num_pool: [32_768]f64 = undefined;
var arr_num_pos: usize = 0;
var arr_str_elems: [32_768]StrRef = undefined;
var arr_str_elem_pos: usize = 0;
var arr_str_pool: [262_144]u8 = undefined;
var arr_str_pos: usize = 0;
var total_array_elems: usize = 0;
var total_array_str_bytes: usize = 0;

var temp_str_arena: [131_072]u8 = undefined;
var temp_str_pos: usize = 0;

var gosub_stack: [MAX_GOSUB_DEPTH]u32 = undefined;
var gosub_depth: u32 = 0;
var for_stack: [MAX_LOOP_DEPTH]ForFrame = undefined;
var for_depth: u32 = 0;
var while_stack: [MAX_LOOP_DEPTH]LoopFrame = undefined;
var while_depth: u32 = 0;
var do_stack: [MAX_LOOP_DEPTH]LoopFrame = undefined;
var do_depth: u32 = 0;

var state_buf: [524_288]u8 = undefined;
var state_len: u32 = 0;

// Scalar VM registers
var loaded: bool = false;
var ink: u8 = 7;
var cursor_x: i32 = 0;
var cursor_y: i32 = 0;
var pc: u32 = 0;
var joy_mask: u32 = 0;
var prev_joy_mask: u32 = 0;
var frame_count: u32 = 0;
var wait_frames: u32 = 0;
var fuel_used: u32 = 0;
var max_fuel: u32 = 250_000;
var halted: bool = false;
var frame_dirty: bool = true;
var rgba_dirty: bool = true;
var last_error: u32 = 0;
var rng_state: u32 = 0x243f6a88;

// ---------- Hashing & UTF-8 / UTF-16 Helpers ----------

fn fnv1a(bytes: []const u8) u32 {
    var h: u32 = 0x811c9dc5;
    for (bytes) |b| {
        h ^= b;
        h *%= 0x01000193;
    }
    return h;
}

fn utf16Len(utf8: []const u8) u32 {
    var n: u32 = 0;
    for (utf8) |b| {
        if ((b & 0xC0) != 0x80) {
            if ((b & 0xF8) == 0xF0) {
                n += 2;
            } else {
                n += 1;
            }
        }
    }
    return n;
}

const Utf16Iter = struct {
    bytes: []const u8,
    pos: usize = 0,
    pending_low: u16 = 0,

    fn next(self: *Utf16Iter) ?u16 {
        if (self.pending_low != 0) {
            const lo = self.pending_low;
            self.pending_low = 0;
            return lo;
        }
        if (self.pos >= self.bytes.len) return null;
        const b0 = self.bytes[self.pos];
        if (b0 < 0x80) {
            self.pos += 1;
            return b0;
        } else if ((b0 & 0xE0) == 0xC0 and self.pos + 1 < self.bytes.len) {
            const cp: u21 = (@as(u21, b0 & 0x1F) << 6) | @as(u21, self.bytes[self.pos + 1] & 0x3F);
            self.pos += 2;
            return @intCast(cp);
        } else if ((b0 & 0xF0) == 0xE0 and self.pos + 2 < self.bytes.len) {
            const cp: u21 = (@as(u21, b0 & 0x0F) << 12) |
                (@as(u21, self.bytes[self.pos + 1] & 0x3F) << 6) |
                @as(u21, self.bytes[self.pos + 2] & 0x3F);
            self.pos += 3;
            return @intCast(cp);
        } else if ((b0 & 0xF8) == 0xF0 and self.pos + 3 < self.bytes.len) {
            const cp: u21 = (@as(u21, b0 & 0x07) << 18) |
                (@as(u21, self.bytes[self.pos + 1] & 0x3F) << 12) |
                (@as(u21, self.bytes[self.pos + 2] & 0x3F) << 6) |
                @as(u21, self.bytes[self.pos + 3] & 0x3F);
            self.pos += 4;
            const adj = cp - 0x10000;
            self.pending_low = @intCast(0xDC00 | (adj & 0x3FF));
            return @intCast(0xD800 | (adj >> 10));
        }
        self.pos += 1;
        return b0;
    }
};

fn cmpUtf16(a: []const u8, b: []const u8) i32 {
    const min_len = @min(a.len, b.len);
    var i: usize = 0;
    while (i + 8 <= min_len) {
        const wa: u64 = @bitCast(a[i..][0..8].*);
        const wb: u64 = @bitCast(b[i..][0..8].*);
        if (wa != wb) break;
        i += 8;
    }
    while (i < min_len and a[i] == b[i]) {
        i += 1;
    }
    if (i == a.len and i == b.len) return 0;
    if (i > 0 and (a[i - 1] & 0x80) != 0) {
        while (i > 0 and (a[i - 1] & 0xC0) == 0x80) {
            i -= 1;
        }
        if (i > 0 and (a[i - 1] & 0x80) != 0) {
            i -= 1;
        }
    }
    var ia = Utf16Iter{ .bytes = a[i..] };
    var ib = Utf16Iter{ .bytes = b[i..] };
    while (true) {
        const ca = ia.next();
        const cb = ib.next();
        if (ca == null and cb == null) return 0;
        if (ca == null) return -1;
        if (cb == null) return 1;
        if (ca.? < cb.?) return -1;
        if (ca.? > cb.?) return 1;
    }
}

fn sliceByUtf16(bytes: []const u8, start_u16: u32, end_u16: u32) struct { slice: []const u8, u16_len: u32 } {
    if (start_u16 >= end_u16) return .{ .slice = bytes[0..0], .u16_len = 0 };
    var idx: usize = 0;
    var u16_pos: u32 = 0;
    var byte_start: usize = bytes.len;
    var byte_end: usize = bytes.len;
    var count: u32 = 0;
    while (idx < bytes.len) {
        if (u16_pos >= start_u16 and byte_start == bytes.len) {
            byte_start = idx;
        }
        if (u16_pos >= end_u16) {
            byte_end = idx;
            break;
        }
        const b0 = bytes[idx];
        const seq_len: usize = if (b0 < 0x80) 1 else if ((b0 & 0xE0) == 0xC0) 2 else if ((b0 & 0xF0) == 0xE0) 3 else 4;
        const u16_w: u32 = if (seq_len == 4) 2 else 1;
        if (u16_pos >= start_u16) count += u16_w;
        u16_pos += u16_w;
        idx += if (idx + seq_len <= bytes.len) seq_len else (bytes.len - idx);
    }
    if (byte_start > byte_end) byte_start = byte_end;
    return .{ .slice = bytes[byte_start..byte_end], .u16_len = count };
}

fn decodeCodepoint(bytes: []const u8, pos: usize) struct { cp: u21, len: usize } {
    const b0 = bytes[pos];
    if (b0 < 0x80) return .{ .cp = b0, .len = 1 };
    if ((b0 & 0xE0) == 0xC0 and pos + 1 < bytes.len) {
        return .{
            .cp = (@as(u21, b0 & 0x1F) << 6) | @as(u21, bytes[pos + 1] & 0x3F),
            .len = 2,
        };
    }
    if ((b0 & 0xF0) == 0xE0 and pos + 2 < bytes.len) {
        return .{
            .cp = (@as(u21, b0 & 0x0F) << 12) | (@as(u21, bytes[pos + 1] & 0x3F) << 6) | @as(u21, bytes[pos + 2] & 0x3F),
            .len = 3,
        };
    }
    if ((b0 & 0xF8) == 0xF0 and pos + 3 < bytes.len) {
        return .{
            .cp = (@as(u21, b0 & 0x07) << 18) | (@as(u21, bytes[pos + 1] & 0x3F) << 12) | (@as(u21, bytes[pos + 2] & 0x3F) << 6) | @as(u21, bytes[pos + 3] & 0x3F),
            .len = 4,
        };
    }
    return .{ .cp = b0, .len = 1 };
}

fn isJsWhitespace(cp: u21) bool {
    return switch (cp) {
        0x0009, 0x000A, 0x000B, 0x000C, 0x000D, 0x0020,
        0x00A0, 0x1680,
        0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005,
        0x2006, 0x2007, 0x2008, 0x2009, 0x200A,
        0x2028, 0x2029, 0x202F, 0x205F, 0x3000, 0xFEFF => true,
        else => false,
    };
}

fn trimJsWhitespace(s: []const u8) []const u8 {
    var start: usize = 0;
    while (start < s.len) {
        const d = decodeCodepoint(s, start);
        if (!isJsWhitespace(d.cp)) break;
        start += d.len;
    }
    var end: usize = s.len;
    while (end > start) {
        // Walk back to UTF-8 lead byte.
        var prev = end - 1;
        while (prev > start and (s[prev] & 0xC0) == 0x80) prev -= 1;
        const d = decodeCodepoint(s, prev);
        if (!isJsWhitespace(d.cp)) break;
        end = prev;
    }
    return s[start..end];
}

fn parseJsNumber(raw: []const u8) f64 {
    const s = trimJsWhitespace(raw);
    if (s.len == 0) return 0.0;

    var idx: usize = 0;
    var neg = false;
    if (s[idx] == '+') {
        idx += 1;
    } else if (s[idx] == '-') {
        neg = true;
        idx += 1;
    }
    if (idx >= s.len) return math.nan(f64);
    const body = s[idx..];
    if (std.mem.eql(u8, body, "Infinity")) {
        return if (neg) -math.inf(f64) else math.inf(f64);
    }
    // Validate strict JS decimal syntax: digits[.digits][e[+-]digits] or .digits[e[+-]digits]
    var p: usize = 0;
    var has_digits = false;
    while (p < body.len and body[p] >= '0' and body[p] <= '9') : (p += 1) has_digits = true;
    if (p < body.len and body[p] == '.') {
        p += 1;
        while (p < body.len and body[p] >= '0' and body[p] <= '9') : (p += 1) has_digits = true;
    }
    if (!has_digits) return math.nan(f64);
    if (p < body.len and (body[p] == 'e' or body[p] == 'E')) {
        p += 1;
        if (p < body.len and (body[p] == '+' or body[p] == '-')) p += 1;
        var has_exp = false;
        while (p < body.len and body[p] >= '0' and body[p] <= '9') : (p += 1) has_exp = true;
        if (!has_exp) return math.nan(f64);
    }
    if (p != body.len) return math.nan(f64);
    const val = std.fmt.parseFloat(f64, s) catch return math.nan(f64);
    return val;
}

fn allocTempStr(len: usize) VmError![]u8 {
    if (temp_str_pos + len > temp_str_arena.len) return error.MemoryLimit;
    const out = temp_str_arena[temp_str_pos .. temp_str_pos + len];
    temp_str_pos += len;
    return out;
}

fn formatNumberTemp(v: f64) VmError!Value {
    if (math.isNan(v)) {
        const b = try allocTempStr(3);
        @memcpy(b, "NaN");
        return Value.fromSlice(b, 3);
    }
    if (math.isInf(v)) {
        if (v < 0) {
            const b = try allocTempStr(9);
            @memcpy(b, "-Infinity");
            return Value.fromSlice(b, 9);
        } else {
            const b = try allocTempStr(8);
            @memcpy(b, "Infinity");
            return Value.fromSlice(b, 8);
        }
    }
    if (v == 0.0) {
        const b = try allocTempStr(1);
        b[0] = '0';
        return Value.fromSlice(b, 1);
    }
    var buf: [64]u8 = undefined;
    if (@abs(v) < 1e15 and v == @trunc(v)) {
        const iv: i64 = @intFromFloat(v);
        const s = std.fmt.bufPrint(&buf, "{d}", .{iv}) catch return error.RuntimeError;
        const b = try allocTempStr(s.len);
        @memcpy(b, s);
        return Value.fromSlice(b, @intCast(s.len));
    }
    const s = std.fmt.bufPrint(&buf, "{d}", .{v}) catch return error.RuntimeError;
    const b = try allocTempStr(s.len);
    @memcpy(b, s);
    return Value.fromSlice(b, @intCast(s.len));
}

fn toStrValue(v: Value) VmError!Value {
    if (v.tag == .str) return v;
    return formatNumberTemp(v.num);
}

// ---------- Parser Helpers ----------

fn allocSrcStr(bytes: []const u8) VmError!u32 {
    if (src_str_pos + bytes.len > src_str_pool.len) return error.MemoryLimit;
    const off: u32 = @intCast(src_str_pos);
    @memcpy(src_str_pool[src_str_pos .. src_str_pos + bytes.len], bytes);
    src_str_pos += bytes.len;
    return off;
}

fn srcSlice(off: u32, len: u16) []const u8 {
    return src_str_pool[off .. off + len];
}

fn isForbidden(name: []const u8) bool {
    const list = [_][]const u8{
        "SYSTEM", "SHELL", "OPEN", "CLOSE", "LOAD", "SAVE", "CHAIN",
        "EXEC",   "FILES", "KILL", "MKDIR", "CHDIR", "EVAL", "IMPORT",
    };
    for (list) |f| {
        if (std.mem.eql(u8, name, f)) return true;
    }
    return false;
}

fn lookupBuiltin(name: []const u8) BuiltinId {
    if (std.mem.eql(u8, name, "JOY")) return .joy;
    if (std.mem.eql(u8, name, "UP")) return .up;
    if (std.mem.eql(u8, name, "DOWN")) return .down;
    if (std.mem.eql(u8, name, "LEFT")) return .left;
    if (std.mem.eql(u8, name, "RIGHT")) return .right;
    if (std.mem.eql(u8, name, "BUTTON")) return .button;
    if (std.mem.eql(u8, name, "BUTTON TAP") or std.mem.eql(u8, name, "BUTTONTAP")) return .button_tap;
    if (std.mem.eql(u8, name, "PEEK")) return .peek;
    if (std.mem.eql(u8, name, "ABS")) return .abs;
    if (std.mem.eql(u8, name, "INT")) return .int_fn;
    if (std.mem.eql(u8, name, "SGN")) return .sgn;
    if (std.mem.eql(u8, name, "SQR")) return .sqr;
    if (std.mem.eql(u8, name, "SIN")) return .sin;
    if (std.mem.eql(u8, name, "COS")) return .cos;
    if (std.mem.eql(u8, name, "TAN")) return .tan;
    if (std.mem.eql(u8, name, "MIN")) return .min_fn;
    if (std.mem.eql(u8, name, "MAX")) return .max_fn;
    if (std.mem.eql(u8, name, "LEN")) return .len_fn;
    if (std.mem.eql(u8, name, "MID$")) return .mid_s;
    if (std.mem.eql(u8, name, "LEFT$")) return .left_s;
    if (std.mem.eql(u8, name, "RIGHT$")) return .right_s;
    if (std.mem.eql(u8, name, "STR$")) return .str_s;
    if (std.mem.eql(u8, name, "VAL")) return .val_fn;
    if (std.mem.eql(u8, name, "ASC")) return .asc_fn;
    if (std.mem.eql(u8, name, "CHR$")) return .chr_s;
    if (std.mem.eql(u8, name, "TIMER")) return .timer_fn;
    if (std.mem.eql(u8, name, "RND")) return .rnd_fn;
    return .none;
}

fn isHexDigit(c: u8) bool {
    return (c >= '0' and c <= '9') or (c >= 'a' and c <= 'f') or (c >= 'A' and c <= 'F');
}

fn hexDigitVal(c: u8) u8 {
    if (c >= '0' and c <= '9') return c - '0';
    if (c >= 'a' and c <= 'f') return c - 'a' + 10;
    return c - 'A' + 10;
}

fn tokenizeLine(raw_line: []const u8) VmError!usize {
    var count: usize = 0;
    var i: usize = 0;
    const n = raw_line.len;

    while (i < n) {
        if (count > MAX_TOKENS_PER_LINE) return error.SyntaxError;
        const ch = raw_line[i];
        if (ch == ' ' or ch == '\t') {
            i += 1;
            continue;
        }
        if (ch == '\'') break;

        // String literal
        if (ch == '"') {
            i += 1;
            const start_pool = src_str_pos;
            var u16_count: u32 = 0;
            var closed = false;
            while (i < n) {
                if (raw_line[i] == '"') {
                    if (i + 1 < n and raw_line[i + 1] == '"') {
                        if (src_str_pos >= src_str_pool.len) return error.MemoryLimit;
                        src_str_pool[src_str_pos] = '"';
                        src_str_pos += 1;
                        u16_count += 1;
                        if (u16_count > MAX_STRING_LEN) return error.MemoryLimit;
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                const d = decodeCodepoint(raw_line, i);
                if (src_str_pos + d.len > src_str_pool.len) return error.MemoryLimit;
                @memcpy(src_str_pool[src_str_pos .. src_str_pos + d.len], raw_line[i .. i + d.len]);
                src_str_pos += d.len;
                u16_count += if (d.len == 4) 2 else 1;
                if (u16_count > MAX_STRING_LEN) return error.MemoryLimit;
                i += d.len;
            }
            if (!closed) return error.SyntaxError;
            const slen = src_str_pos - start_pool;
            tokens_buf[count] = .{
                .kind = .str,
                .str_off = @intCast(start_pool),
                .str_len = @intCast(slen),
                .utf16_len = @intCast(u16_count),
            };
            count += 1;
            continue;
        }

        // Hex literal &H
        if (ch == '&' and i + 1 < n and (raw_line[i + 1] == 'H' or raw_line[i + 1] == 'h')) {
            i += 2;
            const start = i;
            var val: f64 = 0.0;
            while (i < n and isHexDigit(raw_line[i])) : (i += 1) {
                val = val * 16.0 + @as(f64, @floatFromInt(hexDigitVal(raw_line[i])));
            }
            if (i == start or !math.isFinite(val)) return error.SyntaxError;
            const off = try allocSrcStr(raw_line[start..i]);
            tokens_buf[count] = .{
                .kind = .num,
                .str_off = off,
                .str_len = @intCast(i - start),
                .num_val = val,
            };
            count += 1;
            continue;
        }

        // Number literal
        if ((ch >= '0' and ch <= '9') or (ch == '.' and i + 1 < n and raw_line[i + 1] >= '0' and raw_line[i + 1] <= '9')) {
            const start = i;
            while (i < n and raw_line[i] >= '0' and raw_line[i] <= '9') : (i += 1) {}
            if (i < n and raw_line[i] == '.') {
                i += 1;
                while (i < n and raw_line[i] >= '0' and raw_line[i] <= '9') : (i += 1) {}
            }
            const num = std.fmt.parseFloat(f64, raw_line[start..i]) catch return error.SyntaxError;
            if (!math.isFinite(num)) return error.SyntaxError;
            const off = try allocSrcStr(raw_line[start..i]);
            tokens_buf[count] = .{
                .kind = .num,
                .str_off = off,
                .str_len = @intCast(i - start),
                .num_val = num,
            };
            count += 1;
            continue;
        }

        // Identifier / keyword (optional trailing $)
        if ((ch >= 'a' and ch <= 'z') or (ch >= 'A' and ch <= 'Z') or ch == '_') {
            const start = i;
            while (i < n) {
                const c = raw_line[i];
                if (!((c >= 'a' and c <= 'z') or (c >= 'A' and c <= 'Z') or (c >= '0' and c <= '9') or c == '_')) break;
                i += 1;
                if (i - start > MAX_IDENT_LEN) return error.SyntaxError;
            }
            if (i < n and raw_line[i] == '$') {
                i += 1;
                if (i - start > MAX_IDENT_LEN) return error.SyntaxError;
            }
            const len = i - start;
            if (src_str_pos + len > src_str_pool.len) return error.MemoryLimit;
            const off: u32 = @intCast(src_str_pos);
            for (raw_line[start..i]) |c| {
                src_str_pool[src_str_pos] = if (c >= 'a' and c <= 'z') c - 32 else c;
                src_str_pos += 1;
            }
            const up = src_str_pool[off .. off + len];
            if (std.mem.eql(u8, up, "REM")) break;
            tokens_buf[count] = .{
                .kind = .id,
                .str_off = off,
                .str_len = @intCast(len),
            };
            count += 1;
            continue;
        }

        // Two-char comparison operators
        if (i + 1 < n) {
            const c2 = raw_line[i + 1];
            if ((ch == '<' and c2 == '>') or (ch == '<' and c2 == '=') or (ch == '>' and c2 == '=')) {
                const off = try allocSrcStr(raw_line[i .. i + 2]);
                tokens_buf[count] = .{ .kind = .op, .str_off = off, .str_len = 2 };
                count += 1;
                i += 2;
                continue;
            }
        }

        if (ch == '+' or ch == '-' or ch == '*' or ch == '/' or ch == '\\' or ch == '^' or ch == '=' or ch == '<' or ch == '>') {
            const off = try allocSrcStr(raw_line[i .. i + 1]);
            tokens_buf[count] = .{ .kind = .op, .str_off = off, .str_len = 1 };
            count += 1;
            i += 1;
            continue;
        }

        if (ch == '(' or ch == ')' or ch == ',' or ch == ':' or ch == ';') {
            const off = try allocSrcStr(raw_line[i .. i + 1]);
            tokens_buf[count] = .{ .kind = .punct, .str_off = off, .str_len = 1 };
            count += 1;
            i += 1;
            continue;
        }

        return error.SyntaxError;
    }

    return count;
}

fn tokText(t: Token) []const u8 {
    return srcSlice(t.str_off, t.str_len);
}

fn tokIsId(t: Token, s: []const u8) bool {
    return t.kind == .id and std.mem.eql(u8, tokText(t), s);
}

fn tokIsOp(t: Token, s: []const u8) bool {
    return t.kind == .op and std.mem.eql(u8, tokText(t), s);
}

fn tokIsPunct(t: Token, ch: u8) bool {
    return t.kind == .punct and t.str_len == 1 and src_str_pool[t.str_off] == ch;
}

// ---------- Expression Parser ----------

fn allocExpr(e: Expr) VmError!u16 {
    if (expr_count >= MAX_EXPRS) return error.MemoryLimit;
    const idx = expr_count;
    exprs[idx] = e;
    expr_count += 1;
    return idx;
}

const ExprParser = struct {
    toks: []const Token,
    pos: usize,

    fn peek(self: *ExprParser) ?Token {
        if (self.pos < self.toks.len) return self.toks[self.pos];
        return null;
    }

    fn consume(self: *ExprParser) ?Token {
        if (self.pos < self.toks.len) {
            const t = self.toks[self.pos];
            self.pos += 1;
            return t;
        }
        return null;
    }

    fn parseOr(self: *ExprParser, depth: u32) VmError!u16 {
        if (depth > MAX_EXPR_DEPTH) return error.SyntaxError;
        var l = try self.parseAnd(depth + 1);
        while (self.peek()) |t| {
            if (tokIsId(t, "OR")) {
                self.pos += 1;
                const r = try self.parseAnd(depth + 1);
                l = try allocExpr(.{ .kind = .bin_or, .a = l, .b = r });
            } else if (tokIsId(t, "XOR")) {
                self.pos += 1;
                const r = try self.parseAnd(depth + 1);
                l = try allocExpr(.{ .kind = .bin_xor, .a = l, .b = r });
            } else break;
        }
        return l;
    }

    fn parseAnd(self: *ExprParser, depth: u32) VmError!u16 {
        var l = try self.parseNot(depth + 1);
        while (self.peek()) |t| {
            if (tokIsId(t, "AND")) {
                self.pos += 1;
                const r = try self.parseNot(depth + 1);
                l = try allocExpr(.{ .kind = .bin_and, .a = l, .b = r });
            } else break;
        }
        return l;
    }

    fn parseNot(self: *ExprParser, depth: u32) VmError!u16 {
        if (self.peek()) |t| {
            if (tokIsId(t, "NOT")) {
                self.pos += 1;
                const arg = try self.parseNot(depth + 1);
                return allocExpr(.{ .kind = .unary_not, .a = arg });
            }
        }
        return self.parseCmp(depth + 1);
    }

    fn parseCmp(self: *ExprParser, depth: u32) VmError!u16 {
        const l = try self.parseAdd(depth + 1);
        if (self.peek()) |t| {
            if (t.kind == .op) {
                const txt = tokText(t);
                const k: ?ExprKind = if (std.mem.eql(u8, txt, "=")) .bin_eq
                else if (std.mem.eql(u8, txt, "<>")) .bin_neq
                else if (std.mem.eql(u8, txt, "<")) .bin_lt
                else if (std.mem.eql(u8, txt, "<=")) .bin_lte
                else if (std.mem.eql(u8, txt, ">")) .bin_gt
                else if (std.mem.eql(u8, txt, ">=")) .bin_gte
                else null;
                if (k) |kind| {
                    self.pos += 1;
                    const r = try self.parseAdd(depth + 1);
                    return allocExpr(.{ .kind = kind, .a = l, .b = r });
                }
            }
        }
        return l;
    }

    fn parseAdd(self: *ExprParser, depth: u32) VmError!u16 {
        var l = try self.parseMul(depth + 1);
        while (self.peek()) |t| {
            if (tokIsOp(t, "+")) {
                self.pos += 1;
                const r = try self.parseMul(depth + 1);
                l = try allocExpr(.{ .kind = .bin_add, .a = l, .b = r });
            } else if (tokIsOp(t, "-")) {
                self.pos += 1;
                const r = try self.parseMul(depth + 1);
                l = try allocExpr(.{ .kind = .bin_sub, .a = l, .b = r });
            } else break;
        }
        return l;
    }

    fn parseMul(self: *ExprParser, depth: u32) VmError!u16 {
        var l = try self.parseUnary(depth + 1);
        while (self.peek()) |t| {
            if (tokIsOp(t, "*")) {
                self.pos += 1;
                const r = try self.parseUnary(depth + 1);
                l = try allocExpr(.{ .kind = .bin_mul, .a = l, .b = r });
            } else if (tokIsOp(t, "/")) {
                self.pos += 1;
                const r = try self.parseUnary(depth + 1);
                l = try allocExpr(.{ .kind = .bin_div, .a = l, .b = r });
            } else if (tokIsOp(t, "\\")) {
                self.pos += 1;
                const r = try self.parseUnary(depth + 1);
                l = try allocExpr(.{ .kind = .bin_idiv, .a = l, .b = r });
            } else if (tokIsId(t, "MOD")) {
                self.pos += 1;
                const r = try self.parseUnary(depth + 1);
                l = try allocExpr(.{ .kind = .bin_mod, .a = l, .b = r });
            } else break;
        }
        return l;
    }

    fn parseUnary(self: *ExprParser, depth: u32) VmError!u16 {
        if (self.peek()) |t| {
            if (tokIsOp(t, "-")) {
                self.pos += 1;
                const arg = try self.parseUnary(depth + 1);
                return allocExpr(.{ .kind = .unary_neg, .a = arg });
            }
            if (tokIsOp(t, "+")) {
                self.pos += 1;
                const arg = try self.parseUnary(depth + 1);
                return allocExpr(.{ .kind = .unary_pos, .a = arg });
            }
        }
        return self.parsePow(depth + 1);
    }

    fn parsePow(self: *ExprParser, depth: u32) VmError!u16 {
        const l = try self.parsePrimary(depth + 1);
        if (self.peek()) |t| {
            if (tokIsOp(t, "^")) {
                self.pos += 1;
                const r = try self.parseUnary(depth + 1);
                return allocExpr(.{ .kind = .bin_pow, .a = l, .b = r });
            }
        }
        return l;
    }

    fn parsePrimary(self: *ExprParser, depth: u32) VmError!u16 {
        if (depth > MAX_EXPR_DEPTH) return error.SyntaxError;
        const t = self.peek() orelse return error.SyntaxError;
        if (t.kind == .num) {
            self.pos += 1;
            return allocExpr(.{ .kind = .lit_num, .num = t.num_val });
        }
        if (t.kind == .str) {
            self.pos += 1;
            return allocExpr(.{
                .kind = .lit_str,
                .str_off = t.str_off,
                .str_len = t.str_len,
                .utf16_len = t.utf16_len,
            });
        }
        if (tokIsPunct(t, '(')) {
            self.pos += 1;
            const e = try self.parseOr(depth + 1);
            const close = self.consume() orelse return error.SyntaxError;
            if (!tokIsPunct(close, ')')) return error.SyntaxError;
            return e;
        }
        if (t.kind == .id) {
            self.pos += 1;
            var name_off = t.str_off;
            var name_len = t.str_len;
            var name = tokText(t);
            if (std.mem.eql(u8, name, "BUTTON")) {
                if (self.peek()) |nxt| {
                    if (tokIsId(nxt, "TAP")) {
                        self.pos += 1;
                        name_off = try allocSrcStr("BUTTON TAP");
                        name_len = 10;
                        name = srcSlice(name_off, name_len);
                    }
                }
            }
            if (isForbidden(name)) return error.ForbiddenCommand;

            if (self.peek()) |nxt| {
                if (tokIsPunct(nxt, '(')) {
                    self.pos += 1;
                    var local_args: [64]u16 = undefined;
                    var argc: usize = 0;
                    const p_after = self.peek();
                    if (!(p_after != null and tokIsPunct(p_after.?, ')'))) {
                        while (true) {
                            if (argc >= local_args.len) return error.SyntaxError;
                            local_args[argc] = try self.parseOr(depth + 1);
                            argc += 1;
                            if (self.peek()) |comma| {
                                if (tokIsPunct(comma, ',')) {
                                    self.pos += 1;
                                    continue;
                                }
                            }
                            break;
                        }
                    }
                    const close = self.consume() orelse return error.SyntaxError;
                    if (!tokIsPunct(close, ')')) return error.SyntaxError;
                    if (@as(usize, arg_pos) + argc > MAX_ARG_POOL) return error.MemoryLimit;
                    const a_start = arg_pos;
                    for (0..argc) |k| {
                        arg_pool[arg_pos] = local_args[k];
                        arg_pos += 1;
                    }
                    return allocExpr(.{
                        .kind = .call,
                        .builtin = lookupBuiltin(name),
                        .a = a_start,
                        .arg_count = @intCast(argc),
                        .str_off = name_off,
                        .str_len = name_len,
                        .hash = fnv1a(name),
                    });
                }
            }

            if (std.mem.eql(u8, name, "TIMER")) {
                return allocExpr(.{ .kind = .const_timer });
            }
            if (std.mem.eql(u8, name, "PI")) {
                return allocExpr(.{ .kind = .lit_num, .num = math.pi });
            }
            return allocExpr(.{
                .kind = .var_ref,
                .str_off = name_off,
                .str_len = name_len,
                .hash = fnv1a(name),
            });
        }
        return error.SyntaxError;
    }
};

fn parseExprFrom(toks: []const Token, start_pos: usize) VmError!struct { expr: u16, next_pos: usize } {
    var p = ExprParser{ .toks = toks, .pos = start_pos };
    const e = try p.parseOr(0);
    return .{ .expr = e, .next_pos = p.pos };
}

fn parseArgList(toks: []const Token, start_pos: usize) VmError!struct { start: u16, count: u16 } {
    var local_args: [64]u16 = undefined;
    var argc: usize = 0;
    var pos = start_pos;
    while (pos < toks.len) {
        if (argc >= local_args.len) return error.SyntaxError;
        const r = try parseExprFrom(toks, pos);
        local_args[argc] = r.expr;
        argc += 1;
        pos = r.next_pos;
        if (pos < toks.len and tokIsPunct(toks[pos], ',')) {
            pos += 1;
            continue;
        }
        break;
    }
    if (pos < toks.len) return error.SyntaxError;
    if (@as(usize, arg_pos) + argc > MAX_ARG_POOL) return error.MemoryLimit;
    const a_start = arg_pos;
    for (0..argc) |k| {
        arg_pool[arg_pos] = local_args[k];
        arg_pos += 1;
    }
    return .{ .start = a_start, .count = @intCast(argc) };
}

fn isInlineForbidden(op: StmtOp) bool {
    return switch (op) {
        .if_block, .if_inline, .elseif_stmt, .else_stmt, .endif_stmt,
        .for_stmt, .next_stmt, .while_stmt, .wend_stmt, .do_stmt, .loop_stmt => true,
        else => false,
    };
}

fn parseSingleStmt(toks: []const Token) VmError!Stmt {
    if (toks.len == 0 or toks[0].kind != .id) return error.SyntaxError;
    const kw = tokText(toks[0]);
    if (isForbidden(kw)) return error.ForbiddenCommand;

    if (std.mem.eql(u8, kw, "CLS")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .cls, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "PAL")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .pal, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "INK") or std.mem.eql(u8, kw, "COLOR")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .ink, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "PLOT")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .plot, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "LINE")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .line, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "BOX")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .box, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "BOXF")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .boxf, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "TEXT")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .text, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "PRINT")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .print, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "LOCATE")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .locate, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "POKE")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .poke, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "PLAY") or std.mem.eql(u8, kw, "SOUND")) {
        const a = try parseArgList(toks, 1);
        return .{ .op = .play, .arg_start = a.start, .arg_count = a.count };
    }
    if (std.mem.eql(u8, kw, "END") or std.mem.eql(u8, kw, "STOP")) {
        if (toks.len > 1) return error.SyntaxError;
        return .{ .op = .end_stmt };
    }
    if (std.mem.eql(u8, kw, "RETURN")) {
        if (toks.len > 1) return error.SyntaxError;
        return .{ .op = .return_stmt };
    }
    if (std.mem.eql(u8, kw, "WEND")) {
        if (toks.len > 1) return error.SyntaxError;
        return .{ .op = .wend_stmt };
    }
    if (std.mem.eql(u8, kw, "ELSE")) {
        if (toks.len > 1) return error.SyntaxError;
        return .{ .op = .else_stmt };
    }
    if (std.mem.eql(u8, kw, "ENDIF")) {
        if (toks.len > 1) return error.SyntaxError;
        return .{ .op = .endif_stmt };
    }

    if (std.mem.eql(u8, kw, "WAIT")) {
        if (toks.len == 1) return .{ .op = .wait_vbl, .jump0 = 1 };
        if (toks.len == 2 and tokIsId(toks[1], "VBL")) return .{ .op = .wait_vbl, .jump0 = 1 };
        for (toks[1..]) |tk| {
            if (tk.kind == .id and isForbidden(tokText(tk))) return error.ForbiddenCommand;
        }
        if (toks.len == 2 and toks[1].kind == .num) {
            const n = toks[1].num_val;
            if (!math.isFinite(n) or n != @trunc(n) or n < 1.0 or n > @as(f64, @floatFromInt(MAX_WAIT_FRAMES))) {
                return error.ValueError;
            }
            return .{ .op = .wait_vbl, .jump0 = @intFromFloat(n) };
        }
        return error.SyntaxError;
    }

    if (std.mem.eql(u8, kw, "GOTO") or std.mem.eql(u8, kw, "GOSUB")) {
        if (toks.len != 2 or (toks[1].kind != .id and toks[1].kind != .num)) return error.SyntaxError;
        const lbl = tokText(toks[1]);
        return .{
            .op = if (std.mem.eql(u8, kw, "GOTO")) .goto_stmt else .gosub_stmt,
            .str_off = toks[1].str_off,
            .str_len = toks[1].str_len,
            .hash = fnv1a(lbl),
        };
    }

    if (std.mem.eql(u8, kw, "EXIT")) {
        if (toks.len != 2 or toks[1].kind != .id) return error.SyntaxError;
        const t = tokText(toks[1]);
        const tgt: ExitTarget = if (std.mem.eql(u8, t, "FOR")) .for_t
        else if (std.mem.eql(u8, t, "WHILE")) .while_t
        else if (std.mem.eql(u8, t, "DO")) .do_t
        else return error.SyntaxError;
        return .{ .op = .exit_stmt, .flags = @intFromEnum(tgt) };
    }

    if (std.mem.eql(u8, kw, "NEXT")) {
        if (toks.len > 2 or (toks.len == 2 and toks[1].kind != .id)) return error.SyntaxError;
        if (toks.len == 2) {
            const vn = tokText(toks[1]);
            return .{ .op = .next_stmt, .str_off = toks[1].str_off, .str_len = toks[1].str_len, .hash = fnv1a(vn) };
        }
        return .{ .op = .next_stmt };
    }

    if (std.mem.eql(u8, kw, "DIM")) {
        const d_start = dim_decl_count;
        var pos: usize = 1;
        while (pos < toks.len) {
            if (toks[pos].kind != .id) return error.SyntaxError;
            const nt = toks[pos];
            pos += 1;
            if (pos >= toks.len or !tokIsPunct(toks[pos], '(')) return error.SyntaxError;
            pos += 1;
            var d0: u16 = NONE_U16;
            var d1: u16 = NONE_U16;
            var nd: u8 = 0;
            while (true) {
                const r = try parseExprFrom(toks, pos);
                if (nd == 0) d0 = r.expr else if (nd == 1) d1 = r.expr else return error.SyntaxError;
                nd += 1;
                pos = r.next_pos;
                if (pos < toks.len and tokIsPunct(toks[pos], ',')) {
                    pos += 1;
                    continue;
                }
                break;
            }
            if (pos >= toks.len or !tokIsPunct(toks[pos], ')')) return error.SyntaxError;
            pos += 1;
            if (nd < 1 or nd > 2) return error.SyntaxError;
            if (dim_decl_count >= MAX_DIM_DECLS) return error.MemoryLimit;
            const ntext = tokText(nt);
            dim_decls[dim_decl_count] = .{
                .name_off = nt.str_off,
                .name_len = nt.str_len,
                .ndims = nd,
                .is_str = ntext.len > 0 and ntext[ntext.len - 1] == '$',
                .name_hash = fnv1a(ntext),
                .dim0_expr = d0,
                .dim1_expr = d1,
            };
            dim_decl_count += 1;
            if (pos < toks.len and tokIsPunct(toks[pos], ',')) {
                pos += 1;
                continue;
            }
            break;
        }
        if (pos < toks.len) return error.SyntaxError;
        return .{ .op = .dim_stmt, .arg_start = d_start, .arg_count = dim_decl_count - d_start };
    }

    if (std.mem.eql(u8, kw, "FOR")) {
        if (toks.len < 4 or toks[1].kind != .id or !tokIsOp(toks[2], "=")) return error.SyntaxError;
        const r1 = try parseExprFrom(toks, 3);
        var pos = r1.next_pos;
        if (pos >= toks.len or !tokIsId(toks[pos], "TO")) return error.SyntaxError;
        pos += 1;
        const r2 = try parseExprFrom(toks, pos);
        pos = r2.next_pos;
        var step_e: u16 = NONE_U16;
        if (pos < toks.len and tokIsId(toks[pos], "STEP")) {
            pos += 1;
            const r3 = try parseExprFrom(toks, pos);
            step_e = r3.expr;
            pos = r3.next_pos;
        }
        if (pos < toks.len) return error.SyntaxError;
        const vn = tokText(toks[1]);
        return .{
            .op = .for_stmt,
            .str_off = toks[1].str_off,
            .str_len = toks[1].str_len,
            .hash = fnv1a(vn),
            .expr0 = r1.expr,
            .expr1 = r2.expr,
            .expr2 = step_e,
        };
    }

    if (std.mem.eql(u8, kw, "WHILE")) {
        const r = try parseExprFrom(toks, 1);
        if (r.next_pos < toks.len) return error.SyntaxError;
        return .{ .op = .while_stmt, .expr0 = r.expr };
    }

    if (std.mem.eql(u8, kw, "DO") or std.mem.eql(u8, kw, "LOOP")) {
        const is_do = std.mem.eql(u8, kw, "DO");
        if (toks.len == 1) {
            return .{ .op = if (is_do) .do_stmt else .loop_stmt, .flags = @intFromEnum(LoopMod.plain) };
        }
        if (toks[1].kind != .id) return error.SyntaxError;
        const m: LoopMod = if (tokIsId(toks[1], "WHILE")) .while_mod
        else if (tokIsId(toks[1], "UNTIL")) .until_mod
        else return error.SyntaxError;
        const r = try parseExprFrom(toks, 2);
        if (r.next_pos < toks.len) return error.SyntaxError;
        return .{ .op = if (is_do) .do_stmt else .loop_stmt, .flags = @intFromEnum(m), .expr0 = r.expr };
    }

    if (std.mem.eql(u8, kw, "ELSEIF")) {
        var then_idx: ?usize = null;
        for (1..toks.len) |k| {
            if (tokIsId(toks[k], "THEN")) {
                then_idx = k;
                break;
            }
        }
        const ti = then_idx orelse return error.SyntaxError;
        if (ti != toks.len - 1) return error.SyntaxError;
        const r = try parseExprFrom(toks, 1);
        if (r.next_pos != ti) return error.SyntaxError;
        return .{ .op = .elseif_stmt, .expr0 = r.expr };
    }

    if (std.mem.eql(u8, kw, "IF")) {
        var then_idx: ?usize = null;
        for (1..toks.len) |k| {
            if (tokIsId(toks[k], "THEN")) {
                then_idx = k;
                break;
            }
        }
        const ti = then_idx orelse return error.SyntaxError;
        const r = try parseExprFrom(toks, 1);
        if (r.next_pos != ti) return error.SyntaxError;
        if (ti == toks.len - 1) {
            return .{ .op = .if_block, .expr0 = r.expr };
        }
        const rest = toks[ti + 1 ..];
        var else_idx: ?usize = null;
        for (0..rest.len) |k| {
            if (tokIsId(rest[k], "ELSE")) {
                else_idx = k;
                break;
            }
        }
        const then_toks = if (else_idx) |ei| rest[0..ei] else rest;
        const else_toks: ?[]const Token = if (else_idx) |ei| rest[ei + 1 ..] else null;
        if (then_toks.len == 0) return error.SyntaxError;
        if (else_toks != null and else_toks.?.len == 0) return error.SyntaxError;
        const ts = try parseSingleStmt(then_toks);
        if (isInlineForbidden(ts.op)) return error.SyntaxError;
        if (inline_stmt_count >= MAX_INLINE_STMTS) return error.MemoryLimit;
        const t_id = inline_stmt_count;
        inline_stmts[t_id] = ts;
        inline_stmt_count += 1;

        var e_id: u16 = NONE_U16;
        if (else_toks) |et| {
            const es = try parseSingleStmt(et);
            if (isInlineForbidden(es.op)) return error.SyntaxError;
            if (inline_stmt_count >= MAX_INLINE_STMTS) return error.MemoryLimit;
            e_id = inline_stmt_count;
            inline_stmts[e_id] = es;
            inline_stmt_count += 1;
        }
        return .{ .op = .if_inline, .expr0 = r.expr, .expr1 = t_id, .expr2 = e_id };
    }

    // Optional LET + assignment
    var idx: usize = if (std.mem.eql(u8, kw, "LET")) 1 else 0;
    if (idx >= toks.len or toks[idx].kind != .id) return error.SyntaxError;
    const tgt = toks[idx];
    idx += 1;
    const tname = tokText(tgt);
    if (isForbidden(tname)) return error.ForbiddenCommand;

    var has_indices: u8 = 0;
    var a_start: u16 = 0;
    var a_count: u16 = 0;
    if (idx < toks.len and tokIsPunct(toks[idx], '(')) {
        has_indices = 1;
        idx += 1;
        var local_idxs: [16]u16 = undefined;
        var ic: usize = 0;
        while (true) {
            if (ic >= local_idxs.len) return error.SyntaxError;
            const r = try parseExprFrom(toks, idx);
            local_idxs[ic] = r.expr;
            ic += 1;
            idx = r.next_pos;
            if (idx < toks.len and tokIsPunct(toks[idx], ',')) {
                idx += 1;
                continue;
            }
            break;
        }
        if (idx >= toks.len or !tokIsPunct(toks[idx], ')')) return error.SyntaxError;
        idx += 1;
        if (@as(usize, arg_pos) + ic > MAX_ARG_POOL) return error.MemoryLimit;
        a_start = arg_pos;
        for (0..ic) |k| {
            arg_pool[arg_pos] = local_idxs[k];
            arg_pos += 1;
        }
        a_count = @intCast(ic);
    }

    if (idx >= toks.len or !tokIsOp(toks[idx], "=")) return error.SyntaxError;
    idx += 1;
    const rhs = try parseExprFrom(toks, idx);
    if (rhs.next_pos < toks.len) return error.SyntaxError;
    return .{
        .op = .assign_stmt,
        .flags = has_indices,
        .str_off = tgt.str_off,
        .str_len = tgt.str_len,
        .hash = fnv1a(tname),
        .arg_start = a_start,
        .arg_count = a_count,
        .expr0 = rhs.expr,
    };
}

fn findLabel(name: []const u8, hash: u32) ?u32 {
    for (0..label_count) |i| {
        const l = labels[i];
        if (l.hash == hash and l.name_len == name.len and std.mem.eql(u8, srcSlice(l.name_off, l.name_len), name)) {
            return l.stmt_idx;
        }
    }
    return null;
}

fn resolveStmtLabels(s: *Stmt) VmError!void {
    if (s.op == .goto_stmt or s.op == .gosub_stmt) {
        const name = srcSlice(s.str_off, s.str_len);
        const target = findLabel(name, s.hash) orelse return error.MissingLabel;
        s.jump0 = target;
    } else if (s.op == .if_inline) {
        try resolveStmtLabels(&inline_stmts[s.expr1]);
        if (s.expr2 != NONE_U16) {
            try resolveStmtLabels(&inline_stmts[s.expr2]);
        }
    }
}

fn resetRuntimeStateOnly() void {
    @memset(&fb_idx, 0);
    @memset(&fb_rgba, 0);
    @memcpy(&palette, &DEFAULT_PALETTE);
    @memset(&storage, 0);
    audio_count = 0;

    var_count = 0;
    var_name_pos = 0;
    var_str_pos = 0;
    total_var_str_bytes = 0;

    array_count = 0;
    arr_name_pos = 0;
    arr_num_pos = 0;
    arr_str_elem_pos = 0;
    arr_str_pos = 0;
    total_array_elems = 0;
    total_array_str_bytes = 0;

    temp_str_pos = 0;
    gosub_depth = 0;
    for_depth = 0;
    while_depth = 0;
    do_depth = 0;

    ink = 7;
    cursor_x = 0;
    cursor_y = 0;
    pc = 0;
    joy_mask = 0;
    prev_joy_mask = 0;
    frame_count = 0;
    wait_frames = 0;
    fuel_used = 0;
    halted = false;
    frame_dirty = true;
    rgba_dirty = true;
    last_error = 0;
    rng_state = 0x243f6a88;
}

fn parseAndLoadRom(len: usize) VmError!void {
    if (len == 0) return error.EmptyCartridge;
    if (len > MAX_ROM_BYTES) return error.OversizedCartridge;
    const bytes = rom_buf[0..len];
    for (bytes) |b| {
        if (b == 0) return error.BinaryOrNull;
    }
    if (!std.unicode.utf8ValidateSlice(bytes)) return error.InvalidUtf8;

    // Reset program tables
    src_str_pos = 0;
    stmt_count = 0;
    inline_stmt_count = 0;
    expr_count = 0;
    arg_pos = 0;
    dim_decl_count = 0;
    label_count = 0;

    var line_count: usize = 0;
    var pos: usize = 0;
    while (true) {
        line_count += 1;
        if (line_count > MAX_LINES) return error.TooManyLines;

        const line_start = pos;
        while (pos < len and bytes[pos] != '\n' and bytes[pos] != '\r') : (pos += 1) {}
        const raw_line = bytes[line_start..pos];

        const tok_count = try tokenizeLine(raw_line);
        if (tok_count > 0) {
            var t_start: usize = 0;
            if (tok_count >= 2 and
                (tokens_buf[0].kind == .id or tokens_buf[0].kind == .num) and
                tokIsPunct(tokens_buf[1], ':'))
            {
                const lbl_name = tokText(tokens_buf[0]);
                const lbl_hash = fnv1a(lbl_name);
                if (findLabel(lbl_name, lbl_hash) != null) return error.SyntaxError;
                if (label_count >= MAX_LABELS) return error.TooManyLabels;
                labels[label_count] = .{
                    .name_off = tokens_buf[0].str_off,
                    .name_len = tokens_buf[0].str_len,
                    .hash = lbl_hash,
                    .stmt_idx = stmt_count,
                };
                label_count += 1;
                t_start = 2;
            }

            if (t_start < tok_count) {
                // Split on top-level ':'
                var grp_start = t_start;
                var paren_depth: i32 = 0;
                var k = t_start;
                while (k <= tok_count) : (k += 1) {
                    const is_split = if (k == tok_count) true else blk: {
                        if (tokIsPunct(tokens_buf[k], '(')) paren_depth += 1
                        else if (tokIsPunct(tokens_buf[k], ')')) {
                            if (paren_depth > 0) paren_depth -= 1;
                        } else if (tokIsPunct(tokens_buf[k], ':') and paren_depth == 0) {
                            break :blk true;
                        }
                        break :blk false;
                    };
                    if (is_split) {
                        const grp = tokens_buf[grp_start..k];
                        if (grp.len > 0) {
                            if (stmt_count >= MAX_STMTS) return error.MemoryLimit;
                            if (grp.len == 2 and tokIsId(grp[0], "END") and tokIsId(grp[1], "IF")) {
                                stmts[stmt_count] = .{ .op = .endif_stmt };
                            } else {
                                stmts[stmt_count] = try parseSingleStmt(grp);
                            }
                            stmt_count += 1;
                        }
                        grp_start = k + 1;
                    }
                }
            }
        }

        if (pos >= len) break;
        if (bytes[pos] == '\r') {
            pos += 1;
            if (pos < len and bytes[pos] == '\n') pos += 1;
        } else {
            pos += 1;
        }
    }

    if (stmt_count == 0) return error.EmptyProgram;

    // Validate labels & match structured blocks via unified LIFO stack
    var b_depth: usize = 0;
    var if_branch_pos: u16 = 0;
    for (0..stmt_count) |i| {
        const idx: u32 = @intCast(i);
        try resolveStmtLabels(&stmts[i]);
        switch (stmts[i].op) {
            .if_block => {
                if (b_depth >= MAX_BLOCK_STACK or if_branch_pos >= if_branch_pool.len) return error.MemoryLimit;
                if_branch_pool[if_branch_pos] = idx;
                block_stack[b_depth] = .{
                    .kind = .if_b,
                    .start_idx = idx,
                    .else_idx = NONE_U32,
                    .branch_start = if_branch_pos,
                    .branch_count = 1,
                };
                if_branch_pos += 1;
                b_depth += 1;
            },
            .elseif_stmt => {
                if (b_depth == 0 or block_stack[b_depth - 1].kind != .if_b) return error.SyntaxError;
                const top = &block_stack[b_depth - 1];
                if (top.else_idx != NONE_U32) return error.SyntaxError;
                // Ensure contiguous branch storage: shift if needed, or simpler: if top is innermost IF,
                // any nested IF already popped, so if_branch_pos is right after top's branches!
                if (if_branch_pos >= if_branch_pool.len) return error.MemoryLimit;
                if_branch_pool[if_branch_pos] = idx;
                if_branch_pos += 1;
                top.branch_count += 1;
            },
            .else_stmt => {
                if (b_depth == 0 or block_stack[b_depth - 1].kind != .if_b) return error.SyntaxError;
                const top = &block_stack[b_depth - 1];
                if (top.else_idx != NONE_U32) return error.SyntaxError;
                top.else_idx = idx;
            },
            .endif_stmt => {
                if (b_depth == 0 or block_stack[b_depth - 1].kind != .if_b) return error.SyntaxError;
                b_depth -= 1;
                const top = block_stack[b_depth];
                const target_after_else: u32 = if (top.else_idx != NONE_U32) top.else_idx + 1 else idx;
                for (0..top.branch_count) |bi| {
                    const b_idx = if_branch_pool[top.branch_start + bi];
                    const next_idx: u32 = if (bi + 1 < top.branch_count)
                        if_branch_pool[top.branch_start + bi + 1]
                    else
                        target_after_else;
                    stmts[b_idx].jump0 = next_idx;
                    if (bi > 0) stmts[b_idx].jump1 = idx + 1;
                }
                if (top.else_idx != NONE_U32) stmts[top.else_idx].jump1 = idx + 1;
                stmts[idx].jump1 = idx + 1;
                if_branch_pos = top.branch_start;
            },
            .while_stmt => {
                if (b_depth >= MAX_BLOCK_STACK) return error.MemoryLimit;
                block_stack[b_depth] = .{ .kind = .while_b, .start_idx = idx };
                b_depth += 1;
            },
            .wend_stmt => {
                if (b_depth == 0 or block_stack[b_depth - 1].kind != .while_b) return error.SyntaxError;
                b_depth -= 1;
                const top = block_stack[b_depth];
                stmts[top.start_idx].jump0 = idx;
                stmts[idx].jump0 = top.start_idx;
            },
            .do_stmt => {
                if (b_depth >= MAX_BLOCK_STACK) return error.MemoryLimit;
                block_stack[b_depth] = .{ .kind = .do_b, .start_idx = idx };
                b_depth += 1;
            },
            .loop_stmt => {
                if (b_depth == 0 or block_stack[b_depth - 1].kind != .do_b) return error.SyntaxError;
                b_depth -= 1;
                const top = block_stack[b_depth];
                stmts[top.start_idx].jump0 = idx;
                stmts[idx].jump0 = top.start_idx;
            },
            .for_stmt => {
                if (b_depth >= MAX_BLOCK_STACK) return error.MemoryLimit;
                block_stack[b_depth] = .{ .kind = .for_b, .start_idx = idx };
                b_depth += 1;
            },
            .next_stmt => {
                if (b_depth == 0 or block_stack[b_depth - 1].kind != .for_b) return error.SyntaxError;
                b_depth -= 1;
                const top = block_stack[b_depth];
                stmts[top.start_idx].jump0 = idx;
                stmts[idx].jump0 = top.start_idx;
            },
            else => {},
        }
    }
    if (b_depth > 0) return error.SyntaxError;

    rom_len = len;
    loaded = true;
    resetRuntimeStateOnly();
}

// ---------- VM Runtime Helpers ----------

fn spendFuel(n: u32) VmError!void {
    if (@as(u64, fuel_used) + @as(u64, n) > @as(u64, max_fuel)) {
        return error.FuelExhausted;
    }
    fuel_used += n;
}

fn requireFiniteNum(v: f64) VmError!f64 {
    if (!math.isFinite(v)) return error.MathError;
    return v;
}

fn toNum(v: Value) VmError!f64 {
    if (v.tag == .num) return v.num;
    const cost: u32 = @max(@as(u32, 1), (v.utf16_len + 3) / 4);
    try spendFuel(cost);
    return parseJsNumber(v.slice());
}

fn toJsI32(v: f64) VmError!i32 {
    const f = try requireFiniteNum(v);
    const t = @trunc(f);
    // Match JS (Math.trunc(f) | 0): wrap modulo 2^32 to signed i32.
    const m = @rem(t, 4294967296.0);
    const u: u32 = if (m < 0.0) @intFromFloat(m + 4294967296.0) else @intFromFloat(m);
    return @bitCast(u);
}

fn meterStrCmp(l: Value, r: Value) VmError!void {
    const min_len = @min(l.utf16_len, r.utf16_len);
    if (min_len > 32) {
        try spendFuel((min_len + 63) / 64);
    }
}

fn nextRng() u32 {
    var x = rng_state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    rng_state = x;
    return rng_state;
}

fn clampCol(v: ?Value) VmError!u8 {
    const n = if (v) |val| try toNum(val) else @as(f64, @floatFromInt(ink));
    if (!math.isFinite(n)) return ink & 15;
    const t = @trunc(n);
    const r = @rem(@rem(t, 16.0) + 16.0, 16.0);
    return @intFromFloat(r);
}

fn setPixelIndex(x: i32, y: i32, c: u8) void {
    if (x < 0 or x >= WIDTH or y < 0 or y >= HEIGHT) return;
    fb_idx[@as(usize, @intCast(y)) * WIDTH + @as(usize, @intCast(x))] = c;
    frame_dirty = true;
    rgba_dirty = true;
}

fn setPixel(vx: Value, vy: Value, vcol: ?Value) VmError!void {
    const nx = try toNum(vx);
    const ny = try toNum(vy);
    const c = try clampCol(vcol);
    if (!math.isFinite(nx) or !math.isFinite(ny)) return;
    const tx = @trunc(nx);
    const ty = @trunc(ny);
    if (tx < 0.0 or tx >= @as(f64, WIDTH) or ty < 0.0 or ty >= @as(f64, HEIGHT)) return;
    setPixelIndex(@intFromFloat(tx), @intFromFloat(ty), c);
}

fn drawLine(vx1: Value, vy1: Value, vx2: Value, vy2: Value, vcol: ?Value) VmError!void {
    const nx1 = try toNum(vx1);
    const ny1 = try toNum(vy1);
    const nx2 = try toNum(vx2);
    const ny2 = try toNum(vy2);
    const c = try clampCol(vcol);
    if (!math.isFinite(nx1) or !math.isFinite(ny1) or !math.isFinite(nx2) or !math.isFinite(ny2)) return;
    const ax_f = @trunc(nx1);
    const ay_f = @trunc(ny1);
    const bx_f = @trunc(nx2);
    const by_f = @trunc(ny2);
    const span_f = @max(@abs(bx_f - ax_f), @abs(by_f - ay_f)) + 1.0;
    const steps_f = @min(4096.0, span_f);
    const steps_u: u32 = if (math.isFinite(steps_f) and steps_f >= 1.0) @intFromFloat(steps_f) else 4096;
    try spendFuel(@max(@as(u32, 1), (steps_u + 3) / 4));

    if ((ax_f < 0.0 and bx_f < 0.0) or (ax_f >= @as(f64, WIDTH) and bx_f >= @as(f64, WIDTH)) or
        (ay_f < 0.0 and by_f < 0.0) or (ay_f >= @as(f64, HEIGHT) and by_f >= @as(f64, HEIGHT)))
    {
        return;
    }
    const dx_f = @abs(bx_f - ax_f);
    const dy_f = -@abs(by_f - ay_f);
    if (!math.isFinite(dx_f + dy_f)) return;
    var ax: f64 = ax_f;
    var ay: f64 = ay_f;
    const sx: f64 = if (ax_f < bx_f) 1.0 else -1.0;
    const sy: f64 = if (ay_f < by_f) 1.0 else -1.0;
    var err_v: f64 = dx_f + dy_f;
    var guard: u32 = 0;
    while (guard < 4096) : (guard += 1) {
        if (ax >= 0.0 and ax < @as(f64, WIDTH) and ay >= 0.0 and ay < @as(f64, HEIGHT)) {
            setPixelIndex(@intFromFloat(ax), @intFromFloat(ay), c);
        }
        if (ax == bx_f and ay == by_f) break;
        const e2 = 2.0 * err_v;
        if (e2 >= dy_f) {
            err_v += dy_f;
            ax += sx;
        }
        if (e2 <= dx_f) {
            err_v += dx_f;
            ay += sy;
        }
    }
}

fn drawBox(vx1: Value, vy1: Value, vx2: Value, vy2: Value, vcol: ?Value, fill: bool) VmError!void {
    const nx1 = try toNum(vx1);
    const ny1 = try toNum(vy1);
    const nx2 = try toNum(vx2);
    const ny2 = try toNum(vy2);
    const c = try clampCol(vcol);
    if (!math.isFinite(nx1) or !math.isFinite(ny1) or !math.isFinite(nx2) or !math.isFinite(ny2)) return;
    const ax_f = @trunc(@min(nx1, nx2));
    const ay_f = @trunc(@min(ny1, ny2));
    const bx_f = @trunc(@max(nx1, nx2));
    const by_f = @trunc(@max(ny1, ny2));
    if (fill) {
        const sx_f = @max(0.0, ax_f);
        const sy_f = @max(0.0, ay_f);
        const ex_f = @min(@as(f64, WIDTH - 1), bx_f);
        const ey_f = @min(@as(f64, HEIGHT - 1), by_f);
        if (ex_f < sx_f or ey_f < sy_f) {
            try spendFuel(1);
            return;
        }
        const sx: usize = @intFromFloat(sx_f);
        const sy: usize = @intFromFloat(sy_f);
        const ex: usize = @intFromFloat(ex_f);
        const ey: usize = @intFromFloat(ey_f);
        const cw: u32 = @intCast(ex - sx + 1);
        const ch: u32 = @intCast(ey - sy + 1);
        try spendFuel(@max(@as(u32, 1), (cw * ch + 7) / 8));
        var py = sy;
        while (py <= ey) : (py += 1) {
            const row = py * WIDTH;
            @memset(fb_idx[row + sx .. row + ex + 1], c);
        }
        frame_dirty = true;
        rgba_dirty = true;
    } else {
        const h_span_f = @min(4096.0, bx_f - ax_f + 1.0);
        const v_span_f = @min(4096.0, by_f - ay_f + 1.0);
        const h_span: u32 = if (math.isFinite(h_span_f) and h_span_f >= 0.0) @intFromFloat(h_span_f) else 4096;
        const v_span: u32 = if (math.isFinite(v_span_f) and v_span_f >= 0.0) @intFromFloat(v_span_f) else 4096;
        try spendFuel(@max(@as(u32, 1), (2 * h_span + 2 * v_span + 3) / 4));

        const hx0_f = @max(0.0, ax_f);
        const hx1_f = @min(@as(f64, WIDTH - 1), bx_f);
        const vy0_f = @max(0.0, ay_f);
        const vy1_f = @min(@as(f64, HEIGHT - 1), by_f);

        if (hx0_f <= hx1_f) {
            const hx0: usize = @intFromFloat(hx0_f);
            const hx1: usize = @intFromFloat(hx1_f);
            if (ay_f >= 0.0 and ay_f < @as(f64, HEIGHT)) {
                const row = @as(usize, @intFromFloat(ay_f)) * WIDTH;
                @memset(fb_idx[row + hx0 .. row + hx1 + 1], c);
                frame_dirty = true;
                rgba_dirty = true;
            }
            if (by_f >= 0.0 and by_f < @as(f64, HEIGHT)) {
                const row = @as(usize, @intFromFloat(by_f)) * WIDTH;
                @memset(fb_idx[row + hx0 .. row + hx1 + 1], c);
                frame_dirty = true;
                rgba_dirty = true;
            }
        }
        if (vy0_f <= vy1_f) {
            const vy0: usize = @intFromFloat(vy0_f);
            const vy_end: usize = @intFromFloat(vy1_f);
            if (ax_f >= 0.0 and ax_f < @as(f64, WIDTH)) {
                const ax_u: usize = @intFromFloat(ax_f);
                var py = vy0;
                while (py <= vy_end) : (py += 1) fb_idx[py * WIDTH + ax_u] = c;
                frame_dirty = true;
                rgba_dirty = true;
            }
            if (bx_f >= 0.0 and bx_f < @as(f64, WIDTH)) {
                const bx_u: usize = @intFromFloat(bx_f);
                var py = vy0;
                while (py <= vy_end) : (py += 1) fb_idx[py * WIDTH + bx_u] = c;
                frame_dirty = true;
                rgba_dirty = true;
            }
        }
    }
}

fn drawText(vx: Value, vy: Value, vs: Value, vcol: ?Value) VmError!void {
    const nx = try toNum(vx);
    const ny = try toNum(vy);
    const c = try clampCol(vcol);
    if (!math.isFinite(nx) or !math.isFinite(ny)) return;
    const sv = try toStrValue(vs);
    try spendFuel(@max(@as(u32, 1), sv.utf16_len * 2));
    const cx_f = @trunc(nx);
    const cy_f = @trunc(ny);
    if (cy_f + 6.0 <= 0.0 or cy_f >= @as(f64, HEIGHT)) return;
    if (cx_f >= @as(f64, WIDTH)) return;
    const cy: i32 = @intFromFloat(cy_f);
    var cx: f64 = cx_f;
    var iter = Utf16Iter{ .bytes = sv.slice() };
    while (iter.next()) |unit| {
        if (cx >= @as(f64, WIDTH)) break;
        if (cx + 3.0 >= 0.0) {
            const cxi: i32 = @intFromFloat(cx);
            var code: u16 = unit;
            if (code >= 0x61 and code <= 0x7a) code -= 0x20;
            const gidx: usize = if (code >= 0x20 and code <= 0x5f) code - 0x20 else 0;
            const glyph = FONT_4X6[gidx];
            for (0..6) |ry| {
                const row = glyph[ry];
                for (0..3) |rx| {
                    if ((row & (@as(u8, 4) >> @intCast(rx))) != 0) {
                        setPixelIndex(cxi + @as(i32, @intCast(rx)), cy + @as(i32, @intCast(ry)), c);
                    }
                }
            }
        }
        cx += 4.0;
    }
}

// ---------- Variable & Array Storage Management ----------

fn varNameSlice(slot: VarSlot) []const u8 {
    return var_name_pool[slot.name_off .. slot.name_off + slot.name_len];
}

fn findVarIdx(name: []const u8, hash: u32) ?usize {
    for (0..var_count) |i| {
        const v = vars[i];
        if (v.hash == hash and v.name_len == name.len and std.mem.eql(u8, varNameSlice(v), name)) {
            return i;
        }
    }
    return null;
}

fn compactVarStrPool() void {
    // Move all live variable strings to the front of var_str_pool using temp copy via state_buf?
    // Even simpler: active strings are <= 65,536 bytes and var_str_pool is 131,072 bytes.
    // Copy active strings into upper half [65536..131072] if needed, or copy into a scratch slice?
    // Wait: temp_str_arena isn't safe if current value points into temp_str_arena, and state_buf is 512 KiB and unused during execution!
    var dst: usize = 0;
    for (0..var_count) |i| {
        if (vars[i].tag == .str and vars[i].str.len > 0) {
            const s = var_str_pool[vars[i].str.off .. vars[i].str.off + vars[i].str.len];
            @memcpy(state_buf[dst .. dst + s.len], s);
            vars[i].str.off = @intCast(dst);
            dst += s.len;
        } else if (vars[i].tag == .str) {
            vars[i].str.off = 0;
        }
    }
    @memcpy(var_str_pool[0..dst], state_buf[0..dst]);
    var_str_pos = dst;
}

fn allocVarStr(bytes: []const u8) VmError!u32 {
    if (bytes.len == 0) return 0;
    if (var_str_pos + bytes.len > var_str_pool.len) {
        compactVarStrPool();
        if (var_str_pos + bytes.len > var_str_pool.len) return error.MemoryLimit;
    }
    const off: u32 = @intCast(var_str_pos);
    @memcpy(var_str_pool[var_str_pos .. var_str_pos + bytes.len], bytes);
    var_str_pos += bytes.len;
    return off;
}

fn setVar(name: []const u8, hash: u32, val: Value) VmError!void {
    if (val.tag == .num) {
        if (!math.isFinite(val.num)) return error.MathError;
    } else {
        if (val.utf16_len > MAX_STRING_LEN) return error.MemoryLimit;
    }

    const existing = findVarIdx(name, hash);
    if (existing == null and var_count >= MAX_VARS) return error.MemoryLimit;

    const prev_bytes: usize = if (existing) |idx| (if (vars[idx].tag == .str) vars[idx].str.len else 0) else 0;
    var next_bytes: usize = 0;
    if (val.tag == .str) {
        if (val.utf16_len > 16) try spendFuel((val.utf16_len + 7) / 8);
        next_bytes = val.str_len;
    }
    const next_total = total_var_str_bytes - prev_bytes + next_bytes;
    if (next_total > MAX_VAR_STR_BYTES) return error.MemoryLimit;

    var slot_idx: usize = undefined;
    if (existing) |idx| {
        slot_idx = idx;
    } else {
        if (var_name_pos + name.len > var_name_pool.len) return error.MemoryLimit;
        const noff: u32 = @intCast(var_name_pos);
        @memcpy(var_name_pool[var_name_pos .. var_name_pos + name.len], name);
        var_name_pos += name.len;
        slot_idx = var_count;
        vars[slot_idx] = .{
            .name_off = noff,
            .name_len = @intCast(name.len),
            .hash = hash,
        };
        var_count += 1;
    }

    total_var_str_bytes = next_total;
    if (val.tag == .num) {
        vars[slot_idx].tag = .num;
        vars[slot_idx].num = val.num;
        vars[slot_idx].str = .{};
    } else {
        // Copy bytes out first in case val.slice() points into var_str_pool and compaction triggers!
        const s_bytes = val.slice();
        var copied_off: u32 = 0;
        if (s_bytes.len > 0) {
            if (var_str_pos + s_bytes.len > var_str_pool.len) {
                const tmp = try allocTempStr(s_bytes.len);
                @memcpy(tmp, s_bytes);
                copied_off = try allocVarStr(tmp);
            } else {
                copied_off = @intCast(var_str_pos);
                @memcpy(var_str_pool[var_str_pos .. var_str_pos + s_bytes.len], s_bytes);
                var_str_pos += s_bytes.len;
            }
        }
        vars[slot_idx].tag = .str;
        vars[slot_idx].str = .{
            .off = copied_off,
            .len = @intCast(s_bytes.len),
            .utf16_len = @intCast(val.utf16_len),
        };
    }
}

fn getVarValue(name: []const u8, hash: u32) Value {
    if (findVarIdx(name, hash)) |idx| {
        const v = vars[idx];
        if (v.tag == .num) return Value.fromNum(v.num);
        return Value.fromSlice(var_str_pool[v.str.off .. v.str.off + v.str.len], v.str.utf16_len);
    }
    if (name.len > 0 and name[name.len - 1] == '$') {
        return Value.fromSlice(src_str_pool[0..0], 0);
    }
    return Value.fromNum(0.0);
}

fn arrNameSlice(a: ArrayMeta) []const u8 {
    return arr_name_pool[a.name_off .. a.name_off + a.name_len];
}

fn findArrayIdx(name: []const u8, hash: u32) ?usize {
    for (0..array_count) |i| {
        const a = arrays[i];
        if (a.hash == hash and a.name_len == name.len and std.mem.eql(u8, arrNameSlice(a), name)) {
            return i;
        }
    }
    return null;
}

fn compactArrNumPool() void {
    var dst: usize = 0;
    const scratch: [*]f64 = @ptrCast(@alignCast(&state_buf));
    for (0..array_count) |i| {
        if (!arrays[i].is_str and arrays[i].total_elems > 0) {
            const n = arrays[i].total_elems;
            const src = arr_num_pool[arrays[i].data_off .. arrays[i].data_off + n];
            @memcpy(scratch[dst .. dst + n], src);
            arrays[i].data_off = @intCast(dst);
            dst += n;
        }
    }
    @memcpy(arr_num_pool[0..dst], scratch[0..dst]);
    arr_num_pos = dst;
}

fn compactArrStrElems() void {
    var dst: usize = 0;
    const scratch: [*]StrRef = @ptrCast(@alignCast(&state_buf));
    for (0..array_count) |i| {
        if (arrays[i].is_str and arrays[i].total_elems > 0) {
            const n = arrays[i].total_elems;
            const src = arr_str_elems[arrays[i].data_off .. arrays[i].data_off + n];
            @memcpy(scratch[dst .. dst + n], src);
            arrays[i].data_off = @intCast(dst);
            dst += n;
        }
    }
    @memcpy(arr_str_elems[0..dst], scratch[0..dst]);
    arr_str_elem_pos = dst;
}

fn compactArrStrPool() void {
    var dst: usize = 0;
    for (0..array_count) |i| {
        if (arrays[i].is_str) {
            const base = arrays[i].data_off;
            for (0..arrays[i].total_elems) |k| {
                const e = &arr_str_elems[base + k];
                if (e.len > 0) {
                    const s = arr_str_pool[e.off .. e.off + e.len];
                    @memcpy(state_buf[dst .. dst + s.len], s);
                    e.off = @intCast(dst);
                    dst += s.len;
                } else {
                    e.off = 0;
                }
            }
        }
    }
    @memcpy(arr_str_pool[0..dst], state_buf[0..dst]);
    arr_str_pos = dst;
}

fn allocArrStr(bytes: []const u8) VmError!u32 {
    if (bytes.len == 0) return 0;
    if (arr_str_pos + bytes.len > arr_str_pool.len) {
        compactArrStrPool();
        if (arr_str_pos + bytes.len > arr_str_pool.len) return error.MemoryLimit;
    }
    const off: u32 = @intCast(arr_str_pos);
    @memcpy(arr_str_pool[arr_str_pos .. arr_str_pos + bytes.len], bytes);
    arr_str_pos += bytes.len;
    return off;
}

fn resolveArrayFlatIndex(arr: ArrayMeta, vals: []const Value) VmError!usize {
    if (vals.len != arr.ndims) return error.IndexError;
    if (vals[0].tag != .num or !math.isFinite(vals[0].num)) return error.IndexError;
    const idx0_f = @trunc(vals[0].num);
    if (idx0_f < 0.0 or idx0_f >= @as(f64, @floatFromInt(arr.dim0))) return error.IndexError;
    const idx0: usize = @intFromFloat(idx0_f);
    if (vals.len == 2) {
        if (vals[1].tag != .num or !math.isFinite(vals[1].num)) return error.IndexError;
        const idx1_f = @trunc(vals[1].num);
        if (idx1_f < 0.0 or idx1_f >= @as(f64, @floatFromInt(arr.dim1))) return error.IndexError;
        const idx1: usize = @intFromFloat(idx1_f);
        return idx0 * arr.dim1 + idx1;
    }
    return idx0;
}

// ---------- Expression Evaluator ----------

fn evalCall(e: Expr) VmError!Value {
    var vals: [64]Value = undefined;
    const argc: usize = e.arg_count;
    for (0..argc) |k| {
        vals[k] = try evalExpr(arg_pool[e.a + k]);
    }
    const v0: Value = if (argc >= 1) vals[0] else Value.fromNum(0.0);
    const v1: Value = if (argc >= 2) vals[1] else Value.fromNum(0.0);

    switch (e.builtin) {
        .joy => {
            const p = @trunc(try toNum(v0));
            return Value.fromNum(if (p == 0.0) @floatFromInt(joy_mask) else 0.0);
        },
        .up => {
            const p = @trunc(try toNum(v0));
            return Value.fromNum(if (p == 0.0 and (joy_mask & BTN_UP) != 0) 1.0 else 0.0);
        },
        .down => {
            const p = @trunc(try toNum(v0));
            return Value.fromNum(if (p == 0.0 and (joy_mask & BTN_DOWN) != 0) 1.0 else 0.0);
        },
        .left => {
            const p = @trunc(try toNum(v0));
            return Value.fromNum(if (p == 0.0 and (joy_mask & BTN_LEFT) != 0) 1.0 else 0.0);
        },
        .right => {
            const p = @trunc(try toNum(v0));
            return Value.fromNum(if (p == 0.0 and (joy_mask & BTN_RIGHT) != 0) 1.0 else 0.0);
        },
        .button => {
            const pad = @trunc(try toNum(v0));
            const b = @trunc(try toNum(v1));
            if (pad != 0.0) return Value.fromNum(0.0);
            const bit: u32 = if (b == 0.0) BTN_A else if (b == 1.0) BTN_B else 0;
            return Value.fromNum(if ((joy_mask & bit) != 0) 1.0 else 0.0);
        },
        .button_tap => {
            const pad = @trunc(try toNum(v0));
            const b = @trunc(try toNum(v1));
            if (pad != 0.0) return Value.fromNum(0.0);
            const bit: u32 = if (b == 0.0) BTN_A else if (b == 1.0) BTN_B else 0;
            return Value.fromNum(if ((joy_mask & bit) != 0 and (prev_joy_mask & bit) == 0) 1.0 else 0.0);
        },
        .peek => {
            const a_f = @trunc(try toNum(v0));
            if (math.isFinite(a_f) and a_f >= 0.0 and a_f < @as(f64, STORAGE_BYTES)) {
                return Value.fromNum(@floatFromInt(storage[@intFromFloat(a_f)]));
            }
            return Value.fromNum(0.0);
        },
        .abs => return Value.fromNum(try requireFiniteNum(@abs(try toNum(v0)))),
        .int_fn => return Value.fromNum(try requireFiniteNum(@floor(try toNum(v0)))),
        .sgn => {
            const v = try requireFiniteNum(try toNum(v0));
            return Value.fromNum(if (v > 0.0) 1.0 else if (v < 0.0) -1.0 else 0.0);
        },
        .sqr => {
            const v = try toNum(v0);
            if (!math.isFinite(v) or v < 0.0) return error.ValueError;
            return Value.fromNum(@sqrt(v));
        },
        .sin => return Value.fromNum(try requireFiniteNum(@sin(try toNum(v0)))),
        .cos => return Value.fromNum(try requireFiniteNum(@cos(try toNum(v0)))),
        .tan => return Value.fromNum(try requireFiniteNum(@tan(try toNum(v0)))),
        .min_fn => return Value.fromNum(try requireFiniteNum(@min(try toNum(v0), try toNum(v1)))),
        .max_fn => return Value.fromNum(try requireFiniteNum(@max(try toNum(v0), try toNum(v1)))),
        .len_fn => {
            if (argc == 0) return Value.fromNum(0.0);
            const sv = try toStrValue(v0);
            return Value.fromNum(@floatFromInt(sv.utf16_len));
        },
        .mid_s => {
            const sv = if (argc >= 1) try toStrValue(v0) else Value.fromSlice(src_str_pool[0..0], 0);
            const st_f = @trunc(if (argc >= 2) try toNum(v1) else 1.0);
            const start_u16: u32 = if (math.isFinite(st_f) and st_f > 1.0)
                @intFromFloat(@min(st_f - 1.0, @as(f64, @floatFromInt(sv.utf16_len))))
            else
                0;
            const len_u16: u32 = if (argc >= 3) blk: {
                const lf = @trunc(try toNum(vals[2]));
                if (!math.isFinite(lf) or lf <= 0.0) break :blk 0;
                break :blk @intFromFloat(@min(lf, @as(f64, @floatFromInt(sv.utf16_len))));
            } else sv.utf16_len;
            const end_u16 = @min(sv.utf16_len, start_u16 + len_u16);
            const res = sliceByUtf16(sv.slice(), start_u16, end_u16);
            if (res.u16_len > 32) try spendFuel((res.u16_len + 31) / 32);
            return Value.fromSlice(res.slice, res.u16_len);
        },
        .left_s => {
            const sv = if (argc >= 1) try toStrValue(v0) else Value.fromSlice(src_str_pool[0..0], 0);
            const nf = @trunc(if (argc >= 2) try toNum(v1) else 0.0);
            const n_u16: u32 = if (math.isFinite(nf) and nf > 0.0)
                @intFromFloat(@min(nf, @as(f64, @floatFromInt(sv.utf16_len))))
            else
                0;
            const res = sliceByUtf16(sv.slice(), 0, n_u16);
            if (res.u16_len > 32) try spendFuel((res.u16_len + 31) / 32);
            return Value.fromSlice(res.slice, res.u16_len);
        },
        .right_s => {
            const sv = if (argc >= 1) try toStrValue(v0) else Value.fromSlice(src_str_pool[0..0], 0);
            const nf = @trunc(if (argc >= 2) try toNum(v1) else 0.0);
            const n_u16: u32 = if (math.isFinite(nf) and nf > 0.0)
                @intFromFloat(@min(nf, @as(f64, @floatFromInt(sv.utf16_len))))
            else
                0;
            const start_u16 = sv.utf16_len - n_u16;
            const res = sliceByUtf16(sv.slice(), start_u16, sv.utf16_len);
            if (res.u16_len > 32) try spendFuel((res.u16_len + 31) / 32);
            return Value.fromSlice(res.slice, res.u16_len);
        },
        .str_s => {
            if (argc == 0) return Value.fromSlice(src_str_pool[0..0], 0);
            return toStrValue(v0);
        },
        .val_fn => {
            if (argc == 0) return Value.fromNum(0.0);
            const v = try toNum(v0);
            return Value.fromNum(if (math.isFinite(v)) v else 0.0);
        },
        .asc_fn => {
            if (argc == 0) return Value.fromNum(0.0);
            const sv = try toStrValue(v0);
            var it = Utf16Iter{ .bytes = sv.slice() };
            return Value.fromNum(if (it.next()) |u| @floatFromInt(u) else 0.0);
        },
        .chr_s => {
            const n = try toNum(v0);
            const code: u8 = if (math.isFinite(n)) blk: {
                const i = toJsI32(n) catch 0;
                break :blk @intCast(@as(u32, @bitCast(i)) & 0x7f);
            } else 0;
            const b = try allocTempStr(1);
            b[0] = code;
            return Value.fromSlice(b, 1);
        },
        .timer_fn => return Value.fromNum(@floatFromInt(frame_count)),
        .rnd_fn => {
            const n_f = @trunc(if (argc >= 1) try toNum(v0) else 1.0);
            if (!math.isFinite(n_f) or n_f <= 0.0) {
                return Value.fromNum(@as(f64, @floatFromInt(nextRng())) / 4294967296.0);
            }
            const m: u64 = @intFromFloat(@min(n_f + 1.0, 4294967296.0));
            return Value.fromNum(@floatFromInt(@as(u64, nextRng()) % m));
        },
        .none => {
            // Array read
            const name = srcSlice(e.str_off, e.str_len);
            const aidx = findArrayIdx(name, e.hash) orelse return error.UndefinedSymbol;
            const arr = arrays[aidx];
            const flat = try resolveArrayFlatIndex(arr, vals[0..argc]);
            if (arr.is_str) {
                const sr = arr_str_elems[arr.data_off + flat];
                return Value.fromSlice(arr_str_pool[sr.off .. sr.off + sr.len], sr.utf16_len);
            }
            return Value.fromNum(arr_num_pool[arr.data_off + flat]);
        },
    }
}

fn evalExpr(expr_idx: u16) VmError!Value {
    try spendFuel(1);
    const e = exprs[expr_idx];
    switch (e.kind) {
        .lit_num => return Value.fromNum(e.num),
        .lit_str => return Value.fromSlice(srcSlice(e.str_off, e.str_len), e.utf16_len),
        .const_timer => return Value.fromNum(@floatFromInt(frame_count)),
        .var_ref => return getVarValue(srcSlice(e.str_off, e.str_len), e.hash),
        .unary_neg => return Value.fromNum(try requireFiniteNum(-(try toNum(try evalExpr(e.a))))),
        .unary_pos => return Value.fromNum(try requireFiniteNum(try toNum(try evalExpr(e.a)))),
        .unary_not => return Value.fromNum(if ((try toNum(try evalExpr(e.a))) == 0.0) 1.0 else 0.0),
        .call => return evalCall(e),
        .bin_add => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            if (l.tag == .str or r.tag == .str) {
                const ls = try toStrValue(l);
                const rs = try toStrValue(r);
                const tot_u16 = ls.utf16_len + rs.utf16_len;
                if (tot_u16 > MAX_STRING_LEN) return error.MemoryLimit;
                if (tot_u16 > 32) try spendFuel((tot_u16 + 31) / 32);
                const out = try allocTempStr(ls.str_len + rs.str_len);
                @memcpy(out[0..ls.str_len], ls.slice());
                @memcpy(out[ls.str_len..], rs.slice());
                return Value.fromSlice(out, tot_u16);
            }
            return Value.fromNum(try requireFiniteNum((try toNum(l)) + (try toNum(r))));
        },
        .bin_sub => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            return Value.fromNum(try requireFiniteNum((try toNum(l)) - (try toNum(r))));
        },
        .bin_mul => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            return Value.fromNum(try requireFiniteNum((try toNum(l)) * (try toNum(r))));
        },
        .bin_div => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            const d = try toNum(r);
            if (d == 0.0) return error.DivisionByZero;
            return Value.fromNum(try requireFiniteNum((try toNum(l)) / d));
        },
        .bin_idiv => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            const d = @trunc(try toNum(r));
            if (d == 0.0) return error.DivisionByZero;
            return Value.fromNum(try requireFiniteNum(@trunc(@trunc(try toNum(l)) / d)));
        },
        .bin_mod => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            const d = try toNum(r);
            if (d == 0.0) return error.DivisionByZero;
            const lv = try toNum(l);
            return Value.fromNum(try requireFiniteNum(@rem(@rem(lv, d) + d, d)));
        },
        .bin_pow => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            return Value.fromNum(try requireFiniteNum(math.pow(f64, try toNum(l), try toNum(r))));
        },
        .bin_eq => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            if (l.tag != r.tag) return Value.fromNum(0.0);
            if (l.tag == .str) {
                try meterStrCmp(l, r);
                return Value.fromNum(if (std.mem.eql(u8, l.slice(), r.slice())) 1.0 else 0.0);
            }
            return Value.fromNum(if (l.num == r.num) 1.0 else 0.0);
        },
        .bin_neq => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            if (l.tag != r.tag) return Value.fromNum(1.0);
            if (l.tag == .str) {
                try meterStrCmp(l, r);
                return Value.fromNum(if (!std.mem.eql(u8, l.slice(), r.slice())) 1.0 else 0.0);
            }
            return Value.fromNum(if (l.num != r.num) 1.0 else 0.0);
        },
        .bin_lt, .bin_lte, .bin_gt, .bin_gte => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            if (l.tag == .str and r.tag == .str) {
                try meterStrCmp(l, r);
                const c = cmpUtf16(l.slice(), r.slice());
                const ok = switch (e.kind) {
                    .bin_lt => c < 0,
                    .bin_lte => c <= 0,
                    .bin_gt => c > 0,
                    .bin_gte => c >= 0,
                    else => false,
                };
                return Value.fromNum(if (ok) 1.0 else 0.0);
            }
            const a = try toNum(l);
            const b = try toNum(r);
            const ok = switch (e.kind) {
                .bin_lt => a < b,
                .bin_lte => a <= b,
                .bin_gt => a > b,
                .bin_gte => a >= b,
                else => false,
            };
            return Value.fromNum(if (ok) 1.0 else 0.0);
        },
        .bin_and => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            const li = try toJsI32(try toNum(l));
            const ri = try toJsI32(try toNum(r));
            return Value.fromNum(@floatFromInt(li & ri));
        },
        .bin_or => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            const li = try toJsI32(try toNum(l));
            const ri = try toJsI32(try toNum(r));
            return Value.fromNum(@floatFromInt(li | ri));
        },
        .bin_xor => {
            const l = try evalExpr(e.a);
            const r = try evalExpr(e.b);
            const li = try toJsI32(try toNum(l));
            const ri = try toJsI32(try toNum(r));
            return Value.fromNum(@floatFromInt(li ^ ri));
        },
    }
}

// ---------- Statement Executor ----------

fn execStmt(s: Stmt) VmError!bool {
    switch (s.op) {
        .cls => {
            try spendFuel(@max(@as(u32, 1), (FB_PIXELS + 63) / 64));
            const c = if (s.arg_count > 0) try clampCol(try evalExpr(arg_pool[s.arg_start])) else 0;
            @memset(&fb_idx, c);
            cursor_x = 0;
            cursor_y = 0;
            frame_dirty = true;
            rgba_dirty = true;
            pc += 1;
            return false;
        },
        .pal => {
            var vals: [8]Value = undefined;
            const n = @min(@as(usize, s.arg_count), 8);
            for (0..n) |k| vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
            const idx: usize = try clampCol(if (n >= 1) vals[0] else null);
            const r = @trunc(try toNum(if (n >= 2) vals[1] else Value.fromNum(0.0)));
            const g = @trunc(try toNum(if (n >= 3) vals[2] else Value.fromNum(0.0)));
            const b = @trunc(try toNum(if (n >= 4) vals[3] else Value.fromNum(0.0)));
            palette[idx * 3] = if (math.isFinite(r)) @intFromFloat(@max(0.0, @min(255.0, r))) else 0;
            palette[idx * 3 + 1] = if (math.isFinite(g)) @intFromFloat(@max(0.0, @min(255.0, g))) else 0;
            palette[idx * 3 + 2] = if (math.isFinite(b)) @intFromFloat(@max(0.0, @min(255.0, b))) else 0;
            frame_dirty = true;
            rgba_dirty = true;
            pc += 1;
            return false;
        },
        .ink => {
            if (s.arg_count > 0) ink = try clampCol(try evalExpr(arg_pool[s.arg_start]));
            pc += 1;
            return false;
        },
        .plot => {
            var vals: [8]Value = undefined;
            const n = @min(@as(usize, s.arg_count), 8);
            for (0..n) |k| vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
            try setPixel(
                if (n >= 1) vals[0] else Value.fromNum(math.nan(f64)),
                if (n >= 2) vals[1] else Value.fromNum(math.nan(f64)),
                if (n >= 3) vals[2] else null,
            );
            pc += 1;
            return false;
        },
        .line => {
            var vals: [8]Value = undefined;
            const n = @min(@as(usize, s.arg_count), 8);
            for (0..n) |k| vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
            try drawLine(
                if (n >= 1) vals[0] else Value.fromNum(math.nan(f64)),
                if (n >= 2) vals[1] else Value.fromNum(math.nan(f64)),
                if (n >= 3) vals[2] else Value.fromNum(math.nan(f64)),
                if (n >= 4) vals[3] else Value.fromNum(math.nan(f64)),
                if (n >= 5) vals[4] else null,
            );
            pc += 1;
            return false;
        },
        .box, .boxf => {
            var vals: [8]Value = undefined;
            const n = @min(@as(usize, s.arg_count), 8);
            for (0..n) |k| vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
            try drawBox(
                if (n >= 1) vals[0] else Value.fromNum(math.nan(f64)),
                if (n >= 2) vals[1] else Value.fromNum(math.nan(f64)),
                if (n >= 3) vals[2] else Value.fromNum(math.nan(f64)),
                if (n >= 4) vals[3] else Value.fromNum(math.nan(f64)),
                if (n >= 5) vals[4] else null,
                s.op == .boxf,
            );
            pc += 1;
            return false;
        },
        .text => {
            var vals: [8]Value = undefined;
            const n = @min(@as(usize, s.arg_count), 8);
            for (0..n) |k| vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
            try drawText(
                if (n >= 1) vals[0] else Value.fromNum(math.nan(f64)),
                if (n >= 2) vals[1] else Value.fromNum(math.nan(f64)),
                if (n >= 3) vals[2] else Value.fromSlice(src_str_pool[0..0], 0),
                if (n >= 4) vals[3] else null,
            );
            pc += 1;
            return false;
        },
        .locate => {
            var vals: [4]Value = undefined;
            const n = @min(@as(usize, s.arg_count), 4);
            for (0..n) |k| vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
            const lx = try toNum(if (n >= 1) vals[0] else Value.fromNum(0.0));
            const ly = try toNum(if (n >= 2) vals[1] else Value.fromNum(0.0));
            cursor_x = if (math.isFinite(lx)) @intFromFloat(@max(0.0, @min(@as(f64, @floatFromInt(MAX_CURSOR_X)), @trunc(lx)))) else 0;
            cursor_y = if (math.isFinite(ly)) @intFromFloat(@max(0.0, @min(@as(f64, @floatFromInt(MAX_CURSOR_Y)), @trunc(ly)))) else 0;
            pc += 1;
            return false;
        },
        .print => {
            const start_pos = temp_str_pos;
            var total_u16: u32 = 0;
            for (0..s.arg_count) |k| {
                if (k > 0) {
                    const sp = try allocTempStr(1);
                    sp[0] = ' ';
                    total_u16 += 1;
                }
                const ev = try toStrValue(try evalExpr(arg_pool[s.arg_start + k]));
                const dst = try allocTempStr(ev.str_len);
                @memcpy(dst, ev.slice());
                total_u16 += ev.utf16_len;
            }
            const joined = Value.fromSlice(temp_str_arena[start_pos..temp_str_pos], total_u16);
            try drawText(Value.fromNum(@floatFromInt(cursor_x * 4)), Value.fromNum(@floatFromInt(cursor_y * 6)), joined, null);
            cursor_x = 0;
            cursor_y = @mod(cursor_y + 1, MAX_CURSOR_Y);
            pc += 1;
            return false;
        },
        .poke => {
            var vals: [4]Value = undefined;
            const n = @min(@as(usize, s.arg_count), 4);
            for (0..n) |k| vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
            const af = @trunc(try toNum(if (n >= 1) vals[0] else Value.fromNum(0.0)));
            const vf = @trunc(try toNum(if (n >= 2) vals[1] else Value.fromNum(0.0)));
            if (math.isFinite(af) and af >= 0.0 and af < @as(f64, STORAGE_BYTES)) {
                const bv: u8 = if (math.isFinite(vf)) blk: {
                    const iv = toJsI32(vf) catch 0;
                    break :blk @intCast(@as(u32, @bitCast(iv)) & 0xff);
                } else 0;
                storage[@intFromFloat(af)] = bv;
            }
            pc += 1;
            return false;
        },
        .play => {
            var vals: [4]Value = undefined;
            const n = @min(@as(usize, s.arg_count), 4);
            for (0..n) |k| vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
            if (audio_count < MAX_AUDIO_EVENTS) {
                const vf = try toNum(if (n >= 1) vals[0] else Value.fromNum(0.0));
                const pf = try toNum(if (n >= 2) vals[1] else Value.fromNum(0.0));
                audio_events[audio_count] = .{
                    .voice = if (math.isFinite(vf)) toJsI32(vf) catch 0 else 0,
                    .pitch = if (math.isFinite(pf)) toJsI32(pf) catch 0 else 0,
                    .frame = frame_count,
                    .flags = 1,
                };
                audio_count += 1;
            }
            pc += 1;
            return false;
        },
        .wait_vbl => {
            pc += 1;
            wait_frames = if (s.jump0 > 0) s.jump0 - 1 else 0;
            return true;
        },
        .end_stmt => {
            halted = true;
            return true;
        },
        .goto_stmt => {
            pc = s.jump0;
            return false;
        },
        .gosub_stmt => {
            if (gosub_depth >= MAX_GOSUB_DEPTH) return error.StackOverflow;
            gosub_stack[gosub_depth] = pc + 1;
            gosub_depth += 1;
            pc = s.jump0;
            return false;
        },
        .return_stmt => {
            if (gosub_depth == 0) return error.StackUnderflow;
            gosub_depth -= 1;
            pc = gosub_stack[gosub_depth];
            return false;
        },
        .dim_stmt => {
            for (0..s.arg_count) |k| {
                const d = dim_decls[s.arg_start + k];
                const raw0 = try evalExpr(d.dim0_expr);
                if (raw0.tag != .num or !math.isFinite(raw0.num)) return error.MemoryLimit;
                const s0_f = @trunc(raw0.num) + 1.0;
                if (s0_f < 1.0 or s0_f > @as(f64, MAX_TOTAL_ARRAY_ELEMS)) return error.MemoryLimit;
                const d0: u32 = @intFromFloat(s0_f);
                var d1: u32 = 1;
                if (d.ndims == 2) {
                    const raw1 = try evalExpr(d.dim1_expr);
                    if (raw1.tag != .num or !math.isFinite(raw1.num)) return error.MemoryLimit;
                    const s1_f = @trunc(raw1.num) + 1.0;
                    if (s1_f < 1.0 or s1_f > @as(f64, MAX_TOTAL_ARRAY_ELEMS)) return error.MemoryLimit;
                    d1 = @intFromFloat(s1_f);
                }
                const size_u64 = @as(u64, d0) * @as(u64, d1);
                if (size_u64 > MAX_TOTAL_ARRAY_ELEMS) return error.MemoryLimit;
                const size: usize = @intCast(size_u64);

                const name = srcSlice(d.name_off, d.name_len);
                const prev_idx = findArrayIdx(name, d.name_hash);
                const prev_elems: usize = if (prev_idx) |pi| arrays[pi].total_elems else 0;
                const next_total = total_array_elems - prev_elems + size;
                if (next_total > MAX_TOTAL_ARRAY_ELEMS) return error.MemoryLimit;
                try spendFuel(@max(@as(u32, 1), @as(u32, @intCast((size + 7) / 8))));

                var a_slot: usize = undefined;
                if (prev_idx) |pi| {
                    if (arrays[pi].is_str) total_array_str_bytes -= arrays[pi].str_bytes;
                    // Zero out old array count before compaction so compaction doesn't copy dead elements
                    arrays[pi].total_elems = 0;
                    arrays[pi].str_bytes = 0;
                    a_slot = pi;
                } else {
                    if (array_count >= MAX_ARRAYS) return error.MemoryLimit;
                    if (arr_name_pos + name.len > arr_name_pool.len) return error.MemoryLimit;
                    const noff: u32 = @intCast(arr_name_pos);
                    @memcpy(arr_name_pool[arr_name_pos .. arr_name_pos + name.len], name);
                    arr_name_pos += name.len;
                    a_slot = array_count;
                    arrays[a_slot] = .{
                        .name_off = noff,
                        .name_len = @intCast(name.len),
                        .hash = d.name_hash,
                    };
                    array_count += 1;
                }

                var data_off: u32 = 0;
                if (d.is_str) {
                    if (arr_str_elem_pos + size > arr_str_elems.len) {
                        compactArrStrElems();
                        if (arr_str_elem_pos + size > arr_str_elems.len) return error.MemoryLimit;
                    }
                    data_off = @intCast(arr_str_elem_pos);
                    @memset(arr_str_elems[arr_str_elem_pos .. arr_str_elem_pos + size], StrRef{});
                    arr_str_elem_pos += size;
                } else {
                    if (arr_num_pos + size > arr_num_pool.len) {
                        compactArrNumPool();
                        if (arr_num_pos + size > arr_num_pool.len) return error.MemoryLimit;
                    }
                    data_off = @intCast(arr_num_pos);
                    @memset(arr_num_pool[arr_num_pos .. arr_num_pos + size], 0.0);
                    arr_num_pos += size;
                }

                total_array_elems = next_total;
                arrays[a_slot].ndims = d.ndims;
                arrays[a_slot].is_str = d.is_str;
                arrays[a_slot].dim0 = d0;
                arrays[a_slot].dim1 = d1;
                arrays[a_slot].total_elems = @intCast(size);
                arrays[a_slot].data_off = data_off;
                arrays[a_slot].str_bytes = 0;
            }
            pc += 1;
            return false;
        },
        .assign_stmt => {
            const val = try evalExpr(s.expr0);
            const name = srcSlice(s.str_off, s.str_len);
            if (s.flags == 0) {
                try setVar(name, s.hash, val);
            } else {
                const aidx = findArrayIdx(name, s.hash) orelse return error.UndefinedSymbol;
                var idx_vals: [16]Value = undefined;
                for (0..s.arg_count) |k| idx_vals[k] = try evalExpr(arg_pool[s.arg_start + k]);
                const flat = try resolveArrayFlatIndex(arrays[aidx], idx_vals[0..s.arg_count]);
                if (arrays[aidx].is_str) {
                    if (val.tag != .str) return error.TypeError;
                    if (val.utf16_len > MAX_STRING_LEN) return error.MemoryLimit;
                    if (val.utf16_len > 16) try spendFuel((val.utf16_len + 7) / 8);
                    const elem_ptr = &arr_str_elems[arrays[aidx].data_off + flat];
                    const prev_bytes: usize = elem_ptr.len;
                    const next_bytes: usize = val.str_len;
                    const next_arr_total = total_array_str_bytes - prev_bytes + next_bytes;
                    if (next_arr_total > MAX_ARRAY_STR_BYTES) return error.MemoryLimit;

                    // Copy out if compaction might relocate arr_str_pool
                    const s_bytes = val.slice();
                    var off: u32 = 0;
                    if (s_bytes.len > 0) {
                        if (arr_str_pos + s_bytes.len > arr_str_pool.len) {
                            const tmp = try allocTempStr(s_bytes.len);
                            @memcpy(tmp, s_bytes);
                            off = try allocArrStr(tmp);
                        } else {
                            off = @intCast(arr_str_pos);
                            @memcpy(arr_str_pool[arr_str_pos .. arr_str_pos + s_bytes.len], s_bytes);
                            arr_str_pos += s_bytes.len;
                        }
                    }
                    total_array_str_bytes = next_arr_total;
                    arrays[aidx].str_bytes = @intCast(@as(usize, arrays[aidx].str_bytes) - prev_bytes + next_bytes);
                    elem_ptr.* = .{ .off = off, .len = @intCast(next_bytes), .utf16_len = @intCast(val.utf16_len) };
                } else {
                    if (val.tag != .num or !math.isFinite(val.num)) return error.TypeError;
                    arr_num_pool[arrays[aidx].data_off + flat] = val.num;
                }
            }
            pc += 1;
            return false;
        },
        .if_inline => {
            const cond = (try toNum(try evalExpr(s.expr0))) != 0.0;
            if (cond) return execStmt(inline_stmts[s.expr1]);
            if (s.expr2 != NONE_U16) return execStmt(inline_stmts[s.expr2]);
            pc += 1;
            return false;
        },
        .if_block => {
            pc = if ((try toNum(try evalExpr(s.expr0))) != 0.0) pc + 1 else s.jump0;
            return false;
        },
        .elseif_stmt => {
            pc = s.jump1;
            return false;
        },
        .else_stmt => {
            pc = s.jump1;
            return false;
        },
        .endif_stmt => {
            pc += 1;
            return false;
        },
        .for_stmt => {
            const start = try requireFiniteNum(try toNum(try evalExpr(s.expr0)));
            const stop = try requireFiniteNum(try toNum(try evalExpr(s.expr1)));
            const step = if (s.expr2 != NONE_U16) try requireFiniteNum(try toNum(try evalExpr(s.expr2))) else 1.0;
            if (step == 0.0) return error.ValueError;
            const vn = srcSlice(s.str_off, s.str_len);
            try setVar(vn, s.hash, Value.fromNum(start));
            if ((step > 0.0 and start > stop) or (step < 0.0 and start < stop)) {
                pc = s.jump0 + 1;
            } else {
                if (for_depth >= MAX_LOOP_DEPTH) return error.StackOverflow;
                var f = ForFrame{
                    .var_name_len = @intCast(vn.len),
                    .var_hash = s.hash,
                    .stop = stop,
                    .step = step,
                    .start_idx = pc,
                    .end_idx = s.jump0,
                };
                @memcpy(f.var_name[0..vn.len], vn);
                for_stack[for_depth] = f;
                for_depth += 1;
                pc += 1;
            }
            return false;
        },
        .next_stmt => {
            if (for_depth == 0) return error.SyntaxError;
            const top = for_stack[for_depth - 1];
            const top_name = top.var_name[0..top.var_name_len];
            if (s.str_len > 0) {
                const sn = srcSlice(s.str_off, s.str_len);
                if (s.hash != top.var_hash or !std.mem.eql(u8, sn, top_name)) {
                    return error.NextMismatch;
                }
            }
            const cur = try toNum(getVarValue(top_name, top.var_hash));
            const next_val = try requireFiniteNum(cur + top.step);
            try setVar(top_name, top.var_hash, Value.fromNum(next_val));
            if ((top.step > 0.0 and next_val <= top.stop) or (top.step < 0.0 and next_val >= top.stop)) {
                pc = top.start_idx + 1;
            } else {
                for_depth -= 1;
                pc += 1;
            }
            return false;
        },
        .while_stmt => {
            if ((try toNum(try evalExpr(s.expr0))) == 0.0) {
                pc = s.jump0 + 1;
            } else {
                if (while_depth >= MAX_LOOP_DEPTH) return error.StackOverflow;
                while_stack[while_depth] = .{ .start_idx = pc, .end_idx = s.jump0 };
                while_depth += 1;
                pc += 1;
            }
            return false;
        },
        .wend_stmt => {
            if (while_depth == 0) return error.SyntaxError;
            while_depth -= 1;
            pc = while_stack[while_depth].start_idx;
            return false;
        },
        .do_stmt => {
            const m: LoopMod = @enumFromInt(s.flags);
            if (m == .while_mod and (try toNum(try evalExpr(s.expr0))) == 0.0) {
                pc = s.jump0 + 1;
            } else if (m == .until_mod and (try toNum(try evalExpr(s.expr0))) != 0.0) {
                pc = s.jump0 + 1;
            } else {
                if (do_depth >= MAX_LOOP_DEPTH) return error.StackOverflow;
                do_stack[do_depth] = .{ .start_idx = pc, .end_idx = s.jump0 };
                do_depth += 1;
                pc += 1;
            }
            return false;
        },
        .loop_stmt => {
            if (do_depth == 0) return error.SyntaxError;
            do_depth -= 1;
            const top = do_stack[do_depth];
            const m: LoopMod = @enumFromInt(s.flags);
            if (m == .while_mod and (try toNum(try evalExpr(s.expr0))) == 0.0) {
                pc += 1;
            } else if (m == .until_mod and (try toNum(try evalExpr(s.expr0))) != 0.0) {
                pc += 1;
            } else {
                pc = top.start_idx;
            }
            return false;
        },
        .exit_stmt => {
            const tgt: ExitTarget = @enumFromInt(s.flags);
            switch (tgt) {
                .for_t => {
                    if (for_depth == 0) return error.SyntaxError;
                    for_depth -= 1;
                    pc = for_stack[for_depth].end_idx + 1;
                },
                .while_t => {
                    if (while_depth == 0) return error.SyntaxError;
                    while_depth -= 1;
                    pc = while_stack[while_depth].end_idx + 1;
                },
                .do_t => {
                    if (do_depth == 0) return error.SyntaxError;
                    do_depth -= 1;
                    pc = do_stack[do_depth].end_idx + 1;
                },
            }
            return false;
        },
    }
}

fn execStep() VmError!bool {
    temp_str_pos = 0;
    const s = stmts[pc];
    if (s.op == .elseif_stmt) {
        pc = s.jump1;
        return false;
    }
    if (s.op == .if_block) {
        if ((try toNum(try evalExpr(s.expr0))) != 0.0) {
            pc += 1;
            return false;
        }
        var target = s.jump0;
        while (target < stmt_count and stmts[target].op == .elseif_stmt) {
            const br = stmts[target];
            if ((try toNum(try evalExpr(br.expr0))) != 0.0) {
                pc = target + 1;
                return false;
            }
            target = br.jump0;
        }
        pc = target;
        return false;
    }
    return execStmt(s);
}

fn runFrameInternal(fuel_limit: u32) u32 {
    if (!loaded) return @intFromEnum(ErrCode.invalid_input);
    if (halted) return if (last_error != 0) last_error else @intFromEnum(ErrCode.halted);
    if (wait_frames > 0) {
        wait_frames -= 1;
        frame_count += 1;
        prev_joy_mask = joy_mask;
        return 0;
    }
    max_fuel = if (fuel_limit > 0) fuel_limit else 250_000;
    fuel_used = 0;
    while (pc < stmt_count) {
        spendFuel(1) catch |err| {
            halted = true;
            last_error = errToCode(err);
            return last_error;
        };
        const yielded = execStep() catch |err| {
            halted = true;
            last_error = errToCode(err);
            return last_error;
        };
        if (yielded) break;
    }
    if (wait_frames == 0 and pc >= stmt_count) halted = true;
    frame_count += 1;
    prev_joy_mask = joy_mask;
    last_error = 0;
    return 0;
}

// ---------- Binary State Save / Load ----------

const StateWriter = struct {
    pos: usize = 0,
    fn writeBytes(self: *StateWriter, b: []const u8) bool {
        if (self.pos + b.len > state_buf.len) return false;
        @memcpy(state_buf[self.pos .. self.pos + b.len], b);
        self.pos += b.len;
        return true;
    }
    fn writeU8(self: *StateWriter, v: u8) bool {
        if (self.pos + 1 > state_buf.len) return false;
        state_buf[self.pos] = v;
        self.pos += 1;
        return true;
    }
    fn writeU16(self: *StateWriter, v: u16) bool {
        var b: [2]u8 = undefined;
        std.mem.writeInt(u16, &b, v, .little);
        return self.writeBytes(&b);
    }
    fn writeU32(self: *StateWriter, v: u32) bool {
        var b: [4]u8 = undefined;
        std.mem.writeInt(u32, &b, v, .little);
        return self.writeBytes(&b);
    }
    fn writeI32(self: *StateWriter, v: i32) bool {
        var b: [4]u8 = undefined;
        std.mem.writeInt(i32, &b, v, .little);
        return self.writeBytes(&b);
    }
    fn writeF64(self: *StateWriter, v: f64) bool {
        var b: [8]u8 = undefined;
        std.mem.writeInt(u64, &b, @bitCast(v), .little);
        return self.writeBytes(&b);
    }
};

const StateReader = struct {
    len: usize,
    pos: usize = 0,
    fn readBytes(self: *StateReader, n: usize) ?[]const u8 {
        if (self.pos + n > self.len) return null;
        const s = state_buf[self.pos .. self.pos + n];
        self.pos += n;
        return s;
    }
    fn readU8(self: *StateReader) ?u8 {
        if (self.pos + 1 > self.len) return null;
        const v = state_buf[self.pos];
        self.pos += 1;
        return v;
    }
    fn readU16(self: *StateReader) ?u16 {
        const b = self.readBytes(2) orelse return null;
        return std.mem.readInt(u16, b[0..2], .little);
    }
    fn readU32(self: *StateReader) ?u32 {
        const b = self.readBytes(4) orelse return null;
        return std.mem.readInt(u32, b[0..4], .little);
    }
    fn readI32(self: *StateReader) ?i32 {
        const b = self.readBytes(4) orelse return null;
        return std.mem.readInt(i32, b[0..4], .little);
    }
    fn readF64(self: *StateReader) ?f64 {
        const b = self.readBytes(8) orelse return null;
        return @bitCast(std.mem.readInt(u64, b[0..8], .little));
    }
};

fn saveStateInternal() u32 {
    if (!loaded) return 0;
    var w = StateWriter{};
    if (!w.writeBytes("LNX1")) return 0;
    if (!w.writeU32(pc)) return 0;
    if (!w.writeU32(frame_count)) return 0;
    if (!w.writeU32(wait_frames)) return 0;
    if (!w.writeU32(rng_state)) return 0;
    if (!w.writeU8(ink)) return 0;
    if (!w.writeU8(@intCast(cursor_x))) return 0;
    if (!w.writeU8(@intCast(cursor_y))) return 0;
    if (!w.writeU8(@intCast(joy_mask & 0xff))) return 0;
    if (!w.writeU8(@intCast(prev_joy_mask & 0xff))) return 0;
    if (!w.writeU8(if (halted) 1 else 0)) return 0;
    if (!w.writeU16(0)) return 0;
    if (!w.writeU16(@intCast(var_count))) return 0;
    if (!w.writeU16(@intCast(array_count))) return 0;
    if (!w.writeU8(@intCast(for_depth))) return 0;
    if (!w.writeU8(@intCast(while_depth))) return 0;
    if (!w.writeU8(@intCast(do_depth))) return 0;
    if (!w.writeU8(@intCast(gosub_depth))) return 0;
    if (!w.writeU16(@intCast(audio_count))) return 0;
    if (!w.writeU16(0)) return 0;

    if (!w.writeBytes(&fb_idx)) return 0;
    if (!w.writeBytes(&palette)) return 0;
    if (!w.writeBytes(&storage)) return 0;

    for (0..var_count) |i| {
        const v = vars[i];
        const nm = varNameSlice(v);
        if (!w.writeU16(@intCast(nm.len))) return 0;
        if (!w.writeBytes(nm)) return 0;
        if (v.tag == .num) {
            if (!w.writeU8(0)) return 0;
            if (!w.writeF64(v.num)) return 0;
        } else {
            if (!w.writeU8(1)) return 0;
            if (!w.writeU16(v.str.len)) return 0;
            if (!w.writeBytes(var_str_pool[v.str.off .. v.str.off + v.str.len])) return 0;
        }
    }

    for (0..array_count) |i| {
        const a = arrays[i];
        const nm = arrNameSlice(a);
        if (!w.writeU16(@intCast(nm.len))) return 0;
        if (!w.writeBytes(nm)) return 0;
        if (!w.writeU8(if (a.is_str) 1 else 0)) return 0;
        if (!w.writeU8(a.ndims)) return 0;
        if (!w.writeU32(a.dim0)) return 0;
        if (!w.writeU32(a.dim1)) return 0;
        if (a.is_str) {
            for (0..a.total_elems) |k| {
                const sr = arr_str_elems[a.data_off + k];
                if (!w.writeU16(sr.len)) return 0;
                if (!w.writeBytes(arr_str_pool[sr.off .. sr.off + sr.len])) return 0;
            }
        } else {
            for (0..a.total_elems) |k| {
                if (!w.writeF64(arr_num_pool[a.data_off + k])) return 0;
            }
        }
    }

    for (0..for_depth) |i| {
        const f = for_stack[i];
        if (!w.writeU16(f.var_name_len)) return 0;
        if (!w.writeBytes(f.var_name[0..f.var_name_len])) return 0;
        if (!w.writeF64(f.stop)) return 0;
        if (!w.writeF64(f.step)) return 0;
        if (!w.writeU32(f.start_idx)) return 0;
        if (!w.writeU32(f.end_idx)) return 0;
    }
    for (0..while_depth) |i| {
        if (!w.writeU32(while_stack[i].start_idx)) return 0;
        if (!w.writeU32(while_stack[i].end_idx)) return 0;
    }
    for (0..do_depth) |i| {
        if (!w.writeU32(do_stack[i].start_idx)) return 0;
        if (!w.writeU32(do_stack[i].end_idx)) return 0;
    }
    for (0..gosub_depth) |i| {
        if (!w.writeU32(gosub_stack[i])) return 0;
    }
    for (0..audio_count) |i| {
        if (!w.writeI32(audio_events[i].voice)) return 0;
        if (!w.writeI32(audio_events[i].pitch)) return 0;
        if (!w.writeU32(audio_events[i].frame)) return 0;
    }

    state_len = @intCast(w.pos);
    return state_len;
}

fn loadStateInternal(len: u32) u32 {
    if (!loaded or len == 0 or len > state_buf.len) return 0;
    var r = StateReader{ .len = len };
    const magic = r.readBytes(4) orelse return 0;
    if (!std.mem.eql(u8, magic, "LNX1")) return 0;

    const n_pc = r.readU32() orelse return 0;
    const n_fc = r.readU32() orelse return 0;
    const n_wf = r.readU32() orelse return 0;
    const n_rng = r.readU32() orelse return 0;
    const n_ink = r.readU8() orelse return 0;
    const n_cx = r.readU8() orelse return 0;
    const n_cy = r.readU8() orelse return 0;
    const n_joy = r.readU8() orelse return 0;
    const n_pjoy = r.readU8() orelse return 0;
    const n_halt = r.readU8() orelse return 0;
    _ = r.readU16() orelse return 0;
    const n_vars = r.readU16() orelse return 0;
    const n_arrs = r.readU16() orelse return 0;
    const n_for = r.readU8() orelse return 0;
    const n_while = r.readU8() orelse return 0;
    const n_do = r.readU8() orelse return 0;
    const n_gosub = r.readU8() orelse return 0;
    const n_audio = r.readU16() orelse return 0;
    _ = r.readU16() orelse return 0;

    if (n_pc > stmt_count or n_wf > MAX_WAIT_FRAMES or n_ink > 15 or
        n_cx > MAX_CURSOR_X or n_cy > MAX_CURSOR_Y or
        n_vars > MAX_VARS or n_arrs > MAX_ARRAYS or
        n_for > MAX_LOOP_DEPTH or n_while > MAX_LOOP_DEPTH or n_do > MAX_LOOP_DEPTH or
        n_gosub > MAX_GOSUB_DEPTH or n_audio > MAX_AUDIO_EVENTS)
    {
        return 0;
    }

    const n_fb = r.readBytes(FB_PIXELS) orelse return 0;
    for (n_fb) |px| {
        if (px >= 16) return 0;
    }
    const n_pal = r.readBytes(PALETTE_BYTES) orelse return 0;
    const n_sto = r.readBytes(STORAGE_BYTES) orelse return 0;

    // Validate variable, array, stack, and audio sections before mutating live state!
    const vars_pos = r.pos;
    var check_var_bytes: usize = 0;
    var check_var_name_bytes: usize = 0;
    for (0..n_vars) |_| {
        const nl = r.readU16() orelse return 0;
        if (nl == 0 or nl > MAX_STRING_LEN) return 0;
        _ = r.readBytes(nl) orelse return 0;
        check_var_name_bytes += nl;
        const tag = r.readU8() orelse return 0;
        if (tag == 0) {
            const v = r.readF64() orelse return 0;
            if (!math.isFinite(v)) return 0;
        } else if (tag == 1) {
            const sl = r.readU16() orelse return 0;
            const sb = r.readBytes(sl) orelse return 0;
            if (utf16Len(sb) > MAX_STRING_LEN) return 0;
            check_var_bytes += sl;
        } else return 0;
    }
    if (check_var_bytes > MAX_VAR_STR_BYTES or check_var_name_bytes > var_name_pool.len) return 0;

    var check_arr_elems: usize = 0;
    var check_arr_str_bytes: usize = 0;
    var check_arr_name_bytes: usize = 0;
    for (0..n_arrs) |_| {
        const nl = r.readU16() orelse return 0;
        if (nl == 0 or nl > MAX_STRING_LEN) return 0;
        _ = r.readBytes(nl) orelse return 0;
        check_arr_name_bytes += nl;
        const is_s = r.readU8() orelse return 0;
        const nd = r.readU8() orelse return 0;
        const d0 = r.readU32() orelse return 0;
        const d1 = r.readU32() orelse return 0;
        if (nd < 1 or nd > 2 or d0 < 1 or d0 > MAX_TOTAL_ARRAY_ELEMS) return 0;
        if (nd == 2 and (d1 < 1 or d1 > MAX_TOTAL_ARRAY_ELEMS)) return 0;
        const tot: u64 = if (nd == 2) @as(u64, d0) * @as(u64, d1) else @as(u64, d0);
        if (tot > MAX_TOTAL_ARRAY_ELEMS) return 0;
        check_arr_elems += @intCast(tot);
        if (check_arr_elems > MAX_TOTAL_ARRAY_ELEMS) return 0;
        if (is_s == 1) {
            for (0..@as(usize, @intCast(tot))) |_| {
                const sl = r.readU16() orelse return 0;
                const sb = r.readBytes(sl) orelse return 0;
                if (utf16Len(sb) > MAX_STRING_LEN) return 0;
                check_arr_str_bytes += sl;
                if (check_arr_str_bytes > MAX_ARRAY_STR_BYTES) return 0;
            }
        } else if (is_s == 0) {
            for (0..@as(usize, @intCast(tot))) |_| {
                const v = r.readF64() orelse return 0;
                if (!math.isFinite(v)) return 0;
            }
        } else return 0;
    }
    if (check_arr_name_bytes > arr_name_pool.len) return 0;

    for (0..n_for) |_| {
        const nl = r.readU16() orelse return 0;
        if (nl == 0 or nl > MAX_IDENT_LEN) return 0;
        _ = r.readBytes(nl) orelse return 0;
        const stop = r.readF64() orelse return 0;
        const step = r.readF64() orelse return 0;
        const si = r.readU32() orelse return 0;
        const ei = r.readU32() orelse return 0;
        if (!math.isFinite(stop) or !math.isFinite(step) or step == 0.0 or si >= stmt_count or ei >= stmt_count or si > ei) return 0;
    }
    for (0..n_while) |_| {
        const si = r.readU32() orelse return 0;
        const ei = r.readU32() orelse return 0;
        if (si >= stmt_count or ei >= stmt_count or si > ei) return 0;
    }
    for (0..n_do) |_| {
        const si = r.readU32() orelse return 0;
        const ei = r.readU32() orelse return 0;
        if (si >= stmt_count or ei >= stmt_count or si > ei) return 0;
    }
    for (0..n_gosub) |_| {
        const rp = r.readU32() orelse return 0;
        if (rp > stmt_count) return 0;
    }
    for (0..n_audio) |_| {
        _ = r.readI32() orelse return 0;
        _ = r.readI32() orelse return 0;
        _ = r.readU32() orelse return 0;
    }

    // All validated! Now commit atomically.
    @memcpy(&fb_idx, n_fb);
    @memcpy(&palette, n_pal);
    @memcpy(&storage, n_sto);

    r.pos = vars_pos;
    var_count = n_vars;
    var_name_pos = 0;
    var_str_pos = 0;
    total_var_str_bytes = 0;
    for (0..n_vars) |i| {
        const nl = r.readU16().?;
        const nm = r.readBytes(nl).?;
        const noff: u32 = @intCast(var_name_pos);
        @memcpy(var_name_pool[var_name_pos .. var_name_pos + nl], nm);
        var_name_pos += nl;
        const tag = r.readU8().?;
        vars[i] = .{
            .name_off = noff,
            .name_len = nl,
            .hash = fnv1a(nm),
            .tag = if (tag == 0) .num else .str,
        };
        if (tag == 0) {
            vars[i].num = r.readF64().?;
        } else {
            const sl = r.readU16().?;
            const sb = r.readBytes(sl).?;
            const soff: u32 = @intCast(var_str_pos);
            @memcpy(var_str_pool[var_str_pos .. var_str_pos + sl], sb);
            var_str_pos += sl;
            total_var_str_bytes += sl;
            vars[i].str = .{ .off = soff, .len = sl, .utf16_len = @intCast(utf16Len(sb)) };
        }
    }

    array_count = n_arrs;
    arr_name_pos = 0;
    arr_num_pos = 0;
    arr_str_elem_pos = 0;
    arr_str_pos = 0;
    total_array_elems = 0;
    total_array_str_bytes = 0;
    for (0..n_arrs) |i| {
        const nl = r.readU16().?;
        const nm = r.readBytes(nl).?;
        const noff: u32 = @intCast(arr_name_pos);
        @memcpy(arr_name_pool[arr_name_pos .. arr_name_pos + nl], nm);
        arr_name_pos += nl;
        const is_s = r.readU8().? == 1;
        const nd = r.readU8().?;
        const d0 = r.readU32().?;
        const d1 = r.readU32().?;
        const tot: u32 = if (nd == 2) d0 * d1 else d0;
        total_array_elems += tot;
        if (is_s) {
            const doff: u32 = @intCast(arr_str_elem_pos);
            var a_bytes: u32 = 0;
            for (0..tot) |k| {
                const sl = r.readU16().?;
                const sb = r.readBytes(sl).?;
                const soff: u32 = @intCast(arr_str_pos);
                @memcpy(arr_str_pool[arr_str_pos .. arr_str_pos + sl], sb);
                arr_str_pos += sl;
                a_bytes += sl;
                total_array_str_bytes += sl;
                arr_str_elems[doff + k] = .{ .off = soff, .len = sl, .utf16_len = @intCast(utf16Len(sb)) };
            }
            arr_str_elem_pos += tot;
            arrays[i] = .{
                .name_off = noff,
                .name_len = nl,
                .ndims = nd,
                .is_str = true,
                .hash = fnv1a(nm),
                .dim0 = d0,
                .dim1 = d1,
                .total_elems = tot,
                .data_off = doff,
                .str_bytes = a_bytes,
            };
        } else {
            const doff: u32 = @intCast(arr_num_pos);
            for (0..tot) |k| {
                arr_num_pool[doff + k] = r.readF64().?;
            }
            arr_num_pos += tot;
            arrays[i] = .{
                .name_off = noff,
                .name_len = nl,
                .ndims = nd,
                .is_str = false,
                .hash = fnv1a(nm),
                .dim0 = d0,
                .dim1 = d1,
                .total_elems = tot,
                .data_off = doff,
                .str_bytes = 0,
            };
        }
    }

    for_depth = n_for;
    for (0..n_for) |i| {
        const nl = r.readU16().?;
        const nm = r.readBytes(nl).?;
        var f = ForFrame{
            .var_name_len = nl,
            .var_hash = fnv1a(nm),
            .stop = r.readF64().?,
            .step = r.readF64().?,
            .start_idx = r.readU32().?,
            .end_idx = r.readU32().?,
        };
        @memcpy(f.var_name[0..nl], nm);
        for_stack[i] = f;
    }
    while_depth = n_while;
    for (0..n_while) |i| {
        while_stack[i] = .{ .start_idx = r.readU32().?, .end_idx = r.readU32().? };
    }
    do_depth = n_do;
    for (0..n_do) |i| {
        do_stack[i] = .{ .start_idx = r.readU32().?, .end_idx = r.readU32().? };
    }
    gosub_depth = n_gosub;
    for (0..n_gosub) |i| {
        gosub_stack[i] = r.readU32().?;
    }
    audio_count = n_audio;
    for (0..n_audio) |i| {
        audio_events[i] = .{
            .voice = r.readI32().?,
            .pitch = r.readI32().?,
            .frame = r.readU32().?,
            .flags = 1,
        };
    }

    pc = n_pc;
    frame_count = n_fc;
    wait_frames = n_wf;
    rng_state = n_rng;
    ink = n_ink;
    cursor_x = n_cx;
    cursor_y = n_cy;
    joy_mask = n_joy;
    prev_joy_mask = n_pjoy;
    halted = n_halt != 0;
    frame_dirty = true;
    rgba_dirty = true;
    last_error = 0;
    return 1;
}

// ---------- Exported ABI (plaza_abi_version() == 1) ----------

pub export fn plaza_abi_version() u32 {
    return 1;
}

pub export fn lowres_nx_reset() void {
    if (loaded) {
        resetRuntimeStateOnly();
    } else {
        loaded = false;
        resetRuntimeStateOnly();
    }
}

pub export fn lowres_nx_load_rom(len: u32) u32 {
    parseAndLoadRom(len) catch |err| {
        last_error = errToCode(err);
        return last_error;
    };
    return 0;
}

pub export fn lowres_nx_run_frame(fuel_limit: u32) u32 {
    return runFrameInternal(fuel_limit);
}

pub export fn lowres_nx_step(fuel_limit: u32) u32 {
    return runFrameInternal(fuel_limit);
}

pub export fn lowres_nx_step_instruction(fuel_limit: u32) u32 {
    return runFrameInternal(fuel_limit);
}

pub export fn lowres_nx_set_input(mask: u32) void {
    joy_mask = mask & 0xff;
}

pub export fn lowres_nx_render_rgba() void {
    if (!rgba_dirty) return;
    for (0..FB_PIXELS) |i| {
        const p: usize = @as(usize, fb_idx[i] & 15) * 3;
        const o = i * 4;
        fb_rgba[o] = palette[p];
        fb_rgba[o + 1] = palette[p + 1];
        fb_rgba[o + 2] = palette[p + 2];
        fb_rgba[o + 3] = 255;
    }
    rgba_dirty = false;
}

pub export fn lowres_nx_get_fb_ptr() usize {
    return @intFromPtr(&fb_rgba);
}

pub export fn lowres_nx_get_fb_len() u32 {
    return FB_RGBA_BYTES;
}

pub export fn lowres_nx_get_fb_idx_ptr() usize {
    return @intFromPtr(&fb_idx);
}

pub export fn lowres_nx_get_palette_ptr() usize {
    return @intFromPtr(&palette);
}

pub export fn lowres_nx_get_rom_ptr() usize {
    return @intFromPtr(&rom_buf);
}

pub export fn lowres_nx_get_rom_cap() u32 {
    return MAX_ROM_BYTES;
}

pub export fn lowres_nx_get_storage_ptr() usize {
    return @intFromPtr(&storage);
}

pub export fn lowres_nx_get_storage_len() u32 {
    return STORAGE_BYTES;
}

pub export fn lowres_nx_get_audio_ptr() usize {
    return @intFromPtr(&audio_events);
}

pub export fn lowres_nx_get_audio_count() u32 {
    return audio_count;
}

pub export fn lowres_nx_get_state_ptr() usize {
    return @intFromPtr(&state_buf);
}

pub export fn lowres_nx_get_state_len() u32 {
    return state_len;
}

pub export fn lowres_nx_get_state_cap() u32 {
    return state_buf.len;
}

pub export fn lowres_nx_save_state() u32 {
    return saveStateInternal();
}

pub export fn lowres_nx_load_state(len: u32) u32 {
    return loadStateInternal(len);
}

pub export fn lowres_nx_get_pc() u32 {
    return pc;
}

pub export fn lowres_nx_get_stmt_count() u32 {
    return stmt_count;
}

pub export fn lowres_nx_get_gosub_depth() u32 {
    return gosub_depth;
}

pub export fn lowres_nx_get_for_depth() u32 {
    return for_depth;
}

pub export fn lowres_nx_get_ink() u32 {
    return ink;
}

pub export fn lowres_nx_get_cursor_x() i32 {
    return cursor_x;
}

pub export fn lowres_nx_get_cursor_y() i32 {
    return cursor_y;
}

pub export fn lowres_nx_get_joy_mask() u32 {
    return joy_mask;
}

pub export fn lowres_nx_get_wait_frames() u32 {
    return wait_frames;
}

pub export fn lowres_nx_get_frame_count() u32 {
    return frame_count;
}

pub export fn lowres_nx_get_fuel_used() u32 {
    return fuel_used;
}

pub export fn lowres_nx_get_var_count() u32 {
    return var_count;
}

pub export fn lowres_nx_get_halted() u32 {
    return if (halted) 1 else 0;
}

pub export fn lowres_nx_get_frame_dirty() u32 {
    return if (frame_dirty) 1 else 0;
}

pub export fn lowres_nx_clear_frame_dirty() void {
    frame_dirty = false;
}

pub export fn lowres_nx_get_last_error() u32 {
    return last_error;
}

pub export fn lowres_nx_read_byte(offset: u32) u32 {
    if (offset < FB_PIXELS) return fb_idx[offset];
    if (offset < FB_PIXELS + PALETTE_BYTES) return palette[offset - FB_PIXELS];
    if (offset < FB_PIXELS + PALETTE_BYTES + STORAGE_BYTES) return storage[offset - FB_PIXELS - PALETTE_BYTES];
    return 0;
}
