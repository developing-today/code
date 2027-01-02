import lib.RocNum
import lib.RocText
import lib.Line
import live.Seed
import sim.SimSnapshot
import graph.RunGraph
import lib.RocList
import primitives.Cohort

## Rogue FOV Dungeon (#26009): pure turn-based 5-floor roguelike with seeded
## rooms & spanning-tree corridors, integer symmetric shadowcast FOV (radius 5),
## explored fog memory, 5 initiative-ordered monster archetypes, items, shrines,
## traps, XP level-up, permadeath scoring, and compact verified RFD1 snapshots.

Room : { x : U64, y : U64, w : U64, h : U64, cx : U64, cy : U64 }

## kind: 0=Rat(r), 1=Goblin(g), 2=Skeleton Archer(a), 3=Mimic(m), 4=Depth Warden(W)
Monster : {
    id : U64,
    kind : U64,
    init_rank : U64,
    x : U64,
    y : U64,
    hp : U64,
    max_hp : U64,
    atk : U64,
    def : U64,
    gold : U64,
    xp : U64,
    revealed : Bool,
}

## kind: 0=Gold($), 1=Potion(!), 2=Scroll(?), 3=AtkShrine(+), 4=DefShrine(+), 5=Trap(^)
Pickup : { x : U64, y : U64, kind : U64, value : U64, revealed : Bool }

