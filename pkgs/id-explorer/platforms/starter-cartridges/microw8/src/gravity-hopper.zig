// Original clean-room MicroW8 starter cartridge: Gravity Hopper
// License: MIT OR Apache-2.0 (Developing Today)
// Controls: Left/Right to run, Up or Button A (Z) to jump between scrolling platforms.

const TIME_MS: *const u32 = @ptrFromInt(0x00040);
const BUTTONS: *const u32 = @ptrFromInt(0x00044);
const PALETTE: [*]u32 = @ptrFromInt(0x13000);

const BTN_UP: u32 = 1 << 0;
const BTN_LEFT: u32 = 1 << 2;
const BTN_RIGHT: u32 = 1 << 3;
const BTN_A: u32 = 1 << 4;

extern "env" fn cls(color: u32) void;
extern "env" fn rectangle(x: f32, y: f32, w: f32, h: f32, color: u32) void;
extern "env" fn circle(cx: i32, cy: i32, r: i32, color: u32) void;
extern "env" fn hline(x0: i32, x1: i32, y: i32, color: u32) void;

var hx: i32 = 70;
var hy: i32 = 180;
var hvy: i32 = 0;
var on_ground: bool = false;
var jumps: u32 = 0;

const PLAT_Y: [4]i32 = .{ 196, 158, 120, 166 };
const PLAT_W: [4]i32 = .{ 76, 68, 64, 72 };
const PLAT_PHASE: [4]i32 = .{ 0, 95, 190, 275 };

export fn start() void {
    PALETTE[0] = 0xff301c12; // twilight sky
    PALETTE[1] = 0xff463224; // distant ridge
    PALETTE[2] = 0xff52c844; // emerald platform
    PALETTE[3] = 0xff24c4fc; // golden hopper
    PALETTE[4] = 0xfff8fafc; // eye / cloud
    PALETTE[5] = 0xff4458ef; // hazard lava
}

export fn upd() void {
    const btns = BUTTONS.*;
    if ((btns & BTN_LEFT) != 0 and hx > 10) hx -= 3;
    if ((btns & BTN_RIGHT) != 0 and hx < 310) hx += 3;
    if (((btns & BTN_UP) != 0 or (btns & BTN_A) != 0) and on_ground) {
        hvy = -9;
        on_ground = false;
        jumps += 1;
    }

    hvy += 1;
    if (hvy > 7) hvy = 7;
    const prev_y = hy;
    hy += hvy;
    on_ground = false;

    const scroll: i32 = @as(i32, @intCast((TIME_MS.* / 18) & 0x7fff));

    // Check landing on scrolling ledges
    var i: usize = 0;
    while (i < 4) : (i += 1) {
        const px = @mod(PLAT_PHASE[i] - scroll, 360) - 40;
        if (hvy >= 0 and hx >= px - 6 and hx <= px + PLAT_W[i] + 6 and prev_y + 10 <= PLAT_Y[i] + 4 and hy + 10 >= PLAT_Y[i]) {
            hy = PLAT_Y[i] - 10;
            hvy = 0;
            on_ground = true;
        }
    }

    // Floor safety bounce
    if (hy > 218) {
        hy = 218;
        hvy = 0;
        on_ground = true;
    }

    cls(0);
    rectangle(0, 175, 320, 65, 1);
    hline(0, 319, 229, 5);

    // Draw clouds
    circle(@mod(80 - @divTrunc(scroll, 3), 340) - 10, 40, 12, 4);
    circle(@mod(220 - @divTrunc(scroll, 4), 340) - 10, 56, 10, 4);

    // Draw moving platforms
    i = 0;
    while (i < 4) : (i += 1) {
        const px = @mod(PLAT_PHASE[i] - scroll, 360) - 40;
        rectangle(@floatFromInt(px), @floatFromInt(PLAT_Y[i]), @floatFromInt(PLAT_W[i]), 8, 2);
    }

    // Draw hopper character
    rectangle(@floatFromInt(hx - 7), @floatFromInt(hy - 8), 14, 18, 3);
    rectangle(@floatFromInt(hx + 1), @floatFromInt(hy - 5), 4, 4, 4);

    // Jump counter bar
    rectangle(8, 8, @floatFromInt(@min(jumps * 10, 200)), 5, 3);
}
