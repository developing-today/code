// Original clean-room MicroW8 starter cartridge: Tunnel Racer
// License: MIT OR Apache-2.0 (Developing Today)
// Controls: Left/Right to steer lane, Button A (Z) for turbo boost.

const TIME_MS: *const u32 = @ptrFromInt(0x00040);
const BUTTONS: *const u32 = @ptrFromInt(0x00044);
const PALETTE: [*]u32 = @ptrFromInt(0x13000);

const BTN_LEFT: u32 = 1 << 2;
const BTN_RIGHT: u32 = 1 << 3;
const BTN_A: u32 = 1 << 4;

extern "env" fn cls(color: u32) void;
extern "env" fn hline(x0: i32, x1: i32, y: i32, color: u32) void;
extern "env" fn rectangle(x: f32, y: f32, w: f32, h: f32, color: u32) void;
extern "env" fn circle(cx: i32, cy: i32, r: i32, color: u32) void;

var car_offset: i32 = 0;
var distance: u32 = 0;

export fn start() void {
    PALETTE[0] = 0xff28101c; // dusk sky
    PALETTE[1] = 0xff421832; // horizon glow
    PALETTE[2] = 0xff36302a; // dark asphalt
    PALETTE[3] = 0xff4a443e; // light asphalt
    PALETTE[4] = 0xff3052f4; // red curb
    PALETTE[5] = 0xfff8f6f0; // white curb / stripe
    PALETTE[6] = 0xff28d0ff; // sunset sun / turbo
    PALETTE[7] = 0xfff49c24; // neon cyan car
}

export fn upd() void {
    const btns = BUTTONS.*;
    if ((btns & BTN_LEFT) != 0 and car_offset > -72) car_offset -= 3;
    if ((btns & BTN_RIGHT) != 0 and car_offset < 72) car_offset += 3;
    const boost: u32 = if ((btns & BTN_A) != 0) 3 else 1;
    distance += boost;

    cls(0);
    rectangle(0, 56, 320, 44, 1);
    circle(160 - @divTrunc(car_offset, 4), 76, 22, 6);

    const t = TIME_MS.*;
    const curve: i32 = @mod(@as(i32, @intCast((t / 80) & 0x7fff)), 80) - 40;

    // Perspective road scanlines from y=100..239
    var y: i32 = 100;
    while (y < 240) : (y += 1) {
        const dy = y - 99;
        const half_w = 18 + @divTrunc(dy * 125, 140);
        const shift = @divTrunc(curve * (140 - dy), 140) - @divTrunc(car_offset * dy, 140);
        const cx = 160 + shift;
        const stripe = ((@as(u32, @intCast(dy)) + distance * 2) >> 3) & 1;

        hline(0, cx - half_w - 6, y, if (stripe == 0) 0 else 1);
        hline(cx + half_w + 6, 319, y, if (stripe == 0) 0 else 1);
        hline(cx - half_w - 6, cx - half_w, y, if (stripe == 0) 4 else 5);
        hline(cx + half_w, cx + half_w + 6, y, if (stripe == 0) 4 else 5);
        hline(cx - half_w, cx + half_w, y, if (stripe == 0) 2 else 3);
        if (stripe == 0) {
            hline(cx - 2, cx + 2, y, 5);
        }
    }

    // Player racer chassis at bottom center
    rectangle(142, 198, 36, 18, 7);
    rectangle(148, 192, 24, 8, 5);
    if (boost > 1) {
        rectangle(146, 216, 8, 6, 6);
        rectangle(166, 216, 8, 6, 6);
    }

    // Distance progress bar
    const prog: f32 = @floatFromInt(@min((distance / 4) & 0xff, 200));
    rectangle(10, 10, prog, 5, 6);
}
