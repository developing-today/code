import lib.RocCap
import rng.Rng
import lib.RocText
import lib.RocList
import kit.Tape
import primitives.OptionalCap
import primitives.Cohort

# Gauntlet Crawl: a real-time dungeon for one or two heroes.
#
# Three floors of 24 by 12 cells. Each hero walks one cell a beat with W A S D
# (player 2 with I J K L), fires one shot at a time the way they face with F
# (U), and drinks a potion with G (O). The state-aware Buttons row
# ([1]-[4][Harder] before the first action, [Up][Left][Down][Right],
# [FIRE], [POTION], [Wait], [Hint], [Next], [Reset], P2
# [I][J][K][L][U][O]; only [Next][Reset][Hint] once the run is over),
# words, symbols and any capitalisation all canonicalise to the same
# single tape keys. H/[Hint] gives a state-aware hint and unknown inputs
# are answered; picking a hero, player 2 joining, raising the difficulty
# tier with X/[Harder], hints and unknown inputs do not start the beat, so
# Reset/Next setup never drains health before the first real action.
# T/wait passes a beat. R/[Reset] retries the same seed and N/[Next]
# deals seed+1, both keeping the picked hero and player 2's seat via a
# short setup tape; mid-run either press must be repeated to confirm
# abandoning the run (any other key keeps playing, beats do not disarm).
# Winning then Next raises the difficulty tier (generators breed faster
# and tougher, capped at tier 2), losing then Next lowers it, and a
# finished run is graded. Blocked presses say why, and the view always
# carries a Goal line plus a DANGER line while the run is live and health
# is critical, a monster is adjacent, or the floor is crowded. Before the first beat, keys 1 to 4
# pick the first hero: the Warrior hits hardest, the Valkyrie wears the most
# armor, the Wizard's potions are strongest and the Elf's shots fly fastest.
# A second player joins at any time with one of their keys and takes the
# next hero.
#
# Generators (G) breed ghosts and grunts on a beat that quickens floor by
# floor and tier by tier; ghosts walk every beat and burst on a hero for 10
# health, grunts walk every second beat and club for 6 every time they act,
# both less the hero's armor. Health also drains by 1 every beat, which is
# what bounds monster-score farming. Food (%) restores 100, treasure ($)
# scores 100, keys (k) open doors (D) at once and potions (!) blast every
# monster on the floor and wound the generators. A locked door can also be
# battered down by pressing into it on three beats, so wasting a key on a
# shortcut door can never softlock a floor whose exit sits behind a door.
# Stepping on the exit (>) takes the party down a floor; leaving the third
# floor wins. The party falls when every hero has.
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
Door : { x : I64, y : I64, hp : I64 }
Cell : { x : I64, y : I64, c : U8 }

Model : {
    seed : U64, rng : U64, beat : U64, floor : U64, keys : U64,
    heroes : List(Hero), monsters : List(Foe), gens : List(Gen), items : List(Item), doors : List(Door),
    phase : Str, path : Str, event : Str, confirm : Str, tier : U64, paused : Bool,
    refused_caps : List(Str),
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

## Difficulty tiers 0-2 shave a beat off the breeding gap, never below 4.
gen_gap_tier : U64, U64 -> U64
gen_gap_tier = |floor, tier| {
    gap = gen_gap(floor)
    if gap > 4 + tier { gap - tier } else { 4 }
}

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
    gens = List.map(List.keep_if(all, |t| t.c == 71), |t| { x: t.x, y: t.y, hp: gen_hp(floor) + U64.to_i64_wrap(m.tier) })
    items = List.map(List.keep_if(all, |t| is_item(t.c)), |t| { x: t.x, y: t.y, k: t.c })
    doors = List.map(List.keep_if(all, |t| t.c == 68), |t| { x: t.x, y: t.y, hp: 3 })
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
        phase: "in_progress", path: "", event: "", confirm: "", tier: 0, paused: Bool.False,
        refused_caps: [],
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
                new_hp = if h.hp + 100 > 999 { 999 } else { h.hp + 100 }
                healed_no = (new_hp - h.hp).to_str()
                with_hero({ ..left, event: "Ate the food (+${healed_no} health)." }, i, { ..h, hp: new_hp })
            } else if t.k == 36 {
                with_hero({ ..left, event: "Took the treasure (+100 score)." }, i, { ..h, score: h.score + 100 })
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
            { ..out, phase: "won", event: "The party escaped the dungeon! (+500 score)" }
        } else {
            gap_no = gen_gap_tier(m.floor + 1, m.tier).to_str()
            { ..load(out, m.floor + 1), event: "Down to floor ${(m.floor + 2).to_str()} (+500 score) — generators here are tougher and breed every ${gap_no} beats, faster than above." }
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
            battered = List.map(m.doors, |d| if d.x == nx and d.y == ny { { ..d, hp: d.hp - 1 } } else { d })
            left = List.fold(battered, 0, |acc, d| if d.x == nx and d.y == ny { d.hp } else { acc })
            if left <= 0 {
                opened = { ..turned, doors: List.keep_if(battered, |d| d.hp > 0), event: "Battered the locked door down — no key needed, but it cost three beats." }
                with_hero(opened, i, { ..h, moved: Bool.True })
            } else {
                left_no = left.to_str()
                hit = { ..turned, doors: battered, event: "Locked door — battering it (${left_no} more press(es) on later beats), or find a key (k); keys are shared by the party." }
                with_hero(hit, i, { ..h, moved: Bool.True })
            }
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
        fire_event = if is_wall(m.floor, h.x + h.fx, h.y + h.fy) {
            "P${seat} fired into a wall — the shot will fizzle; turn with a move press first."
        } else if door_at(m, h.x + h.fx, h.y + h.fy) {
            "P${seat} fired at a door — doors block shots; open it with a key, batter it by pressing into it, or shoot elsewhere."
        } else {
            ""
        }
        with_hero({ ..m, event: fire_event }, i, { ..h, firing: Bool.True, sx: h.x, sy: h.y, sdx: h.fx, sdy: h.fy })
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
    } else if List.len(m.monsters) == 0 and List.len(m.gens) == 0 {
        { ..m, event: "P${seat} saves the potion — no monsters or generators on this floor to blast." }
    } else {
        mag = magic_of(h.cls)
        slain = List.fold(m.monsters, 0, |acc, e| acc + foe_points(e.kind))
        blast = List.fold(m.gens, { gain: slain, gens: [] }, |acc, g|
            if g.hp <= mag { { ..acc, gain: acc.gain + 100 } } else { { ..acc, gens: List.append(acc.gens, { ..g, hp: g.hp - mag }) } })
        gain_no = blast.gain.to_str()
        blast_event = if List.len(m.monsters) == 0 { "The potion blasted the room (+${gain_no} score) — no monsters were there, but every generator was wounded." } else { "The potion blasted the room (+${gain_no} score)." }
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
                    fizzle = if door_at(st, nx, ny) { "Shot fizzled against a door — doors block shots." } else { "Shot fizzled against a wall." }
                    { m: { ..st, event: fizzle }, h: { ..h, firing: Bool.False }, live: Bool.False }
                } else if gen_at(st, nx, ny) {
                    broke = List.any(st.gens, |g| g.x == nx and g.y == ny and g.hp <= power)
                    hurt = List.map(st.gens, |g| if g.x == nx and g.y == ny { { ..g, hp: g.hp - power } } else { g })
                    gain = if broke { 100 } else { 0 }
                    hit_msg = if broke { "Generator destroyed (+100 score) — one less breeder." } else { "Shot wounded a generator." }
                    { m: { ..st, gens: List.keep_if(hurt, |g| g.hp > 0), event: hit_msg }, h: { ..h, firing: Bool.False, score: h.score + gain }, live: Bool.False }
                } else if foe_at(st.monsters, nx, ny) {
                    gain = List.fold(st.monsters, 0, |sum, e| if e.x == nx and e.y == ny and e.hp <= power { sum + foe_points(e.kind) } else { sum })
                    hurt = List.map(st.monsters, |e| if e.x == nx and e.y == ny { { ..e, hp: e.hp - power } } else { e })
                    gain_no = gain.to_str()
                    hit_msg = if gain > 0 { "Shot slew a monster (+${gain_no} score)." } else { "Shot wounded a monster." }
                    { m: { ..st, monsters: List.keep_if(hurt, |e| e.hp > 0), event: hit_msg }, h: { ..h, firing: Bool.False, score: h.score + gain }, live: Bool.False }
                } else {
                    { ..acc, h: { ..h, sx: nx, sy: ny } }
                }
            })
        with_hero(went.m, i, went.h)
    }
}