Model : {
    seed : U64,
    difficulty : U64,
    floor : U64,
    depth : U64,
    ticks : U64,
    seq : U64,
    rng : Seed.State,
    tiles : List(U8),
    visible : List(U8),
    explored : List(U8),
    rooms : List(Room),
    px : U64,
    py : U64,
    stairs_x : U64,
    stairs_y : U64,
    hp : U64,
    max_hp : U64,
    atk : U64,
    def : U64,
    xp : U64,
    level : U64,
    gold : U64,
    potions : U64,
    scrolls : U64,
    kills : U64,
    monsters : List(Monster),
    pickups : List(Pickup),
    phase : Str,
    milestone : Bool,
    notice : Str,
    hints_used : U64,
    tape : List(U8),
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

# --- constants -------------------------------------------------------------

map_w : U64
map_w = 24

map_h : U64
map_h = 14

map_cells : U64
map_cells = 336

max_floors : U64
max_floors = 5

fov_radius : U64
fov_radius = 5

## Tape budget across depths; 1900 + RFD1 header stays under the 2047-byte
## restore limit. Old snapshots (tape <= 1200) replay byte-identically.
max_tape : U64
max_tape = 1900

## Hint budget: capped, and each hint banks score debt that reset/new/
## difficulty changes cannot refund (carried in the model + snapshot suffix).
hint_cap : U64
hint_cap = 8

hint_cost : U64
hint_cost = 25

tile_wall : U8
tile_wall = 0

tile_floor : U8
tile_floor = 1

tile_stairs : U8
tile_stairs = 2

tile_amulet : U8
tile_amulet = 3

# --- basic helpers ---------------------------------------------------------

cell_idx : U64, U64 -> U64
cell_idx = |x, y| y * map_w + x

tile_at : List(U8), U64, U64 -> U8
tile_at = |tiles, x, y|
    if x >= map_w or y >= map_h { tile_wall } else { List.get(tiles, cell_idx(x, y)) ?? tile_wall }

set_u8 : List(U8), U64, U8 -> List(U8)
set_u8 = |xs, idx, v| List.set(xs, idx, v) ?? xs

manhattan : U64, U64, U64, U64 -> U64
manhattan = |x1, y1, x2, y2| RocNum.abs_diff(x1, x2) + RocNum.abs_diff(y1, y2)

is_walkable : U8 -> Bool
is_walkable = |t| t != tile_wall

draw_range : Seed.State, U64 -> { seed : Seed.State, value : U64 }
draw_range = |st, bound| match Seed.bounded(st, bound) {
    Ok(res) => res
    Err(_) => { seed: st, value: 0 }
}

# --- procedural dungeon generator ------------------------------------------

rooms_overlap : Room, Room -> Bool
rooms_overlap = |a, b|
    a.x <= b.x + b.w and a.x + a.w >= b.x and a.y <= b.y + b.h and a.y + a.h >= b.y

make_room : U64, U64, U64, U64 -> Room
make_room = |x, y, w, h| { x, y, w, h, cx: x + w / 2, cy: y + h / 2 }

fallback_rooms : List(Room)
fallback_rooms = [
    make_room(2, 2, 4, 3),
    make_room(10, 2, 4, 3),
    make_room(17, 2, 4, 3),
    make_room(3, 8, 4, 3),
    make_room(11, 8, 4, 3),
    make_room(17, 8, 4, 3),
]

generate_rooms : Seed.State -> { seed : Seed.State, rooms : List(Room) }
generate_rooms = |rng0| {
    t_draw = draw_range(rng0, 3)
    target = 4 + t_draw.value
    placed = List.fold(RocList.indices(36), { seed: t_draw.seed, rooms: [] }, |acc, _attempt| {
        if List.len(acc.rooms) >= target {
            acc
        } else {
            wd = draw_range(acc.seed, 4)
            hd = draw_range(wd.seed, 2)
            w = 3 + wd.value
            h = 3 + hd.value
            xd = draw_range(hd.seed, map_w - w - 2)
            yd = draw_range(xd.seed, map_h - h - 2)
            cand = make_room(1 + xd.value, 1 + yd.value, w, h)
            if List.any(acc.rooms, |r| rooms_overlap(r, cand)) {
                { seed: yd.seed, rooms: acc.rooms }
            } else {
                { seed: yd.seed, rooms: List.append(acc.rooms, cand) }
            }
        }
    })
    ensured = List.fold(fallback_rooms, placed.rooms, |acc, fb| {
        if List.len(acc) >= 4 {
            acc
        } else if List.any(acc, |r| rooms_overlap(r, fb)) {
            acc
        } else {
            List.append(acc, fb)
        }
    })
    { seed: placed.seed, rooms: ensured }
}

carve_rect : List(U8), Room -> List(U8)
carve_rect = |tiles, room|
    List.fold(RocList.indices(room.h), tiles, |acc_y, dy|
        List.fold(RocList.indices(room.w), acc_y, |acc_x, dx|
            set_u8(acc_x, cell_idx(room.x + dx, room.y + dy), tile_floor),
        ),
    )

carve_h : List(U8), U64, U64, U64 -> List(U8)
carve_h = |tiles, x1, x2, y| {
    lo = if x1 < x2 { x1 } else { x2 }
    hi = if x1 < x2 { x2 } else { x1 }
    List.fold(RocList.indices(hi - lo + 1), tiles, |acc, d| set_u8(acc, cell_idx(lo + d, y), tile_floor))
}

carve_v : List(U8), U64, U64, U64 -> List(U8)
carve_v = |tiles, y1, y2, x| {
    lo = if y1 < y2 { y1 } else { y2 }
    hi = if y1 < y2 { y2 } else { y1 }
    List.fold(RocList.indices(hi - lo + 1), tiles, |acc, d| set_u8(acc, cell_idx(x, lo + d), tile_floor))
}

carve_corridor : List(U8), Room, Room, Bool -> List(U8)
carve_corridor = |tiles, a, b, horiz_first|
    if horiz_first {
        carve_v(carve_h(tiles, a.cx, b.cx, a.cy), a.cy, b.cy, b.cx)
    } else {
        carve_h(carve_v(tiles, a.cy, b.cy, a.cx), a.cx, b.cx, b.cy)
    }

build_floor_tiles : List(Room) -> List(U8)
build_floor_tiles = |rooms| {
    with_rooms = List.fold(rooms, List.repeat(tile_wall, map_cells), carve_rect)
    count = List.len(rooms)
    if count <= 1 {
        with_rooms
    } else {
        List.fold(RocList.indices(count - 1), with_rooms, |acc, i| {
            a = List.get(rooms, i) ?? make_room(2, 2, 3, 3)
            b = List.get(rooms, i + 1) ?? make_room(2, 2, 3, 3)
            carve_corridor(acc, a, b, i % 2 == 0)
        })
    }
}

farthest_room_idx : List(Room), Room -> U64
farthest_room_idx = |rooms, start_room| {
    res = List.fold_with_index(rooms, { idx: 0, dist: 0 }, |best, r, i| {
        d = manhattan(start_room.cx, start_room.cy, r.cx, r.cy)
        if i > 0 and d >= best.dist { { idx: i, dist: d } } else { best }
    })
    res.idx
}

# --- monster templates & initiative sorting --------------------------------

spawn_monster : U64, U64, U64, U64, U64, U64 -> Monster
spawn_monster = |id, kind, x, y, floor, difficulty| {
    hard_hp = if difficulty == 3 and floor >= 2 { 1 } else { 0 }
    if kind == 0 {
        hp = 2 + hard_hp
        { id, kind: 0, init_rank: 1, x, y, hp, max_hp: hp, atk: 1, def: 0, gold: 10, xp: 10, revealed: Bool.True }
    } else if kind == 1 {
        hp = 4 + hard_hp
        { id, kind: 1, init_rank: 2, x, y, hp, max_hp: hp, atk: 2, def: 0, gold: 20, xp: 15, revealed: Bool.True }
    } else if kind == 2 {
        hp = 3 + hard_hp
        { id, kind: 2, init_rank: 3, x, y, hp, max_hp: hp, atk: 2, def: 0, gold: 30, xp: 20, revealed: Bool.True }
    } else if kind == 3 {
        hp = 6 + hard_hp
        { id, kind: 3, init_rank: 4, x, y, hp, max_hp: hp, atk: 3, def: 1, gold: 50, xp: 30, revealed: Bool.False }
    } else {
        hp = 14 + hard_hp * 2
        { id, kind: 4, init_rank: 2, x, y, hp, max_hp: hp, atk: 4, def: 1, gold: 200, xp: 80, revealed: Bool.True }
    }
}

monster_before : Monster, Monster -> Bool
monster_before = |a, b|
    a.init_rank < b.init_rank or (a.init_rank == b.init_rank and a.id < b.id)

insert_monster_sorted : List(Monster), Monster -> List(Monster)
insert_monster_sorted = |ms, m| {
    split = List.fold(ms, { before: [], after: [], placed: Bool.False }, |acc, cur| {
        if !acc.placed and monster_before(m, cur) {
            { before: List.append(acc.before, m), after: List.append(acc.after, cur), placed: Bool.True }
        } else if acc.placed {
            { ..acc, after: List.append(acc.after, cur) }
        } else {
            { ..acc, before: List.append(acc.before, cur) }
        }
    })
    if split.placed {
        List.concat(split.before, split.after)
    } else {
        List.append(split.before, m)
    }
}

sort_monsters : List(Monster) -> List(Monster)
sort_monsters = |ms| List.fold(ms, [], insert_monster_sorted)

monster_name : U64 -> Str
monster_name = |kind|
    if kind == 0 { "Rat" }
    else if kind == 1 { "Goblin" }
    else if kind == 2 { "Skeleton Archer" }
    else if kind == 3 { "Mimic" }
    else { "Depth Warden" }

monster_glyph : Monster -> Str
monster_glyph = |m|
    if m.kind == 3 and !m.revealed { "$" }
    else if m.kind == 0 { "r" }
    else if m.kind == 1 { "g" }
    else if m.kind == 2 { "a" }
    else if m.kind == 3 { "m" }
    else { "W" }

room_free_spot : Room, Seed.State, U64, U64, U64, U64, List(Monster), List(Pickup) -> { seed : Seed.State, x : U64, y : U64, ok : Bool }
room_free_spot = |room, rng0, px, py, sx, sy, monsters, pickups|
    List.fold(RocList.indices(12), { seed: rng0, x: room.cx, y: room.cy, ok: Bool.False }, |acc, _i| {
        if acc.ok {
            acc
        } else {
            dx = draw_range(acc.seed, room.w)
            dy = draw_range(dx.seed, room.h)
            cx = room.x + dx.value
            cy = room.y + dy.value
            busy = (cx == px and cy == py)
                or (cx == sx and cy == sy)
                or List.any(monsters, |m| m.x == cx and m.y == cy)
                or List.any(pickups, |p| p.x == cx and p.y == cy)
            if busy {
                { seed: dy.seed, x: cx, y: cy, ok: Bool.False }
            } else {
                { seed: dy.seed, x: cx, y: cy, ok: Bool.True }
            }
        }
    })

choose_monster_kind : U64, U64 -> U64
choose_monster_kind = |floor, roll|
    if floor == 1 {
        if roll % 3 == 0 { 1 } else { 0 }
    } else if floor == 2 {
        if roll % 4 == 0 { 2 } else if roll % 2 == 0 { 1 } else { 0 }
    } else if floor == 3 {
        r = roll % 4
        if r == 0 { 0 } else if r == 1 { 1 } else if r == 2 { 2 } else { 3 }
    } else {
        r = roll % 3
        if r == 0 { 1 } else if r == 1 { 2 } else { 3 }
    }

populate_floor : U64, U64, U64, List(Room), U64, U64, U64, U64, Seed.State, U64 -> { seed : Seed.State, monsters : List(Monster), pickups : List(Pickup) }
populate_floor = |floor, difficulty, far_idx, rooms, px, py, sx, sy, rng0, depth| {
    # Place Floor 5 Depth Warden boss adjacent to or inside the Amulet room
    boss_init = if floor == max_floors {
        boss_room = List.get(rooms, far_idx) ?? make_room(2, 2, 3, 3)
        spot = room_free_spot(boss_room, rng0, px, py, sx, sy, [], [])
        bx = if spot.ok { spot.x } else if sx > 1 { sx - 1 } else { sx + 1 }
        by = if spot.ok { spot.y } else { sy }
        { seed: spot.seed, monsters: [spawn_monster(1, 4, bx, by, floor, difficulty)], next_id: 2 }
    } else {
        { seed: rng0, monsters: [], next_id: 1 }
    }

    # Populate each non-start room with a monster
    with_monsters = List.fold_with_index(rooms, boss_init, |acc, room, idx| {
        if idx == 0 {
            acc
        } else {
            spot = room_free_spot(room, acc.seed, px, py, sx, sy, acc.monsters, [])
            if !spot.ok {
                { ..acc, seed: spot.seed }
            } else {
                k_draw = draw_range(spot.seed, 12)
                kind = choose_monster_kind(floor, k_draw.value)
                m = spawn_monster(acc.next_id, kind, spot.x, spot.y, floor, difficulty)
                { seed: k_draw.seed, monsters: List.append(acc.monsters, m), next_id: acc.next_id + 1 }
            }
        }
    })

    # Place pickups: gold (2), potion (1), scroll (1), shrine (1), traps (1..2)
    pickup_plan = [
        { kind: 0, value: 15 + floor * 5, revealed: Bool.True },
        { kind: 0, value: 20 + floor * 5, revealed: Bool.True },
        { kind: 1, value: 1, revealed: Bool.True },
        { kind: 2, value: 1, revealed: Bool.True },
        { kind: if floor % 2 == 1 { 3 } else { 4 }, value: 1, revealed: Bool.True },
        { kind: 5, value: 2, revealed: Bool.False },
        { kind: 5, value: 2, revealed: Bool.False },
    ]
    room_count = List.len(rooms)
    with_pickups = List.fold_with_index(pickup_plan, { seed: with_monsters.seed, pickups: [] }, |acc, spec, idx| {
        r_idx = if room_count <= 1 { 0 } else { (idx + 1) % room_count }
        room = List.get(rooms, r_idx) ?? make_room(2, 2, 3, 3)
        spot = room_free_spot(room, acc.seed, px, py, sx, sy, with_monsters.monsters, acc.pickups)
        if !spot.ok {
            { seed: spot.seed, pickups: acc.pickups }
        } else {
            p = { x: spot.x, y: spot.y, kind: spec.kind, value: spec.value, revealed: spec.revealed }
            { seed: spot.seed, pickups: List.append(acc.pickups, p) }
        }
    })

    # Next-depth escalation: tougher, richer foes (identity at depth 0, so
    # pre-existing tapes/snapshots replay exactly as before).
    scaled = List.map(sort_monsters(with_monsters.monsters), |mon|
        if depth == 0 {
            mon
        } else {
            {
                ..mon,
                hp: mon.hp + depth,
                max_hp: mon.max_hp + depth,
                atk: mon.atk + depth / 2,
                gold: mon.gold + depth * 10,
                xp: mon.xp + depth * 5,
            }
        },
    )
    { seed: with_pickups.seed, monsters: scaled, pickups: with_pickups.pickups }
}

# --- pure integer symmetric shadowcast FOV (radius 5) ----------------------

## Integer-only Bresenham line-of-sight check between (x0,y0) and (x1,y1).
## Returns True iff no strictly intermediate cell is a wall, guaranteeing
## exact symmetry: has_los(tiles, a, b) == has_los(tiles, b, a).
has_los : List(U8), U64, U64, U64, U64 -> Bool
has_los = |tiles, x0, y0, x1, y1| {
    dx = RocNum.abs_diff(x1, x0).to_i64_wrap()
    dy = RocNum.abs_diff(y1, y0).to_i64_wrap()
    sx : I64
    sx = if x0 < x1 { 1 } else if x0 > x1 { -1 } else { 0 }
    sy : I64
    sy = if y0 < y1 { 1 } else if y0 > y1 { -1 } else { 0 }
    los_walk(tiles, x0.to_i64_wrap(), y0.to_i64_wrap(), x1.to_i64_wrap(), y1.to_i64_wrap(), dx, dy, sx, sy, dx - dy, 0)
}

los_walk : List(U8), I64, I64, I64, I64, I64, I64, I64, I64, I64, U64 -> Bool
los_walk = |tiles, cx, cy, tx, ty, dx, dy, sx, sy, err, step| {
    if cx == tx and cy == ty {
        Bool.True
    } else if step > 0 and tile_at(tiles, cx.to_u64_wrap(), cy.to_u64_wrap()) == tile_wall {
        Bool.False
    } else if step > 32 {
        Bool.False
    } else {
        e2 = err * 2
        nx = if e2 > 0 - dy { cx + sx } else { cx }
        ny = if e2 < dx { cy + sy } else { cy }
        nerr0 = if e2 > 0 - dy { err - dy } else { err }
        nerr = if e2 < dx { nerr0 + dx } else { nerr0 }
        los_walk(tiles, nx, ny, tx, ty, dx, dy, sx, sy, nerr, step + 1)
    }
}

## Integer octant projection for 8-octant recursive shadowcasting.
octant_coord : U64, U64, U64, I64, I64 -> { x : I64, y : I64 }
octant_coord = |oct, ox, oy, row, col| {
    bx = ox.to_i64_wrap()
    by = oy.to_i64_wrap()
    if oct == 0 { { x: bx + col, y: by - row } }
    else if oct == 1 { { x: bx + row, y: by - col } }
    else if oct == 2 { { x: bx + row, y: by + col } }
    else if oct == 3 { { x: bx + col, y: by + row } }
    else if oct == 4 { { x: bx - col, y: by + row } }
    else if oct == 5 { { x: bx - row, y: by + col } }
    else if oct == 6 { { x: bx - row, y: by - col } }
    else { { x: bx - col, y: by - row } }
}

## Pure integer slope comparison: a_num / a_den <= b_num / b_den (denominators > 0).
slope_le : I64, I64, I64, I64 -> Bool
slope_le = |an, ad, bn, bd| an * bd <= bn * ad

slope_gt : I64, I64, I64, I64 -> Bool
slope_gt = |an, ad, bn, bd| an * bd > bn * ad

## Recursive integer shadowcast over one octant with rational slope bounds [s_num/s_den, e_num/e_den].
cast_octant : List(U8), U64, U64, U64, I64, I64, I64, I64, I64, List(U8) -> List(U8)
cast_octant = |tiles, oct, ox, oy, row, s_num, s_den, e_num, e_den, vis| {
    if row > fov_radius.to_i64_wrap() or slope_gt(s_num, s_den, e_num, e_den) {
        vis
    } else {
        scan_row(tiles, oct, ox, oy, row, 0, s_num, s_den, e_num, e_den, Bool.False, s_num, s_den, vis)
    }
}

scan_row : List(U8), U64, U64, U64, I64, I64, I64, I64, I64, I64, Bool, I64, I64, List(U8) -> List(U8)
scan_row = |tiles, oct, ox, oy, row, col, s_num, s_den, e_num, e_den, prev_wall, next_sn, next_sd, vis| {
    if col > row {
        if prev_wall {
            vis
        } else {
            cast_octant(tiles, oct, ox, oy, row + 1, next_sn, next_sd, e_num, e_den, vis)
        }
    } else {
        # Tile slope interval: left = (2*col - 1) / (2*row), right = (2*col + 1) / (2*row)
        left_n = 2 * col - 1
        right_n = 2 * col + 1
        den = 2 * row
        in_cone = slope_le(s_num, s_den, right_n, den) and slope_le(left_n, den, e_num, e_den)
        if !in_cone {
            scan_row(tiles, oct, ox, oy, row, col + 1, s_num, s_den, e_num, e_den, prev_wall, next_sn, next_sd, vis)
        } else {
            pt = octant_coord(oct, ox, oy, row, col)
            in_bounds = pt.x >= 0 and pt.x < map_w.to_i64_wrap() and pt.y >= 0 and pt.y < map_h.to_i64_wrap()
            ux = pt.x.to_u64_wrap()
            uy = pt.y.to_u64_wrap()
            in_radius = (row * row + col * col) <= (fov_radius * fov_radius).to_i64_wrap()
            # Symmetric visibility gate: shadowcast cone AND symmetric Bresenham LOS
            vis1 = if in_bounds and in_radius and has_los(tiles, ox, oy, ux, uy) and has_los(tiles, ux, uy, ox, oy) {
                set_u8(vis, cell_idx(ux, uy), 1)
            } else {
                vis
            }
            blocked = !in_bounds or tile_at(tiles, ux, uy) == tile_wall
            if blocked {
                if !prev_wall {
                    vis2 = cast_octant(tiles, oct, ox, oy, row + 1, next_sn, next_sd, left_n, den, vis1)
                    scan_row(tiles, oct, ox, oy, row, col + 1, s_num, s_den, e_num, e_den, Bool.True, right_n, den, vis2)
                } else {
                    scan_row(tiles, oct, ox, oy, row, col + 1, s_num, s_den, e_num, e_den, Bool.True, right_n, den, vis1)
                }
            } else {
                scan_row(tiles, oct, ox, oy, row, col + 1, s_num, s_den, e_num, e_den, Bool.False, next_sn, next_sd, vis1)
            }
        }
    }
}

compute_fov : List(U8), U64, U64 -> List(U8)
compute_fov = |tiles, ox, oy| {
    base = set_u8(List.repeat(0, map_cells), cell_idx(ox, oy), 1)
    List.fold(RocList.indices(8), base, |acc, oct| cast_octant(tiles, oct, ox, oy, 1, 0, 1, 1, 1, acc))
}

merge_explored : List(U8), List(U8) -> List(U8)
merge_explored = |explored, visible|
    List.map_with_index(explored, |e, i| if e == 1 or (List.get(visible, i) ?? 0) == 1 { 1 } else { 0 })

# --- floor setup & initialization ------------------------------------------

setup_floor : U64, U64, U64 -> {
    rng : Seed.State,
    tiles : List(U8),
    visible : List(U8),
    explored : List(U8),
    rooms : List(Room),
    px : U64,
    py : U64,
    stairs_x : U64,
    stairs_y : U64,
    monsters : List(Monster),
    pickups : List(Pickup),
}
setup_floor = |seed, floor, difficulty| setup_floor_depth(seed, floor, difficulty, 0)

setup_floor_depth : U64, U64, U64, U64 -> {
    rng : Seed.State,
    tiles : List(U8),
    visible : List(U8),
    explored : List(U8),
    rooms : List(Room),
    px : U64,
    py : U64,
    stairs_x : U64,
    stairs_y : U64,
    monsters : List(Monster),
    pickups : List(Pickup),
}
setup_floor_depth = |seed, floor, difficulty, depth| {
    floor_rng = Seed.split(Seed.from_u64(seed + depth * 1000003), floor * 131 + 17)
    room_res = generate_rooms(floor_rng)
    base_tiles = build_floor_tiles(room_res.rooms)
    start_room = List.get(room_res.rooms, 0) ?? make_room(2, 2, 3, 3)
    far_idx = farthest_room_idx(room_res.rooms, start_room)
    far_room = List.get(room_res.rooms, far_idx) ?? start_room
    px = start_room.cx
    py = start_room.cy
    sx = far_room.cx
    sy = far_room.cy
    goal_tile = if floor == max_floors { tile_amulet } else { tile_stairs }
    tiles = set_u8(base_tiles, cell_idx(sx, sy), goal_tile)
    pop = populate_floor(floor, difficulty, far_idx, room_res.rooms, px, py, sx, sy, room_res.seed, depth)
    visible = compute_fov(tiles, px, py)
    {
        rng: pop.seed,
        tiles,
        visible,
        explored: visible,
        rooms: room_res.rooms,
        px,
        py,
        stairs_x: sx,
        stairs_y: sy,
        monsters: pop.monsters,
        pickups: pop.pickups,
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| {
    diff = if difficulty < 1 or difficulty > 3 { 2 } else { difficulty }
    f = setup_floor(seed, 1, diff)
    start_hp = if diff == 1 { 24 } else if diff == 2 { 18 } else { 14 }
    start_atk = if diff == 1 { 3 } else { 2 }
    start_def = if diff == 1 { 1 } else { 0 }
    start_potions = if diff == 1 { 2 } else { 1 }
    {
        seed,
        difficulty: diff,
        floor: 1,
        depth: 0,
        ticks: 0,
        seq: 0,
        rng: f.rng,
        tiles: f.tiles,
        visible: f.visible,
        explored: f.explored,
        rooms: f.rooms,
        px: f.px,
        py: f.py,
        stairs_x: f.stairs_x,
        stairs_y: f.stairs_y,
        hp: start_hp,
        max_hp: start_hp,
        atk: start_atk,
        def: start_def,
        xp: 0,
        level: 1,
        gold: 0,
        potions: start_potions,
        scrolls: 1,
        kills: 0,
        monsters: f.monsters,
        pickups: f.pickups,
        phase: "in_progress",
        milestone: Bool.False,
        notice: "Explore Floor 1/5. Reach > to descend; claim * on Floor 5. hint costs 25 score (max 8, debt survives reset); help is free.",
        hints_used: 0,
        tape: [],
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## Reset/new/difficulty restart the dungeon but never refund hint debt.
restart_preserving : Model, U64, U64 -> Model
restart_preserving = |m, seed, difficulty| { ..start(seed, difficulty), hints_used: m.hints_used }

hints_left : Model -> U64
hints_left = |m| if m.hints_used >= hint_cap { 0 } else { hint_cap - m.hints_used }

# --- scoring & state hash --------------------------------------------------

compute_score : Model -> U64
compute_score = |m| {
    win_bonus = if m.phase == "won" { 1000 + m.hp * 25 } else { 0 }
    raw = m.gold + (m.floor - 1) * 250 + m.depth * 1000 + m.kills * 30 + win_bonus
    penalty = if m.ticks > 500 { 500 } else { m.ticks }
    total_penalty = penalty + m.hints_used * hint_cost
    if raw > total_penalty { raw - total_penalty } else { 0 }
}

## Completion grade (S-F). Bars rise per Depth (banked score grows) and
## with Easy's stat head start; Hard earns the same grade for less score.
grade_letter : Model -> Str
grade_letter = |m| {
    if m.phase == "in_progress" {
        ""
    } else {
        adj : I64
        adj = if m.difficulty == 1 { 300 } else if m.difficulty == 3 { -200 } else { 0 }
        s_bar = 2600 + m.depth.to_i64_wrap() * 2000 + adj
        score = compute_score(m).to_i64_wrap()
        if score >= s_bar { "S" }
        else if score >= s_bar - 350 { "A" }
        else if score >= s_bar - 650 { "B" }
        else if score >= s_bar - 950 { "C" }
        else if score >= s_bar - 1300 { "D" }
        else { "F" }
    }
}

phase_code : Str -> U64
phase_code = |p| if p == "won" { 1 } else if p == "lost" { 2 } else { 0 }

state_hash : Model -> Str
state_hash = |m| {
    base = [
        m.seed, m.difficulty, m.floor, m.ticks, m.px, m.py,
        m.hp, m.max_hp, m.atk, m.def, m.xp, m.level,
        m.gold, m.potions, m.scrolls, m.kills, compute_score(m),
        phase_code(m.phase), List.len(m.monsters), List.len(m.pickups),
    ]
    with_m = List.fold(m.monsters, base, |acc, mon|
        List.concat(acc, [mon.id, mon.kind, mon.x, mon.y, mon.hp, if mon.revealed { 1 } else { 0 }]),
    )
    SimSnapshot.hex_u64(SimSnapshot.checksum_u64s(with_m))
}

# --- gameplay actions & monster initiative loop ----------------------------

has_living_warden : List(Monster) -> Bool
has_living_warden = |ms| List.any(ms, |m| m.kind == 4 and m.hp > 0)

apply_xp : Model, U64 -> Model
apply_xp = |m, gained| {
    next_xp = m.xp + gained
    needed = m.level * 40
    if next_xp >= needed {
        {
            ..m,
            xp: next_xp - needed,
            level: m.level + 1,
            max_hp: m.max_hp + 3,
            hp: m.hp + 3,
            atk: m.atk + 1,
            notice: "${m.notice} Level ${(m.level + 1).to_str()}! (+3 HP, +1 ATK)",
        }
    } else {
        { ..m, xp: next_xp }
    }
}

monster_at : List(Monster), U64, U64 -> Try(Monster, [NotFound])
monster_at = |ms, x, y|
    match List.first(List.keep_if(ms, |m| m.hp > 0 and m.x == x and m.y == y)) {
        Ok(m) => Ok(m)
        Err(_) => Err(NotFound)
    }

check_pickups : Model -> Model
check_pickups = |m| {
    res = List.fold(m.pickups, { model: m, kept: [] }, |acc, p| {
        if p.x == acc.model.px and p.y == acc.model.py {
            cur = acc.model
            if p.kind == 0 {
                { model: { ..cur, gold: cur.gold + p.value, notice: "Found ${p.value.to_str()} gold." }, kept: acc.kept }
            } else if p.kind == 1 {
                { model: { ..cur, potions: cur.potions + 1, notice: "Picked up a Healing Potion (!)." }, kept: acc.kept }
            } else if p.kind == 2 {
                { model: { ..cur, scrolls: cur.scrolls + 1, notice: "Picked up a Reveal/Blink Scroll (?)." }, kept: acc.kept }
            } else if p.kind == 3 {
                { model: { ..cur, atk: cur.atk + 1, notice: "ATK Shrine (+): Attack rose to ${(cur.atk + 1).to_str()}!" }, kept: acc.kept }
            } else if p.kind == 4 {
                { model: { ..cur, def: cur.def + 1, notice: "DEF Shrine (+): Defense rose to ${(cur.def + 1).to_str()}!" }, kept: acc.kept }
            } else {
                dmg = p.value
                nhp = if cur.hp > dmg { cur.hp - dmg } else { 0 }
                { model: { ..cur, hp: nhp, notice: "Triggered a floor trap (^)! Took ${dmg.to_str()} dmg." }, kept: acc.kept }
            }
        } else {
            { ..acc, kept: List.append(acc.kept, p) }
        }
    })
    with_p = { ..res.model, pickups: res.kept }
    if with_p.hp == 0 {
        { ..with_p, phase: "lost", milestone: Bool.True, notice: "${with_p.notice} Permadeath on Floor ${with_p.floor.to_str()}." }
    } else if with_p.floor == max_floors and with_p.px == with_p.stairs_x and with_p.py == with_p.stairs_y {
        if has_living_warden(with_p.monsters) {
            { ..with_p, notice: "The Depth Warden (W) still guards the Amulet (*)!" }
        } else {
            { ..with_p, phase: "won", milestone: Bool.True, notice: "Claimed the Amulet of Depths (*) on Floor 5! Victory!" }
        }
    } else {
        with_p
    }
}

occupied_by_other : List(Monster), U64, U64, U64 -> Bool
occupied_by_other = |ms, self_id, x, y|
    List.any(ms, |m| m.hp > 0 and m.id != self_id and m.x == x and m.y == y)

## Cardinal LOS check for Skeleton Archer (range <= 4, aligned row or col, clear LOS).
archer_can_shoot : List(U8), Monster, U64, U64 -> Bool
archer_can_shoot = |tiles, mon, px, py| {
    dist = manhattan(mon.x, mon.y, px, py)
    aligned = mon.x == px or mon.y == py
    aligned and dist >= 2 and dist <= 4 and has_los(tiles, mon.x, mon.y, px, py)
}

step_toward : List(U8), List(Monster), Monster, U64, U64 -> { x : U64, y : U64 }
step_toward = |tiles, all_ms, mon, tx, ty| {
    dx_cand = if tx > mon.x { [mon.x + 1] } else if tx < mon.x { [mon.x - 1] } else { [] }
    dy_cand = if ty > mon.y { [mon.y + 1] } else if ty < mon.y { [mon.y - 1] } else { [] }
    h_moves = List.map(dx_cand, |nx| { x: nx, y: mon.y })
    v_moves = List.map(dy_cand, |ny| { x: mon.x, y: ny })
    # Prefer the axis with larger delta first
    ordered = if RocNum.abs_diff(tx, mon.x) >= RocNum.abs_diff(ty, mon.y) {
        List.concat(h_moves, v_moves)
    } else {
        List.concat(v_moves, h_moves)
    }
    valid = List.keep_if(ordered, |c|
        is_walkable(tile_at(tiles, c.x, c.y))
        and !(c.x == tx and c.y == ty)
        and !occupied_by_other(all_ms, mon.id, c.x, c.y),
    )
    match List.first(valid) {
        Ok(c) => c
        Err(_) => { x: mon.x, y: mon.y }
    }
}

run_monster_turns : Model -> Model
run_monster_turns = |m0| {
    if m0.phase != "in_progress" {
        m0
    } else {
        sorted = sort_monsters(List.keep_if(m0.monsters, |mon| mon.hp > 0))
        ids = List.map(sorted, |mon| mon.id)
        List.fold(ids, { ..m0, monsters: sorted }, |acc, mid| {
            if acc.phase != "in_progress" {
                acc
            } else {
                match List.first(List.keep_if(acc.monsters, |mon| mon.id == mid and mon.hp > 0)) {
                    Err(_) => acc
                    Ok(mon) => {
                        dist = manhattan(mon.x, mon.y, acc.px, acc.py)
                        # Mimic reveals when player gets within Manhattan distance 2
                        if mon.kind == 3 and !mon.revealed {
                            if dist <= 2 {
                                revealed_ms = List.map(acc.monsters, |x| if x.id == mid { { ..x, revealed: Bool.True } } else { x })
                                { ..acc, monsters: revealed_ms, notice: "${acc.notice} A Mimic (m) springs from disguise!" }
                            } else {
                                acc
                            }
                        } else if dist == 1 {
                            dmg = if mon.atk > acc.def { mon.atk - acc.def } else { 1 }
                            nhp = if acc.hp > dmg { acc.hp - dmg } else { 0 }
                            if nhp == 0 {
                                { ..acc, hp: 0, phase: "lost", milestone: Bool.True, notice: "Slain by ${monster_name(mon.kind)} on Floor ${acc.floor.to_str()}." }
                            } else {
                                { ..acc, hp: nhp, notice: "${acc.notice} ${monster_name(mon.kind)} hits for ${dmg.to_str()}." }
                            }
                        } else if mon.kind == 2 and archer_can_shoot(acc.tiles, mon, acc.px, acc.py) {
                            dmg = if mon.atk > acc.def { mon.atk - acc.def } else { 1 }
                            nhp = if acc.hp > dmg { acc.hp - dmg } else { 0 }
                            if nhp == 0 {
                                { ..acc, hp: 0, phase: "lost", milestone: Bool.True, notice: "Shot down by Skeleton Archer on Floor ${acc.floor.to_str()}." }
                            } else {
                                { ..acc, hp: nhp, notice: "${acc.notice} Archer fires an arrow for ${dmg.to_str()}!" }
                            }
                        } else if dist <= 6 and has_los(acc.tiles, mon.x, mon.y, acc.px, acc.py) {
                            dest = step_toward(acc.tiles, acc.monsters, mon, acc.px, acc.py)
                            moved_ms = List.map(acc.monsters, |x| if x.id == mid { { ..x, x: dest.x, y: dest.y } } else { x })
                            { ..acc, monsters: moved_ms }
                        } else {
                            acc
                        }
                    }
                }
            }
        })
    }
}

refresh_vision : Model -> Model
refresh_vision = |m| {
    vis = compute_fov(m.tiles, m.px, m.py)
    { ..m, visible: vis, explored: merge_explored(m.explored, vis) }
}

finish_turn : Model, U8 -> Model
finish_turn = |m0, key_byte| {
    ticked = {
        ..m0,
        ticks: m0.ticks + 1,
        seq: m0.seq + 1,
        tape: if List.len(m0.tape) < max_tape { List.append(m0.tape, key_byte) } else { m0.tape },
    }
    after_monsters = run_monster_turns(ticked)
    refresh_vision(after_monsters)
}

try_move : Model, I64, I64, U8 -> Model
try_move = |m, dx, dy, key_byte| {
    nx_i = m.px.to_i64_wrap() + dx
    ny_i = m.py.to_i64_wrap() + dy
    if nx_i < 0 or nx_i >= map_w.to_i64_wrap() or ny_i < 0 or ny_i >= map_h.to_i64_wrap() {
        { ..m, notice: "Blocked by the dungeon edge - no turn spent. Try another direction." }
    } else {
        nx = nx_i.to_u64_wrap()
        ny = ny_i.to_u64_wrap()
        if !is_walkable(tile_at(m.tiles, nx, ny)) {
            { ..m, notice: "Blocked by a wall (#) - no turn spent. Try another direction." }
        } else {
            m_clean = { ..m, milestone: Bool.False }
            match monster_at(m_clean.monsters, nx, ny) {
                Ok(mon) => {
                    dmg = if m_clean.atk > mon.def { m_clean.atk - mon.def } else { 1 }
                    rem_hp = if mon.hp > dmg { mon.hp - dmg } else { 0 }
                    if rem_hp == 0 {
                        kept = List.keep_if(m_clean.monsters, |x| x.id != mon.id)
                        killed = {
                            ..m_clean,
                            monsters: kept,
                            kills: m_clean.kills + 1,
                            gold: m_clean.gold + mon.gold,
                            notice: "Slew ${monster_name(mon.kind)} (+${mon.gold.to_str()}g, +${mon.xp.to_str()}xp).",
                        }
                        finish_turn(apply_xp(killed, mon.xp), key_byte)
                    } else {
                        updated = List.map(m_clean.monsters, |x| if x.id == mon.id { { ..x, hp: rem_hp, revealed: Bool.True } } else { x })
                        hit = { ..m_clean, monsters: updated, notice: "Hit ${monster_name(mon.kind)} for ${dmg.to_str()} (${rem_hp.to_str()} HP left)." }
                        finish_turn(hit, key_byte)
                    }
                }
                Err(_) => {
                    moved = { ..m_clean, px: nx, py: ny, notice: "Stepped to (${nx.to_str()},${ny.to_str()})." }
                    finish_turn(check_pickups(moved), key_byte)
                }
            }
        }
    }
}

try_wait_or_descend : Model -> Model
try_wait_or_descend = |m| {
    if m.px == m.stairs_x and m.py == m.stairs_y {
        if m.floor < max_floors {
            next_floor = m.floor + 1
            f = setup_floor_depth(m.seed, next_floor, m.difficulty, m.depth)
            descended = {
                ..m,
                floor: next_floor,
                ticks: m.ticks + 1,
                seq: m.seq + 1,
                rng: f.rng,
                tiles: f.tiles,
                visible: f.visible,
                explored: f.explored,
                rooms: f.rooms,
                px: f.px,
                py: f.py,
                stairs_x: f.stairs_x,
                stairs_y: f.stairs_y,
                monsters: f.monsters,
                pickups: f.pickups,
                milestone: Bool.True,
                notice: "Descended to Floor ${next_floor.to_str()}/${max_floors.to_str()} of Depth ${(m.depth + 1).to_str()}! Checkpoint pinned.",
                tape: if List.len(m.tape) < max_tape { List.append(m.tape, 120) } else { m.tape },
            }
            descended
        } else if has_living_warden(m.monsters) {
            finish_turn({ ..m, milestone: Bool.False, notice: "Defeat the Depth Warden (W) before claiming the Amulet (*)!" }, 120)
        } else {
            {
                ..m,
                ticks: m.ticks + 1,
                seq: m.seq + 1,
                phase: "won",
                milestone: Bool.True,
                notice: "Claimed the Amulet of Depths (*) on Floor 5! Victory!",
                tape: if List.len(m.tape) < max_tape { List.append(m.tape, 120) } else { m.tape },
            }
        }
    } else {
        finish_turn({ ..m, milestone: Bool.False, notice: "Waited a turn." }, 120)
    }
}

## Pure wait: never descends/claims. New tape byte '.' (46), unreachable in
## legacy tapes (where wait shared the x byte), so old snapshots replay as-is.
try_wait_pure : Model -> Model
try_wait_pure = |m| finish_turn({ ..m, milestone: Bool.False, notice: "Waited a turn." }, 46)

try_potion : Model -> Model
try_potion = |m|
    if m.potions == 0 {
        { ..m, notice: "No potions left! Find a ! potion, or press F to scroll-escape." }
    } else {
        healed = if m.hp + 8 > m.max_hp { m.max_hp } else { m.hp + 8 }
        # Canonical tape semantics stay legacy-identical (a full-HP potion is
        # still spent, so old RFD1 tapes replay exactly); say so loudly, and
        # hint warns before the waste instead of silently eating the potion.
        msg = if m.hp >= m.max_hp {
            "Drank potion (!) at full HP - wasted! Save Z until you are hurt (hint warns you)."
        } else {
            "Drank potion (!): HP ${healed.to_str()}/${m.max_hp.to_str()}."
        }
        finish_turn({ ..m, hp: healed, potions: m.potions - 1, milestone: Bool.False, notice: msg }, 122)
    }

count_adjacent_monsters : Model -> U64
count_adjacent_monsters = |m|
    List.count_if(m.monsters, |mon| mon.hp > 0 and manhattan(mon.x, mon.y, m.px, m.py) <= 1)

safe_blink_spot : Model -> { x : U64, y : U64, blinked : Bool }
safe_blink_spot = |m| {
    best = List.fold(m.rooms, { x: m.px, y: m.py, score: 0, found: Bool.False }, |acc, r| {
        occupied = List.any(m.monsters, |mon| mon.hp > 0 and mon.x == r.cx and mon.y == r.cy)
        if occupied or (r.cx == m.px and r.cy == m.py) {
            acc
        } else {
            min_d = List.fold(m.monsters, 99, |md, mon| {
                d = manhattan(r.cx, r.cy, mon.x, mon.y)
                if mon.hp > 0 and d < md { d } else { md }
            })
            if !acc.found or min_d > acc.score {
                { x: r.cx, y: r.cy, score: min_d, found: Bool.True }
            } else {
                acc
            }
        }
    })
    { x: best.x, y: best.y, blinked: best.found }
}

try_scroll : Model -> Model
try_scroll = |m|
    if m.scrolls == 0 {
        { ..m, notice: "No scrolls left! Find a ? scroll to reveal/blink." }
    } else {
        full_explored = List.repeat(1, map_cells)
        revealed_pickups = List.map(m.pickups, |p| { ..p, revealed: Bool.True })
        revealed_monsters = List.map(m.monsters, |mon| { ..mon, revealed: Bool.True })
        surrounded = count_adjacent_monsters(m) >= 2
        blink = if surrounded { safe_blink_spot(m) } else { { x: m.px, y: m.py, blinked: Bool.False } }
        landed = if blink.blinked and blink.x == m.stairs_x and blink.y == m.stairs_y {
            if m.floor < max_floors { " You stand on the stairs (>) - press X to descend!" } else { " You stand on the Amulet (*) - press X to claim it!" }
        } else {
            ""
        }
        was_revealed = List.all(m.explored, |e| e == 1)
        msg = if blink.blinked {
            "Read scroll (?): Floor revealed and blinked to safety!${landed}"
        } else if was_revealed {
            "Read scroll (?): this floor was already revealed - scroll spent. Save F for dark floors or a surrounded blink."
        } else {
            "Read scroll (?): Entire floor, traps, and mimics revealed!"
        }
        updated = {
            ..m,
            scrolls: m.scrolls - 1,
            explored: full_explored,
            pickups: revealed_pickups,
            monsters: revealed_monsters,
            px: blink.x,
            py: blink.y,
            milestone: Bool.False,
            notice: msg,
        }
        finish_turn(updated, 102)
    }

## Guard: spend a turn braced (+2 DEF against this turn's foe phase only).
## New tape byte 'g' (103): unreachable in pre-existing tapes, which rejected
## it, so legacy RFD1 snapshots replay byte-identically.
try_guard : Model -> Model
try_guard = |m| {
    guarded = finish_turn({ ..m, def: m.def + 2, milestone: Bool.False, notice: "Guarding (+2 DEF) this turn - foes strike softer." }, 103)
    { ..guarded, def: m.def }
}

## Take what is underfoot. Movement collects pickups automatically, but a
## scroll blink can land you on gold/a potion/a shrine without collecting
## it; without this verb that loot was a walk-off-and-back dead end.
## New tape byte 't' (116), legacy-safe like guard.
try_take : Model -> Model
try_take = |m|
    if List.any(m.pickups, |pk| pk.x == m.px and pk.y == m.py) {
        finish_turn(check_pickups({ ..m, milestone: Bool.False, notice: "Took what was underfoot." }), 116)
    } else {
        { ..m, notice: "Nothing underfoot to take - no turn spent. Move onto $, !, ? or +, or type hint." }
    }

# --- input parsing & update ------------------------------------------------

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    RocText.text_of(trim_end(trim_start(bytes)))
}

trim_start : List(U8) -> List(U8)
trim_start = |bs| match List.first(bs) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bs, 1)) } else { bs }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bs| match List.last(bs) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bs, 1)) } else { bs }
    Err(_) => []
}

