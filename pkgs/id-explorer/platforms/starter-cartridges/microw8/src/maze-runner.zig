// Original clean-room MicroW8 starter cartridge: Maze Runner
// License: MIT OR Apache-2.0 (Developing Today)
// Controls: Up/Down/Left/Right to navigate maze and collect glowing orbs.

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

const MW: usize = 16;
const MH: usize = 12;
const CELL: i32 = 20;

const MAZE: [MH][MW]u8 = .{
    .{ 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1 },
    .{ 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 2, 1 },
    .{ 1, 0, 1, 0, 1, 0, 1, 1, 1, 0, 1, 0, 1, 1, 0, 1 },
    .{ 1, 0, 1, 0, 0, 0, 0, 2, 1, 0, 0, 0, 0, 1, 0, 1 },
    .{ 1, 0, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 0, 1, 0, 1 },
    .{ 1, 0, 0, 2, 0, 0, 1, 0, 0, 0, 2, 1, 0, 0, 0, 1 },
    .{ 1, 1, 1, 0, 1, 0, 1, 1, 1, 0, 1, 1, 1, 1, 0, 1 },
    .{ 1, 2, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 1 },
    .{ 1, 0, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 0, 1, 0, 1 },
    .{ 1, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 1 },
    .{ 1, 0, 1, 1, 0, 1, 1, 1, 1, 1, 0, 1, 1, 0, 3, 1 },
    .{ 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1 },
};

var orbs: [MH * MW]u8 = undefined;
var initialized: bool = false;
var px: i32 = 30;
var py: i32 = 30;
var collected: u32 = 0;

fn isWall(wx: i32, wy: i32) bool {
    if (wx < 0 or wy < 0 or wx >= 320 or wy >= 240) return true;
    const cx: usize = @intCast(@divTrunc(wx, CELL));
    const cy: usize = @intCast(@divTrunc(wy, CELL));
    return MAZE[cy][cx] == 1;
}

export fn start() void {
    PALETTE[0] = 0xff1c1410; // dungeon floor
    PALETTE[1] = 0xff6e5442; // stone wall
    PALETTE[2] = 0xff28d0ff; // golden orb
    PALETTE[3] = 0xfff070c0; // portal magenta
    PALETTE[4] = 0xff58e044; // runner emerald
    PALETTE[5] = 0xfff8fafc; // highlight
    var y: usize = 0;
    while (y < MH) : (y += 1) {
        var x: usize = 0;
        while (x < MW) : (x += 1) {
            orbs[y * MW + x] = if (MAZE[y][x] == 2) 1 else 0;
        }
    }
    initialized = true;
}

export fn upd() void {
    if (!initialized) start();
    const btns = BUTTONS.*;
    var nx = px;
    var ny = py;
    if ((btns & BTN_LEFT) != 0) nx -= 2;
    if ((btns & BTN_RIGHT) != 0) nx += 2;
    if (!isWall(nx - 5, py - 5) and !isWall(nx + 5, py - 5) and !isWall(nx - 5, py + 5) and !isWall(nx + 5, py + 5)) {
        px = nx;
    }
    if ((btns & BTN_UP) != 0) ny -= 2;
    if ((btns & BTN_DOWN) != 0) ny += 2;
    if (!isWall(px - 5, ny - 5) and !isWall(px + 5, ny - 5) and !isWall(px - 5, ny + 5) and !isWall(px + 5, ny + 5)) {
        py = ny;
    }

    const cx: usize = @intCast(@divTrunc(px, CELL));
    const cy: usize = @intCast(@divTrunc(py, CELL));
    if (orbs[cy * MW + cx] != 0) {
        orbs[cy * MW + cx] = 0;
        collected += 1;
    }

    cls(0);
    const t = TIME_MS.*;
    const pulse: i32 = if (((t / 250) & 1) == 0) 6 else 8;

    var y: usize = 0;
    while (y < MH) : (y += 1) {
        var x: usize = 0;
        while (x < MW) : (x += 1) {
            const gx: i32 = @as(i32, @intCast(x)) * CELL;
            const gy: i32 = @as(i32, @intCast(y)) * CELL;
            if (MAZE[y][x] == 1) {
                rectangle(@floatFromInt(gx + 1), @floatFromInt(gy + 1), 18, 18, 1);
            } else if (MAZE[y][x] == 3) {
                circle(gx + 10, gy + 10, pulse, 3);
            } else if (orbs[y * MW + x] != 0) {
                circle(gx + 10, gy + 10, 4, 2);
            }
        }
    }

    circle(px, py, 6, 4);
    rectangle(6, 4, @floatFromInt(@min(collected * 24, 160)), 4, 5);
}
