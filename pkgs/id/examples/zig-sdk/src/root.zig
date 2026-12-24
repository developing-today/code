//! The Zig guest SDK for `id` worlds (#12596) targeting the Plaza ABI
//! v1 wire contract (`../roc-world/ABI.md`: `screen/1` views, JSON
//! records/snapshots, and capability `wants` sessions).
//!
//! Guest programs import the helpers they need; the SDK compiles for
//! both the host (tests) and `wasm32-freestanding` (guests). See
//! `README.md` for the parity map against the Roc libraries.

const std = @import("std");

pub const json = @import("json.zig");
pub const grid = @import("grid.zig");
pub const screen = @import("screen.zig");
pub const cap = @import("cap.zig");

test {
    std.testing.refAllDecls(@This());
}
