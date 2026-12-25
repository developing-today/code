// Original clean-room WASM-4 interactive fixture: Beacon.
// Exercises PALETTE, DRAW_COLORS, GAMEPAD1, rect, oval, line, hline, vline,
// text, tone, and trace. Licensed MIT (see notices/wasm4.json).

const PALETTE: *[4]u32 = @ptrFromInt(0x04);
const DRAW_COLORS: *u16 = @ptrFromInt(0x14);
const GAMEPAD1: *const u8 = @ptrFromInt(0x16);

const BUTTON_1: u8 = 1;
const BUTTON_LEFT: u8 = 16;
const BUTTON_RIGHT: u8 = 32;
const BUTTON_UP: u8 = 64;
const BUTTON_DOWN: u8 = 128;

extern "env" fn rect(x: i32, y: i32, width: u32, height: u32) void;
extern "env" fn oval(x: i32, y: i32, width: u32, height: u32) void;
extern "env" fn line(x1: i32, y1: i32, x2: i32, y2: i32) void;
extern "env" fn hline(x: i32, y: i32, len: u32) void;
extern "env" fn vline(x: i32, y: i32, len: u32) void;
extern "env" fn text(str: [*:0]const u8, x: i32, y: i32) void;
extern "env" fn tone(frequency: u32, duration: u32, volume: u32, flags: u32) void;
extern "env" fn trace(str: [*:0]const u8) void;

var marker_x: i32 = 40;
var marker_y: i32 = 50;
var frame: u32 = 0;
var prev_pad: u8 = 0;

export fn start() void {
    PALETTE.* = .{ 0x101820, 0x3b82f6, 0xfbbf24, 0xf8fafc };
    trace("beacon:start");
}

export fn update() void {
    const pad = GAMEPAD1.*;
    const pressed = pad & ~prev_pad;
    prev_pad = pad;

    if ((pad & BUTTON_LEFT) != 0 and marker_x > 8) marker_x -= 2;
    if ((pad & BUTTON_RIGHT) != 0 and marker_x < 144) marker_x += 2;
    if ((pad & BUTTON_UP) != 0 and marker_y > 24) marker_y -= 2;
    if ((pad & BUTTON_DOWN) != 0 and marker_y < 144) marker_y += 2;

    if ((pressed & BUTTON_1) != 0) {
        tone(440 | (660 << 16), 8, 60, 0);
        trace("beacon:ping");
    }

    // Horizon / frame guides.
    DRAW_COLORS.* = 0x0002;
    hline(4, 20, 152);
    vline(4, 20, 132);
    line(4, 152, 156, 152);

    // Header text.
    DRAW_COLORS.* = 0x0004;
    text("BEACON", 12, 8);

    // Beacon pulse ring.
    const pulse: u32 = if ((frame & 8) == 0) 14 else 18;
    DRAW_COLORS.* = 0x0021;
    oval(120, 28, pulse, pulse);

    // Player marker box.
    DRAW_COLORS.* = 0x0043;
    rect(marker_x, marker_y, 8, 8);

    frame +%= 1;
}
