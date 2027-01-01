// Original clean-room MicroW8 starter cartridge: Starfield Shooter
// License: MIT OR Apache-2.0 (Developing Today)
// Controls: Up/Down/Left/Right to pilot starfighter, Button A (Z) to fire plasma bolt.

const TIME_MS: *const u32 = @ptrFromInt(0x00040);
const BUTTONS: *const u32 = @ptrFromInt(0x00044);
const PALETTE: [*]u32 = @ptrFromInt(0x13000);

const BTN_UP: u32 = 1 << 0;
const BTN_DOWN: u32 = 1 << 1;
const BTN_LEFT: u32 = 1 << 2;
const BTN_RIGHT: u32 = 1 << 3;
const BTN_A: u32 = 1 << 4;

extern "env" fn cls(color: u32) void;
extern "env" fn rectangle(x: f32, y: f32, w: f32, h: f32, color: u32) void;
extern "env" fn circle(cx: i32, cy: i32, r: i32, color: u32) void;
extern "env" fn setPixel(x: i32, y: i32, color: u32) void;

var px: i32 = 42;
var py: i32 = 120;
var bolt_active: bool = false;
var bolt_x: i32 = 0;
var bolt_y: i32 = 0;
var drone_x: [5]i32 = .{ 290, 240, 310, 260, 210 };
var drone_y: [5]i32 = .{ 44, 92, 140, 184, 68 };
var kills: u32 = 0;

export fn start() void {
    PALETTE[0] = 0xff160c08; // deep cosmos
    PALETTE[1] = 0xfff8f8ff; // bright star
    PALETTE[2] = 0xfff8b830; // cyan fighter
    PALETTE[3] = 0xff28e8ff; // laser bolt
    PALETTE[4] = 0xff623cf0; // crimson drone
    PALETTE[5] = 0xff52d836; // score green
}

export fn upd() void {
    const btns = BUTTONS.*;
    if ((btns & BTN_UP) != 0 and py > 18) py -= 3;
    if ((btns & BTN_DOWN) != 0 and py < 222) py += 3;
    if ((btns & BTN_LEFT) != 0 and px > 14) px -= 3;
    if ((btns & BTN_RIGHT) != 0 and px < 160) px += 3;
    if ((btns & BTN_A) != 0 and !bolt_active) {
        bolt_active = true;
        bolt_x = px + 14;
        bolt_y = py;
    }

    cls(0);
    const t = TIME_MS.*;

    // Horizontal scrolling starfield
    var s: i32 = 0;
    while (s < 30) : (s += 1) {
        const speed: i32 = if ((s & 1) == 0) 2 else 1;
        const raw_x = s * 41 - @as(i32, @intCast((t / 25) & 0x3fff)) * speed;
        const sx = @mod(raw_x, 320);
        const sy = @mod(s * 29 + 11, 240);
        setPixel(sx, sy, 1);
    }

    // Update plasma bolt
    if (bolt_active) {
        bolt_x += 7;
        if (bolt_x > 320) {
            bolt_active = false;
        } else {
            rectangle(@floatFromInt(bolt_x), @floatFromInt(bolt_y - 1), 10, 3, 3);
        }
    }

    // Update & render enemy drones
    var i: usize = 0;
    while (i < 5) : (i += 1) {
        drone_x[i] -= 2;
        if (drone_x[i] < -12) {
            drone_x[i] = 328;
            drone_y[i] = @mod(drone_y[i] + 53, 196) + 22;
        }
        if (bolt_active and bolt_x + 10 >= drone_x[i] - 8 and bolt_x <= drone_x[i] + 8 and bolt_y >= drone_y[i] - 10 and bolt_y <= drone_y[i] + 10) {
            bolt_active = false;
            kills += 1;
            drone_x[i] = 332;
            drone_y[i] = @mod(drone_y[i] + 71, 196) + 22;
        }
        circle(drone_x[i], drone_y[i], 8, 4);
        circle(drone_x[i] - 2, drone_y[i], 3, 3);
    }

    // Draw player fighter
    rectangle(@floatFromInt(px - 10), @floatFromInt(py - 5), 20, 10, 2);
    rectangle(@floatFromInt(px + 6), @floatFromInt(py - 2), 8, 4, 1);

    // Kills HUD bar
    rectangle(8, 8, @floatFromInt(@min(kills * 12, 220)), 5, 5);
}
