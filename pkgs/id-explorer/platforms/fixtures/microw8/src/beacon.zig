// Original clean-room MicroW8 interactive fixture: Beacon.
// Exercises 320x240 8bpp framebuffer @ 0x00078, custom palette @ 0x13000,
// deterministic TIME_MS @ 0x40, BUTTONS @ 0x44, MOUSE_X/Y @ 0x48/0x4a,
// and safe allowlisted env graphics helpers. Licensed MIT.

const TIME_MS: *const u32 = @ptrFromInt(0x00040);
const BUTTONS: *const u32 = @ptrFromInt(0x00044);
const MOUSE_X: *const i16 = @ptrFromInt(0x00048);
const MOUSE_Y: *const i16 = @ptrFromInt(0x0004a);
const PALETTE: [*]u32 = @ptrFromInt(0x13000);

const BTN_UP: u32 = 1 << 0;
const BTN_DOWN: u32 = 1 << 1;
const BTN_LEFT: u32 = 1 << 2;
const BTN_RIGHT: u32 = 1 << 3;
const BTN_A: u32 = 1 << 4;

extern "env" fn cls(color: u32) void;
extern "env" fn rectangle(x: f32, y: f32, w: f32, h: f32, color: u32) void;
extern "env" fn circle(cx: i32, cy: i32, r: i32, color: u32) void;
extern "env" fn hline(x0: i32, x1: i32, y: i32, color: u32) void;
extern "env" fn setPixel(x: i32, y: i32, color: u32) void;

var marker_x: i32 = 120;
var marker_y: i32 = 100;

export fn start() void {
    // Little-endian RGBA: 0xAABBGGRR
    PALETTE[0] = 0xff2a170f; // dark slate background (#0f172a)
    PALETTE[1] = 0xfffcfae2; // bright foreground (#e2fafc)
    PALETTE[2] = 0xff0b9ef5; // amber beacon (#f59e0b)
    PALETTE[3] = 0xfff8bd38; // sky blue horizon (#38bdf8)
    PALETTE[4] = 0xff5ec522; // emerald cursor (#22c55e)
}

export fn upd() void {
    const btns = BUTTONS.*;
    if ((btns & BTN_LEFT) != 0 and marker_x > 8) marker_x -= 4;
    if ((btns & BTN_RIGHT) != 0 and marker_x < 304) marker_x += 4;
    if ((btns & BTN_UP) != 0 and marker_y > 8) marker_y -= 4;
    if ((btns & BTN_DOWN) != 0 and marker_y < 224) marker_y += 4;

    cls(0);
    hline(0, 319, 180, 3);

    // Deterministic pulse driven by TIME_MS.
    const t = TIME_MS.*;
    const radius: i32 = if ((btns & BTN_A) != 0) 18 else if (((t / 200) & 1) == 0) 12 else 14;
    circle(marker_x, marker_y, radius, 2);
    rectangle(@floatFromInt(marker_x - 3), @floatFromInt(marker_y - 3), 6, 6, 1);

    // Plot mouse pixel if inside screen.
    const mx: i32 = MOUSE_X.*;
    const my: i32 = MOUSE_Y.*;
    if (mx >= 0 and mx < 320 and my >= 0 and my < 240) {
        setPixel(mx, my, 4);
    }
}