Near : { best : I64, at : U64, found : Bool }
Fray : { done : List(Foe), heroes : List(Hero), msg : Str }

## Each monster on its pace strikes an adjacent hero or steps at the nearest,
## along the longer gap first and the other way when that cell is taken.
act : Model -> Model
act = |m| {
    beat = m.beat
    orig = m.monsters
    went = List.fold_with_index(orig, { done: [], heroes: m.heroes, msg: m.event }, |acc, e, idx|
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
                    seat_no = (near.at + 1).to_str()
                    dmg_no = dmg.to_str()
                    bite_msg = if e.kind == 1 { "A grunt clubbed P${seat_no} for ${dmg_no} health." } else { "A ghost burst on P${seat_no} for ${dmg_no} health." }
                    if e.kind == 1 { { done: List.append(acc.done, e), heroes, msg: bite_msg } } else { { ..acc, heroes, msg: bite_msg } }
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
    { ..m, monsters: went.done, heroes: went.heroes, event: went.msg }
}

## On the floor's beat every generator draws a side and a kind from the stream
## and breeds there if the cell is clear and the floor is not crowded.
spawn : Model -> Model
spawn = |m|
    if m.beat % gen_gap_tier(m.floor, m.tier) != 0 {
        m
    } else {
        bred = List.fold(m.gens, m, |acc, g| {
            rng = Rng.step(acc.rng)
            r = rng / 256
            way = r % 4
            kind = if (r / 4) % 3 == 0 { 1 } else { 0 }
            x = if way == 1 { g.x + 1 } else if way == 3 { g.x - 1 } else { g.x }
            y = if way == 0 { g.y - 1 } else if way == 2 { g.y + 1 } else { g.y }
            clear = List.len(acc.monsters) < crowd and !is_wall(acc.floor, x, y) and !door_at(acc, x, y) and !gen_at(acc, x, y) and !foe_at(acc.monsters, x, y) and !hero_at(acc.heroes, x, y) and !item_at(acc, x, y) and !is_exit(acc.floor, x, y)
            if clear { { ..acc, rng, monsters: List.append(acc.monsters, { x, y, hp: foe_hp(kind), kind }) } } else { { ..acc, rng } }
        })
        spawned = List.len(bred.monsters) - List.len(m.monsters)
        if spawned > 0 and bred.event == "" {
            spawned_no = spawned.to_str()
            { ..bred, event: "Generators bred ${spawned_no} monster(s) — shoot the generators (G) to stop them." }
        } else {
            bred
        }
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
    fallen = List.fold_with_index(after.heroes, "", |msg, h, i| {
        was = lead(flown, i)
        if was.alive and !h.alive and msg == "" {
            seat_no = (i + 1).to_str()
            "P${seat_no} has fallen — the other hero must carry on, or press N/[Next] or R/[Reset]."
        } else {
            msg
        }
    })
    if List.any(after.heroes, |h| h.alive) {
        if fallen != "" { { ..after, event: fallen } } else { after }
    } else {
        { ..after, phase: "lost", event: "The dungeon claimed the party." }
    }
}

## ---- input -----------------------------------------------------------------------

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { { ..m, phase: "lost", event: "Out of moves." } } else { m }

## Every taped key but the confirming repeat disarms a pending Reset/Next.
keyed : Model, Str -> Model
keyed = |m, key| if Str.count_utf8_bytes(m.path) >= max_path { capped(m) } else { capped({ ..m, confirm: "", path: Str.concat(m.path, key) }) }

## The beat starts on the first real action. Hero picks (1-4), player 2's
## joining press (their first taped key), hint (h) and unknown (?) presses
## are taped so snapshots replay them, but none of them starts the beat or
## the health drain on its own; a second player-2 key is a real action.
started : Model -> Bool
started = |m| {
    bytes = Str.to_utf8(m.path)
    p1_action = List.any(bytes, |b| b == 119 or b == 97 or b == 115 or b == 100 or b == 102 or b == 103 or b == 116)
    p2_keys = List.len(List.keep_if(bytes, |b| b == 105 or b == 106 or b == 107 or b == 108 or b == 117 or b == 111))
    p1_action or (List.len(m.heroes) >= 2 and p2_keys >= 2)
}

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
    seed_no = m.seed.to_str()
    { ..m, heroes: List.append(m.heroes, hero(cls, s.x, s.y)), event: "Player 2 joined as the ${who} on seed ${seed_no} — that press only joins; I J K L move, U fires, O drinks a potion." }
}

