import lib.RocCap
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Tape

# Gauntlet Crawl: a real-time dungeon for one or two heroes.
#
# Three floors of 24 by 12 cells. Each hero walks one cell a beat with W A S D
# (player 2 with I J K L), fires one shot at a time the way they face with F
# (U), and drinks a potion with G (O). Before the first beat, keys 1 to 4 pick
# the first hero: the Warrior hits hardest, the Valkyrie wears the most armor,
# the Wizard's potions are strongest and the Elf's shots fly fastest. A second
# player joins at any time with one of their keys and takes the next hero.
#
# Generators (G) breed ghosts and grunts on a beat that quickens floor by
# floor; ghosts walk every beat and burst on a hero for 10 health, grunts walk
# every second beat and club for 6 every time they act, both less the hero's
# armor. Health also drains by 1 every beat. Food (%) restores 100, treasure
# ($) scores 100, keys (k) open doors (D) and potions (!) blast every monster
# on the floor and wound the generators. Stepping on the exit (>) takes the
# party down a floor; leaving the third floor wins. The party falls when every
# hero has.
#
# Which side a generator breeds on and what it breeds come from one xorshift
# stream seeded by the run, so a seed and the keys pressed replay exactly.
Hero : {
    cls : U64, x : I64, y : I64, fx : I64, fy : I64, hp : U64, alive : Bool, moved : Bool,
    firing : Bool, sx : I64, sy : I64, sdx : I64, sdy : I64, potions : U64, score : U64,
}
Foe : { x : I64, y : I64, hp : I64, kind : U64 }
Gen : { x : I64, y : I64, hp : I64 }
Item : { x : I64, y : I64, k : U8 }
Spot : { x : I64, y : I64 }
Cell : { x : I64, y : I64, c : U8 }

