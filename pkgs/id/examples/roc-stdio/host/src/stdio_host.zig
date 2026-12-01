//! Native `x64musl` line-oriented stdio host for `roc-stdio`.
//!
//! Protocol:
//! - Calls `roc_init(0)` and writes the initial `roc_view(model)` line(s) to stdout.
//! - Reads newline-delimited lines from stdin (`\n` or `\r\n`, plus any final
//!   non-empty unterminated line at EOF), bounded to `MAX_LINE_BYTES`.
//! - Calls `model = roc_update(model, line)` and writes `roc_view(model)` to stdout.
//! - Strips all ANSI escape sequences (CSI, OSC, DCS/APC/PM/SOS, 2-byte ESC) and
//!   any stray `0x1B` byte at the stdout boundary so zero `0x1B` bytes are ever
//!   emitted to stdout.

const std = @import("std");
const abi = @import("roc_platform_abi.zig");

extern "c" fn read(fd: c_int, buf: [*]u8, n: usize) isize;
extern "c" fn write(fd: c_int, buf: [*]const u8, n: usize) isize;

/// Maximum accepted length of a single stdin line (1 MiB).
const MAX_LINE_BYTES: usize = 1024 * 1024;

var env: abi.RocEnv = undefined;
var roc_host: abi.RocHost = undefined;

fn hostAlloc(length: usize, alignment: usize) callconv(.c) *anyopaque {
    return abi.DefaultAllocators.rocAlloc(&roc_host, length, alignment);
}

fn hostDealloc(ptr: *anyopaque, alignment: usize) callconv(.c) void {
    abi.DefaultAllocators.rocDealloc(&roc_host, ptr, alignment);
}

fn hostRealloc(ptr: *anyopaque, new_length: usize, alignment: usize) callconv(.c) *anyopaque {
    return abi.DefaultAllocators.rocRealloc(&roc_host, ptr, new_length, alignment);
}

fn hostDbg(bytes: [*]const u8, len: usize) callconv(.c) void {
    _ = writeAll(2, "[dbg] ");
    _ = writeAll(2, bytes[0..len]);
    _ = writeAll(2, "\n");
}

fn hostExpectFailed(bytes: [*]const u8, len: usize) callconv(.c) void {
    _ = writeAll(2, "[expect] ");
    _ = writeAll(2, bytes[0..len]);
    _ = writeAll(2, "\n");
}

fn hostCrashed(bytes: [*]const u8, len: usize) callconv(.c) void {
    _ = writeAll(2, "[crash] ");
    _ = writeAll(2, bytes[0..len]);
    _ = writeAll(2, "\n");
    std.process.exit(2);
}

comptime {
    @export(&hostAlloc, .{ .name = "roc_alloc", .visibility = .hidden });
    @export(&hostDealloc, .{ .name = "roc_dealloc", .visibility = .hidden });
    @export(&hostRealloc, .{ .name = "roc_realloc", .visibility = .hidden });
    @export(&hostDbg, .{ .name = "roc_dbg", .visibility = .hidden });
    @export(&hostExpectFailed, .{ .name = "roc_expect_failed", .visibility = .hidden });
    @export(&hostCrashed, .{ .name = "roc_crashed", .visibility = .hidden });
}

fn writeAll(fd: c_int, data: []const u8) bool {
    var done: usize = 0;
    while (done < data.len) {
        const n = write(fd, data[done..].ptr, data.len - done);
        if (n <= 0) return false;
        done += @intCast(n);
    }
    return true;
}