## After claiming the Amulet: bank the win bonus into gold (so the live score
## does not drop), heal fully, restock, and start a fresh, harder Depth.
## Recorded as tape byte 'n' (110) - unreachable in pre-existing tapes, which
## froze at "won", so old snapshots still verify and replay identically.
next_depth : Model -> Model
next_depth = |m| {
    nd = m.depth + 1
    f = setup_floor_depth(m.seed, 1, m.difficulty, nd)
    banked = 1000 + m.hp * 25
    {
        ..m,
        depth: nd,
        floor: 1,
        ticks: m.ticks + 1,
        seq: m.seq + 1,
        rng: f.rng,
        tiles: f.tiles,
        visible: f.visible,
        explored: f.explored,
        rooms: f.rooms,
        px: f.px,
        py: f.py,
        stairs_x: f.stairs_x,
        stairs_y: f.stairs_y,
        hp: m.max_hp,
        gold: m.gold + banked,
        potions: m.potions + 1,
        scrolls: m.scrolls + 1,
        monsters: f.monsters,
        pickups: f.pickups,
        phase: "in_progress",
        milestone: Bool.True,
        notice: "Depth ${(nd + 1).to_str()}! Win bonus banked (+${banked.to_str()}g), fully healed, +1 potion/scroll. Foes gain +${nd.to_str()} HP.",
        tape: List.append(m.tape, 110),
    }
}

