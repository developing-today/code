//! Clean-room zero-allocator Lua subset interpreter for wasm32-freestanding.
//! Shared across TIC-80 (`lua53`), PICO-8 (`pico8`), and LIKO-12 (`liko12`).
//! Zero imports, zero heap allocator — all pools live in fixed static BSS.

const std = @import("std");

pub const Dialect = enum {
    liko12,
    lua53,
    pico8,
};

pub const Config = struct {
    dialect: Dialect,
    max_tokens: u32 = 65536,
    max_ast_nodes: u32 = 24576,
    max_node_lists: u32 = 32768,
    max_funcs: u32 = 1024,
    max_ast_depth: u16 = 64,
    max_call_depth: u16 = 64,
    max_ident_len: u16 = 256,
    max_string_len: u32 = 16384,
    max_strings: u32 = 8192,
    str_arena_bytes: u32 = 1024 * 1024,
    max_tables: u32 = 4096,
    max_table_entries: u32 = 4096,
    max_total_entries: u32 = 16384,
    max_envs: u32 = 4096,
    max_env_vars: u32 = 16384,
    max_closures: u32 = 4096,
    max_varargs: u32 = 8192,
    strict_finite_math: bool = false,
    error_on_div_zero: bool = false,
    lexical_closures: bool = true,
    multi_return: bool = true,
    check_forbidden_globals: bool = false,
};

pub const ErrCode = enum(u32) {
    ok = 0,
    syntax_error = 1,
    ast_depth = 2,
    token_limit = 3,
    forbidden_api = 4,
    fuel_exhausted = 5,
    alloc_limit = 6,
    memory_limit = 7,
    string_limit = 8,
    missing_format_arg = 9,
    numeric_overflow = 10,
    division_by_zero = 11,
    value_error = 12,
    type_error = 13,
    readonly_stdlib = 14,
    stack_overflow = 15,
    runtime_error = 16,
    memory_limit_exceeded = 17,
    call_depth_exceeded = 18,
};

pub const Tag = enum(u8) {
    nil = 0,
    boolean = 1,
    number = 2,
    string = 3,
    table = 4,
    func = 5,
    native = 6,
    iter = 7,
};

pub const Value = struct {
    tag: Tag = .nil,
    pad: u24 = 0,
    payload: u64 = 0,

    pub const nil = Value{ .tag = .nil, .payload = 0 };

    pub inline fn fromBool(b: bool) Value {
        return .{ .tag = .boolean, .payload = if (b) 1 else 0 };
    }
    pub inline fn fromNum(n: f64) Value {
        const norm: f64 = if (n == 0.0) 0.0 else n;
        return .{ .tag = .number, .payload = @bitCast(norm) };
    }
    pub inline fn fromStr(id: u32) Value {
        return .{ .tag = .string, .payload = id };
    }
    pub inline fn fromTable(id: u32) Value {
        return .{ .tag = .table, .payload = id };
    }
    pub inline fn fromFunc(closure_id: u32) Value {
        return .{ .tag = .func, .payload = closure_id };
    }
    pub inline fn fromNative(native_id: u32) Value {
        return .{ .tag = .native, .payload = native_id };
    }
    pub inline fn fromIter(mode: u8, table_id: u32) Value {
        return .{ .tag = .iter, .payload = (@as(u64, mode) << 32) | table_id };
    }

    pub inline fn asBool(self: Value) bool {
        return self.payload != 0;
    }
    pub inline fn asNum(self: Value) f64 {
        return @bitCast(self.payload);
    }
    pub inline fn asU32(self: Value) u32 {
        return @truncate(self.payload);
    }
    pub inline fn isTruthy(self: Value) bool {
        return switch (self.tag) {
            .nil => false,
            .boolean => self.payload != 0,
            else => true,
        };
    }
};

pub const MultiVal = struct {
    vals: [8]Value = [_]Value{Value.nil} ** 8,
    len: u32 = 0,

    pub fn empty() MultiVal {
        return .{ .len = 0 };
    }
    pub fn one(v: Value) MultiVal {
        var m = MultiVal{ .len = 1 };
        m.vals[0] = v;
        return m;
    }
    pub fn first(self: MultiVal) Value {
        return if (self.len > 0) self.vals[0] else Value.nil;
    }
};

pub const TokKind = enum(u8) {
    eof = 0,
    ident,
    number,
    string,
    // Keywords
    kw_and,
    kw_break,
    kw_do,
    kw_else,
    kw_elseif,
    kw_end,
    kw_false,
    kw_for,
    kw_function,
    kw_if,
    kw_in,
    kw_local,
    kw_nil,
    kw_not,
    kw_or,
    kw_repeat,
    kw_return,
    kw_then,
    kw_true,
    kw_until,
    kw_while,
    // Operators & punctuation
    plus,
    minus,
    star,
    slash,
    slashslash,
    backslash,
    percent,
    caret,
    hash,
    amp,
    tilde,
    pipe,
    caretcaret,
    lshift,
    rshift,
    eq,
    eqeq,
    neq,
    lt,
    le,
    gt,
    ge,
    lparen,
    rparen,
    lbrace,
    rbrace,
    lbracket,
    rbracket,
    semi,
    colon,
    comma,
    dot,
    dotdot,
    dotdotdot,
    // PICO-8 compound assignment operators
    plus_eq,
    minus_eq,
    star_eq,
    slash_eq,
    percent_eq,
    dotdot_eq,
    backslash_eq,
    amp_eq,
    pipe_eq,
    caretcaret_eq,
    lshift_eq,
    rshift_eq,
};

pub const Token = struct {
    start: u32 = 0,
    len: u16 = 0,
    line: u16 = 1,
    kind: TokKind = .eof,
    flags: u8 = 0,
};

pub const NodeKind = enum(u8) {
    none = 0,
    // Expressions
    e_nil,
    e_bool,
    e_num,
    e_str,
    e_ident,
    e_vararg,
    e_unary,
    e_binary,
    e_index,
    e_field,
    e_call,
    e_method_call,
    e_table,
    e_func,
    e_paren,
    // Statements
    s_block,
    s_local,
    s_assign,
    s_compound_assign,
    s_if,
    s_while,
    s_repeat,
    s_for_num,
    s_for_in,
    s_return,
    s_break,
    s_call_stmt,
    s_local_func,
    s_func_decl,
};

pub const BinOp = enum(u8) {
    add,
    sub,
    mul,
    div,
    idiv,
    mod,
    pow,
    concat,
    eq,
    neq,
    lt,
    le,
    gt,
    ge,
    l_and,
    l_or,
    b_and,
    b_or,
    b_xor,
    shl,
    shr,
};

pub const UnOp = enum(u8) {
    neg,
    l_not,
    len,
    b_not,
};

pub const AstNode = struct {
    kind: NodeKind = .none,
    op: u8 = 0,
    aux: u16 = 0,
    a: u32 = 0,
    b: u32 = 0,
    c: u32 = 0,
    d: u32 = 0,
    num: f64 = 0.0,
};

pub const FuncDef = struct {
    params_start: u32 = 0,
    params_len: u16 = 0,
    has_vararg: bool = false,
    body_node: u32 = 0,
};

pub const StrMeta = struct {
    offset: u32 = 0,
    len: u32 = 0,
    hash: u32 = 0,
    perm: bool = false,
    mark: bool = false,
};

pub const Table = struct {
    alive: bool = false,
    readonly: bool = false,
    stdlib_id: u8 = 0,
    mark: bool = false,
    len: u32 = 0,
    head_order: u32 = 0,
    tail_order: u32 = 0,
};

pub const TableEntry = struct {
    table_id: u32 = 0,
    key: Value = Value.nil,
    val: Value = Value.nil,
    hash_next: u32 = 0,
    order_prev: u32 = 0,
    order_next: u32 = 0,
    in_use: bool = false,
};

pub const EnvFrame = struct {
    parent: u32 = 0,
    head_var: u32 = 0,
    tail_var: u32 = 0,
    var_count: u32 = 0,
    vararg_start: u32 = 0,
    vararg_len: u32 = 0,
    alive: bool = false,
    mark: bool = false,
};

pub const EnvVar = struct {
    name_str: u32 = 0,
    val: Value = Value.nil,
    next: u32 = 0,
    in_use: bool = false,
};

pub const Closure = struct {
    func_id: u32 = 0,
    env_id: u32 = 0,
    alive: bool = false,
    mark: bool = false,
};

pub const StdlibId = enum(u8) {
    none = 0,
    math = 1,
    string = 2,
    table = 3,
};

// Reserved built-in native IDs (0..63); console host builtins use 64..255.
pub const NativeId = struct {
    pub const TYPE: u32 = 1;
    pub const TOSTRING: u32 = 2;
    pub const TONUMBER: u32 = 3;
    pub const ASSERT: u32 = 4;
    pub const SELECT: u32 = 5;
    pub const PAIRS: u32 = 6;
    pub const IPAIRS: u32 = 7;
    pub const NEXT: u32 = 8;
    pub const MATH_ABS: u32 = 10;
    pub const MATH_FLOOR: u32 = 11;
    pub const MATH_CEIL: u32 = 12;
    pub const MATH_SQRT: u32 = 13;
    pub const MATH_SIN: u32 = 14;
    pub const MATH_COS: u32 = 15;
    pub const MATH_TAN: u32 = 16;
    pub const MATH_ATAN: u32 = 17;
    pub const MATH_ATAN2: u32 = 18;
    pub const MATH_EXP: u32 = 19;
    pub const MATH_LOG: u32 = 20;
    pub const MATH_DEG: u32 = 21;
    pub const MATH_RAD: u32 = 22;
    pub const MATH_FMOD: u32 = 23;
    pub const MATH_MIN: u32 = 24;
    pub const MATH_MAX: u32 = 25;
    pub const MATH_TOINTEGER: u32 = 26;
    pub const MATH_RANDOM: u32 = 27;
    pub const MATH_RANDOMSEED: u32 = 28;
    pub const STR_LEN: u32 = 30;
    pub const STR_UPPER: u32 = 31;
    pub const STR_LOWER: u32 = 32;
    pub const STR_SUB: u32 = 33;
    pub const STR_REP: u32 = 34;
    pub const STR_BYTE: u32 = 35;
    pub const STR_CHAR: u32 = 36;
    pub const STR_FIND: u32 = 37;
    pub const STR_FORMAT: u32 = 38;
    pub const TBL_INSERT: u32 = 40;
    pub const TBL_REMOVE: u32 = 41;
    pub const TBL_CONCAT: u32 = 42;
    pub const TBL_SORT: u32 = 43;
    // PICO-8 flat helpers
    pub const P8_ADD: u32 = 45;
    pub const P8_DEL: u32 = 46;
    pub const P8_DELI: u32 = 47;
    pub const P8_ALL: u32 = 48;
    pub const P8_COUNT: u32 = 49;
    pub const P8_FOREACH: u32 = 50;
    pub const P8_MID: u32 = 51;
    pub const P8_SGN: u32 = 52;
    pub const P8_SIN: u32 = 53;
    pub const P8_COS: u32 = 54;
    pub const P8_ATAN2: u32 = 55;
    pub const P8_RND: u32 = 56;
    pub const P8_SRAND: u32 = 57;
    pub const P8_BAND: u32 = 58;
    pub const P8_BOR: u32 = 59;
    pub const P8_BXOR: u32 = 60;
    pub const P8_BNOT: u32 = 61;
    pub const P8_SHL: u32 = 62;
    pub const P8_SHR: u32 = 63;
    pub const P8_LSHR: u32 = 64;
    pub const LIKO_SQRT: u32 = 65;
    pub const PAIR_NEXT: u32 = 66;
    pub const IPAIR_NEXT: u32 = 67;
    pub const P8_ALL_NEXT: u32 = 68;
    pub const HOST_BASE: u32 = 80;
};

const HASH_BUCKETS: u32 = 32768;
const INTERN_BUCKETS: u32 = 16384;

pub fn fnv1a(bytes: []const u8) u32 {
    var h: u32 = 2166136261;
    for (bytes) |b| {
        h ^= b;
        h *%= 16777619;
    }
    return h;
}

pub fn utf16Len(bytes: []const u8) u32 {
    var i: usize = 0;
    var count: u32 = 0;
    while (i < bytes.len) {
        const b = bytes[i];
        if (b < 0x80) {
            i += 1;
            count += 1;
        } else if (b < 0xE0) {
            i += if (i + 1 < bytes.len) 2 else 1;
            count += 1;
        } else if (b < 0xF0) {
            i += if (i + 2 < bytes.len) 3 else 1;
            count += 1;
        } else {
            i += if (i + 3 < bytes.len) 4 else 1;
            count += 2;
        }
    }
    return count;
}

pub fn utf16SliceBounds(bytes: []const u8, start_u16: u32, end_u16: u32) struct { start: usize, end: usize } {
    var i: usize = 0;
    var u16_pos: u32 = 0;
    var byte_start: usize = bytes.len;
    var byte_end: usize = 0;
    var found_start = false;
    while (i < bytes.len) {
        if (!found_start and u16_pos >= start_u16) {
            byte_start = i;
            found_start = true;
        }
        const b = bytes[i];
        var blen: usize = 1;
        var ulen: u32 = 1;
        if (b < 0x80) {
            blen = 1;
            ulen = 1;
        } else if (b < 0xE0) {
            blen = if (i + 1 < bytes.len) 2 else 1;
            ulen = 1;
        } else if (b < 0xF0) {
            blen = if (i + 2 < bytes.len) 3 else 1;
            ulen = 1;
        } else {
            blen = if (i + 3 < bytes.len) 4 else 1;
            ulen = 2;
        }
        if (u16_pos + ulen <= end_u16) {
            byte_end = i + blen;
        }
        i += blen;
        u16_pos += ulen;
    }
    if (!found_start and u16_pos >= start_u16) {
        byte_start = bytes.len;
    }
    if (byte_end < byte_start) {
        return .{ .start = byte_start, .end = byte_start };
    }
    return .{ .start = byte_start, .end = byte_end };
}

