//! Prototype wasm32 host: Elm-style init/update/view over Str boundaries.
//! Implements Plaza guest ABI v1 (`../../ABI.md`) for `../../platform.roc`:
//! exports all 16 `plaza_*` symbols (`plaza_abi_version() -> 1`, profile
//! getters, 4 KiB crash buffer, `plaza_{alloc,free}`, lifecycle/projection
//! entrypoints, and the single shared `plaza_out_len` output slot).
const std = @import("std");
const abi = @import("roc_platform_abi.zig");

var env: abi.RocEnv = undefined;
var roc_host: abi.RocHost = undefined;
var ready: bool = false;

fn ensure() void {
    if (ready) return;
    env = .{ .allocator = std.heap.wasm_allocator, .roc_io = abi.RocIo.freestanding() };
    roc_host = abi.makeRocHost(&env);
    ready = true;
}

fn hostAlloc(length: usize, alignment: usize) callconv(.c) *anyopaque {
    ensure();
    return abi.DefaultAllocators.rocAlloc(&roc_host, length, alignment);
}
fn hostDealloc(ptr: *anyopaque, alignment: usize) callconv(.c) void {
    ensure();
    abi.DefaultAllocators.rocDealloc(&roc_host, ptr, alignment);
}
fn hostRealloc(ptr: *anyopaque, new_length: usize, alignment: usize) callconv(.c) *anyopaque {
    ensure();
    return abi.DefaultAllocators.rocRealloc(&roc_host, ptr, new_length, alignment);
}
fn hostDbg(_: [*]const u8, _: usize) callconv(.c) void {}
fn hostExpectFailed(_: [*]const u8, _: usize) callconv(.c) void {}
var last_crash: [4096]u8 = undefined;
var last_crash_len: usize = 0;

const PLAZA_ABI_VERSION: u32 = 1;
const PLAZA_COMPILER_DIALECT_VERSION: u32 = 1;
const PLAZA_STATE_CODEC_VERSION: u32 = 1;

export fn plaza_abi_version() u32 {
    return PLAZA_ABI_VERSION;
}

/// `roc-v1`, the compiler dialect recorded by the guest/library profile.
export fn plaza_compiler_dialect_version() u32 {
    return PLAZA_COMPILER_DIALECT_VERSION;
}

/// `utf8-text-v1`, the codec used by `plaza_snapshot` and `plaza_restore`.
export fn plaza_state_codec_version() u32 {
    return PLAZA_STATE_CODEC_VERSION;
}

fn hostCrashed(bytes: [*]const u8, len: usize) callconv(.c) void {
    last_crash_len = @min(len, last_crash.len);
    @memcpy(last_crash[0..last_crash_len], bytes[0..last_crash_len]);
    @trap();
}

export fn plaza_error_ptr() usize {
    return @intFromPtr(&last_crash);
}

export fn plaza_error_len() usize {
    return last_crash_len;
}

// ABI diagnostics (#26084)
//
// A host function whose signature drifts from `roc_platform_abi.zig`
// still exports and links: the C ABI carries no types, so the mismatch
// shows up later as a raw linker or loader error, or as memory
// corruption. This table checks every ABI symbol at compile time and,
// on a mismatch, stops the build with one message per symbol naming it,
// the signature `roc_platform_abi.zig` declares, the signature this host
// has, and the ownership rule that symbol carries. The generated ABI file
// stays untouched; regenerating it with a changed signature lands here.

const AbiCheck = struct {
    symbol: []const u8,
    /// The symbol's declaration in `roc_platform_abi.zig`.
    declared: type,
    /// What this host defines (runtime symbols) or calls (entrypoints).
    found: type,
    role: []const u8,
    ownership: []const u8,
};