pick : Model, U64 -> Model
pick = |m, cls| {
    h = lead(m, 0)
    who = name_of(cls)
    seed_no = m.seed.to_str()
    { ..m, heroes: [{ ..h, cls, hp: health_of(cls) }], event: "P1 ${who} ready on seed ${seed_no} — W A S D walk, F fire, G potion, H hint, N next, R reset. The beat starts on your first action." }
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
    adjacent = List.any(m.monsters, |e| List.any(m.heroes, |h| h.alive and I64.abs(h.x - e.x) + I64.abs(h.y - e.y) == 1))
    gap_no = gen_gap_tier(m.floor, m.tier).to_str()
    key_part = if m.keys == 0 and List.len(m.doors) > 0 and key_waiting { " On the way, grab a key (k) before a door (D);" } else { "" }
    if m.phase == "won" {
        "Hint: dungeon cleared — press N/[Next] for the next seed at a harder tier, or R/[Reset] to retry this seed and tier with the same heroes."
    } else if m.phase == "lost" {
        "Hint: the run is over — press R/[Reset] to retry this seed and tier with the same heroes, or N/[Next] for the next seed at an easier tier."
    } else if !started(m) {
        "Hint: pick or change P1 with 1-4 before the first action (Warrior hits hardest, Valkyrie is armored, Wizard potions are strongest, Elf shots are fastest); W A S D walk, F fire, G potion, T wait, and P2 joins with I J K L U O; X/[Harder] raises the difficulty tier before or during the run.${key_part} reach the exit (>) on all 3 floors — the beat and health drain start on the first real action, not on a pick, join, hint or unknown input."
    } else if low {
        "Hint: health is critical (50 or less) — find food (%) to heal 100 and head for the exit (>); a potion blasts monsters but does not heal."
    } else if crowded and held {
        "Hint: the floor is crowded (${monster_count} monsters) and you hold a potion — drink it with G/[POTION] (P2: O) to clear every monster and wound every generator."
    } else if List.len(m.monsters) >= 12 {
        "Hint: ${monster_count} monsters crowd the floor and no potion is held — shoot the generators (G) to stop breeding, find a potion (!), or run for the exit (>)."
    } else if adjacent {
        "Hint: a monster is adjacent — fire (F, P2: U), step away, or drink a potion (G, P2: O) if you hold one; ghosts burst and grunts club for health less armor."
    } else if m.keys == 0 and List.len(m.doors) > 0 and key_waiting {
        "Hint: you hold no key — grab a key (k) before a door (D); keys are shared by the party."
    } else if m.keys == 0 and List.len(m.doors) > 0 {
        "Hint: no key is left on this floor — batter a locked door (D) down by pressing into it on three beats, or find another route to the exit (>)."
    } else if m.keys > 0 and List.len(m.doors) > 0 {
        "Hint: you hold ${key_count} key(s) — walk into a door (D) to open it, then push toward the exit (>)."
    } else if List.len(m.gens) > 0 {
        "Hint: shoot the generators (G) to stop them breeding every ${gap_no} beats, grab food (%) and treasure ($), and reach the exit (>) on floor ${floor_no} of 3; health drains 1 per beat."
    } else {
        "Hint: no generators remain on floor ${floor_no} — grab food (%) or treasure ($) on the way and reach the exit (>)."
    }
}

## Reset and Next keep the picked hero and player 2's seat by replaying a
## short canonical setup tape (hero digit, plus j when P2 has joined, plus
## one x per difficulty tier) on the chosen seed, so the fresh run's
## snapshot restores exactly. Legacy tapes carry no x and replay at tier 0.
setup_tape : Model, U64 -> Str
setup_tape = |m, tier| {
    digit = (lead(m, 0).cls + 1).to_str()
    join_part = if List.len(m.heroes) > 1 { "j" } else { "" }
    Str.concat(Str.concat(digit, join_part), Str.join_with(List.repeat("x", tier), ""))
}

restart : Model, U64, U64 -> Model
restart = |m, seed, tier| play(start(seed), setup_tape(m, tier))

## Next escalates after a win and eases off after a loss; Reset keeps tier.
next_tier : Model -> U64
next_tier = |m|
    if m.phase == "won" { if m.tier >= 2 { 2 } else { m.tier + 1 } }
    else if m.phase == "lost" and m.tier > 0 { m.tier - 1 }
    else { m.tier }

## X/[Harder] raises the tier at once: generators gain health and breed
## faster. It never starts the beat, and tier 2 is the cap.
harder : Model -> Model
harder = |m|
    if m.tier >= 2 {
        { ..m, event: "Already at the hardest tier (2) — generators breed as fast as they get." }
    } else {
        tier_no = (m.tier + 1).to_str()
        gap_no = gen_gap_tier(m.floor, m.tier + 1).to_str()
        { ..m, tier: m.tier + 1, gens: List.map(m.gens, |g| { ..g, hp: g.hp + 1 }), event: "Difficulty tier ${tier_no} — generators here now breed every ${gap_no} beats and gain health; winning then Next raises it again, losing then Next lowers it." }
    }

## Buttons, words, symbols and any capitalisation normalize to the tape's
## single keys, so replays and snapshots stay canonical whichever input the
## player used. Anything unrecognised canonicalises to ?, which is taped
## and answered without starting the beat.
lower_key : Str -> Str
lower_key = |key| RocText.text_of(List.map(Str.to_utf8(key), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

normalize : Str -> Str
normalize = |key| {
    k = lower_key(key)
    if k == "w" or k == "up" or k == "[up]" or k == "north" or k == "[north]" or k == "^" or k == "[^]" or k == "arrowup" or k == "arrow-up" or k == "↑" { "w" }
    else if k == "s" or k == "down" or k == "[down]" or k == "south" or k == "[south]" or k == "v" or k == "[v]" or k == "arrowdown" or k == "arrow-down" or k == "↓" { "s" }
    else if k == "a" or k == "left" or k == "[left]" or k == "west" or k == "[west]" or k == "<" or k == "[<]" or k == "arrowleft" or k == "arrow-left" or k == "←" { "a" }
    else if k == "d" or k == "right" or k == "[right]" or k == "east" or k == "[east]" or k == ">" or k == "[>]" or k == "arrowright" or k == "arrow-right" or k == "→" { "d" }
    else if k == "f" or k == "fire" or k == "[fire]" or k == "shoot" or k == "[shoot]" or k == "space" or k == "[space]" or k == "spacebar" or k == " " or k == "enter" or k == "[enter]" { "f" }
    else if k == "g" or k == "potion" or k == "[potion]" or k == "drink" or k == "[drink]" { "g" }
    else if k == "h" or k == "hint" or k == "[hint]" or k == "help" or k == "[help]" { "h" }
    else if k == "n" or k == "next" or k == "[next]" or k == "new" or k == "[new]" { "n" }
    else if k == "r" or k == "reset" or k == "[reset]" or k == "retry" or k == "[retry]" or k == "restart" or k == "[restart]" or k == "again" or k == "[again]" { "r" }
    else if k == "t" or k == "wait" or k == "[wait]" or k == "pass" or k == "[pass]" or k == "." { "t" }
    else if k == "1" or k == "[1]" { "1" }
    else if k == "2" or k == "[2]" { "2" }
    else if k == "3" or k == "[3]" { "3" }
    else if k == "4" or k == "[4]" { "4" }
    else if k == "i" or k == "[i]" { "i" }
    else if k == "j" or k == "[j]" { "j" }
    else if k == "k" or k == "[k]" { "k" }
    else if k == "l" or k == "[l]" { "l" }
    else if k == "u" or k == "[u]" { "u" }
    else if k == "o" or k == "[o]" { "o" }
    else if k == "x" or k == "harder" or k == "[harder]" { "x" }
    else if k == "p" or k == "pause" or k == "[pause]" { "pause" }
    else if k == "resume" or k == "[resume]" { "resume" }
    else { "?" }
}

# A full tape cannot record another input, so no key but Reset/Next may
# mutate the model either (an untaped event would break snapshot replay);
# capped still ends a somehow still-running full run.
id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.tier == 0 { "easy" } else if m.tier == 1 { "normal" } else { "hard" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                chosen_tier = if d == "easy" { 0 } else if d == "hard" or d == "insane" or d == "expert" { 2 } else { 1 }
                { ..m, tier: chosen_tier }
            }
            Err(_) => id_cohort_base_update(m, pid, raw)
        }
    } else {
        id_cohort_base_update(m, pid, raw)
    }
}

