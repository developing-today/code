import lib.RocCap
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Tape

# Gauntlet Crawl: a real-time dungeon for one or two heroes.
#
# Three floors of 24 by 12 cells. Each hero walks one cell a beat with W A S D
# (player 2 with I J K L), fires one shot at a time the way they face with F
# (U), and drinks a potion with G (O). Buttons ([Up][Left][Down][Right],
# [FIRE], [POTION], [1]-[4], [Hint], [Next], [Reset]), words, symbols and
# capitals all canonicalise to the same single tape keys. H/[Hint] gives a
# state-aware hint and unknown inputs are answered, neither starting the
# beat; T/wait passes a beat once running. R/[Reset] retries the same seed
# and N/[Next] deals seed+1, both keeping the picked hero and player 2's
# seat via a short setup tape. Blocked presses say why, and the view always
# carries a Goal line plus a DANGER line when health is critical, a monster
# is adjacent, or the floor is crowded. Before the first beat, keys 1 to 4
# pick the first hero: the Warrior hits hardest, the Valkyrie wears the most
# armor, the Wizard's potions are strongest and the Elf's shots fly fastest.
# A second player joins at any time with one of their keys and takes the
# next hero.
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
    seat = (i + 1).to_str()
    if !h.alive {
        { ..turned, event: "P${seat} has fallen — the other hero must carry on, or press N/[Next] or R/[Reset]." }
    } else if h.moved {
        { ..turned, event: "P${seat} already moved this beat — that press only turned them; fire, wait (T), or move next beat." }
    } else if is_wall(m.floor, nx, ny) {
        { ..turned, event: "Blocked by a wall — try another way, or press H/[Hint]." }
    } else if gen_at(m, nx, ny) {
        { ..turned, event: "Blocked by a generator — face it and fire to destroy it." }
    } else if foe_at(m.monsters, nx, ny) {
        { ..turned, event: "Blocked by a monster — fire, step away, or drink a potion if you hold one." }
    } else if hero_at(m.heroes, nx, ny) {
        { ..turned, event: "Blocked by the other hero — move around them." }
    } else if door_at(m, nx, ny) {
        if m.keys == 0 {
            { ..turned, event: "Locked door — find a key (k) first; keys are shared by the party." }
        } else {
            opened = { ..turned, keys: m.keys - 1, doors: List.keep_if(m.doors, |d| !(d.x == nx and d.y == ny)), event: "Opened a door." }
            with_hero(opened, i, { ..h, moved: Bool.True })
        }
    } else {
        descend(pickup(with_hero({ ..turned, event: "" }, i, { ..h, x: nx, y: ny, moved: Bool.True }), i), i)
    }
}

fire : Model, U64 -> Model
fire = |m, i| {
    h = lead(m, i)
    seat = (i + 1).to_str()
    if !h.alive {
        { ..m, event: "P${seat} has fallen and cannot fire — press N/[Next] or R/[Reset] if the party is done." }
    } else if h.firing {
        { ..m, event: "P${seat} already has a shot in flight — wait for it to land before firing again." }
    } else {
        with_hero({ ..m, event: "" }, i, { ..h, firing: Bool.True, sx: h.x, sy: h.y, sdx: h.fx, sdy: h.fy })
    }
}

Blast : { gain : U64, gens : List(Gen) }