/// The diagnostic for one symbol, or null when the signatures agree.
fn abiMismatch(comptime check: AbiCheck) ?[]const u8 {
    if (check.declared == check.found) return null;
    return "roc-world host ABI mismatch for `" ++ check.symbol ++ "` (" ++ check.role ++ ")\n" ++
        "  declared in roc_platform_abi.zig: " ++ @typeName(check.declared) ++ "\n" ++
        "  found in host.zig:                " ++ @typeName(check.found) ++ "\n" ++
        "  ownership: " ++ check.ownership ++ "\n";
}

/// Stops the build with every mismatch at once, not just the first.
fn checkAbi(comptime checks: []const AbiCheck) void {
    comptime var report: []const u8 = "";
    inline for (checks) |check| {
        if (comptime abiMismatch(check)) |message| report = report ++ message;
    }
    if (report.len != 0) @compileError(report);
}

const runtime_role = "runtime symbol this host defines";
const entrypoint_role = "entrypoint the Roc app provides";
const consumes_model = "consumes the model box, so the host increfs it first; returns an owned RocStr the host decrefs when the next output replaces it";

/// The entrypoint signatures the `plaza_*` exports below are written for.
const HostCalls = struct {
    const roc_init = fn (u64) callconv(.c) abi.RocBox;
    const roc_update = fn (abi.RocBox, u64, abi.RocStr) callconv(.c) abi.RocBox;
    const roc_view = fn (abi.RocBox) callconv(.c) abi.RocStr;
    const roc_layout = fn (abi.RocBox, u64, u64) callconv(.c) abi.RocStr;
    const roc_records = fn (abi.RocBox) callconv(.c) abi.RocStr;
    const roc_wants = fn (abi.RocBox) callconv(.c) abi.RocStr;
    const roc_snapshot = fn (abi.RocBox) callconv(.c) abi.RocStr;
    const roc_restore = fn (abi.RocStr) callconv(.c) abi.RocBox;
};

const abi_checks = [_]AbiCheck{
    .{ .symbol = "roc_alloc", .declared = @TypeOf(abi.roc_alloc), .found = @TypeOf(hostAlloc), .role = runtime_role, .ownership = "never returns null; a host that cannot allocate must stop the program as roc_crashed does" },
    .{ .symbol = "roc_dealloc", .declared = @TypeOf(abi.roc_dealloc), .found = @TypeOf(hostDealloc), .role = runtime_role, .ownership = "receives no length; DefaultAllocators keeps the size in a header before the pointer" },
    .{ .symbol = "roc_realloc", .declared = @TypeOf(abi.roc_realloc), .found = @TypeOf(hostRealloc), .role = runtime_role, .ownership = "never returns null, under the same rule as roc_alloc" },
    .{ .symbol = "roc_dbg", .declared = @TypeOf(abi.roc_dbg), .found = @TypeOf(hostDbg), .role = runtime_role, .ownership = "borrows the bytes for the call only; copy them to keep them" },
    .{ .symbol = "roc_expect_failed", .declared = @TypeOf(abi.roc_expect_failed), .found = @TypeOf(hostExpectFailed), .role = runtime_role, .ownership = "borrows the bytes for the call only; copy them to keep them" },
    .{ .symbol = "roc_crashed", .declared = @TypeOf(abi.roc_crashed), .found = @TypeOf(hostCrashed), .role = runtime_role, .ownership = "must never return; this host copies the message and traps" },
    .{ .symbol = "roc_init", .declared = @TypeOf(abi.roc_init), .found = HostCalls.roc_init, .role = entrypoint_role, .ownership = "returns an owned model box that the host passes back to update" },
    .{ .symbol = "roc_update", .declared = @TypeOf(abi.roc_update), .found = HostCalls.roc_update, .role = entrypoint_role, .ownership = "consumes the model box and the string; returns the next owned model box" },
    .{ .symbol = "roc_view", .declared = @TypeOf(abi.roc_view), .found = HostCalls.roc_view, .role = entrypoint_role, .ownership = consumes_model },
    .{ .symbol = "roc_layout", .declared = @TypeOf(abi.roc_layout), .found = HostCalls.roc_layout, .role = entrypoint_role, .ownership = consumes_model },
    .{ .symbol = "roc_records", .declared = @TypeOf(abi.roc_records), .found = HostCalls.roc_records, .role = entrypoint_role, .ownership = consumes_model },
    .{ .symbol = "roc_wants", .declared = @TypeOf(abi.roc_wants), .found = HostCalls.roc_wants, .role = entrypoint_role, .ownership = consumes_model },
    .{ .symbol = "roc_snapshot", .declared = @TypeOf(abi.roc_snapshot), .found = HostCalls.roc_snapshot, .role = entrypoint_role, .ownership = consumes_model },
    .{ .symbol = "roc_restore", .declared = @TypeOf(abi.roc_restore), .found = HostCalls.roc_restore, .role = entrypoint_role, .ownership = "consumes the string; returns an owned model box" },
};

