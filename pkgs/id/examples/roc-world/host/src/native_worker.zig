//! Native worker for a Roc world program.
//!
//! The server runs this statically linked executable with the app linked in
//! (`roc build --target=x64musl`); it speaks the world program ABI over
//! stdin/stdout frames so the host can drive a native program exactly like a
//! Wasm one: `init`, `update`, `view`, `layout`, `records`, `wants`,
//! `snapshot`, `restore`.
//!
//! Frame: big-endian `u32` length (excluding itself, capped at `MAX_PAYLOAD` =
//! 1 MiB), then one opcode byte (`1=init`, `2=update`, `3=view`, `4=records`,
//! `5=wants`, `6=snapshot`, `7=restore`, `8=layout`, `9=private graph result`; semantics match
//! `../../ABI.md`) and the payload. Reply: big-endian `u32` length, then `0`
//! (failure) or `1` followed by the payload. A crash exits with code 2; the
//! parent treats any exit, short read or oversize frame as a poisoned program.

const std = @import("std");
const abi = @import("roc_platform_abi.zig");

extern "c" fn read(fd: c_int, buf: [*]u8, n: usize) isize;
extern "c" fn write(fd: c_int, buf: [*]const u8, n: usize) isize;

/// Largest accepted frame payload (the host applies the same message cap).
const MAX_PAYLOAD: usize = 1024 * 1024;

const OP_INIT: u8 = 1;
const OP_UPDATE: u8 = 2;
const OP_VIEW: u8 = 3;
const OP_RECORDS: u8 = 4;
const OP_WANTS: u8 = 5;
const OP_SNAPSHOT: u8 = 6;
const OP_RESTORE: u8 = 7;
const OP_LAYOUT: u8 = 8;
const OP_GRAPH_RESULT: u8 = 9;
const OP_STARTUP_PROFILE: u8 = 10;
const OP_HOST_EXTENSION: u8 = 11;
const HOST_EXTENSION_CAPABILITY_QUERY: u8 = 0;
const HOST_EXTENSION_PROTOCOL_VERSION: u8 = 1;
const HOST_EXTENSION_CAPABILITIES: u8 = 0b0000_0111;

// Keep these platform-profile constants aligned with program_bundle.rs and
// the matching getters in host/src/host.zig. Native workers are linked with
// this platform host, so the profile describes the worker ABI and snapshot
// codec that the linked Roc app uses.
const PLAZA_ABI_VERSION: u32 = 1;
const PLAZA_COMPILER_DIALECT_VERSION: u32 = 1;
const PLAZA_STATE_CODEC_VERSION: u32 = 1;

fn write_u32_be(bytes: []u8, value: u32) void {
    bytes[0] = @truncate(value >> 24);
    bytes[1] = @truncate(value >> 16);
    bytes[2] = @truncate(value >> 8);
    bytes[3] = @truncate(value);
}

var env: abi.RocEnv = undefined;
var roc_host: abi.RocHost = undefined;
var last_out: abi.RocStr = abi.RocStr.empty();
var model: usize = 0;
/// The worker's own copy of the model snapshot. The app frees its model
/// arguments with its own refcount conventions (this host cannot safely
/// incref them), so the worker never keeps the model pointer between calls:
/// every call restores from this snapshot and every update saves a fresh
/// one.
var stored: []u8 = &.{};
var initialized: bool = false;

fn hostAlloc(length: usize, alignment: usize) callconv(.c) *anyopaque {
    return abi.DefaultAllocators.rocAlloc(&roc_host, length, alignment);
}
fn hostDealloc(ptr: *anyopaque, alignment: usize) callconv(.c) void {
    abi.DefaultAllocators.rocDealloc(&roc_host, ptr, alignment);
}
fn hostRealloc(ptr: *anyopaque, new_length: usize, alignment: usize) callconv(.c) *anyopaque {
    return abi.DefaultAllocators.rocRealloc(&roc_host, ptr, new_length, alignment);
}
fn hostDbg(_: [*]const u8, _: usize) callconv(.c) void {}
fn hostExpectFailed(_: [*]const u8, _: usize) callconv(.c) void {}

fn save_model() void {
    const snapshot = abi.roc_snapshot(@ptrFromInt(model));
    const copy = std.heap.c_allocator.alloc(u8, snapshot.asSlice().len) catch {
        _ = write(2, "worker: out of memory for snapshot\n", 35);
        std.process.exit(2);
    };
    @memcpy(copy, snapshot.asSlice());
    if (stored.len != 0) std.heap.c_allocator.free(stored);
    stored = copy;
}

fn load_model() void {
    const s = abi.RocStr.fromSlice(stored, &roc_host);
    model = @intFromPtr(abi.roc_restore(s));
}

fn hostCrashed(_: [*]const u8, _: usize) callconv(.c) void {
    // Tell the parent the program died, then die. The parent treats any
    // exit as a poisoned program, like a Wasm trap.
    _ = write(2, "guest crashed\n", 14);
    std.process.exit(2);
}