pub fn Engine(comptime cfg: Config) type {
    return struct {
        const Self = @This();

        // Source slice (borrowed from core's ROM/code buffer)
        src: []const u8 = &[_]u8{},

        // Lexer state
        tokens: [cfg.max_tokens]Token = undefined,
        tok_count: u32 = 0,
        tok_pos: u32 = 0,

        // AST storage
        nodes: [cfg.max_ast_nodes]AstNode = undefined,
        node_count: u32 = 0,
        node_lists: [cfg.max_node_lists]u32 = undefined,
        node_list_count: u32 = 0,
        func_defs: [cfg.max_funcs]FuncDef = undefined,
        func_count: u32 = 0,
        root_node: u32 = 0,
        parse_depth: u16 = 0,

        // String pool (perm + dynamic)
        str_meta: [cfg.max_strings]StrMeta = undefined,
        str_count: u32 = 0,
        perm_str_count: u32 = 0,
        str_arena: [cfg.str_arena_bytes]u8 = undefined,
        str_arena_len: u32 = 0,
        perm_arena_len: u32 = 0,
        intern_buckets: [INTERN_BUCKETS]u32 = undefined,
        scratch_buf: [cfg.max_string_len * 3 + 64]u8 = undefined,

        // Table pool + global O(1) hash table
        tables: [cfg.max_tables]Table = undefined,
        table_count: u32 = 0,
        entries: [cfg.max_total_entries]TableEntry = undefined,
        entry_count: u32 = 0,
        live_entries: u32 = 0,
        free_entry_head: u32 = 0,
        hash_buckets: [HASH_BUCKETS]u32 = undefined,

        // Environment & closure pools
        envs: [cfg.max_envs]EnvFrame = undefined,
        env_count: u32 = 0,
        env_vars: [cfg.max_env_vars]EnvVar = undefined,
        env_var_count: u32 = 0,
        free_env_var_head: u32 = 0,
        varargs: [cfg.max_varargs]Value = undefined,
        vararg_count: u32 = 0,
        closures: [cfg.max_closures]Closure = undefined,
        closure_count: u32 = 0,

        // Root global table (table id 1) + stdlib table IDs
        globals_table: u32 = 0,
        math_table: u32 = 0,
        string_table: u32 = 0,
        table_table: u32 = 0,
        initial_global_names: [128]u32 = undefined,
        initial_global_vals: [128]Value = undefined,
        initial_global_count: u32 = 0,
        // Scratch mapping arrays for GC / state serialization
        ser_tbl_map: [cfg.max_tables]u32 = undefined,
        ser_tbl_list: [cfg.max_tables]u32 = undefined,
        ser_env_map: [cfg.max_envs]u32 = undefined,
        ser_env_list: [cfg.max_envs]u32 = undefined,
        ser_cls_map: [cfg.max_closures]u32 = undefined,
        ser_cls_list: [cfg.max_closures]u32 = undefined,
        val_str_buckets: [INTERN_BUCKETS]u32 = undefined,

        // Runtime execution state
        val_stack: [4096]Value = undefined,
        val_sp: u32 = 0,
        fuel_used: u32 = 0,
        max_fuel: u32 = 250_000,
        call_depth: u16 = 0,
        total_alloc: u32 = 0,
        last_err: ErrCode = .ok,
        breaking: bool = false,
        returning: bool = false,
        ret_val: MultiVal = MultiVal.empty(),

        // Deterministic PRNG state (console can seed/override)
        rng_state: u32 = 0x85ebca6b,
        use_mulberry32: bool = (cfg.dialect != .liko12),

        // Host callback pointer (set before running)
        host_ctx: ?*anyopaque = null,
        host_fn: ?*const anyopaque = null,

        pub fn init(self: *Self) void {
            self.src = &[_]u8{};
            self.tok_count = 0;
            self.tok_pos = 0;
            self.node_count = 1; // 0 is sentinel none
            self.nodes[0] = .{};
            self.node_list_count = 0;
            self.func_count = 0;
            self.root_node = 0;
            self.parse_depth = 0;

            self.str_count = 1; // 0 is sentinel empty/null
            self.str_meta[0] = .{ .offset = 0, .len = 0, .hash = fnv1a(""), .perm = true };
            self.perm_str_count = 1;
            self.str_arena_len = 0;
            self.perm_arena_len = 0;
            @memset(&self.intern_buckets, 0);

            self.table_count = 0;
            self.entry_count = 0;
            self.live_entries = 0;
            self.free_entry_head = 0;
            @memset(&self.hash_buckets, 0);

            self.env_count = 0;
            self.env_var_count = 0;
            self.free_env_var_head = 0;
            self.vararg_count = 0;
            self.closure_count = 0;

            self.globals_table = 0;
            self.math_table = 0;
            self.string_table = 0;
            self.table_table = 0;

            self.fuel_used = 0;
            self.max_fuel = 250_000;
            self.call_depth = 0;
            self.total_alloc = 0;
            self.last_err = .ok;
            self.breaking = false;
            self.returning = false;
            self.ret_val = MultiVal.empty();

            // Allocate root globals table (id = 1)
            self.globals_table = self.allocTableRaw(false, .none) catch 0;
        }

        pub fn fail(self: *Self, code: ErrCode) ErrCode {
            if (self.last_err == .ok) self.last_err = code;
            return code;
        }

        // Wait: Zig error sets vs ErrCode! Let's use a proper Zig error set `ExecError`.
        pub const ExecError = error{
            SyntaxError,
            AstDepth,
            TokenLimit,
            ForbiddenApi,
            FuelExhausted,
            AllocLimit,
            MemoryLimit,
            StringLimit,
            MissingFormatArg,
            NumericOverflow,
            DivisionByZero,
            ValueError,
            TypeError,
            ReadonlyStdlib,
            StackOverflow,
            RuntimeError,
            MemoryLimitExceeded,
            CallDepthExceeded,
        };

        pub fn errToCode(e: ExecError) ErrCode {
            return switch (e) {
                error.SyntaxError => .syntax_error,
                error.AstDepth => .ast_depth,
                error.TokenLimit => .token_limit,
                error.ForbiddenApi => .forbidden_api,
                error.FuelExhausted => .fuel_exhausted,
                error.AllocLimit => .alloc_limit,
                error.MemoryLimit => .memory_limit,
                error.StringLimit => .string_limit,
                error.MissingFormatArg => .missing_format_arg,
                error.NumericOverflow => .numeric_overflow,
                error.DivisionByZero => .division_by_zero,
                error.ValueError => .value_error,
                error.TypeError => .type_error,
                error.ReadonlyStdlib => .readonly_stdlib,
                error.StackOverflow => .stack_overflow,
                error.RuntimeError => .runtime_error,
                error.MemoryLimitExceeded => .memory_limit_exceeded,
                error.CallDepthExceeded => .call_depth_exceeded,
            };
        }

        pub fn codeToErr(c: ErrCode) ExecError {
            return switch (c) {
                .syntax_error => error.SyntaxError,
                .ast_depth => error.AstDepth,
                .token_limit => error.TokenLimit,
                .forbidden_api => error.ForbiddenApi,
                .fuel_exhausted => error.FuelExhausted,
                .alloc_limit => error.AllocLimit,
                .memory_limit => error.MemoryLimit,
                .string_limit => error.StringLimit,
                .missing_format_arg => error.MissingFormatArg,
                .numeric_overflow => error.NumericOverflow,
                .division_by_zero => error.DivisionByZero,
                .value_error => error.ValueError,
                .type_error => error.TypeError,
                .readonly_stdlib => error.ReadonlyStdlib,
                .stack_overflow => error.StackOverflow,
                .runtime_error => error.RuntimeError,
                .memory_limit_exceeded => error.MemoryLimitExceeded,
                .call_depth_exceeded => error.CallDepthExceeded,
                .ok => error.RuntimeError,
            };
        }

        pub fn setHost(
            self: *Self,
            ctx: ?*anyopaque,
            cb: *const fn (ctx: ?*anyopaque, vm: *Self, native_id: u32, args: []const Value) ExecError!MultiVal,
        ) void {
            self.host_ctx = ctx;
            self.host_fn = @ptrCast(cb);
        }

        pub inline fn chargeFuel(self: *Self, n: u32) ExecError!void {
            const next = self.fuel_used +| n;
            if (next > self.max_fuel) {
                self.last_err = .fuel_exhausted;
                return error.FuelExhausted;
            }
            self.fuel_used = next;
        }

        pub fn nextRng(self: *Self) u32 {
            if (self.use_mulberry32) {
                self.rng_state +%= 0x6D2B79F5;
                var t: u32 = self.rng_state;
                t = (t ^ (t >> 15)) *% (t | 1);
                t ^= t +% ((t ^ (t >> 7)) *% (t | 61));
                return t ^ (t >> 14);
            } else {
                var x: u32 = self.rng_state;
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                self.rng_state = x;
                return x;
            }
        }

        // ---------- String Pool ----------

        pub fn getStr(self: *const Self, id: u32) []const u8 {
            if (id == 0 or id >= self.str_count) return "";
            const m = self.str_meta[id];
            return self.str_arena[m.offset .. m.offset + m.len];
        }

        pub fn internStr(self: *Self, bytes: []const u8, perm: bool) ExecError!u32 {
            if (bytes.len == 0) return 0;
            const u16len = utf16Len(bytes);
            if (u16len > cfg.max_string_len) {
                return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
            }
            const h = fnv1a(bytes);
            if (bytes.len <= 64) {
                var idx = h & (INTERN_BUCKETS - 1);
                var probes: u32 = 0;
                while (probes < 64) : (probes += 1) {
                    const sid = self.intern_buckets[idx];
                    if (sid == 0) break;
                    if (sid < self.str_count) {
                        const m = self.str_meta[sid];
                        if (m.hash == h and m.len == bytes.len) {
                            const existing = self.str_arena[m.offset .. m.offset + m.len];
                            if (std.mem.eql(u8, existing, bytes)) return sid;
                        }
                    }
                    idx = (idx + 1) & (INTERN_BUCKETS - 1);
                }
            }
            if (self.str_count >= cfg.max_strings or self.str_arena_len + bytes.len > cfg.str_arena_bytes) {
                self.gcStrings();
                if (self.str_count >= cfg.max_strings or self.str_arena_len + bytes.len > cfg.str_arena_bytes) {
                    return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                }
            }
            const sid = self.str_count;
            self.str_count += 1;
            const off = self.str_arena_len;
            @memcpy(self.str_arena[off .. off + bytes.len], bytes);
            self.str_arena_len += @intCast(bytes.len);
            self.str_meta[sid] = .{
                .offset = off,
                .len = @intCast(bytes.len),
                .hash = h,
                .perm = perm,
                .mark = false,
            };
            if (perm) {
                self.perm_str_count = self.str_count;
                self.perm_arena_len = self.str_arena_len;
            }
            if (bytes.len <= 64) {
                var idx = h & (INTERN_BUCKETS - 1);
                var probes: u32 = 0;
                while (probes < 64) : (probes += 1) {
                    if (self.intern_buckets[idx] == 0) {
                        self.intern_buckets[idx] = sid;
                        break;
                    }
                    idx = (idx + 1) & (INTERN_BUCKETS - 1);
                }
            }
            return sid;
        }

        pub fn freezePermStrings(self: *Self) void {
            self.perm_str_count = self.str_count;
            self.perm_arena_len = self.str_arena_len;
            var i: u32 = 0;
            while (i < self.perm_str_count) : (i += 1) {
                self.str_meta[i].perm = true;
            }
        }

        pub fn gcStrings(self: *Self) void {
            if (self.str_count <= self.perm_str_count) return;
            // Mark strings reachable from live table entries, env vars, varargs
            var i: u32 = self.perm_str_count;
            while (i < self.str_count) : (i += 1) {
                self.str_meta[i].mark = false;
            }
            var ei: u32 = 1;
            while (ei <= self.entry_count) : (ei += 1) {
                const e = self.entries[ei - 1];
                if (!e.in_use) continue;
                if (e.key.tag == .string) {
                    const id = e.key.asU32();
                    if (id >= self.perm_str_count and id < self.str_count) self.str_meta[id].mark = true;
                }
                if (e.val.tag == .string) {
                    const id = e.val.asU32();
                    if (id >= self.perm_str_count and id < self.str_count) self.str_meta[id].mark = true;
                }
            }
            var vi: u32 = 0;
            while (vi < self.env_var_count) : (vi += 1) {
                const ev = self.env_vars[vi];
                if (!ev.in_use) continue;
                if (ev.name_str >= self.perm_str_count and ev.name_str < self.str_count) self.str_meta[ev.name_str].mark = true;
                if (ev.val.tag == .string) {
                    const id = ev.val.asU32();
                    if (id >= self.perm_str_count and id < self.str_count) self.str_meta[id].mark = true;
                }
            }
            var vai: u32 = 0;
            while (vai < self.vararg_count) : (vai += 1) {
                const v = self.varargs[vai];
                if (v.tag == .string) {
                    const id = v.asU32();
                    if (id >= self.perm_str_count and id < self.str_count) self.str_meta[id].mark = true;
                }
            }
            if (self.returning) {
                var ri: u32 = 0;
                while (ri < self.ret_val.len) : (ri += 1) {
                    const v = self.ret_val.vals[ri];
                    if (v.tag == .string) {
                        const id = v.asU32();
                        if (id >= self.perm_str_count and id < self.str_count) self.str_meta[id].mark = true;
                    }
                }
            }

            // Compact live dynamic strings in-place (preserving IDs? Better: compact arena bytes in-place while keeping live IDs, and trim trailing dead IDs!)
            var write_off: u32 = self.perm_arena_len;
            var highest_live: u32 = self.perm_str_count;
            i = self.perm_str_count;
            while (i < self.str_count) : (i += 1) {
                if (self.str_meta[i].mark) {
                    const m = &self.str_meta[i];
                    if (m.offset != write_off and m.len > 0) {
                        // Since write_off <= m.offset always, copy forward safely
                        var k: u32 = 0;
                        while (k < m.len) : (k += 1) {
                            self.str_arena[write_off + k] = self.str_arena[m.offset + k];
                        }
                        m.offset = write_off;
                    }
                    write_off += m.len;
                    highest_live = i + 1;
                } else {
                    self.str_meta[i].len = 0;
                    self.str_meta[i].offset = 0;
                }
            }
            self.str_arena_len = write_off;
            self.str_count = highest_live;
            // Rebuild intern table for surviving strings
            @memset(&self.intern_buckets, 0);
            i = 1;
            while (i < self.str_count) : (i += 1) {
                const m = self.str_meta[i];
                if ((m.perm or m.mark) and m.len > 0 and m.len <= 64) {
                    var idx = m.hash & (INTERN_BUCKETS - 1);
                    var probes: u32 = 0;
                    while (probes < 64) : (probes += 1) {
                        if (self.intern_buckets[idx] == 0) {
                            self.intern_buckets[idx] = i;
                            break;
                        }
                        idx = (idx + 1) & (INTERN_BUCKETS - 1);
                    }
                }
            }
        }

        // ---------- Table Pool ----------

        pub fn allocTableRaw(self: *Self, readonly: bool, stdlib_id: StdlibId) ExecError!u32 {
            if (self.table_count >= cfg.max_tables) {
                return if (cfg.dialect == .liko12) error.AllocLimit else error.MemoryLimitExceeded;
            }
            self.table_count += 1;
            const id = self.table_count;
            self.tables[id - 1] = .{
                .alive = true,
                .readonly = readonly,
                .stdlib_id = @intFromEnum(stdlib_id),
                .len = 0,
                .head_order = 0,
                .tail_order = 0,
            };
            return id;
        }

        pub fn allocTable(self: *Self) ExecError!u32 {
            if (cfg.dialect == .liko12) {
                self.total_alloc += 1;
                if (self.total_alloc > cfg.max_total_entries) return error.AllocLimit;
            }
            return self.allocTableRaw(false, .none);
        }

        pub fn valueHash(self: *const Self, v: Value) u32 {
            return switch (v.tag) {
                .nil => 0,
                .boolean => if (v.payload != 0) 1337 else 7331,
                .number => {
                    const bits: u64 = v.payload;
                    var x: u32 = @truncate(bits ^ (bits >> 32));
                    x ^= x >> 16;
                    x *%= 0x85ebca6b;
                    x ^= x >> 13;
                    return x;
                },
                .string => {
                    const id = v.asU32();
                    return if (id < self.str_count) self.str_meta[id].hash else 0;
                },
                .table, .func, .native, .iter => @truncate((v.payload *% 2654435761) ^ @intFromEnum(v.tag)),
            };
        }

        pub fn valueEqual(self: *const Self, a: Value, b: Value) bool {
            if (a.tag != b.tag) return false;
            return switch (a.tag) {
                .nil => true,
                .boolean => a.payload == b.payload,
                .number => a.asNum() == b.asNum(),
                .string => {
                    const ia = a.asU32();
                    const ib = b.asU32();
                    if (ia == ib) return true;
                    return std.mem.eql(u8, self.getStr(ia), self.getStr(ib));
                },
                .table, .func, .native, .iter => a.payload == b.payload,
            };
        }

        fn tableKeyBucket(self: *const Self, table_id: u32, key: Value) u32 {
            const kh = self.valueHash(key);
            return ((table_id *% 2654435761) ^ kh) & (HASH_BUCKETS - 1);
        }

        pub fn tableGet(self: *const Self, table_id: u32, key: Value) Value {
            if (table_id == 0 or table_id > self.table_count) return Value.nil;
            if (key.tag == .nil) return Value.nil;
            if (key.tag == .number and std.math.isNan(key.asNum())) return Value.nil;
            const bucket = self.tableKeyBucket(table_id, key);
            var cur = self.hash_buckets[bucket];
            while (cur != 0) {
                const e = &self.entries[cur - 1];
                if (e.table_id == table_id and self.valueEqual(e.key, key)) {
                    return e.val;
                }
                cur = e.hash_next;
            }
            return Value.nil;
        }

        pub fn tableHas(self: *const Self, table_id: u32, key: Value) bool {
            if (table_id == 0 or table_id > self.table_count) return false;
            if (key.tag == .nil) return false;
            if (key.tag == .number and std.math.isNan(key.asNum())) return false;
            const bucket = self.tableKeyBucket(table_id, key);
            var cur = self.hash_buckets[bucket];
            while (cur != 0) {
                const e = &self.entries[cur - 1];
                if (e.table_id == table_id and self.valueEqual(e.key, key)) {
                    return true;
                }
                cur = e.hash_next;
            }
            return false;
        }

        pub fn tableSet(self: *Self, table_id: u32, raw_key: Value, val: Value) ExecError!void {
            if (table_id == 0 or table_id > self.table_count) return error.RuntimeError;
            const tbl = &self.tables[table_id - 1];
            if (tbl.readonly) return error.ReadonlyStdlib;
            if (raw_key.tag == .nil) return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
            if (raw_key.tag == .number and std.math.isNan(raw_key.asNum())) {
                return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
            }
            const key = if (raw_key.tag == .number and raw_key.asNum() == 0.0) Value.fromNum(0.0) else raw_key;
            const bucket = self.tableKeyBucket(table_id, key);

            var prev_hash: u32 = 0;
            var cur = self.hash_buckets[bucket];
            while (cur != 0) {
                const e = &self.entries[cur - 1];
                if (e.table_id == table_id and self.valueEqual(e.key, key)) {
                    if (val.tag == .nil) {
                        // Delete entry
                        if (prev_hash == 0) {
                            self.hash_buckets[bucket] = e.hash_next;
                        } else {
                            self.entries[prev_hash - 1].hash_next = e.hash_next;
                        }
                        if (e.order_prev != 0) {
                            self.entries[e.order_prev - 1].order_next = e.order_next;
                        } else {
                            tbl.head_order = e.order_next;
                        }
                        if (e.order_next != 0) {
                            self.entries[e.order_next - 1].order_prev = e.order_prev;
                        } else {
                            tbl.tail_order = e.order_prev;
                        }
                        e.in_use = false;
                        e.hash_next = self.free_entry_head;
                        self.free_entry_head = cur;
                        tbl.len -= 1;
                        self.live_entries -= 1;
                    } else {
                        e.val = val;
                    }
                    return;
                }
                prev_hash = cur;
                cur = e.hash_next;
            }

            if (val.tag == .nil) return;

            // Insert new entry
            if (tbl.len >= cfg.max_table_entries) {
                return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
            }
            if (cfg.dialect == .liko12 and table_id != self.globals_table) {
                self.total_alloc += 1;
                if (self.total_alloc > cfg.max_total_entries) return error.AllocLimit;
            }

            var eid: u32 = 0;
            if (self.free_entry_head != 0) {
                eid = self.free_entry_head;
                self.free_entry_head = self.entries[eid - 1].hash_next;
            } else {
                if (self.entry_count >= cfg.max_total_entries) {
                    return if (cfg.dialect == .liko12) error.AllocLimit else error.MemoryLimitExceeded;
                }
                self.entry_count += 1;
                eid = self.entry_count;
            }

            const e = &self.entries[eid - 1];
            e.* = .{
                .table_id = table_id,
                .key = key,
                .val = val,
                .hash_next = self.hash_buckets[bucket],
                .order_prev = tbl.tail_order,
                .order_next = 0,
                .in_use = true,
            };
            self.hash_buckets[bucket] = eid;
            if (tbl.tail_order != 0) {
                self.entries[tbl.tail_order - 1].order_next = eid;
            } else {
                tbl.head_order = eid;
            }
            tbl.tail_order = eid;
            tbl.len += 1;
            self.live_entries += 1;
        }

        pub fn tableLen(self: *Self, table_id: u32) ExecError!u32 {
            var n: u32 = 0;
            while (true) {
                if (!self.tableHas(table_id, Value.fromNum(@floatFromInt(n + 1)))) break;
                n += 1;
                if (cfg.dialect == .liko12 and (n & 7) == 0) {
                    try self.chargeFuel(1);
                }
            }
            return n;
        }

        pub fn setGlobal(self: *Self, name: []const u8, val: Value) ExecError!void {
            const sid = try self.internStr(name, true);
            try self.tableSet(self.globals_table, Value.fromStr(sid), val);
        }

        pub fn getGlobal(self: *Self, name: []const u8) Value {
            const sid = self.internStr(name, false) catch return Value.nil;
            return self.tableGet(self.globals_table, Value.fromStr(sid));
        }

        // ---------- Env & Closure Pools ----------

        pub fn allocEnv(self: *Self, parent: u32) ExecError!u32 {
            if (self.env_count >= cfg.max_envs) {
                return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
            }
            self.env_count += 1;
            const id = self.env_count;
            self.envs[id - 1] = .{
                .parent = parent,
                .head_var = 0,
                .tail_var = 0,
                .var_count = 0,
                .vararg_start = 0,
                .vararg_len = 0,
                .alive = true,
            };
            return id;
        }

        pub fn envDefine(self: *Self, env_id: u32, name_str: u32, val: Value) ExecError!void {
            if (env_id == 0 or env_id > self.env_count) return error.RuntimeError;
            const env = &self.envs[env_id - 1];
            // Check if already defined in this exact frame (skip O(N) scan for huge local/param lists)
            if (env.var_count < 64) {
                var cur = env.head_var;
                while (cur != 0) {
                    const ev = &self.env_vars[cur - 1];
                    if (ev.name_str == name_str) {
                        ev.val = val;
                        return;
                    }
                    cur = ev.next;
                }
            }
            if (cfg.dialect != .liko12 and env.var_count >= cfg.max_table_entries) {
                return error.MemoryLimitExceeded;
            }
            var vid: u32 = 0;
            if (self.free_env_var_head != 0) {
                vid = self.free_env_var_head;
                self.free_env_var_head = self.env_vars[vid - 1].next;
            } else {
                if (self.env_var_count >= cfg.max_env_vars) {
                    return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                }
                self.env_var_count += 1;
                vid = self.env_var_count;
            }
            self.env_vars[vid - 1] = .{
                .name_str = name_str,
                .val = val,
                .next = 0,
                .in_use = true,
            };
            if (env.tail_var != 0) {
                self.env_vars[env.tail_var - 1].next = vid;
            } else {
                env.head_var = vid;
            }
            env.tail_var = vid;
            env.var_count += 1;
        }

        // Locals and parameters take precedence over the chunk binding
        // recorded on the identifier. Fall back to the public name last.
        fn envGet(self: *Self, env_id: u32, name_str: u32, chunk_key: u32) ExecError!Value {
            if (cfg.dialect == .liko12) {
                const s = self.getStr(name_str);
                if (s.len > 32) try self.chargeFuel(@intCast((s.len + 63) / 64));
            }
            var cur_env = env_id;
            var steps: u32 = 0;
            while (cur_env != 0 and steps < cfg.max_envs) : (steps += 1) {
                const env = &self.envs[cur_env - 1];
                var cur = env.head_var;
                while (cur != 0) {
                    const ev = &self.env_vars[cur - 1];
                    if (ev.name_str == name_str) return ev.val;
                    cur = ev.next;
                }
                cur_env = env.parent;
            }
            const key = if (cfg.dialect == .liko12 and chunk_key != 0) chunk_key else name_str;
            return self.tableGet(self.globals_table, Value.fromStr(key));
        }

        fn envSet(self: *Self, env_id: u32, name_str: u32, chunk_key: u32, val: Value) ExecError!void {
            if (cfg.dialect == .liko12) {
                const s = self.getStr(name_str);
                if (s.len > 32) try self.chargeFuel(@intCast((s.len + 63) / 64));
            }
            var cur_env = env_id;
            var steps: u32 = 0;
            while (cur_env != 0 and steps < cfg.max_envs) : (steps += 1) {
                const env = &self.envs[cur_env - 1];
                var cur = env.head_var;
                while (cur != 0) {
                    const ev = &self.env_vars[cur - 1];
                    if (ev.name_str == name_str) {
                        ev.val = val;
                        return;
                    }
                    cur = ev.next;
                }
                cur_env = env.parent;
            }
            const key = if (cfg.dialect == .liko12 and chunk_key != 0) chunk_key else name_str;
            try self.tableSet(self.globals_table, Value.fromStr(key), val);
        }

        pub fn allocClosure(self: *Self, func_id: u32, env_id: u32) ExecError!u32 {
            if (!cfg.lexical_closures) {
                // Static function ID directly (liko12)
                return func_id;
            }
            if (self.closure_count >= cfg.max_closures) {
                return error.MemoryLimitExceeded;
            }
            self.closure_count += 1;
            const cid = self.closure_count;
            self.closures[cid - 1] = .{
                .func_id = func_id,
                .env_id = env_id,
                .alive = true,
            };
            return cid;
        }

        // ---------- Lexer ----------

        fn isIdentStart(c: u8) bool {
            return (c >= 'a' and c <= 'z') or (c >= 'A' and c <= 'Z') or c == '_';
        }
        fn isIdentCont(c: u8) bool {
            return isIdentStart(c) or (c >= '0' and c <= '9');
        }
        fn isDigit(c: u8) bool {
            return c >= '0' and c <= '9';
        }
        fn isHex(c: u8) bool {
            return isDigit(c) or (c >= 'a' and c <= 'f') or (c >= 'A' and c <= 'F');
        }

        fn pushTok(self: *Self, kind: TokKind, start: u32, len: u16, line: u16) ExecError!void {
            if (self.tok_count >= cfg.max_tokens) {
                return if (cfg.dialect == .liko12) error.TokenLimit else error.SyntaxError;
            }
            self.tokens[self.tok_count] = .{
                .start = start,
                .len = len,
                .line = line,
                .kind = kind,
                .flags = 0,
            };
            self.tok_count += 1;
        }

        fn matchLongBracket(src: []const u8, pos: usize) ?struct { eqs: usize, content_start: usize } {
            if (pos >= src.len or src[pos] != '[') return null;
            var p = pos + 1;
            while (p < src.len and src[p] == '=') : (p += 1) {}
            if (p < src.len and src[p] == '[') {
                return .{ .eqs = p - (pos + 1), .content_start = p + 1 };
            }
            return null;
        }

        fn findLongBracketEnd(src: []const u8, start: usize, eqs: usize, line: *u16) ?usize {
            var p = start;
            while (p < src.len) : (p += 1) {
                if (src[p] == '\n') line.* +|= 1;
                if (src[p] == ']') {
                    var q = p + 1;
                    var matched: usize = 0;
                    while (q < src.len and matched < eqs and src[q] == '=') : ({
                        q += 1;
                        matched += 1;
                    }) {}
                    if (matched == eqs and q < src.len and src[q] == ']') {
                        return q + 1;
                    }
                }
            }
            return null;
        }

        fn classifyKeyword(s: []const u8) TokKind {
            if (s.len < 2 or s.len > 8) return .ident;
            if (std.mem.eql(u8, s, "and")) return .kw_and;
            if (std.mem.eql(u8, s, "break")) return .kw_break;
            if (std.mem.eql(u8, s, "do")) return .kw_do;
            if (std.mem.eql(u8, s, "else")) return .kw_else;
            if (std.mem.eql(u8, s, "elseif")) return .kw_elseif;
            if (std.mem.eql(u8, s, "end")) return .kw_end;
            if (std.mem.eql(u8, s, "false")) return .kw_false;
            if (std.mem.eql(u8, s, "for")) return .kw_for;
            if (std.mem.eql(u8, s, "function")) return .kw_function;
            if (std.mem.eql(u8, s, "if")) return .kw_if;
            if (std.mem.eql(u8, s, "in")) return .kw_in;
            if (std.mem.eql(u8, s, "local")) return .kw_local;
            if (std.mem.eql(u8, s, "nil")) return .kw_nil;
            if (std.mem.eql(u8, s, "not")) return .kw_not;
            if (std.mem.eql(u8, s, "or")) return .kw_or;
            if (std.mem.eql(u8, s, "repeat")) return .kw_repeat;
            if (std.mem.eql(u8, s, "return")) return .kw_return;
            if (std.mem.eql(u8, s, "then")) return .kw_then;
            if (std.mem.eql(u8, s, "true")) return .kw_true;
            if (std.mem.eql(u8, s, "until")) return .kw_until;
            if (std.mem.eql(u8, s, "while")) return .kw_while;
            return .ident;
        }

        pub fn tokenize(self: *Self, source: []const u8) ExecError!void {
            self.src = source;
            self.tok_count = 0;
            self.tok_pos = 0;
            var i: usize = 0;
            var line: u16 = 1;
            const n = source.len;

            while (i < n) {
                const c = source[i];
                if (c == ' ' or c == '\t' or c == '\r' or c == 0x0c) {
                    i += 1;
                    continue;
                }
                if (c == '\n') {
                    line +|= 1;
                    i += 1;
                    continue;
                }
                // Comments: -- and --[=[...]=]
                if (c == '-' and i + 1 < n and source[i + 1] == '-') {
                    i += 2;
                    if (matchLongBracket(source, i)) |lb| {
                        const end_pos = findLongBracketEnd(source, lb.content_start, lb.eqs, &line) orelse return error.SyntaxError;
                        i = end_pos;
                    } else {
                        while (i < n and source[i] != '\n') : (i += 1) {}
                    }
                    continue;
                }
                // PICO-8 // line comments
                if (cfg.dialect == .pico8 and c == '/' and i + 1 < n and source[i + 1] == '/') {
                    i += 2;
                    while (i < n and source[i] != '\n') : (i += 1) {}
                    continue;
                }
                // Long string [=[...]=]
                if (c == '[' and matchLongBracket(source, i) != null) {
                    const lb = matchLongBracket(source, i).?;
                    const tok_start: u32 = @intCast(i);
                    const tok_line = line;
                    const end_pos = findLongBracketEnd(source, lb.content_start, lb.eqs, &line) orelse return error.SyntaxError;
                    const tlen = end_pos - i;
                    if (tlen > 65535) return error.SyntaxError;
                    try self.pushTok(.string, tok_start, @intCast(tlen), tok_line);
                    i = end_pos;
                    continue;
                }
                // Quoted strings
                if (c == '"' or c == '\'') {
                    const quote = c;
                    const tok_start: u32 = @intCast(i);
                    const tok_line = line;
                    i += 1;
                    var closed = false;
                    while (i < n) {
                        const sc = source[i];
                        if (sc == '\\') {
                            if (i + 1 >= n) return error.SyntaxError;
                            if (source[i + 1] == '\n') line +|= 1;
                            i += 2;
                            continue;
                        }
                        if (sc == '\n') return error.SyntaxError;
                        if (sc == quote) {
                            i += 1;
                            closed = true;
                            break;
                        }
                        i += 1;
                    }
                    if (!closed) return error.SyntaxError;
                    const tlen = i - tok_start;
                    if (tlen > 65535) return error.SyntaxError;
                    try self.pushTok(.string, tok_start, @intCast(tlen), tok_line);
                    continue;
                }
                // Numbers
                if (isDigit(c) or (c == '.' and i + 1 < n and isDigit(source[i + 1]))) {
                    const tok_start: u32 = @intCast(i);
                    const tok_line = line;
                    if (c == '0' and i + 1 < n and (source[i + 1] == 'x' or source[i + 1] == 'X')) {
                        i += 2;
                        const dstart = i;
                        while (i < n and isHex(source[i])) : (i += 1) {}
                        if (i == dstart) return error.SyntaxError;
                    } else if (cfg.dialect == .pico8 and c == '0' and i + 1 < n and (source[i + 1] == 'b' or source[i + 1] == 'B')) {
                        i += 2;
                        const dstart = i;
                        while (i < n and (source[i] == '0' or source[i] == '1')) : (i += 1) {}
                        if (i == dstart) return error.SyntaxError;
                    } else {
                        while (i < n and isDigit(source[i])) : (i += 1) {}
                        if (i < n and source[i] == '.' and (i + 1 >= n or source[i + 1] != '.')) {
                            i += 1;
                            while (i < n and isDigit(source[i])) : (i += 1) {}
                        }
                        if (i < n and (source[i] == 'e' or source[i] == 'E')) {
                            i += 1;
                            if (i < n and (source[i] == '+' or source[i] == '-')) i += 1;
                            const estart = i;
                            while (i < n and isDigit(source[i])) : (i += 1) {}
                            if (i == estart) return error.SyntaxError;
                        }
                    }
                    const tlen = i - tok_start;
                    if (tlen > 65535) return error.SyntaxError;
                    try self.pushTok(.number, tok_start, @intCast(tlen), tok_line);
                    continue;
                }
                // Identifiers & keywords
                if (isIdentStart(c)) {
                    const tok_start: u32 = @intCast(i);
                    const tok_line = line;
                    i += 1;
                    while (i < n and isIdentCont(source[i])) : (i += 1) {}
                    const tlen = i - tok_start;
                    if (tlen > cfg.max_ident_len) return error.SyntaxError;
                    const kind = classifyKeyword(source[tok_start..i]);
                    try self.pushTok(kind, tok_start, @intCast(tlen), tok_line);
                    continue;
                }
                // Operators & punctuation
                const tok_start: u32 = @intCast(i);
                const tok_line = line;
                const c1: u8 = if (i + 1 < n) source[i + 1] else 0;
                const c2: u8 = if (i + 2 < n) source[i + 2] else 0;

                if (cfg.dialect == .pico8) {
                    if (c == '.' and c1 == '.' and c2 == '=') {
                        try self.pushTok(.dotdot_eq, tok_start, 3, tok_line);
                        i += 3;
                        continue;
                    }
                    if (c == '^' and c1 == '^' and c2 == '=') {
                        try self.pushTok(.caretcaret_eq, tok_start, 3, tok_line);
                        i += 3;
                        continue;
                    }
                    if (c == '<' and c1 == '<' and c2 == '=') {
                        try self.pushTok(.lshift_eq, tok_start, 3, tok_line);
                        i += 3;
                        continue;
                    }
                    if (c == '>' and c1 == '>' and c2 == '=') {
                        try self.pushTok(.rshift_eq, tok_start, 3, tok_line);
                        i += 3;
                        continue;
                    }
                    if (c == '^' and c1 == '^') {
                        try self.pushTok(.caretcaret, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '!' and c1 == '=') {
                        try self.pushTok(.neq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '+' and c1 == '=') {
                        try self.pushTok(.plus_eq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '-' and c1 == '=') {
                        try self.pushTok(.minus_eq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '*' and c1 == '=') {
                        try self.pushTok(.star_eq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '/' and c1 == '=') {
                        try self.pushTok(.slash_eq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '%' and c1 == '=') {
                        try self.pushTok(.percent_eq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '\\' and c1 == '=') {
                        try self.pushTok(.backslash_eq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '&' and c1 == '=') {
                        try self.pushTok(.amp_eq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '|' and c1 == '=') {
                        try self.pushTok(.pipe_eq, tok_start, 2, tok_line);
                        i += 2;
                        continue;
                    }
                    if (c == '\\') {
                        try self.pushTok(.backslash, tok_start, 1, tok_line);
                        i += 1;
                        continue;
                    }
                }

                if (c == '.' and c1 == '.' and c2 == '.') {
                    try self.pushTok(.dotdotdot, tok_start, 3, tok_line);
                    i += 3;
                    continue;
                }
                if (c == '.' and c1 == '.') {
                    try self.pushTok(.dotdot, tok_start, 2, tok_line);
                    i += 2;
                    continue;
                }
                if (c == '=' and c1 == '=') {
                    try self.pushTok(.eqeq, tok_start, 2, tok_line);
                    i += 2;
                    continue;
                }
                if (c == '~' and c1 == '=') {
                    try self.pushTok(.neq, tok_start, 2, tok_line);
                    i += 2;
                    continue;
                }
                if (c == '<' and c1 == '=') {
                    try self.pushTok(.le, tok_start, 2, tok_line);
                    i += 2;
                    continue;
                }
                if (c == '>' and c1 == '=') {
                    try self.pushTok(.ge, tok_start, 2, tok_line);
                    i += 2;
                    continue;
                }
                if (c == '<' and c1 == '<') {
                    try self.pushTok(.lshift, tok_start, 2, tok_line);
                    i += 2;
                    continue;
                }
                if (c == '>' and c1 == '>') {
                    try self.pushTok(.rshift, tok_start, 2, tok_line);
                    i += 2;
                    continue;
                }
                if (cfg.dialect != .pico8 and c == '/' and c1 == '/') {
                    try self.pushTok(.slashslash, tok_start, 2, tok_line);
                    i += 2;
                    continue;
                }

                const single: ?TokKind = switch (c) {
                    '+' => .plus,
                    '-' => .minus,
                    '*' => .star,
                    '/' => .slash,
                    '%' => .percent,
                    '^' => .caret,
                    '#' => .hash,
                    '&' => .amp,
                    '~' => .tilde,
                    '|' => .pipe,
                    '=' => .eq,
                    '<' => .lt,
                    '>' => .gt,
                    '(' => .lparen,
                    ')' => .rparen,
                    '{' => .lbrace,
                    '}' => .rbrace,
                    '[' => .lbracket,
                    ']' => .rbracket,
                    ';' => .semi,
                    ':' => .colon,
                    ',' => .comma,
                    '.' => .dot,
                    else => null,
                };
                if (single) |k| {
                    try self.pushTok(k, tok_start, 1, tok_line);
                    i += 1;
                    continue;
                }
                return error.SyntaxError;
            }
            try self.pushTok(.eof, @intCast(n), 0, line);
        }

        // ---------- Parser Helpers ----------

        fn peek(self: *const Self) Token {
            return if (self.tok_pos < self.tok_count) self.tokens[self.tok_pos] else Token{};
        }
        fn peekAt(self: *const Self, off: u32) Token {
            const idx = self.tok_pos + off;
            return if (idx < self.tok_count) self.tokens[idx] else Token{};
        }
        fn advance(self: *Self) Token {
            const t = self.peek();
            if (self.tok_pos < self.tok_count) self.tok_pos += 1;
            return t;
        }
        fn tokText(self: *const Self, t: Token) []const u8 {
            return self.src[t.start .. t.start + t.len];
        }
        fn expect(self: *Self, kind: TokKind) ExecError!Token {
            const t = self.peek();
            if (t.kind != kind) return error.SyntaxError;
            return self.advance();
        }
        fn enterDepth(self: *Self) ExecError!void {
            self.parse_depth += 1;
            if (self.parse_depth > cfg.max_ast_depth) {
                return if (cfg.dialect == .liko12) error.AstDepth else error.SyntaxError;
            }
        }
        fn leaveDepth(self: *Self) void {
            if (self.parse_depth > 0) self.parse_depth -= 1;
        }
        fn allocNode(self: *Self, node: AstNode) ExecError!u32 {
            if (self.node_count >= cfg.max_ast_nodes) return error.SyntaxError;
            const id = self.node_count;
            self.node_count += 1;
            self.nodes[id] = node;
            return id;
        }
        fn appendList(self: *Self, items: []const u32) ExecError!u32 {
            if (self.node_list_count + items.len > cfg.max_node_lists) return error.SyntaxError;
            const start = self.node_list_count;
            @memcpy(self.node_lists[start .. start + items.len], items);
            self.node_list_count += @intCast(items.len);
            return start;
        }

        fn decodeStringToken(self: *Self, t: Token) ExecError!u32 {
            const raw = self.tokText(t);
            if (raw.len >= 2 and raw[0] == '[') {
                // Long bracket string
                var eqs: usize = 0;
                while (1 + eqs < raw.len and raw[1 + eqs] == '=') : (eqs += 1) {}
                var start = 2 + eqs;
                const end = raw.len - (2 + eqs);
                if (start < end and raw[start] == '\r' and start + 1 < end and raw[start + 1] == '\n') {
                    start += 2;
                } else if (start < end and raw[start] == '\n') {
                    start += 1;
                }
                return self.internStr(raw[start..end], true);
            }
            if (raw.len < 2) return error.SyntaxError;
            const inner = raw[1 .. raw.len - 1];
            var out_len: usize = 0;
            var i: usize = 0;
            while (i < inner.len) {
                if (out_len >= self.scratch_buf.len) return error.SyntaxError;
                const c = inner[i];
                if (c == '\\' and i + 1 < inner.len) {
                    i += 1;
                    const e = inner[i];
                    switch (e) {
                        'n' => {
                            self.scratch_buf[out_len] = '\n';
                            out_len += 1;
                            i += 1;
                        },
                        't' => {
                            self.scratch_buf[out_len] = '\t';
                            out_len += 1;
                            i += 1;
                        },
                        'r' => {
                            self.scratch_buf[out_len] = '\r';
                            out_len += 1;
                            i += 1;
                        },
                        '0' => {
                            self.scratch_buf[out_len] = 0;
                            out_len += 1;
                            i += 1;
                        },
                        '\\' => {
                            self.scratch_buf[out_len] = '\\';
                            out_len += 1;
                            i += 1;
                        },
                        '"' => {
                            self.scratch_buf[out_len] = '"';
                            out_len += 1;
                            i += 1;
                        },
                        '\'' => {
                            self.scratch_buf[out_len] = '\'';
                            out_len += 1;
                            i += 1;
                        },
                        '\n' => {
                            self.scratch_buf[out_len] = '\n';
                            out_len += 1;
                            i += 1;
                        },
                        'x' => {
                            if (i + 2 < inner.len and isHex(inner[i + 1]) and isHex(inner[i + 2])) {
                                const hi = hexVal(inner[i + 1]);
                                const lo = hexVal(inner[i + 2]);
                                self.scratch_buf[out_len] = (hi << 4) | lo;
                                out_len += 1;
                                i += 3;
                            } else {
                                self.scratch_buf[out_len] = 'x';
                                out_len += 1;
                                i += 1;
                            }
                        },
                        else => {
                            self.scratch_buf[out_len] = e;
                            out_len += 1;
                            i += 1;
                        },
                    }
                } else {
                    self.scratch_buf[out_len] = c;
                    out_len += 1;
                    i += 1;
                }
            }
            return self.internStr(self.scratch_buf[0..out_len], true);
        }

        fn hexVal(c: u8) u8 {
            if (c >= '0' and c <= '9') return c - '0';
            if (c >= 'a' and c <= 'f') return c - 'a' + 10;
            if (c >= 'A' and c <= 'F') return c - 'A' + 10;
            return 0;
        }

        fn parseNumberLit(raw: []const u8) ExecError!f64 {
            if (raw.len >= 2 and raw[0] == '0' and (raw[1] == 'x' or raw[1] == 'X')) {
                var acc: f64 = 0.0;
                for (raw[2..]) |c| {
                    acc = acc * 16.0 + @as(f64, @floatFromInt(hexVal(c)));
                }
                return acc;
            }
            if (raw.len >= 2 and raw[0] == '0' and (raw[1] == 'b' or raw[1] == 'B')) {
                var acc: f64 = 0.0;
                for (raw[2..]) |c| {
                    acc = acc * 2.0 + @as(f64, @floatFromInt(c - '0'));
                }
                return acc;
            }
            return std.fmt.parseFloat(f64, raw) catch return error.SyntaxError;
        }

        fn isForbiddenGlobal(name: []const u8) bool {
            const list = [_][]const u8{
                "require", "ffi",       "io",           "os",             "debug",
                "package", "load",      "loadstring",   "loadfile",       "dofile",
                "getmetatable", "setmetatable", "rawget", "rawset",       "rawequal",
                "getfenv", "setfenv",   "collectgarbage", "_G",           "_ENV",
                "love",    "globalThis", "process",     "eval",           "Function",
            };
            for (list) |f| {
                if (std.mem.eql(u8, name, f)) return true;
            }
            return false;
        }

        fn isForbiddenMember(name: []const u8) bool {
            return std.mem.eql(u8, name, "__proto__") or
                std.mem.eql(u8, name, "constructor") or
                std.mem.eql(u8, name, "prototype");
        }

        // ---------- Recursive Descent Parser ----------

        pub fn parse(self: *Self, source: []const u8) ExecError!void {
            try self.tokenize(source);
            self.node_count = 1;
            self.node_list_count = 0;
            self.func_count = 0;
            self.parse_depth = 0;
            // Parsing and state validation are disjoint phases. During parsing,
            // reuse the validation scratch space to map each LIKO-12 name
            // to its latest chunk declaration offset plus one. The validator
            // clears these buckets before each string deduplication pass.
            if (cfg.dialect == .liko12) @memset(self.val_str_buckets[0..cfg.max_strings], 0);
            self.root_node = try self.parseBlock(&[_]TokKind{.eof});
            if (self.peek().kind != .eof) return error.SyntaxError;
            self.freezePermStrings();
        }

        fn isStopTok(k: TokKind, stops: []const TokKind) bool {
            for (stops) |s| {
                if (k == s) return true;
            }
            return false;
        }

        fn parseBlock(self: *Self, stops: []const TokKind) ExecError!u32 {
            try self.enterDepth();
            defer self.leaveDepth();

            var stmts: [512]u32 = undefined;
            var count: usize = 0;
            // Use node_lists directly for blocks larger than 512? No, collect into local or growable slice?
            // Wait: a top-level chunk can have > 512 statements! Let's handle arbitrary length by checking or reserving in node_lists?
            // Even simpler: collect in a local array of 2048? Wait — stack is 64 KiB! 2048 * 4 = 8 KiB, which at depth 48 would overflow 64 KiB!
            // Instead: use a linked-list of statements in `AstNode`? Or reserve a small stack buffer of 64 and spill to a linked s_block chain!
            // Brilliant! A 64-entry local array is only 256 bytes on stack (64 * 4 = 256 B * 64 depth = 16 KiB max!), and if a block has > 64 statements, we chain `s_block` nodes via `node.c` (`next_block_node`)!
            var head_block: u32 = 0;
            var tail_block: u32 = 0;

            var local_buf: [64]u32 = undefined;
            var local_len: usize = 0;

            while (self.peek().kind != .eof and !isStopTok(self.peek().kind, stops)) {
                if (self.peek().kind == .semi) {
                    _ = self.advance();
                    continue;
                }
                const st = try self.parseStmt();
                if (local_len == local_buf.len) {
                    const ls = try self.appendList(local_buf[0..local_len]);
                    const blk = try self.allocNode(.{ .kind = .s_block, .a = ls, .b = @intCast(local_len), .c = 0 });
                    if (head_block == 0) {
                        head_block = blk;
                    } else {
                        self.nodes[tail_block].c = blk;
                    }
                    tail_block = blk;
                    local_len = 0;
                }
                local_buf[local_len] = st;
                local_len += 1;
                _ = &stmts;
                _ = &count;
            }

            const ls = if (local_len > 0) try self.appendList(local_buf[0..local_len]) else 0;
            const last_blk = try self.allocNode(.{ .kind = .s_block, .a = ls, .b = @intCast(local_len), .c = 0 });
            if (head_block == 0) return last_blk;
            self.nodes[tail_block].c = last_blk;
            return head_block;
        }

        fn parseStmt(self: *Self) ExecError!u32 {
            try self.enterDepth();
            defer self.leaveDepth();

            const t = self.peek();
            return switch (t.kind) {
                .kw_local => self.parseLocal(),
                .kw_function => self.parseFuncDecl(),
                .kw_if => self.parseIf(),
                .kw_while => self.parseWhile(),
                .kw_repeat => self.parseRepeat(),
                .kw_for => self.parseFor(),
                .kw_do => {
                    _ = self.advance();
                    const blk = try self.parseBlock(&[_]TokKind{.kw_end});
                    _ = try self.expect(.kw_end);
                    return blk;
                },
                .kw_return => self.parseReturn(),
                .kw_break => {
                    _ = self.advance();
                    return self.allocNode(.{ .kind = .s_break });
                },
                else => self.parseExprOrAssignStmt(),
            };
        }

        // LIKO-12 functions retain static AST IDs. Capture chunk locals
        // by declaration, without allocating a closure per evaluation.
        // A private key cannot be a Lua identifier. Keeping its value in
        // the global table reuses heap accounting, GC and the save graph.
        fn chunkKey(self: *Self, name: u32) ExecError!u32 {
            if (cfg.dialect != .liko12) return 0;
            const slot = self.val_str_buckets[name];
            if (slot == 0) return 0;
            const key = &self.node_lists[slot - 1];
            if (key.* == 0) {
                var buf: [24]u8 = undefined;
                const label = std.fmt.bufPrint(&buf, "@local:{d}", .{slot}) catch return error.MemoryLimit;
                key.* = try self.internStr(label, true);
            }
            return key.*;
        }

        fn parseLocal(self: *Self) ExecError!u32 {
            // The outer block and its direct statement each enter once.
            const chunk = cfg.dialect == .liko12 and self.parse_depth == 2;
            _ = self.advance(); // local
            if (self.peek().kind == .kw_function) {
                _ = self.advance();
                const name_tok = try self.expect(.ident);
                const name_str = try self.internStr(self.tokText(name_tok), true);
                if (cfg.check_forbidden_globals and isForbiddenGlobal(self.tokText(name_tok))) return error.ForbiddenApi;
                // Recursive local functions see their own binding.
                if (chunk) self.val_str_buckets[name_str] = 1 + try self.appendList(&[_]u32{0});
                const target = if (chunk) try self.chunkKey(name_str) else name_str;
                const fn_id = try self.parseFuncBody(false);
                return self.allocNode(.{ .kind = .s_local_func, .a = target, .b = fn_id, .aux = @intFromBool(chunk) });
            }
            // Local variable list (can be up to 5000 names in liko12 test 31!)
            // Write directly into node_lists!
            const names_start = self.node_list_count;
            var names_len: u32 = 0;
            while (true) {
                const nt = try self.expect(.ident);
                const s = self.tokText(nt);
                if (cfg.check_forbidden_globals and isForbiddenGlobal(s)) return error.ForbiddenApi;
                const sid = try self.internStr(s, true);
                if (self.node_list_count >= cfg.max_node_lists) return error.SyntaxError;
                self.node_lists[self.node_list_count] = sid;
                self.node_list_count += 1;
                names_len += 1;
                if (self.peek().kind != .comma) break;
                _ = self.advance();
            }
            var exprs_start: u32 = 0;
            var exprs_len: u32 = 0;
            if (self.peek().kind == .eq) {
                _ = self.advance();
                const res = try self.parseExprList();
                exprs_start = res.start;
                exprs_len = res.len;
            }
            // Initializers must still see the preceding binding. Assign
            // distinct slots only after parsing the whole initializer list.
            if (chunk) {
                for (self.node_lists[names_start..][0..names_len], names_start..) |*name, index| {
                    self.val_str_buckets[name.*] = @intCast(index + 1);
                    name.* = 0; // Materialized by chunkKey only when referenced.
                }
            }
            return self.allocNode(.{
                .kind = .s_local,
                .aux = @intFromBool(chunk),
                .a = names_start,
                .b = names_len,
                .c = exprs_start,
                .d = exprs_len,
            });
        }

        fn parseFuncDecl(self: *Self) ExecError!u32 {
            _ = self.advance(); // function
            const first = try self.expect(.ident);
            const first_txt = self.tokText(first);
            if (cfg.check_forbidden_globals and isForbiddenGlobal(first_txt)) return error.ForbiddenApi;
            const first_sid = try self.internStr(first_txt, true);

            var target = try self.allocNode(.{ .kind = .e_ident, .a = first_sid, .b = try self.chunkKey(first_sid) });
            var is_method = false;
            while (self.peek().kind == .dot) {
                _ = self.advance();
                const fld = try self.expect(.ident);
                const ftxt = self.tokText(fld);
                if (cfg.check_forbidden_globals and isForbiddenMember(ftxt)) return error.ForbiddenApi;
                const fsid = try self.internStr(ftxt, true);
                target = try self.allocNode(.{ .kind = .e_field, .a = target, .b = fsid });
            }
            if (self.peek().kind == .colon) {
                _ = self.advance();
                const fld = try self.expect(.ident);
                const ftxt = self.tokText(fld);
                if (cfg.check_forbidden_globals and isForbiddenMember(ftxt)) return error.ForbiddenApi;
                const fsid = try self.internStr(ftxt, true);
                target = try self.allocNode(.{ .kind = .e_field, .a = target, .b = fsid });
                is_method = true;
            }
            const fn_id = try self.parseFuncBody(is_method);
            return self.allocNode(.{ .kind = .s_func_decl, .a = target, .b = fn_id });
        }

        fn parseFuncBody(self: *Self, implicit_self: bool) ExecError!u32 {
            _ = try self.expect(.lparen);
            // Reserve func_id in pre-order (deterministic 1-based static ID!)
            if (self.func_count >= cfg.max_funcs) return error.SyntaxError;
            self.func_count += 1;
            const fn_id = self.func_count;

            const params_start = self.node_list_count;
            var params_len: u16 = 0;
            var has_vararg = false;

            if (implicit_self) {
                const self_sid = try self.internStr("self", true);
                if (self.node_list_count >= cfg.max_node_lists) return error.SyntaxError;
                self.node_lists[self.node_list_count] = self_sid;
                self.node_list_count += 1;
                params_len += 1;
            }

            if (self.peek().kind != .rparen) {
                while (true) {
                    if (self.peek().kind == .dotdotdot) {
                        _ = self.advance();
                        has_vararg = true;
                        break;
                    }
                    const pt = try self.expect(.ident);
                    const ptxt = self.tokText(pt);
                    if (cfg.check_forbidden_globals and isForbiddenGlobal(ptxt)) return error.ForbiddenApi;
                    const psid = try self.internStr(ptxt, true);
                    if (self.node_list_count >= cfg.max_node_lists) return error.SyntaxError;
                    self.node_lists[self.node_list_count] = psid;
                    self.node_list_count += 1;
                    params_len +|= 1;
                    if (self.peek().kind != .comma) break;
                    _ = self.advance();
                }
            }
            _ = try self.expect(.rparen);

            const body = try self.parseBlock(&[_]TokKind{.kw_end});
            _ = try self.expect(.kw_end);

            self.func_defs[fn_id - 1] = .{
                .params_start = params_start,
                .params_len = params_len,
                .has_vararg = has_vararg,
                .body_node = body,
            };
            return fn_id;
        }

        fn parseIf(self: *Self) ExecError!u32 {
            const if_tok = self.advance(); // if
            // PICO-8 shorthand single-line if: `if (cond) stmt [else stmt] [end]`
            if (cfg.dialect == .pico8 and self.peek().kind == .lparen) {
                const saved_pos = self.tok_pos;
                _ = self.advance(); // (
                const cond = try self.parseExpr(1);
                if (self.peek().kind == .rparen) {
                    const rp = self.advance();
                    if (self.peek().kind != .kw_then and self.peek().line == rp.line) {
                        const then_line = rp.line;
                        const then_blk = try self.parseSingleLineBlock(then_line);
                        var else_blk: u32 = 0;
                        if (self.peek().kind == .kw_else and self.peek().line == then_line) {
                            _ = self.advance();
                            else_blk = try self.parseSingleLineBlock(then_line);
                        }
                        if (self.peek().kind == .kw_end and self.peek().line == then_line) {
                            _ = self.advance();
                        }
                        const pcond = try self.allocNode(.{ .kind = .e_paren, .a = cond });
                        return self.allocNode(.{ .kind = .s_if, .a = pcond, .b = then_blk, .c = else_blk });
                    }
                }
                // Not shorthand — rewind and parse standard `if expr then`
                self.tok_pos = saved_pos;
            }
            _ = if_tok;

            const cond = try self.parseExpr(1);
            _ = try self.expect(.kw_then);
            const then_blk = try self.parseBlock(&[_]TokKind{ .kw_elseif, .kw_else, .kw_end });
            var else_blk: u32 = 0;
            if (self.peek().kind == .kw_elseif) {
                else_blk = try self.parseElseIf();
            } else if (self.peek().kind == .kw_else) {
                _ = self.advance();
                else_blk = try self.parseBlock(&[_]TokKind{.kw_end});
                _ = try self.expect(.kw_end);
            } else {
                _ = try self.expect(.kw_end);
            }
            return self.allocNode(.{ .kind = .s_if, .a = cond, .b = then_blk, .c = else_blk });
        }

        fn parseSingleLineBlock(self: *Self, line: u16) ExecError!u32 {
            var buf: [32]u32 = undefined;
            var len: usize = 0;
            while (self.peek().kind != .eof and self.peek().line == line and
                self.peek().kind != .kw_else and self.peek().kind != .kw_end)
            {
                if (self.peek().kind == .semi) {
                    _ = self.advance();
                    continue;
                }
                if (len >= buf.len) return error.SyntaxError;
                buf[len] = try self.parseStmt();
                len += 1;
            }
            const ls = if (len > 0) try self.appendList(buf[0..len]) else 0;
            return self.allocNode(.{ .kind = .s_block, .a = ls, .b = @intCast(len), .c = 0 });
        }

        fn parseElseIf(self: *Self) ExecError!u32 {
            try self.enterDepth();
            defer self.leaveDepth();
            _ = self.advance(); // elseif
            const cond = try self.parseExpr(1);
            _ = try self.expect(.kw_then);
            const then_blk = try self.parseBlock(&[_]TokKind{ .kw_elseif, .kw_else, .kw_end });
            var else_blk: u32 = 0;
            if (self.peek().kind == .kw_elseif) {
                else_blk = try self.parseElseIf();
            } else if (self.peek().kind == .kw_else) {
                _ = self.advance();
                else_blk = try self.parseBlock(&[_]TokKind{.kw_end});
                _ = try self.expect(.kw_end);
            } else {
                _ = try self.expect(.kw_end);
            }
            return self.allocNode(.{ .kind = .s_if, .a = cond, .b = then_blk, .c = else_blk });
        }

        fn parseWhile(self: *Self) ExecError!u32 {
            _ = self.advance(); // while
            const cond = try self.parseExpr(1);
            _ = try self.expect(.kw_do);
            const body = try self.parseBlock(&[_]TokKind{.kw_end});
            _ = try self.expect(.kw_end);
            return self.allocNode(.{ .kind = .s_while, .a = cond, .b = body });
        }

        fn parseRepeat(self: *Self) ExecError!u32 {
            _ = self.advance(); // repeat
            const body = try self.parseBlock(&[_]TokKind{.kw_until});
            _ = try self.expect(.kw_until);
            const cond = try self.parseExpr(1);
            return self.allocNode(.{ .kind = .s_repeat, .a = body, .b = cond });
        }

        fn parseFor(self: *Self) ExecError!u32 {
            _ = self.advance(); // for
            const first = try self.expect(.ident);
            const first_txt = self.tokText(first);
            if (cfg.check_forbidden_globals and isForbiddenGlobal(first_txt)) return error.ForbiddenApi;
            const first_sid = try self.internStr(first_txt, true);

            if (self.peek().kind == .eq) {
                // Numeric for
                _ = self.advance();
                const start_e = try self.parseExpr(1);
                _ = try self.expect(.comma);
                const stop_e = try self.parseExpr(1);
                var step_e: u32 = 0;
                if (self.peek().kind == .comma) {
                    _ = self.advance();
                    step_e = try self.parseExpr(1);
                }
                _ = try self.expect(.kw_do);
                const body = try self.parseBlock(&[_]TokKind{.kw_end});
                _ = try self.expect(.kw_end);
                // Pack [start, stop, step] in node_lists
                const range_start = try self.appendList(&[_]u32{ start_e, stop_e, step_e });
                return self.allocNode(.{ .kind = .s_for_num, .a = first_sid, .b = range_start, .c = body });
            }

            // Generic for: `for k, v in exprs do ... end`
            var names: [16]u32 = undefined;
            names[0] = first_sid;
            var nlen: usize = 1;
            while (self.peek().kind == .comma) {
                _ = self.advance();
                const nt = try self.expect(.ident);
                const ntxt = self.tokText(nt);
                if (cfg.check_forbidden_globals and isForbiddenGlobal(ntxt)) return error.ForbiddenApi;
                if (nlen >= names.len) return error.SyntaxError;
                names[nlen] = try self.internStr(ntxt, true);
                nlen += 1;
            }
            _ = try self.expect(.kw_in);
            const iter_exprs = try self.parseExprList();
            _ = try self.expect(.kw_do);
            const body = try self.parseBlock(&[_]TokKind{.kw_end});
            _ = try self.expect(.kw_end);
            const names_start = try self.appendList(names[0..nlen]);
            return self.allocNode(.{
                .kind = .s_for_in,
                .aux = @intCast(nlen),
                .a = names_start,
                .b = iter_exprs.start,
                .c = iter_exprs.len,
                .d = body,
            });
        }

        fn parseReturn(self: *Self) ExecError!u32 {
            _ = self.advance(); // return
            const k = self.peek().kind;
            if (k == .eof or k == .kw_end or k == .kw_else or k == .kw_elseif or k == .kw_until or k == .semi) {
                if (k == .semi) _ = self.advance();
                return self.allocNode(.{ .kind = .s_return, .a = 0, .b = 0 });
            }
            const exprs = try self.parseExprList();
            if (self.peek().kind == .semi) _ = self.advance();
            return self.allocNode(.{ .kind = .s_return, .a = exprs.start, .b = exprs.len });
        }

        fn compoundOpOf(k: TokKind) ?BinOp {
            return switch (k) {
                .plus_eq => .add,
                .minus_eq => .sub,
                .star_eq => .mul,
                .slash_eq => .div,
                .percent_eq => .mod,
                .dotdot_eq => .concat,
                .backslash_eq => .idiv,
                .amp_eq => .b_and,
                .pipe_eq => .b_or,
                .caretcaret_eq => .b_xor,
                .lshift_eq => .shl,
                .rshift_eq => .shr,
                else => null,
            };
        }

        fn isAssignable(self: *const Self, node_id: u32) bool {
            const k = self.nodes[node_id].kind;
            return k == .e_ident or k == .e_field or k == .e_index;
        }

        fn parseExprOrAssignStmt(self: *Self) ExecError!u32 {
            const first = try self.parsePrefixExpr();
            const pk = self.peek().kind;
            // Compound assignment (PICO-8)
            if (compoundOpOf(pk)) |cop| {
                if (!self.isAssignable(first)) return error.SyntaxError;
                _ = self.advance();
                const rhs = try self.parseExpr(1);
                return self.allocNode(.{
                    .kind = .s_compound_assign,
                    .op = @intFromEnum(cop),
                    .a = first,
                    .b = rhs,
                });
            }
            // Assignment (single or multi-target, up to 5000 targets in liko12 test 31!)
            if (pk == .eq or pk == .comma) {
                if (!self.isAssignable(first)) return error.SyntaxError;
                // First parse all targets into a temp slice? Wait: targets can be 5000!
                // Write directly to node_lists? Be careful: parsing an index expression `a[i]` won't append to node_lists, ONLY calls/tables/blocks do.
                // To be 100% safe against interleaved node_lists writes, if there are <= 32 targets use local stack buffer; if > 32, handle cleanly.
                // Wait: for `a1, a2, ..., a5000 = 1`, each target is just an `e_ident`, so it never touches `node_lists`!
                // Even better: parse targets into a local buffer of 64; if it overflows, we can flush or write directly when `node_list_count` hasn't moved.
                // Actually, let's check: does `e_ident` or `e_field` ever touch `node_lists`? NO! Only `e_call`, `e_table`, `s_block` do.
                // So let's allocate targets directly into `node_lists` ONLY IF we reserve? No, if we track `targets_start` and if `node_list_count` moved during `parsePrefixExpr`, we copy. Even simpler: use a dedicated `parse_tmp: [8192]u32` buffer on `Self`? Wait: recursion! Statements can't be nested inside an assignment's LHS (only expressions, and expressions can have `function() ... end` inside `t[function() end]`). So `local_targets: [32]u32` for normal cases, and if `tlen == 32`, we can store directly in `self.node_lists` when `self.node_list_count == expected`! Let's do that cleanly.
                const t_start = self.node_list_count;
                var t_len: u32 = 0;
                if (self.node_list_count >= cfg.max_node_lists) return error.SyntaxError;
                self.node_lists[self.node_list_count] = first;
                self.node_list_count += 1;
                t_len += 1;

                while (self.peek().kind == .comma) {
                    _ = self.advance();
                    const prev_nlc = self.node_list_count;
                    const nxt = try self.parsePrefixExpr();
                    if (!self.isAssignable(nxt)) return error.SyntaxError;
                    if (self.node_list_count != prev_nlc) {
                        // Relocate targets to end of node_lists
                        if (self.node_list_count + t_len + 1 > cfg.max_node_lists) return error.SyntaxError;
                        // Rare case (nested func/call inside LHS index): shift not needed if we copy
                        // Actually, just copy [t_start .. t_start+t_len] to [node_list_count ..]
                        // Wait: t_start is local, so we can update it!
                        const new_start = self.node_list_count;
                        var k: u32 = 0;
                        while (k < t_len) : (k += 1) {
                            self.node_lists[new_start + k] = self.node_lists[t_start + k];
                        }
                        self.node_lists[new_start + t_len] = nxt;
                        self.node_list_count = new_start + t_len + 1;
                        // Can't mutate const t_start; make it var!
                        return self.finishAssign(new_start, t_len + 1);
                    }
                    if (self.node_list_count >= cfg.max_node_lists) return error.SyntaxError;
                    self.node_lists[self.node_list_count] = nxt;
                    self.node_list_count += 1;
                    t_len += 1;
                }
                return self.finishAssign(t_start, t_len);
            }
            // Must be a call statement
            const fk = self.nodes[first].kind;
            if (fk != .e_call and fk != .e_method_call) return error.SyntaxError;
            return self.allocNode(.{ .kind = .s_call_stmt, .a = first });
        }

        fn finishAssign(self: *Self, t_start_in: u32, t_len_in: u32) ExecError!u32 {
            var t_start = t_start_in;
            var t_len = t_len_in;
            while (self.peek().kind == .comma) {
                _ = self.advance();
                const prev_nlc = self.node_list_count;
                const nxt = try self.parsePrefixExpr();
                if (!self.isAssignable(nxt)) return error.SyntaxError;
                if (self.node_list_count != prev_nlc) {
                    if (self.node_list_count + t_len + 1 > cfg.max_node_lists) return error.SyntaxError;
                    const new_start = self.node_list_count;
                    var k: u32 = 0;
                    while (k < t_len) : (k += 1) {
                        self.node_lists[new_start + k] = self.node_lists[t_start + k];
                    }
                    self.node_lists[new_start + t_len] = nxt;
                    t_start = new_start;
                    t_len += 1;
                    self.node_list_count = new_start + t_len;
                } else {
                    if (self.node_list_count >= cfg.max_node_lists) return error.SyntaxError;
                    self.node_lists[self.node_list_count] = nxt;
                    self.node_list_count += 1;
                    t_len += 1;
                }
            }
            _ = try self.expect(.eq);
            const rhs = try self.parseExprList();
            return self.allocNode(.{
                .kind = .s_assign,
                .a = t_start,
                .b = t_len,
                .c = rhs.start,
                .d = rhs.len,
            });
        }

        fn parseExprList(self: *Self) ExecError!struct { start: u32, len: u32 } {
            var buf: [64]u32 = undefined;
            var len: usize = 0;
            var spilled = false;
            var start: u32 = 0;
            var total: u32 = 0;

            while (true) {
                const e = try self.parseExpr(1);
                if (!spilled) {
                    if (len < buf.len) {
                        buf[len] = e;
                        len += 1;
                    } else {
                        start = try self.appendList(buf[0..len]);
                        total = @intCast(len);
                        spilled = true;
                        if (self.node_list_count >= cfg.max_node_lists) return error.SyntaxError;
                        self.node_lists[self.node_list_count] = e;
                        self.node_list_count += 1;
                        total += 1;
                    }
                } else {
                    if (self.node_list_count >= cfg.max_node_lists) return error.SyntaxError;
                    self.node_lists[self.node_list_count] = e;
                    self.node_list_count += 1;
                    total += 1;
                }
                if (self.peek().kind != .comma) break;
                _ = self.advance();
            }
            if (!spilled) {
                start = try self.appendList(buf[0..len]);
                total = @intCast(len);
            }
            return .{ .start = start, .len = total };
        }

        fn binPrec(k: TokKind) ?struct { prec: u8, right: bool, op: BinOp } {
            return switch (k) {
                .kw_or => .{ .prec = 1, .right = false, .op = .l_or },
                .kw_and => .{ .prec = 2, .right = false, .op = .l_and },
                .lt => .{ .prec = 3, .right = false, .op = .lt },
                .le => .{ .prec = 3, .right = false, .op = .le },
                .gt => .{ .prec = 3, .right = false, .op = .gt },
                .ge => .{ .prec = 3, .right = false, .op = .ge },
                .eqeq => .{ .prec = 3, .right = false, .op = .eq },
                .neq => .{ .prec = 3, .right = false, .op = .neq },
                .pipe => .{ .prec = 4, .right = false, .op = .b_or },
                .tilde, .caretcaret => .{ .prec = 5, .right = false, .op = .b_xor },
                .amp => .{ .prec = 6, .right = false, .op = .b_and },
                .lshift => .{ .prec = 7, .right = false, .op = .shl },
                .rshift => .{ .prec = 7, .right = false, .op = .shr },
                .dotdot => .{ .prec = 8, .right = true, .op = .concat },
                .plus => .{ .prec = 9, .right = false, .op = .add },
                .minus => .{ .prec = 9, .right = false, .op = .sub },
                .star => .{ .prec = 10, .right = false, .op = .mul },
                .slash => .{ .prec = 10, .right = false, .op = .div },
                .slashslash, .backslash => .{ .prec = 10, .right = false, .op = .idiv },
                .percent => .{ .prec = 10, .right = false, .op = .mod },
                .caret => .{ .prec = 12, .right = true, .op = .pow },
                else => null,
            };
        }

        fn parseExpr(self: *Self, min_prec: u8) ExecError!u32 {
            try self.enterDepth();
            defer self.leaveDepth();

            var lhs = try self.parseUnary();
            var chain_depth: u16 = 0;

            while (true) {
                const info = binPrec(self.peek().kind) orelse break;
                if (info.prec < min_prec) break;
                if (cfg.dialect == .liko12) {
                    chain_depth += 1;
                    if (self.parse_depth + chain_depth > cfg.max_ast_depth) return error.AstDepth;
                }
                _ = self.advance();
                const next_min = if (info.right) info.prec else info.prec + 1;
                const rhs = try self.parseExpr(next_min);
                lhs = try self.allocNode(.{
                    .kind = .e_binary,
                    .op = @intFromEnum(info.op),
                    .a = lhs,
                    .b = rhs,
                });
            }
            return lhs;
        }

        fn parseUnary(self: *Self) ExecError!u32 {
            const k = self.peek().kind;
            const uop: ?UnOp = switch (k) {
                .minus => .neg,
                .kw_not => .l_not,
                .hash => .len,
                .tilde => .b_not,
                else => null,
            };
            if (uop) |op| {
                try self.enterDepth();
                defer self.leaveDepth();
                _ = self.advance();
                const sub = try self.parseExpr(11);
                return self.allocNode(.{ .kind = .e_unary, .op = @intFromEnum(op), .a = sub });
            }
            return self.parsePrefixExpr();
        }

        fn parsePrefixExpr(self: *Self) ExecError!u32 {
            try self.enterDepth();
            defer self.leaveDepth();

            var node = try self.parsePrimary();
            var chain_depth: u16 = 0;

            while (true) {
                const k = self.peek().kind;
                if (k == .dot) {
                    if (cfg.dialect == .liko12) {
                        chain_depth += 1;
                        if (self.parse_depth + chain_depth > cfg.max_ast_depth) return error.AstDepth;
                    }
                    _ = self.advance();
                    const fld = try self.expect(.ident);
                    const ftxt = self.tokText(fld);
                    if (cfg.check_forbidden_globals and isForbiddenMember(ftxt)) return error.ForbiddenApi;
                    const fsid = try self.internStr(ftxt, true);
                    node = try self.allocNode(.{ .kind = .e_field, .a = node, .b = fsid });
                } else if (k == .lbracket) {
                    if (cfg.dialect == .liko12) {
                        chain_depth += 1;
                        if (self.parse_depth + chain_depth > cfg.max_ast_depth) return error.AstDepth;
                    }
                    _ = self.advance();
                    const idx = try self.parseExpr(1);
                    _ = try self.expect(.rbracket);
                    // Check literal forbidden member in liko12
                    if (cfg.check_forbidden_globals and self.nodes[idx].kind == .e_str) {
                        if (isForbiddenMember(self.getStr(self.nodes[idx].a))) return error.ForbiddenApi;
                    }
                    node = try self.allocNode(.{ .kind = .e_index, .a = node, .b = idx });
                } else if (k == .lparen) {
                    if (cfg.dialect == .liko12) {
                        chain_depth += 1;
                        if (self.parse_depth + chain_depth > cfg.max_ast_depth) return error.AstDepth;
                    }
                    _ = self.advance();
                    var args_start: u32 = 0;
                    var args_len: u32 = 0;
                    if (self.peek().kind != .rparen) {
                        const al = try self.parseExprList();
                        args_start = al.start;
                        args_len = al.len;
                    }
                    _ = try self.expect(.rparen);
                    node = try self.allocNode(.{ .kind = .e_call, .a = node, .b = args_start, .c = args_len });
                } else if (k == .string) {
                    // f"str" shorthand call
                    const st = self.advance();
                    const sid = try self.decodeStringToken(st);
                    const snode = try self.allocNode(.{ .kind = .e_str, .a = sid });
                    const al = try self.appendList(&[_]u32{snode});
                    node = try self.allocNode(.{ .kind = .e_call, .a = node, .b = al, .c = 1 });
                } else if (k == .lbrace) {
                    // f{...} shorthand call
                    const tnode = try self.parseTableCtor();
                    const al = try self.appendList(&[_]u32{tnode});
                    node = try self.allocNode(.{ .kind = .e_call, .a = node, .b = al, .c = 1 });
                } else if (k == .colon) {
                    _ = self.advance();
                    const mt = try self.expect(.ident);
                    const mtxt = self.tokText(mt);
                    if (cfg.check_forbidden_globals and isForbiddenMember(mtxt)) return error.ForbiddenApi;
                    const msid = try self.internStr(mtxt, true);
                    var args_start: u32 = 0;
                    var args_len: u32 = 0;
                    if (self.peek().kind == .lparen) {
                        _ = self.advance();
                        if (self.peek().kind != .rparen) {
                            const al = try self.parseExprList();
                            args_start = al.start;
                            args_len = al.len;
                        }
                        _ = try self.expect(.rparen);
                    } else if (self.peek().kind == .string) {
                        const st = self.advance();
                        const sid = try self.decodeStringToken(st);
                        const snode = try self.allocNode(.{ .kind = .e_str, .a = sid });
                        args_start = try self.appendList(&[_]u32{snode});
                        args_len = 1;
                    } else if (self.peek().kind == .lbrace) {
                        const tnode = try self.parseTableCtor();
                        args_start = try self.appendList(&[_]u32{tnode});
                        args_len = 1;
                    } else {
                        return error.SyntaxError;
                    }
                    node = try self.allocNode(.{
                        .kind = .e_method_call,
                        .a = node,
                        .b = msid,
                        .c = args_start,
                        .d = args_len,
                    });
                } else {
                    break;
                }
            }
            return node;
        }

        fn parsePrimary(self: *Self) ExecError!u32 {
            const t = self.peek();
            return switch (t.kind) {
                .kw_nil => {
                    _ = self.advance();
                    return self.allocNode(.{ .kind = .e_nil });
                },
                .kw_true => {
                    _ = self.advance();
                    return self.allocNode(.{ .kind = .e_bool, .a = 1 });
                },
                .kw_false => {
                    _ = self.advance();
                    return self.allocNode(.{ .kind = .e_bool, .a = 0 });
                },
                .number => {
                    _ = self.advance();
                    const v = try parseNumberLit(self.tokText(t));
                    return self.allocNode(.{ .kind = .e_num, .num = v });
                },
                .string => {
                    _ = self.advance();
                    const sid = try self.decodeStringToken(t);
                    return self.allocNode(.{ .kind = .e_str, .a = sid });
                },
                .dotdotdot => {
                    _ = self.advance();
                    return self.allocNode(.{ .kind = .e_vararg });
                },
                .ident => {
                    _ = self.advance();
                    const txt = self.tokText(t);
                    if (cfg.check_forbidden_globals and isForbiddenGlobal(txt)) return error.ForbiddenApi;
                    const sid = try self.internStr(txt, true);
                    return self.allocNode(.{ .kind = .e_ident, .a = sid, .b = try self.chunkKey(sid) });
                },
                .lparen => {
                    _ = self.advance();
                    const inner = try self.parseExpr(1);
                    _ = try self.expect(.rparen);
                    // Parentheses force a single value even at the end of
                    // a result list, e.g. local w, h = (screenSize()).
                    if (cfg.dialect != .liko12 or cfg.multi_return) {
                        return self.allocNode(.{ .kind = .e_paren, .a = inner });
                    }
                    return inner;
                },
                .lbrace => self.parseTableCtor(),
                .kw_function => {
                    _ = self.advance();
                    const fn_id = try self.parseFuncBody(false);
                    return self.allocNode(.{ .kind = .e_func, .a = fn_id });
                },
                else => error.SyntaxError,
            };
        }

        fn parseTableCtor(self: *Self) ExecError!u32 {
            _ = try self.expect(.lbrace);
            // Each field stored as 2 u32s in node_lists: (key_node_or_0, val_node)
            var pairs: [128]u32 = undefined;
            var plen: usize = 0;
            var spilled = false;
            var start: u32 = 0;
            var total_fields: u32 = 0;

            while (self.peek().kind != .rbrace and self.peek().kind != .eof) {
                var key_node: u32 = 0;
                var val_node: u32 = 0;
                if (self.peek().kind == .lbracket) {
                    _ = self.advance();
                    key_node = try self.parseExpr(1);
                    _ = try self.expect(.rbracket);
                    _ = try self.expect(.eq);
                    val_node = try self.parseExpr(1);
                } else if (self.peek().kind == .ident and self.peekAt(1).kind == .eq) {
                    const kt = self.advance();
                    _ = self.advance(); // =
                    const ktxt = self.tokText(kt);
                    if (cfg.check_forbidden_globals and isForbiddenMember(ktxt)) return error.ForbiddenApi;
                    const ksid = try self.internStr(ktxt, true);
                    key_node = try self.allocNode(.{ .kind = .e_str, .a = ksid });
                    val_node = try self.parseExpr(1);
                } else {
                    val_node = try self.parseExpr(1);
                }

                if (!spilled) {
                    if (plen + 2 <= pairs.len) {
                        pairs[plen] = key_node;
                        pairs[plen + 1] = val_node;
                        plen += 2;
                        total_fields += 1;
                    } else {
                        start = try self.appendList(pairs[0..plen]);
                        spilled = true;
                        if (self.node_list_count + 2 > cfg.max_node_lists) return error.SyntaxError;
                        self.node_lists[self.node_list_count] = key_node;
                        self.node_lists[self.node_list_count + 1] = val_node;
                        self.node_list_count += 2;
                        total_fields += 1;
                    }
                } else {
                    if (self.node_list_count + 2 > cfg.max_node_lists) return error.SyntaxError;
                    self.node_lists[self.node_list_count] = key_node;
                    self.node_lists[self.node_list_count + 1] = val_node;
                    self.node_list_count += 2;
                    total_fields += 1;
                }

                if (self.peek().kind == .comma or self.peek().kind == .semi) {
                    _ = self.advance();
                } else {
                    break;
                }
            }
            _ = try self.expect(.rbrace);
            if (!spilled) {
                start = if (plen > 0) try self.appendList(pairs[0..plen]) else 0;
            }
            return self.allocNode(.{ .kind = .e_table, .a = start, .b = total_fields });
        }

        // ---------- Conversions & Formatting ----------

        pub fn toNum(self: *Self, v: Value) ExecError!f64 {
            return switch (v.tag) {
                .number => v.asNum(),
                .string => {
                    const s = self.getStr(v.asU32());
                    if (cfg.dialect == .liko12) {
                        try self.chargeFuel(@intCast(@max(1, (s.len + 3) / 4)));
                    }
                    // Trim ASCII & common Unicode whitespace (\u3000, \u00A0, \uFEFF)
                    var lo: usize = 0;
                    var hi: usize = s.len;
                    while (lo < hi) {
                        const b = s[lo];
                        if (b == ' ' or b == '\t' or b == '\r' or b == '\n' or b == 0x0b or b == 0x0c) {
                            lo += 1;
                        } else if (lo + 2 < hi and b == 0xE3 and s[lo + 1] == 0x80 and s[lo + 2] == 0x80) {
                            lo += 3;
                        } else if (lo + 1 < hi and b == 0xC2 and s[lo + 1] == 0xA0) {
                            lo += 2;
                        } else if (lo + 2 < hi and b == 0xEF and s[lo + 1] == 0xBB and s[lo + 2] == 0xBF) {
                            lo += 3;
                        } else break;
                    }
                    while (hi > lo) {
                        const b = s[hi - 1];
                        if (b == ' ' or b == '\t' or b == '\r' or b == '\n' or b == 0x0b or b == 0x0c) {
                            hi -= 1;
                        } else if (hi >= lo + 3 and s[hi - 3] == 0xE3 and s[hi - 2] == 0x80 and s[hi - 1] == 0x80) {
                            hi -= 3;
                        } else if (hi >= lo + 2 and s[hi - 2] == 0xC2 and s[hi - 1] == 0xA0) {
                            hi -= 2;
                        } else if (hi >= lo + 3 and s[hi - 3] == 0xEF and s[hi - 2] == 0xBB and s[hi - 1] == 0xBF) {
                            hi -= 3;
                        } else break;
                    }
                    const trimmed = s[lo..hi];
                    if (trimmed.len == 0) return if (cfg.dialect == .liko12) 0.0 else std.math.nan(f64);
                    if (trimmed.len >= 2 and trimmed[0] == '0' and (trimmed[1] == 'x' or trimmed[1] == 'X')) {
                        var acc: f64 = 0.0;
                        for (trimmed[2..]) |c| {
                            if (!isHex(c)) return std.math.nan(f64);
                            acc = acc * 16.0 + @as(f64, @floatFromInt(hexVal(c)));
                        }
                        return acc;
                    }
                    return std.fmt.parseFloat(f64, trimmed) catch std.math.nan(f64);
                },
                .boolean => if (cfg.dialect == .liko12) (if (v.asBool()) 1.0 else 0.0) else std.math.nan(f64),
                .nil => if (cfg.dialect == .liko12) 0.0 else std.math.nan(f64),
                else => std.math.nan(f64),
            };
        }

        pub fn requireFinite(v: f64, err: ExecError) ExecError!f64 {
            if (!std.math.isFinite(v)) return err;
            return v;
        }

        pub fn formatNum(buf: []u8, raw: f64) []const u8 {
            if (std.math.isNan(raw)) return "nan";
            if (std.math.isPositiveInf(raw)) return "inf";
            if (std.math.isNegativeInf(raw)) return "-inf";
            const n: f64 = if (raw == 0.0) 0.0 else raw;
            if (@trunc(n) == n and @abs(n) < 9007199254740992.0) {
                const iv: i64 = @intFromFloat(n);
                return std.fmt.bufPrint(buf, "{d}", .{iv}) catch "0";
            }
            const s = std.fmt.bufPrint(buf, "{d}", .{n}) catch "0";
            return s;
        }

        pub fn valueToStr(self: *Self, v: Value) ExecError!u32 {
            return switch (v.tag) {
                .nil => self.internStr(if (cfg.dialect == .pico8) "[nil]" else "nil", false),
                .boolean => self.internStr(if (v.asBool()) "true" else "false", false),
                .number => {
                    var nbuf: [64]u8 = undefined;
                    const s = formatNum(&nbuf, v.asNum());
                    return self.internStr(s, false);
                },
                .string => v.asU32(),
                .table => self.internStr(if (cfg.dialect == .pico8) "[table]" else "table", false),
                .func, .native, .iter => self.internStr(if (cfg.dialect == .pico8) "[function]" else "function", false),
            };
        }

        // ---------- Evaluator ----------

        pub fn runChunk(self: *Self) ExecError!MultiVal {
            self.breaking = false;
            self.returning = false;
            self.ret_val = MultiVal.empty();
            const env = try self.allocEnv(0);
            try self.execBlock(self.root_node, env);
            const res = self.ret_val;
            self.returning = false;
            return res;
        }

        pub fn callValue(self: *Self, callee: Value, args: []const Value) ExecError!MultiVal {
            if (cfg.dialect != .liko12) try self.chargeFuel(1);
            if (callee.tag == .native) {
                const nid = callee.asU32();
                return self.callNative(nid, args);
            }
            if (callee.tag != .func) {
                return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
            }
            self.call_depth += 1;
            if (self.call_depth > cfg.max_call_depth) {
                self.call_depth -= 1;
                return if (cfg.dialect == .liko12) error.StackOverflow else error.CallDepthExceeded;
            }
            defer self.call_depth -= 1;

            const cid = callee.asU32();
            var func_id: u32 = cid;
            var parent_env: u32 = 0;
            if (cfg.lexical_closures) {
                if (cid == 0 or cid > self.closure_count) return error.RuntimeError;
                func_id = self.closures[cid - 1].func_id;
                parent_env = self.closures[cid - 1].env_id;
            }
            if (func_id == 0 or func_id > self.func_count) return error.RuntimeError;
            const fdef = self.func_defs[func_id - 1];

            if (cfg.dialect == .liko12 and fdef.params_len > 0) {
                try self.chargeFuel(@as(u32, fdef.params_len) * 2);
            }

            // Save env_count / env_var_count / vararg_count for non-closure stack reclamation when !lexical_closures
            const saved_env_count = self.env_count;
            const saved_closure_count = self.closure_count;
            const saved_vararg_count = self.vararg_count;

            const frame_env = try self.allocEnv(parent_env);
            var pi: u32 = 0;
            while (pi < fdef.params_len) : (pi += 1) {
                const pname = self.node_lists[fdef.params_start + pi];
                const aval = if (pi < args.len) args[pi] else Value.nil;
                try self.envDefine(frame_env, pname, aval);
            }
            if (fdef.has_vararg and args.len > fdef.params_len) {
                const extra = args.len - fdef.params_len;
                if (self.vararg_count + extra > cfg.max_varargs) return error.MemoryLimitExceeded;
                self.envs[frame_env - 1].vararg_start = self.vararg_count;
                self.envs[frame_env - 1].vararg_len = @intCast(extra);
                var k: usize = 0;
                while (k < extra) : (k += 1) {
                    self.varargs[self.vararg_count + k] = args[fdef.params_len + k];
                }
                self.vararg_count += @intCast(extra);
            }

            const prev_breaking = self.breaking;
            const prev_returning = self.returning;
            const prev_ret = self.ret_val;
            self.breaking = false;
            self.returning = false;
            self.ret_val = MultiVal.empty();

            const exec_res = self.execBlock(fdef.body_node, frame_env);

            const result = if (self.returning) self.ret_val else MultiVal.empty();
            self.breaking = prev_breaking;
            self.returning = prev_returning;
            self.ret_val = prev_ret;

            if (!cfg.lexical_closures or self.closure_count == saved_closure_count) {
                self.reclaimEnvsSince(saved_env_count);
                self.vararg_count = saved_vararg_count;
            }

            try exec_res;
            return result;
        }

        fn maybeReclaimEnvs(self: *Self, saved_ec: u32, saved_cc: u32) void {
            if (!cfg.lexical_closures or self.closure_count == saved_cc) {
                self.reclaimEnvsSince(saved_ec);
            }
        }

        fn reclaimEnvsSince(self: *Self, saved_env_count: u32) void {
            var ei = self.env_count;
            while (ei > saved_env_count) : (ei -= 1) {
                const env = &self.envs[ei - 1];
                var cur = env.head_var;
                while (cur != 0) {
                    const nxt = self.env_vars[cur - 1].next;
                    self.env_vars[cur - 1].in_use = false;
                    self.env_vars[cur - 1].next = self.free_env_var_head;
                    self.free_env_var_head = cur;
                    cur = nxt;
                }
                env.alive = false;
            }
            self.env_count = saved_env_count;
        }

        fn execBlock(self: *Self, block_node: u32, env: u32) ExecError!void {
            var cur_blk = block_node;
            while (cur_blk != 0) {
                const nd = self.nodes[cur_blk];
                var i: u32 = 0;
                while (i < nd.b) : (i += 1) {
                    if (self.breaking or self.returning) return;
                    const stmt = self.node_lists[nd.a + i];
                    try self.execStmt(stmt, env);
                }
                cur_blk = nd.c;
            }
        }

        fn evalExprList(self: *Self, start: u32, len: u32, env: u32, out: []Value) ExecError!usize {
            var count: usize = 0;
            var i: u32 = 0;
            while (i < len) : (i += 1) {
                const enode = self.node_lists[start + i];
                if (i + 1 == len and cfg.multi_return) {
                    if (cfg.dialect != .liko12) {
                        const k = self.nodes[enode].kind;
                        if (k != .e_call and k != .e_method_call and k != .e_vararg) {
                            try self.chargeFuel(1);
                        }
                    }
                    const mv = try self.evalExprMulti(enode, env);
                    if (mv.len == 0) {
                        if (count < out.len) {
                            out[count] = Value.nil;
                            count += 1;
                        }
                    } else {
                        var k: u32 = 0;
                        while (k < mv.len and count < out.len) : (k += 1) {
                            out[count] = mv.vals[k];
                            count += 1;
                        }
                    }
                } else {
                    const v = try self.evalExpr(enode, env);
                    if (count < out.len) {
                        out[count] = v;
                        count += 1;
                    }
                }
            }
            return count;
        }

        fn execStmt(self: *Self, node_id: u32, env: u32) ExecError!void {
            try self.chargeFuel(1);
            const nd = self.nodes[node_id];
            switch (nd.kind) {
                .s_block => {
                    const saved_ec = self.env_count;
                    const saved_cc = self.closure_count;
                    const sub = try self.allocEnv(env);
                    const res = self.execBlock(node_id, sub);
                    self.maybeReclaimEnvs(saved_ec, saved_cc);
                    try res;
                },
                .s_local => {
                    if (cfg.dialect == .liko12 and nd.b > 0) {
                        try self.chargeFuel(nd.b * 2);
                    }
                    const sp = self.val_sp;
                    const cap: u32 = @min(@as(u32, 32), @as(u32, @intCast(self.val_stack.len)) - sp);
                    self.val_sp = sp + cap;
                    defer self.val_sp = sp;
                    const vals = self.val_stack[sp .. sp + cap];
                    const vcount = if (nd.d > 0) try self.evalExprList(nd.c, nd.d, env, vals) else 0;
                    var i: u32 = 0;
                    while (i < nd.b) : (i += 1) {
                        const nsid = self.node_lists[nd.a + i];
                        const v = if (i < vcount) vals[i] else Value.nil;
                        if (cfg.dialect == .liko12 and nd.aux != 0) {
                            if (nsid != 0) try self.tableSet(self.globals_table, Value.fromStr(nsid), v);
                        } else {
                            try self.envDefine(env, nsid, v);
                        }
                    }
                },
                .s_local_func => {
                    if (cfg.dialect == .liko12 and nd.aux != 0) {
                        try self.tableSet(self.globals_table, Value.fromStr(nd.a), Value.fromFunc(nd.b));
                        return;
                    }
                    try self.envDefine(env, nd.a, Value.nil);
                    const cid = try self.allocClosure(nd.b, env);
                    try self.envDefine(env, nd.a, Value.fromFunc(cid));
                },
                .s_func_decl => {
                    const cid = try self.allocClosure(nd.b, env);
                    try self.assignTarget(nd.a, Value.fromFunc(cid), env);
                },
                .s_assign => {
                    if (cfg.dialect == .liko12 and nd.b > 0) {
                        try self.chargeFuel(nd.b * 2);
                    }
                    const sp = self.val_sp;
                    if (sp + 96 > self.val_stack.len) return if (cfg.dialect == .liko12) error.StackOverflow else error.CallDepthExceeded;
                    self.val_sp = sp + 96;
                    defer self.val_sp = sp;
                    const rhs_vals = self.val_stack[sp .. sp + 32];
                    const rcount = try self.evalExprList(nd.c, nd.d, env, rhs_vals);
                    if (nd.b == 1) {
                        const v = if (rcount > 0) rhs_vals[0] else Value.nil;
                        try self.assignTarget(self.node_lists[nd.a], v, env);
                    } else if (nd.b <= 32) {
                        const objs = self.val_stack[sp + 32 .. sp + 64];
                        const keys = self.val_stack[sp + 64 .. sp + 96];
                        var i: u32 = 0;
                        while (i < nd.b) : (i += 1) {
                            const tn = self.nodes[self.node_lists[nd.a + i]];
                            if (tn.kind == .e_field) {
                                objs[i] = try self.evalExpr(tn.a, env);
                                keys[i] = Value.fromStr(tn.b);
                            } else if (tn.kind == .e_index) {
                                objs[i] = try self.evalExpr(tn.a, env);
                                keys[i] = try self.evalExpr(tn.b, env);
                            }
                        }
                        i = 0;
                        while (i < nd.b) : (i += 1) {
                            const tn = self.nodes[self.node_lists[nd.a + i]];
                            const v = if (i < rcount) rhs_vals[i] else Value.nil;
                            if (tn.kind == .e_ident) {
                                try self.envSet(env, tn.a, tn.b, v);
                            } else {
                                if (objs[i].tag != .table) return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                                try self.tableSet(objs[i].asU32(), keys[i], v);
                            }
                        }
                    } else {
                        var i: u32 = 0;
                        while (i < nd.b) : (i += 1) {
                            const v = if (i < rcount) rhs_vals[i] else Value.nil;
                            try self.assignTarget(self.node_lists[nd.a + i], v, env);
                        }
                    }
                },
                .s_compound_assign => {
                    const tn = self.nodes[nd.a];
                    const rhs = try self.evalExpr(nd.b, env);
                    const op: BinOp = @enumFromInt(nd.op);
                    if (tn.kind == .e_ident) {
                        const cur = try self.envGet(env, tn.a, tn.b);
                        const next_v = try self.evalBinOp(op, cur, rhs);
                        try self.envSet(env, tn.a, tn.b, next_v);
                    } else if (tn.kind == .e_field) {
                        const obj = try self.evalExpr(tn.a, env);
                        if (obj.tag != .table) return error.RuntimeError;
                        const cur = self.tableGet(obj.asU32(), Value.fromStr(tn.b));
                        const next_v = try self.evalBinOp(op, cur, rhs);
                        try self.tableSet(obj.asU32(), Value.fromStr(tn.b), next_v);
                    } else if (tn.kind == .e_index) {
                        const obj = try self.evalExpr(tn.a, env);
                        if (obj.tag != .table) return error.RuntimeError;
                        const k = try self.evalExpr(tn.b, env);
                        const cur = self.tableGet(obj.asU32(), k);
                        const next_v = try self.evalBinOp(op, cur, rhs);
                        try self.tableSet(obj.asU32(), k, next_v);
                    }
                },
                .s_if => {
                    const cond = try self.evalExpr(nd.a, env);
                    if (cond.isTruthy()) {
                        const saved_ec = self.env_count;
                        const saved_cc = self.closure_count;
                        const sub = try self.allocEnv(env);
                        const res = self.execBlock(nd.b, sub);
                        self.maybeReclaimEnvs(saved_ec, saved_cc);
                        try res;
                    } else if (nd.c != 0) {
                        const en = self.nodes[nd.c];
                        if (en.kind == .s_if) {
                            try self.execStmt(nd.c, env);
                        } else {
                            const saved_ec = self.env_count;
                            const saved_cc = self.closure_count;
                            const sub = try self.allocEnv(env);
                            const res = self.execBlock(nd.c, sub);
                            self.maybeReclaimEnvs(saved_ec, saved_cc);
                            try res;
                        }
                    }
                },
                .s_while => {
                    while (true) {
                        try self.chargeFuel(1);
                        const cond = try self.evalExpr(nd.a, env);
                        if (!cond.isTruthy()) break;
                        const saved_ec = self.env_count;
                        const saved_cc = self.closure_count;
                        const sub = try self.allocEnv(env);
                        const res = self.execBlock(nd.b, sub);
                        self.maybeReclaimEnvs(saved_ec, saved_cc);
                        try res;
                        if (self.breaking) {
                            self.breaking = false;
                            break;
                        }
                        if (self.returning) break;
                    }
                },
                .s_repeat => {
                    while (true) {
                        try self.chargeFuel(1);
                        const saved_ec = self.env_count;
                        const saved_cc = self.closure_count;
                        const sub = try self.allocEnv(env);
                        const res = self.execBlock(nd.a, sub);
                        if (res) |_| {} else |e| {
                            self.maybeReclaimEnvs(saved_ec, saved_cc);
                            return e;
                        }
                        if (self.breaking) {
                            self.breaking = false;
                            self.maybeReclaimEnvs(saved_ec, saved_cc);
                            break;
                        }
                        if (self.returning) {
                            self.maybeReclaimEnvs(saved_ec, saved_cc);
                            break;
                        }
                        const cond = self.evalExpr(nd.b, sub);
                        self.maybeReclaimEnvs(saved_ec, saved_cc);
                        if ((try cond).isTruthy()) break;
                    }
                },
                .s_for_num => {
                    const start_v = try self.toNum(try self.evalExpr(self.node_lists[nd.b], env));
                    const stop_v = try self.toNum(try self.evalExpr(self.node_lists[nd.b + 1], env));
                    const step_node = self.node_lists[nd.b + 2];
                    const step_v: f64 = if (step_node != 0) try self.toNum(try self.evalExpr(step_node, env)) else 1.0;
                    if (!std.math.isFinite(start_v) or !std.math.isFinite(stop_v) or !std.math.isFinite(step_v) or step_v == 0.0) {
                        return if (cfg.dialect == .liko12) error.ValueError else error.RuntimeError;
                    }
                    var iv = start_v;
                    while ((step_v > 0.0 and iv <= stop_v) or (step_v < 0.0 and iv >= stop_v)) {
                        try self.chargeFuel(1);
                        const saved_ec = self.env_count;
                        const saved_cc = self.closure_count;
                        const sub = try self.allocEnv(env);
                        try self.envDefine(sub, nd.a, Value.fromNum(iv));
                        const res = self.execBlock(nd.c, sub);
                        self.maybeReclaimEnvs(saved_ec, saved_cc);
                        try res;
                        if (self.breaking) {
                            self.breaking = false;
                            break;
                        }
                        if (self.returning) break;
                        iv += step_v;
                    }
                },
                .s_for_in => {
                    var iter_vals: [8]Value = [_]Value{Value.nil} ** 8;
                    _ = try self.evalExprList(nd.b, nd.c, env, &iter_vals);
                    const iter_fn = iter_vals[0];
                    const iter_state = iter_vals[1];
                    var ctrl = iter_vals[2];

                    if (iter_fn.tag == .iter) {
                        // Fast path for liko12 pairs/ipairs iter objects
                        const mode: u8 = @truncate(iter_fn.payload >> 32);
                        const tid: u32 = iter_fn.asU32();
                        if (tid == 0 or tid > self.table_count) return;
                        if (mode == 1) {
                            // ipairs
                            var idx: u32 = 1;
                            while (true) : (idx += 1) {
                                try self.chargeFuel(1);
                                const v = self.tableGet(tid, Value.fromNum(@floatFromInt(idx)));
                                if (v.tag == .nil) break;
                                const saved_ec = self.env_count;
                                const sub = try self.allocEnv(env);
                                if (nd.aux >= 1) try self.envDefine(sub, self.node_lists[nd.a], Value.fromNum(@floatFromInt(idx)));
                                if (nd.aux >= 2) try self.envDefine(sub, self.node_lists[nd.a + 1], v);
                                const res = self.execBlock(nd.d, sub);
                                if (!cfg.lexical_closures) self.reclaimEnvsSince(saved_ec);
                                try res;
                                if (self.breaking) {
                                    self.breaking = false;
                                    break;
                                }
                                if (self.returning) break;
                            }
                        } else {
                            // pairs
                            var cur_e = self.tables[tid - 1].head_order;
                            while (cur_e != 0) {
                                try self.chargeFuel(1);
                                const e = self.entries[cur_e - 1];
                                cur_e = e.order_next;
                                const saved_ec = self.env_count;
                                const sub = try self.allocEnv(env);
                                if (nd.aux >= 1) try self.envDefine(sub, self.node_lists[nd.a], e.key);
                                if (nd.aux >= 2) try self.envDefine(sub, self.node_lists[nd.a + 1], e.val);
                                const res = self.execBlock(nd.d, sub);
                                if (!cfg.lexical_closures) self.reclaimEnvsSince(saved_ec);
                                try res;
                                if (self.breaking) {
                                    self.breaking = false;
                                    break;
                                }
                                if (self.returning) break;
                            }
                        }
                        return;
                    }

                    // Generic Lua iterator protocol: `iter_fn(iter_state, ctrl)`
                    while (true) {
                        try self.chargeFuel(1);
                        const step_args = [_]Value{ iter_state, ctrl };
                        const res = try self.callValue(iter_fn, &step_args);
                        const first = res.first();
                        if (first.tag == .nil) break;
                        ctrl = first;
                        const saved_ec = self.env_count;
                        const sub = try self.allocEnv(env);
                        var ni: u32 = 0;
                        while (ni < nd.aux) : (ni += 1) {
                            const nsid = self.node_lists[nd.a + ni];
                            const v = if (ni < res.len) res.vals[ni] else Value.nil;
                            try self.envDefine(sub, nsid, v);
                        }
                        const bres = self.execBlock(nd.d, sub);
                        if (!cfg.lexical_closures) self.reclaimEnvsSince(saved_ec);
                        try bres;
                        if (self.breaking) {
                            self.breaking = false;
                            break;
                        }
                        if (self.returning) break;
                    }
                },
                .s_return => {
                    var mv = MultiVal.empty();
                    if (nd.b > 0) {
                        mv.len = @intCast(try self.evalExprList(nd.a, nd.b, env, &mv.vals));
                    }
                    self.ret_val = mv;
                    self.returning = true;
                },
                .s_break => {
                    self.breaking = true;
                },
                .s_call_stmt => {
                    _ = try self.evalExprMulti(nd.a, env);
                },
                else => {},
            }
        }

        fn assignTarget(self: *Self, target_node: u32, val: Value, env: u32) ExecError!void {
            const tn = self.nodes[target_node];
            switch (tn.kind) {
                .e_ident => try self.envSet(env, tn.a, tn.b, val),
                .e_field => {
                    const obj = try self.evalExpr(tn.a, env);
                    if (obj.tag != .table) return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                    try self.tableSet(obj.asU32(), Value.fromStr(tn.b), val);
                },
                .e_index => {
                    const obj = try self.evalExpr(tn.a, env);
                    if (obj.tag != .table) return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                    const k = try self.evalExpr(tn.b, env);
                    if (cfg.dialect == .liko12 and k.tag == .string) {
                        const ks = self.getStr(k.asU32());
                        if (ks.len > 32) try self.chargeFuel(@intCast((ks.len + 63) / 64));
                    }
                    try self.tableSet(obj.asU32(), k, val);
                },
                else => return error.RuntimeError,
            }
        }

        fn evalExpr(self: *Self, node_id: u32, env: u32) ExecError!Value {
            if (cfg.dialect != .liko12) {
                const k = self.nodes[node_id].kind;
                if (k == .e_call or k == .e_method_call or k == .e_vararg) {
                    try self.chargeFuel(1);
                }
            }
            const mv = try self.evalExprMulti(node_id, env);
            return mv.first();
        }

        fn evalExprMulti(self: *Self, node_id: u32, env: u32) ExecError!MultiVal {
            try self.chargeFuel(1);
            const nd = self.nodes[node_id];
            switch (nd.kind) {
                .e_nil => return MultiVal.one(Value.nil),
                .e_bool => return MultiVal.one(Value.fromBool(nd.a != 0)),
                .e_num => return MultiVal.one(Value.fromNum(nd.num)),
                .e_str => return MultiVal.one(Value.fromStr(nd.a)),
                .e_ident => return MultiVal.one(try self.envGet(env, nd.a, nd.b)),
                .e_paren => return MultiVal.one(try self.evalExpr(nd.a, env)),
                .e_vararg => {
                    var mv = MultiVal.empty();
                    var cur = env;
                    while (cur != 0) {
                        const e = &self.envs[cur - 1];
                        if (e.vararg_len > 0) {
                            const take = @min(e.vararg_len, 8);
                            var k: u32 = 0;
                            while (k < take) : (k += 1) {
                                mv.vals[k] = self.varargs[e.vararg_start + k];
                            }
                            mv.len = take;
                            break;
                        }
                        cur = e.parent;
                    }
                    return mv;
                },
                .e_func => {
                    const cid = try self.allocClosure(nd.a, env);
                    return MultiVal.one(Value.fromFunc(cid));
                },
                .e_table => {
                    const tid = try self.allocTable();
                    var list_idx: u32 = 1;
                    var i: u32 = 0;
                    while (i < nd.b) : (i += 1) {
                        const kn = self.node_lists[nd.a + i * 2];
                        const vn = self.node_lists[nd.a + i * 2 + 1];
                        if (kn != 0) {
                            const kv = try self.evalExpr(kn, env);
                            const vv = try self.evalExpr(vn, env);
                            try self.tableSet(tid, kv, vv);
                        } else if (i + 1 == nd.b and cfg.multi_return) {
                            const mv = try self.evalExprMulti(vn, env);
                            var k: u32 = 0;
                            while (k < mv.len) : (k += 1) {
                                try self.tableSet(tid, Value.fromNum(@floatFromInt(list_idx)), mv.vals[k]);
                                list_idx += 1;
                            }
                        } else {
                            const vv = try self.evalExpr(vn, env);
                            try self.tableSet(tid, Value.fromNum(@floatFromInt(list_idx)), vv);
                            list_idx += 1;
                        }
                    }
                    return MultiVal.one(Value.fromTable(tid));
                },
                .e_field => {
                    const obj = try self.evalExpr(nd.a, env);
                    if (cfg.dialect != .liko12) try self.chargeFuel(1);
                    if (obj.tag != .table) return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                    return MultiVal.one(self.tableGet(obj.asU32(), Value.fromStr(nd.b)));
                },
                .e_index => {
                    const obj = try self.evalExpr(nd.a, env);
                    if (obj.tag != .table) return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                    const k = try self.evalExpr(nd.b, env);
                    if (cfg.dialect == .liko12 and k.tag == .string) {
                        const ks = self.getStr(k.asU32());
                        if (ks.len > 32) try self.chargeFuel(@intCast((ks.len + 63) / 64));
                    }
                    return MultiVal.one(self.tableGet(obj.asU32(), k));
                },
                .e_unary => {
                    const v = try self.evalExpr(nd.a, env);
                    const op: UnOp = @enumFromInt(nd.op);
                    return switch (op) {
                        .l_not => MultiVal.one(Value.fromBool(!v.isTruthy())),
                        .neg => {
                            const n = try self.toNum(v);
                            if (cfg.strict_finite_math) {
                                return MultiVal.one(Value.fromNum(try requireFinite(-n, error.NumericOverflow)));
                            }
                            if (std.math.isNan(n)) return error.RuntimeError;
                            return MultiVal.one(Value.fromNum(-n));
                        },
                        .len => {
                            if (v.tag == .string) {
                                return MultiVal.one(Value.fromNum(@floatFromInt(utf16Len(self.getStr(v.asU32())))));
                            }
                            if (v.tag == .table) {
                                return MultiVal.one(Value.fromNum(@floatFromInt(try self.tableLen(v.asU32()))));
                            }
                            return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                        },
                        .b_not => {
                            const n = try self.toNum(v);
                            if (std.math.isNan(n)) {
                                if (cfg.dialect == .pico8) return MultiVal.one(Value.fromNum(@floatFromInt(~@as(i32, 0))));
                                return error.RuntimeError;
                            }
                            const iv: i32 = floatToI32(n);
                            return MultiVal.one(Value.fromNum(@floatFromInt(~iv)));
                        },
                    };
                },
                .e_binary => {
                    const op: BinOp = @enumFromInt(nd.op);
                    if (op == .l_and) {
                        const lv = try self.evalExpr(nd.a, env);
                        if (!lv.isTruthy()) return MultiVal.one(lv);
                        return MultiVal.one(try self.evalExpr(nd.b, env));
                    }
                    if (op == .l_or) {
                        const lv = try self.evalExpr(nd.a, env);
                        if (lv.isTruthy()) return MultiVal.one(lv);
                        return MultiVal.one(try self.evalExpr(nd.b, env));
                    }
                    const lv = try self.evalExpr(nd.a, env);
                    const rv = try self.evalExpr(nd.b, env);
                    return MultiVal.one(try self.evalBinOp(op, lv, rv));
                },
                .e_call => {
                    const callee = try self.evalExpr(nd.a, env);
                    const sp = self.val_sp;
                    if (sp + 32 > self.val_stack.len) return if (cfg.dialect == .liko12) error.StackOverflow else error.CallDepthExceeded;
                    self.val_sp = sp + 32;
                    defer self.val_sp = sp;
                    const args = self.val_stack[sp .. sp + 32];
                    const acount = if (nd.c > 0) try self.evalExprList(nd.b, nd.c, env, args) else 0;
                    return self.callValue(callee, args[0..acount]);
                },
                .e_method_call => {
                    const obj = try self.evalExpr(nd.a, env);
                    const method = if (cfg.dialect == .liko12) blk: {
                        const table = if (obj.tag == .table)
                            obj.asU32()
                        else if (obj.tag == .string)
                            self.string_table
                        else
                            return error.RuntimeError;
                        break :blk self.tableGet(table, Value.fromStr(nd.b));
                    } else blk: {
                        if (obj.tag != .table) return error.RuntimeError;
                        break :blk self.tableGet(obj.asU32(), Value.fromStr(nd.b));
                    };
                    const sp = self.val_sp;
                    if (sp + 32 > self.val_stack.len) return if (cfg.dialect == .liko12) error.StackOverflow else error.CallDepthExceeded;
                    self.val_sp = sp + 32;
                    defer self.val_sp = sp;
                    const args = self.val_stack[sp .. sp + 32];
                    args[0] = obj;
                    const acount = if (nd.d > 0) try self.evalExprList(nd.c, nd.d, env, args[1..]) else 0;
                    return self.callValue(method, args[0 .. acount + 1]);
                },
                else => return MultiVal.empty(),
            }
        }

        fn floatToI32(n: f64) i32 {
            if (!std.math.isFinite(n)) return 0;
            const t = @trunc(n);
            const m = @mod(t, 4294967296.0);
            const u: u32 = @intFromFloat(m);
            return @bitCast(u);
        }

        noinline fn evalBinOp(self: *Self, op: BinOp, lv: Value, rv: Value) ExecError!Value {
            switch (op) {
                .eq => {
                    if (cfg.dialect == .liko12 and lv.tag == .string and rv.tag == .string) {
                        const ls = self.getStr(lv.asU32());
                        const rs = self.getStr(rv.asU32());
                        const m = @min(ls.len, rs.len);
                        if (m > 32) try self.chargeFuel(@intCast((m + 63) / 64));
                    }
                    return Value.fromBool(self.valueEqual(lv, rv));
                },
                .neq => {
                    if (cfg.dialect == .liko12 and lv.tag == .string and rv.tag == .string) {
                        const ls = self.getStr(lv.asU32());
                        const rs = self.getStr(rv.asU32());
                        const m = @min(ls.len, rs.len);
                        if (m > 32) try self.chargeFuel(@intCast((m + 63) / 64));
                    }
                    return Value.fromBool(!self.valueEqual(lv, rv));
                },
                .lt, .le, .gt, .ge => {
                    if (lv.tag == .string and rv.tag == .string) {
                        const ls = self.getStr(lv.asU32());
                        const rs = self.getStr(rv.asU32());
                        if (cfg.dialect == .liko12) {
                            const m = @min(ls.len, rs.len);
                            if (m > 32) try self.chargeFuel(@intCast((m + 63) / 64));
                        }
                        const ord = std.mem.order(u8, ls, rs);
                        return Value.fromBool(switch (op) {
                            .lt => ord == .lt,
                            .le => ord != .gt,
                            .gt => ord == .gt,
                            .ge => ord != .lt,
                            else => false,
                        });
                    }
                    if (lv.tag != .number or rv.tag != .number) {
                        return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                    }
                    const ln = lv.asNum();
                    const rn = rv.asNum();
                    if (std.math.isNan(ln) or std.math.isNan(rn)) {
                        if (cfg.dialect == .liko12) return error.TypeError;
                        return Value.fromBool(false);
                    }
                    return Value.fromBool(switch (op) {
                        .lt => ln < rn,
                        .le => ln <= rn,
                        .gt => ln > rn,
                        .ge => ln >= rn,
                        else => false,
                    });
                },
                .concat => {
                    const lsid = try self.valueToStr(lv);
                    const rsid = try self.valueToStr(rv);
                    const ls = self.getStr(lsid);
                    const rs = self.getStr(rsid);
                    const total_u16 = utf16Len(ls) + utf16Len(rs);
                    if (total_u16 > cfg.max_string_len) {
                        return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                    }
                    if (ls.len + rs.len > self.scratch_buf.len) {
                        return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                    }
                    if (cfg.dialect == .liko12 and total_u16 > 32) {
                        try self.chargeFuel(@intCast((total_u16 + 31) / 32));
                    }
                    @memcpy(self.scratch_buf[0..ls.len], ls);
                    @memcpy(self.scratch_buf[ls.len .. ls.len + rs.len], rs);
                    const out_sid = try self.internStr(self.scratch_buf[0 .. ls.len + rs.len], false);
                    return Value.fromStr(out_sid);
                },
                .add, .sub, .mul, .div, .idiv, .mod, .pow => {
                    const ln = try self.toNum(lv);
                    const rn = try self.toNum(rv);
                    if (!cfg.strict_finite_math and (std.math.isNan(ln) or std.math.isNan(rn))) {
                        // In Lua 5.3 / PICO-8, non-numeric arithmetic is runtime_error if not number
                        if (lv.tag != .number and lv.tag != .string) return error.RuntimeError;
                        if (rv.tag != .number and rv.tag != .string) return error.RuntimeError;
                    }
                    if (cfg.error_on_div_zero and (op == .div or op == .idiv or op == .mod) and rn == 0.0) {
                        return error.DivisionByZero;
                    }
                    const res: f64 = switch (op) {
                        .add => ln + rn,
                        .sub => ln - rn,
                        .mul => ln * rn,
                        .div => ln / rn,
                        .idiv => @floor(ln / rn),
                        .mod => ln - @floor(ln / rn) * rn,
                        .pow => std.math.pow(f64, ln, rn),
                        else => 0.0,
                    };
                    if (cfg.strict_finite_math) {
                        return Value.fromNum(try requireFinite(res, error.NumericOverflow));
                    }
                    return Value.fromNum(res);
                },
                .b_and, .b_or, .b_xor, .shl, .shr => {
                    const ln = try self.toNum(lv);
                    const rn = try self.toNum(rv);
                    if (cfg.dialect != .pico8 and (std.math.isNan(ln) or std.math.isNan(rn))) {
                        return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                    }
                    const li: i32 = floatToI32(ln);
                    const ri: i32 = floatToI32(rn);
                    const sh: u5 = @truncate(@as(u32, @bitCast(ri)));
                    const out_f: f64 = switch (op) {
                        .b_and => @floatFromInt(li & ri),
                        .b_or => @floatFromInt(li | ri),
                        .b_xor => @floatFromInt(li ^ ri),
                        .shl => @floatFromInt(li << sh),
                        .shr => if (cfg.dialect == .pico8)
                            @floatFromInt(li >> sh)
                        else
                            @floatFromInt(@as(u32, @bitCast(li)) >> sh),
                        else => 0.0,
                    };
                    return Value.fromNum(out_f);
                },
                else => return Value.nil,
            }
        }

        // ---------- Shared Standard Library ----------

        pub fn registerSharedStdlib(self: *Self) ExecError!void {
            const ro = (cfg.dialect == .liko12);
            if (cfg.dialect == .pico8) {
                try self.setGlobal("type", Value.fromNative(NativeId.TYPE));
                try self.setGlobal("tostr", Value.fromNative(NativeId.TOSTRING));
                try self.setGlobal("tonum", Value.fromNative(NativeId.TONUMBER));
                try self.setGlobal("pairs", Value.fromNative(NativeId.PAIRS));
                try self.setGlobal("ipairs", Value.fromNative(NativeId.IPAIRS));
                try self.setGlobal("add", Value.fromNative(NativeId.P8_ADD));
                try self.setGlobal("del", Value.fromNative(NativeId.P8_DEL));
                try self.setGlobal("deli", Value.fromNative(NativeId.P8_DELI));
                try self.setGlobal("all", Value.fromNative(NativeId.P8_ALL));
                try self.setGlobal("count", Value.fromNative(NativeId.P8_COUNT));
                try self.setGlobal("foreach", Value.fromNative(NativeId.P8_FOREACH));
                try self.setGlobal("flr", Value.fromNative(NativeId.MATH_FLOOR));
                try self.setGlobal("ceil", Value.fromNative(NativeId.MATH_CEIL));
                try self.setGlobal("abs", Value.fromNative(NativeId.MATH_ABS));
                try self.setGlobal("min", Value.fromNative(NativeId.MATH_MIN));
                try self.setGlobal("max", Value.fromNative(NativeId.MATH_MAX));
                try self.setGlobal("mid", Value.fromNative(NativeId.P8_MID));
                try self.setGlobal("sgn", Value.fromNative(NativeId.P8_SGN));
                try self.setGlobal("sqrt", Value.fromNative(NativeId.MATH_SQRT));
                try self.setGlobal("sin", Value.fromNative(NativeId.P8_SIN));
                try self.setGlobal("cos", Value.fromNative(NativeId.P8_COS));
                try self.setGlobal("atan2", Value.fromNative(NativeId.P8_ATAN2));
                try self.setGlobal("rnd", Value.fromNative(NativeId.P8_RND));
                try self.setGlobal("srand", Value.fromNative(NativeId.P8_SRAND));
                try self.setGlobal("band", Value.fromNative(NativeId.P8_BAND));
                try self.setGlobal("bor", Value.fromNative(NativeId.P8_BOR));
                try self.setGlobal("bxor", Value.fromNative(NativeId.P8_BXOR));
                try self.setGlobal("bnot", Value.fromNative(NativeId.P8_BNOT));
                try self.setGlobal("shl", Value.fromNative(NativeId.P8_SHL));
                try self.setGlobal("shr", Value.fromNative(NativeId.P8_SHR));
                try self.setGlobal("lshr", Value.fromNative(NativeId.P8_LSHR));
                try self.setGlobal("sub", Value.fromNative(NativeId.STR_SUB));
                try self.setGlobal("chr", Value.fromNative(NativeId.STR_CHAR));
                try self.setGlobal("ord", Value.fromNative(NativeId.STR_BYTE));
                return;
            }

            // math table
            const mt = try self.allocTableRaw(false, .math);
            self.math_table = mt;
            try self.tblSetStr(mt, "pi", Value.fromNum(std.math.pi));
            try self.tblSetStr(mt, "abs", Value.fromNative(NativeId.MATH_ABS));
            try self.tblSetStr(mt, "floor", Value.fromNative(NativeId.MATH_FLOOR));
            try self.tblSetStr(mt, "ceil", Value.fromNative(NativeId.MATH_CEIL));
            try self.tblSetStr(mt, "sqrt", Value.fromNative(NativeId.MATH_SQRT));
            try self.tblSetStr(mt, "sin", Value.fromNative(NativeId.MATH_SIN));
            try self.tblSetStr(mt, "cos", Value.fromNative(NativeId.MATH_COS));
            try self.tblSetStr(mt, "min", Value.fromNative(NativeId.MATH_MIN));
            try self.tblSetStr(mt, "max", Value.fromNative(NativeId.MATH_MAX));
            try self.tblSetStr(mt, "random", Value.fromNative(NativeId.MATH_RANDOM));
            if (cfg.dialect == .lua53) {
                try self.tblSetStr(mt, "huge", Value.fromNum(std.math.inf(f64)));
                try self.tblSetStr(mt, "tan", Value.fromNative(NativeId.MATH_TAN));
                try self.tblSetStr(mt, "atan", Value.fromNative(NativeId.MATH_ATAN));
                try self.tblSetStr(mt, "atan2", Value.fromNative(NativeId.MATH_ATAN2));
                try self.tblSetStr(mt, "exp", Value.fromNative(NativeId.MATH_EXP));
                try self.tblSetStr(mt, "log", Value.fromNative(NativeId.MATH_LOG));
                try self.tblSetStr(mt, "deg", Value.fromNative(NativeId.MATH_DEG));
                try self.tblSetStr(mt, "rad", Value.fromNative(NativeId.MATH_RAD));
                try self.tblSetStr(mt, "fmod", Value.fromNative(NativeId.MATH_FMOD));
                try self.tblSetStr(mt, "tointeger", Value.fromNative(NativeId.MATH_TOINTEGER));
                try self.tblSetStr(mt, "randomseed", Value.fromNative(NativeId.MATH_RANDOMSEED));
            }
            self.tables[mt - 1].readonly = ro;
            try self.setGlobal("math", Value.fromTable(mt));

            // string table
            const st = try self.allocTableRaw(false, .string);
            self.string_table = st;
            try self.tblSetStr(st, "len", Value.fromNative(NativeId.STR_LEN));
            try self.tblSetStr(st, "upper", Value.fromNative(NativeId.STR_UPPER));
            try self.tblSetStr(st, "lower", Value.fromNative(NativeId.STR_LOWER));
            try self.tblSetStr(st, "sub", Value.fromNative(NativeId.STR_SUB));
            try self.tblSetStr(st, "format", Value.fromNative(NativeId.STR_FORMAT));
            if (cfg.dialect == .lua53) {
                try self.tblSetStr(st, "rep", Value.fromNative(NativeId.STR_REP));
                try self.tblSetStr(st, "byte", Value.fromNative(NativeId.STR_BYTE));
                try self.tblSetStr(st, "char", Value.fromNative(NativeId.STR_CHAR));
                try self.tblSetStr(st, "find", Value.fromNative(NativeId.STR_FIND));
            }
            self.tables[st - 1].readonly = ro;
            try self.setGlobal("string", Value.fromTable(st));

            // table table
            const tt = try self.allocTableRaw(false, .table);
            self.table_table = tt;
            try self.tblSetStr(tt, "insert", Value.fromNative(NativeId.TBL_INSERT));
            try self.tblSetStr(tt, "remove", Value.fromNative(NativeId.TBL_REMOVE));
            if (cfg.dialect == .lua53) {
                try self.tblSetStr(tt, "concat", Value.fromNative(NativeId.TBL_CONCAT));
                try self.tblSetStr(tt, "sort", Value.fromNative(NativeId.TBL_SORT));
            }
            self.tables[tt - 1].readonly = ro;
            try self.setGlobal("table", Value.fromTable(tt));

            // Global core functions
            try self.setGlobal("type", Value.fromNative(NativeId.TYPE));
            try self.setGlobal("pairs", Value.fromNative(NativeId.PAIRS));
            try self.setGlobal("ipairs", Value.fromNative(NativeId.IPAIRS));
            if (cfg.dialect == .lua53) {
                try self.setGlobal("tostring", Value.fromNative(NativeId.TOSTRING));
                try self.setGlobal("tonumber", Value.fromNative(NativeId.TONUMBER));
                try self.setGlobal("assert", Value.fromNative(NativeId.ASSERT));
                try self.setGlobal("select", Value.fromNative(NativeId.SELECT));
                try self.setGlobal("next", Value.fromNative(NativeId.NEXT));
            } else if (cfg.dialect == .liko12) {
                try self.setGlobal("tostr", Value.fromNative(NativeId.TOSTRING));
                try self.setGlobal("tonum", Value.fromNative(NativeId.TONUMBER));
                try self.setGlobal("flr", Value.fromNative(NativeId.MATH_FLOOR));
                try self.setGlobal("abs", Value.fromNative(NativeId.MATH_ABS));
                try self.setGlobal("min", Value.fromNative(NativeId.MATH_MIN));
                try self.setGlobal("max", Value.fromNative(NativeId.MATH_MAX));
                try self.setGlobal("sin", Value.fromNative(NativeId.MATH_SIN));
                try self.setGlobal("cos", Value.fromNative(NativeId.MATH_COS));
                try self.setGlobal("sqrt", Value.fromNative(NativeId.LIKO_SQRT));
            }
        }

        fn tblSetStr(self: *Self, tid: u32, key: []const u8, val: Value) ExecError!void {
            const sid = try self.internStr(key, true);
            try self.tableSet(tid, Value.fromStr(sid), val);
        }

        fn argAt(args: []const Value, i: usize) Value {
            return if (i < args.len) args[i] else Value.nil;
        }

        noinline fn callNative(self: *Self, nid: u32, args: []const Value) ExecError!MultiVal {
            if (nid >= NativeId.HOST_BASE) {
                if (self.host_fn) |hf| {
                    const cb: *const fn (?*anyopaque, *Self, u32, []const Value) ExecError!MultiVal = @ptrCast(@alignCast(hf));
                    return cb(self.host_ctx, self, nid, args);
                }
                return MultiVal.empty();
            }

            switch (nid) {
                NativeId.TYPE => {
                    const v = argAt(args, 0);
                    const s = switch (v.tag) {
                        .nil => "nil",
                        .boolean => "boolean",
                        .number => "number",
                        .string => "string",
                        .table => "table",
                        .func, .native, .iter => "function",
                    };
                    return MultiVal.one(Value.fromStr(try self.internStr(s, false)));
                },
                NativeId.TOSTRING => {
                    const sid = try self.valueToStr(argAt(args, 0));
                    return MultiVal.one(Value.fromStr(sid));
                },
                NativeId.TONUMBER => {
                    const v = argAt(args, 0);
                    if (args.len >= 2 and args[1].tag == .number and v.tag == .string) {
                        const base_f = args[1].asNum();
                        if (base_f >= 2 and base_f <= 36) {
                            const base: u8 = @intFromFloat(@trunc(base_f));
                            const s = std.mem.trim(u8, self.getStr(v.asU32()), " \t\r\n");
                            const iv = std.fmt.parseInt(i64, s, base) catch return MultiVal.one(Value.nil);
                            return MultiVal.one(Value.fromNum(@floatFromInt(iv)));
                        }
                    }
                    const n = try self.toNum(v);
                    if (!std.math.isFinite(n)) return MultiVal.one(Value.nil);
                    return MultiVal.one(Value.fromNum(n));
                },
                NativeId.ASSERT => {
                    const v = argAt(args, 0);
                    if (!v.isTruthy()) return error.RuntimeError;
                    var mv = MultiVal.empty();
                    const take = @min(args.len, 8);
                    var k: usize = 0;
                    while (k < take) : (k += 1) mv.vals[k] = args[k];
                    mv.len = @intCast(take);
                    return mv;
                },
                NativeId.SELECT => {
                    const a0 = argAt(args, 0);
                    if (a0.tag == .string and std.mem.eql(u8, self.getStr(a0.asU32()), "#")) {
                        return MultiVal.one(Value.fromNum(@floatFromInt(if (args.len > 0) args.len - 1 else 0)));
                    }
                    const idx_f = try self.toNum(a0);
                    if (!std.math.isFinite(idx_f)) return error.RuntimeError;
                    var idx: i64 = @intFromFloat(@trunc(idx_f));
                    const rest: i64 = if (args.len > 0) @intCast(args.len - 1) else 0;
                    if (idx < 0) idx = rest + idx + 1;
                    if (idx < 1) return error.RuntimeError;
                    var mv = MultiVal.empty();
                    var k: i64 = idx;
                    while (k <= rest and mv.len < 8) : (k += 1) {
                        mv.vals[mv.len] = args[@intCast(k)];
                        mv.len += 1;
                    }
                    return mv;
                },
                NativeId.PAIRS => {
                    const t = argAt(args, 0);
                    if (cfg.dialect == .liko12) {
                        return MultiVal.one(Value.fromIter(0, if (t.tag == .table) t.asU32() else 0));
                    }
                    var mv = MultiVal{ .len = 3 };
                    mv.vals[0] = Value.fromNative(NativeId.PAIR_NEXT);
                    mv.vals[1] = t;
                    mv.vals[2] = Value.nil;
                    return mv;
                },
                NativeId.IPAIRS => {
                    const t = argAt(args, 0);
                    if (cfg.dialect == .liko12) {
                        return MultiVal.one(Value.fromIter(1, if (t.tag == .table) t.asU32() else 0));
                    }
                    var mv = MultiVal{ .len = 3 };
                    mv.vals[0] = Value.fromNative(NativeId.IPAIR_NEXT);
                    mv.vals[1] = t;
                    mv.vals[2] = Value.fromNum(0.0);
                    return mv;
                },
                NativeId.NEXT, NativeId.PAIR_NEXT => {
                    const t = argAt(args, 0);
                    const k = argAt(args, 1);
                    if (t.tag != .table) return MultiVal.one(Value.nil);
                    const tid = t.asU32();
                    if (tid == 0 or tid > self.table_count) return MultiVal.one(Value.nil);
                    const tbl = &self.tables[tid - 1];
                    var cur: u32 = 0;
                    if (k.tag == .nil) {
                        cur = tbl.head_order;
                    } else {
                        // Find k in hash bucket, advance to order_next
                        const bucket = self.tableKeyBucket(tid, k);
                        var hc = self.hash_buckets[bucket];
                        while (hc != 0) {
                            const e = &self.entries[hc - 1];
                            if (e.table_id == tid and self.valueEqual(e.key, k)) {
                                cur = e.order_next;
                                break;
                            }
                            hc = e.hash_next;
                        }
                    }
                    if (cur == 0) return MultiVal.one(Value.nil);
                    var mv = MultiVal{ .len = 2 };
                    mv.vals[0] = self.entries[cur - 1].key;
                    mv.vals[1] = self.entries[cur - 1].val;
                    return mv;
                },
                NativeId.IPAIR_NEXT => {
                    const t = argAt(args, 0);
                    const idx_v = argAt(args, 1);
                    if (t.tag != .table) return MultiVal.one(Value.nil);
                    const next_i = (try self.toNum(idx_v)) + 1.0;
                    const v = self.tableGet(t.asU32(), Value.fromNum(next_i));
                    if (v.tag == .nil) return MultiVal.one(Value.nil);
                    var mv = MultiVal{ .len = 2 };
                    mv.vals[0] = Value.fromNum(next_i);
                    mv.vals[1] = v;
                    return mv;
                },
                NativeId.P8_ALL => {
                    // Snapshot-safe iterator that handles del() during iteration!
                    // We store a small iterator state table { t = tbl, i = 0, last = nil }
                    const t = argAt(args, 0);
                    const st = try self.allocTable();
                    try self.tableSet(st, Value.fromNum(1.0), t);
                    try self.tableSet(st, Value.fromNum(2.0), Value.fromNum(0.0));
                    var mv = MultiVal{ .len = 3 };
                    mv.vals[0] = Value.fromNative(NativeId.P8_ALL_NEXT);
                    mv.vals[1] = Value.fromTable(st);
                    mv.vals[2] = Value.nil;
                    return mv;
                },
                NativeId.P8_ALL_NEXT => {
                    const st = argAt(args, 0);
                    if (st.tag != .table) return MultiVal.one(Value.nil);
                    const st_id = st.asU32();
                    const t = self.tableGet(st_id, Value.fromNum(1.0));
                    if (t.tag != .table) return MultiVal.one(Value.nil);
                    const tid = t.asU32();
                    var idx: f64 = self.tableGet(st_id, Value.fromNum(2.0)).asNum();
                    const prev_val = self.tableGet(st_id, Value.fromNum(3.0));
                    // If the previously yielded element at idx was deleted (table[idx] != prev_val), don't increment idx!
                    if (idx >= 1.0 and prev_val.tag != .nil) {
                        const cur_at_idx = self.tableGet(tid, Value.fromNum(idx));
                        if (self.valueEqual(cur_at_idx, prev_val)) {
                            idx += 1.0;
                        }
                    } else {
                        idx += 1.0;
                    }
                    const next_val = self.tableGet(tid, Value.fromNum(idx));
                    if (next_val.tag == .nil) return MultiVal.one(Value.nil);
                    try self.tableSet(st_id, Value.fromNum(2.0), Value.fromNum(idx));
                    try self.tableSet(st_id, Value.fromNum(3.0), next_val);
                    return MultiVal.one(next_val);
                },
                NativeId.MATH_ABS => {
                    const v = @abs(try self.toNum(argAt(args, 0)));
                    return MultiVal.one(Value.fromNum(if (cfg.strict_finite_math) try requireFinite(v, error.ValueError) else v));
                },
                NativeId.MATH_FLOOR => {
                    const v = @floor(try self.toNum(argAt(args, 0)));
                    return MultiVal.one(Value.fromNum(if (cfg.strict_finite_math) try requireFinite(v, error.ValueError) else v));
                },
                NativeId.MATH_CEIL => {
                    const v = @ceil(try self.toNum(argAt(args, 0)));
                    return MultiVal.one(Value.fromNum(if (cfg.strict_finite_math) try requireFinite(v, error.ValueError) else v));
                },
                NativeId.MATH_SQRT => {
                    const x = try self.toNum(argAt(args, 0));
                    if (cfg.strict_finite_math and (!std.math.isFinite(x) or x < 0.0)) return error.ValueError;
                    return MultiVal.one(Value.fromNum(@sqrt(x)));
                },
                NativeId.LIKO_SQRT => {
                    const x = try self.toNum(argAt(args, 0));
                    const v = @sqrt(@max(0.0, x));
                    return MultiVal.one(Value.fromNum(try requireFinite(v, error.ValueError)));
                },
                NativeId.MATH_SIN => {
                    const v = @sin(try self.toNum(argAt(args, 0)));
                    return MultiVal.one(Value.fromNum(if (cfg.strict_finite_math) try requireFinite(v, error.ValueError) else v));
                },
                NativeId.MATH_COS => {
                    const v = @cos(try self.toNum(argAt(args, 0)));
                    return MultiVal.one(Value.fromNum(if (cfg.strict_finite_math) try requireFinite(v, error.ValueError) else v));
                },
                NativeId.MATH_TAN => return MultiVal.one(Value.fromNum(@tan(try self.toNum(argAt(args, 0))))),
                NativeId.MATH_ATAN => return MultiVal.one(Value.fromNum(std.math.atan(try self.toNum(argAt(args, 0))))),
                NativeId.MATH_ATAN2 => return MultiVal.one(Value.fromNum(std.math.atan2(try self.toNum(argAt(args, 0)), try self.toNum(argAt(args, 1))))),
                NativeId.MATH_EXP => return MultiVal.one(Value.fromNum(@exp(try self.toNum(argAt(args, 0))))),
                NativeId.MATH_LOG => {
                    const x = try self.toNum(argAt(args, 0));
                    if (args.len >= 2) {
                        const b = try self.toNum(args[1]);
                        return MultiVal.one(Value.fromNum(@log(x) / @log(b)));
                    }
                    return MultiVal.one(Value.fromNum(@log(x)));
                },
                NativeId.MATH_DEG => return MultiVal.one(Value.fromNum((try self.toNum(argAt(args, 0))) * (180.0 / std.math.pi))),
                NativeId.MATH_RAD => return MultiVal.one(Value.fromNum((try self.toNum(argAt(args, 0))) * (std.math.pi / 180.0))),
                NativeId.MATH_FMOD => {
                    const a = try self.toNum(argAt(args, 0));
                    const b = try self.toNum(argAt(args, 1));
                    return MultiVal.one(Value.fromNum(@rem(a, b)));
                },
                NativeId.MATH_MIN => {
                    if (args.len == 0) return if (cfg.dialect == .liko12) error.ValueError else MultiVal.one(Value.fromNum(0.0));
                    if (cfg.dialect == .liko12) try self.chargeFuel(@intCast(@max(1, (args.len + 7) / 8)));
                    var best = try self.toNum(args[0]);
                    if (cfg.strict_finite_math) best = try requireFinite(best, error.ValueError);
                    for (args[1..]) |a| {
                        var v = try self.toNum(a);
                        if (cfg.strict_finite_math) v = try requireFinite(v, error.ValueError);
                        if (v < best) best = v;
                    }
                    return MultiVal.one(Value.fromNum(best));
                },
                NativeId.MATH_MAX => {
                    if (args.len == 0) return if (cfg.dialect == .liko12) error.ValueError else MultiVal.one(Value.fromNum(0.0));
                    if (cfg.dialect == .liko12) try self.chargeFuel(@intCast(@max(1, (args.len + 7) / 8)));
                    var best = try self.toNum(args[0]);
                    if (cfg.strict_finite_math) best = try requireFinite(best, error.ValueError);
                    for (args[1..]) |a| {
                        var v = try self.toNum(a);
                        if (cfg.strict_finite_math) v = try requireFinite(v, error.ValueError);
                        if (v > best) best = v;
                    }
                    return MultiVal.one(Value.fromNum(best));
                },
                NativeId.MATH_TOINTEGER => {
                    const v = try self.toNum(argAt(args, 0));
                    if (std.math.isFinite(v) and @trunc(v) == v) return MultiVal.one(Value.fromNum(v));
                    return MultiVal.one(Value.nil);
                },
                NativeId.MATH_RANDOM => {
                    const r: f64 = @as(f64, @floatFromInt(self.nextRng())) / 4294967296.0;
                    if (args.len == 0) return MultiVal.one(Value.fromNum(r));
                    if (args.len == 1) {
                        var hi = try self.toNum(args[0]);
                        if (cfg.strict_finite_math) hi = try requireFinite(hi, error.ValueError);
                        hi = @trunc(hi);
                        if (hi < 1.0) return if (cfg.dialect == .liko12) error.ValueError else error.RuntimeError;
                        return MultiVal.one(Value.fromNum(1.0 + @floor(r * hi)));
                    }
                    var lo = try self.toNum(args[0]);
                    var hi = try self.toNum(args[1]);
                    if (cfg.strict_finite_math) {
                        lo = try requireFinite(lo, error.ValueError);
                        hi = try requireFinite(hi, error.ValueError);
                    }
                    lo = @trunc(lo);
                    hi = @trunc(hi);
                    if (lo > hi) return if (cfg.dialect == .liko12) error.ValueError else error.RuntimeError;
                    const span = hi - lo + 1.0;
                    if (cfg.strict_finite_math) _ = try requireFinite(span, error.ValueError);
                    return MultiVal.one(Value.fromNum(lo + @floor(r * span)));
                },
                NativeId.MATH_RANDOMSEED => {
                    const s = try self.toNum(argAt(args, 0));
                    const u: u32 = @bitCast(floatToI32(s));
                    self.rng_state = if (u == 0) 1 else u;
                    return MultiVal.empty();
                },
                // PICO-8 math/bit helpers
                NativeId.P8_MID => {
                    const a = try self.toNum(argAt(args, 0));
                    const b = try self.toNum(argAt(args, 1));
                    const c = try self.toNum(argAt(args, 2));
                    const m = @max(@min(a, b), @min(@max(a, b), c));
                    return MultiVal.one(Value.fromNum(m));
                },
                NativeId.P8_SGN => {
                    const x = try self.toNum(argAt(args, 0));
                    return MultiVal.one(Value.fromNum(if (x < 0.0) -1.0 else 1.0));
                },
                NativeId.P8_SIN => {
                    const x = try self.toNum(argAt(args, 0));
                    return MultiVal.one(Value.fromNum(-@sin(x * std.math.tau)));
                },
                NativeId.P8_COS => {
                    const x = try self.toNum(argAt(args, 0));
                    return MultiVal.one(Value.fromNum(@cos(x * std.math.tau)));
                },
                NativeId.P8_ATAN2 => {
                    const dx = try self.toNum(argAt(args, 0));
                    const dy = try self.toNum(argAt(args, 1));
                    var a = -std.math.atan2(dy, dx) / std.math.tau;
                    a = @mod(a, 1.0);
                    if (a < 0.0) a += 1.0;
                    return MultiVal.one(Value.fromNum(a));
                },
                NativeId.P8_RND => {
                    const r: f64 = @as(f64, @floatFromInt(self.nextRng())) / 4294967296.0;
                    const a0 = argAt(args, 0);
                    if (a0.tag == .table) {
                        const tlen = try self.tableLen(a0.asU32());
                        if (tlen == 0) return MultiVal.one(Value.nil);
                        const pick = 1.0 + @floor(r * @as(f64, @floatFromInt(tlen)));
                        return MultiVal.one(self.tableGet(a0.asU32(), Value.fromNum(pick)));
                    }
                    const lim: f64 = if (a0.tag == .nil) 1.0 else (try self.toNum(a0));
                    return MultiVal.one(Value.fromNum(r * lim));
                },
                NativeId.P8_SRAND => {
                    const s = try self.toNum(argAt(args, 0));
                    const u: u32 = @bitCast(floatToI32(@floor(s * 65536.0)));
                    self.rng_state = if (u == 0) 0x9e3779b9 else u;
                    return MultiVal.empty();
                },
                NativeId.P8_BAND => return MultiVal.one(Value.fromNum(@floatFromInt(floatToI32(try self.toNum(argAt(args, 0))) & floatToI32(try self.toNum(argAt(args, 1)))))),
                NativeId.P8_BOR => return MultiVal.one(Value.fromNum(@floatFromInt(floatToI32(try self.toNum(argAt(args, 0))) | floatToI32(try self.toNum(argAt(args, 1)))))),
                NativeId.P8_BXOR => return MultiVal.one(Value.fromNum(@floatFromInt(floatToI32(try self.toNum(argAt(args, 0))) ^ floatToI32(try self.toNum(argAt(args, 1)))))),
                NativeId.P8_BNOT => return MultiVal.one(Value.fromNum(@floatFromInt(~floatToI32(try self.toNum(argAt(args, 0)))))),
                NativeId.P8_SHL => {
                    const a = floatToI32(try self.toNum(argAt(args, 0)));
                    const b: u5 = @truncate(@as(u32, @bitCast(floatToI32(try self.toNum(argAt(args, 1))))));
                    return MultiVal.one(Value.fromNum(@floatFromInt(a << b)));
                },
                NativeId.P8_SHR => {
                    const a = floatToI32(try self.toNum(argAt(args, 0)));
                    const b: u5 = @truncate(@as(u32, @bitCast(floatToI32(try self.toNum(argAt(args, 1))))));
                    return MultiVal.one(Value.fromNum(@floatFromInt(a >> b)));
                },
                NativeId.P8_LSHR => {
                    const a: u32 = @bitCast(floatToI32(try self.toNum(argAt(args, 0))));
                    const b: u5 = @truncate(@as(u32, @bitCast(floatToI32(try self.toNum(argAt(args, 1))))));
                    return MultiVal.one(Value.fromNum(@floatFromInt(a >> b)));
                },
                // String library
                NativeId.STR_LEN => {
                    const sid = try self.valueToStr(argAt(args, 0));
                    return MultiVal.one(Value.fromNum(@floatFromInt(utf16Len(self.getStr(sid)))));
                },
                NativeId.STR_UPPER => return self.builtinStrCase(args, true),
                NativeId.STR_LOWER => return self.builtinStrCase(args, false),
                NativeId.STR_SUB => {
                    const sid = try self.valueToStr(argAt(args, 0));
                    const s = self.getStr(sid);
                    const slen: i64 = @intCast(utf16Len(s));
                    const sf = if (args.len >= 2) try self.toNum(args[1]) else 1.0;
                    const ef = if (args.len >= 3 and args[2].tag != .nil) try self.toNum(args[2]) else @as(f64, @floatFromInt(slen));
                    if (!std.math.isFinite(sf) or !std.math.isFinite(ef)) return MultiVal.one(Value.fromStr(0));
                    const slen_f: f64 = @floatFromInt(slen);
                    var st: i64 = @intFromFloat(@max(-slen_f - 2.0, @min(slen_f + 2.0, @trunc(sf))));
                    var en: i64 = @intFromFloat(@max(-slen_f - 2.0, @min(slen_f + 2.0, @trunc(ef))));
                    if (st < 0) st = slen + st + 1;
                    if (en < 0) en = slen + en + 1;
                    if (st < 1) st = 1;
                    if (en > slen) en = slen;
                    if (en < st) return MultiVal.one(Value.fromStr(0));
                    if (cfg.dialect == .liko12) {
                        const span: u32 = @intCast(en - st + 1);
                        try self.chargeFuel(@max(1, (span + 31) / 32));
                    }
                    const bounds = utf16SliceBounds(s, @intCast(st - 1), @intCast(en));
                    const out_sid = try self.internStr(s[bounds.start..bounds.end], false);
                    return MultiVal.one(Value.fromStr(out_sid));
                },
                NativeId.STR_REP => {
                    const sid = try self.valueToStr(argAt(args, 0));
                    const s = self.getStr(sid);
                    const nf = try self.toNum(argAt(args, 1));
                    if (!std.math.isFinite(nf)) return error.MemoryLimitExceeded;
                    const count: i64 = @intFromFloat(@trunc(nf));
                    if (count <= 0) return MultiVal.one(Value.fromStr(0));
                    if (count > cfg.max_string_len) return error.MemoryLimitExceeded;
                    const total = @as(u64, @intCast(count)) * @as(u64, s.len);
                    if (total > cfg.max_string_len) return error.MemoryLimitExceeded;
                    var out_len: usize = 0;
                    var k: i64 = 0;
                    while (k < count) : (k += 1) {
                        @memcpy(self.scratch_buf[out_len .. out_len + s.len], s);
                        out_len += s.len;
                    }
                    return MultiVal.one(Value.fromStr(try self.internStr(self.scratch_buf[0..out_len], false)));
                },
                NativeId.STR_BYTE => {
                    const sid = try self.valueToStr(argAt(args, 0));
                    const s = self.getStr(sid);
                    const slen: i64 = @intCast(s.len);
                    const sf = if (args.len >= 2 and args[1].tag != .nil) try self.toNum(args[1]) else 1.0;
                    if (!std.math.isFinite(sf)) return MultiVal.empty();
                    var st: i64 = @intFromFloat(@trunc(sf));
                    if (st < 0) st = slen + st + 1;
                    var en: i64 = st;
                    if (args.len >= 3 and args[2].tag != .nil) {
                        const ef = try self.toNum(args[2]);
                        if (!std.math.isFinite(ef)) return MultiVal.empty();
                        if (cfg.dialect == .pico8) {
                            // PICO-8 ord(str, index, count)
                            const cnt: i64 = @intFromFloat(@trunc(ef));
                            if (cnt <= 0) return MultiVal.empty();
                            en = @min(slen, st + @min(cnt, 8) - 1);
                        } else {
                            en = @intFromFloat(@trunc(ef));
                            if (en < 0) en = slen + en + 1;
                        }
                    }
                    if (st < 1) st = 1;
                    if (en > slen) en = slen;
                    var mv = MultiVal.empty();
                    var k = st;
                    while (k <= en and mv.len < 8) : (k += 1) {
                        mv.vals[mv.len] = Value.fromNum(@floatFromInt(s[@intCast(k - 1)]));
                        mv.len += 1;
                    }
                    return mv;
                },
                NativeId.STR_CHAR => {
                    var out_len: usize = 0;
                    for (args) |a| {
                        const n = try self.toNum(a);
                        const iv = floatToI32(n);
                        if (out_len < self.scratch_buf.len) {
                            self.scratch_buf[out_len] = @truncate(@as(u32, @bitCast(iv)));
                            out_len += 1;
                        }
                    }
                    return MultiVal.one(Value.fromStr(try self.internStr(self.scratch_buf[0..out_len], false)));
                },
                NativeId.STR_FIND => {
                    const hsid = try self.valueToStr(argAt(args, 0));
                    const nsid = try self.valueToStr(argAt(args, 1));
                    const hay = self.getStr(hsid);
                    const ndl = self.getStr(nsid);
                    var init_pos: usize = 0;
                    if (args.len >= 3 and args[2].tag == .number) {
                        const p = @as(i64, @intFromFloat(@trunc(args[2].asNum())));
                        if (p > 1) init_pos = @min(hay.len, @as(usize, @intCast(p - 1)));
                    }
                    if (std.mem.indexOfPos(u8, hay, init_pos, ndl)) |pos| {
                        var mv = MultiVal{ .len = 2 };
                        mv.vals[0] = Value.fromNum(@floatFromInt(pos + 1));
                        mv.vals[1] = Value.fromNum(@floatFromInt(pos + ndl.len));
                        return mv;
                    }
                    return MultiVal.one(Value.nil);
                },
                NativeId.STR_FORMAT => return self.builtinStrFormat(args),
                // Table library
                NativeId.TBL_INSERT => {
                    const t = argAt(args, 0);
                    if (t.tag != .table) return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                    const tid = t.asU32();
                    if (self.tables[tid - 1].readonly) return error.ReadonlyStdlib;
                    if (self.tables[tid - 1].len >= cfg.max_table_entries) {
                        return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                    }
                    if (args.len <= 2) {
                        const len = try self.tableLen(tid);
                        try self.tableSet(tid, Value.fromNum(@floatFromInt(len + 1)), argAt(args, 1));
                    } else {
                        const pos_f = try self.toNum(args[1]);
                        if (!std.math.isFinite(pos_f)) return error.RuntimeError;
                        const pos: i64 = @intFromFloat(@trunc(pos_f));
                        const len: i64 = @intCast(try self.tableLen(tid));
                        if (pos < 1 or pos > len + 1) return error.RuntimeError;
                        var k = len;
                        while (k >= pos) : (k -= 1) {
                            const mv = self.tableGet(tid, Value.fromNum(@floatFromInt(k)));
                            try self.tableSet(tid, Value.fromNum(@floatFromInt(k + 1)), mv);
                        }
                        try self.tableSet(tid, Value.fromNum(@floatFromInt(pos)), args[2]);
                    }
                    return MultiVal.empty();
                },
                NativeId.TBL_REMOVE => {
                    const t = argAt(args, 0);
                    if (t.tag != .table) return if (cfg.dialect == .liko12) error.TypeError else error.RuntimeError;
                    const tid = t.asU32();
                    if (self.tables[tid - 1].readonly) return error.ReadonlyStdlib;
                    const len: i64 = @intCast(try self.tableLen(tid));
                    var pos: i64 = len;
                    if (args.len >= 2 and args[1].tag != .nil) {
                        const pf = try self.toNum(args[1]);
                        if (!std.math.isFinite(pf)) return MultiVal.one(Value.nil);
                        pos = @intFromFloat(@trunc(pf));
                    }
                    if (cfg.dialect == .liko12) {
                        const val = self.tableGet(tid, Value.fromNum(@floatFromInt(pos)));
                        try self.tableSet(tid, Value.fromNum(@floatFromInt(pos)), Value.nil);
                        return MultiVal.one(val);
                    }
                    if (pos < 1 or pos > len) return MultiVal.one(Value.nil);
                    const removed = self.tableGet(tid, Value.fromNum(@floatFromInt(pos)));
                    var k = pos;
                    while (k < len) : (k += 1) {
                        const nxt = self.tableGet(tid, Value.fromNum(@floatFromInt(k + 1)));
                        try self.tableSet(tid, Value.fromNum(@floatFromInt(k)), nxt);
                    }
                    try self.tableSet(tid, Value.fromNum(@floatFromInt(len)), Value.nil);
                    return MultiVal.one(removed);
                },
                NativeId.TBL_CONCAT => {
                    const t = argAt(args, 0);
                    if (t.tag != .table) return error.RuntimeError;
                    const tid = t.asU32();
                    const sep_sid = if (args.len >= 2 and args[1].tag != .nil) try self.valueToStr(args[1]) else 0;
                    const sep = self.getStr(sep_sid);
                    const tlen: i64 = @intCast(try self.tableLen(tid));
                    const i_f = if (args.len >= 3 and args[2].tag != .nil) try self.toNum(args[2]) else 1.0;
                    const j_f = if (args.len >= 4 and args[3].tag != .nil) try self.toNum(args[3]) else @as(f64, @floatFromInt(tlen));
                    if (!std.math.isFinite(i_f) or !std.math.isFinite(j_f)) return error.MemoryLimitExceeded;
                    const i_idx: i64 = @intFromFloat(@trunc(i_f));
                    const j_idx: i64 = @intFromFloat(@trunc(j_f));
                    if (j_idx < i_idx) return MultiVal.one(Value.fromStr(0));
                    if (j_idx - i_idx > cfg.max_string_len) return error.MemoryLimitExceeded;
                    var out_len: usize = 0;
                    var k = i_idx;
                    while (k <= j_idx) : (k += 1) {
                        try self.chargeFuel(1);
                        if (k > i_idx and sep.len > 0) {
                            if (out_len + sep.len > cfg.max_string_len) return error.MemoryLimitExceeded;
                            @memcpy(self.scratch_buf[out_len .. out_len + sep.len], sep);
                            out_len += sep.len;
                        }
                        const v = self.tableGet(tid, Value.fromNum(@floatFromInt(k)));
                        const vsid = try self.valueToStr(v);
                        const vs = self.getStr(vsid);
                        if (out_len + vs.len > cfg.max_string_len) return error.MemoryLimitExceeded;
                        @memcpy(self.scratch_buf[out_len .. out_len + vs.len], vs);
                        out_len += vs.len;
                    }
                    return MultiVal.one(Value.fromStr(try self.internStr(self.scratch_buf[0..out_len], false)));
                },
                NativeId.TBL_SORT => {
                    const t = argAt(args, 0);
                    if (t.tag != .table) return error.RuntimeError;
                    const tid = t.asU32();
                    const cmp = argAt(args, 1);
                    const n = try self.tableLen(tid);
                    var i: u32 = 2;
                    while (i <= n) : (i += 1) {
                        const key = self.tableGet(tid, Value.fromNum(@floatFromInt(i)));
                        var j: u32 = i;
                        while (j > 1) {
                            try self.chargeFuel(1);
                            const prev = self.tableGet(tid, Value.fromNum(@floatFromInt(j - 1)));
                            const less = if (cmp.tag != .nil)
                                (try self.callValue(cmp, &[_]Value{ key, prev })).first().isTruthy()
                            else
                                (try self.evalBinOp(.lt, key, prev)).isTruthy();
                            if (!less) break;
                            try self.tableSet(tid, Value.fromNum(@floatFromInt(j)), prev);
                            j -= 1;
                        }
                        try self.tableSet(tid, Value.fromNum(@floatFromInt(j)), key);
                    }
                    return MultiVal.empty();
                },
                // PICO-8 table helpers
                NativeId.P8_ADD => {
                    const t = argAt(args, 0);
                    if (t.tag != .table) return MultiVal.one(Value.nil);
                    const tid = t.asU32();
                    const v = argAt(args, 1);
                    const len = try self.tableLen(tid);
                    if (args.len >= 3 and args[2].tag == .number) {
                        const pos: i64 = @intFromFloat(@trunc(args[2].asNum()));
                        if (pos >= 1 and pos <= @as(i64, @intCast(len)) + 1) {
                            var k: i64 = @intCast(len);
                            while (k >= pos) : (k -= 1) {
                                try self.tableSet(tid, Value.fromNum(@floatFromInt(k + 1)), self.tableGet(tid, Value.fromNum(@floatFromInt(k))));
                            }
                            try self.tableSet(tid, Value.fromNum(@floatFromInt(pos)), v);
                            return MultiVal.one(v);
                        }
                    }
                    try self.tableSet(tid, Value.fromNum(@floatFromInt(len + 1)), v);
                    return MultiVal.one(v);
                },
                NativeId.P8_DEL => {
                    const t = argAt(args, 0);
                    if (t.tag != .table) return MultiVal.one(Value.nil);
                    const tid = t.asU32();
                    const target = argAt(args, 1);
                    const len = try self.tableLen(tid);
                    var i: u32 = 1;
                    while (i <= len) : (i += 1) {
                        const cur = self.tableGet(tid, Value.fromNum(@floatFromInt(i)));
                        if (self.valueEqual(cur, target)) {
                            var k = i;
                            while (k < len) : (k += 1) {
                                try self.tableSet(tid, Value.fromNum(@floatFromInt(k)), self.tableGet(tid, Value.fromNum(@floatFromInt(k + 1))));
                            }
                            try self.tableSet(tid, Value.fromNum(@floatFromInt(len)), Value.nil);
                            return MultiVal.one(cur);
                        }
                    }
                    return MultiVal.one(Value.nil);
                },
                NativeId.P8_DELI => {
                    const t = argAt(args, 0);
                    if (t.tag != .table) return MultiVal.one(Value.nil);
                    const tid = t.asU32();
                    const len: i64 = @intCast(try self.tableLen(tid));
                    var pos: i64 = len;
                    if (args.len >= 2 and args[1].tag != .nil) {
                        const pf = try self.toNum(args[1]);
                        if (!std.math.isFinite(pf)) return MultiVal.one(Value.nil);
                        pos = @intFromFloat(@trunc(pf));
                    }
                    if (pos < 1 or pos > len) return MultiVal.one(Value.nil);
                    const removed = self.tableGet(tid, Value.fromNum(@floatFromInt(pos)));
                    var k = pos;
                    while (k < len) : (k += 1) {
                        try self.tableSet(tid, Value.fromNum(@floatFromInt(k)), self.tableGet(tid, Value.fromNum(@floatFromInt(k + 1))));
                    }
                    try self.tableSet(tid, Value.fromNum(@floatFromInt(len)), Value.nil);
                    return MultiVal.one(removed);
                },
                NativeId.P8_COUNT => {
                    const t = argAt(args, 0);
                    if (t.tag != .table) return MultiVal.one(Value.fromNum(0.0));
                    const tid = t.asU32();
                    const len = try self.tableLen(tid);
                    if (args.len < 2 or args[1].tag == .nil) return MultiVal.one(Value.fromNum(@floatFromInt(len)));
                    const target = args[1];
                    var cnt: u32 = 0;
                    var i: u32 = 1;
                    while (i <= len) : (i += 1) {
                        if (self.valueEqual(self.tableGet(tid, Value.fromNum(@floatFromInt(i))), target)) cnt += 1;
                    }
                    return MultiVal.one(Value.fromNum(@floatFromInt(cnt)));
                },
                NativeId.P8_FOREACH => {
                    const t = argAt(args, 0);
                    const f = argAt(args, 1);
                    if (t.tag != .table) return MultiVal.empty();
                    const tid = t.asU32();
                    const len = try self.tableLen(tid);
                    var i: u32 = 1;
                    while (i <= len) : (i += 1) {
                        const v = self.tableGet(tid, Value.fromNum(@floatFromInt(i)));
                        if (v.tag != .nil) _ = try self.callValue(f, &[_]Value{v});
                    }
                    return MultiVal.empty();
                },
                else => return MultiVal.empty(),
            }
        }

        noinline fn builtinStrCase(self: *Self, args: []const Value, to_upper: bool) ExecError!MultiVal {
            const sid = try self.valueToStr(argAt(args, 0));
            const s = self.getStr(sid);
            if (cfg.dialect == .liko12) {
                try self.chargeFuel(@intCast(@max(1, (utf16Len(s) + 3) / 4)));
            }
            var out_len: usize = 0;
            var out_u16: u32 = 0;
            var i: usize = 0;
            while (i < s.len) {
                const c = s[i];
                if (to_upper) {
                    // ß (U+00DF = C3 9F) -> "SS"
                    if (c == 0xC3 and i + 1 < s.len and s[i + 1] == 0x9F) {
                        if (out_u16 + 2 > cfg.max_string_len or out_len + 2 > self.scratch_buf.len) {
                            return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                        }
                        self.scratch_buf[out_len] = 'S';
                        self.scratch_buf[out_len + 1] = 'S';
                        out_len += 2;
                        out_u16 += 2;
                        i += 2;
                        continue;
                    }
                    // ﬃ (U+FB03 = EF AC 83) -> "FFI", ﬀ (EF AC 80)->FF, ﬁ (81)->FI, ﬂ (82)->FL, ﬄ (84)->FFL
                    if (c == 0xEF and i + 2 < s.len and s[i + 1] == 0xAC and s[i + 2] >= 0x80 and s[i + 2] <= 0x84) {
                        const rep: []const u8 = switch (s[i + 2]) {
                            0x80 => "FF",
                            0x81 => "FI",
                            0x82 => "FL",
                            0x83 => "FFI",
                            else => "FFL",
                        };
                        if (out_u16 + rep.len > cfg.max_string_len or out_len + rep.len > self.scratch_buf.len) {
                            return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                        }
                        @memcpy(self.scratch_buf[out_len .. out_len + rep.len], rep);
                        out_len += rep.len;
                        out_u16 += @intCast(rep.len);
                        i += 3;
                        continue;
                    }
                    const nc: u8 = if (c >= 'a' and c <= 'z') c - 32 else c;
                    if (out_len >= self.scratch_buf.len) return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                    self.scratch_buf[out_len] = nc;
                    out_len += 1;
                    if (c < 0x80 or c >= 0xC0) out_u16 += if (c >= 0xF0) 2 else 1;
                    if (out_u16 > cfg.max_string_len) return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                    i += 1;
                } else {
                    // İ (U+0130 = C4 B0) -> "i\u0307" (69 CC 87, 2 UTF-16 code units)
                    if (c == 0xC4 and i + 1 < s.len and s[i + 1] == 0xB0) {
                        if (out_u16 + 2 > cfg.max_string_len or out_len + 3 > self.scratch_buf.len) {
                            return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                        }
                        self.scratch_buf[out_len] = 'i';
                        self.scratch_buf[out_len + 1] = 0xCC;
                        self.scratch_buf[out_len + 2] = 0x87;
                        out_len += 3;
                        out_u16 += 2;
                        i += 2;
                        continue;
                    }
                    const nc: u8 = if (c >= 'A' and c <= 'Z') c + 32 else c;
                    if (out_len >= self.scratch_buf.len) return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                    self.scratch_buf[out_len] = nc;
                    out_len += 1;
                    if (c < 0x80 or c >= 0xC0) out_u16 += if (c >= 0xF0) 2 else 1;
                    if (out_u16 > cfg.max_string_len) return if (cfg.dialect == .liko12) error.MemoryLimit else error.MemoryLimitExceeded;
                    i += 1;
                }
            }
            return MultiVal.one(Value.fromStr(try self.internStr(self.scratch_buf[0..out_len], false)));
        }

        noinline fn builtinStrFormat(self: *Self, args: []const Value) ExecError!MultiVal {
            if (args.len < 1 or args[0].tag == .nil) {
                return if (cfg.dialect == .liko12) error.MissingFormatArg else error.RuntimeError;
            }
            const fsid = try self.valueToStr(args[0]);
            const fmt = self.getStr(fsid);
            if (cfg.dialect == .liko12) {
                try self.chargeFuel(@intCast(@max(1, (fmt.len + 7) / 8)));
            }
            var out_len: usize = 0;
            var aidx: usize = 1;
            var i: usize = 0;
            while (i < fmt.len) {
                if (fmt[i] == '%' and i + 1 < fmt.len) {
                    if (fmt[i + 1] == '%') {
                        if (out_len + 1 > cfg.max_string_len) {
                            return if (cfg.dialect == .liko12) error.StringLimit else error.MemoryLimitExceeded;
                        }
                        self.scratch_buf[out_len] = '%';
                        out_len += 1;
                        i += 2;
                        continue;
                    }
                    if (cfg.dialect == .liko12) {
                        if (fmt[i + 1] == 's' or fmt[i + 1] == 'd') {
                            const spec = fmt[i + 1];
                            i += 2;
                            if (aidx >= args.len) return error.MissingFormatArg;
                            const val = args[aidx];
                            aidx += 1;
                            var nbuf: [64]u8 = undefined;
                            const piece: []const u8 = if (spec == 'd') blk: {
                                const n = try self.toNum(val);
                                const iv: i64 = if (std.math.isFinite(n)) @intFromFloat(@trunc(n)) else 0;
                                break :blk std.fmt.bufPrint(&nbuf, "{d}", .{iv}) catch "0";
                            } else self.getStr(try self.valueToStr(val));
                            if (piece.len > 8) try self.chargeFuel(@intCast((piece.len + 7) / 8));
                            if (out_len + piece.len > cfg.max_string_len) return error.StringLimit;
                            @memcpy(self.scratch_buf[out_len .. out_len + piece.len], piece);
                            out_len += piece.len;
                            continue;
                        }
                        if (out_len + 1 > cfg.max_string_len) return error.StringLimit;
                        self.scratch_buf[out_len] = fmt[i];
                        out_len += 1;
                        i += 1;
                        continue;
                    }
                    // Lua 5.3 format: %[0|-][width][.prec][d|i|u|x|X|f|s]
                    var p = i + 1;
                    var pad_zero = false;
                    var left_align = false;
                    while (p < fmt.len and (fmt[p] == '0' or fmt[p] == '-')) : (p += 1) {
                        if (fmt[p] == '0') pad_zero = true;
                        if (fmt[p] == '-') left_align = true;
                    }
                    var width: u64 = 0;
                    while (p < fmt.len and isDigit(fmt[p])) : (p += 1) {
                        width = width * 10 + (fmt[p] - '0');
                        if (width > cfg.max_string_len) return error.MemoryLimitExceeded;
                    }
                    if (p < fmt.len and fmt[p] == '.') {
                        p += 1;
                        var prec: u64 = 0;
                        while (p < fmt.len and isDigit(fmt[p])) : (p += 1) {
                            prec = prec * 10 + (fmt[p] - '0');
                            if (prec > cfg.max_string_len) return error.MemoryLimitExceeded;
                        }
                    }
                    if (p >= fmt.len) break;
                    const spec = fmt[p];
                    i = p + 1;
                    const val = argAt(args, aidx);
                    aidx += 1;
                    var nbuf: [64]u8 = undefined;
                    const piece: []const u8 = switch (spec) {
                        'd', 'i' => blk: {
                            const n = try self.toNum(val);
                            const iv: i64 = if (std.math.isFinite(n)) @intFromFloat(@trunc(n)) else 0;
                            break :blk std.fmt.bufPrint(&nbuf, "{d}", .{iv}) catch "0";
                        },
                        'u' => blk: {
                            const n = try self.toNum(val);
                            const uv: u32 = @bitCast(floatToI32(n));
                            break :blk std.fmt.bufPrint(&nbuf, "{d}", .{uv}) catch "0";
                        },
                        'x' => blk: {
                            const n = try self.toNum(val);
                            const uv: u32 = @bitCast(floatToI32(n));
                            break :blk std.fmt.bufPrint(&nbuf, "{x}", .{uv}) catch "0";
                        },
                        'X' => blk: {
                            const n = try self.toNum(val);
                            const uv: u32 = @bitCast(floatToI32(n));
                            break :blk std.fmt.bufPrint(&nbuf, "{X}", .{uv}) catch "0";
                        },
                        'f' => blk: {
                            const n = try self.toNum(val);
                            break :blk std.fmt.bufPrint(&nbuf, "{d:.6}", .{n}) catch "0";
                        },
                        's' => self.getStr(try self.valueToStr(val)),
                        else => "",
                    };
                    const pad_len: usize = if (width > piece.len) @intCast(width - piece.len) else 0;
                    if (out_len + piece.len + pad_len > cfg.max_string_len) return error.MemoryLimitExceeded;
                    if (!left_align and pad_len > 0) {
                        @memset(self.scratch_buf[out_len .. out_len + pad_len], if (pad_zero) '0' else ' ');
                        out_len += pad_len;
                    }
                    @memcpy(self.scratch_buf[out_len .. out_len + piece.len], piece);
                    out_len += piece.len;
                    if (left_align and pad_len > 0) {
                        @memset(self.scratch_buf[out_len .. out_len + pad_len], ' ');
                        out_len += pad_len;
                    }
                } else {
                    if (out_len + 1 > cfg.max_string_len) {
                        return if (cfg.dialect == .liko12) error.StringLimit else error.MemoryLimitExceeded;
                    }
                    self.scratch_buf[out_len] = fmt[i];
                    out_len += 1;
                    i += 1;
                }
            }
            return MultiVal.one(Value.fromStr(try self.internStr(self.scratch_buf[0..out_len], false)));
        }

        // ---------- Initial Globals Snapshot & Live Alloc Counter ----------

        pub fn snapshotInitialGlobals(self: *Self) void {
            self.initial_global_count = 0;
            if (self.globals_table == 0 or self.globals_table > self.table_count) return;
            var cur = self.tables[self.globals_table - 1].head_order;
            while (cur != 0 and self.initial_global_count < self.initial_global_names.len) {
                const e = self.entries[cur - 1];
                if (e.key.tag == .string) {
                    self.initial_global_names[self.initial_global_count] = e.key.asU32();
                    self.initial_global_vals[self.initial_global_count] = e.val;
                    self.initial_global_count += 1;
                }
                cur = e.order_next;
            }
        }

        fn findInitialGlobal(self: *const Self, name_sid: u32) ?Value {
            var i: u32 = 0;
            while (i < self.initial_global_count) : (i += 1) {
                if (self.initial_global_names[i] == name_sid) return self.initial_global_vals[i];
            }
            return null;
        }

        pub fn countLiveAlloc(self: *Self) u32 {
            // BFS over reachable non-stdlib tables starting from globals_table
            @memset(self.ser_tbl_map[0..self.table_count], 0);
            var q_len: u32 = 0;
            var total: u32 = 0;
            if (self.globals_table == 0 or self.globals_table > self.table_count) return 0;

            var cur = self.tables[self.globals_table - 1].head_order;
            while (cur != 0) {
                const e = self.entries[cur - 1];
                cur = e.order_next;
                if (e.val.tag == .table) {
                    const tid = e.val.asU32();
                    if (tid >= 1 and tid <= self.table_count and self.tables[tid - 1].stdlib_id == 0 and self.ser_tbl_map[tid - 1] == 0) {
                        self.ser_tbl_map[tid - 1] = 1;
                        self.ser_tbl_list[q_len] = tid;
                        q_len += 1;
                    }
                }
            }
            var qi: u32 = 0;
            while (qi < q_len) : (qi += 1) {
                const tid = self.ser_tbl_list[qi];
                const tbl = &self.tables[tid - 1];
                total += 1 + tbl.len;
                var ec = tbl.head_order;
                while (ec != 0) {
                    const e = self.entries[ec - 1];
                    ec = e.order_next;
                    inline for ([_]Value{ e.key, e.val }) |v| {
                        if (v.tag == .table) {
                            const nt = v.asU32();
                            if (nt >= 1 and nt <= self.table_count and self.tables[nt - 1].stdlib_id == 0 and self.ser_tbl_map[nt - 1] == 0) {
                                self.ser_tbl_map[nt - 1] = 1;
                                self.ser_tbl_list[q_len] = nt;
                                q_len += 1;
                            }
                        }
                    }
                }
            }
            return total;
        }

        // ---------- Binary VM State Serializer / Deserializer ----------

        fn putU8(out: []u8, pos: *usize, v: u8) bool {
            if (out.len - pos.* < 1) return false;
            out[pos.*] = v;
            pos.* += 1;
            return true;
        }
        fn putU32(out: []u8, pos: *usize, v: u32) bool {
            if (out.len - pos.* < 4) return false;
            std.mem.writeInt(u32, out[pos.*..][0..4], v, .little);
            pos.* += 4;
            return true;
        }
        fn putI32(out: []u8, pos: *usize, v: i32) bool {
            if (out.len - pos.* < 4) return false;
            std.mem.writeInt(i32, out[pos.*..][0..4], v, .little);
            pos.* += 4;
            return true;
        }
        fn putF64(out: []u8, pos: *usize, v: f64) bool {
            if (out.len - pos.* < 8) return false;
            const bits: u64 = @bitCast(v);
            std.mem.writeInt(u64, out[pos.*..][0..8], bits, .little);
            pos.* += 8;
            return true;
        }
        fn putBytes(out: []u8, pos: *usize, bytes: []const u8) bool {
            if (!putU32(out, pos, @intCast(bytes.len))) return false;
            if (bytes.len > out.len - pos.*) return false;
            @memcpy(out[pos.* .. pos.* + bytes.len], bytes);
            pos.* += bytes.len;
            return true;
        }

        fn getU8(data: []const u8, pos: *usize) ?u8 {
            if (data.len - pos.* < 1) return null;
            const v = data[pos.*];
            pos.* += 1;
            return v;
        }
        fn getU32(data: []const u8, pos: *usize) ?u32 {
            if (data.len - pos.* < 4) return null;
            const v = std.mem.readInt(u32, data[pos.*..][0..4], .little);
            pos.* += 4;
            return v;
        }
        fn getI32(data: []const u8, pos: *usize) ?i32 {
            if (data.len - pos.* < 4) return null;
            const v = std.mem.readInt(i32, data[pos.*..][0..4], .little);
            pos.* += 4;
            return v;
        }
        fn getF64(data: []const u8, pos: *usize) ?f64 {
            if (data.len - pos.* < 8) return null;
            const bits = std.mem.readInt(u64, data[pos.*..][0..8], .little);
            pos.* += 8;
            return @bitCast(bits);
        }
        fn getBytes(data: []const u8, pos: *usize) ?[]const u8 {
            const len = getU32(data, pos) orelse return null;
            if (len > data.len - pos.*) return null;
            const s = data[pos.* .. pos.* + len];
            pos.* += len;
            return s;
        }

        fn serEnqueueVal(self: *Self, v: Value, tbl_n: *u32, env_n: *u32, cls_n: *u32) void {
            if (v.tag == .table) {
                const tid = v.asU32();
                if (tid >= 1 and tid <= self.table_count and tid != self.globals_table and self.tables[tid - 1].stdlib_id == 0) {
                    if (self.ser_tbl_map[tid - 1] == 0) {
                        tbl_n.* += 1;
                        self.ser_tbl_map[tid - 1] = tbl_n.*;
                        self.ser_tbl_list[tbl_n.* - 1] = tid;
                    }
                }
            } else if (v.tag == .func and cfg.lexical_closures) {
                const cid = v.asU32();
                if (cid >= 1 and cid <= self.closure_count) {
                    if (self.ser_cls_map[cid - 1] == 0) {
                        cls_n.* += 1;
                        self.ser_cls_map[cid - 1] = cls_n.*;
                        self.ser_cls_list[cls_n.* - 1] = cid;
                        const eid = self.closures[cid - 1].env_id;
                        self.serEnqueueEnv(eid, env_n);
                    }
                }
            }
        }

        fn serEnqueueEnv(self: *Self, start_eid: u32, env_n: *u32) void {
            var eid = start_eid;
            var steps: u32 = 0;
            while (eid >= 1 and eid <= self.env_count and steps < cfg.max_envs) : (steps += 1) {
                if (self.ser_env_map[eid - 1] != 0) break;
                env_n.* += 1;
                self.ser_env_map[eid - 1] = env_n.*;
                self.ser_env_list[env_n.* - 1] = eid;
                eid = self.envs[eid - 1].parent;
            }
        }

        fn serWriteVal(self: *const Self, out: []u8, pos: *usize, v: Value) bool {
            switch (v.tag) {
                .nil => return putU8(out, pos, 0),
                .boolean => return putU8(out, pos, 1) and putU8(out, pos, if (v.asBool()) 1 else 0),
                .number => return putU8(out, pos, 2) and putF64(out, pos, v.asNum()),
                .string => return putU8(out, pos, 3) and putBytes(out, pos, self.getStr(v.asU32())),
                .table => {
                    const tid = v.asU32();
                    if (tid >= 1 and tid <= self.table_count and self.tables[tid - 1].stdlib_id != 0) {
                        return putU8(out, pos, 5) and putU8(out, pos, self.tables[tid - 1].stdlib_id);
                    }
                    const mapped = if (tid >= 1 and tid <= self.table_count) self.ser_tbl_map[tid - 1] else 0;
                    if (mapped == 0) return putU8(out, pos, 0);
                    return putU8(out, pos, 4) and putU32(out, pos, mapped - 1);
                },
                .func => {
                    const cid = v.asU32();
                    if (!cfg.lexical_closures) {
                        return putU8(out, pos, 6) and putU32(out, pos, cid);
                    }
                    const mapped = if (cid >= 1 and cid <= self.closure_count) self.ser_cls_map[cid - 1] else 0;
                    if (mapped == 0) return putU8(out, pos, 0);
                    return putU8(out, pos, 6) and putU32(out, pos, mapped - 1);
                },
                .native => return putU8(out, pos, 7) and putU32(out, pos, v.asU32()),
                .iter => return putU8(out, pos, 0),
            }
        }

        pub fn serializeVmState(self: *Self, out: []u8) ?usize {
            @memset(self.ser_tbl_map[0..self.table_count], 0);
            @memset(self.ser_env_map[0..self.env_count], 0);
            @memset(self.ser_cls_map[0..self.closure_count], 0);

            var tbl_n: u32 = 0;
            var env_n: u32 = 0;
            var cls_n: u32 = 0;

            // Count & collect non-initial globals
            var user_global_count: u32 = 0;
            if (self.globals_table >= 1 and self.globals_table <= self.table_count) {
                var cur = self.tables[self.globals_table - 1].head_order;
                while (cur != 0) {
                    const e = self.entries[cur - 1];
                    cur = e.order_next;
                    if (e.key.tag != .string) continue;
                    if (self.findInitialGlobal(e.key.asU32())) |init_v| {
                        if (self.valueEqual(init_v, e.val)) continue;
                    }
                    user_global_count += 1;
                    self.serEnqueueVal(e.val, &tbl_n, &env_n, &cls_n);
                }
            }

            // BFS reachability across tables & envs
            var ti: u32 = 0;
            var ei: u32 = 0;
            while (ti < tbl_n or ei < env_n) {
                while (ti < tbl_n) : (ti += 1) {
                    const tid = self.ser_tbl_list[ti];
                    var cur = self.tables[tid - 1].head_order;
                    while (cur != 0) {
                        const e = self.entries[cur - 1];
                        cur = e.order_next;
                        self.serEnqueueVal(e.key, &tbl_n, &env_n, &cls_n);
                        self.serEnqueueVal(e.val, &tbl_n, &env_n, &cls_n);
                    }
                }
                while (ei < env_n) : (ei += 1) {
                    const eid = self.ser_env_list[ei];
                    const env = &self.envs[eid - 1];
                    var cur = env.head_var;
                    while (cur != 0) {
                        const ev = self.env_vars[cur - 1];
                        cur = ev.next;
                        self.serEnqueueVal(ev.val, &tbl_n, &env_n, &cls_n);
                    }
                    var k: u32 = 0;
                    while (k < env.vararg_len) : (k += 1) {
                        self.serEnqueueVal(self.varargs[env.vararg_start + k], &tbl_n, &env_n, &cls_n);
                    }
                }
            }

            // Count deleted initial globals
            var del_count: u32 = 0;
            var ig: u32 = 0;
            while (ig < self.initial_global_count) : (ig += 1) {
                const nsid = self.initial_global_names[ig];
                if (!self.tableHas(self.globals_table, Value.fromStr(nsid))) {
                    del_count += 1;
                }
            }

            var pos: usize = 0;
            if (!putU32(out, &pos, self.func_count)) return null;
            if (!putU32(out, &pos, tbl_n)) return null;
            if (!putU32(out, &pos, env_n)) return null;
            if (!putU32(out, &pos, cls_n)) return null;
            if (!putU32(out, &pos, user_global_count)) return null;
            if (!putU32(out, &pos, del_count)) return null;

            // Write user globals
            if (self.globals_table >= 1 and self.globals_table <= self.table_count) {
                var cur = self.tables[self.globals_table - 1].head_order;
                while (cur != 0) {
                    const e = self.entries[cur - 1];
                    cur = e.order_next;
                    if (e.key.tag != .string) continue;
                    if (self.findInitialGlobal(e.key.asU32())) |init_v| {
                        if (self.valueEqual(init_v, e.val)) continue;
                    }
                    if (!putBytes(out, &pos, self.getStr(e.key.asU32()))) return null;
                    if (!self.serWriteVal(out, &pos, e.val)) return null;
                }
            }

            // Write deleted globals
            ig = 0;
            while (ig < self.initial_global_count) : (ig += 1) {
                const nsid = self.initial_global_names[ig];
                if (!self.tableHas(self.globals_table, Value.fromStr(nsid))) {
                    if (!putBytes(out, &pos, self.getStr(nsid))) return null;
                }
            }

            // Write tables
            var k: u32 = 0;
            while (k < tbl_n) : (k += 1) {
                const tid = self.ser_tbl_list[k];
                const tbl = &self.tables[tid - 1];
                var ser_len: u32 = tbl.len;
                if (cfg.dialect == .liko12) {
                    ser_len = 0;
                    var c1 = tbl.head_order;
                    while (c1 != 0) {
                        const e = self.entries[c1 - 1];
                        c1 = e.order_next;
                        if (e.key.tag == .native or e.val.tag == .native) continue;
                        ser_len += 1;
                    }
                }
                if (!putU32(out, &pos, ser_len)) return null;
                var cur = tbl.head_order;
                while (cur != 0) {
                    const e = self.entries[cur - 1];
                    cur = e.order_next;
                    if (cfg.dialect == .liko12 and (e.key.tag == .native or e.val.tag == .native)) continue;
                    if (!self.serWriteVal(out, &pos, e.key)) return null;
                    if (!self.serWriteVal(out, &pos, e.val)) return null;
                }
            }

            // Write envs
            k = 0;
            while (k < env_n) : (k += 1) {
                const eid = self.ser_env_list[k];
                const env = &self.envs[eid - 1];
                const pidx: i32 = if (env.parent >= 1 and env.parent <= self.env_count and self.ser_env_map[env.parent - 1] != 0)
                    @intCast(self.ser_env_map[env.parent - 1] - 1)
                else
                    -1;
                if (!putI32(out, &pos, pidx)) return null;
                if (!putU32(out, &pos, env.var_count)) return null;
                var cur = env.head_var;
                while (cur != 0) {
                    const ev = self.env_vars[cur - 1];
                    cur = ev.next;
                    if (!putBytes(out, &pos, self.getStr(ev.name_str))) return null;
                    if (!self.serWriteVal(out, &pos, ev.val)) return null;
                }
                if (!putU32(out, &pos, env.vararg_len)) return null;
                var vi: u32 = 0;
                while (vi < env.vararg_len) : (vi += 1) {
                    if (!self.serWriteVal(out, &pos, self.varargs[env.vararg_start + vi])) return null;
                }
            }

            // Write closures
            k = 0;
            while (k < cls_n) : (k += 1) {
                const cid = self.ser_cls_list[k];
                const cls = self.closures[cid - 1];
                if (!putU32(out, &pos, cls.func_id)) return null;
                const eidx: i32 = if (cls.env_id >= 1 and cls.env_id <= self.env_count and self.ser_env_map[cls.env_id - 1] != 0)
                    @intCast(self.ser_env_map[cls.env_id - 1] - 1)
                else
                    -1;
                if (!putI32(out, &pos, eidx)) return null;
            }

            return pos;
        }

        fn desReadVal(
            self: *Self,
            data: []const u8,
            pos: *usize,
            tbl_n: u32,
            cls_n: u32,
        ) ?Value {
            const tag = getU8(data, pos) orelse return null;
            return switch (tag) {
                0 => Value.nil,
                1 => Value.fromBool((getU8(data, pos) orelse return null) != 0),
                2 => Value.fromNum(getF64(data, pos) orelse return null),
                3 => blk: {
                    const s = getBytes(data, pos) orelse return null;
                    const sid = self.internStr(s, false) catch return null;
                    break :blk Value.fromStr(sid);
                },
                4 => blk: {
                    const idx = getU32(data, pos) orelse return null;
                    if (idx >= tbl_n) return null;
                    break :blk Value.fromTable(self.ser_tbl_list[idx]);
                },
                5 => blk: {
                    const sid = getU8(data, pos) orelse return null;
                    const tid: u32 = switch (sid) {
                        1 => self.math_table,
                        2 => self.string_table,
                        3 => self.table_table,
                        else => return null,
                    };
                    if (tid == 0) return null;
                    break :blk Value.fromTable(tid);
                },
                6 => blk: {
                    const idx = getU32(data, pos) orelse return null;
                    if (!cfg.lexical_closures) {
                        if (idx == 0 or idx > self.func_count) return null;
                        break :blk Value.fromFunc(idx);
                    }
                    if (idx >= cls_n) return null;
                    break :blk Value.fromFunc(self.ser_cls_list[idx]);
                },
                7 => Value.fromNative(getU32(data, pos) orelse return null),
                else => null,
            };
        }

        const ValStrAcc = struct {
            est_strs: u32 = 0,
            est_bytes: u32 = 0,
            long_strs: u32 = 0,
            long_bytes: u32 = 0,
            exact_dedup: bool = false,
            unique_strs: u32 = 0,
            unique_bytes: u32 = 0,
        };

        fn valCheckStr(self: *Self, data: []const u8, s: []const u8, str_off: usize, acc: *ValStrAcc, avail_strs: u32, avail_bytes: u32) bool {
            if (s.len == 0) return true;
            if (utf16Len(s) > cfg.max_string_len) return false;
            if (!acc.exact_dedup) {
                acc.est_strs = acc.est_strs +| 1;
                acc.est_bytes = acc.est_bytes +| @as(u32, @intCast(@min(s.len, std.math.maxInt(u32))));
                if (s.len > 64) {
                    if (acc.long_strs >= avail_strs) return false;
                    acc.long_strs += 1;
                    if (s.len > avail_bytes - acc.long_bytes) return false;
                    acc.long_bytes += @intCast(s.len);
                }
                return true;
            }
            if (s.len <= 64) {
                const h = fnv1a(s);
                var idx = h & (INTERN_BUCKETS - 1);
                var probes: u32 = 0;
                while (probes < 64) : (probes += 1) {
                    const slot = self.val_str_buckets[idx];
                    if (slot == 0) {
                        if (acc.unique_strs >= avail_strs or s.len > avail_bytes - acc.unique_bytes) return false;
                        acc.unique_strs += 1;
                        acc.unique_bytes += @intCast(s.len);
                        self.val_str_buckets[idx] = @intCast(str_off + 1);
                        return true;
                    }
                    if ((slot & 0x80000000) != 0) {
                        const perm_sid = slot & 0x7fffffff;
                        const existing = self.getStr(perm_sid);
                        if (existing.len == s.len and std.mem.eql(u8, existing, s)) return true;
                    } else {
                        const prev_off: usize = slot - 1;
                        if (prev_off + s.len <= data.len and std.mem.eql(u8, data[prev_off .. prev_off + s.len], s)) {
                            // Verify the stored length matches by reading the u32 len prefix before prev_off
                            const prev_len = std.mem.readInt(u32, data[prev_off - 4 ..][0..4], .little);
                            if (prev_len == s.len) return true;
                        }
                    }
                    idx = (idx + 1) & (INTERN_BUCKETS - 1);
                }
            }
            if (acc.unique_strs >= avail_strs or s.len > avail_bytes - acc.unique_bytes) return false;
            acc.unique_strs += 1;
            acc.unique_bytes += @intCast(s.len);
            return true;
        }

        // Saving a captured local can preserve an alias such as
        // "local paint = point". Accept only guest-visible native IDs.
        fn registeredBuiltin(self: *const Self, id: u32) bool {
            for (self.initial_global_vals[0..self.initial_global_count]) |value| {
                if (value.tag == .native and value.asU32() == id) return true;
            }
            for ([_]u32{ self.math_table, self.string_table, self.table_table }) |tid| {
                if (tid == 0 or tid > self.table_count or !self.tables[tid - 1].readonly) continue;
                var cur = self.tables[tid - 1].head_order;
                while (cur != 0) {
                    const e = self.entries[cur - 1];
                    if (e.val.tag == .native and e.val.asU32() == id) return true;
                    cur = e.order_next;
                }
            }
            return false;
        }

        fn valReadVal(
            self: *Self,
            data: []const u8,
            pos: *usize,
            tbl_n: u32,
            cls_n: u32,
            acc: *ValStrAcc,
            avail_strs: u32,
            avail_bytes: u32,
            is_table_key: bool,
        ) bool {
            const tag = getU8(data, pos) orelse return false;
            switch (tag) {
                0 => return !is_table_key,
                1 => return getU8(data, pos) != null,
                2 => {
                    const num = getF64(data, pos) orelse return false;
                    if (is_table_key and std.math.isNan(num)) return false;
                    return true;
                },
                3 => {
                    const len_pos = pos.*;
                    const s = getBytes(data, pos) orelse return false;
                    return self.valCheckStr(data, s, len_pos + 4, acc, avail_strs, avail_bytes);
                },
                4 => {
                    const idx = getU32(data, pos) orelse return false;
                    return idx < tbl_n;
                },
                5 => {
                    const sid = getU8(data, pos) orelse return false;
                    const tid: u32 = switch (sid) {
                        1 => self.math_table,
                        2 => self.string_table,
                        3 => self.table_table,
                        else => return false,
                    };
                    return tid != 0;
                },
                6 => {
                    const idx = getU32(data, pos) orelse return false;
                    if (!cfg.lexical_closures) {
                        return idx != 0 and idx <= self.func_count;
                    }
                    return idx < cls_n;
                },
                7 => {
                    const id = getU32(data, pos) orelse return false;
                    return cfg.dialect != .liko12 or self.registeredBuiltin(id);
                },
                else => return false,
            }
        }

        fn validateVmStatePass(self: *Self, data: []const u8, exact_dedup: bool) ?ValStrAcc {
            var pos: usize = 0;
            const saved_func_count = getU32(data, &pos) orelse return null;
            if (saved_func_count != self.func_count) return null;
            const tbl_n = getU32(data, &pos) orelse return null;
            const env_n = getU32(data, &pos) orelse return null;
            const cls_n = getU32(data, &pos) orelse return null;
            const user_g_n = getU32(data, &pos) orelse return null;
            const del_g_n = getU32(data, &pos) orelse return null;

            const max_sys_tbl = @max(@max(self.globals_table, self.math_table), @max(self.string_table, self.table_table));
            const reserved_tbls = @max(max_sys_tbl, @as(u32, 8));
            if (reserved_tbls > cfg.max_tables or tbl_n > cfg.max_tables - reserved_tbls) return null;
            if (env_n > cfg.max_envs or cls_n > cfg.max_closures) return null;
            if (self.initial_global_count > cfg.max_table_entries) return null;
            if (user_g_n > cfg.max_table_entries - self.initial_global_count) return null;
            if (del_g_n > cfg.max_table_entries) return null;

            var base_entries: u32 = self.initial_global_count;
            var t_id: u32 = 1;
            while (t_id <= max_sys_tbl) : (t_id += 1) {
                if (t_id != self.globals_table) {
                    const tlen = self.tables[t_id - 1].len;
                    if (tlen > cfg.max_total_entries - base_entries) return null;
                    base_entries += tlen;
                }
            }
            if (user_g_n > cfg.max_total_entries - base_entries) return null;
            var total_entries: u32 = base_entries + user_g_n;

            if (self.perm_str_count > cfg.max_strings or self.perm_arena_len > cfg.str_arena_bytes) return null;
            const avail_strs: u32 = cfg.max_strings - self.perm_str_count;
            const avail_bytes: u32 = cfg.str_arena_bytes - self.perm_arena_len;
            var acc = ValStrAcc{ .exact_dedup = exact_dedup };

            if (exact_dedup) {
                @memset(&self.val_str_buckets, 0);
                var si: u32 = 1;
                while (si < self.perm_str_count) : (si += 1) {
                    const m = self.str_meta[si];
                    if (m.len > 0 and m.len <= 64) {
                        var idx = m.hash & (INTERN_BUCKETS - 1);
                        var probes: u32 = 0;
                        while (probes < 64) : (probes += 1) {
                            if (self.val_str_buckets[idx] == 0) {
                                self.val_str_buckets[idx] = 0x80000000 | si;
                                break;
                            }
                            idx = (idx + 1) & (INTERN_BUCKETS - 1);
                        }
                    }
                }
            }

            // Validate user globals
            var k: u32 = 0;
            while (k < user_g_n) : (k += 1) {
                const len_pos = pos;
                const name = getBytes(data, &pos) orelse return null;
                if (!self.valCheckStr(data, name, len_pos + 4, &acc, avail_strs, avail_bytes)) return null;
                if (!self.valReadVal(data, &pos, tbl_n, cls_n, &acc, avail_strs, avail_bytes, false)) return null;
            }

            // Validate deleted globals
            k = 0;
            while (k < del_g_n) : (k += 1) {
                const len_pos = pos;
                const name = getBytes(data, &pos) orelse return null;
                if (!self.valCheckStr(data, name, len_pos + 4, &acc, avail_strs, avail_bytes)) return null;
            }

            // Validate tables
            k = 0;
            while (k < tbl_n) : (k += 1) {
                const ec = getU32(data, &pos) orelse return null;
                if (ec > cfg.max_table_entries or ec > cfg.max_total_entries - total_entries) return null;
                total_entries += ec;
                var j: u32 = 0;
                while (j < ec) : (j += 1) {
                    if (!self.valReadVal(data, &pos, tbl_n, cls_n, &acc, avail_strs, avail_bytes, true)) return null;
                    if (!self.valReadVal(data, &pos, tbl_n, cls_n, &acc, avail_strs, avail_bytes, false)) return null;
                }
            }

            // Validate envs
            var total_env_vars: u32 = 0;
            var total_varargs: u32 = 0;
            k = 0;
            while (k < env_n) : (k += 1) {
                const pidx = getI32(data, &pos) orelse return null;
                if (pidx < -1 or (pidx >= 0 and @as(u32, @intCast(pidx)) >= env_n)) return null;
                const vc = getU32(data, &pos) orelse return null;
                if (vc > cfg.max_table_entries or vc > cfg.max_env_vars - total_env_vars) return null;
                total_env_vars += vc;
                var j: u32 = 0;
                while (j < vc) : (j += 1) {
                    const len_pos = pos;
                    const vname = getBytes(data, &pos) orelse return null;
                    if (!self.valCheckStr(data, vname, len_pos + 4, &acc, avail_strs, avail_bytes)) return null;
                    if (!self.valReadVal(data, &pos, tbl_n, cls_n, &acc, avail_strs, avail_bytes, false)) return null;
                }
                const vac = getU32(data, &pos) orelse return null;
                if (vac > cfg.max_table_entries or vac > cfg.max_varargs - total_varargs) return null;
                total_varargs += vac;
                j = 0;
                while (j < vac) : (j += 1) {
                    if (!self.valReadVal(data, &pos, tbl_n, cls_n, &acc, avail_strs, avail_bytes, false)) return null;
                }
            }

            // Validate closures
            k = 0;
            while (k < cls_n) : (k += 1) {
                const fid = getU32(data, &pos) orelse return null;
                const eidx = getI32(data, &pos) orelse return null;
                if (fid == 0 or fid > self.func_count) return null;
                if (eidx < -1 or (eidx >= 0 and @as(u32, @intCast(eidx)) >= env_n)) return null;
            }

            if (pos != data.len) return null;
            return acc;
        }

        pub fn validateVmState(self: *Self, data: []const u8) bool {
            const acc = self.validateVmStatePass(data, false) orelse return false;
            const avail_strs: u32 = cfg.max_strings - self.perm_str_count;
            const avail_bytes: u32 = cfg.str_arena_bytes - self.perm_arena_len;
            if (acc.est_strs <= avail_strs and acc.est_bytes <= avail_bytes) {
                return true;
            }
            return self.validateVmStatePass(data, true) != null;
        }

        pub fn deserializeVmState(self: *Self, data: []const u8) bool {
            // Read-only atomic pre-validation pass before mutating ANY live VM state.
            if (!self.validateVmState(data)) return false;

            var pos: usize = 0;
            const saved_func_count = getU32(data, &pos) orelse return false;
            if (saved_func_count != self.func_count) return false;
            const tbl_n = getU32(data, &pos) orelse return false;
            const env_n = getU32(data, &pos) orelse return false;
            const cls_n = getU32(data, &pos) orelse return false;
            const user_g_n = getU32(data, &pos) orelse return false;
            const del_g_n = getU32(data, &pos) orelse return false;

            if (tbl_n > cfg.max_tables - 8 or env_n > cfg.max_envs or cls_n > cfg.max_closures) return false;

            // Reset dynamic heap (keep AST, perm strings, stdlib tables, and initial_globals)
            self.str_count = self.perm_str_count;
            self.str_arena_len = self.perm_arena_len;
            @memset(&self.intern_buckets, 0);
            var si: u32 = 1;
            while (si < self.perm_str_count) : (si += 1) {
                const m = self.str_meta[si];
                if (m.len > 0 and m.len <= 64) {
                    var idx = m.hash & (INTERN_BUCKETS - 1);
                    var probes: u32 = 0;
                    while (probes < 64) : (probes += 1) {
                        if (self.intern_buckets[idx] == 0) {
                            self.intern_buckets[idx] = si;
                            break;
                        }
                        idx = (idx + 1) & (INTERN_BUCKETS - 1);
                    }
                }
            }

            // Reset tables beyond stdlib tables & reset globals_table entries
            // Easiest: find highest preserved table id (globals + math + string + table)
            const max_sys_tbl = @max(@max(self.globals_table, self.math_table), @max(self.string_table, self.table_table));
            // Clear entries belonging to tables > max_sys_tbl and globals_table
            @memset(&self.hash_buckets, 0);
            self.free_entry_head = 0;
            self.live_entries = 0;
            var new_ec: u32 = 0;
            // Keep only stdlib table entries (tables 2..max_sys_tbl)
            var t_id: u32 = 1;
            while (t_id <= max_sys_tbl) : (t_id += 1) {
                if (t_id == self.globals_table) {
                    self.tables[t_id - 1].len = 0;
                    self.tables[t_id - 1].head_order = 0;
                    self.tables[t_id - 1].tail_order = 0;
                } else {
                    // Re-hash preserved stdlib table entries
                    var cur = self.tables[t_id - 1].head_order;
                    while (cur != 0) {
                        const e = &self.entries[cur - 1];
                        const b = self.tableKeyBucket(t_id, e.key);
                        e.hash_next = self.hash_buckets[b];
                        self.hash_buckets[b] = cur;
                        self.live_entries += 1;
                        if (cur > new_ec) new_ec = cur;
                        cur = e.order_next;
                    }
                }
            }
            // Mark unused entries beyond preserved ones as free
            var ei: u32 = 1;
            while (ei <= new_ec) : (ei += 1) {
                const e = &self.entries[ei - 1];
                if (e.table_id == self.globals_table or e.table_id > max_sys_tbl or !e.in_use) {
                    e.in_use = false;
                    e.hash_next = self.free_entry_head;
                    self.free_entry_head = ei;
                }
            }
            self.entry_count = new_ec;
            self.table_count = max_sys_tbl;
            self.env_count = 0;
            self.env_var_count = 0;
            self.free_env_var_head = 0;
            self.vararg_count = 0;
            self.closure_count = 0;
            self.total_alloc = 0;

            // Restore initial globals
            var ig: u32 = 0;
            while (ig < self.initial_global_count) : (ig += 1) {
                self.tableSet(self.globals_table, Value.fromStr(self.initial_global_names[ig]), self.initial_global_vals[ig]) catch return false;
            }

            // Pre-allocate shells for tables, envs, closures
            var k: u32 = 0;
            while (k < tbl_n) : (k += 1) {
                self.ser_tbl_list[k] = self.allocTableRaw(false, .none) catch return false;
            }
            k = 0;
            while (k < env_n) : (k += 1) {
                self.ser_env_list[k] = self.allocEnv(0) catch return false;
            }
            k = 0;
            while (k < cls_n) : (k += 1) {
                self.ser_cls_list[k] = self.allocClosure(1, 0) catch return false;
            }

            // Read user globals
            k = 0;
            while (k < user_g_n) : (k += 1) {
                const name = getBytes(data, &pos) orelse return false;
                const nsid = self.internStr(name, false) catch return false;
                const val = self.desReadVal(data, &pos, tbl_n, cls_n) orelse return false;
                self.tableSet(self.globals_table, Value.fromStr(nsid), val) catch return false;
            }

            // Apply deleted globals
            k = 0;
            while (k < del_g_n) : (k += 1) {
                const name = getBytes(data, &pos) orelse return false;
                const nsid = self.internStr(name, false) catch return false;
                self.tableSet(self.globals_table, Value.fromStr(nsid), Value.nil) catch return false;
            }

            // Populate tables
            k = 0;
            while (k < tbl_n) : (k += 1) {
                const tid = self.ser_tbl_list[k];
                const ec = getU32(data, &pos) orelse return false;
                if (ec > cfg.max_table_entries) return false;
                var j: u32 = 0;
                while (j < ec) : (j += 1) {
                    const kv = self.desReadVal(data, &pos, tbl_n, cls_n) orelse return false;
                    const vv = self.desReadVal(data, &pos, tbl_n, cls_n) orelse return false;
                    self.tableSet(tid, kv, vv) catch return false;
                }
            }

            // Populate envs
            k = 0;
            while (k < env_n) : (k += 1) {
                const eid = self.ser_env_list[k];
                const pidx = getI32(data, &pos) orelse return false;
                if (pidx >= 0) {
                    if (@as(u32, @intCast(pidx)) >= env_n) return false;
                    self.envs[eid - 1].parent = self.ser_env_list[@intCast(pidx)];
                } else {
                    self.envs[eid - 1].parent = 0;
                }
                const vc = getU32(data, &pos) orelse return false;
                if (vc > cfg.max_table_entries) return false;
                var j: u32 = 0;
                while (j < vc) : (j += 1) {
                    const vname = getBytes(data, &pos) orelse return false;
                    const vsid = self.internStr(vname, false) catch return false;
                    const vval = self.desReadVal(data, &pos, tbl_n, cls_n) orelse return false;
                    self.envDefine(eid, vsid, vval) catch return false;
                }
                const vac = getU32(data, &pos) orelse return false;
                if (vac > cfg.max_table_entries or vac > cfg.max_varargs - self.vararg_count) return false;
                self.envs[eid - 1].vararg_start = self.vararg_count;
                self.envs[eid - 1].vararg_len = vac;
                j = 0;
                while (j < vac) : (j += 1) {
                    const vv = self.desReadVal(data, &pos, tbl_n, cls_n) orelse return false;
                    self.varargs[self.vararg_count] = vv;
                    self.vararg_count += 1;
                }
            }

            // Populate closures
            k = 0;
            while (k < cls_n) : (k += 1) {
                const cid = self.ser_cls_list[k];
                const fid = getU32(data, &pos) orelse return false;
                const eidx = getI32(data, &pos) orelse return false;
                if (fid == 0 or fid > self.func_count) return false;
                var peid: u32 = 0;
                if (eidx >= 0) {
                    if (@as(u32, @intCast(eidx)) >= env_n) return false;
                    peid = self.ser_env_list[@intCast(eidx)];
                }
                self.closures[cid - 1] = .{
                    .func_id = fid,
                    .env_id = peid,
                    .alive = true,
                };
            }

            if (cfg.dialect == .liko12) {
                self.total_alloc = self.countLiveAlloc();
            }
            return pos == data.len;
        }
    };
}