lower_ascii : Str -> Str
lower_ascii = |text|
    RocText.text_of(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

is_next_cmd : Str -> Bool
is_next_cmd = |cmd|
    cmd == "n" or cmd == "next" or cmd == "next depth" or cmd == "deeper" or cmd == "continue"

is_diff_cmd : Str -> Bool
is_diff_cmd = |cmd|
    cmd == "v" or cmd == "difficulty" or cmd == "easy" or cmd == "normal" or cmd == "hard"
    or cmd == "difficulty 1" or cmd == "difficulty 2" or cmd == "difficulty 3"

is_help_cmd : Str -> Bool
is_help_cmd = |cmd|
    cmd == "help" or cmd == "?" or cmd == "commands" or cmd == "controls" or cmd == "keys"

is_hint_cmd : Str -> Bool
is_hint_cmd = |cmd|
    cmd == "hint" or cmd == "guide" or cmd == "objective" or cmd == "where" or cmd == "where to go"

help_text : Str
help_text = "Help: descend the stairs (>) through 5 floors, slay the Depth Warden (W), claim the Amulet (*) for a grade (S-F), then N for the next harder Depth. WASD/hjkl/arrows move or bump-attack, X waits or uses stairs/Amulet underfoot, wait/. only waits, descend/claim only work on the goal, Z potion (+8 HP), F scroll reveal/blink, G guard (+2 DEF for one foe phase), take collects loot underfoot, hint gives guidance for 25 score debt (max 8, debt survives reset/new), V or easy/normal/hard picks difficulty before moving, reset replays this seed, new starts a fresh seed. Help and unknown commands spend no turn; button labels type verbatim too."

compass_dir : U64, U64, U64, U64 -> Str
compass_dir = |px, py, tx, ty| {
    ns = if ty < py { "north" } else if ty > py { "south" } else { "" }
    ew = if tx > px { "east" } else if tx < px { "west" } else { "" }
    if ns != "" and ew != "" {
        Str.concat(Str.concat(ns, "-"), ew)
    } else if ns != "" {
        ns
    } else if ew != "" {
        ew
    } else {
        "here"
    }
}

## Nearest still-dark cell, so a hint can point at unexplored ground without
## leaking the stairs through fog the player has not earned yet.
nearest_unexplored : Model -> { x : U64, y : U64, dist : U64, found : Bool }
nearest_unexplored = |m|
    List.fold(RocList.indices(map_cells), { x: m.px, y: m.py, dist: 999, found: Bool.False }, |acc, idx| {
        cx = idx % map_w
        cy = idx / map_w
        if (List.get(m.explored, idx) ?? 0) == 1 {
            acc
        } else {
            d = manhattan(m.px, m.py, cx, cy)
            if !acc.found or d < acc.dist {
                { x: cx, y: cy, dist: d, found: Bool.True }
            } else {
                acc
            }
        }
    })

## Costly guidance (no turn/tape byte; the caller banks hint debt, which
## the snapshot suffix carries - legacy no-hint snapshots are untouched).
## Priorities: end state, standing on the
## goal/loot, survival, adjacent/archer danger, then navigation - to the
## stairs only once explored, otherwise toward the nearest dark edge.
hint_text : Model -> Str
hint_text = |m| {
    goal_seen = (List.get(m.explored, cell_idx(m.stairs_x, m.stairs_y)) ?? 0) == 1
    goal_dist = manhattan(m.px, m.py, m.stairs_x, m.stairs_y)
    goal_dir = compass_dir(m.px, m.py, m.stairs_x, m.stairs_y)
    low_hp = m.hp * 4 <= m.max_hp
    loot_here = List.any(m.pickups, |pk| pk.x == m.px and pk.y == m.py and pk.kind != 5)
    foe_adj = List.first(List.keep_if(m.monsters, |mon| mon.hp > 0 and mon.revealed and manhattan(mon.x, mon.y, m.px, m.py) == 1))
    archer_aim = List.any(m.monsters, |mon| mon.kind == 2 and archer_can_shoot(m.tiles, mon, m.px, m.py))
    dark = nearest_unexplored(m)
    goal_name = if m.floor < max_floors { "stairs (>)" } else { "Amulet (*)" }
    goal_action = if m.floor < max_floors { "stairs (>) and press X" } else { "Amulet (*) and press X" }
    if m.phase == "won" {
        "Hint: Amulet claimed, score ${compute_score(m).to_str()}, Grade ${grade_letter(m)}, banked on N. Press N for the next harder Depth, reset to replay this seed, or new for a fresh seed."
    } else if m.phase == "lost" {
        "Hint: permadeath ends this run at score ${compute_score(m).to_str()}, Grade ${grade_letter(m)}. Press reset to retry this dungeon or new for a fresh seed."
    } else if m.px == m.stairs_x and m.py == m.stairs_y {
        if m.floor < max_floors {
            "Hint: you stand on the stairs (>) - press X to descend and bank +250 score."
        } else if has_living_warden(m.monsters) {
            "Hint: you stand on the Amulet (*), but the Depth Warden (W) still guards it - slay the Warden first, then press X."
        } else {
            "Hint: you stand on the Amulet (*) - press X to claim it and win this Depth."
        }
    } else if loot_here {
        "Hint: loot is underfoot (a scroll blink can land you on it) - type take to collect it before moving on."
    } else if low_hp and m.potions > 0 {
        "Hint: DANGER low HP ${m.hp.to_str()}/${m.max_hp.to_str()} - press Z to drink a potion (+8) before the next foe phase."
    } else if low_hp and count_adjacent_monsters(m) >= 2 and m.scrolls > 0 {
        "Hint: DANGER surrounded at low HP with no potions - press F to scroll-blink to safety."
    } else {
        match foe_adj {
            Ok(foe) =>
                "Hint: DANGER ${monster_name(foe.kind)} adjacent to the ${compass_dir(m.px, m.py, foe.x, foe.y)} with ${foe.hp.to_str()} HP - move into it to bump-attack, G to guard (+2 DEF), or break away."
            Err(_) =>
                if archer_aim {
                    "Hint: DANGER a Skeleton Archer has a clear shot - step out of its row/column to break line of sight, or G to guard."
                } else if low_hp {
                    "Hint: DANGER low HP and no potions - hunt a ! potion, guard with G, and avoid bump trades you cannot win."
                } else if goal_seen and m.floor < max_floors {
                    "Hint: the stairs (>) lie ${goal_dir}, ${goal_dist.to_str()} steps away as the crow flies - corridors may detour. Descending banks +250 score."
                } else if goal_seen and has_living_warden(m.monsters) {
                    "Hint: the Amulet (*) lies ${goal_dir}, ${goal_dist.to_str()} steps away as the crow flies - slay the Depth Warden (W) guarding it, then claim it."
                } else if goal_seen {
                    "Hint: the Amulet (*) lies ${goal_dir}, ${goal_dist.to_str()} steps away as the crow flies - reach it and press X to win this Depth."
                } else if dark.found {
                    full_note = if m.hp >= m.max_hp and m.potions > 0 { " HP is full, so save Z - a potion now would be wasted." } else { "" }
                    "Hint: the ${goal_name} are still in the dark. Nearest unexplored ground is ${compass_dir(m.px, m.py, dark.x, dark.y)}, about ${dark.dist.to_str()} steps - explore dark edges, or F to reveal the floor.${full_note}"
                } else {
                    "Hint: this floor is fully explored - head for the ${goal_action}."
                }
        }
    }
}

strip_brackets : Str -> Str
strip_brackets = |text| {
    bs = Str.to_utf8(text)
    first_b = List.first(bs) ?? 0
    last_b = List.last(bs) ?? 0
    if first_b == 91 and last_b == 93 and List.len(bs) >= 3 {
        trim_ascii(RocText.text_of(List.drop_last(List.drop_first(bs, 1), 1)))
    } else {
        text
    }
}

## Button labels typed verbatim (and close synonyms) canonicalise to the
## same action/tape byte as the button itself, so no declared label is dead.
canonical_cmd : Str -> Str
canonical_cmd = |cmd|
    if cmd == "w up" or cmd == "move north" or cmd == "go north" or cmd == "go up" { "w" }
    else if cmd == "a left" or cmd == "move west" or cmd == "go west" or cmd == "go left" { "a" }
    else if cmd == "s down" or cmd == "move south" or cmd == "go south" or cmd == "go down" { "s" }
    else if cmd == "d right" or cmd == "move east" or cmd == "go east" or cmd == "go right" { "d" }
    else if cmd == "x wait/stairs" or cmd == "wait/stairs" { "x" }
    else if cmd == "z potion" { "z" }
    else if cmd == "f scroll" { "f" }
    else if cmd == "g guard" { "g" }
    else if cmd == "hint hint" { "hint" }
    else if cmd == "v difficulty: easy" or cmd == "v difficulty: normal" or cmd == "v difficulty: hard" { "v" }
    else if cmd == "difficulty: easy" or cmd == "difficulty easy" { "easy" }
    else if cmd == "difficulty: normal" or cmd == "difficulty normal" { "normal" }
    else if cmd == "difficulty: hard" or cmd == "difficulty hard" { "hard" }
    else if cmd == "n next depth" { "n" }
    else if cmd == "reset replay" or cmd == "replay" or cmd == "reset retry same dungeon" or cmd == "retry same dungeon" or cmd == "retry" { "reset" }
    else if cmd == "new fresh seed" or cmd == "fresh seed" { "new" }
    else if cmd == "help help" { "help" }
    else if cmd == "take take" { "take" }
    else if cmd == "descend stairs" { "descend" }
    else if cmd == "claim amulet" or cmd == "take amulet" { "claim" }
    else { cmd }

update : Model, U64, Str -> Model
update = |m, _pid, raw| {
    # Case-insensitive; every alias funnels into the same canonical tape byte
    # (w/a/s/d/x/z/f, plus n next depth and new g guard / t take), so
    # legacy snapshots stay compatible; help spends no turn/tape, hint
    # banks capped score debt instead of a turn.
    cmd = canonical_cmd(strip_brackets(lower_ascii(trim_ascii(raw))))
    if cmd == "reset" or cmd == "restart" or cmd == "again" {
        # Restart keeps difficulty and hint debt (never a refund).
        restart_preserving(m, m.seed, m.difficulty)
    } else if cmd == "new" or cmd == "new game" or cmd == "fresh" {
        restart_preserving(m, if m.seed == 18446744073709551615 { 0 } else { m.seed + 1 }, m.difficulty)
    } else if cmd == "" {
        { ..m, notice: "No command entered - type help for controls or hint for guidance. No turn spent." }
    } else if is_help_cmd(cmd) {
        { ..m, notice: help_text }
    } else if is_hint_cmd(cmd) {
        if hints_left(m) == 0 {
            { ..m, notice: "Hint budget exhausted (${hint_cap.to_str()}/${hint_cap.to_str()} used) - no more hints; help is still free and the debt already banked survives reset/new." }
        } else {
            hinted = { ..m, hints_used: m.hints_used + 1 }
            { ..hinted, notice: "${hint_text(hinted)} (Hint ${hinted.hints_used.to_str()}/${hint_cap.to_str()}: -${hint_cost.to_str()} score debt, survives reset/new.)" }
        }
    } else if is_next_cmd(cmd) and m.phase == "won" {
        if List.len(m.tape) >= max_tape {
            { ..m, notice: "Tape full - this run cannot record a next Depth. Press reset or new." }
        } else {
            next_depth(m)
        }
    } else if m.phase == "won" {
        { ..m, notice: "Amulet claimed! Press N for the next Depth, reset to replay, or new for a fresh seed." }
    } else if m.phase == "lost" {
        { ..m, notice: "Permadeath. Press reset to retry this dungeon, or new for a fresh seed." }
    } else if List.len(m.tape) >= max_tape {
        { ..m, notice: "Tape full (${max_tape.to_str()} actions) - run ended. Press reset or new." }
    } else if is_next_cmd(cmd) {
        { ..m, notice: "Next Depth unlocks after claiming the Amulet (*) on Floor 5." }
    } else if is_diff_cmd(cmd) and m.ticks > 0 {
        { ..m, notice: "Difficulty is locked once you move - reset to change it." }
    } else if cmd == "v" or cmd == "difficulty" {
        restart_preserving(m, m.seed, 1 + m.difficulty % 3)
    } else if cmd == "difficulty 1" or cmd == "easy" {
        restart_preserving(m, m.seed, 1)
    } else if cmd == "difficulty 2" or cmd == "normal" {
        restart_preserving(m, m.seed, 2)
    } else if cmd == "difficulty 3" or cmd == "hard" {
        restart_preserving(m, m.seed, 3)
    } else if cmd == "w" or cmd == "k" or cmd == "move n" or cmd == "up" or cmd == "arrowup" or cmd == "north" {
        try_move(m, 0, -1, 119)
    } else if cmd == "s" or cmd == "j" or cmd == "move s" or cmd == "down" or cmd == "arrowdown" or cmd == "south" {
        try_move(m, 0, 1, 115)
    } else if cmd == "a" or cmd == "h" or cmd == "move w" or cmd == "left" or cmd == "arrowleft" or cmd == "west" {
        try_move(m, -1, 0, 97)
    } else if cmd == "d" or cmd == "l" or cmd == "move e" or cmd == "right" or cmd == "arrowright" or cmd == "east" {
        try_move(m, 1, 0, 100)
    } else if cmd == "wait" or cmd == "." {
        try_wait_pure(m)
    } else if cmd == "descend" or cmd == "stairs" {
        if m.px == m.stairs_x and m.py == m.stairs_y and m.floor < max_floors {
            try_wait_or_descend(m)
        } else if m.floor == max_floors {
            { ..m, notice: "No stairs on Floor 5 - claim the Amulet (*) instead. No turn spent." }
        } else {
            { ..m, notice: "You are not on the stairs (>) - no turn spent. Explore toward them, or type hint." }
        }
    } else if cmd == "claim" {
        if m.floor == max_floors and m.px == m.stairs_x and m.py == m.stairs_y {
            try_wait_or_descend(m)
        } else if m.floor < max_floors {
            { ..m, notice: "No Amulet on Floor ${m.floor.to_str()} - descend the stairs (>) to Floor 5 first. No turn spent." }
        } else {
            { ..m, notice: "You are not on the Amulet (*) - no turn spent. Reach it, slay the Warden (W), then claim." }
        }
    } else if cmd == "x" or cmd == ">" or cmd == "enter" {
        try_wait_or_descend(m)
    } else if cmd == "z" or cmd == "potion" or cmd == "use potion" or cmd == "heal" or cmd == "drink" {
        try_potion(m)
    } else if cmd == "f" or cmd == "scroll" or cmd == "use scroll" or cmd == "read" or cmd == "reveal" or cmd == "blink" {
        try_scroll(m)
    } else if cmd == "g" or cmd == "guard" or cmd == "defend" or cmd == "block" {
        try_guard(m)
    } else if cmd == "t" or cmd == "take" or cmd == "pickup" or cmd == "pick up" or cmd == "collect" or cmd == "grab" {
        try_take(m)
    } else {
        { ..m, notice: "Unknown command '${cmd}' - no turn spent. Use one exact button label or word (W/A/S/D, X, Z, F, G, take, hint, help, reset, new); extra words are not understood." }
    }
}

## Pure app: literal empty wants object (NEVER calls RunEnvelope.encode_wants).
wants : Model -> Str
wants = |_m| "{}"

# --- rendering -------------------------------------------------------------

diff_label : U64 -> Str
diff_label = |d| if d == 1 { "Easy" } else if d == 2 { "Normal" } else { "Hard" }

pickup_glyph : Pickup -> Str
pickup_glyph = |p|
    if p.kind == 0 { "$" }
    else if p.kind == 1 { "!" }
    else if p.kind == 2 { "?" }
    else if p.kind == 3 or p.kind == 4 { "+" }
    else if p.revealed { "^" }
    else { "." }

render_cell : Model, U64, U64 -> Str
render_cell = |m, x, y| {
    idx = cell_idx(x, y)
    vis = (List.get(m.visible, idx) ?? 0) == 1
    exp = (List.get(m.explored, idx) ?? 0) == 1
    t = tile_at(m.tiles, x, y)
    if x == m.px and y == m.py {
        "@"
    } else if vis {
        match monster_at(m.monsters, x, y) {
            Ok(mon) => monster_glyph(mon)
            Err(_) => {
                match List.first(List.keep_if(m.pickups, |p| p.x == x and p.y == y)) {
                    Ok(p) => pickup_glyph(p)
                    Err(_) =>
                        if t == tile_wall { "#" }
                        else if t == tile_stairs { ">" }
                        else if t == tile_amulet { "*" }
                        else { "." }
                }
            }
        }
    } else if exp {
        # Explored memory (fog of war): monsters & hidden traps are concealed!
        if t == tile_wall { "#" }
        else if t == tile_stairs { ">" }
        else if t == tile_amulet { "*" }
        else if List.any(m.pickups, |p| p.x == x and p.y == y and (p.kind == 3 or p.kind == 4)) { "+" }
        else { "," }
    } else {
        " "
    }
}

goal_line : Model -> Str
goal_line = |m|
    if m.phase == "won" {
        "*** VICTORY - Amulet claimed on Depth ${(m.depth + 1).to_str()}! Final score ${compute_score(m).to_str()} - Grade ${grade_letter(m)} ***"
    } else if m.phase == "lost" {
        "*** PERMADEATH on Floor ${m.floor.to_str()}/${max_floors.to_str()}, Depth ${(m.depth + 1).to_str()} - score ${compute_score(m).to_str()} - Grade ${grade_letter(m)} ***"
    } else if m.floor < max_floors {
        "GOAL: reach the stairs (>) on Floor ${m.floor.to_str()}/${max_floors.to_str()} - descending banks +250 score; claim the Amulet (*) on Floor 5. Foes left here: ${List.len(m.monsters).to_str()}"
    } else if has_living_warden(m.monsters) {
        "GOAL: slay the Depth Warden (W), then claim the Amulet (*). Foes left here: ${List.len(m.monsters).to_str()}"
    } else {
        "GOAL: claim the Amulet (*) to win Depth ${(m.depth + 1).to_str()}!"
    }

warning_line : Model -> Str
warning_line = |m| {
    if m.phase != "in_progress" {
        ""
    } else {
        low_hp = if m.hp * 4 <= m.max_hp {
            if m.potions > 0 { "!! DANGER LOW HP - press Z to drink a potion !!" }
            else if m.scrolls > 0 { "!! DANGER LOW HP, no potions - F scroll to escape !!" }
            else { "!! DANGER LOW HP - find a ! potion !!" }
        } else {
            ""
        }
        surrounded = if count_adjacent_monsters(m) >= 2 {
            if m.scrolls > 0 { "!! DANGER SURROUNDED - F scroll blinks to safety !!" } else { "!! DANGER SURROUNDED - break away !!" }
        } else {
            ""
        }
        archer = if List.any(m.monsters, |mon| mon.kind == 2 and archer_can_shoot(m.tiles, mon, m.px, m.py)) {
            "!! DANGER Archer has a shot - break line of sight !!"
        } else {
            ""
        }
        on_goal = if m.px == m.stairs_x and m.py == m.stairs_y {
            if m.floor < max_floors { "On the stairs (>) - press X to descend!" }
            else if has_living_warden(m.monsters) { "On the Amulet (*) - defeat the Warden (W) first!" }
            else { "On the Amulet (*) - press X to claim it!" }
        } else {
            ""
        }
        tape_warn = if List.len(m.tape) >= 1700 {
            "Tape ${List.len(m.tape).to_str()}/${max_tape.to_str()} - run ends at the cap; reset/new after."
        } else {
            ""
        }
        worst_hit = List.fold(m.monsters, 0, |best, mon| {
            threatens = mon.hp > 0 and mon.revealed
                and (manhattan(mon.x, mon.y, m.px, m.py) == 1 or (mon.kind == 2 and archer_can_shoot(m.tiles, mon, m.px, m.py)))
            dmg = if mon.atk > m.def { mon.atk - m.def } else { 1 }
            if threatens and dmg > best { dmg } else { best }
        })
        lethal = if worst_hit > 0 and m.hp <= worst_hit {
            "!! DANGER next hit could kill you - heal (Z), guard (G), scroll (F) or flee !!"
        } else {
            ""
        }
        parts = List.keep_if([lethal, low_hp, surrounded, archer, on_goal, tape_warn], |part| part != "")
        Str.join_with(parts, "  ")
    }
}

## Declared actions for this state, as a verbatim Buttons: row. Only actions
## valid right now are declared (no Z/F with empty stock, no hint when the
## budget is spent, no V after moving); every label types verbatim.
button_row : Model -> Str
button_row = |m| {
    hint_btn = if hints_left(m) > 0 { " [hint Hint]" } else { "" }
    if m.phase == "won" {
        next_btn = if List.len(m.tape) >= max_tape { "" } else { "[N Next Depth] " }
        Str.join_with(["Buttons: ", next_btn, "[reset Replay] [new Fresh Seed]", hint_btn, " [help Help]"], "")
    } else if m.phase == "lost" {
        Str.join_with(["Buttons: [reset Retry Same Dungeon] [new Fresh Seed]", hint_btn, " [help Help]"], "")
    } else if List.len(m.tape) >= max_tape {
        Str.join_with(["Buttons: [reset Replay] [new Fresh Seed]", hint_btn, " [help Help]"], "")
    } else {
        z_btn = if m.potions > 0 { " [Z Potion]" } else { "" }
        f_btn = if m.scrolls > 0 { " [F Scroll]" } else { "" }
        v_btn = if m.ticks == 0 { " [V Difficulty: ${diff_label(m.difficulty)}]" } else { "" }
        loot_btn = if List.any(m.pickups, |pk| pk.x == m.px and pk.y == m.py and pk.kind != 5) { " [take Take]" } else { "" }
        Str.join_with([
            "Buttons: [W Up] [A Left] [S Down] [D Right] [X Wait/Stairs]",
            z_btn,
            f_btn,
            " [G Guard]",
            hint_btn,
            v_btn,
            " [reset] [help Help]",
            loot_btn,
        ], "")
    }
}

view : Model -> Str
view = |m| {
    score = compute_score(m)
    hdr = "ROGUE FOV  F${m.floor.to_str()}/${max_floors.to_str()}  ${diff_label(m.difficulty)}  DEPTH ${(m.depth + 1).to_str()}  HP ${m.hp.to_str()}/${m.max_hp.to_str()}  ATK ${m.atk.to_str()}  DEF ${m.def.to_str()}"
    sub = "LVL ${m.level.to_str()}  XP ${m.xp.to_str()}/${(m.level * 40).to_str()}  GOLD ${m.gold.to_str()}  POT ${m.potions.to_str()}  SCR ${m.scrolls.to_str()}  KILLS ${m.kills.to_str()}  FOES ${List.len(m.monsters).to_str()}  SCORE ${score.to_str()}  HINT ${hints_left(m).to_str()}/${hint_cap.to_str()}  T${m.ticks.to_str()}"
    rows = List.map(RocList.indices(map_h), |y|
        Str.join_with(List.map(RocList.indices(map_w), |x| render_cell(m, x, y)), ""),
    )
    warn = warning_line(m)
    tail0 = [m.notice, goal_line(m)]
    tail1 = if warn == "" { tail0 } else { List.append(tail0, warn) }
    tail2 = if m.ticks == 0 and m.phase == "in_progress" {
        List.append(tail1, "WASD/hjkl/arrows move/atk  X wait/stairs  Z potion  F scroll  G guard  take loot  hint/help free  V difficulty")
    } else {
        tail1
    }
    Str.join_with(List.concat([hdr, sub], List.concat(rows, List.append(tail2, button_row(m)))), "\n")
}

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

# --- records (id.run/v1 + app_result + RunGraph + persistence_hint) --------

persistence_hint : Model -> Str
persistence_hint = |m| if m.floor >= 2 { "pinned_permanent" } else { "auto_saved" }

graph_proposal : Model, U64, Str -> Str
graph_proposal = |m, score, cohort| {
    run_id = "rfd-${m.seed.to_str()}-${m.difficulty.to_str()}"
    header_json = match RunGraph.plan_run_header({
        run_id,
        app_id: "rogue-fov-dungeon",
        build_sha256: "pure-v1",
        seed: m.seed,
        cohort,
        offline: Bool.False,
        started_at: 0,
    }) {
        Ok(j) => j
        Err(_) => "{}"
    }
    if m.phase == "won" or m.phase == "lost" {
        match RunGraph.plan_leaderboard_entry({
            app_id: "rogue-fov-dungeon",
            run_id,
            player_id: "p1",
            cohort,
            score,
            metric: "score",
            provenance: "verified",
            next_tick_assisted: Bool.False,
        }) {
            Ok(j) => j
            Err(_) => header_json
        }
    } else {
        header_json
    }
}

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty == 1 { "easy" } else if m.difficulty == 3 { "hard" } else { "normal" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    score = compute_score(m)
    cohort = "diff-${m.difficulty.to_str()}"
    hash = state_hash(m)
    hint = persistence_hint(m)
    ms_bool = if m.milestone { "true" } else { "false" }
    summary = "Rogue FOV Dungeon ${m.phase} on Floor ${m.floor.to_str()}/${max_floors.to_str()}, score ${score.to_str()}"
    app_result = Str.join_with([
        "{\"app_id\":\"rogue-fov-dungeon\"",
        "\"result_kind\":\"score\"",
        "\"metric\":\"score\"",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"provenance\":\"verified\"",
        "\"leaderboard_eligible\":true",
        "\"players\":[\"p1\"]",
        "\"score\":${score.to_str()}",
        "\"outcome\":${Line.json_quote(m.phase)}",
        "\"summary\":${Line.json_quote(summary)}}",
    ], ",")
    gp = graph_proposal(m, score, cohort)
    Str.join_with([
        "{\"run_schema\":\"id.run/v1\"",
        "\"seed\":${m.seed.to_str()}",
        "\"tick\":${m.ticks.to_str()}",
        "\"seq\":${m.seq.to_str()}",
        "\"round\":${m.floor.to_str()}",
        "\"paused\":false",
        "\"last_step_mode\":\"play\"",
        "\"next_tick_assisted\":false",
        "\"adjusted\":false",
        "\"offline\":false",
        "\"cohort\":${Line.json_quote(cohort)}",
        "\"ranked\":true",
        "\"difficulty\":${m.difficulty.to_str()}",
        "\"floor\":${m.floor.to_str()}",
        "\"depth\":${(m.depth + 1).to_str()}",
        "\"tape\":${List.len(m.tape).to_str()}",
        "\"floors\":${max_floors.to_str()}",
        "\"hp\":${m.hp.to_str()}",
        "\"max_hp\":${m.max_hp.to_str()}",
        "\"atk\":${m.atk.to_str()}",
        "\"def\":${m.def.to_str()}",
        "\"level\":${m.level.to_str()}",
        "\"xp\":${m.xp.to_str()}",
        "\"gold\":${m.gold.to_str()}",
        "\"potions\":${m.potions.to_str()}",
        "\"scrolls\":${m.scrolls.to_str()}",
        "\"kills\":${m.kills.to_str()}",
        "\"score\":${score.to_str()}",
        "\"grade\":${Line.json_quote(grade_letter(m))}",
        "\"hints_used\":${m.hints_used.to_str()}",
        "\"phase\":${Line.json_quote(m.phase)}",
        "\"monsters_alive\":${List.len(m.monsters).to_str()}",
        "\"persistence_hint\":${Line.json_quote(hint)}",
        "\"autosave_milestone\":${ms_bool}",
        "\"state_hash\":${Line.json_quote(hash)}",
        "\"app_result\":${app_result}",
        "\"graph_proposal\":${Line.json_quote(gp)}}",
    ], ",")
}

# --- compact verified snapshot (RFD1|<seed>|<diff>|<hash16>|<tape>[|h<n>]) -

snapshot : Model -> Str
snapshot = |m| {
    hash = state_hash(m)
    tape_str = RocText.text_of(m.tape)
    base = "RFD1|${m.seed.to_str()}|${m.difficulty.to_str()}|${hash}|${tape_str}"
    # Additive suffix only when hint debt exists, so no-hint (legacy)
    # snapshots stay byte-identical to the original RFD1 format.
    if m.hints_used > 0 {
        "${base}|h${m.hints_used.to_str()}"
    } else {
        base
    }
}

split_byte : List(U8), U8 -> List(List(U8))
split_byte = |bytes, sep| {
    st = List.fold(bytes, { cur: [], out: [] }, |acc, b|
        if b == sep {
            { cur: [], out: List.append(acc.out, acc.cur) }
        } else {
            { ..acc, cur: List.append(acc.cur, b) }
        },
    )
    List.append(st.out, st.cur)
}

parse_u64_bytes : List(U8) -> Try(U64, [Bad])
parse_u64_bytes = |bs| {
    n = List.len(bs)
    if n == 0 or n > 20 {
        Err(Bad)
    } else if n > 1 and (List.get(bs, 0) ?? 0) == 48 {
        Err(Bad)
    } else {
        List.fold_until(bs, Ok(0), |acc, b| match acc {
            Err(e) => Break(Err(e))
            Ok(v) =>
                if b < 48 or b > 57 {
                    Break(Err(Bad))
                } else {
                    d = U8.to_u64(b - 48)
                    if v > (18446744073709551615 - d) / 10 {
                        Break(Err(Bad))
                    } else {
                        Continue(Ok(v * 10 + d))
                    }
                }
        })
    }
}

is_lower_hex : List(U8) -> Bool
is_lower_hex = |bs| List.all(bs, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))

