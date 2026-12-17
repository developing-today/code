import lib.RocCap

# Particle Playground: steer a seeded particle stream into the cup.
#
# An emitter near the top left fires a particle every other tick, 100 in
# all, in the direction you aim it with a little seeded jitter. Positions
# and speeds are fixed point, 16 units to a square. Each tick a particle
# falls 1 unit faster, is pulled toward every gravity well within 6
# squares, loses drag sixteenths of its speed, and moves at most 15 units
# on each axis. Rocks, bumpers and the walls bounce it back at three
# quarters of the speed, checked one axis at a time. The bottom row drains
# every particle except those that land in the cup, and a particle that
# has flown 100 ticks fades.
#
# You place up to 3 gravity wells and 8 bumpers, aim the emitter and set the
# drag, before or during the run. Catch enough particles to fill the cup.
# Easy has a 4-wide cup, 4 rocks and needs 20; Normal 3 wide, 8 rocks and
# 25; Hard 2 wide, 12 rocks and 30. A beat is 150 ms, and P starts or
# pauses the clock.
Mote : { x : I64, y : I64, vx : I64, vy : I64, age : U64, tx : I64, ty : I64 }
Model : {
    seed : U64, difficulty : U64, field : List(U64), emitter : U64, cup : U64, aim : U64, drag : I64, cursor : U64,
    motes : List(Mote), rng : U64, clock : U64, supply : U64, caught : U64, running : Bool, phase : Str, path : Str,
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

missing : U64
missing = 9999

max_path : U64
max_path = 900

seed_count : U64
seed_count = 90

columns : U64
columns = 24

rows : U64
rows = 12

unit : I64
unit = 16

full_supply : U64
full_supply = 100

pool : U64
pool = 24

lifetime : U64
lifetime = 100

top_speed : I64
top_speed = 15

## Field codes: 0 open, 1 rock, 2 bumper, 3 gravity well.
rock : U64
rock = 1

bumper : U64
bumper = 2

well : U64
well = 3

indices : U64 -> List(U64)
indices = |n| List.map_with_index(List.repeat(0, n), |_z, i| i)

as_text : List(U8) -> Str
as_text = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# Park-Miller states 1..2147483646. Reject the short last block so every
# value is equally likely.
Draw : { rng : U64, index : U64 }
sample : U64, U64 -> Draw
sample = |rng, span| {
    next_rng = (rng * 48271) % 2147483647
    raw = next_rng - 1
    if raw >= 2147483646 - (2147483646 % span) {
        sample(next_rng, span)
    } else { { rng: next_rng, index: raw % span } }
}

## Division that drops the fraction toward zero for either sign.
cut : I64, I64 -> I64
cut = |a, d| if a < 0 { 0 - ((0 - a) / d) } else { a / d }

magnitude : I64 -> I64
magnitude = |a| if a < 0 { 0 - a } else { a }

clamp : I64 -> I64
clamp = |v| if v > top_speed { top_speed } else if v < 0 - top_speed { 0 - top_speed } else { v }

## ---- the course ----------------------------------------------------------------

cup_width : U64 -> U64
cup_width = |difficulty| if difficulty == 1 { 4 } else if difficulty == 2 { 3 } else { 2 }

needed : U64 -> U64
needed = |difficulty| if difficulty == 1 { 20 } else if difficulty == 2 { 25 } else { 30 }

rock_count : U64 -> U64
rock_count = |difficulty| 4 * difficulty

Strewing : { rng : U64, field : List(U64), placed : U64 }

strew : U64, U64, Strewing -> Strewing
strew = |difficulty, emitter, s|
    if s.placed >= rock_count(difficulty) {
        s
    } else {
        pick = sample(s.rng, columns * (rows - 3))
        c = pick.index + 2 * columns
        if (List.get(s.field, c) ?? 1) == 0 and c != emitter {
            strew(difficulty, emitter, { rng: pick.rng, field: List.set(s.field, c, rock) ?? s.field, placed: s.placed + 1 })
        } else {
            strew(difficulty, emitter, { ..s, rng: pick.rng })
        }
    }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    ex = sample(s + 1, 6)
    ey = sample(ex.rng, 2)
    emitter = (ey.index + 1) * columns + ex.index + 1
    cx = sample(ey.rng, 8)
    strewn = strew(difficulty, emitter, { rng: cx.rng, field: List.repeat(0, columns * rows), placed: 0 })
    {
        seed: s, difficulty, field: strewn.field, emitter, cup: columns - 2 - cup_width(difficulty) - cx.index, aim: 0, drag: 1,
        cursor: (rows / 2) * columns + columns / 2, motes: [], rng: strewn.rng, clock: 0, supply: full_supply, caught: 0,
        running: Bool.False, phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- physics -------------------------------------------------------------------

field_at : Model, U64 -> U64
field_at = |m, c| List.get(m.field, c) ?? 0

in_cup : Model, U64 -> Bool
in_cup = |m, c| c / columns == rows - 1 and c % columns >= m.cup and c % columns < m.cup + cup_width(m.difficulty)

blocked : Model, I64, I64 -> Bool
blocked = |m, px, py|
    if px < 0 or py < 0 {
        Bool.True
    } else {
        cx = (px / unit).to_u64_wrap()
        cy = (py / unit).to_u64_wrap()
        if cx >= columns or cy >= rows { Bool.True } else {
            f = field_at(m, cy * columns + cx)
            f == rock or f == bumper
        }
    }

## Aim 0 is east, then clockwise in eighths.
aim_x : U64 -> I64
aim_x = |aim| if aim == 0 or aim == 1 or aim == 7 { 1 } else if aim == 3 or aim == 4 or aim == 5 { -1 } else { 0 }

aim_y : U64 -> I64
aim_y = |aim| if aim == 1 or aim == 2 or aim == 3 { 1 } else if aim == 5 or aim == 6 or aim == 7 { -1 } else { 0 }

centre : U64 -> I64
centre = |cell| cell.to_i64_wrap() * unit + 8

emit : Model -> Model
emit = |m|
    if m.clock % 2 == 0 and m.supply > 0 and List.len(m.motes) < pool {
        jx = sample(m.rng, 3)
        jy = sample(jx.rng, 3)
        x = centre(m.emitter % columns)
        y = centre(m.emitter / columns)
        mote = {
            x, y, vx: aim_x(m.aim) * 8 + jx.index.to_i64_wrap() - 1, vy: aim_y(m.aim) * 8 + jy.index.to_i64_wrap() - 1,
            age: 0, tx: x, ty: y,
        }
        { ..m, motes: List.append(m.motes, mote), rng: jy.rng, supply: m.supply - 1 }
    } else { m }

Pull : { vx : I64, vy : I64 }

pull : List(U64), Mote -> Pull
pull = |wells, p|
    List.fold(wells, { vx: p.vx, vy: p.vy + 1 }, |acc, c| {
        dx = centre(c % columns) - p.x
        dy = centre(c / columns) - p.y
        reach = magnitude(dx) + magnitude(dy)
        if reach <= unit * 6 { { vx: acc.vx + cut(4 * dx, reach + 1), vy: acc.vy + cut(4 * dy, reach + 1) } } else { acc }
    })

Flight : { motes : List(Mote), caught : U64 }

fly : Model -> Model
fly = |m| {
    wells = List.keep_if(indices(List.len(m.field)), |c| field_at(m, c) == well)
    flown = List.fold(m.motes, { motes: [], caught: 0 }, |acc, p| {
        pulled = pull(wells, p)
        vx0 = clamp(pulled.vx - cut(pulled.vx * m.drag, 16))
        vy0 = clamp(pulled.vy - cut(pulled.vy * m.drag, 16))
        x_hit = blocked(m, p.x + vx0, p.y)
        nx = if x_hit { p.x } else { p.x + vx0 }
        vx = if x_hit { cut(0 - vx0 * 3, 4) } else { vx0 }
        y_hit = blocked(m, nx, p.y + vy0)
        ny = if y_hit { p.y } else { p.y + vy0 }
        vy = if y_hit { cut(0 - vy0 * 3, 4) } else { vy0 }
        c = (ny / unit).to_u64_wrap() * columns + (nx / unit).to_u64_wrap()
        if in_cup(m, c) { { ..acc, caught: acc.caught + 1 } }
        else if c / columns == rows - 1 or p.age + 1 >= lifetime { acc }
        else { { ..acc, motes: List.append(acc.motes, { x: nx, y: ny, vx, vy, age: p.age + 1, tx: p.x, ty: p.y }) } }
    })
    { ..m, motes: flown.motes, caught: m.caught + flown.caught }
}

tick : Model -> Model
tick = |m| {
    moved = fly(emit(m))
    stepped = { ..moved, clock: m.clock + 1 }
    if stepped.caught >= needed(m.difficulty) { { ..stepped, phase: "filled" } }
    else if stepped.supply == 0 and List.is_empty(stepped.motes) { { ..stepped, phase: "empty" } }
    else { stepped }
}

## ---- play ----------------------------------------------------------------------

steer : Model, Str -> Model
steer = |m, key| {
    x = m.cursor % columns
    y = m.cursor / columns
    moved =
        if key == "w" and y > 0 { m.cursor - columns }
        else if key == "s" and y + 1 < rows { m.cursor + columns }
        else if key == "a" and x > 0 { m.cursor - 1 }
        else if key == "d" and x + 1 < columns { m.cursor + 1 }
        else { missing }
    if moved == missing { m } else { { ..m, cursor: moved, path: "${m.path}${key}" } }
}

## B toggles a bumper and Q a gravity well on an open square.
place : Model, U64, Str -> Model
place = |m, kind, key| {
    c = m.cursor
    here = field_at(m, c)
    limit = if kind == bumper { 8 } else { 3 }
    if here == kind {
        { ..m, field: List.set(m.field, c, 0) ?? m.field, path: "${m.path}${key}" }
    } else if here == 0 and c != m.emitter and !in_cup(m, c) and List.count_if(m.field, |f| f == kind) < limit {
        { ..m, field: List.set(m.field, c, kind) ?? m.field, path: "${m.path}${key}" }
    } else { m }
}

update : Model, U64, Str -> Model
update = |m, _pid, key|
    if key == "reset" { init(m.seed) }
    else if m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path { m }
    else if RocCap.is_beat(key) { if m.running { tick({ ..m, path: "${m.path}." }) } else { m } }
    else if key == "n" { if m.running { m } else { tick({ ..m, path: "${m.path}n" }) } }
    else if key == "p" { { ..m, running: !m.running, path: "${m.path}p" } }
    else if key == "v" { if m.path == "" { start(m.seed, 1 + m.difficulty % 3) } else { m } }
    else if key == "e" { { ..m, aim: (m.aim + 1) % 8, path: "${m.path}e" } }
    else if key == "r" { { ..m, drag: (m.drag + 1) % 4, path: "${m.path}r" } }
    else if key == "b" { place(m, bumper, key) }
    else if key == "q" { place(m, well, key) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 150)

## Each catch scores 40; a full cup adds 1000 and 10 for every particle left.
points : Model -> U64
points = |m| 40 * m.caught + (if m.phase == "filled" { 1000 + 10 * m.supply } else { 0 })

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| if m.difficulty == 1 { "Easy" } else if m.difficulty == 2 { "Normal" } else { "Hard" }

mote_cell : I64, I64 -> U64
mote_cell = |x, y| (y / unit).to_u64_wrap() * columns + (x / unit).to_u64_wrap()

## Emitter E, rock #, bumper =, well @, particle o, trail ., cup U. The
## cursor is a > before its square.
glyph : Model, U64 -> Str
glyph = |m, c| {
    f = field_at(m, c)
    mark = if c == m.cursor { ">" } else { " " }
    shown =
        if c == m.emitter { "E" }
        else if f == rock { "#" }
        else if f == bumper { "=" }
        else if f == well { "@" }
        else if List.any(m.motes, |p| mote_cell(p.x, p.y) == c) { "o" }
        else if List.any(m.motes, |p| mote_cell(p.tx, p.ty) == c) { "." }
        else if in_cup(m, c) { "U" }
        else { " " }
    "${mark}${shown}"
}

board : Model -> Str
board = |m| Str.join_with(List.map(indices(rows), |y| "${Str.join_with(List.map(indices(columns), |x| glyph(m, y * columns + x)), "")} |"), "\n")

heading : U64 -> Str
heading = |aim|
    if aim == 0 { "east" } else if aim == 1 { "south-east" } else if aim == 2 { "south" } else if aim == 3 { "south-west" }
    else if aim == 4 { "west" } else if aim == 5 { "north-west" } else if aim == 6 { "north" } else { "north-east" }

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "filled" { "The cup is full!" }
    else if m.phase == "empty" { "The emitter ran dry. Reset to try again." }
    else if m.running { "Running. P pauses." }
    else if m.clock == 0 { "Aim with E, place wells (Q) and bumpers (B), then P runs the clock." }
    else { "Paused. P runs, N steps a tick." }

view : Model -> Str
view = |m| {
    wells = List.count_if(m.field, |f| f == well)
    bumpers = List.count_if(m.field, |f| f == bumper)
    knobs = "Emitter aims ${heading(m.aim)}  Drag ${m.drag.to_str()}  Wells ${wells.to_str()} of 3  Bumpers ${bumpers.to_str()} of 8"
    status = "Caught ${m.caught.to_str()} of ${needed(m.difficulty).to_str()}  Supply ${m.supply.to_str()}  In flight ${List.len(m.motes).to_str()}"
    hint =
        if m.phase != "in_progress" { "Reset to try again" }
        else if m.path == "" { "WASD move  Q well  B bumper  E aim  R drag  P run  N step  V level" }
        else { "WASD move  Q well  B bumper  E aim  R drag  P run  N step" }
    "PARTICLE PLAYGROUND  ${level(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${knobs}\n${board(m)}\n${status}\n${notice(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    result = "{\"app_id\":\"particle-playground\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Particle Playground ${m.phase} on ${level(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"caught\":${m.caught.to_str()},\"supply\":${m.supply.to_str()},\"ticks\":${m.clock.to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |state, b| if b == 46 { update(state, 1, "tick") } else { update(state, 1, as_text([b])) })

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the course, the placements and the stream.
snapshot : Model -> Str
snapshot = |m| "PP1${(m.seed + 10).to_str()}${m.difficulty.to_str()}${m.path}"

restore : Str -> Model
restore = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) < 6 or List.len(bytes) > 6 + max_path or List.take_first(bytes, 3) != Str.to_utf8("PP1") {
        init(0)
    } else {
        seed = U64.from_str(as_text(List.sublist(bytes, { start: 3, len: 2 }))) ?? 0
        difficulty = U64.from_str(as_text(List.sublist(bytes, { start: 5, len: 1 }))) ?? 0
        if seed < 10 or seed >= 10 + seed_count or difficulty < 1 or difficulty > 3 {
            init(0)
        } else {
            replay = play(start(seed - 10, difficulty), as_text(List.drop_first(bytes, 6)))
            if snapshot(replay) == text { replay } else { init(0) }
        }
    }
}

## ---- tests -------------------------------------------------------------------

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

## Seed 0 on Normal: one well at column 8, row 5 bends the stream into the cup.
route_zero : Str
route_zero = "waaaaqp${dots(66)}"

expect {
    out = play(init(0), route_zero)
    out.phase == "filled" and out.caught == 25 and out.clock == 66 and out.supply == 67 and List.len(out.motes) == 8
    and points(out) == 2670 and restore(snapshot(out)) == out
}
expect init(0).emitter == 49 and init(0).cup == 14 and List.count_if(init(0).field, |f| f == rock) == 8
expect start(0, 1).cup == 13 and List.count_if(start(0, 1).field, |f| f == rock) == 4
expect start(0, 3).cup == 15 and List.count_if(start(0, 3).field, |f| f == rock) == 12
expect init(5).emitter == 54 and init(5).cup == 13 and init(37).emitter == 26 and init(89).cup == 18

## With nothing placed the stream misses the cup and the emitter runs dry.
expect {
    out = play(init(0), "p${dots(400)}")
    out.phase == "empty" and out.caught == 0 and out.clock == 231 and out.supply == 0 and points(out) == 0
}

## A particle leaves every other tick from the emitter's centre with jitter.
expect {
    out = play(init(0), "nnnn")
    xs = List.map(out.motes, |p| p.x)
    vs = List.map(out.motes, |p| p.vx)
    out.clock == 4 and out.supply == 98 and xs == [56, 42] and List.map(out.motes, |p| p.y) == [54, 45] and vs == [8, 9]
}
expect play(init(0), "b${Str.join_with(List.repeat("db", 9), "")}").path == "bdbdbdbdbdbdbdbdd"
expect List.count_if(play(init(0), "qdqdqdqdq").field, |f| f == well) == 3
expect List.count_if(play(init(0), "bb").field, |f| f == bumper) == 0
expect {
    out = play(init(0), "eeeeeeeeerrrrr")
    out.aim == 1 and out.drag == 2
}
expect play(init(0), Str.join_with(List.repeat("w", 20), "")).cursor == 12
## The emitter's square takes nothing.
expect play(init(0), "wwwwaaaaaaaaaaaq").path == "wwwwaaaaaaaaaaa"
expect play(init(0), "pn").clock == 0 and play(init(0), ".").path == ""
expect play(init(0), "dv").difficulty == 2 and update(init(0), 1, "v").difficulty == 3
expect restore("PP1") == init(0) and restore("PP1994") == init(0) and restore("PP1992") == init(89) and restore("XX1102") == init(0)
expect {
    out = play(init(0), route_zero)
    update(out, 1, "x") == out and update(out, 1, "tick") == out and wants(out) == wants(init(0))
}
expect Str.contains(view(init(0)), "Caught 0 of 25") and Str.contains(view(init(0)), "Emitter aims east")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":2670")
