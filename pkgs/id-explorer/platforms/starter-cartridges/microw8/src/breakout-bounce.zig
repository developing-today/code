// Original clean-room MicroW8 starter cartridge: Breakout Bounce
// License: MIT OR Apache-2.0 (Developing Today)
// Controls: Left/Right to slide paddle, Button A (Z) to speed up ball.

const BUTTONS: *const u32 = @ptrFromInt(0x00044);
const PALETTE: [*]u32 = @ptrFromInt(0x13000);

const BTN_LEFT: u32 = 1 << 2;
const BTN_RIGHT: u32 = 1 << 3;
const BTN_A: u32 = 1 << 4;

extern "env" fn cls(color: u32) void;
extern "env" fn rectangle(x: f32, y: f32, w: f32, h: f32, color: u32) void;
extern "env" fn circle(cx: i32, cy: i32, r: i32, color: u32) void;

const COLS: usize = 10;
const ROWS: usize = 5;

var bricks: [ROWS * COLS]u8 = .{1} ** (ROWS * COLS);
var paddle_x: i32 = 136;
var ball_x: i32 = 160;
var ball_y: i32 = 160;
var ball_vx: i32 = 2;
var ball_vy: i32 = -2;
var cleared: u32 = 0;

export fn start() void {
    PALETTE[0] = 0xff22140e; // slate background
    PALETTE[1] = 0xfff8fafc; // white ball/paddle
    PALETTE[2] = 0xff4444ef; // row 0 red
    PALETTE[3] = 0xff1673f9; // row 1 orange
    PALETTE[4] = 0xff24bffb; // row 2 amber
    PALETTE[5] = 0xff5ec522; // row 3 green
    PALETTE[6] = 0xfff8bd38; // row 4 cyan
}

fn resetBricks() void {
    var i: usize = 0;
    while (i < ROWS * COLS) : (i += 1) {
        bricks[i] = 1;
    }
}

export fn upd() void {
    const btns = BUTTONS.*;
    if ((btns & BTN_LEFT) != 0 and paddle_x > 8) paddle_x -= 4;
    if ((btns & BTN_RIGHT) != 0 and paddle_x < 264) paddle_x += 4;

    const steps: i32 = if ((btns & BTN_A) != 0) 2 else 1;
    var st: i32 = 0;
    while (st < steps) : (st += 1) {
        ball_x += ball_vx;
        ball_y += ball_vy;

        if (ball_x < 6) {
            ball_x = 6;
            ball_vx = -ball_vx;
        } else if (ball_x > 313) {
            ball_x = 313;
            ball_vx = -ball_vx;
        }
        if (ball_y < 18) {
            ball_y = 18;
            ball_vy = -ball_vy;
        }

        // Paddle bounce
        if (ball_y >= 212 and ball_y <= 220 and ball_x >= paddle_x - 3 and ball_x <= paddle_x + 51 and ball_vy > 0) {
            ball_vy = -ball_vy;
            ball_vx = if (ball_x < paddle_x + 16) -3 else if (ball_x > paddle_x + 32) 3 else if (ball_vx < 0) -2 else 2;
        }

        // Respawn if missed
        if (ball_y > 236) {
            ball_x = paddle_x + 24;
            ball_y = 180;
            ball_vy = -2;
        }

        // Brick collision
        var r: usize = 0;
        var remaining: u32 = 0;
        while (r < ROWS) : (r += 1) {
            var c: usize = 0;
            while (c < COLS) : (c += 1) {
                const idx = r * COLS + c;
                if (bricks[idx] == 0) continue;
                remaining += 1;
                const bx: i32 = @as(i32, @intCast(c)) * 30 + 12;
                const by: i32 = @as(i32, @intCast(r)) * 14 + 32;
                if (ball_x + 4 >= bx and ball_x - 4 <= bx + 26 and ball_y + 4 >= by and ball_y - 4 <= by + 10) {
                    bricks[idx] = 0;
                    ball_vy = -ball_vy;
                    cleared += 1;
                }
            }
        }
        if (remaining == 0) resetBricks();
    }

    cls(0);
    var r: usize = 0;
    while (r < ROWS) : (r += 1) {
        var c: usize = 0;
        while (c < COLS) : (c += 1) {
            if (bricks[r * COLS + c] != 0) {
                const bx: f32 = @floatFromInt(@as(i32, @intCast(c)) * 30 + 12);
                const by: f32 = @floatFromInt(@as(i32, @intCast(r)) * 14 + 32);
                rectangle(bx, by, 26, 10, @as(u32, @intCast(2 + r)));
            }
        }
    }

    rectangle(@floatFromInt(paddle_x), 216, 48, 8, 1);
    circle(ball_x, ball_y, 4, 4);
    rectangle(8, 6, @floatFromInt(@min(cleared * 5, 240)), 5, 6);
}
