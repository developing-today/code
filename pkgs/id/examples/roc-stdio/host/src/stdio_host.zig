//! Native `x64musl` line-oriented stdio host for `roc-stdio` (see `../../platform.roc`).
//!
//! ABI boundary (`roc_platform_abi.zig`): calls `roc_init`, `roc_update`, and
//! `roc_view` provided by the Roc app and exports hidden runtime symbols
//! `roc_alloc`, `roc_dealloc`, `roc_realloc`, `roc_dbg`, `roc_expect_failed`,
//! and `roc_crashed` (writes `[crash] ...` to stderr and exits with code `2`).
//! Distinct from the Wasm host contracts in `../../../roc-world/ABI.md`
//! (`plaza_*`, v1) and `../../../roc-web-wasm/ABI.md` (`web_*`, v1).
//!
//! Protocol:
//! - Strictly validates `ID_DISPLAY` (`auto` | `alternate` | `primary` | `text`,
//!   or unset/empty defaulting to `auto`). Any other value fails closed with
//!   exit status `2` and a canonical stderr message (never echoing client input).
//! - Calls `roc_init(@intFromEnum(display_mode))` (`0=auto`, `1=alternate`,
//!   `2=primary`, `3=text`) and writes the initial `roc_view(model)` line(s) to stdout.
//! - Reads newline-delimited lines from stdin (`\n` or `\r\n`, plus any final
//!   non-empty unterminated line at EOF), bounded to `MAX_LINE_BYTES`.
//! - Calls `model = roc_update(model, line)` and writes `roc_view(model)` to stdout,
//!   exiting cleanly (`0`) after rendering the response to a `quit`/`/quit`/`QUIT`
//!   line so PTY callers do not hang awaiting EOF.
//! - Strips all ANSI escape sequences (CSI, OSC, DCS/APC/PM/SOS, 2-byte ESC),
//!   stray `0x1B` bytes, UTF-8 C1 controls (`U+0080..U+009F`, including `0xC2 0x9B`
//!   C1 CSI), and lone raw `0x9B` at the stdout boundary while preserving valid
//!   2/3/4-byte UTF-8 sequences.

const std = @import("std");
const abi = @import("roc_platform_abi.zig");

extern "c" fn read(fd: c_int, buf: [*]u8, n: usize) isize;
extern "c" fn write(fd: c_int, buf: [*]const u8, n: usize) isize;

/// Maximum accepted length of a single stdin line (1 MiB).
const MAX_LINE_BYTES: usize = 1024 * 1024;

/// Canonical refusal message aligned with `id-worlds::world_ssh` and E2E contract.
const INVALID_DISPLAY_MSG = "world: ID_DISPLAY must be one of: auto, alternate, primary, text\r\n";

/// Display modes negotiated via `ID_DISPLAY` (matching `id-worlds::world_terminal::DisplayMode`).
const DisplayMode = enum(u64) {
    auto = 0,
    alternate = 1,
    primary = 2,
    text = 3,
};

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

/// Strictly parse `ID_DISPLAY` (case-sensitive).
/// Unset or empty defaults safely to `.auto`; any other value fails closed (`null`).
fn parseDisplayMode() ?DisplayMode {
    const raw = std.c.getenv("ID_DISPLAY") orelse return .auto;
    const val = std.mem.span(raw);
    if (val.len == 0) return .auto;
    if (std.mem.eql(u8, val, "auto")) return .auto;
    if (std.mem.eql(u8, val, "alternate")) return .alternate;
    if (std.mem.eql(u8, val, "primary")) return .primary;
    if (std.mem.eql(u8, val, "text")) return .text;
    return null;
}

fn isUtf8Cont(b: u8) bool {
    return (b & 0xC0) == 0x80;
}

/// Strict RFC 3629 2-byte UTF-8 validator (U+0080..U+07FF).
fn isValidUtf8_2(b0: u8, b1: u8) bool {
    return b0 >= 0xC2 and b0 <= 0xDF and isUtf8Cont(b1);
}

/// Strict RFC 3629 3-byte UTF-8 validator (U+0800..U+D7FF, U+E000..U+FFFF).
/// Rejects overlong `0xE0 0x80..0x9F` and UTF-16 surrogates `0xED 0xA0..0xBF`.
fn isValidUtf8_3(b0: u8, b1: u8, b2: u8) bool {
    if (!isUtf8Cont(b2)) return false;
    if (b0 == 0xE0) return b1 >= 0xA0 and b1 <= 0xBF;
    if (b0 == 0xED) return b1 >= 0x80 and b1 <= 0x9F;
    return b0 >= 0xE1 and b0 <= 0xEF and isUtf8Cont(b1);
}

/// Strict RFC 3629 4-byte UTF-8 validator (U+10000..U+10FFFF).
/// Rejects overlong `0xF0 0x80..0x8F` and out-of-range `0xF4 0x90..0xBF`.
fn isValidUtf8_4(b0: u8, b1: u8, b2: u8, b3: u8) bool {
    if (!isUtf8Cont(b2) or !isUtf8Cont(b3)) return false;
    if (b0 == 0xF0) return b1 >= 0x90 and b1 <= 0xBF;
    if (b0 == 0xF4) return b1 >= 0x80 and b1 <= 0x8F;
    return b0 >= 0xF1 and b0 <= 0xF3 and isUtf8Cont(b1);
}