comptime {
    checkAbi(&abi_checks);
    @export(&hostAlloc, .{ .name = "roc_alloc", .visibility = .hidden });
    @export(&hostDealloc, .{ .name = "roc_dealloc", .visibility = .hidden });
    @export(&hostRealloc, .{ .name = "roc_realloc", .visibility = .hidden });
    @export(&hostDbg, .{ .name = "roc_dbg", .visibility = .hidden });
    @export(&hostExpectFailed, .{ .name = "roc_expect_failed", .visibility = .hidden });
    @export(&hostCrashed, .{ .name = "roc_crashed", .visibility = .hidden });
}

var last_out: abi.RocStr = abi.RocStr.empty();

export fn plaza_alloc(len: usize) usize {
    ensure();
    const slice = std.heap.wasm_allocator.alloc(u8, len) catch @trap();
    return @intFromPtr(slice.ptr);
}

export fn plaza_free(ptr: usize, len: usize) void {
    const p: [*]u8 = @ptrFromInt(ptr);
    std.heap.wasm_allocator.free(p[0..len]);
}

export fn plaza_init(seed: u64) usize {
    ensure();
    return @intFromPtr(abi.roc_init(seed));
}

export fn plaza_update(model: usize, participant: usize, ptr: usize, len: usize) usize {
    ensure();
    const p: [*]const u8 = @ptrFromInt(ptr);
    const s = abi.RocStr.fromSlice(p[0..len], &roc_host);
    return @intFromPtr(abi.roc_update(@ptrFromInt(model), @intCast(participant), s));
}

export fn plaza_view(model: usize) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_view(@ptrFromInt(model));
    return @intFromPtr(last_out.asSlice().ptr);
}

/// Render at a connection's viewport; the program decides its own layout.
/// Shares the `plaza_out_len` output slot with view.
export fn plaza_layout(model: usize, width: u64, height: u64) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_layout(@ptrFromInt(model), width, height);
    return @intFromPtr(last_out.asSlice().ptr);
}

/// Structured records projected from the model: a JSON object the host
/// stores and replicates. Shares the `plaza_out_len` output slot with view.
export fn plaza_records(model: usize) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_records(@ptrFromInt(model));
    return @intFromPtr(last_out.asSlice().ptr);
}

/// What the model wants from the server (subscriptions and requests).
/// Shares the `plaza_out_len` output slot with view and records.
export fn plaza_wants(model: usize) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_wants(@ptrFromInt(model));
    return @intFromPtr(last_out.asSlice().ptr);
}

/// A serialization of the model the host can journal. Shares the
/// `plaza_out_len` output slot with view and records.
export fn plaza_snapshot(model: usize) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_snapshot(@ptrFromInt(model));
    return @intFromPtr(last_out.asSlice().ptr);
}

/// Rebuild a model from a snapshot string produced by `plaza_snapshot`.
export fn plaza_restore(ptr: usize, len: usize) usize {
    ensure();
    const p: [*]const u8 = @ptrFromInt(ptr);
    const s = abi.RocStr.fromSlice(p[0..len], &roc_host);
    return @intFromPtr(abi.roc_restore(s));
}

export fn plaza_out_len() usize {
    return last_out.asSlice().len;
}
