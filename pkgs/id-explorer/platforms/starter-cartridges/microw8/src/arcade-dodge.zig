// Original clean-room MicroW8 starter cartridge: Arcade Dodge
// License: MIT OR Apache-2.0 (Developing Today)
// Controls: Left/Right/Up/Down to steer ship, Button A (Z) to activate temporary shield pulse.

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
extern "env" fn circleOutline(cx: i32, cy: i32, r: i32, color: u32) void;
extern "env" fn setPixel(x: i32, y: i32, color: u32) void;

var ship_x: i32 = 160;
var ship_y: i32 = 196;
var score: u32 = 0;
var hits: u32 = 0;
var rock_y: [8]i32 = .{ -20, -60, -110, -155, -200, -40, -90, -140 };
var rock_x: [8]i32 = .{ 30, 72, 118, 162, 204, 248, 286, 140 };
var rock_spd: [8]i32 = .{ 2, 3, 2, 4, 3, 2, 3, 4 };

export fn start() void {
    PALETTE[0] = 0xff1e100a; // deep space navy
    PALETTE[1] = 0xfff8f4e8; // starlight white
    PALETTE[2] = 0xff52d438; // emerald ship
    PALETTE[3] = 0xff3c5cf4; // coral asteroid
    PALETTE[4] = 0xff28c8f8; // gold core
    PALETTE[5] = 0xfff6b832; // cyan shield
    PALETTE[6] = 0xff6a483a; // dim star
}

export fn upd() void {
    const btns = BUTTONS.*;
    if ((btns & BTN_LEFT) != 0 and ship_x > 12) ship_x -= 3;
    if ((btns & BTN_RIGHT) != 0 and ship_x < 308) ship_x += 3;
    if ((btns & BTN_UP) != 0 and ship_y > 40) ship_y -= 3;
    if ((btns & BTN_DOWN) != 0 and ship_y < 224) ship_y += 3;

    const shield_on = (btns & BTN_A) != 0;
    const t = TIME_MS.*;

    cls(0);

    // Background parallax starfield
    var s: i32 = 0;
    while (s < 24) : (s += 1) {
        const sx = @mod(s * 53 + 17, 320);
        const sy = @mod(s * 37 + @as(i32, @intCast((t / 30) & 0x3fff)), 240);
        setPixel(sx, sy, if ((s & 1) == 0) 1 else 6);
    }

    // Update and draw asteroids
    var i: usize = 0;
    while (i < 8) : (i += 1) {
        rock_y[i] += rock_spd[i];
        if (rock_y[i] > 252) {
            rock_y[i] = -14;
            rock_x[i] = @mod(rock_x[i] * 73 + @as(i32, @intCast((t & 0xff))) + 29, 296) + 12;
            score += 1;
        }
        circle(rock_x[i], rock_y[i], 9, 3);
        circle(rock_x[i] - 2, rock_y[i] - 2, 3, 4);

        const dx = ship_x - rock_x[i];
        const dy = ship_y - rock_y[i];
        if (!shield_on and dx * dx + dy * dy < 225) {
            hits += 1;
            rock_y[i] = -24;
        }
    }

    // Draw player starship
    rectangle(@floatFromInt(ship_x - 7), @floatFromInt(ship_y - 2), 14, 7, 2);
    rectangle(@floatFromInt(ship_x - 3), @floatFromInt(ship_y - 8), 6, 8, 1);
    if (shield_on) {
        circleOutline(ship_x, ship_y, 14, 5);
    }

    // HUD score bar (top left) & hit counter pips (top right)
    const bar_w: f32 = @floatFromInt(@min(score * 4, 160));
    rectangle(8, 8, bar_w, 5, 4);
    var h: u32 = 0;
    while (h < @min(hits, 10)) : (h += 1) {
        rectangle(@floatFromInt(304 - @as(i32, @intCast(h)) * 10), 8, 7, 5, 3);
    }
}