const AbiCheck = struct {
    symbol: []const u8,
    declared: type,
    found: type,
    role: []const u8,
};

fn abiMismatch(comptime check: AbiCheck) ?[]const u8 {
    if (check.declared == check.found) return null;
    return "roc-world native_worker ABI mismatch for `" ++ check.symbol ++ "` (" ++ check.role ++ ")\n" ++
        "  declared in roc_platform_abi.zig: " ++ @typeName(check.declared) ++ "\n" ++
        "  found in native_worker.zig:       " ++ @typeName(check.found) ++ "\n";
}

fn checkAbi(comptime checks: []const AbiCheck) void {
    comptime var report: []const u8 = "";
    inline for (checks) |check| {
        if (comptime abiMismatch(check)) |message| report = report ++ message;
    }
    if (report.len != 0) @compileError(report);
}

const WorkerCalls = struct {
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
    .{ .symbol = "roc_alloc", .declared = @TypeOf(abi.roc_alloc), .found = @TypeOf(hostAlloc), .role = "runtime symbol" },
    .{ .symbol = "roc_dealloc", .declared = @TypeOf(abi.roc_dealloc), .found = @TypeOf(hostDealloc), .role = "runtime symbol" },
    .{ .symbol = "roc_realloc", .declared = @TypeOf(abi.roc_realloc), .found = @TypeOf(hostRealloc), .role = "runtime symbol" },
    .{ .symbol = "roc_dbg", .declared = @TypeOf(abi.roc_dbg), .found = @TypeOf(hostDbg), .role = "runtime symbol" },
    .{ .symbol = "roc_expect_failed", .declared = @TypeOf(abi.roc_expect_failed), .found = @TypeOf(hostExpectFailed), .role = "runtime symbol" },
    .{ .symbol = "roc_crashed", .declared = @TypeOf(abi.roc_crashed), .found = @TypeOf(hostCrashed), .role = "runtime symbol" },
    .{ .symbol = "roc_init", .declared = @TypeOf(abi.roc_init), .found = WorkerCalls.roc_init, .role = "guest entrypoint" },
    .{ .symbol = "roc_update", .declared = @TypeOf(abi.roc_update), .found = WorkerCalls.roc_update, .role = "guest entrypoint" },
    .{ .symbol = "roc_view", .declared = @TypeOf(abi.roc_view), .found = WorkerCalls.roc_view, .role = "guest entrypoint" },
    .{ .symbol = "roc_layout", .declared = @TypeOf(abi.roc_layout), .found = WorkerCalls.roc_layout, .role = "guest entrypoint" },
    .{ .symbol = "roc_records", .declared = @TypeOf(abi.roc_records), .found = WorkerCalls.roc_records, .role = "guest entrypoint" },
    .{ .symbol = "roc_wants", .declared = @TypeOf(abi.roc_wants), .found = WorkerCalls.roc_wants, .role = "guest entrypoint" },
    .{ .symbol = "roc_snapshot", .declared = @TypeOf(abi.roc_snapshot), .found = WorkerCalls.roc_snapshot, .role = "guest entrypoint" },
    .{ .symbol = "roc_restore", .declared = @TypeOf(abi.roc_restore), .found = WorkerCalls.roc_restore, .role = "guest entrypoint" },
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

fn read_exact(fd: c_int, buffer: []u8) bool {
    var done: usize = 0;
    while (done < buffer.len) {
        const got = read(fd, buffer[done..].ptr, buffer.len - done);
        if (got <= 0) return false;
        done += @intCast(got);
    }
    return true;
}

fn write_all(fd: c_int, buffer: []const u8) bool {
    var done: usize = 0;
    while (done < buffer.len) {
        const put = write(fd, buffer[done..].ptr, buffer.len - done);
        if (put <= 0) return false;
        done += @intCast(put);
    }
    return true;
}

/// Reply `[u32 len][u8 ok][payload]`; `len` covers the status byte and the
/// payload.
fn reply(ok: bool, payload: []const u8) bool {
    if (payload.len >= MAX_PAYLOAD) return false;
    var header: [5]u8 = undefined;
    const total: u32 = @intCast(1 + payload.len);
    std.mem.writeInt(u32, header[0..4], total, .big);
    header[4] = if (ok) 1 else 0;
    if (!write_all(1, &header)) return false;
    if (payload.len == 0) return true;
    return write_all(1, payload);
}

/// A projection through the shared output slot (view, layout, records, wants,
/// snapshot).
fn project(value: abi.RocStr) bool {
    // The returned string is owned; leak it rather than release it with a
    // refcount convention the app does not share (bounded by call sizes).
    last_out = value;
    return reply(true, last_out.asSlice());
}

pub fn main() u8 {
    env = .{ .allocator = std.heap.c_allocator, .roc_io = abi.RocIo.native() };
    roc_host = abi.makeRocHost(&env);

    var length_buffer: [4]u8 = undefined;
    const payload = std.heap.c_allocator.alloc(u8, MAX_PAYLOAD) catch {
        return 1;
    };
    defer std.heap.c_allocator.free(payload);

    while (true) {
        if (!read_exact(0, &length_buffer)) return 0;
        const length = std.mem.readInt(u32, &length_buffer, .big);
        // `length` counts the opcode byte and the payload.
        if (length == 0 or length > MAX_PAYLOAD) {
            _ = reply(false, "");
            return 1;
        }
        if (!read_exact(0, payload[0..length])) return 0;
        const op = payload[0];
        const body = payload[1..length];
        switch (op) {
            OP_STARTUP_PROFILE => {
                if (body.len != 0) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                var profile: [12]u8 = undefined;
                write_u32_be(profile[0..4], PLAZA_ABI_VERSION);
                write_u32_be(profile[4..8], PLAZA_COMPILER_DIALECT_VERSION);
                write_u32_be(profile[8..12], PLAZA_STATE_CODEC_VERSION);
                if (!reply(true, profile[0..])) return 1;
            },
            OP_HOST_EXTENSION => {
                if (body.len == 0) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                const kind = body[0];
                if (kind == HOST_EXTENSION_CAPABILITY_QUERY) {
                    if (body.len != 1) {
                        if (!reply(false, "")) return 1;
                        continue;
                    }
                    const capabilities = [_]u8{
                        HOST_EXTENSION_PROTOCOL_VERSION,
                        HOST_EXTENSION_CAPABILITIES,
                    };
                    if (!reply(true, capabilities[0..])) return 1;
                    continue;
                }
                if (!initialized or kind > 3) {
                    // Unknown and malformed extension kinds are ordinary
                    // unsupported replies. Keep the worker alive so a bad
                    // optional call cannot poison the ABI-v1 world.
                    if (!reply(false, "")) return 1;
                    continue;
                }
                // The payload stays opaque here. The extension seam carries
                // host-supplied AutoHints, transclusion, or read-only metadata
                // only; it adds no filesystem or network syscall surface.
                if (!reply(true, body[1..])) return 1;
            },
            OP_INIT => {
                if (body.len != 8) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                const seed = std.mem.readInt(u64, body[0..8], .big);
                model = @intFromPtr(abi.roc_init(seed));
                save_model();
                initialized = true;
                if (!reply(true, "")) return 1;
            },
            OP_UPDATE => {
                if (!initialized or body.len < 4) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                const participant = std.mem.readInt(u32, body[0..4], .big);
                load_model();
                const s = abi.RocStr.fromSlice(body[4..], &roc_host);
                model = @intFromPtr(abi.roc_update(@ptrFromInt(model), participant, s));
                save_model();
                if (!reply(true, "")) return 1;
            },
            OP_GRAPH_RESULT => {
                if (!initialized or body.len == 0 or body.len > 64 * 1024) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                // An app may intentionally leave its one-turn preview out
                // of durable saves. Both view and snapshot consume a model,
                // so derive each from the same pending state and host event.
                // Only the second projection advances the stored model.
                load_model();
                const preview = abi.RocStr.fromSlice(body, &roc_host);
                const projected = abi.roc_update(@ptrFromInt(model), 0, preview);
                const view = abi.roc_view(projected);
                load_model();
                const event = abi.RocStr.fromSlice(body, &roc_host);
                model = @intFromPtr(abi.roc_update(@ptrFromInt(model), 0, event));
                save_model();
                if (!project(view)) return 1;
            },
            OP_VIEW => {
                if (!initialized) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                load_model();
                if (!project(abi.roc_view(@ptrFromInt(model)))) return 1;
            },
            OP_RECORDS => {
                if (!initialized) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                load_model();
                if (!project(abi.roc_records(@ptrFromInt(model)))) return 1;
            },
            OP_WANTS => {
                if (!initialized) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                load_model();
                if (!project(abi.roc_wants(@ptrFromInt(model)))) return 1;
            },
            OP_SNAPSHOT => {
                if (!initialized) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                // Answer from our own copy; no model round trip.
                if (!reply(true, stored)) return 1;
            },
            OP_RESTORE => {
                const copy = std.heap.c_allocator.alloc(u8, body.len) catch {
                    _ = reply(false, "");
                    return 1;
                };
                @memcpy(copy, body);
                if (stored.len != 0) std.heap.c_allocator.free(stored);
                stored = copy;
                load_model();
                initialized = true;
                if (!reply(true, "")) return 1;
            },
            OP_LAYOUT => {
                if (!initialized or body.len != 16) {
                    if (!reply(false, "")) return 1;
                    continue;
                }
                const width = std.mem.readInt(u64, body[0..8], .big);
                const height = std.mem.readInt(u64, body[8..16], .big);
                load_model();
                if (!project(abi.roc_layout(@ptrFromInt(model), width, height))) return 1;
            },
            else => {
                _ = reply(false, "");
                return 1;
            },
        }
    }
}