/// Skip an ANSI escape sequence starting immediately after `0x1B`.
fn skipEscape(slice: []const u8, start: usize) usize {
    var i = start;
    if (i >= slice.len) return slice.len;
    const b = slice[i];
    if (b == '[') {
        // CSI: ESC [ ... final byte 0x40..0x7E
        i += 1;
        while (i < slice.len) : (i += 1) {
            if (slice[i] >= 0x40 and slice[i] <= 0x7E) return i + 1;
        }
        return slice.len;
    } else if (b == ']' or b == 'P' or b == 'X' or b == '^' or b == '_') {
        // OSC / DCS / SOS / PM / APC terminated by BEL (0x07) or ST (ESC \)
        i += 1;
        while (i < slice.len) : (i += 1) {
            if (slice[i] == 0x07) return i + 1;
            if (slice[i] == 0x1B and i + 1 < slice.len and slice[i + 1] == '\\') return i + 2;
        }
        return slice.len;
    } else if (b >= 0x20 and b <= 0x2F) {
        // Intermediate bytes 0x20..0x2F followed by final byte 0x30..0x7E
        i += 1;
        while (i < slice.len and slice[i] >= 0x20 and slice[i] <= 0x2F) : (i += 1) {}
        if (i < slice.len and slice[i] >= 0x30 and slice[i] <= 0x7E) return i + 1;
        return i;
    } else if (b >= 0x30 and b <= 0x7E) {
        return i + 1;
    }
    return i;
}

/// Write `slice` to stdout with every ANSI escape sequence and stray `0x1B`
/// stripped, ensuring a trailing newline is always emitted.
fn writeSanitizedStdout(slice: []const u8) bool {
    var buf: [4096]u8 = undefined;
    var used: usize = 0;
    var last_byte: u8 = 0;
    var wrote_any = false;

    var i: usize = 0;
    while (i < slice.len) {
        const b = slice[i];
        if (b == 0x1B) {
            i = skipEscape(slice, i + 1);
            continue;
        }
        buf[used] = b;
        used += 1;
        last_byte = b;
        wrote_any = true;
        if (used == buf.len) {
            if (!writeAll(1, buf[0..used])) return false;
            used = 0;
        }
        i += 1;
    }
    if (used > 0) {
        if (!writeAll(1, buf[0..used])) return false;
    }
    if (!wrote_any or last_byte != '\n') {
        if (!writeAll(1, "\n")) return false;
    }
    return true;
}

fn writeView(model: abi.RocBox) bool {
    abi.increfBox(model, 1);
    const out = abi.roc_view(model);
    defer out.decref(&roc_host);
    return writeSanitizedStdout(out.asSlice());
}

fn stripTrailingCr(line: []const u8) []const u8 {
    if (line.len > 0 and line[line.len - 1] == '\r') {
        return line[0 .. line.len - 1];
    }
    return line;
}

pub fn main() u8 {
    env = .{ .allocator = std.heap.c_allocator, .roc_io = abi.RocIo.native() };
    roc_host = abi.makeRocHost(&env);

    var model = abi.roc_init(0);
    if (!writeView(model)) return 1;

    var line_buf: std.ArrayList(u8) = .empty;
    defer line_buf.deinit(std.heap.c_allocator);

    var read_buf: [4096]u8 = undefined;
    while (true) {
        const got = read(0, &read_buf, read_buf.len);
        if (got < 0) {
            _ = writeAll(2, "roc-stdio: stdin read error\n");
            return 1;
        }
        if (got == 0) {
            if (line_buf.items.len > 0) {
                const trimmed = stripTrailingCr(line_buf.items);
                const s = abi.RocStr.fromSlice(trimmed, &roc_host);
                model = abi.roc_update(model, s);
                if (!writeView(model)) return 1;
            }
            return 0;
        }
        const chunk = read_buf[0..@intCast(got)];
        for (chunk) |ch| {
            if (ch == '\n') {
                const trimmed = stripTrailingCr(line_buf.items);
                const s = abi.RocStr.fromSlice(trimmed, &roc_host);
                model = abi.roc_update(model, s);
                line_buf.clearRetainingCapacity();
                if (!writeView(model)) return 1;
            } else {
                if (line_buf.items.len >= MAX_LINE_BYTES) {
                    _ = writeAll(2, "roc-stdio: input line exceeds maximum length\n");
                    return 1;
                }
                line_buf.append(std.heap.c_allocator, ch) catch {
                    _ = writeAll(2, "roc-stdio: out of memory reading line\n");
                    return 1;
                };
            }
        }
    }
}