/// Strict RFC 3629 UTF-8 validity check for a complete byte slice.
fn isValidUtf8(slice: []const u8) bool {
    var i: usize = 0;
    while (i < slice.len) {
        const b = slice[i];
        if (b < 0x80) {
            i += 1;
        } else if (i + 1 < slice.len and isValidUtf8_2(b, slice[i + 1])) {
            i += 2;
        } else if (i + 2 < slice.len and isValidUtf8_3(b, slice[i + 1], slice[i + 2])) {
            i += 3;
        } else if (i + 3 < slice.len and isValidUtf8_4(b, slice[i + 1], slice[i + 2], slice[i + 3])) {
            i += 4;
        } else {
            return false;
        }
    }
    return true;
}

/// Lossy RFC 3629 UTF-8 sanitizer matching Rust `String::from_utf8_lossy`
/// maximal-subpart replacement with `U+FFFD` (`0xEF 0xBF 0xBD`).
/// Returns `slice` directly without copying when already valid UTF-8.
fn sanitizeUtf8Lossy(
    allocator: std.mem.Allocator,
    out: *std.ArrayList(u8),
    slice: []const u8,
) ![]const u8 {
    if (isValidUtf8(slice)) return slice;
    out.clearRetainingCapacity();
    const replacement = [_]u8{ 0xEF, 0xBF, 0xBD };
    var i: usize = 0;
    while (i < slice.len) {
        const b = slice[i];
        if (b < 0x80) {
            try out.append(allocator, b);
            i += 1;
        } else if (i + 1 < slice.len and isValidUtf8_2(b, slice[i + 1])) {
            try out.appendSlice(allocator, slice[i .. i + 2]);
            i += 2;
        } else if (i + 2 < slice.len and isValidUtf8_3(b, slice[i + 1], slice[i + 2])) {
            try out.appendSlice(allocator, slice[i .. i + 3]);
            i += 3;
        } else if (i + 3 < slice.len and isValidUtf8_4(b, slice[i + 1], slice[i + 2], slice[i + 3])) {
            try out.appendSlice(allocator, slice[i .. i + 4]);
            i += 4;
        } else {
            // Advance by the maximal subpart of the ill-formed UTF-8 sequence.
            var step: usize = 1;
            if (b >= 0xE0 and b <= 0xEF and i + 1 < slice.len) {
                const b1 = slice[i + 1];
                const b1_ok = if (b == 0xE0)
                    (b1 >= 0xA0 and b1 <= 0xBF)
                else if (b == 0xED)
                    (b1 >= 0x80 and b1 <= 0x9F)
                else
                    isUtf8Cont(b1);
                if (b1_ok) step = 2;
            } else if (b >= 0xF0 and b <= 0xF4 and i + 1 < slice.len) {
                const b1 = slice[i + 1];
                const b1_ok = if (b == 0xF0)
                    (b1 >= 0x90 and b1 <= 0xBF)
                else if (b == 0xF4)
                    (b1 >= 0x80 and b1 <= 0x8F)
                else
                    isUtf8Cont(b1);
                if (b1_ok) {
                    step = if (i + 2 < slice.len and isUtf8Cont(slice[i + 2])) 3 else 2;
                }
            }
            try out.appendSlice(allocator, &replacement);
            i += step;
        }
    }
    return out.items;
}

/// Skip CSI parameter/intermediate bytes up to and including final byte `0x40..0x7E`.
fn skipCsiParams(slice: []const u8, start: usize) usize {
    var i = start;
    while (i < slice.len) : (i += 1) {
        if (slice[i] >= 0x40 and slice[i] <= 0x7E) return i + 1;
    }
    return slice.len;
}

