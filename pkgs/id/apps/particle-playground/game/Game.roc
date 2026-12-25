# ABI scope: pure Roc game module exporting `Game.State` and the 8-callback
# `Game.program` record (`init`, `update`, `view`, `layout`, `records`, `wants`,
# `snapshot`, `restore`) consumed by `../program/main.roc` (Plaza ABI v1,
# `../../../examples/roc-world/ABI.md`), `../web/main.roc` (Web Wasm ABI v1,
# `../../../examples/roc-web-wasm/ABI.md`), and `../stdio/main.roc` via
# `Inspect.stdio` (`../../../examples/roc-stdio/platform.roc`); defines no direct FFI.

import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList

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
# pauses the clock. Plain words and the button row in the view drive the
# same canonical tape keys as the single letters. After the cup fills or
# the emitter runs dry, Next moves to the next seed (a level harder after
# a fill, when there is one) with the score banked and carried over;
# Reset replays the same seed at the same level with the bank cleared.
Mote : { x : I64, y : I64, vx : I64, vy : I64, age : U64, tx : I64, ty : I64 }
Model : {
    seed : U64, difficulty : U64, field : List(U64), emitter : U64, cup : U64, aim : U64, drag : I64, cursor : U64,
    motes : List(Mote), rng : U64, clock : U64, supply : U64, caught : U64, running : Bool, phase : Str, path : Str,
    banked : U64, home_seed : U64, home_difficulty : U64,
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
        pick = Rng.park_miller_sample(s.rng, columns * (rows - 3))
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
    ex = Rng.park_miller_sample(s + 1, 6)
    ey = Rng.park_miller_sample(ex.rng, 2)
    emitter = (ey.index + 1) * columns + ex.index + 1
    cx = Rng.park_miller_sample(ey.rng, 8)
    strewn = strew(difficulty, emitter, { rng: cx.rng, field: List.repeat(0, columns * rows), placed: 0 })
    {
        seed: s, difficulty, field: strewn.field, emitter, cup: columns - 2 - cup_width(difficulty) - cx.index, aim: 0, drag: 1,
        cursor: (rows / 2) * columns + columns / 2, motes: [], rng: strewn.rng, clock: 0, supply: full_supply, caught: 0,
        running: Bool.False, phase: "in_progress", path: "", banked: 0, home_seed: s, home_difficulty: difficulty,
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
        jx = Rng.park_miller_sample(m.rng, 3)
        jy = Rng.park_miller_sample(jx.rng, 3)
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
    wells = List.keep_if(RocList.indices(List.len(m.field)), |c| field_at(m, c) == well)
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

## Plain words, button labels, capitals and arrow names canonicalise to
## the tape keys, so the button row, the text box, the terminal and old
## tapes all drive the same inputs and a snapshot stays canonical. Run
## and pause stay distinct words: each only acts in its own direction,
## while P and the [Run/Pause] button toggle. Next is the tape key x.
canonical : Str -> Str
canonical = |key|
    if key == "run" or key == "Run" or key == "[Run]" or key == "play" or key == "go" { "run" }
    else if key == "pause" or key == "Pause" or key == "[Pause]" or key == "stop" { "pause" }
    else if key == "Run/Pause" or key == "run/pause" or key == "[Run/Pause]" or key == "P" { "p" }
    else if key == "step" or key == "Step" or key == "[Step]" or key == "N" { "n" }
    else if key == "well" or key == "Well" or key == "[Well]" or key == "Q" { "q" }
    else if key == "bumper" or key == "Bumper" or key == "[Bumper]" or key == "B" { "b" }
    else if key == "aim" or key == "Aim" or key == "[Aim]" or key == "E" { "e" }
    else if key == "drag" or key == "Drag" or key == "[Drag]" or key == "R" { "r" }
    else if key == "next" or key == "Next" or key == "[Next]" or key == "continue" { "x" }
    else if key == "reset" or key == "Reset" or key == "[Reset]" or key == "retry" or key == "again" or key == "restart" { "reset" }
    else if key == "undo" or key == "Undo" or key == "[Undo]" { "undo" }
    else if key == "level" or key == "Level" or key == "[Level]" or key == "V" { "v" }
    else if key == "up" or key == "ArrowUp" or key == "W" { "w" }
    else if key == "down" or key == "ArrowDown" or key == "S" { "s" }
    else if key == "left" or key == "ArrowLeft" or key == "A" { "a" }
    else if key == "right" or key == "ArrowRight" or key == "D" { "d" }
    else { key }

## No input on this course yet: a fresh tape, or one ending in the next
## or level key that opened the course. Only then may V change the level.
fresh_course : Model -> Bool
fresh_course = |m| {
    bytes = Str.to_utf8(m.path)
    if List.is_empty(bytes) { Bool.True } else {
        last = List.get(bytes, List.len(bytes) - 1) ?? 0
        last == 120 or last == 118
    }
}

## V cycles the level before play, keeping the banked score and the
## snapshot origin; the v joins the tape so restore replays the cycle.
cycle_level : Model -> Model
cycle_level = |m| {
    fresh = start(m.seed, 1 + m.difficulty % 3)
    { ..fresh, banked: m.banked, home_seed: m.home_seed, home_difficulty: m.home_difficulty, path: "${m.path}v" }
}

## After a fill or a dry emitter, Next opens the next seed: a level
## harder after a fill when there is one, the same level after a dry
## run. The finished score banks and carries over, and the x joins the
## tape so the whole run replays from the snapshot origin.
next_course : Model -> Model
next_course = |m|
    if m.phase == "in_progress" { m } else {
        harder = if m.phase == "filled" and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }
        fresh = start(m.seed + 1, harder)
        { ..fresh, banked: points(m), home_seed: m.home_seed, home_difficulty: m.home_difficulty, path: "${m.path}x" }
    }

## Undo rewinds to just before the last well or bumper placement on
## this course, dropping that placement and everything after it, by
## replaying the shortened tape. It never crosses into an earlier
## course, and with no placement to undo it does nothing.
undo : Model -> Model
undo = |m| {
    bytes = Str.to_utf8(m.path)
    at = List.fold(RocList.indices(List.len(bytes)), missing, |acc, i| {
        byte = List.get(bytes, i) ?? 0
        if byte == 120 { missing } else if byte == 113 or byte == 98 { i } else { acc }
    })
    if at == missing { m } else { play(start(m.home_seed, m.home_difficulty), Str.from_utf8(List.take_first(bytes, at)) ?? "") }
}

update : Model, U64, Str -> Model
update = |m, _pid, key| act(m, canonical(key))

## Reset replays the same seed at the chosen level, bank cleared. Next
## and undo stay live after the cup fills or the emitter runs dry and
## at the tape cap, so a finished or over-long run is never a dead end.
act : Model, Str -> Model
act = |m, key|
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "x" { next_course(m) }
    else if key == "undo" { undo(m) }
    else if m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path { m }
    else if RocCap.is_beat(key) { if m.running { tick({ ..m, path: "${m.path}." }) } else { m } }
    else if key == "run" { if m.running { m } else { { ..m, running: Bool.True, path: "${m.path}p" } } }
    else if key == "pause" { if m.running { { ..m, running: Bool.False, path: "${m.path}p" } } else { m } }
    else if key == "n" { if m.running { m } else { tick({ ..m, path: "${m.path}n" }) } }
    else if key == "p" { { ..m, running: !m.running, path: "${m.path}p" } }
    else if key == "v" { if fresh_course(m) { cycle_level(m) } else { m } }
    else if key == "e" { { ..m, aim: (m.aim + 1) % 8, path: "${m.path}e" } }
    else if key == "r" { { ..m, drag: (m.drag + 1) % 4, path: "${m.path}r" } }
    else if key == "b" { place(m, bumper, key) }
    else if key == "q" { place(m, well, key) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { m }

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 150)

## Each catch scores 40; a full cup adds 1000 and 10 for every particle
## left, on top of the score banked from earlier courses.
points : Model -> U64
points = |m| m.banked + 40 * m.caught + (if m.phase == "filled" { 1000 + 10 * m.supply } else { 0 })

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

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
board = |m| Str.join_with(List.map(RocList.indices(rows), |y| "${Str.join_with(List.map(RocList.indices(columns), |x| glyph(m, y * columns + x)), "")} |"), "\n")

heading : U64 -> Str
heading = |aim|
    if aim == 0 { "east" } else if aim == 1 { "south-east" } else if aim == 2 { "south" } else if aim == 3 { "south-west" }
    else if aim == 4 { "west" } else if aim == 5 { "north-west" } else if aim == 6 { "north" } else { "north-east" }

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.phase == "filled" { "Cup full! [Next] seed+1, harder if possible, score carries; [Reset] replays." }
    else if m.phase == "empty" { "Emitter dry. [Next] seed+1, same level; [Reset] replays this course." }
    else if m.running { "Running. Pause with [Run/Pause] or type pause." }
    else if m.clock == 0 { "Aim, place wells and bumpers, then [Run/Pause] runs the clock." }
    else { "Paused. [Run/Pause] runs, [Step] steps a tick." }

## Particles that can still be caught: the supply plus those in flight.
## DANGER is exact: fewer remain than the cup still needs, so the course
## cannot be filled. CLOSE means every remaining particle must land.
warning : Model -> Str
warning = |m| {
    still = if m.caught >= needed(m.difficulty) { 0 } else { needed(m.difficulty) - m.caught }
    remain = m.supply + List.len(m.motes)
    if m.phase != "in_progress" or m.caught >= needed(m.difficulty) { "" }
    else if remain < still { "DANGER: unwinnable, ${still.to_str()} needed but only ${remain.to_str()} particles left. [Reset] retries." }
    else if remain == still { "CLOSE: every remaining particle must land in the cup." }
    else if still <= 3 { "Cup nearly full: ${still.to_str()} to go." }
    else if m.supply > 0 and m.supply <= 10 { "Supply low: ${m.supply.to_str()} particles left, ${still.to_str()} still needed." }
    else { "" }
}

## The button row is declared in the view text for the host
## default-controls deck, text box and terminal; every label is a word
## update accepts, and the typed words below it work too.
buttons : Str
buttons = "Buttons: [Run/Pause] [Step] [Well] [Bumper] [Aim] [Drag] [Undo] [Next] [Reset]"

view : Model -> Str
view = |m| {
    wells = List.count_if(m.field, |f| f == well)
    bumpers = List.count_if(m.field, |f| f == bumper)
    still = if m.caught >= needed(m.difficulty) { 0 } else { needed(m.difficulty) - m.caught }
    knobs = "Emitter aims ${heading(m.aim)}  Drag ${m.drag.to_str()}  Wells ${wells.to_str()} of 3  Bumpers ${bumpers.to_str()} of 8"
    status = "Caught ${m.caught.to_str()} of ${needed(m.difficulty).to_str()} (${still.to_str()} to go)  Supply ${m.supply.to_str()}  In flight ${List.len(m.motes).to_str()}"
    warn = warning(m)
    warn_line = if warn == "" { "" } else { "\n${warn}" }
    hint = "Type run/pause/step/well/bumper/aim/drag/undo/next/reset, arrows move, V level"
    "PARTICLE PLAYGROUND  ${level(m)}  goal catch ${needed(m.difficulty).to_str()}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${knobs}\n${board(m)}\n${status}${warn_line}\n${notice(m)}\n${buttons}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "particle-playground", title: "Particle Playground", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "caught", value: m.caught }, { name: "supply", value: m.supply }, { name: "ticks", value: m.clock }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and level the run started at; the tape holds
# every accepted input, level cycles and next-course keys included, so
# restore rebuilds each course, the placements, the stream and the bank.
# Saves from before Next existed hold the same header and tape and
# restore exactly as they did.
snapshot : Model -> Str
snapshot = |m| Tape.write("PP1", m.home_seed, m.home_difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "PP1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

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
    update(out, 1, "z") == out and update(out, 1, "tick") == out and wants(out) == wants(init(0))
}
expect Str.contains(view(init(0)), "Caught 0 of 25") and Str.contains(view(init(0)), "Emitter aims east")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":2670")

## Button labels, plain words, capitals and arrows canonicalise to the
## tape keys: same model, same snapshot. Run and pause each act only in
## their own direction.
expect {
    update(init(0), 1, "Well") == update(init(0), 1, "q")
    and update(init(0), 1, "[Bumper]") == update(init(0), 1, "b")
    and update(init(0), 1, "right") == update(init(0), 1, "d")
    and update(init(0), 1, "ArrowUp") == update(init(0), 1, "w")
    and update(init(0), 1, "Step") == update(init(0), 1, "n")
    and update(init(0), 1, "aim") == update(init(0), 1, "e")
    and update(init(0), 1, "drag") == update(init(0), 1, "r")
    and update(init(0), 1, "run") == update(init(0), 1, "p")
    and snapshot(update(init(0), 1, "Well")) == snapshot(update(init(0), 1, "q"))
}
expect {
    running = play(init(0), "p")
    update(running, 1, "run") == running and update(init(0), 1, "pause") == init(0)
    and update(running, 1, "pause") == play(init(0), "pp")
}

## The view declares the button row and the live goal, and warns exactly
## when the remaining particles cannot fill the cup.
expect Str.contains(view(init(0)), "Buttons: [Run/Pause] [Step] [Well] [Bumper] [Aim] [Drag] [Undo] [Next] [Reset]")
expect Str.contains(view(init(0)), "goal catch 25") and Str.contains(view(init(0)), "(25 to go)")
expect Str.contains(view({ ..init(0), supply: 2 }), "DANGER: unwinnable, 25 needed but only 2 particles left")
expect Str.contains(view({ ..init(0), supply: 25 }), "CLOSE: every remaining particle must land in the cup")
expect Str.contains(view({ ..init(0), caught: 23 }), "Cup nearly full: 2 to go")

## Next after a fill: next seed, a level harder, score banked and
## carried, and the whole run restores from its snapshot. Next during
## play does nothing.
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    nxt.phase == "in_progress" and nxt.seed == 1 and nxt.difficulty == 3
    and nxt.caught == 0 and nxt.supply == full_supply and nxt.banked == 2670
    and points(nxt) == 2670 and restore(snapshot(nxt)) == nxt
    and update(init(0), 1, "next") == init(0)
    and play(init(0), "${route_zero}x") == nxt
}