is_valid_tape_byte : U8 -> Bool
is_valid_tape_byte = |b|
    # w/a/s/d/x/z/f/n are the legacy bytes; g (guard), t (take) and '.'
    # (pure wait) are new verbs old tapes could never contain, so legacy
    # snapshots still verify.
    b == 119 or b == 97 or b == 115 or b == 100 or b == 120 or b == 122 or b == 102 or b == 110
    or b == 103 or b == 116 or b == 46

parse_hint_field : List(U8) -> Try(U64, [Bad])
parse_hint_field = |bs| {
    if (List.first(bs) ?? 0) != 104 {
        Err(Bad)
    } else {
        match parse_u64_bytes(List.drop_first(bs, 1)) {
            Ok(n) if n >= 1 and n <= hint_cap => Ok(n)
            _ => Err(Bad)
        }
    }
}

restore_parts : List(U8), List(U8), List(U8), List(U8), List(U8), U64 -> Model
restore_parts = |magic_b, seed_b, diff_b, hash_b, tape_b, hints| {
    if magic_b != [82, 70, 68, 49]
        or List.len(hash_b) != 16
        or !is_lower_hex(hash_b)
        or List.len(tape_b) > max_tape
        or !List.all(tape_b, is_valid_tape_byte)
    {
        init(0)
    } else {
        match (parse_u64_bytes(seed_b), parse_u64_bytes(diff_b)) {
            (Ok(seed), Ok(diff)) if diff >= 1 and diff <= 3 => {
                replayed = List.fold(tape_b, start(seed, diff), |st, b| update(st, 1, RocText.text_of([b])))
                with_hints = { ..replayed, hints_used: hints }
                expected_hash = RocText.text_of(hash_b)
                if state_hash(with_hints) == expected_hash and with_hints.tape == tape_b {
                    with_hints
                } else {
                    init(0)
                }
            }
            _ => init(0)
        }
    }
}

