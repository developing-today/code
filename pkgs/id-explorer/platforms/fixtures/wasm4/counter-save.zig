// Original clean-room WASM-4 persistence fixture: Counter Save.
// Loads a 32-bit counter via diskr, increments on BUTTON_1 rising edge (or
// BUTTON_2), persists via diskw, and draws a 1bpp 8x8 sprite with blit().
// Licensed MIT (see notices/wasm4.json).

const PALETTE: *[4]u32 = @ptrFromInt(0x04);
const DRAW_COLORS: *u16 = @ptrFromInt(0x14);
const GAMEPAD1: *const u8 = @ptrFromInt(0x16);

const BUTTON_1: u8 = 1;
const BUTTON_2: u8 = 2;
const BLIT_1BPP: u32 = 0;

extern "env" fn rect(x: i32, y: i32, width: u32, height: u32) void;
extern "env" fn blit(sprite: [*]const u8, x: i32, y: i32, width: u32, height: u32, flags: u32) void;
extern "env" fn text(str: [*:0]const u8, x: i32, y: i32) void;
extern "env" fn diskr(dest: [*]u8, size: u32) u32;
extern "env" fn diskw(src: [*]const u8, size: u32) u32;
extern "env" fn trace(str: [*:0]const u8) void;

// Simple 8x8 1bpp diamond sprite (original).
const DIAMOND_SPRITE = [8]u8{
    0b00011000,
    0b00111100,
    0b01111110,
    0b11111111,
    0b11111111,
    0b01111110,
    0b00111100,
    0b00011000,
};

var counter: u32 = 0;
var prev_pad: u8 = 0;
var buf: [4]u8 = .{ 0, 0, 0, 0 };

fn load_counter() void {
    _ = diskr(&buf, 4);
    counter = @as(u32, buf[0]) |
        (@as(u32, buf[1]) << 8) |
        (@as(u32, buf[2]) << 16) |
        (@as(u32, buf[3]) << 24);
}

fn save_counter() void {
    buf[0] = @intCast(counter & 0xff);
    buf[1] = @intCast((counter >> 8) & 0xff);
    buf[2] = @intCast((counter >> 16) & 0xff);
    buf[3] = @intCast((counter >> 24) & 0xff);
    _ = diskw(&buf, 4);
}

export fn start() void {
    PALETTE.* = .{ 0x0b1021, 0x22d3ee, 0xf472b6, 0xe2e8f0 };
    load_counter();
    trace("counter-save:start");
}

export fn update() void {
    const pad = GAMEPAD1.*;
    const pressed = pad & ~prev_pad;
    prev_pad = pad;

    if ((pressed & BUTTON_1) != 0) {
        counter +%= 1;
        save_counter();
    }
    if ((pressed & BUTTON_2) != 0) {
        counter = 0;
        save_counter();
    }

    DRAW_COLORS.* = 0x0004;
    text("SAVE", 12, 12);

    // Visualize counter as width of bar + diamond sprite.
    const bar_w: u32 = 4 + ((counter % 20) * 6);
    DRAW_COLORS.* = 0x0032;
    rect(12, 40, bar_w, 12);

    DRAW_COLORS.* = 0x0040;
    blit(&DIAMOND_SPRITE, 12 + @as(i32, @intCast(counter % 120)), 70, 8, 8, BLIT_1BPP);
}