/// Skip an ANSI escape sequence starting immediately after `0x1B`.
fn skipEscape(slice: []const u8, start: usize) usize {
    var i = start;
    if (i >= slice.len) return slice.len;
    const b = slice[i];
    if (b == '[') {
        // CSI: ESC [ ... final byte 0x40..0x7E
        return skipCsiParams(slice, i + 1);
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

/// Write `slice` to stdout with every ANSI escape sequence, stray `0x1B`,
/// UTF-8 C1 control (`U+0080..U+009F`, including C1 CSI `0xC2 0x9B`), and lone
/// raw `0x9B` stripped, while preserving strictly valid RFC 3629 multi-byte
/// UTF-8 sequences (including 2/3/4-byte code points containing `0x9B`
/// continuation bytes such as `Û`, `Λ`, `Л`, `♛`, or `┛`), replacing any
/// remaining non-UTF-8 byte with `U+FFFD`, and ensuring a trailing newline is
/// always emitted.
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
        if (b == 0xC2 and i + 1 < slice.len and slice[i + 1] == 0x9B) {
            // UTF-8 C1 CSI (U+009B)
            i = skipCsiParams(slice, i + 2);
            continue;
        }
        if (b == 0xC2 and i + 1 < slice.len and slice[i + 1] >= 0x80 and slice[i + 1] <= 0x9F) {
            // Other UTF-8 C1 control characters (U+0080..U+009F; U+009B handled above)
            i += 2;
            continue;
        }
        if (i + 1 < slice.len and isValidUtf8_2(b, slice[i + 1])) {
            // Valid 2-byte UTF-8 sequence (forwarded atomically so 0x9B continuation bytes stay intact)
            if (used + 2 > buf.len) {
                if (!writeAll(1, buf[0..used])) return false;
                used = 0;
            }
            buf[used] = slice[i];
            buf[used + 1] = slice[i + 1];
            used += 2;
            last_byte = slice[i + 1];
            wrote_any = true;
            i += 2;
            continue;
        }
        if (i + 2 < slice.len and isValidUtf8_3(b, slice[i + 1], slice[i + 2])) {
            // Strictly valid RFC 3629 3-byte UTF-8 sequence (rejects overlong/surrogate smuggling)
            if (used + 3 > buf.len) {
                if (!writeAll(1, buf[0..used])) return false;
                used = 0;
            }
            buf[used] = slice[i];
            buf[used + 1] = slice[i + 1];
            buf[used + 2] = slice[i + 2];
            used += 3;
            last_byte = slice[i + 2];
            wrote_any = true;
            i += 3;
            continue;
        }
        if (i + 3 < slice.len and isValidUtf8_4(b, slice[i + 1], slice[i + 2], slice[i + 3])) {
            // Strictly valid RFC 3629 4-byte UTF-8 sequence (rejects overlong/above-U+10FFFF smuggling)
            if (used + 4 > buf.len) {
                if (!writeAll(1, buf[0..used])) return false;
                used = 0;
            }
            buf[used] = slice[i];
            buf[used + 1] = slice[i + 1];
            buf[used + 2] = slice[i + 2];
            buf[used + 3] = slice[i + 3];
            used += 4;
            last_byte = slice[i + 3];
            wrote_any = true;
            i += 4;
            continue;
        }
        if (b == 0x9B) {
            // Lone raw 8-bit C1 CSI byte (not a continuation byte of a valid UTF-8 sequence)
            i = skipCsiParams(slice, i + 1);
            continue;
        }
        if (b >= 0x80) {
            // Invalid / non-RFC-3629 UTF-8 byte -> emit U+FFFD so stdout stays valid UTF-8
            if (used + 3 > buf.len) {
                if (!writeAll(1, buf[0..used])) return false;
                used = 0;
            }
            buf[used] = 0xEF;
            buf[used + 1] = 0xBF;
            buf[used + 2] = 0xBD;
            used += 3;
            last_byte = 0xBD;
            wrote_any = true;
            i += 1;
            continue;
        }
        if (used + 1 > buf.len) {
            if (!writeAll(1, buf[0..used])) return false;
            used = 0;
        }
        buf[used] = b;
        used += 1;
        last_byte = b;
        wrote_any = true;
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

fn isQuitLine(line: []const u8) bool {
    const trimmed = std.mem.trim(u8, line, " \t\r");
    return std.mem.eql(u8, trimmed, "quit") or
        std.mem.eql(u8, trimmed, "/quit") or
        std.mem.eql(u8, trimmed, "QUIT");
}

pub fn main() u8 {
    const display_mode = parseDisplayMode() orelse {
        _ = writeAll(2, INVALID_DISPLAY_MSG);
        return 2;
    };

    env = .{ .allocator = std.heap.c_allocator, .roc_io = abi.RocIo.native() };
    roc_host = abi.makeRocHost(&env);

    var model = abi.roc_init(@intFromEnum(display_mode));
    if (!writeView(model)) return 1;

    var line_buf: std.ArrayList(u8) = .empty;
    defer line_buf.deinit(std.heap.c_allocator);
    var utf8_buf: std.ArrayList(u8) = .empty;
    defer utf8_buf.deinit(std.heap.c_allocator);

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
                const safe_line = sanitizeUtf8Lossy(std.heap.c_allocator, &utf8_buf, trimmed) catch {
                    _ = writeAll(2, "roc-stdio: out of memory sanitizing line\n");
                    return 1;
                };
                const s = abi.RocStr.fromSlice(safe_line, &roc_host);
                model = abi.roc_update(model, s);
                if (!writeView(model)) return 1;
            }
            return 0;
        }
        const chunk = read_buf[0..@intCast(got)];
        for (chunk) |ch| {
            if (ch == '\n') {
                const trimmed = stripTrailingCr(line_buf.items);
                const should_quit = isQuitLine(trimmed);
                const safe_line = sanitizeUtf8Lossy(std.heap.c_allocator, &utf8_buf, trimmed) catch {
                    _ = writeAll(2, "roc-stdio: out of memory sanitizing line\n");
                    return 1;
                };
                const s = abi.RocStr.fromSlice(safe_line, &roc_host);
                model = abi.roc_update(model, s);
                line_buf.clearRetainingCapacity();
                utf8_buf.clearRetainingCapacity();
                if (!writeView(model)) return 1;
                if (should_quit) return 0;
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