id_cohort_base_update : Model, U64, Str -> Model
id_cohort_base_update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw_key|
    if RocCap.is_beat(raw_key) {
        if m.phase != "in_progress" or !started(m) or m.paused { m } else { capped(tick(m)) }
    } else {
        key = normalize(raw_key)
        if key == "r" or key == "n" {
            if m.phase == "in_progress" and started(m) and m.confirm != key and Str.count_utf8_bytes(m.path) < max_path {
                seed_no = (if key == "r" { m.seed } else { (m.seed + 1) % seed_count }).to_str()
                tier_no = (if key == "r" { m.tier } else { next_tier(m) }).to_str()
                deed = if key == "r" { "retry seed ${seed_no} at tier ${tier_no}" } else { "move on to seed ${seed_no} at tier ${tier_no}" }
                again = if key == "r" { "R/[Reset]" } else { "N/[Next]" }
                capped({ ..m, confirm: key, path: Str.concat(m.path, key), event: "Press ${again} again to abandon this run and ${deed} with the same heroes — any other key keeps playing." })
            } else if key == "r" {
                restart(m, m.seed, m.tier)
            } else {
                restart(m, (m.seed + 1) % seed_count, next_tier(m))
            }
        }
        else if key == "pause" or key == "resume" {
            if m.phase != "in_progress" {
                { ..m, event: "Run over — press N/[Next] for the next dungeon, or R/[Reset] to retry." }
            } else if key == "resume" or m.paused {
                { ..m, paused: Bool.False, event: "Resumed." }
            } else {
                { ..m, paused: Bool.True, event: "PAUSED — press P/[Resume] to continue." }
            }
        }
        else if m.paused {
            if key == "h" { { ..m, event: hint_text(m) } }
            else { { ..m, event: "PAUSED — press P/[Resume] to continue." } }
        }
        else if Str.count_utf8_bytes(m.path) >= max_path { capped(m) }
        else if key == "h" { keyed({ ..m, event: hint_text(m) }, key) }
        else if key == "?" { keyed({ ..m, event: "Unknown input — press H/[Hint] for help; 1-4 pick before the first action, W A S D move, F fire, G potion, P pause, T wait, N next, R reset, P2 I J K L U O." }, key) }
        else if m.phase != "in_progress" {
            keyed({ ..m, event: "Run over — press N/[Next] for the next dungeon, or R/[Reset] to retry this seed with the same heroes." }, key)
        } else if key == "x" { keyed(harder(m), key) }
        else if key == "t" {
            if !started(m) {
                keyed({ ..m, event: "Waiting — the beat starts now; move, fire, or press H/[Hint]." }, key)
            } else {
                waited = tick(m)
                wait_event = if waited.event != "" { waited.event } else { "Waited a beat — health drained and the monsters moved." }
                capped({ ..waited, confirm: "", path: Str.concat(m.path, key), event: wait_event })
            }
        } else if key == "w" { keyed(walk(m, 0, 0, -1), key) }
        else if key == "s" { keyed(walk(m, 0, 0, 1), key) }
        else if key == "a" { keyed(walk(m, 0, -1, 0), key) }
        else if key == "d" { keyed(walk(m, 0, 1, 0), key) }
        else if key == "f" { keyed(fire(m, 0), key) }
        else if key == "g" { keyed(potion(m, 0), key) }
        else if key == "1" or key == "2" or key == "3" or key == "4" {
            if started(m) or m.beat != 0 {
                keyed({ ..m, event: "Hero pick is locked once the run has started — R/[Reset] retries with the same hero, then press 1-4 before the first action to change." }, key)
            } else if List.len(m.heroes) > 1 {
                keyed({ ..m, event: "Hero pick is locked after player 2 joins — R/[Reset] keeps both heroes." }, key)
            } else {
                keyed(pick(m, (U64.from_str(key) ?? 1) - 1), key)
            }
        } else if key == "i" or key == "j" or key == "k" or key == "l" or key == "u" or key == "o" { seat_two(m, key) }
        else { keyed({ ..m, event: "Unknown input — press H/[Hint] for help; 1-4 pick before the first action, W A S D move, F fire, G potion, P pause, T wait, N next, R reset, P2 I J K L U O." }, "?") }
    }

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(started(m) and m.phase == "in_progress" and !m.paused, 200)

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
    low_part = if h.hp <= 50 { "  LOW — find food (%); potions blast monsters, they do not heal!" } else { "" }
    if h.alive {
        "${who}  Health ${hp_no}${low_part}  Potions ${potion_no}  Score ${score_no}"
    } else {
        "${who}  fallen  Score ${score_no}"
    }
}

party_lines : Model -> Str
party_lines = |m| {
    lines = List.map_with_index(m.heroes, |h, i| hero_line(h, i))
    seats = if List.len(m.heroes) < 2 { List.append(lines, "P2 press I J K L U O to join") } else { lines }
    Str.join_with(seats, "\n")
}