## A potion clears every monster and wounds every generator by the hero's magic.
potion : Model, U64 -> Model
potion = |m, i| {
    h = lead(m, i)
    seat = (i + 1).to_str()
    if !h.alive {
        { ..m, event: "P${seat} has fallen and cannot drink a potion." }
    } else if h.potions == 0 {
        { ..m, event: "P${seat} holds no potion — find a potion (!) first." }
    } else {
        mag = magic_of(h.cls)
        slain = List.fold(m.monsters, 0, |acc, e| acc + foe_points(e.kind))
        blast = List.fold(m.gens, { gain: slain, gens: [] }, |acc, g|
            if g.hp <= mag { { ..acc, gain: acc.gain + 100 } } else { { ..acc, gens: List.append(acc.gens, { ..g, hp: g.hp - mag }) } })
        blast_event = if List.len(m.monsters) == 0 { "The potion blasted the room — no monsters were there, but every generator was wounded." } else { "The potion blasted the room." }
        with_hero({ ..m, monsters: [], gens: blast.gens, event: blast_event }, i, { ..h, potions: h.potions - 1, score: h.score + blast.gain })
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
    stepped = { ..m, beat: m.beat + 1, path: Str.concat(m.path, "."), event: "" }
    flown = List.fold(RocList.indices(List.len(m.heroes)), stepped, |acc, i| fly(acc, i))
    after = drain(spawn(act(flown)))
    if List.any(after.heroes, |h| h.alive) { after } else { { ..after, phase: "lost", event: "The dungeon claimed the party." } }
}

## ---- input -----------------------------------------------------------------------

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", event: "Out of moves." } } else { m }

keyed : Model, Str -> Model
keyed = |m, key| if Str.count_utf8_bytes(m.path) >= max_path { capped(m) } else { capped({ ..m, path: Str.concat(m.path, key) }) }

## The beat starts on the first real action. Hint (h) and unknown (?) presses
## are taped so snapshots replay them, but they never start the beat or the
## health drain on their own.
started : Model -> Bool
started = |m| List.any(Str.to_utf8(m.path), |b| b != 104 and b != 63)

can_join : Model -> Bool
can_join = |m| {
    s = home(m.floor, 1)
    List.len(m.heroes) < 2 and !foe_at(m.monsters, s.x, s.y) and !hero_at(m.heroes, s.x, s.y)
}

join : Model -> Model
join = |m| {
    s = home(m.floor, 1)
    cls = (lead(m, 0).cls + 1) % 4
    who = name_of(cls)
    { ..m, heroes: List.append(m.heroes, hero(cls, s.x, s.y)), event: "Player 2 joined as the ${who}." }
}

pick : Model, U64 -> Model
pick = |m, cls| {
    h = lead(m, 0)
    who = name_of(cls)
    { ..m, heroes: [{ ..h, cls, hp: health_of(cls) }], event: "P1 ${who} ready — W A S D walk, F fire, G potion, H hint, N next, R reset." }
}

seat_two : Model, Str -> Model
seat_two = |m, key|
    if List.len(m.heroes) < 2 {
        if can_join(m) {
            keyed(join(m), key)
        } else {
            s = home(m.floor, 1)
            blocked_event = if foe_at(m.monsters, s.x, s.y) { "Player 2 cannot join yet — a monster stands on the join mark; clear it and press I J K L U or O again." } else { "Player 2 cannot join yet — the join mark is blocked; step clear and press I J K L U or O again." }
            keyed({ ..m, event: blocked_event }, key)
        }
    } else if key == "i" { keyed(walk(m, 1, 0, -1), key) }
    else if key == "k" { keyed(walk(m, 1, 0, 1), key) }
    else if key == "j" { keyed(walk(m, 1, -1, 0), key) }
    else if key == "l" { keyed(walk(m, 1, 1, 0), key) }
    else if key == "u" { keyed(fire(m, 1), key) }
    else { keyed(potion(m, 1), key) }

## A state-aware hint: survival first, then a crowded-floor potion, then
## keys and doors, then the goal. Taped as h, it never starts the beat.
hint_text : Model -> Str
hint_text = |m| {
    low = List.any(m.heroes, |h| h.alive and h.hp <= 50)
    held = List.any(m.heroes, |h| h.alive and h.potions > 0)
    crowded = List.len(m.monsters) >= 8
    monster_count = List.len(m.monsters).to_str()
    key_count = m.keys.to_str()
    floor_no = (m.floor + 1).to_str()
    key_waiting = List.any(m.items, |t| t.k == 107)
    if m.phase == "won" {
        "Hint: dungeon cleared — press N/[Next] for the next seed, or R/[Reset] to retry this seed with the same heroes."
    } else if m.phase == "lost" {
        "Hint: the run is over — press R/[Reset] to retry this seed with the same heroes, or N/[Next] for the next seed."
    } else if low {
        "Hint: health is critical (50 or less) — find food (%) to heal 100 and head for the exit (>); a potion blasts monsters but does not heal."
    } else if crowded and held {
        "Hint: the floor is crowded (${monster_count} monsters) and you hold a potion — drink it with G/[POTION] (P2: O) to clear every monster and wound every generator."
    } else if List.len(m.monsters) >= 12 {
        "Hint: ${monster_count} monsters crowd the floor and no potion is held — shoot the generators (G) to stop breeding, find a potion (!), or run for the exit (>)."
    } else if m.keys == 0 and List.len(m.doors) > 0 and key_waiting {
        "Hint: you hold no key — grab a key (k) before a door (D); keys are shared by the party."
    } else if m.keys > 0 and List.len(m.doors) > 0 {
        "Hint: you hold ${key_count} key(s) — walk into a door (D) to open it, then push toward the exit (>)."
    } else if List.len(m.gens) > 0 {
        "Hint: shoot the generators (G) to stop them breeding, grab food (%) and treasure ($), and reach the exit (>) on floor ${floor_no} of 3; health drains 1 per beat."
    } else {
        "Hint: no generators remain on floor ${floor_no} — grab food (%) or treasure ($) on the way and reach the exit (>)."
    }
}

## Reset and Next keep the picked hero and player 2's seat by replaying a
## short canonical setup tape (hero digit, plus j when P2 has joined) on the
## chosen seed, so the fresh run's snapshot restores exactly.
setup_tape : Model -> Str
setup_tape = |m| {
    digit = (lead(m, 0).cls + 1).to_str()
    join_part = if List.len(m.heroes) > 1 { "j" } else { "" }
    Str.concat(digit, join_part)
}

restart : Model, U64 -> Model
restart = |m, seed| play(start(seed), setup_tape(m))

## Buttons, words, symbols and capitals normalize to the tape's single keys,
## so replays and snapshots stay canonical whichever input the player used.
## Anything unrecognised canonicalises to ?, which is taped and answered
## without starting the beat.
normalize : Str -> Str
normalize = |key|
    if key == "w" or key == "W" or key == "up" or key == "Up" or key == "UP" or key == "[up]" or key == "[Up]" or key == "[UP]" or key == "north" or key == "North" or key == "^" or key == "[^]" or key == "arrowup" or key == "ArrowUp" { "w" }
    else if key == "s" or key == "S" or key == "down" or key == "Down" or key == "DOWN" or key == "[down]" or key == "[Down]" or key == "[DOWN]" or key == "south" or key == "South" or key == "v" or key == "V" or key == "[v]" or key == "[V]" or key == "arrowdown" or key == "ArrowDown" { "s" }
    else if key == "a" or key == "A" or key == "left" or key == "Left" or key == "LEFT" or key == "[left]" or key == "[Left]" or key == "[LEFT]" or key == "west" or key == "West" or key == "<" or key == "[<]" or key == "arrowleft" or key == "ArrowLeft" { "a" }
    else if key == "d" or key == "D" or key == "right" or key == "Right" or key == "RIGHT" or key == "[right]" or key == "[Right]" or key == "[RIGHT]" or key == "east" or key == "East" or key == ">" or key == "[>]" or key == "arrowright" or key == "ArrowRight" { "d" }
    else if key == "f" or key == "F" or key == "fire" or key == "Fire" or key == "FIRE" or key == "[fire]" or key == "[Fire]" or key == "[FIRE]" or key == "shoot" or key == "Shoot" or key == "SHOOT" or key == "[shoot]" or key == "[Shoot]" or key == "space" or key == "Space" or key == "[space]" or key == "enter" or key == "Enter" { "f" }
    else if key == "g" or key == "G" or key == "potion" or key == "Potion" or key == "POTION" or key == "[potion]" or key == "[Potion]" or key == "[POTION]" or key == "drink" or key == "Drink" or key == "DRINK" or key == "[drink]" or key == "[Drink]" { "g" }
    else if key == "h" or key == "H" or key == "hint" or key == "Hint" or key == "HINT" or key == "[hint]" or key == "[Hint]" or key == "[HINT]" or key == "help" or key == "Help" or key == "HELP" or key == "[help]" or key == "[Help]" { "h" }
    else if key == "n" or key == "N" or key == "next" or key == "Next" or key == "NEXT" or key == "[next]" or key == "[Next]" or key == "[NEXT]" { "n" }
    else if key == "r" or key == "R" or key == "reset" or key == "Reset" or key == "RESET" or key == "[reset]" or key == "[Reset]" or key == "[RESET]" or key == "retry" or key == "Retry" or key == "RETRY" or key == "[retry]" or key == "[Retry]" or key == "restart" or key == "Restart" or key == "RESTART" or key == "[restart]" or key == "[Restart]" { "r" }
    else if key == "t" or key == "T" or key == "wait" or key == "Wait" or key == "WAIT" or key == "[wait]" or key == "[Wait]" or key == "pass" or key == "Pass" or key == "[pass]" or key == "." { "t" }
    else if key == "1" or key == "[1]" { "1" }
    else if key == "2" or key == "[2]" { "2" }
    else if key == "3" or key == "[3]" { "3" }
    else if key == "4" or key == "[4]" { "4" }
    else if key == "i" or key == "I" or key == "[i]" or key == "[I]" { "i" }
    else if key == "j" or key == "J" or key == "[j]" or key == "[J]" { "j" }
    else if key == "k" or key == "K" or key == "[k]" or key == "[K]" { "k" }
    else if key == "l" or key == "L" or key == "[l]" or key == "[L]" { "l" }
    else if key == "u" or key == "U" or key == "[u]" or key == "[U]" { "u" }
    else if key == "o" or key == "O" or key == "[o]" or key == "[O]" { "o" }
    else { "?" }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key|
    if RocCap.is_beat(raw_key) {
        if m.phase != "in_progress" or !started(m) { m } else { capped(tick(m)) }
    } else {
        key = normalize(raw_key)
        if key == "r" { restart(m, m.seed) }
        else if key == "n" { restart(m, (m.seed + 1) % seed_count) }
        else if key == "h" { keyed({ ..m, event: hint_text(m) }, key) }
        else if key == "?" { keyed({ ..m, event: "Unknown input — press H/[Hint] for help; W A S D move, F fire, G potion, T wait, N next, R reset." }, key) }
        else if m.phase != "in_progress" {
            keyed({ ..m, event: "Run over — press N/[Next] for the next dungeon, or R/[Reset] to retry this seed with the same heroes." }, key)
        } else if key == "t" {
            if !started(m) {
                keyed({ ..m, event: "Waiting — the beat starts now; move, fire, or press H/[Hint]." }, key)
            } else {
                waited = tick(m)
                wait_event = if waited.phase == "in_progress" { "Waited a beat — health drained and the monsters moved." } else { waited.event }
                capped({ ..waited, path: Str.concat(m.path, key), event: wait_event })
            }
        } else if key == "w" { keyed(walk(m, 0, 0, -1), key) }
        else if key == "s" { keyed(walk(m, 0, 0, 1), key) }
        else if key == "a" { keyed(walk(m, 0, -1, 0), key) }
        else if key == "d" { keyed(walk(m, 0, 1, 0), key) }
        else if key == "f" { keyed(fire(m, 0), key) }
        else if key == "g" { keyed(potion(m, 0), key) }
        else if key == "1" or key == "2" or key == "3" or key == "4" {
            if m.beat != 0 {
                keyed({ ..m, event: "Hero pick is locked once the beat has started — R/[Reset] retries with the same hero, then press 1-4 before the first beat to change." }, key)
            } else if List.len(m.heroes) > 1 {
                keyed({ ..m, event: "Hero pick is locked after player 2 joins — R/[Reset] keeps both heroes." }, key)
            } else {
                keyed(pick(m, (U64.from_str(key) ?? 1) - 1), key)
            }
        } else if key == "i" or key == "j" or key == "k" or key == "l" or key == "u" or key == "o" { seat_two(m, key) }
        else { keyed({ ..m, event: "Unknown input — press H/[Hint] for help; W A S D move, F fire, G potion, T wait, N next, R reset." }, "?") }
    }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress", 200)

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
    seat_no = (i + 1).to_str()
    hero_name = name_of(h.cls)
    who = "P${seat_no} ${hero_name}"
    hp_no = h.hp.to_str()
    potion_no = h.potions.to_str()
    score_no = h.score.to_str()
    low_part = if h.hp <= 50 { "  LOW — find food (%) or drink a potion!" } else { "" }
    if h.alive {
        "${who}  Health ${hp_no}${low_part}  Potions ${potion_no}  Score ${score_no}"
    } else {
        "${who}  fallen  Score ${score_no}"
    }
}