restore : Str -> Model
restore = |raw| {
    bytes = Str.to_utf8(raw)
    if List.len(bytes) > 2047 {
        init(0)
    } else {
        parts = split_byte(bytes, 124)
        match parts {
            # Legacy 5-field snapshots (no hint debt) restore byte-identically.
            [magic_b, seed_b, diff_b, hash_b, tape_b] =>
                restore_parts(magic_b, seed_b, diff_b, hash_b, tape_b, 0)
            [magic_b, seed_b, diff_b, hash_b, tape_b, hint_b] =>
                match parse_hint_field(hint_b) {
                    Ok(hints) => restore_parts(magic_b, seed_b, diff_b, hash_b, tape_b, hints)
                    Err(_) => init(0)
                }
            _ => init(0)
        }
    }
}

# --- tests (>= 28 real expects) --------------------------------------------

## BFS reachability helper to verify stairs/amulet reachable on every seed & floor.
bfs_reaches : List(U8), U64, U64, U64, U64 -> Bool
bfs_reaches = |tiles, sx, sy, tx, ty| {
    start_i = cell_idx(sx, sy)
    target_i = cell_idx(tx, ty)
    visited0 = set_u8(List.repeat(0, map_cells), start_i, 1)
    bfs_loop(tiles, [start_i], visited0, target_i, 0)
}

bfs_loop : List(U8), List(U64), List(U8), U64, U64 -> Bool
bfs_loop = |tiles, queue, visited, target, steps| {
    if steps > map_cells {
        Bool.False
    } else {
        match List.first(queue) {
            Err(_) => Bool.False
            Ok(cur) =>
                if cur == target {
                    Bool.True
                } else {
                    cx = cur % map_w
                    cy = cur / map_w
                    nbrs = [
                        if cx > 0 { [cell_idx(cx - 1, cy)] } else { [] },
                        if cx + 1 < map_w { [cell_idx(cx + 1, cy)] } else { [] },
                        if cy > 0 { [cell_idx(cx, cy - 1)] } else { [] },
                        if cy + 1 < map_h { [cell_idx(cx, cy + 1)] } else { [] },
                    ]
                    flat = List.fold(nbrs, [], List.concat)
                    stepped = List.fold(flat, { q: List.drop_first(queue, 1), v: visited }, |acc, ni| {
                        if (List.get(acc.v, ni) ?? 1) == 0 and is_walkable(List.get(tiles, ni) ?? tile_wall) {
                            { q: List.append(acc.q, ni), v: set_u8(acc.v, ni, 1) }
                        } else {
                            acc
                        }
                    })
                    bfs_loop(tiles, stepped.q, stepped.v, target, steps + 1)
                }
        }
    }
}

floor_connected : U64, U64 -> Bool
floor_connected = |seed, floor| {
    f = setup_floor(seed, floor, 2)
    List.len(f.rooms) >= 4
    and List.len(f.rooms) <= 6
    and bfs_reaches(f.tiles, f.px, f.py, f.stairs_x, f.stairs_y)
}

play_keys : Model, Str -> Model
play_keys = |m, keys| List.fold(Str.to_utf8(keys), m, |st, b| update(st, 1, RocText.text_of([b])))

# 1-5: Procedural 5-floor room connectivity on seeds 0, 1, 7, 42, 99
expect List.all([1, 2, 3, 4, 5], |fl| floor_connected(0, fl))
expect List.all([1, 2, 3, 4, 5], |fl| floor_connected(1, fl))
expect List.all([1, 2, 3, 4, 5], |fl| floor_connected(7, fl))
expect List.all([1, 2, 3, 4, 5], |fl| floor_connected(42, fl))
expect List.all([1, 2, 3, 4, 5], |fl| floor_connected(99, fl))

# 6: Pure app wants literal "{}"
expect wants(init(0)) == "{}" and wants(init(42)) == "{}"

# 7: Shadowcast FOV blocks sight behind solid walls and preserves symmetry
expect {
    # Open strip with a wall barrier at x=5 across all y
    open_tiles = List.repeat(tile_floor, map_cells)
    walled = List.fold(RocList.indices(map_h), open_tiles, |acc, y| set_u8(acc, cell_idx(5, y), tile_wall))
    fov_l = compute_fov(walled, 3, 5)
    fov_r = compute_fov(walled, 7, 5)
    # Wall at (5,5) is visible from (3,5), but tile (6,5) behind it is NOT visible
    (List.get(fov_l, cell_idx(5, 5)) ?? 0) == 1
    and (List.get(fov_l, cell_idx(6, 5)) ?? 0) == 0
    and (List.get(fov_r, cell_idx(4, 5)) ?? 0) == 0
    and has_los(walled, 3, 5, 4, 6) == has_los(walled, 4, 6, 3, 5)
}

# 8: Fog memory retains explored walls/floor while hiding monsters outside current FOV
expect {
    m0 = init(0)
    # Put a goblin on an explored-but-unseen cell
    hidden_g = spawn_monster(99, 1, 22, 12, 1, 2)
    m1 = {
        ..m0,
        tiles: set_u8(m0.tiles, cell_idx(22, 12), tile_floor),
        visible: set_u8(m0.visible, cell_idx(22, 12), 0),
        explored: set_u8(m0.explored, cell_idx(22, 12), 1),
        monsters: [hidden_g],
    }
    render_cell(m1, 22, 12) == ","
}

