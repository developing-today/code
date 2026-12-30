//! Canonical ABI for the closed, synchronous `id:flock` `flight.run` export
//! (`wit/world.wit`) backed by a `roc-web-wasm` ABI v1 guest
//! (`../roc-web-wasm/ABI.md`).
//!
//! Imports 8 `web_*` symbols (`web_abi_version`, `web_init`, `web_alloc`,
//! `web_free`, `web_restore`, `web_update`, `web_view`, `web_out_len`),
//! traps if `web_abi_version() != 1` before `web_init`/`web_restore`, and
//! checks `wasm32` record layouts (`Input` 32B, `Output` 24B, `Result` 12B)
//! at `comptime`. The adapter owns only the transfer buffers; Roc owns the
//! live model.
const std = @import("std");
extern "roc" fn web_abi_version() u32;
extern "roc" fn web_init(seed: u64) usize;
extern "roc" fn web_alloc(len: usize) usize;
extern "roc" fn web_free(ptr: usize, len: usize) void;
extern "roc" fn web_restore(ptr: usize, len: usize) usize;
extern "roc" fn web_update(model: usize, player: usize, ptr: usize, len: usize) usize;
extern "roc" fn web_view(model: usize) usize;
extern "roc" fn web_out_len() usize;
extern "bridge" fn put(address: usize, byte: u32) void;
extern "bridge" fn get(address: usize) u32;

const Input = extern struct { tick: u32, n: u32, pairs: u64, vx: i64, vy: i64 };
const Output = extern struct { tick: u32, cohesion: u32, alignment: u32, separation: u32, wx: i32, wy: i32 };
const Result = extern struct { tag: u32, ptr: usize, len: usize };
comptime {
    if (@sizeOf(Input) != 32 or @sizeOf(Output) != 24 or @sizeOf(Result) != 12) @compileError("expected wasm32 record layout");
}

var inputs: [256]Input = undefined;
var outputs: [256]Output = undefined;
var result: Result = undefined;
var model: ?usize = null;
var next: u64 = 0;

// Canonical lowering only allocates the one incoming list. Synchronous lifting
// copies the result out before this fixed storage is reused by the next call.
export fn alloc(old: usize, old_len: usize, alignment: usize, len: usize) usize {
    if (old != 0 or old_len != 0 or alignment > @alignOf(Input) or len > @sizeOf(@TypeOf(inputs))) @trap();
    return @intFromPtr(&inputs);
}

fn refuse(reason: []const u8) usize {
    result = .{ .tag = 1, .ptr = @intFromPtr(reason.ptr), .len = reason.len };
    return @intFromPtr(&result);
}

// The v1 WIT lacks occupied and peak. Admit only explicitly described
// synthetic families with known values instead of guessing actual geometry.
fn geometry(s: Input) ?[2]u32 {
    if (s.n > 1_000_000 or (s.tick == 0 and s.n != 0)) return null;
    const bound = @as(i64, s.n) * 40;
    if (s.vx < -bound or s.vx > bound or s.vy < -bound or s.vy > bound) return null;
    if (s.n == 0) return if (s.pairs == 0) .{ 0, 0 } else null;
    if (s.pairs == 0) return .{ s.n, 1 };
    if (s.n == 6 and s.pairs == 3) return .{ 4, 3 };
    if (s.pairs == @as(u64, s.n) * (s.n - 1) / 2) return .{ 1, s.n };
    return null;
}

fn send(command: []const u8, previous: ?usize) usize {
    const ptr = web_alloc(command.len);
    defer web_free(ptr, command.len);
    for (command, 0..) |byte, i| put(ptr + i, byte);
    return if (previous) |p| web_update(p, 1, ptr, command.len) else web_restore(ptr, command.len);
}

fn parse(comptime T: type, token: ?[]const u8) T {
    return std.fmt.parseInt(T, token orelse @trap(), 10) catch @trap();
}

fn read(tick: u32) Output {
    var buf: [80]u8 = undefined;
    const ptr = web_view(model.?);
    const len = web_out_len();
    if (len > buf.len) @trap();
    for (buf[0..len], 0..) |*b, i| b.* = @intCast(get(ptr + i));
    var words = std.mem.splitScalar(u8, buf[0..len], ' ');
    if (!std.mem.eql(u8, words.next() orelse @trap(), "FLOCK1")) @trap();
    const row = Output{
        .tick = parse(u32, words.next()),
        .cohesion = parse(u32, words.next()),
        .alignment = parse(u32, words.next()),
        .separation = parse(u32, words.next()),
        .wx = parse(i32, words.next()),
        .wy = parse(i32, words.next()),
    };
    if (words.next() != null or row.tick != tick or row.cohesion > 16 or row.alignment > 16 or row.separation > 16 or
        row.wx < -8 or row.wx > 8 or row.wy < -8 or row.wy > 8) @trap();
    return row;
}

export fn run(first: u32, ptr: usize, len: usize) usize {
    if (len == 0 or len > inputs.len or ptr != @intFromPtr(&inputs)) return refuse("invalid input list");
    if (model != null and next != first) return refuse("noncontiguous session");
    for (inputs[0..len], 0..) |s, i| {
        if (s.tick != @as(u64, first) + i or geometry(s) == null) return refuse("invalid observation or unknown geometry");
    }
    var buf: [128]u8 = undefined;
    if (model == null) {
        if (web_abi_version() != 1) @trap();
        model = if (first == 0) web_init(0) else send(
            std.fmt.bufPrint(&buf, "flight1:{d}:migrate", .{first - 1}) catch @trap(),
            null,
        );
    }
    for (inputs[0..len], 0..) |s, i| {
        if (s.tick != 0) {
            const cells = geometry(s).?;
            const cmd = std.fmt.bufPrint(&buf, "observe:{d}:{d}:{d}:{d}:{d}:{s}{d}:{s}{d}", .{
                s.tick - 1,                s.n,        cells[0],                  cells[1],   s.pairs,
                if (s.vx < 0) "-" else "", @abs(s.vx), if (s.vy < 0) "-" else "", @abs(s.vy),
            }) catch @trap();
            model = send(cmd, model);
        }
        outputs[i] = read(s.tick);
    }
    next = @as(u64, first) + len;
    result = .{ .tag = 0, .ptr = @intFromPtr(&outputs), .len = len };
    return @intFromPtr(&result);
}