party_lines : Model -> Str
party_lines = |m| {
    lines = List.map_with_index(m.heroes, |h, i| hero_line(h, i))
    seats = if List.len(m.heroes) < 2 { List.append(lines, "P2 press I J K L to join") } else { lines }
    Str.join_with(seats, "\n")
}

## A DANGER line when health is critical, a monster stands next to a hero,
## or at least a dozen monsters crowd the floor.
danger_line : Model -> Str
danger_line = |m| {
    low = List.any(m.heroes, |h| h.alive and h.hp <= 50)
    adjacent = List.any(m.monsters, |e| List.any(m.heroes, |h| h.alive and I64.abs(h.x - e.x) + I64.abs(h.y - e.y) == 1))
    crowded = List.len(m.monsters) >= 12
    reasons_a = if low { ["health at or below 50 — find food (%)"] } else { [] }
    reasons_b = if adjacent { List.append(reasons_a, "monster adjacent — move or fire now") } else { reasons_a }
    reasons = if crowded { List.append(reasons_b, "12 or more monsters crowd the floor — potion or exit") } else { reasons_b }
    if List.len(reasons) == 0 {
        ""
    } else {
        joined = Str.join_with(reasons, "; ")
        "DANGER: ${joined}."
    }
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase != "in_progress" and (Str.contains(m.event, "Hint:") or Str.contains(m.event, "Run over") or Str.contains(m.event, "Unknown input")) { m.event }
    else if m.phase == "won" { "The party escaped the dungeon! Press N/[Next] for the next dungeon, or R/[Reset] to retry this seed with the same heroes." }
    else if m.phase == "lost" and m.event == "Out of moves." { "Out of moves. Press N/[Next] for the next dungeon, or R/[Reset] to retry this seed with the same heroes." }
    else if m.phase == "lost" { "The dungeon claimed the party. Press N/[Next] for the next dungeon, or R/[Reset] to retry this seed with the same heroes." }
    else if !started(m) and m.event == "" { "1-4 pick a hero, W A S D walk, F fires, G drinks a potion, H hint. The beat starts on the first action; hint and unknown inputs do not start it." }
    else if m.event != "" { m.event }
    else { "Shoot the generators and find food before your health runs out." }

points : Model -> U64
points = |m| List.fold(m.heroes, 0, |acc, h| acc + h.score)

view : Model -> Str
view = |m| {
    floor_no = (m.floor + 1).to_str()
    beat_no = m.beat.to_str()
    key_no = m.keys.to_str()
    monster_no = List.len(m.monsters).to_str()
    score_no = points(m).to_str()
    seed_no = m.seed.to_str()
    head = "GAUNTLET CRAWL  Floor ${floor_no} of 3  Beat ${beat_no}  Keys ${key_no}  Monsters ${monster_no}  Score ${score_no}"
    goal = "Goal: reach the exit (>) on each of 3 floors and escape — shoot generators (G), grab keys (k), food (%) and potions (!); health drains 1 per beat. Seed ${seed_no}."
    danger = danger_line(m)
    danger_part = if danger == "" { "" } else { Str.concat(danger, "\n") }
    board = Str.join_with(board_rows(m), "\n")
    party = party_lines(m)
    message = notice(m)
    buttons = "[Up][Left][Down][Right] [FIRE][POTION] [1][2][3][4] [Hint][Next][Reset]  W A S D walk  F fire  G potion  T wait  H hint  N next  R reset  P2 I J K L walk  U fire  O potion"
    "${head}\n${goal}\n${danger_part}${board}\n${party}\n${message}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)
quoted : Str -> Str
quoted = |s| "\"${s}\""

hero_json : Hero -> Str
hero_json = |h| {
    hero_name = name_of(h.cls)
    hp_no = h.hp.to_str()
    alive_text = if h.alive { "true" } else { "false" }
    potion_no = h.potions.to_str()
    score_no = h.score.to_str()
    "{\"hero\":\"${hero_name}\",\"hp\":${hp_no},\"alive\":${alive_text},\"potions\":${potion_no},\"score\":${score_no}}"
}

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    humans = List.len(m.heroes).to_str()
    seed_no = m.seed.to_str()
    floor_no = (m.floor + 1).to_str()
    beat_no = m.beat.to_str()
    key_no = m.keys.to_str()
    monster_no = List.len(m.monsters).to_str()
    gen_no = List.len(m.gens).to_str()
    seats = Str.join_with(List.map_with_index(m.heroes, |_h, i| quoted(Str.concat("p", (i + 1).to_str()))), ",")
    each = Str.join_with(List.map_with_index(m.heroes, |h, i| {
        seat_no = (i + 1).to_str()
        seat_score = h.score.to_str()
        "\"p${seat_no}\":${seat_score}"
    }), ",")
    result = "{\"app_id\":\"gauntlet-crawl\",\"result_kind\":\"completion\",\"players\":[${seats}],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Gauntlet Crawl ${m.phase} on floor ${floor_no} at beat ${beat_no}\"}"
    board = Str.join_with(List.map(board_rows(m), quoted), ",")
    party = Str.join_with(List.map(m.heroes, hero_json), ",")
    "{\"seat\":1,\"humans\":${humans},\"cpu\":false,\"score\":${pts},${each},\"seed\":${seed_no},\"floor\":${floor_no},\"beat\":${beat_no},\"keys\":${key_no},\"monsters\":${monster_no},\"generators\":${gen_no},\"party\":[${party}],\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick.
step_key : Model, Str -> Model
step_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed; the tape holds every accepted input as a single
# canonical key (h hint, ? unknown, t wait included), so restore rebuilds
# the whole run. Legacy GC1 snapshots replay unchanged.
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

# Keys 1-4 pick the first hero before the first beat only; a late pick is
# answered and taped, not silently dropped.
expect {
    wizard = play(init(0), "3")
    late = play(init(0), "3.2")
    lead(wizard, 0).cls == 2 and lead(wizard, 0).hp == 440 and Str.contains(wizard.event, "Wizard ready")
    and lead(late, 0).cls == 2 and late.path == "3.2" and Str.contains(late.event, "Hero pick is locked")
}

# Player 2 joins as the next hero on their mark; the pick keys then answer
# that the pick is locked instead of doing nothing silently.
expect {
    pair = play(init(0), "j")
    locked = play(init(0), "j1")
    pair.heroes == [hero(0, 1, 1), hero(1, 1, 2)] and pair.event == "Player 2 joined as the Valkyrie."
    and locked.heroes == pair.heroes and locked.path == "j1" and Str.contains(locked.event, "locked after player 2 joins")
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
    and List.len(shut.doors) == 3 and hero_spots(shut) == [{ x: 6, y: 3 }] and Str.contains(shut.event, "Locked door")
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
    and update(alone(hero(0, 1, 1)), 1, "g") == { ..alone(hero(0, 1, 1)), path: "g", event: "P1 holds no potion — find a potion (!) first." }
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

# The won route offers Next and Reset: Reset retries seed 5 keeping the
# Valkyrie, Next deals seed 6 with her, and beats no longer move the party.
expect {
    out = play(init(5), route_five)
    retried = update(out, 1, "[Reset]")
    nexted = update(out, 1, "[Next]")
    blocked = update(out, 1, "d")
    update(out, 1, "tick") == out and Str.contains(blocked.event, "Run over") and blocked.path == Str.concat(out.path, "d")
    and retried.seed == 5 and retried.path == "2" and retried.heroes == [hero(1, 1, 1)] and retried.phase == "in_progress" and restore(snapshot(retried)) == retried
    and nexted.seed == 6 and nexted.path == "2" and nexted.heroes == [hero(1, 1, 1)] and restore(snapshot(nexted)) == nexted
    and Str.contains(view(out), "[Next]") and Str.contains(view(out), "[Reset]")
}
expect restore(snapshot(play(init(7), "dd.s..f.jk."))) == play(init(7), "dd.s..f.jk.")
expect {
    snap = snapshot(play(init(0), "s."))
    restore(Str.concat(snap, "q")) == init(0)
}
expect restore("GC1") == init(0) and restore("GC100s.") == init(0) and restore("bad") == init(0) and restore("GC199") == init(89)
expect Str.contains(records(play(init(5), route_five)), "\"outcome\":\"won\"") and Str.contains(records(play(init(5), route_five)), "\"seed\":5") and Str.contains(records(init(0)), "\"board\":[\"")
expect Str.contains(records(play(init(0), "j")), "\"players\":[\"p1\",\"p2\"]")
expect Str.contains(wants(play(init(0), "s")), "time.tick:200") and !Str.contains(wants(init(0)), "time.tick")
expect {
    unknown = update(init(0), 1, "q")
    capped_w = update(init(0), 1, "W")
    unknown.path == "?" and Str.contains(unknown.event, "Unknown input") and capped_w.path == "w" and Str.contains(capped_w.event, "Blocked by a wall")
}

# Arrows/words/buttons replay identically to WASD/F/G (lane RG oracle).
expect {
    arrows = update(update(update(init(0), 1, "right"), 1, "down"), 1, "fire")
    keys = update(update(update(init(0), 1, "d"), 1, "s"), 1, "f")
    arrows == keys and restore(snapshot(arrows)) == arrows
        and Str.contains(view(init(0)), "[FIRE]")
        and Str.contains(hero_line({ ..hero(0, 1, 1), hp: 40 }, 0), "LOW")
}

# Hint and unknown presses are taped and answered, but neither starts the
# beat, the subscription, or the health drain.
expect {
    hinted = update(init(0), 1, "[Hint]")
    unknown = update(init(0), 1, "q")
    moved = update(hinted, 1, "d")
    hinted.path == "h" and Str.contains(hinted.event, "Hint:") and hinted.beat == 0 and lead(hinted, 0).hp == 500
    and unknown.path == "?" and Str.contains(unknown.event, "Unknown input") and unknown.beat == 0 and lead(unknown, 0).hp == 500
    and update(hinted, 1, "tick") == hinted and update(unknown, 1, "tick") == unknown
    and !Str.contains(wants(hinted), "time.tick") and !Str.contains(wants(unknown), "time.tick")
    and update(init(0), 1, "H") == hinted and update(init(0), 1, "help") == hinted
    and restore(snapshot(hinted)) == hinted and restore(snapshot(unknown)) == unknown
    and moved.path == "hd" and Str.contains(wants(moved), "time.tick:200")
}

# Hints are state-aware: critical health first, then a crowded-floor potion,
# then keys and doors, then the goal; a finished run points at Next/Reset.
expect {
    crowd_foes = List.repeat({ x: 9, y: 9, hp: 1, kind: 0 }, 12)
    critical = update({ ..alone({ ..hero(0, 1, 1), hp: 40, potions: 1 }), monsters: crowd_foes }, 1, "h")
    crowded = update({ ..alone({ ..hero(0, 1, 1), potions: 1 }), monsters: crowd_foes }, 1, "h")
    key_hint = update(init(0), 1, "h")
    held_key = update({ ..init(0), keys: 1 }, 1, "h")
    goal_hint = update({ ..init(0), doors: [] }, 1, "h")
    over_hint = update({ ..init(0), phase: "lost" }, 1, "h")
    Str.contains(critical.event, "health is critical") and Str.contains(critical.event, "food (%)")
    and Str.contains(crowded.event, "crowded (12 monsters)") and Str.contains(crowded.event, "[POTION]")
    and Str.contains(key_hint.event, "grab a key (k)")
    and Str.contains(held_key.event, "you hold 1 key(s)") and Str.contains(held_key.event, "door (D)")
    and Str.contains(goal_hint.event, "shoot the generators (G)") and Str.contains(goal_hint.event, "exit (>)")
    and Str.contains(over_hint.event, "R/[Reset]") and Str.contains(over_hint.event, "N/[Next]") and over_hint.path == "h"
}

# Every declared button, symbol, word and capital tapes exactly like its
# single key, for both players; wait tapes as t and passes one beat.
expect {
    buttons = List.fold(["[Up]", "[Right]", "[Down]", "[FIRE]", "[POTION]", "[Hint]"], init(0), |m, k| update(m, 1, k))
    symbols = List.fold(["^", ">", "v", "[FIRE]", "[POTION]", "help"], init(0), |m, k| update(m, 1, k))
    words = List.fold(["north", "east", "south", "shoot", "drink", "help"], init(0), |m, k| update(m, 1, k))
    capitals = List.fold(["W", "D", "S", "F", "G", "H"], init(0), |m, k| update(m, 1, k))
    pair_caps = List.fold(["J", "L", "K", "U"], init(0), |m, k| update(m, 1, k))
    waited = update(play(init(0), "d"), 1, "wait")
    buttons == play(init(0), "wdsfgh") and buttons.path == "wdsfgh" and restore(snapshot(buttons)) == buttons
    and symbols == buttons and words == buttons and capitals == buttons
    and pair_caps == play(init(0), "jlku") and List.len(pair_caps.heroes) == 2
    and update(init(0), 1, "[3]") == play(init(0), "3")
    and waited == update(play(init(0), "d"), 1, "t") and waited.path == "dt" and waited.beat == 1 and Str.contains(waited.event, "Waited a beat")
    and restore(snapshot(waited)) == waited
}

# The view always carries the Goal line and the full button row; DANGER
# appears for critical health, an adjacent monster, or a crowded floor, and
# finished runs offer Next and Reset.
expect {
    fresh_view = view(init(0))
    low_view = view(alone({ ..hero(0, 1, 1), hp: 50 }))
    adjacent_view = view({ ..init(0), monsters: [{ x: 2, y: 1, hp: 1, kind: 0 }] })
    crowd_view = view({ ..init(0), monsters: List.repeat({ x: 9, y: 9, hp: 1, kind: 0 }, 12) })
    won_view = view({ ..init(0), phase: "won" })
    lost_view = view({ ..init(0), phase: "lost" })
    Str.contains(fresh_view, "Goal: reach the exit (>)") and !Str.contains(fresh_view, "DANGER:")
    and Str.contains(fresh_view, "[Up][Left][Down][Right]") and Str.contains(fresh_view, "[FIRE][POTION]")
    and Str.contains(fresh_view, "[1][2][3][4]") and Str.contains(fresh_view, "[Hint][Next][Reset]")
    and Str.contains(low_view, "DANGER: health at or below 50")
    and Str.contains(adjacent_view, "DANGER: monster adjacent")
    and Str.contains(crowd_view, "DANGER: 12 or more monsters")
    and Str.contains(won_view, "Goal:") and Str.contains(won_view, "[Next]") and Str.contains(won_view, "[Reset]")
    and Str.contains(lost_view, "The dungeon claimed the party.") and Str.contains(lost_view, "[Next]") and Str.contains(lost_view, "[Reset]")
}

# Blocked presses each say why and stay on the tape; a successful move or
# shot clears the stale message.
expect {
    wall = update(init(0), 1, "W")
    moved_twice = play(init(0), "ss")
    fired_twice = play(init(0), "ff")
    no_potion = update(init(0), 1, "[POTION]")
    shut_door = update(alone(hero(0, 6, 3)), 1, "d")
    join_blocked = update(alone(hero(0, 1, 2)), 1, "J")
    gen_blocked = update(alone(hero(0, 14, 1)), 1, "d")
    foe_blocked = update({ ..alone(hero(0, 1, 1)), monsters: [{ x: 2, y: 1, hp: 1, kind: 0 }] }, 1, "d")
    hero_blocked = play(init(0), "js")
    cleared = update(wall, 1, "d")
    Str.contains(wall.event, "Blocked by a wall") and wall.path == "w" and restore(snapshot(wall)) == wall
    and Str.contains(moved_twice.event, "already moved this beat") and restore(snapshot(moved_twice)) == moved_twice
    and Str.contains(fired_twice.event, "shot in flight") and fired_twice.path == "ff" and restore(snapshot(fired_twice)) == fired_twice
    and Str.contains(no_potion.event, "holds no potion") and no_potion.path == "g"
    and Str.contains(shut_door.event, "Locked door")
    and Str.contains(join_blocked.event, "cannot join yet") and join_blocked.path == "j" and List.len(join_blocked.heroes) == 1
    and Str.contains(gen_blocked.event, "Blocked by a generator")
    and Str.contains(foe_blocked.event, "Blocked by a monster")
    and Str.contains(hero_blocked.event, "Blocked by the other hero")
    and cleared.event == "" and hero_spots(cleared) == [{ x: 2, y: 1 }] and update(wall, 1, "f").event == ""
}

# Reset retries the same seed and Next deals seed+1 (wrapping at 90), both
# keeping the picked hero and player 2's seat on a short setup tape.
expect {
    run = play(init(5), "2jd.s")
    retried = update(run, 1, "[Reset]")
    nexted = update(run, 1, "N")
    wrapped = update(init(89), 1, "[Next]")
    retried.seed == 5 and retried.path == "2j" and retried.beat == 0 and retried.phase == "in_progress"
    and retried.heroes == [hero(1, 1, 1), hero(2, 1, 2)] and restore(snapshot(retried)) == retried
    and update(run, 1, "R") == retried and update(run, 1, "retry") == retried and update(run, 1, "restart") == retried
    and nexted.seed == 6 and nexted.path == "2j" and nexted.heroes == retried.heroes and restore(snapshot(nexted)) == nexted
    and update(run, 1, "next") == nexted and update(retried, 1, "n") == nexted
    and wrapped.seed == 0 and wrapped.path == "1" and wrapped.heroes == [hero(0, 1, 1)]
}

# Losing to completion still offers a way on: Next deals seed 1 fresh and
# Reset retries seed 0, both with the same hero and exact snapshots.
expect {
    idle = play(init(0), "s${dots(200)}")
    nexted = update(idle, 1, "[Next]")
    retried = update(idle, 1, "R")
    idle.phase == "lost" and Str.contains(view(idle), "[Next]") and Str.contains(view(idle), "[Reset]")
    and nexted.seed == 1 and nexted.path == "1" and nexted.beat == 0 and nexted.phase == "in_progress"
    and nexted.heroes == [hero(0, 1, 1)] and restore(snapshot(nexted)) == nexted
    and retried.seed == 0 and retried.path == "1" and retried.heroes == [hero(0, 1, 1)] and restore(snapshot(retried)) == retried
}