# 9: Visible tile displays monster glyph
expect {
    m0 = init(0)
    vis_g = spawn_monster(99, 1, 10, 5, 1, 2)
    m1 = {
        ..m0,
        tiles: set_u8(m0.tiles, cell_idx(10, 5), tile_floor),
        visible: set_u8(m0.visible, cell_idx(10, 5), 1),
        explored: set_u8(m0.explored, cell_idx(10, 5), 1),
        monsters: [vis_g],
    }
    render_cell(m1, 10, 5) == "g"
}

# 10: Fixed initiative ordering: Rat(1) < Goblin(2) < Archer(3) < Mimic(4)
expect {
    unsorted = [
        spawn_monster(10, 3, 5, 5, 3, 2),
        spawn_monster(11, 1, 6, 5, 3, 2),
        spawn_monster(12, 0, 7, 5, 3, 2),
        spawn_monster(13, 2, 8, 5, 3, 2),
    ]
    ordered = sort_monsters(unsorted)
    List.map(ordered, |mon| mon.kind) == [0, 1, 2, 3]
}

# 11: 1-tick-per-action invariant (wait consumes 1 tick; invalid command
# consumes 0 and only changes the notice - same ticks, tape, and hash)
expect {
    m0 = init(0)
    m1 = update(m0, 1, "x")
    m2 = update(m1, 1, "unknown_cmd")
    m1.ticks == 1 and m2.ticks == 1 and m2.tape == m1.tape
    and state_hash(m2) == state_hash(m1)
    and Str.contains(m2.notice, "Unknown command")
}

# 12: Difficulty toggle `v` works pre-play (2 -> 3 -> 1 -> 2) and locks after tick 1
expect {
    m0 = init(0)
    hard = update(m0, 1, "v")
    easy = update(hard, 1, "v")
    norm = update(easy, 1, "v")
    played = update(m0, 1, "x")
    after_v = update(played, 1, "v")
    hard.difficulty == 3 and hard.max_hp == 14
    and easy.difficulty == 1 and easy.max_hp == 24
    and norm.difficulty == 2
    and after_v.difficulty == 2
}

# 13: Bump-attack kills Rat, awards gold/XP, increments kills
expect {
    m0 = init(0)
    rat = spawn_monster(50, 0, m0.px + 1, m0.py, 1, 2)
    m1 = { ..m0, tiles: set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_floor), monsters: [rat], pickups: [] }
    m2 = update(m1, 1, "d")
    m2.kills == 1 and m2.gold == 10 and m2.xp == 10 and List.is_empty(m2.monsters)
}

# 14: XP level-up grants +3 max_hp and +1 atk
expect {
    m0 = init(0)
    leveled = apply_xp(m0, 40)
    leveled.level == 2 and leveled.max_hp == m0.max_hp + 3 and leveled.atk == m0.atk + 1
}

# 15: Mimic starts disguised as '$' and reveals when player enters Manhattan distance <= 2
expect {
    m0 = init(0)
    mimic = spawn_monster(60, 3, m0.px + 2, m0.py, 3, 2)
    m1 = {
        ..m0,
        tiles: set_u8(set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_floor), cell_idx(m0.px + 2, m0.py), tile_floor),
        monsters: [mimic],
        pickups: [],
    }
    disguised_glyph = monster_glyph(mimic)
    m2 = update(m1, 1, "x")
    rev = match List.first(m2.monsters) {
        Ok(mon) => mon.revealed
        Err(_) => Bool.False
    }
    disguised_glyph == "$" and rev
}

# 16: Skeleton Archer shoots cardinal LOS arrow from range 3
expect {
    m0 = init(0)
    t1 = set_u8(set_u8(set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_floor), cell_idx(m0.px + 2, m0.py), tile_floor), cell_idx(m0.px + 3, m0.py), tile_floor)
    archer = spawn_monster(70, 2, m0.px + 3, m0.py, 2, 2)
    m1 = { ..m0, tiles: t1, monsters: [archer], pickups: [] }
    m2 = update(m1, 1, "x")
    m2.hp == m0.hp - 2 and Str.contains(m2.notice, "Archer fires")
}

# 17: Potion heals +8 capped at max_hp and consumes 1 potion
expect {
    m0 = init(0)
    hurt = { ..m0, hp: 5, monsters: [] }
    healed = update(hurt, 1, "z")
    full_hurt = { ..m0, hp: 16, monsters: [] }
    capped = update(full_hurt, 1, "z")
    healed.hp == 13 and healed.potions == 0 and capped.hp == 18
}

# 18: Scroll reveals full floor, traps, and mimics, and blinks if surrounded by >= 2 monsters
expect {
    m0 = init(0)
    r1 = spawn_monster(80, 0, m0.px + 1, m0.py, 1, 2)
    r2 = spawn_monster(81, 0, m0.px - 1, m0.py, 1, 2)
    m1 = { ..m0, monsters: [r1, r2] }
    m2 = update(m1, 1, "f")
    m2.scrolls == 0
    and List.all(m2.explored, |e| e == 1)
    and List.all(m2.pickups, |p| p.revealed)
    and (m2.px != m0.px or m2.py != m0.py)
}

# 19: Trap triggers damage and removes trap
expect {
    m0 = init(0)
    tx = m0.px + 1
    ty = m0.py
    trap = { x: tx, y: ty, kind: 5, value: 2, revealed: Bool.False }
    m1 = { ..m0, tiles: set_u8(m0.tiles, cell_idx(tx, ty), tile_floor), monsters: [], pickups: [trap] }
    m2 = update(m1, 1, "d")
    m2.hp == m0.hp - 2 and List.is_empty(m2.pickups)
}

# 20: Shrine boosts ATK or DEF
expect {
    m0 = init(0)
    tx = m0.px + 1
    ty = m0.py
    shrine = { x: tx, y: ty, kind: 3, value: 1, revealed: Bool.True }
    m1 = { ..m0, tiles: set_u8(m0.tiles, cell_idx(tx, ty), tile_floor), monsters: [], pickups: [shrine] }
    m2 = update(m1, 1, "d")
    m2.atk == m0.atk + 1
}

# 21: Stairs descent upgrades floor to 2, sets milestone=True, and upgrades persistence_hint to "pinned_permanent"
expect {
    m0 = init(0)
    on_stairs = { ..m0, px: m0.stairs_x, py: m0.stairs_y, monsters: [] }
    m2 = update(on_stairs, 1, "x")
    persistence_hint(m0) == "auto_saved"
    and m2.floor == 2
    and m2.milestone == Bool.True
    and persistence_hint(m2) == "pinned_permanent"
}

# 22: Floor 5 Depth Warden guards Amulet; defeating Warden lets player claim Amulet and win
expect {
    f5 = setup_floor(7, 5, 2)
    base = { ..init(7), floor: 5, tiles: f5.tiles, px: f5.stairs_x, py: f5.stairs_y, stairs_x: f5.stairs_x, stairs_y: f5.stairs_y, monsters: f5.monsters }
    blocked = update(base, 1, "x")
    cleared = update({ ..base, monsters: [] }, 1, "x")
    has_living_warden(f5.monsters)
    and blocked.phase == "in_progress"
    and cleared.phase == "won"
    and cleared.milestone == Bool.True
    and compute_score(cleared) >= 1000
}

# 23: Permadeath locks state until reset
expect {
    m0 = init(0)
    goblin = spawn_monster(90, 1, m0.px + 1, m0.py, 1, 2)
    dying = { ..m0, hp: 1, tiles: set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_floor), monsters: [goblin] }
    dead = update(dying, 1, "x")
    after_move = update(dead, 1, "w")
    restarted = update(dead, 1, "reset")
    dead.phase == "lost" and dead.hp == 0
    and after_move.phase == "lost" and after_move.ticks == dead.ticks and after_move.tape == dead.tape
    and Str.contains(after_move.notice, "reset")
    and restarted == init(0)
}

# 24: Line commands match single-key actions; wait is pure wait (tape '.'),
# distinct from x (wait-or-use-goal, tape 'x') even off the goal
expect {
    m0 = init(3)
    update(m0, 1, "wait").tape == [46]
    and update(m0, 1, "x").tape == [120]
    and update(m0, 1, "wait").ticks == 1
    and update(m0, 1, "potion") == update(m0, 1, "z")
    and update(m0, 1, "scroll") == update(m0, 1, "f")
    and update(m0, 1, "difficulty 1") == start(3, 1)
}

# 25: Deterministic replay & snapshot/restore round-trip at tick N continues identically
expect {
    m1 = play_keys(init(7), "xxdawsfzx")
    snap = snapshot(m1)
    restored = restore(snap)
    cont1 = play_keys(m1, "wsadx")
    cont2 = play_keys(restored, "wsadx")
    restored == m1 and cont1 == cont2 and Str.count_utf8_bytes(snap) < 2048
}

# 26: Tamper / malformed / corrupt checksum snapshot rejection fails closed to init(0)
expect {
    snap = snapshot(play_keys(init(7), "xx"))
    restore("bad") == init(0)
    and restore("RFD1|7|2|0000000000000000|xx") == init(0)
    and restore("RFD1|7|9|0000000000000000|") == init(0)
    and restore("${snap}q") == init(0)
}

# 27: records() emits exact id.run/v1, persistence_hint, app_result, and RunGraph proposal
expect {
    rec = records(init(0))
    Str.contains(rec, "\"run_schema\":\"id.run/v1\"")
    and Str.contains(rec, "\"persistence_hint\":\"auto_saved\"")
    and Str.contains(rec, "\"app_id\":\"rogue-fov-dungeon\"")
    and Str.contains(rec, "\"result_kind\":\"score\"")
    and Str.contains(rec, "\"outcome\":\"in_progress\"")
    and Str.contains(rec, "id.run/v1:rogue-fov-dungeon")
}

# 28: view() renders header, player @, goal, live score, and declared buttons
expect {
    v = view(init(0))
    Str.contains(v, "ROGUE FOV  F1/5  Normal  DEPTH 1")
    and Str.contains(v, "@")
    and Str.contains(v, "SCORE 0")
    and Str.contains(v, "GOAL: reach the stairs")
    and Str.contains(v, "Buttons: [W Up]")
    and Str.contains(v, "[W Up] [A Left] [S Down] [D Right] [X Wait/Stairs] [Z Potion] [F Scroll]")
}

# 29: Aliases (hjkl, arrows, words, uppercase) are the same canonical actions/tape
expect {
    m0 = init(3)
    play_keys(m0, "hjkl") == play_keys(m0, "aswd")
    and play_keys(m0, "WASD") == play_keys(m0, "wasd")
    and update(m0, 1, "north") == update(m0, 1, "w")
    and update(m0, 1, "ArrowDown") == update(m0, 1, "s")
    and update(m0, 1, "west") == update(m0, 1, "a")
    and update(m0, 1, "east") == update(m0, 1, "d")
    and update(m0, 1, ".").tape == [46] and update(m0, 1, ".").ticks == 1
    and update(m0, 1, "heal") == update(m0, 1, "z")
    and update(m0, 1, "read") == update(m0, 1, "f")
    and update(m0, 1, "easy") == start(3, 1)
    and update(m0, 1, "hard") == start(3, 3)
}

# 30: No-op feedback spends no turn: wall bump, empty potion/scroll, locked difficulty
expect {
    m0 = init(0)
    walled = { ..m0, tiles: set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_wall), monsters: [] }
    bumped = update(walled, 1, "d")
    dry = update({ ..m0, potions: 0, scrolls: 0 }, 1, "z")
    dry2 = update({ ..m0, potions: 0, scrolls: 0 }, 1, "f")
    played = update(m0, 1, "x")
    locked = update(played, 1, "v")
    bumped.ticks == 0 and List.is_empty(bumped.tape) and Str.contains(bumped.notice, "Blocked by a wall")
    and dry.ticks == 0 and Str.contains(dry.notice, "No potions")
    and dry2.ticks == 0 and Str.contains(dry2.notice, "No scrolls")
    and locked.difficulty == 2 and locked.ticks == 1 and Str.contains(locked.notice, "locked")
}

# 31: Warnings: low HP, surrounded, on-stairs, archer shot
expect {
    m0 = init(0)
    low = { ..m0, hp: 3, monsters: [] }
    r1 = spawn_monster(80, 0, m0.px + 1, m0.py, 1, 2)
    r2 = spawn_monster(81, 0, m0.px - 1, m0.py, 1, 2)
    surrounded = { ..m0, monsters: [r1, r2] }
    on_stairs = { ..m0, px: m0.stairs_x, py: m0.stairs_y, monsters: [] }
    t1 = set_u8(set_u8(set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_floor), cell_idx(m0.px + 2, m0.py), tile_floor), cell_idx(m0.px + 3, m0.py), tile_floor)
    aimed = { ..m0, tiles: t1, monsters: [spawn_monster(70, 2, m0.px + 3, m0.py, 2, 2)] }
    Str.contains(view(low), "LOW HP")
    and Str.contains(view(surrounded), "SURROUNDED")
    and Str.contains(view(on_stairs), "press X to descend")
    and Str.contains(view(aimed), "Archer has a shot")
    and warning_line(m0) == ""
}

# 32: Deepest-reachable oracle - won state (as in #22) continues into Depth 2:
# score banked (no drop past the 1-tick penalty), healed, restocked, foes scaled.
# A scripted full clear is not asserted: layouts are seed-generated and no
# solver route is verified here, so this pins the win -> next-depth route.
expect {
    f5 = setup_floor(7, 5, 2)
    base = {
        ..init(7),
        floor: 5,
        ticks: 600,
        hp: 9,
        gold: 120,
        kills: 11,
        tiles: f5.tiles,
        px: f5.stairs_x,
        py: f5.stairs_y,
        stairs_x: f5.stairs_x,
        stairs_y: f5.stairs_y,
        monsters: [],
    }
    won = update(base, 1, "x")
    deeper = update(won, 1, "n")
    deeper_alias = update(won, 1, "next depth")
    won.phase == "won"
    and Str.contains(view(won), "[N Next Depth]")
    and deeper == deeper_alias
    and deeper.phase == "in_progress"
    and deeper.depth == 1 and deeper.floor == 1
    and deeper.hp == deeper.max_hp
    and deeper.potions == won.potions + 1 and deeper.scrolls == won.scrolls + 1
    and deeper.gold == won.gold + 1000 + won.hp * 25
    and compute_score(deeper) == compute_score(won)
    and List.all(deeper.monsters, |mon| mon.max_hp >= 3)
    and List.last(deeper.tape) == Ok(110)
    and Str.contains(view(deeper), "DEPTH 2")
    and Str.contains(records(deeper), "\"depth\":2")
}

