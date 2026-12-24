//! Standalone browser WebAssembly host for pure Roc interactive apps.
//!
//! Implements `roc-web-wasm` ABI v1 (see `../../ABI.md`): exports linear
//! `memory` and 14 import-free `web_*` symbols (`web_abi_version() -> 1`,
//! `web_alloc`, `web_free`, `web_init`, `web_update`, `web_view`,
//! `web_layout`, `web_records`, `web_wants`, `web_snapshot`, `web_restore`,
//! `web_out_len`, `web_error_ptr`, `web_error_len`) so any browser or
//! JavaScript runtime can instantiate and drive a Roc app directly with
//! `WebAssembly.instantiate(bytes, {})` — no WASI, no server required.
//!
//! Ownership & diagnostics (`../../ABI.md`):
//! - Read-only projections (`web_view`, `web_layout`, `web_records`,
//!   `web_wants`, `web_snapshot`) retain `model` via `abi.increfBox` and share
//!   a single `last_out` `RocStr` slot whose length is read via `web_out_len`.
//! - `roc_crashed` copies up to 4096 diagnostic bytes into `last_crash`
//!   (`web_error_ptr`/`web_error_len`) before trapping.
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

const WEB_ABI_VERSION: u32 = 1;

export fn web_abi_version() u32 {
    return WEB_ABI_VERSION;
}

fn hostCrashed(bytes: [*]const u8, len: usize) callconv(.c) void {
    last_crash_len = @min(len, last_crash.len);
    @memcpy(last_crash[0..last_crash_len], bytes[0..last_crash_len]);
    @trap();
}

export fn web_error_ptr() usize {
    return @intFromPtr(&last_crash);
}

export fn web_error_len() usize {
    return last_crash_len;
}

comptime {
    @export(&hostAlloc, .{ .name = "roc_alloc", .visibility = .hidden });
    @export(&hostDealloc, .{ .name = "roc_dealloc", .visibility = .hidden });
    @export(&hostRealloc, .{ .name = "roc_realloc", .visibility = .hidden });
    @export(&hostDbg, .{ .name = "roc_dbg", .visibility = .hidden });
    @export(&hostExpectFailed, .{ .name = "roc_expect_failed", .visibility = .hidden });
    @export(&hostCrashed, .{ .name = "roc_crashed", .visibility = .hidden });
}

var last_out: abi.RocStr = abi.RocStr.empty();

export fn web_alloc(len: usize) usize {
    ensure();
    const slice = std.heap.wasm_allocator.alloc(u8, len) catch @trap();
    return @intFromPtr(slice.ptr);
}

export fn web_free(ptr: usize, len: usize) void {
    const p: [*]u8 = @ptrFromInt(ptr);
    std.heap.wasm_allocator.free(p[0..len]);
}

export fn web_init(seed: u64) usize {
    ensure();
    return @intFromPtr(abi.roc_init(seed));
}

export fn web_update(model: usize, participant: usize, ptr: usize, len: usize) usize {
    ensure();
    const p: [*]const u8 = @ptrFromInt(ptr);
    const s = abi.RocStr.fromSlice(p[0..len], &roc_host);
    return @intFromPtr(abi.roc_update(@ptrFromInt(model), @intCast(participant), s));
}

export fn web_view(model: usize) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_view(@ptrFromInt(model));
    return @intFromPtr(last_out.asSlice().ptr);
}

export fn web_layout(model: usize, width: u64, height: u64) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_layout(@ptrFromInt(model), width, height);
    return @intFromPtr(last_out.asSlice().ptr);
}

export fn web_records(model: usize) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_records(@ptrFromInt(model));
    return @intFromPtr(last_out.asSlice().ptr);
}

export fn web_wants(model: usize) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_wants(@ptrFromInt(model));
    return @intFromPtr(last_out.asSlice().ptr);
}

export fn web_snapshot(model: usize) usize {
    ensure();
    last_out.decref(&roc_host);
    abi.increfBox(@ptrFromInt(model), 1);
    last_out = abi.roc_snapshot(@ptrFromInt(model));
    return @intFromPtr(last_out.asSlice().ptr);
}

export fn web_restore(ptr: usize, len: usize) usize {
    ensure();
    const p: [*]const u8 = @ptrFromInt(ptr);
    const s = abi.RocStr.fromSlice(p[0..len], &roc_host);
    return @intFromPtr(abi.roc_restore(s));
}

export fn web_out_len() usize {
    return last_out.asSlice().len;
}