## A DANGER line when health is critical, a monster stands next to a hero,
## or at least a dozen monsters crowd the floor.
danger_line : Model -> Str
danger_line = |m| if m.phase != "in_progress" { "" } else {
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

## A finished run's grade: score, floors reached, health kept and tier,
## less the beats spent — so farming monsters against the health drain
## and the clock cannot buy a better letter. Only a win can grade S or A.
grade_letter : Model -> Str
grade_letter = |m| {
    alive_hp = List.fold(m.heroes, 0, |acc, h| if h.alive { acc + U64.to_i64_wrap(h.hp) } else { acc })
    value = U64.to_i64_wrap(points(m)) + U64.to_i64_wrap(m.floor) * 400 + alive_hp + U64.to_i64_wrap(m.tier) * 300 - U64.to_i64_wrap(m.beat)
    letter = if value >= 4800 { "S" } else if value >= 4000 { "A" } else if value >= 3000 { "B" } else if value >= 1800 { "C" } else { "D" }
    if m.phase == "in_progress" { "-" } else if m.phase != "won" and (letter == "S" or letter == "A") { "B" } else { letter }
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m| {
    grade = grade_letter(m)
    base = if m.phase != "in_progress" and (Str.contains(m.event, "Hint:") or Str.contains(m.event, "Run over") or Str.contains(m.event, "Unknown input")) { m.event }
    else if m.phase == "won" { "The party escaped the dungeon! (+500 score) Grade ${grade}. Press N/[Next] for the next dungeon at a harder tier, or R/[Reset] to retry this seed and tier with the same heroes." }
    else if m.phase == "lost" and m.event == "Out of moves." { "Out of moves. Grade ${grade}. Press N/[Next] for the next dungeon at an easier tier, or R/[Reset] to retry this seed and tier with the same heroes." }
    else if m.phase == "lost" { "The dungeon claimed the party. Grade ${grade}. Press N/[Next] for the next dungeon at an easier tier, or R/[Reset] to retry this seed and tier with the same heroes." }
    else if !started(m) and m.event == "" { "1-4 pick a hero, W A S D walk, F fires, G drinks a potion, H hint, P2 joins with I J K L U O. The beat starts on the first real action; pick, join, hint and unknown inputs do not start it." }
    else if m.event != "" { m.event }
    else { "Shoot the generators and find food before your health runs out." }
    used = Str.count_utf8_bytes(m.path)
    if used >= max_path {
        suffix = if m.phase == "in_progress" { " (Input tape full — the next input ends the run; N/[Next] and R/[Reset] still work.)" } else { " (Input tape full — N/[Next] and R/[Reset] still work.)" }
        Str.concat(base, suffix)
    } else if used >= max_path - 400 {
        left_no = (max_path - used).to_str()
        Str.concat(base, " (Input tape nearly full — ${left_no} inputs left; N/[Next] and R/[Reset] still work.)")
    } else {
        base
    }
}

points : Model -> U64
points = |m| List.fold(m.heroes, 0, |acc, h| acc + h.score)

view : Model -> Str
view = |m| {
    floor_no = (m.floor + 1).to_str()
    beat_no = m.beat.to_str()
    key_no = m.keys.to_str()
    monster_no = List.len(m.monsters).to_str()
    gen_no = List.len(m.gens).to_str()
    gap_no = gen_gap_tier(m.floor, m.tier).to_str()
    score_no = points(m).to_str()
    seed_no = m.seed.to_str()
    tier_no = m.tier.to_str()
    pause_tag = if m.paused { "  [PAUSED]" } else { "" }
    head = "GAUNTLET CRAWL  Floor ${floor_no} of 3  Beat ${beat_no}  Keys ${key_no}  Monsters ${monster_no}  Generators ${gen_no}  Score ${score_no}  Tier ${tier_no}${pause_tag}"
    goal = "Goal: reach the exit (>) on each of 3 floors and escape — shoot generators (G, breeding every ${gap_no} beats here; g ghost, r grunt, * shot), grab keys (k) or batter a locked door (D) down in 3 beats, food (%) and potions (!); treasure ($) scores 100, each exit 500; health drains 1 per beat. Seed ${seed_no}, tier ${tier_no}."
    danger = danger_line(m)
    danger_part = if danger == "" { "" } else { Str.concat(danger, "\n") }
    board = Str.join_with(board_rows(m), "\n")
    party = party_lines(m)
    message = if m.paused { "PAUSED — press P/[Resume] to continue." } else { notice(m) }
    buttons = if m.confirm == "r" {
        "Buttons: [Reset] again to confirm abandoning this run — [Hint] or any other key keeps playing"
    } else if m.confirm == "n" {
        "Buttons: [Next] again to confirm abandoning this run — [Hint] or any other key keeps playing"
    } else if m.phase != "in_progress" {
        "Buttons: [Next][Reset][Hint]  N next  R reset  H hint"
    } else if m.paused {
        "Buttons: [Resume][Hint][Reset]  P resume  H hint  R reset"
    } else if !started(m) {
        "Buttons: [1][2][3][4][Harder] [Up][Left][Down][Right] [FIRE][POTION] [Pause][Wait][Hint][Next][Reset]  W A S D walk  F fire  G potion  P pause  T wait  H hint  X harder  N next  R reset  P2 [I][J][K][L] walk  [U] fire  [O] potion"
    } else {
        "Buttons: [Up][Left][Down][Right] [FIRE][POTION] [Pause][Wait][Hint][Next][Reset]  W A S D walk  F fire  G potion  P pause  T wait  H hint  X harder  N next  R reset (press twice mid-run to abandon it)  P2 [I][J][K][L] walk  [U] fire  [O] potion"
    }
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
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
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
    "{\"seat\":1,\"humans\":${humans},\"cpu\":false,\"score\":${pts},${each},\"seed\":${seed_no},\"tier\":${m.tier.to_str()},\"grade\":\"${grade_letter(m)}\",\"floor\":${floor_no},\"beat\":${beat_no},\"keys\":${key_no},\"monsters\":${monster_no},\"generators\":${gen_no},\"party\":[${party}],\"phase\":\"${m.phase}\",\"board\":[${board}],\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, step_key)

## A dot on the tape is a manual tick.
step_key : Model, Str -> Model
step_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed; the tape holds every accepted input as a single
# canonical key (h hint, ? unknown, t wait, x harder, and an armed r/n
# confirm included), so restore rebuilds the whole run. The GC1 format is
# unchanged and legacy tapes (no x, no armed r/n) replay exactly; only
# tapes that ticked after a pick/join but before any real action replay
# without those setup beats.
snapshot : Model -> Str
snapshot = |m| {
    base = Tape.write_seed("GC1", m.seed, m.path)
    if m.paused { "${base}|paused" } else { base }
}

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    base = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    match Tape.replay_seed(base, "GC1", { seeds: seed_count, budget: max_path }, start, step_key, snapshot) {
        Ok(replayed) => if was_paused and replayed.phase == "in_progress" { { ..replayed, paused: Bool.True } } else { replayed }
        Err(_) => init(0)
    }
}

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

# Keys 1-4 pick the first hero before the first action only; a late pick is
# answered and taped, not silently dropped. (Was "3.2": a pick no longer
# starts the beat, so that dot is now ignored and 2 may still change hero.)
expect {
    wizard = play(init(0), "3")
    late = play(init(0), "3d.2")
    lead(wizard, 0).cls == 2 and lead(wizard, 0).hp == 440 and Str.contains(wizard.event, "Wizard ready")
    and lead(late, 0).cls == 2 and late.path == "3d.2" and Str.contains(late.event, "Hero pick is locked")
}

# Player 2 joins as the next hero on their mark; the pick keys then answer
# that the pick is locked instead of doing nothing silently.
expect {
    pair = play(init(0), "j")
    locked = play(init(0), "j1")
    pair.heroes == [hero(0, 1, 1), hero(1, 1, 2)] and Str.contains(pair.event, "Player 2 joined as the Valkyrie on seed 0") and Str.contains(pair.event, "that press only joins")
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
    down.floor == 1 and hero_spots(down) == [{ x: 1, y: 1 }] and lead(down, 0).score == 500 and Str.contains(down.event, "Down to floor 2 (+500 score)")
    and List.len(down.gens) == 4 and List.len(down.items) == 6 and List.len(down.doors) == 3 and Str.contains(down.event, "breed every 7 beats")
}
expect {
    out = update({ ..load(init(0), 2), heroes: [hero(0, 20, 1)] }, 1, "s")
    out.phase == "won" and lead(out, 0).score == 500 and out.event == "The party escaped the dungeon! (+500 score)"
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
# Valkyrie at tier 0, Next deals seed 6 with her at tier 1 (setup tape
# "2x"), and beats no longer move the party.
expect {
    out = play(init(5), route_five)
    retried = update(out, 1, "[Reset]")
    nexted = update(out, 1, "[Next]")
    blocked = update(out, 1, "d")
    update(out, 1, "tick") == out and Str.contains(blocked.event, "Run over") and blocked.path == Str.concat(out.path, "d")
    and retried.seed == 5 and retried.path == "2" and retried.heroes == [hero(1, 1, 1)] and retried.phase == "in_progress" and restore(snapshot(retried)) == retried
    and nexted.seed == 6 and nexted.path == "2x" and nexted.tier == 1 and nexted.heroes == [hero(1, 1, 1)] and restore(snapshot(nexted)) == nexted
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
    critical = update({ ..alone({ ..hero(0, 1, 1), hp: 40, potions: 1 }), monsters: crowd_foes, path: "d" }, 1, "h")
    crowded = update({ ..alone({ ..hero(0, 1, 1), potions: 1 }), monsters: crowd_foes, path: "d" }, 1, "h")
    key_hint = update(init(0), 1, "h")
    held_key = update({ ..init(0), keys: 1, path: "d" }, 1, "h")
    goal_hint = update({ ..init(0), doors: [], path: "d" }, 1, "h")
    over_hint = update({ ..init(0), phase: "lost" }, 1, "h")
    Str.contains(critical.event, "health is critical") and Str.contains(critical.event, "food (%)")
    and Str.contains(crowded.event, "crowded (12 monsters)") and Str.contains(crowded.event, "[POTION]")
    and Str.contains(key_hint.event, "pick or change P1 with 1-4") and Str.contains(key_hint.event, "grab a key (k)")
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

# Blocked presses each say why and stay on the tape; a successful move
# clears the stale message, while firing from there into the wall the hero
# still faces warns instead of clearing it silently.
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
    and cleared.event == "" and hero_spots(cleared) == [{ x: 2, y: 1 }]
    and Str.contains(update(wall, 1, "f").event, "fired into a wall") and lead(update(wall, 1, "f"), 0).firing
}

# Reset retries the same seed and Next deals seed+1 (wrapping at 90), both
# keeping the picked hero and player 2's seat on a short setup tape. (Was
# one press mid-run: the first press now only arms a confirm, so the run
# survives an accidental Reset/Next; before the first action, and after
# the run ends, one press still deals at once.)
expect {
    run = play(init(5), "2jd.s")
    armed = update(run, 1, "[Reset]")
    retried = update(armed, 1, "[Reset]")
    nexted = update(update(run, 1, "N"), 1, "N")
    wrapped = update(init(89), 1, "[Next]")
    armed.confirm == "r" and armed.heroes == run.heroes and armed.beat == run.beat and restore(snapshot(armed)) == armed
    and Str.contains(armed.event, "again to abandon this run")
    and retried.seed == 5 and retried.path == "2j" and retried.beat == 0 and retried.phase == "in_progress" and retried.confirm == ""
    and retried.heroes == [hero(1, 1, 1), hero(2, 1, 2)] and restore(snapshot(retried)) == retried
    and update(run, 1, "R") == armed and update(run, 1, "retry") == armed and update(run, 1, "restart") == armed
    and nexted.seed == 6 and nexted.path == "2j" and nexted.tier == 0 and nexted.heroes == retried.heroes and restore(snapshot(nexted)) == nexted
    and update(update(run, 1, "next"), 1, "next") == nexted and update(retried, 1, "n") == nexted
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

# Setup does not start the beat: a pick (changeable until the first action),
# player 2's joining press, and Reset's setup tape neither tick nor drain.
expect {
    picked = play(init(0), "3")
    changed = play(init(0), "32")
    joined = play(init(0), "j")
    joined_i = update(init(0), 1, "I")
    retried = update(update(play(init(5), "2jd.s"), 1, "[Reset]"), 1, "[Reset]")
    !started(picked) and update(picked, 1, "tick") == picked and !Str.contains(wants(picked), "time.tick")
    and lead(changed, 0).cls == 1 and changed.path == "32" and !started(changed)
    and !started(joined) and update(joined, 1, "tick") == joined and !Str.contains(wants(joined), "time.tick")
    and List.len(joined_i.heroes) == 2 and joined_i.path == "i" and !started(joined_i)
    and started(play(init(0), "jl")) and started(play(init(0), "d"))
    and retried.path == "2j" and !started(retried) and update(retried, 1, "tick") == retried
    and !Str.contains(wants(retried), "time.tick") and restore(snapshot(retried)) == retried
}

# The pick locks on the first real action, before any tick: moving, firing
# or waiting then pressing 1-4 cannot swap class keeping position and gains.
expect {
    moved_pick = play(init(0), "d2")
    fired_pick = play(init(0), "f2")
    waited_pick = play(init(0), "t2")
    lead(moved_pick, 0).cls == 0 and hero_spots(moved_pick) == [{ x: 2, y: 1 }]
    and Str.contains(moved_pick.event, "Hero pick is locked") and restore(snapshot(moved_pick)) == moved_pick
    and lead(fired_pick, 0).cls == 0 and Str.contains(fired_pick.event, "Hero pick is locked")
    and lead(waited_pick, 0).cls == 0 and waited_pick.beat == 0 and Str.contains(waited_pick.event, "Hero pick is locked")
}

# Any capitalisation, unicode arrows, a real space and every declared
# button (including [Left], [Wait] and the P2 buttons) tape canonically.
expect {
    mixed = List.fold(["NoRtH", "[Left]", "EAST", "South", "FiRe", "[POTION]", "[Wait]"], init(0), |m, k| update(m, 1, k))
    canonical = play(init(0), "wadsfgt")
    arrows = List.fold(["↑", "→", "↓", "←"], init(0), |m, k| update(m, 1, k))
    p2_buttons = List.fold(["[J]", "[L]", "[K]", "[U]"], init(0), |m, k| update(m, 1, k))
    mixed == canonical and mixed.path == "wadsfgt" and restore(snapshot(mixed)) == mixed
    and arrows == play(init(0), "wdsa") and p2_buttons == play(init(0), "jlku")
    and update(init(0), 1, " ") == play(init(0), "f")
    and update(init(0), 1, "PASS") == update(init(0), 1, "t")
    and update(init(0), 1, "[WAIT]") == update(init(0), 1, "t")
    and update(init(0), 1, "new") == update(init(0), 1, "n")
    and update(play(init(0), "d"), 1, "again") == update(play(init(0), "d"), 1, "r")
    and Str.contains(view(init(0)), "[Wait][Hint][Next][Reset]")
    and Str.contains(view(init(0)), "[I][J][K][L]")
}

# Firing into a wall or door warns instead of silently fizzling later, a
# potion with nothing to blast is saved, and pickups report their gains.
expect {
    wall_shot = play(init(0), "wf")
    door_shot = update(alone({ ..hero(0, 6, 3), fx: 1, fy: 0 }), 1, "f")
    saved = update({ ..alone({ ..hero(0, 1, 1), potions: 2 }), gens: [] }, 1, "g")
    treasure = update(alone(hero(0, 3, 6)), 1, "s")
    fed = update(alone({ ..hero(0, 15, 4), hp: 950 }), 1, "d")
    Str.contains(wall_shot.event, "fired into a wall") and lead(wall_shot, 0).firing
    and restore(snapshot(wall_shot)) == wall_shot
    and Str.contains(door_shot.event, "doors block shots")
    and lead(saved, 0).potions == 2 and Str.contains(saved.event, "saves the potion") and saved.path == "g"
    and lead(treasure, 0).score == 100 and Str.contains(treasure.event, "treasure (+100 score)")
    and lead(fed, 0).hp == 999 and Str.contains(fed.event, "food (+49 health)")
}

# Beat feedback: bites, breeding, shot kills, generator kills and fizzles
# are announced with their score; waiting does not overwrite a bite.
expect {
    burst = tick({ ..init(0), monsters: [{ x: 2, y: 1, hp: 1, kind: 0 }] })
    club = tick({ ..init(0), beat: 1, monsters: [{ x: 1, y: 2, hp: 2, kind: 1 }] })
    bred = play(init(0), "s${dots(9)}")
    slew = tick(fire({ ..alone({ ..hero(3, 1, 1), fx: 1, fy: 0 }), monsters: [{ x: 4, y: 1, hp: 1, kind: 0 }] }, 0))
    razed = tick(tick(fire(alone({ ..hero(0, 13, 1), fx: 1, fy: 0 }), 0)))
    fizzled = tick(fire(alone({ ..hero(0, 1, 1), fx: 0, fy: -1 }), 0))
    waited_bite = update({ ..init(0), path: "d", monsters: [{ x: 2, y: 1, hp: 1, kind: 0 }] }, 1, "t")
    Str.contains(burst.event, "ghost burst on P1 for 8 health") and lead(burst, 0).hp == 491
    and Str.contains(club.event, "grunt clubbed P1 for 4 health") and lead(club, 0).hp == 495
    and Str.contains(bred.event, "bred 3 monster(s)")
    and Str.contains(slew.event, "slew a monster (+10 score)") and lead(slew, 0).score == 10
    and Str.contains(razed.event, "Generator destroyed (+100 score)") and lead(razed, 0).score == 100
    and Str.contains(fizzled.event, "fizzled against a wall") and !lead(fizzled, 0).firing
    and Str.contains(waited_bite.event, "ghost burst") and waited_bite.path == "dt" and lead(waited_bite, 0).hp == 491
}

# One hero falling while the party survives is announced; hints cover an
# adjacent monster and a floor with no key left; the view shows escalation.
expect {
    fallen = tick({ ..init(0), heroes: [{ ..hero(0, 1, 1), hp: 1 }, hero(1, 1, 2)] })
    adjacent_hint = update({ ..init(0), path: "d", monsters: [{ x: 2, y: 1, hp: 1, kind: 0 }] }, 1, "h")
    no_key_hint = update({ ..init(0), path: "d", items: List.keep_if(init(0).items, |t| t.k != 107) }, 1, "h")
    fresh_view = view(init(0))
    fallen.phase == "in_progress" and Str.contains(fallen.event, "P1 has fallen")
    and !lead(fallen, 0).alive and lead(fallen, 1).alive and lead(fallen, 1).hp == 499
    and Str.contains(adjacent_hint.event, "monster is adjacent")
    and Str.contains(no_key_hint.event, "no key is left on this floor")
    and Str.contains(fresh_view, "Generators 4") and Str.contains(fresh_view, "breeding every 9 beats")
    and Str.contains(fresh_view, "treasure ($) scores 100")
    and Str.contains(hero_line({ ..hero(0, 1, 1), hp: 40 }, 0), "they do not heal")
}

# A full input tape is not a silent dead end: the view says so, no key but
# Next/Reset can tape or mutate past the cap, and they still deal a fresh run.
expect {
    full = { ..init(0), phase: "won", path: dots(4000) }
    Str.contains(view(full), "Input tape full") and Str.contains(view(full), "[Next]")
    and update(full, 1, "h") == full and update(full, 1, "q") == full and update(full, 1, "d") == full
    and update(full, 1, "[Next]").seed == 1 and update(full, 1, "[Next]").path == "1x" and update(full, 1, "[Next]").tier == 1
    and update(full, 1, "[Reset]").seed == 0 and update(full, 1, "[Reset]").path == "1"
}

# A locked door can be battered down over three beats, so wasting the only
# key on a shortcut door cannot softlock a floor whose exit is behind a
# door; a key still opens a door at once (above), and the no-key hint
# says to batter.
expect {
    shut = update(alone(hero(0, 6, 3)), 1, "d")
    twice = update(update(shut, 1, "tick"), 1, "d")
    down = update(update(twice, 1, "tick"), 1, "d")
    no_key_hint = update({ ..init(0), path: "d", items: List.keep_if(init(0).items, |t| t.k != 107) }, 1, "h")
    Str.contains(shut.event, "Locked door") and Str.contains(shut.event, "battering it (2 more")
    and List.len(shut.doors) == 3 and lead(shut, 0).moved and hero_spots(shut) == [{ x: 6, y: 3 }]
    and Str.contains(twice.event, "battering it (1 more") and List.len(twice.doors) == 3
    and Str.contains(down.event, "Battered the locked door down") and List.len(down.doors) == 2 and down.keys == 0
    and Str.contains(no_key_hint.event, "batter a locked door")
}

# Mid-run Reset/Next arm a confirm instead of wiping the run: beats do
# not disarm it, any other key does, the repeat press deals, and the
# armed state itself snapshots and restores exactly.
expect {
    run = play(init(0), "d")
    armed = update(run, 1, "R")
    ticked = update(armed, 1, "tick")
    disarmed = update(armed, 1, "h")
    dealt = update(armed, 1, "[Reset]")
    armed_n = update(run, 1, "n")
    dealt_n = update(armed_n, 1, "N")
    armed.confirm == "r" and armed.path == "dr" and hero_spots(armed) == [{ x: 2, y: 1 }]
    and restore(snapshot(armed)) == armed and Str.contains(view(armed), "Buttons: [Reset] again")
    and ticked.confirm == "r" and ticked.beat == 1 and disarmed.confirm == "" and disarmed.phase == "in_progress"
    and dealt.seed == 0 and dealt.path == "1" and dealt.heroes == [hero(0, 1, 1)] and restore(snapshot(dealt)) == dealt
    and armed_n.confirm == "n" and Str.contains(view(armed_n), "Buttons: [Next] again")
    and dealt_n.seed == 1 and dealt_n.path == "1" and dealt_n.tier == 0 and restore(snapshot(dealt_n)) == dealt_n
    and update(init(0), 1, "R").path == "1"
}

# X/[Harder] raises the tier without starting the beat: generators gain
# health and breed sooner (tier 2 floor 1 on beat 7, not 9), tier 2 caps,
# Reset preserves the tier, and losing then Next lowers it.
expect {
    hard = update(init(0), 1, "[Harder]")
    hardest = update(hard, 1, "x")
    capped_hard = update(hardest, 1, "harder")
    bred_hard = play(hardest, "s.......")
    retried = update(update(play(hard, "d"), 1, "R"), 1, "R")
    eased = update({ ..init(0), tier: 2, phase: "lost" }, 1, "[Next]")
    hard.tier == 1 and hard.path == "x" and !started(hard) and List.map(hard.gens, |g| g.hp) == [4, 4, 4, 4]
    and Str.contains(hard.event, "Difficulty tier 1") and restore(snapshot(hard)) == hard
    and hardest.tier == 2 and List.map(hardest.gens, |g| g.hp) == [5, 5, 5, 5]
    and capped_hard.tier == 2 and Str.contains(capped_hard.event, "hardest tier")
    and List.len(bred_hard.monsters) == 3 and play(init(0), "s.......").monsters == []
    and retried.tier == 1 and retried.path == "1x" and List.map(retried.gens, |g| g.hp) == [4, 4, 4, 4]
    and restore(snapshot(retried)) == retried
    and eased.seed == 1 and eased.tier == 1 and eased.path == "1x" and restore(snapshot(eased)) == eased
    and update({ ..init(0), phase: "won" }, 1, "x").tier == 0
}

# Finished runs are graded (the seed-5 route grades S, standing still to
# death grades D), records carry tier and grade, the Buttons row is
# state-aware, DANGER stays off a finished run, and a nearly full tape
# warns before it ends the run.
expect {
    out = play(init(5), route_five)
    idle = play(init(0), "s${dots(200)}")
    fresh_view = view(init(0))
    started_view = view(play(init(0), "d"))
    Str.contains(view(out), "Grade S") and Str.contains(view(idle), "Grade D")
    and Str.contains(records(out), "\"grade\":\"S\"") and Str.contains(records(out), "\"tier\":0")
    and Str.contains(fresh_view, "Buttons: [1][2][3][4][Harder]") and Str.contains(fresh_view, "Tier 0")
    and Str.contains(started_view, "Buttons: [Up][Left][Down][Right]") and !Str.contains(started_view, "[1]")
    and Str.contains(view(out), "Buttons: [Next][Reset][Hint]") and !Str.contains(view(out), "[Up]")
    and !Str.contains(view({ ..alone({ ..hero(0, 1, 1), hp: 40 }), phase: "won" }), "DANGER:")
    and Str.contains(view({ ..init(0), path: dots(3700) }), "nearly full")
    and Str.contains(view({ ..init(0), path: dots(3700) }), "300 inputs left")
}

# Blocked player-2 join presses alone never start the beat or the drain.
expect {
    blocked = update(alone(hero(0, 1, 2)), 1, "j")
    blocked_twice = update(blocked, 1, "j")
    List.len(blocked_twice.heroes) == 1 and !started(blocked_twice)
    and update(blocked_twice, 1, "tick") == blocked_twice
    and !Str.contains(wants(blocked_twice), "time.tick")
}

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    started_m = update(init(0), 1, "s")
    paused = update(started_m, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":200,\"now\":200}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":200,\"now\":400}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.beat == paused.beat
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and restore(snapshot(paused)).beat == paused.beat
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.beat == resumed.beat + 1
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and !Str.contains(wants(refused), "time.tick")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "time.tick")
}

# Dynamic Cohort: selecting difficulty updates emitted board_variant and score_multiplier_pct.
expect {
    base = init(1)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    hard_rec = records(hard_m)
    easy_rec = records(easy_m)
    Str.contains(hard_rec, "\"board_variant\":\"diff:hard\"")
        and Str.contains(hard_rec, "\"score_multiplier_pct\":150")
        and Str.contains(easy_rec, "\"board_variant\":\"diff:easy\"")
        and Str.contains(easy_rec, "\"score_multiplier_pct\":75")
}