# 33: Next depth is gated before the win; end-state buttons offer reset/new
expect {
    m0 = init(0)
    early = update(m0, 1, "n")
    lost = { ..m0, phase: "lost", hp: 0 }
    early.ticks == 0 and Str.contains(early.notice, "unlocks after claiming")
    and Str.contains(view(lost), "[reset Retry Same Dungeon] [new Fresh Seed]")
    and Str.contains(view(lost), "PERMADEATH")
}

# 34: Restart preserves difficulty; new advances the seed at same difficulty
expect {
    hard = start(5, 3)
    played = update(hard, 1, "x")
    update(played, 1, "reset") == hard
    and update(played, 1, "restart") == hard
    and update(played, 1, "new") == start(6, 3)
}

# 35: Tape cap is an explicit end (not a silent freeze) with reset/new escapes,
# and old-length tapes (<= 1200) still snapshot/restore identically
expect {
    m0 = init(0)
    capped = { ..m0, tape: List.repeat(120, max_tape) }
    stuck = update(capped, 1, "x")
    Str.contains(view(capped), "[reset Replay] [new Fresh Seed]")
    and stuck.ticks == capped.ticks and Str.contains(stuck.notice, "Tape full")
    and update(capped, 1, "reset") == init(0)
    and max_tape == 1900
    and restore(snapshot(play_keys(init(7), "xxdaws"))) == play_keys(init(7), "xxdaws")
}

# 36: Help/empty input are free; hint spends no turn/tape but banks capped
# score debt, navigates to explored stairs, never leaks unexplored ones
expect {
    m0 = init(0)
    hinted = update(m0, 1, "hint")
    helped = update(m0, 1, "help")
    blank = update(m0, 1, "  ")
    seen = { ..m0, explored: set_u8(m0.explored, cell_idx(m0.stairs_x, m0.stairs_y), 1), monsters: [], pickups: [] }
    seen_hint = update(seen, 1, "where")
    hinted.ticks == 0 and List.is_empty(hinted.tape) and hinted.hints_used == 1
    and Str.contains(hinted.notice, "Hint:") and Str.contains(hinted.notice, "-25 score debt")
    and Str.contains(helped.notice, "G guard") and Str.contains(helped.notice, "take collects")
    and Str.contains(blank.notice, "No command entered") and blank.ticks == 0
    and Str.contains(seen_hint.notice, "the stairs (>) lie")
    and Str.contains(view(m0), "[G Guard] [hint Hint]")
    and update(m0, 1, "?") == helped
}

# 37: Guard softens one foe phase then DEF restores; take collects loot a
# blink landed on; new g/t tape bytes snapshot/restore, legacy tapes too
expect {
    m0 = init(0)
    goblin = spawn_monster(91, 1, m0.px + 1, m0.py, 1, 2)
    arena = { ..m0, hp: 10, tiles: set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_floor), monsters: [goblin], pickups: [] }
    guarded = update(arena, 1, "guard")
    waited = update(arena, 1, "x")
    loot = { x: m0.px, y: m0.py, kind: 0, value: 15, revealed: Bool.True }
    taker = { ..m0, monsters: [], pickups: [loot] }
    took = update(taker, 1, "take")
    nothing = update({ ..m0, monsters: [], pickups: [] }, 1, "take")
    played = play_keys(init(7), "gtx")
    guarded.hp == 9 and waited.hp == 8 and guarded.def == m0.def and List.last(guarded.tape) == Ok(103)
    and took.gold == 15 and took.ticks == 1 and List.is_empty(took.pickups) and List.last(took.tape) == Ok(116)
    and nothing.ticks == 0 and Str.contains(nothing.notice, "Nothing underfoot")
    and Str.contains(view(taker), "[take Take]")
    and restore(snapshot(played)) == played
    and restore(snapshot(play_keys(init(7), "xxdaws"))) == play_keys(init(7), "xxdaws")
}

# 38: Win played to completion - hint on the guarded Amulet, bump-slay the
# Warden, claim with X, then N into Depth 2
expect {
    f5 = setup_floor(7, 5, 2)
    wx = if f5.stairs_x > 0 { f5.stairs_x - 1 } else { f5.stairs_x + 1 }
    bump_key = if f5.stairs_x > 0 { "a" } else { "d" }
    warden = spawn_monster(1, 4, wx, f5.stairs_y, 5, 2)
    base = {
        ..init(7),
        floor: 5,
        atk: 20,
        tiles: set_u8(f5.tiles, cell_idx(wx, f5.stairs_y), tile_floor),
        px: f5.stairs_x,
        py: f5.stairs_y,
        stairs_x: f5.stairs_x,
        stairs_y: f5.stairs_y,
        monsters: [warden],
        pickups: [],
    }
    hinted = update(base, 1, "hint")
    slain = update(base, 1, bump_key)
    won = update(slain, 1, "x")
    deeper = update(won, 1, "n")
    Str.contains(hinted.notice, "still guards it")
    and slain.kills == 1 and List.is_empty(slain.monsters) and slain.phase == "in_progress"
    and won.phase == "won" and compute_score(won) >= 1000 and Str.contains(view(won), "VICTORY") and Str.contains(view(won), "Grade ")
    and deeper.phase == "in_progress" and deeper.depth == 1 and deeper.floor == 1
    and Str.contains(view(deeper), "DEPTH 2")
}

# 39: Lose played to completion - guard buys one turn at 2 HP, the next foe
# phase kills, movement locks, hint/help stay free, reset/new both escape
expect {
    m0 = init(0)
    goblin = spawn_monster(92, 1, m0.px + 1, m0.py, 1, 2)
    dying = { ..m0, hp: 2, tiles: set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_floor), monsters: [goblin], pickups: [] }
    guarded = update(dying, 1, "g")
    dead = update(guarded, 1, "x")
    locked = update(dead, 1, "w")
    hinted = update(dead, 1, "hint")
    helped = update(dead, 1, "help")
    guarded.hp == 1 and guarded.phase == "in_progress"
    and dead.phase == "lost" and dead.hp == 0 and Str.contains(view(dead), "PERMADEATH")
    and locked.ticks == dead.ticks and Str.contains(hinted.notice, "reset to retry")
    and helped.ticks == dead.ticks
    and update(dead, 1, "reset") == init(0)
    and update(dead, 1, "new") == start(1, 2)
}

# 40: Waste is called out, never silent - full-HP potion and re-revealing a
# known floor keep legacy tape semantics but say exactly what was spent
expect {
    m0 = init(0)
    wasted = update({ ..m0, monsters: [] }, 1, "z")
    revealed = { ..m0, monsters: [], explored: List.repeat(1, map_cells) }
    spent = update(revealed, 1, "f")
    wasted.potions == 0 and wasted.ticks == 1 and Str.contains(wasted.notice, "wasted")
    and spent.scrolls == 0 and spent.ticks == 1 and Str.contains(spent.notice, "already revealed")
}

# 41: Every declared button label types verbatim (case/brackets too), and
# unusable actions are not declared (empty stock, spent hint budget)
expect {
    m0 = init(0)
    dry = { ..m0, potions: 0, scrolls: 0, hints_used: hint_cap }
    update(m0, 1, "W Up") == update(m0, 1, "w")
    and update(m0, 1, "[A Left]") == update(m0, 1, "a")
    and update(m0, 1, "S Down") == update(m0, 1, "s")
    and update(m0, 1, "D Right") == update(m0, 1, "d")
    and update(m0, 1, "X Wait/Stairs") == update(m0, 1, "x")
    and update(m0, 1, "Z Potion") == update(m0, 1, "z")
    and update(m0, 1, "F Scroll") == update(m0, 1, "f")
    and update(m0, 1, "G Guard") == update(m0, 1, "g")
    and update(m0, 1, "hint Hint") == update(m0, 1, "hint")
    and update(m0, 1, "V Difficulty: Normal") == update(m0, 1, "v")
    and update(m0, 1, "reset") == init(0)
    and update(m0, 1, "help Help") == update(m0, 1, "help")
    and !Str.contains(view(dry), "[Z Potion]")
    and !Str.contains(view(dry), "[F Scroll]")
    and !Str.contains(view(dry), "[hint Hint]")
    and Str.contains(view(dry), "Buttons: [W Up]")
}

# 42: Terminal button labels type verbatim; next-depth only after the win
expect {
    m0 = init(0)
    won = { ..m0, phase: "won" }
    lost = { ..m0, phase: "lost", hp: 0 }
    update(won, 1, "N Next Depth").depth == 1
    and update(won, 1, "reset Replay") == init(0)
    and update(won, 1, "new Fresh Seed") == start(1, 2)
    and update(lost, 1, "reset Retry Same Dungeon") == init(0)
    and update(lost, 1, "new Fresh Seed") == start(1, 2)
    and Str.contains(view(won), "Buttons: [N Next Depth] [reset Replay] [new Fresh Seed] [hint Hint] [help Help]")
    and Str.contains(view(lost), "Buttons: [reset Retry Same Dungeon] [new Fresh Seed] [hint Hint] [help Help]")
}

# 43: Hint debt is capped, costs score, and cannot be refunded by
# reset/new/difficulty; the snapshot suffix carries it, legacy has none
expect {
    m0 = init(0)
    rich = { ..m0, gold: 100 }
    hinted = update(rich, 1, "hint")
    capped = update({ ..m0, hints_used: hint_cap }, 1, "hint")
    legacy_snap = snapshot(init(7))
    hint_snap = snapshot(update(init(7), 1, "hint"))
    compute_score(rich) == 100 and compute_score(hinted) == 75 and hinted.hints_used == 1
    and update(hinted, 1, "reset").hints_used == 1
    and update(hinted, 1, "new").hints_used == 1
    and update(hinted, 1, "easy").hints_used == 1
    and capped.hints_used == hint_cap and Str.contains(capped.notice, "Hint budget exhausted")
    and !Str.contains(legacy_snap, "|h") and restore(legacy_snap) == init(7)
    and hint_snap == "${legacy_snap}|h1"
    and restore(hint_snap).hints_used == 1 and snapshot(restore(hint_snap)) == hint_snap
    and restore("${legacy_snap}|h99") == init(0)
    and restore("${legacy_snap}|h0") == init(0)
}

# 44: wait never descends; descend/claim mistimed are free feedback,
# on-goal descend/claim work (claim wins once the Warden is gone)
expect {
    m0 = init(0)
    on_stairs = { ..m0, px: m0.stairs_x, py: m0.stairs_y, monsters: [] }
    waited = update(on_stairs, 1, "wait")
    early_descend = update(m0, 1, "descend")
    early_claim = update(m0, 1, "claim amulet")
    f5 = setup_floor(7, 5, 2)
    on_amulet = { ..init(7), floor: 5, tiles: f5.tiles, px: f5.stairs_x, py: f5.stairs_y, stairs_x: f5.stairs_x, stairs_y: f5.stairs_y, monsters: [] }
    claimed = update(on_amulet, 1, "claim")
    waited.floor == 1 and waited.ticks == 1 and waited.tape == [46]
    and early_descend.ticks == 0 and Str.contains(early_descend.notice, "not on the stairs")
    and early_claim.ticks == 0 and Str.contains(early_claim.notice, "No Amulet on Floor 1")
    and update(on_stairs, 1, "descend").floor == 2
    and claimed.phase == "won"
    and restore(snapshot(play_keys(init(7), ".x"))) == play_keys(init(7), ".x")
}

# 45: Grades at completion (hand-traced: won at full HP, no gold/kills/
# ticks scores 1000 + 18*25 = 1450 -> D on Normal) and lethal-hit DANGER
expect {
    m0 = init(0)
    won = { ..m0, phase: "won" }
    lost = { ..m0, phase: "lost", hp: 0 }
    goblin = spawn_monster(93, 1, m0.px + 1, m0.py, 1, 2)
    doomed = { ..m0, hp: 2, tiles: set_u8(m0.tiles, cell_idx(m0.px + 1, m0.py), tile_floor), monsters: [goblin] }
    compute_score(won) == 1450 and grade_letter(won) == "D"
    and grade_letter(lost) == "F" and grade_letter(m0) == ""
    and Str.contains(view(won), "Grade D") and Str.contains(view(lost), "Grade F")
    and Str.contains(view(doomed), "DANGER next hit could kill you")
    and Str.contains(records(won), "\"grade\":\"D\"")
}

# 46: Grade bars shift with difficulty at identical score (1450: Easy F,
# Normal D, Hard C) and rise per Depth
expect {
    m0 = init(0)
    grade_letter({ ..m0, phase: "won", difficulty: 1 }) == "F"
    and grade_letter({ ..m0, phase: "won", difficulty: 2 }) == "D"
    and grade_letter({ ..m0, phase: "won", difficulty: 3 }) == "C"
    and grade_letter({ ..m0, phase: "won", depth: 1 }) == "F"
}

# 47: Extra-word and mistimed inputs are explanatory and spend no turn
expect {
    m0 = init(0)
    extra = update(m0, 1, "w please")
    extra_reset = update(m0, 1, "reset now")
    bad_diff = update(m0, 1, "difficulty 4")
    early_next = update(m0, 1, "N Next Depth")
    extra.ticks == 0 and Str.contains(extra.notice, "Unknown command 'w please'")
    and extra_reset.ticks == 0 and Str.contains(extra_reset.notice, "extra words are not understood")
    and bad_diff.ticks == 0 and Str.contains(bad_diff.notice, "Unknown command")
    and early_next.ticks == 0 and Str.contains(early_next.notice, "unlocks after claiming")
}

# 48: Deeper Depths escalate foes (depth 2: +2 HP, +20 gold over base
# templates, so every foe has max_hp >= 4 and gold >= 30)
expect {
    deep = setup_floor_depth(7, 1, 2, 2)
    List.all(deep.monsters, |mon| mon.max_hp >= 4 and mon.gold >= 30)
}

# Oracle: Dynamic Cohort reflects live difficulty changes in records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "v")
    m_easy = update(m_hard, 1, "v")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_norm), "\"score_multiplier_pct\":100")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
}