## Next after a dry emitter retries the next seed at the same level,
## and V can still cycle the level before the new course is played.
expect {
    dry = play(init(0), "p${dots(400)}")
    nxt = update(dry, 1, "Next")
    cycled = update(nxt, 1, "level")
    nxt.phase == "in_progress" and nxt.seed == 1 and nxt.difficulty == 2 and nxt.banked == 0
    and restore(snapshot(nxt)) == nxt
    and cycled.difficulty == 3 and restore(snapshot(cycled)) == cycled
}

## Reset replays the same seed at the chosen level, from any level.
expect update(start(0, 3), 1, "reset") == start(0, 3) and update(play(start(0, 1), "q"), 1, "Reset") == start(0, 1)

## Undo rewinds to just before the last placement on this course,
## ticks after it included; with no placement it does nothing.
expect {
    update(play(init(0), "q"), 1, "undo") == init(0)
    and update(play(init(0), "qdq"), 1, "Undo") == play(init(0), "qd")
    and update(play(init(0), "qp.."), 1, "undo") == init(0)
    and update(init(0), 1, "undo") == init(0)
}

## A legacy save (header plus tape, from before Next) restores to the
## same finished run, and a scripted alias-driven run still ends.
expect restore("PP1102${route_zero}") == play(init(0), route_zero)
expect {
    out = update(update(init(0), 1, "run"), 1, "tick")
    out.clock == 1 and out.running
}
