// Original clean-room MicroW8 starter cartridge: Rhythm Pulse
// License: MIT OR Apache-2.0 (Developing Today)
// Controls: Left/Down/Up/Right correspond to lanes 0..3; press as beat notes cross the ring line.

const TIME_MS: *const u32 = @ptrFromInt(0x00040);
const BUTTONS: *const u32 = @ptrFromInt(0x00044);
const PALETTE: [*]u32 = @ptrFromInt(0x13000);

const BTN_UP: u32 = 1 << 0;
const BTN_DOWN: u32 = 1 << 1;
const BTN_LEFT: u32 = 1 << 2;
const BTN_RIGHT: u32 = 1 << 3;

extern "env" fn cls(color: u32) void;
extern "env" fn rectangle(x: f32, y: f32, w: f32, h: f32, color: u32) void;
extern "env" fn circle(cx: i32, cy: i32, r: i32, color: u32) void;
extern "env" fn circleOutline(cx: i32, cy: i32, r: i32, color: u32) void;
extern "env" fn hline(x0: i32, x1: i32, y: i32, color: u32) void;

var combo: u32 = 0;
var last_btns: u32 = 0;

const LANE_X: [4]i32 = .{ 76, 132, 188, 244 };
const LANE_BTN: [4]u32 = .{ BTN_LEFT, BTN_DOWN, BTN_UP, BTN_RIGHT };
const NOTE_LANES: [8]usize = .{ 0, 1, 2, 3, 2, 1, 0, 3 };

export fn start() void {
    PALETTE[0] = 0xff1e0e1c; // studio indigo
    PALETTE[1] = 0xff362238; // highway track
    PALETTE[2] = 0xfff8b830; // lane 0 cyan
    PALETTE[3] = 0xff62d83c; // lane 1 lime
    PALETTE[4] = 0xff28c8ff; // lane 2 gold
    PALETTE[5] = 0xffb848f8; // lane 3 magenta
    PALETTE[6] = 0xfff8fafc; // hit flash white
}

export fn upd() void {
    const t = TIME_MS.*;
    const btns = BUTTONS.*;
    const pressed = btns & ~last_btns;
    last_btns = btns;

    cls(0);
    rectangle(48, 0, 224, 240, 1);
    hline(48, 272, 196, 6);

    // Draw lane guides and target rings
    var lane: usize = 0;
    while (lane < 4) : (lane += 1) {
        const active = (btns & LANE_BTN[lane]) != 0;
        circleOutline(LANE_X[lane], 196, 14, if (active) 6 else @as(u32, @intCast(2 + lane)));
        if (active) {
            circle(LANE_X[lane], 196, 9, @as(u32, @intCast(2 + lane)));
        }
    }

    // Draw scrolling beat notes synchronized to TIME_MS
    var n: usize = 0;
    while (n < 8) : (n += 1) {
        const phase = @mod(@as(i32, @intCast((t / 8) & 0x7fff)) + @as(i32, @intCast(n)) * 34, 272) - 16;
        const ln = NOTE_LANES[n];
        if (phase >= -10 and phase <= 250) {
            circle(LANE_X[ln], phase, 10, @as(u32, @intCast(2 + ln)));
            circle(LANE_X[ln], phase, 4, 6);
            if ((pressed & LANE_BTN[ln]) != 0 and phase >= 180 and phase <= 212) {
                combo += 1;
            }
        }
    }

    // Combo meter bar across top
    rectangle(54, 10, @floatFromInt(@min(combo * 14, 212)), 6, 4);
}
