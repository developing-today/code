// Original clean-room MicroW8 starter cartridge: Pong Duel
// License: MIT OR Apache-2.0 (Developing Today)
// Controls: Up/Down to move left paddle, Button A (Z) for serve boost.

const BUTTONS: *const u32 = @ptrFromInt(0x00044);
const PALETTE: [*]u32 = @ptrFromInt(0x13000);

const BTN_UP: u32 = 1 << 0;
const BTN_DOWN: u32 = 1 << 1;
const BTN_A: u32 = 1 << 4;

extern "env" fn cls(color: u32) void;
extern "env" fn rectangle(x: f32, y: f32, w: f32, h: f32, color: u32) void;
extern "env" fn circle(cx: i32, cy: i32, r: i32, color: u32) void;

var left_y: i32 = 96;
var right_y: i32 = 96;
var bx: i32 = 160;
var by: i32 = 120;
var bvx: i32 = 3;
var bvy: i32 = 2;
var left_score: u32 = 0;
var right_score: u32 = 0;

export fn start() void {
    PALETTE[0] = 0xff1e160d; // court navy
    PALETTE[1] = 0xfff8fafc; // court white
    PALETTE[2] = 0xff62d430; // player emerald
    PALETTE[3] = 0xff5258f0; // ai crimson
    PALETTE[4] = 0xff28c8f8; // amber ball
    PALETTE[5] = 0xff463628; // center divider
}

export fn upd() void {
    const btns = BUTTONS.*;
    const spd: i32 = if ((btns & BTN_A) != 0) 5 else 4;
    if ((btns & BTN_UP) != 0 and left_y > 12) left_y -= spd;
    if ((btns & BTN_DOWN) != 0 and left_y < 184) left_y += spd;

    // Simple AI opponent tracks ball with bounded velocity
    const target_y = by - 22;
    if (right_y < target_y and right_y < 184) right_y += 2;
    if (right_y > target_y and right_y > 12) right_y -= 2;

    bx += bvx;
    by += bvy;
    if (by < 14) {
        by = 14;
        bvy = -bvy;
    } else if (by > 226) {
        by = 226;
        bvy = -bvy;
    }

    // Left paddle collision
    if (bx <= 24 and bx >= 14 and by >= left_y - 4 and by <= left_y + 48 and bvx < 0) {
        bvx = -bvx;
        bvy = if (by < left_y + 15) -3 else if (by > left_y + 29) 3 else bvy;
    }
    // Right paddle collision
    if (bx >= 296 and bx <= 306 and by >= right_y - 4 and by <= right_y + 48 and bvx > 0) {
        bvx = -bvx;
        bvy = if (by < right_y + 15) -3 else if (by > right_y + 29) 3 else bvy;
    }

    // Score reset
    if (bx < 4) {
        right_score += 1;
        bx = 160;
        by = 120;
        bvx = 3;
    } else if (bx > 316) {
        left_score += 1;
        bx = 160;
        by = 120;
        bvx = -3;
    }

    cls(0);
    // Dashed center line
    var cy: i32 = 12;
    while (cy < 228) : (cy += 16) {
        rectangle(158, @floatFromInt(cy), 4, 8, 5);
    }
    rectangle(0, 6, 320, 3, 1);
    rectangle(0, 231, 320, 3, 1);

    rectangle(14, @floatFromInt(left_y), 8, 44, 2);
    rectangle(298, @floatFromInt(right_y), 8, 44, 3);
    circle(bx, by, 5, 4);

    // Scoreboard pips
    var i: u32 = 0;
    while (i < @min(left_score, 8)) : (i += 1) {
        rectangle(@floatFromInt(138 - @as(i32, @intCast(i)) * 10), 16, 6, 6, 2);
    }
    i = 0;
    while (i < @min(right_score, 8)) : (i += 1) {
        rectangle(@floatFromInt(176 + @as(i32, @intCast(i)) * 10), 16, 6, 6, 3);
    }
}