Model : {
    seed : U64, rng : U64, beat : U64, floor : U64, keys : U64,
    heroes : List(Hero), monsters : List(Foe), gens : List(Gen), items : List(Item), doors : List(Spot),
    phase : Str, path : Str, event : Str,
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

floors : List(List(Str))
floors = [
    [
        "########################",
        "#1.....#.......G.....$.#",
        "#2.....#...............#",
        "#......D.....#####.....#",
        "#..k...#.....#..%#.....#",
        "####.###.....#...#..G..#",
        "#..........G.#...D.....#",
        "#..$...........###.....#",
        "#.....####.............#",
        "#..%..#..#......!......#",
        "#.....#.>D.......G.....#",
        "########################",
    ],
    [
        "########################",
        "#1...#.....G.....#...$.#",
        "#2...#...........D.....#",
        "#....#..####.....#..k..#",
        "#..........#.....#.....#",
        "###D####...#..G..###.###",
        "#......#...#...........#",
        "#..%...#.......####....#",
        "#...G..#..k....#..#..!.#",
        "#......####....#>.D....#",
        "#..$...........#..#.G..#",
        "########################",
    ],
    [
        "########################",
        "#1.....#....G....#.....#",
        "#2.....#.........D..>..#",
        "#......#..#####..#.....#",
        "#..G......#...#..#######",
        "###.####..#.k.#........#",
        "#.........#...#....G...#",
        "#..%...G..##D##........#",
        "#..........!.......%...#",
        "#....####.......####...#",
        "#..$.#..k.....G.#..$...#",
        "########################",
    ],
]

width : U64
width = 24

height : U64
height = 12

last_floor : U64
last_floor = 2

max_path : U64
max_path = 4000

seed_count : U64
seed_count = 90

crowd : U64
crowd = 20

## Warrior, Valkyrie, Wizard and Elf.
names : List(Str)
names = ["Warrior", "Valkyrie", "Wizard", "Elf"]

glyphs : List(Str)
glyphs = ["W", "V", "Z", "E"]

health_of : U64 -> U64
health_of = |cls| List.get([500, 500, 440, 440], cls) ?? 0

armor_of : U64 -> U64
armor_of = |cls| List.get([2, 3, 0, 1], cls) ?? 0

speed_of : U64 -> U64
speed_of = |cls| List.get([1, 2, 2, 3], cls) ?? 1

power_of : U64 -> I64
power_of = |cls| List.get([3, 2, 2, 1], cls) ?? 1

magic_of : U64 -> I64
magic_of = |cls| List.get([1, 2, 3, 2], cls) ?? 1

name_of : U64 -> Str
name_of = |cls| List.get(names, cls) ?? "Hero"

## Ghosts (kind 0) and grunts (kind 1).
foe_hp : U64 -> I64
foe_hp = |kind| if kind == 1 { 2 } else { 1 }

foe_pace : U64 -> U64
foe_pace = |kind| if kind == 1 { 2 } else { 1 }

foe_bite : U64 -> U64
foe_bite = |kind| if kind == 1 { 6 } else { 10 }

foe_points : U64 -> U64
foe_points = |kind| if kind == 1 { 20 } else { 10 }

gen_hp : U64 -> I64
gen_hp = |floor| 3 + U64.to_i64_wrap(floor)

gen_gap : U64 -> U64
gen_gap = |floor| if floor == 0 { 9 } else if floor == 1 { 7 } else { 5 }

sign : I64 -> I64
sign = |v| if v > 0 { 1 } else if v < 0 { -1 } else { 0 }

## ---- the dungeon -------------------------------------------------------------

floor_bytes : List(List(List(U8)))
floor_bytes = List.map(floors, |rows| List.map(rows, Str.to_utf8))

cell : U64, I64, I64 -> U8
cell = |floor, x, y|
    if x < 0 or y < 0 {
        35
    } else {
        rows = List.get(floor_bytes, floor) ?? []
        row = List.get(rows, I64.to_u64_wrap(y)) ?? []
        List.get(row, I64.to_u64_wrap(x)) ?? 35
    }

cells : U64 -> List(Cell)
cells = |floor| List.fold(RocList.indices(height), [], |acc, r|
    List.fold(RocList.indices(width), acc, |row, c| {
        x = U64.to_i64_wrap(c)
        y = U64.to_i64_wrap(r)
        List.append(row, { x, y, c: cell(floor, x, y) })
    }))

spots : U64, U8 -> List(Spot)
spots = |floor, ch| List.map(List.keep_if(cells(floor), |t| t.c == ch), |t| { x: t.x, y: t.y })

home : U64, U64 -> Spot
home = |floor, seat| List.first(spots(floor, if seat == 0 { 49 } else { 50 })) ?? { x: 1, y: 1 }

## Keys, food, treasure and potions.
is_item : U8 -> Bool
is_item = |c| c == 107 or c == 37 or c == 36 or c == 33

is_wall : U64, I64, I64 -> Bool
is_wall = |floor, x, y| cell(floor, x, y) == 35

is_exit : U64, I64, I64 -> Bool
is_exit = |floor, x, y| cell(floor, x, y) == 62

door_at : Model, I64, I64 -> Bool
door_at = |m, x, y| List.any(m.doors, |d| d.x == x and d.y == y)

gen_at : Model, I64, I64 -> Bool
gen_at = |m, x, y| List.any(m.gens, |g| g.x == x and g.y == y)

foe_at : List(Foe), I64, I64 -> Bool
foe_at = |foes, x, y| List.any(foes, |e| e.x == x and e.y == y)

hero_at : List(Hero), I64, I64 -> Bool
hero_at = |heroes, x, y| List.any(heroes, |h| h.alive and h.x == x and h.y == y)

item_at : Model, I64, I64 -> Bool
item_at = |m, x, y| List.any(m.items, |i| i.x == x and i.y == y)

## Lay out a floor: heroes back on their marks, its generators, items and doors.
load : Model, U64 -> Model
load = |m, floor| {
    heroes = List.map_with_index(m.heroes, |h, i| {
        s = home(floor, i)
        { ..h, x: s.x, y: s.y, firing: Bool.False, moved: Bool.False }
    })
    all = cells(floor)
    gens = List.map(List.keep_if(all, |t| t.c == 71), |t| { x: t.x, y: t.y, hp: gen_hp(floor) })
    items = List.map(List.keep_if(all, |t| is_item(t.c)), |t| { x: t.x, y: t.y, k: t.c })
    doors = List.map(List.keep_if(all, |t| t.c == 68), |t| { x: t.x, y: t.y })
    { ..m, floor, heroes, monsters: [], gens, items, doors }
}

hero : U64, I64, I64 -> Hero
hero = |cls, x, y| {
    cls, x, y, fx: 0, fy: 1, hp: health_of(cls), alive: Bool.True, moved: Bool.False,
    firing: Bool.False, sx: 0, sy: 0, sdx: 0, sdy: 0, potions: 0, score: 0,
}

start : U64 -> Model
start = |seed| {
    s = seed % seed_count
    load({
        seed: s, rng: Rng.initialize(s + 1), beat: 0, floor: 0, keys: 0,
        heroes: [hero(0, 1, 1)], monsters: [], gens: [], items: [], doors: [],
        phase: "in_progress", path: "", event: "",
    }, 0)
}

init : U64 -> Model
init = |seed| start(seed)

## ---- heroes --------------------------------------------------------------------

lead : Model, U64 -> Hero
lead = |m, i| List.get(m.heroes, i) ?? hero(0, 1, 1)

with_hero : Model, U64, Hero -> Model
with_hero = |m, i, h| { ..m, heroes: RocList.replace_at(m.heroes, i, h) }

pickup : Model, U64 -> Model
pickup = |m, i| {
    h = lead(m, i)
    match List.first(List.keep_if(m.items, |t| t.x == h.x and t.y == h.y)) {
        Ok(t) => {
            left = { ..m, items: List.keep_if(m.items, |o| !(o.x == h.x and o.y == h.y)) }
            if t.k == 107 {
                { ..left, keys: m.keys + 1, event: "Found a key." }
            } else if t.k == 37 {
                with_hero({ ..left, event: "Ate the food." }, i, { ..h, hp: if h.hp + 100 > 999 { 999 } else { h.hp + 100 } })
            } else if t.k == 36 {
                with_hero({ ..left, event: "Took the treasure." }, i, { ..h, score: h.score + 100 })
            } else {
                with_hero({ ..left, event: "Found a potion." }, i, { ..h, potions: h.potions + 1 })
            }
        }
        Err(_) => m
    }
}

## A hero on the exit takes the party down, or out after the last floor.
descend : Model, U64 -> Model
descend = |m, i| {
    h = lead(m, i)
    if !is_exit(m.floor, h.x, h.y) {
        m
    } else {
        out = with_hero(m, i, { ..h, score: h.score + 500 })
        if m.floor >= last_floor {
            { ..out, phase: "won", event: "The party escaped the dungeon!" }
        } else {
            { ..load(out, m.floor + 1), event: "Down to floor ${(m.floor + 2).to_str()}." }
        }
    }
}

## A press always turns the hero; it walks once a beat into a free cell, and a
## key opens a door in the way instead.
walk : Model, U64, I64, I64 -> Model
walk = |m, i, dx, dy| {
    h = { ..lead(m, i), fx: dx, fy: dy }
    turned = with_hero(m, i, h)
    nx = h.x + dx
    ny = h.y + dy
    if !h.alive or h.moved {
        turned
    } else if is_wall(m.floor, nx, ny) or gen_at(m, nx, ny) or foe_at(m.monsters, nx, ny) or hero_at(m.heroes, nx, ny) {
        turned
    } else if door_at(m, nx, ny) {
        if m.keys == 0 {
            turned
        } else {
            opened = { ..turned, keys: m.keys - 1, doors: List.keep_if(m.doors, |d| !(d.x == nx and d.y == ny)), event: "Opened a door." }
            with_hero(opened, i, { ..h, moved: Bool.True })
        }
    } else {
        descend(pickup(with_hero(turned, i, { ..h, x: nx, y: ny, moved: Bool.True }), i), i)
    }
}

fire : Model, U64 -> Model
fire = |m, i| {
    h = lead(m, i)
    if !h.alive or h.firing { m } else { with_hero(m, i, { ..h, firing: Bool.True, sx: h.x, sy: h.y, sdx: h.fx, sdy: h.fy }) }
}

Blast : { gain : U64, gens : List(Gen) }

## A potion clears every monster and wounds every generator by the hero's magic.
potion : Model, U64 -> Model
potion = |m, i| {
    h = lead(m, i)
    if !h.alive or h.potions == 0 {
        m
    } else {
        mag = magic_of(h.cls)
        slain = List.fold(m.monsters, 0, |acc, e| acc + foe_points(e.kind))
        blast = List.fold(m.gens, { gain: slain, gens: [] }, |acc, g|
            if g.hp <= mag { { ..acc, gain: acc.gain + 100 } } else { { ..acc, gens: List.append(acc.gens, { ..g, hp: g.hp - mag }) } })
        with_hero({ ..m, monsters: [], gens: blast.gens, event: "The potion blasted the room." }, i, { ..h, potions: h.potions - 1, score: h.score + blast.gain })
    }
}

## ---- the beat --------------------------------------------------------------------

Flight : { m : Model, h : Hero, live : Bool }

## A shot flies its hero's speed in cells and stops at the first thing it meets.
fly : Model, U64 -> Model
fly = |m, i| {
    start_h = lead(m, i)
    if !start_h.firing {
        m
    } else {
        power = power_of(start_h.cls)
        went = List.fold(RocList.indices(speed_of(start_h.cls)), { m, h: start_h, live: Bool.True }, |acc, _|
            if !acc.live {
                acc
            } else {
                h = acc.h
                st = acc.m
                nx = h.sx + h.sdx
                ny = h.sy + h.sdy
                if is_wall(st.floor, nx, ny) or door_at(st, nx, ny) or (h.sdx == 0 and h.sdy == 0) {
                    { ..acc, h: { ..h, firing: Bool.False }, live: Bool.False }
                } else if gen_at(st, nx, ny) {
                    broke = List.any(st.gens, |g| g.x == nx and g.y == ny and g.hp <= power)
                    hurt = List.map(st.gens, |g| if g.x == nx and g.y == ny { { ..g, hp: g.hp - power } } else { g })
                    gain = if broke { 100 } else { 0 }
                    { m: { ..st, gens: List.keep_if(hurt, |g| g.hp > 0) }, h: { ..h, firing: Bool.False, score: h.score + gain }, live: Bool.False }
                } else if foe_at(st.monsters, nx, ny) {
                    gain = List.fold(st.monsters, 0, |sum, e| if e.x == nx and e.y == ny and e.hp <= power { sum + foe_points(e.kind) } else { sum })
                    hurt = List.map(st.monsters, |e| if e.x == nx and e.y == ny { { ..e, hp: e.hp - power } } else { e })
                    { m: { ..st, monsters: List.keep_if(hurt, |e| e.hp > 0) }, h: { ..h, firing: Bool.False, score: h.score + gain }, live: Bool.False }
                } else {
                    { ..acc, h: { ..h, sx: nx, sy: ny } }
                }
            })
        with_hero(went.m, i, went.h)
    }
}

Near : { best : I64, at : U64, found : Bool }
Fray : { done : List(Foe), heroes : List(Hero) }

## Each monster on its pace strikes an adjacent hero or steps at the nearest,
## along the longer gap first and the other way when that cell is taken.
act : Model -> Model
act = |m| {
    beat = m.beat
    orig = m.monsters
    went = List.fold_with_index(orig, { done: [], heroes: m.heroes }, |acc, e, idx|
        if beat % foe_pace(e.kind) != 0 {
            { ..acc, done: List.append(acc.done, e) }
        } else {
            near = List.fold_with_index(acc.heroes, { best: 0, at: 0, found: Bool.False }, |n, h, j| {
                d = I64.abs(h.x - e.x) + I64.abs(h.y - e.y)
                if h.alive and (!n.found or d < n.best) { { best: d, at: j, found: Bool.True } } else { n }
            })
            if !near.found {
                { ..acc, done: List.append(acc.done, e) }
            } else {
                h = List.get(acc.heroes, near.at) ?? hero(0, 1, 1)
                if near.best == 1 {
                    armor = armor_of(h.cls)
                    bite = foe_bite(e.kind)
                    dmg = if bite > armor + 1 { bite - armor } else { 1 }
                    hit = { ..h, hp: if h.hp > dmg { h.hp - dmg } else { 0 } }
                    heroes = RocList.replace_at(acc.heroes, near.at, hit)
                    if e.kind == 1 { { done: List.append(acc.done, e), heroes } } else { { ..acc, heroes } }
                } else {
                    gx = h.x - e.x
                    gy = h.y - e.y
                    across = { x: e.x + sign(gx), y: e.y }
                    down = { x: e.x, y: e.y + sign(gy) }
                    first = if I64.abs(gx) >= I64.abs(gy) { across } else { down }
                    second = if I64.abs(gx) >= I64.abs(gy) { down } else { across }
                    others = List.concat(acc.done, List.drop_first(orig, idx + 1))
                    free = |p| !(p.x == e.x and p.y == e.y) and !is_wall(m.floor, p.x, p.y) and !door_at(m, p.x, p.y) and !gen_at(m, p.x, p.y) and !foe_at(others, p.x, p.y) and !hero_at(acc.heroes, p.x, p.y)
                    moved = if free(first) { { ..e, x: first.x, y: first.y } } else if free(second) { { ..e, x: second.x, y: second.y } } else { e }
                    { ..acc, done: List.append(acc.done, moved) }
                }
            }
        })
    { ..m, monsters: went.done, heroes: went.heroes }
}

## On the floor's beat every generator draws a side and a kind from the stream
## and breeds there if the cell is clear and the floor is not crowded.
spawn : Model -> Model
spawn = |m|
    if m.beat % gen_gap(m.floor) != 0 {
        m
    } else {
        List.fold(m.gens, m, |acc, g| {
            rng = Rng.step(acc.rng)
            r = rng / 256
            way = r % 4
            kind = if (r / 4) % 3 == 0 { 1 } else { 0 }
            x = if way == 1 { g.x + 1 } else if way == 3 { g.x - 1 } else { g.x }
            y = if way == 0 { g.y - 1 } else if way == 2 { g.y + 1 } else { g.y }
            clear = List.len(acc.monsters) < crowd and !is_wall(acc.floor, x, y) and !door_at(acc, x, y) and !gen_at(acc, x, y) and !foe_at(acc.monsters, x, y) and !hero_at(acc.heroes, x, y) and !item_at(acc, x, y) and !is_exit(acc.floor, x, y)
            if clear { { ..acc, rng, monsters: List.append(acc.monsters, { x, y, hp: foe_hp(kind), kind }) } } else { { ..acc, rng } }
        })
    }

## Health drains by one a beat; a hero at zero falls and their shot is lost.
drain : Model -> Model
drain = |m| {
    heroes = List.map(m.heroes, |h| {
        hp = if h.alive and h.hp > 0 { h.hp - 1 } else { h.hp }
        alive = h.alive and hp > 0
        { ..h, hp, alive, moved: Bool.False, firing: h.firing and alive }
    })
    { ..m, heroes }
}

tick : Model -> Model
tick = |m| {
    stepped = { ..m, beat: m.beat + 1, path: "${m.path}.", event: "" }
    flown = List.fold(RocList.indices(List.len(m.heroes)), stepped, |acc, i| fly(acc, i))
    after = drain(spawn(act(flown)))
    if List.any(after.heroes, |h| h.alive) { after } else { { ..after, phase: "lost", event: "The dungeon claimed the party." } }
}

## ---- input -----------------------------------------------------------------------

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", event: "Out of moves." } } else { m }

keyed : Model, Str -> Model
keyed = |m, key| capped({ ..m, path: "${m.path}${key}" })

can_join : Model -> Bool
can_join = |m| {
    s = home(m.floor, 1)
    List.len(m.heroes) < 2 and !foe_at(m.monsters, s.x, s.y) and !hero_at(m.heroes, s.x, s.y)
}

join : Model -> Model
join = |m| {
    s = home(m.floor, 1)
    cls = (lead(m, 0).cls + 1) % 4
    { ..m, heroes: List.append(m.heroes, hero(cls, s.x, s.y)), event: "Player 2 joined as the ${name_of(cls)}." }
}

pick : Model, U64 -> Model
pick = |m, cls| {
    h = lead(m, 0)
    { ..m, heroes: [{ ..h, cls, hp: health_of(cls) }] }
}

seat_two : Model, Str -> Model
seat_two = |m, key|
    if List.len(m.heroes) < 2 {
        if can_join(m) { keyed(join(m), key) } else { m }
    } else if key == "i" { keyed(walk(m, 1, 0, -1), key) }
    else if key == "k" { keyed(walk(m, 1, 0, 1), key) }
    else if key == "j" { keyed(walk(m, 1, -1, 0), key) }
    else if key == "l" { keyed(walk(m, 1, 1, 0), key) }
    else if key == "u" { keyed(fire(m, 1), key) }
    else { keyed(potion(m, 1), key) }

## Arrow keys / words / buttons normalize to the tape's single keys, so
## replays and snapshots stay canonical whichever input the player used.
normalize : Str -> Str
normalize = |key|
    if key == "up" or key == "north" { "w" }
    else if key == "down" or key == "south" { "s" }
    else if key == "left" or key == "west" { "a" }
    else if key == "right" or key == "east" { "d" }
    else if key == "fire" or key == "space" or key == "enter" { "f" }
    else if key == "potion" { "g" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize(raw_key)
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" { m }
    else if RocCap.is_beat(key) { if m.path == "" { m } else { capped(tick(m)) } }
    else if key == "w" { keyed(walk(m, 0, 0, -1), key) }
    else if key == "s" { keyed(walk(m, 0, 0, 1), key) }
    else if key == "a" { keyed(walk(m, 0, -1, 0), key) }
    else if key == "d" { keyed(walk(m, 0, 1, 0), key) }
    else if key == "f" { keyed(fire(m, 0), key) }
    else if key == "g" { keyed(potion(m, 0), key) }
    else if key == "1" or key == "2" or key == "3" or key == "4" {
        if m.beat != 0 or List.len(m.heroes) > 1 { m } else { keyed(pick(m, (U64.from_str(key) ?? 1) - 1), key) }
    }
    else if key == "i" or key == "j" or key == "k" or key == "l" or key == "u" or key == "o" { seat_two(m, key) }
    else { m }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 200)

## ---- view ----------------------------------------------------------------------

square : Model, I64, I64 -> Str
square = |m, y, x|
    match List.first(List.keep_if(m.heroes, |h| h.alive and h.x == x and h.y == y)) {
        Ok(h) => List.get(glyphs, h.cls) ?? "@"
        Err(_) =>
            if List.any(m.heroes, |h| h.firing and h.sx == x and h.sy == y) {
                "*"
            } else {
                match List.first(List.keep_if(m.monsters, |e| e.x == x and e.y == y)) {
                    Ok(e) => if e.kind == 1 { "r" } else { "g" }
                    Err(_) =>
                        if gen_at(m, x, y) {
                            "G"
                        } else if door_at(m, x, y) {
                            "D"
                        } else {
                            match List.first(List.keep_if(m.items, |t| t.x == x and t.y == y)) {
                                Ok(t) => RocText.text_of([t.k])
                                Err(_) => {
                                    c = cell(m.floor, x, y)
                                    if c == 35 { "#" } else if c == 62 { ">" } else { "." }
                                }
                            }
                        }
                }
            }
    }

board_rows : Model -> List(Str)
board_rows = |m| List.map(RocList.indices(height), |r| Str.join_with(List.map(RocList.indices(width), |c| square(m, U64.to_i64_wrap(r), U64.to_i64_wrap(c))), ""))

hero_line : Hero, U64 -> Str
hero_line = |h, i| {
    who = "P${(i + 1).to_str()} ${name_of(h.cls)}"
    if h.alive {
        "${who}  Health ${h.hp.to_str()}${if h.hp <= 50 { "  LOW — find food (%) or drink a potion!" } else { "" }}  Potions ${h.potions.to_str()}  Score ${h.score.to_str()}"
    } else {
        "${who}  fallen  Score ${h.score.to_str()}"
    }
}

party_lines : Model -> Str
party_lines = |m| {
    lines = List.map_with_index(m.heroes, |h, i| hero_line(h, i))
    seats = if List.len(m.heroes) < 2 { List.append(lines, "P2 press I J K L to join") } else { lines }
    Str.join_with(seats, "\n")
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "won" { "The party escaped the dungeon! Reset to play again." }
    else if m.phase == "lost" and m.event == "Out of moves." { "Out of moves. Reset to retry." }
    else if m.phase == "lost" { "The dungeon claimed the party. Reset to retry." }
    else if m.path == "" { "1-4 pick a hero, W A S D walk, F fires, G drinks a potion. Find the exit on each of 3 floors." }
    else if m.event != "" { m.event }
    else { "Shoot the generators and find food before your health runs out." }

points : Model -> U64
points = |m| List.fold(m.heroes, 0, |acc, h| acc + h.score)

view : Model -> Str
view = |m| {
    head = "GAUNTLET CRAWL  Floor ${(m.floor + 1).to_str()} of 3  Beat ${m.beat.to_str()}  Keys ${m.keys.to_str()}  Monsters ${List.len(m.monsters).to_str()}  Score ${points(m).to_str()}"
    "${head}\n${Str.join_with(board_rows(m), "\n")}\n${party_lines(m)}\n${notice(m)}\n[^][<][v][>] / W A S D walk  [FIRE] F  [POTION] G  1-4 hero  [Reset]   P2 I J K L walk  U fire  O potion"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

quoted : Str -> Str
quoted = |s| "\"${s}\""

hero_json : Hero -> Str
hero_json = |h| "{\"hero\":\"${name_of(h.cls)}\",\"hp\":${h.hp.to_str()},\"alive\":${if h.alive { "true" } else { "false" }},\"potions\":${h.potions.to_str()},\"score\":${h.score.to_str()}}"

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    humans = List.len(m.heroes)
    seats = Str.join_with(List.map_with_index(m.heroes, |_h, i| quoted("p${(i + 1).to_str()}")), ",")
    each = Str.join_with(List.map_with_index(m.heroes, |h, i| "\"p${(i + 1).to_str()}\":${h.score.to_str()}"), ",")
    result = "{\"app_id\":\"gauntlet-crawl\",\"result_kind\":\"completion\",\"players\":[${seats}],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Gauntlet Crawl ${m.phase} on floor ${(m.floor + 1).to_str()} at beat ${m.beat.to_str()}\"}"
    board = Str.join_with(List.map(board_rows(m), quoted), ",")
    party = Str.join_with(List.map(m.heroes, hero_json), ",")
    "{\"seat\":1,\"humans\":${humans.to_str()},\"cpu\":false,\"score\":${pts},${each},\"floor\":${(m.floor + 1).to_str()},\"beat\":${m.beat.to_str()},\"keys\":${m.keys.to_str()},\"monsters\":${List.len(m.monsters).to_str()},\"generators\":${List.len(m.gens).to_str()},\"party\":[${party}],\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick.
step_key : Model, Str -> Model
step_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed; the tape holds every accepted input, so restore
# rebuilds the whole run.
snapshot : Model -> Str
snapshot = |m| Tape.write_seed("GC1", m.seed, m.path)

restore : Str -> Model
restore = |text| Tape.replay_seed(text, "GC1", { seeds: seed_count, budget: max_path }, start, step_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 5: a Valkyrie clears all three floors by beat 270.
route_five : Str
route_five = "2d.d.s.s.s.d.s.s.df.s.a.a.d.d.d.wf.d.d.df.d.wf.d.wf.d.wf.s.d.d.s.d.df.df.sf.sf.a.w.d.d.wf.wf.d.wf.w.w.df.df.wf.w.w.w.af.w.af.d.af.d.af.d.d.d.s.s.s.s.s.s.s.s.s.a.a.a.a.a.a.a.a.a.a.a.a.a.a.d.d.d.s.s.s.d.d.d.d.d.d.s.s.s.df.df.s.a.d.s.s.af.d.wf.af.af.af.a.a.a.a.wf.wf.s.df.a.a...df.d.d.d.d.d.d.d.wf.w.g.w.d.w.d.d.wf.d.d.d.d.df.d.d.sf.d.sf.w.w.af.w.w.w.w.w.d.s.s.s.a.s.s.s.s.s.a.a.a.a.a.d.d.sf.sf.sf.s.s.s.s.df.df.s.s.s.a.w.w.df.d.df.df.w.df.wf.df.d.d.g.d.s.d.d.d.w.w.w.w.s.s.s.df.df.s.df.s.df.df.a.a.a.a.a.d.wf.w.d.df.d.d.d.d.wf.wf.s.wf.s.d.d.g.d.d.wf.d.s.s.s.a.d.w.w.w.w.a.w.a.a.a.w.w.w.af.af.d.d.d.d.d.d"

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

hero_spots : Model -> List(Spot)
hero_spots = |m| List.map(m.heroes, |h| { x: h.x, y: h.y })

alone : Hero -> Model
alone = |h| { ..init(0), heroes: [h] }

expect {
    out = play(init(5), route_five)
    first = lead(out, 0)
    out.phase == "won" and out.beat == 270 and out.floor == 2 and out.keys == 1
    and first.cls == 1 and first.hp == 328 and first.score == 4140 and points(out) == 4140
    and restore(snapshot(out)) == out and Str.contains(view(out), "The party escaped the dungeon!")
}

# Standing still, the lone Warrior falls on beat 188 with 20 monsters around.
expect {
    idle = play(init(0), "s${dots(200)}")
    idle.phase == "lost" and idle.beat == 188 and List.len(idle.monsters) == 20 and lead(idle, 0).hp == 0 and !lead(idle, 0).alive
    and Str.contains(view(idle), "The dungeon claimed the party.") and restore(snapshot(idle)) == idle
}

# The first floor: four generators, six items and three doors; beats wait for a key.
expect {
    fresh = init(0)
    fresh.heroes == [hero(0, 1, 1)] and fresh.rng == 1 and List.len(fresh.gens) == 4 and List.len(fresh.items) == 6 and List.len(fresh.doors) == 3
    and play(fresh, "....") == fresh and init(95) == init(5) and (List.first(board_rows(fresh)) ?? "") == "########################"
    and (List.get(board_rows(fresh), 1) ?? "") == "#W.....#.......G.....$.#"
}

# Keys 1-4 pick the first hero before the first beat only.
expect {
    wizard = play(init(0), "3")
    lead(wizard, 0).cls == 2 and lead(wizard, 0).hp == 440 and play(init(0), "3.2") == play(init(0), "3.")
}

# Player 2 joins as the next hero on their mark; the pick keys then do nothing.
expect {
    pair = play(init(0), "j")
    pair.heroes == [hero(0, 1, 1), hero(1, 1, 2)] and pair.event == "Player 2 joined as the Valkyrie." and play(init(0), "j1") == pair
}
expect {
    pair = play(init(0), "jlk.u")
    two = lead(pair, 1)
    two.x == 2 and two.y == 2 and two.firing and two.sx == 2 and two.sy == 2 and two.fy == 1 and lead(pair, 0).hp == 499
}

# One step a beat; a second press only turns.
expect hero_spots(play(init(0), "s")) == [{ x: 1, y: 2 }] and hero_spots(play(init(0), "ss")) == [{ x: 1, y: 2 }] and hero_spots(play(init(0), "s.s")) == [{ x: 1, y: 3 }]

# Items, doors and the exits.
expect {
    got = update(alone(hero(0, 3, 3)), 1, "s")
    got.keys == 1 and List.len(got.items) == 5 and got.event == "Found a key." and hero_spots(got) == [{ x: 3, y: 4 }]
}
expect {
    opened = update({ ..alone(hero(0, 6, 3)), keys: 1 }, 1, "d")
    shut = update(alone(hero(0, 6, 3)), 1, "d")
    opened.keys == 0 and List.len(opened.doors) == 2 and hero_spots(opened) == [{ x: 6, y: 3 }] and lead(opened, 0).moved and opened.event == "Opened a door."
    and List.len(shut.doors) == 3 and hero_spots(shut) == [{ x: 6, y: 3 }]
}
expect {
    down = update(alone(hero(0, 8, 9)), 1, "s")
    down.floor == 1 and hero_spots(down) == [{ x: 1, y: 1 }] and lead(down, 0).score == 500 and down.event == "Down to floor 2."
    and List.len(down.gens) == 4 and List.len(down.items) == 6 and List.len(down.doors) == 3
}
expect {
    out = update({ ..load(init(0), 2), heroes: [hero(0, 20, 1)] }, 1, "s")
    out.phase == "won" and lead(out, 0).score == 500 and out.event == "The party escaped the dungeon!"
}

# A Valkyrie's shot flies two cells a beat and wounds the generator it meets.
expect {
    aimed = fire(alone({ ..hero(1, 8, 6), fx: 1, fy: 0 }), 0)
    one = tick(aimed)
    two = tick(one)
    lead(one, 0).sx == 10 and lead(one, 0).firing and !lead(two, 0).firing and lead(two, 0).hp == 498
    and List.map(two.gens, |g| g.hp) == [3, 3, 1, 3]
}

# A ghost bursts for 10 less armor; a grunt clubs on its beat and stays.
expect {
    burst = tick({ ..init(0), monsters: [{ x: 2, y: 1, hp: 1, kind: 0 }] })
    club = tick({ ..init(0), beat: 1, monsters: [{ x: 1, y: 2, hp: 2, kind: 1 }] })
    lead(burst, 0).hp == 491 and burst.monsters == [] and lead(club, 0).hp == 495 and club.monsters == [{ x: 1, y: 2, hp: 2, kind: 1 }]
}
expect tick({ ..init(0), monsters: [{ x: 5, y: 1, hp: 1, kind: 0 }] }).monsters == [{ x: 4, y: 1, hp: 1, kind: 0 }]

# A potion clears the floor and wounds generators by the hero's magic.
expect {
    foes = [{ x: 5, y: 5, hp: 1, kind: 0 }, { x: 9, y: 9, hp: 2, kind: 1 }, { x: 12, y: 2, hp: 1, kind: 0 }]
    blast = update({ ..alone({ ..hero(0, 1, 1), potions: 1 }), monsters: foes }, 1, "g")
    blast.monsters == [] and lead(blast, 0).score == 40 and lead(blast, 0).potions == 0 and List.map(blast.gens, |g| g.hp) == [2, 2, 2, 2]
    and update(alone(hero(0, 1, 1)), 1, "g") == { ..alone(hero(0, 1, 1)), path: "g" }
}
expect {
    blast = update({ ..alone({ ..hero(2, 1, 1), potions: 1 }), gens: [{ x: 15, y: 1, hp: 3 }, { x: 20, y: 5, hp: 4 }] }, 1, "g")
    lead(blast, 0).score == 100 and blast.gens == [{ x: 20, y: 5, hp: 1 }]
}

# Generators breed on the ninth beat of the first floor from the shared stream.
expect {
    bred = play(init(0), "s${dots(9)}")
    play(init(0), "s${dots(8)}").monsters == [] and bred.rng == Rng.step(Rng.step(Rng.step(Rng.step(1))))
    and bred.monsters == [{ x: 20, y: 4, hp: 2, kind: 1 }, { x: 11, y: 7, hp: 1, kind: 0 }, { x: 17, y: 9, hp: 1, kind: 0 }]
}

expect {
    out = play(init(5), route_five)
    update(out, 1, "d") == out and update(out, 1, "tick") == out and update(out, 1, "reset") == init(5)
}
expect restore(snapshot(play(init(7), "dd.s..f.jk."))) == play(init(7), "dd.s..f.jk.")
expect restore("${snapshot(play(init(0), "s."))}q") == init(0)
expect restore("GC1") == init(0) and restore("GC100s.") == init(0) and restore("bad") == init(0) and restore("GC199") == init(89)
expect Str.contains(records(play(init(5), route_five)), "\"outcome\":\"won\"") and Str.contains(records(init(0)), "\"board\":[\"")
expect Str.contains(records(play(init(0), "j")), "\"players\":[\"p1\",\"p2\"]")
expect Str.contains(wants(play(init(0), "s")), "time.tick:200") and !Str.contains(wants(init(0)), "time.tick")
expect update(init(0), 1, "q") == init(0) and update(init(0), 1, "W") == init(0)

# Arrows/words/buttons replay identically to WASD/F/G (lane RG oracle).
expect {
    arrows = update(update(update(init(0), 1, "right"), 1, "down"), 1, "fire")
    keys = update(update(update(init(0), 1, "d"), 1, "s"), 1, "f")
    arrows == keys and restore(snapshot(arrows)) == arrows
        and Str.contains(view(init(0)), "[FIRE]")
        and Str.contains(hero_line({ ..hero(0, 1, 1), hp: 40 }, 0), "LOW")
}
