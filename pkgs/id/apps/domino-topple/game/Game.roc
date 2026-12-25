import lib.RocCap
import kit.Tape
import rng.Rng
import lib.RocList
import kit.Record

# Domino Topple: build a chain reaction that knocks over every flag.
#
# The starter domino stands on the course facing a seeded direction. Lay
# dominoes, turners, forks and balls on open squares, then press X to tip
# the starter. A falling piece lands on the next square two beats later:
# a domino falls on in the same direction, a turner (/ or \) bends the
# chain a quarter turn, a fork splits it both ways sideways, and a ball
# rolls one square a beat until a rock, an edge or a standing piece stops
# it, tipping that piece. A falling piece or a rolling ball that reaches a
# flag knocks it down. Rocks stop everything. Knock down every flag to win;
# if the chain dies first, the course is lost. After either ending, N (next)
# deals the next course at the same level and reset/retry replays this one;
# Z lifts every placed piece back into the box.
Event : { due : U64, ball : Bool, cell : U64, dir : U64 }
Model : {
    seed : U64, difficulty : U64, field : List(U64), starter : U64, heading : U64, cursor : U64,
    events : List(Event), clock : U64, used : U64, running : Bool, phase : Str, path : Str,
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

## Field codes.
open_square : U64
open_square = 0

rock : U64
rock = 1

domino : U64
domino = 2

slash : U64
slash = 3

backslash : U64
backslash = 4

fork : U64
fork = 5

ball : U64
ball = 6

fallen : U64
fallen = 7

spent : U64
spent = 8

flag : U64
flag = 9

downed : U64
downed = 10

## ---- the course ----------------------------------------------------------------

width : U64 -> U64
width = |difficulty| if difficulty == 1 { 12 } else if difficulty == 2 { 16 } else { 20 }

height : U64 -> U64
height = |difficulty| if difficulty == 1 { 8 } else if difficulty == 2 { 10 } else { 12 }

flag_count : U64 -> U64
flag_count = |difficulty| difficulty + 1

budget : U64 -> U64
budget = |difficulty| if difficulty == 1 { 16 } else if difficulty == 2 { 24 } else { 30 }

rock_count : U64 -> U64
rock_count = |difficulty| 4 * difficulty

## Directions: 0 east, 1 south, 2 west, 3 north.
step : U64, U64, U64 -> U64
step = |difficulty, c, dir| {
    w = width(difficulty)
    x = c % w
    y = c / w
    if dir == 0 and x + 1 < w { c + 1 }
    else if dir == 1 and y + 1 < height(difficulty) { c + w }
    else if dir == 2 and x > 0 { c - 1 }
    else if dir == 3 and y > 0 { c - w }
    else { missing }
}

gap : U64, U64 -> U64
gap = |a, b| if a > b { a - b } else { b - a }

Laying : { rng : U64, field : List(U64), placed : U64 }

## Flags stand at least three steps from the starter.
lay_flags : U64, U64, Laying -> Laying
lay_flags = |difficulty, starter, s|
    if s.placed >= flag_count(difficulty) {
        s
    } else {
        w = width(difficulty)
        pick = Rng.park_miller_sample(s.rng, w * height(difficulty))
        c = pick.index
        far = gap(c % w, starter % w) + gap(c / w, starter / w) >= 3
        if (List.get(s.field, c) ?? 1) == 0 and far {
            lay_flags(difficulty, starter, { rng: pick.rng, field: List.set(s.field, c, flag) ?? s.field, placed: s.placed + 1 })
        } else {
            lay_flags(difficulty, starter, { ..s, rng: pick.rng })
        }
    }

## Rocks never touch a flag or the starter.
lay_rocks : U64, Laying -> Laying
lay_rocks = |difficulty, s|
    if s.placed >= rock_count(difficulty) {
        s
    } else {
        pick = Rng.park_miller_sample(s.rng, width(difficulty) * height(difficulty))
        c = pick.index
        near = List.any([0, 1, 2, 3], |d| {
            n = step(difficulty, c, d)
            n != missing and ((List.get(s.field, n) ?? 0) == domino or (List.get(s.field, n) ?? 0) == flag)
        })
        if (List.get(s.field, c) ?? 1) == 0 and !near {
            lay_rocks(difficulty, { rng: pick.rng, field: List.set(s.field, c, rock) ?? s.field, placed: s.placed + 1 })
        } else {
            lay_rocks(difficulty, { ..s, rng: pick.rng })
        }
    }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    w = width(difficulty)
    sx = Rng.park_miller_sample(s + 1, w - 4)
    sy = Rng.park_miller_sample(sx.rng, height(difficulty) - 4)
    starter = (sy.index + 2) * w + sx.index + 2
    sd = Rng.park_miller_sample(sy.rng, 4)
    blank = List.set(List.repeat(0, w * height(difficulty)), starter, domino) ?? []
    flagged = lay_flags(difficulty, starter, { rng: sd.rng, field: blank, placed: 0 })
    rocked = lay_rocks(difficulty, { ..flagged, placed: 0 })
    {
        seed: s, difficulty, field: rocked.field, starter, heading: sd.index, cursor: starter, events: [], clock: 0,
        used: 0, running: Bool.False, phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- the chain -----------------------------------------------------------------

field_at : Model, U64 -> U64
field_at = |m, c| if c == missing { rock } else { List.get(m.field, c) ?? rock }

standing : U64 -> Bool
standing = |f| f >= domino and f <= ball

put : Model, U64, U64 -> Model
put = |m, c, f| { ..m, field: List.set(m.field, c, f) ?? m.field }

later : Model, U64, Bool, U64, U64 -> Model
later = |m, delay, is_ball, c, dir| { ..m, events: List.append(m.events, { due: m.clock + delay, ball: is_ball, cell: c, dir }) }

## A falling piece lands on c moving in dir.
fall_on : Model, U64, U64 -> Model
fall_on = |m, c, dir| {
    f = field_at(m, c)
    d = m.difficulty
    if c == missing { m }
    else if f == flag { put(m, c, downed) }
    else if f == domino { later(put(m, c, fallen), 2, Bool.False, step(d, c, dir), dir) }
    else if f == slash {
        bent = (3 - dir) % 4
        later(put(m, c, fallen), 2, Bool.False, step(d, c, bent), bent)
    } else if f == backslash {
        bent = if dir == 0 { 1 } else if dir == 1 { 0 } else if dir == 2 { 3 } else { 2 }
        later(put(m, c, fallen), 2, Bool.False, step(d, c, bent), bent)
    } else if f == fork {
        right = (dir + 1) % 4
        left = (dir + 3) % 4
        later(later(put(m, c, fallen), 2, Bool.False, step(d, c, right), right), 2, Bool.False, step(d, c, left), left)
    } else if f == ball { later(put(m, c, open_square), 1, Bool.True, c, dir) }
    else { m }
}

## A ball on c rolls one square in dir.
roll : Model, U64, U64 -> Model
roll = |m, c, dir| {
    n = step(m.difficulty, c, dir)
    f = field_at(m, n)
    rest = if field_at(m, c) == open_square { put(m, c, spent) } else { m }
    if n == missing or f == rock or f == spent { rest }
    else if standing(f) { later(rest, 1, Bool.False, n, dir) }
    else {
        knocked = if f == flag { put(m, n, downed) } else { m }
        later(knocked, 1, Bool.True, n, dir)
    }
}

tick : Model -> Model
tick = |m| {
    due = List.keep_if(m.events, |e| e.due == m.clock)
    waiting = List.keep_if(m.events, |e| e.due != m.clock)
    run = List.fold(due, { ..m, events: waiting }, |state, e| if e.ball { roll(state, e.cell, e.dir) } else { fall_on(state, e.cell, e.dir) })
    stepped = { ..run, clock: m.clock + 1 }
    if List.count_if(stepped.field, |f| f == flag) == 0 { { ..stepped, phase: "won" } }
    else if List.is_empty(stepped.events) { { ..stepped, phase: "lost" } }
    else { stepped }
}

## ---- play ----------------------------------------------------------------------

placed : Model -> U64
placed = |m| List.len(List.keep_if(RocList.indices(List.len(m.field)), |c| c != m.starter and standing(field_at(m, c))))

steer : Model, Str -> Model
steer = |m, key| {
    w = width(m.difficulty)
    x = m.cursor % w
    y = m.cursor / w
    moved =
        if key == "w" and y > 0 { m.cursor - w }
        else if key == "s" and y + 1 < height(m.difficulty) { m.cursor + w }
        else if key == "a" and x > 0 { m.cursor - 1 }
        else if key == "d" and x + 1 < w { m.cursor + 1 }
        else { missing }
    if moved == missing { m } else { { ..m, cursor: moved, path: "${m.path}${key}" } }
}

## F cycles an open square through domino, /, \, fork, ball and back to open.
cycle : Model -> Model
cycle = |m| {
    c = m.cursor
    f = field_at(m, c)
    if c == m.starter or !(f == open_square or standing(f)) { m }
    else if f == open_square and placed(m) >= budget(m.difficulty) { m }
    else {
        turned = if f == open_square { domino } else if f == ball { open_square } else { f + 1 }
        laid = put(m, c, turned)
        { ..laid, path: "${m.path}f" }
    }
}

## Direct piece keys 1-5 lay that piece in one press (F cycling took five).
set_piece : Model, U64, Str -> Model
set_piece = |m, code, key| {
    c = m.cursor
    f = field_at(m, c)
    if c == m.starter or !(f == open_square or standing(f)) { m }
    else if f == open_square and placed(m) >= budget(m.difficulty) { m }
    else if f == code { m }
    else {
        laid = put(m, c, code)
        { ..laid, path: "${m.path}${key}" }
    }
}

clear : Model -> Model
clear = |m|
    if m.cursor == m.starter or !standing(field_at(m, m.cursor)) { m }
    else {
        emptied = put(m, m.cursor, open_square)
        { ..emptied, path: "${m.path}c" }
    }

## Z lifts every placed piece back into the box (starter stays).
clear_all : Model -> Model
clear_all = |m|
    if placed(m) == 0 { m }
    else {
        emptied = List.fold(RocList.indices(List.len(m.field)), m, |state, c| if c != m.starter and standing(field_at(state, c)) { put(state, c, open_square) } else { state })
        { ..emptied, path: "${m.path}z" }
    }

## Word, arrow and uppercase aliases normalize to the canonical tape keys,
## so snapshots only ever record w/a/s/d/f/c/z/x/v and dots.
normalize : Str -> Str
normalize = |key|
    if key == "up" or key == "W" { "w" }
    else if key == "down" or key == "S" { "s" }
    else if key == "left" or key == "A" { "a" }
    else if key == "right" or key == "D" { "d" }
    else if key == "place" or key == "cycle" or key == "F" { "f" }
    else if key == "clear" or key == "C" { "c" }
    else if key == "clear-all" or key == "clear_all" or key == "clearall" or key == "Z" { "z" }
    else if key == "tip" or key == "X" { "x" }
    else if key == "level" or key == "difficulty" or key == "V" { "v" }
    else if key == "next" or key == "N" { "n" }
    else if key == "retry" { "reset" }
    else { key }

update : Model, U64, Str -> Model
update = |m, _pid, raw_key| {
    key = normalize(raw_key)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "n" and (m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path) { start(m.seed + 1, m.difficulty) }
    else if m.phase != "in_progress" or Str.count_utf8_bytes(m.path) >= max_path { m }
    else if RocCap.is_beat(key) { if m.running { tick({ ..m, path: "${m.path}." }) } else { m } }
    else if m.running { m }
    else if key == "x" { tick(later({ ..m, running: Bool.True, used: placed(m), path: "${m.path}x" }, 0, Bool.False, m.starter, m.heading)) }
    else if key == "v" { if m.path == "" { start(m.seed, 1 + m.difficulty % 3) } else { m } }
    else if key == "f" { cycle(m) }
    else if key == "c" { clear(m) }
    else if key == "z" { clear_all(m) }
    else if key == "1" { set_piece(m, domino, key) }
    else if key == "2" { set_piece(m, slash, key) }
    else if key == "3" { set_piece(m, backslash, key) }
    else if key == "4" { set_piece(m, fork, key) }
    else if key == "5" { set_piece(m, ball, key) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { m }
}

wants : Model -> Str
wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 200)

## A win scores 1000 plus 20 for every piece left in the box; otherwise each
## flag knocked down is worth 100.
points : Model -> U64
points = |m|
    if m.phase == "won" { 1000 + 20 * (budget(m.difficulty) - m.used) }
    else { 100 * List.count_if(m.field, |f| f == downed) }

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

compass : U64 -> Str
compass = |dir| if dir == 0 { "east" } else if dir == 1 { "south" } else if dir == 2 { "west" } else { "north" }

## Starter S, domino D, turners / and \, fork Y, ball o, fallen _, stopped
## ball *, rock #, flag F, downed flag f. The cursor is a > before its square.
glyph : Model, U64 -> Str
glyph = |m, c| {
    f = field_at(m, c)
    mark = if c == m.cursor and !m.running { ">" } else { " " }
    shown =
        if List.any(m.events, |e| e.ball and e.cell == c) { "o" }
        else if c == m.starter and f == domino { "S" }
        else if f == rock { "#" } else if f == domino { "D" } else if f == slash { "/" } else if f == backslash { "\\" }
        else if f == fork { "Y" } else if f == ball { "o" } else if f == fallen { "_" } else if f == spent { "*" }
        else if f == flag { "F" } else if f == downed { "f" } else { "." }
    "${mark}${shown}"
}

board : Model -> Str
board = |m| {
    w = width(m.difficulty)
    Str.join_with(List.map(RocList.indices(height(m.difficulty)), |y| "${Str.join_with(List.map(RocList.indices(w), |x| glyph(m, y * w + x)), "")} |"), "\n")
}

notice : Model -> Str
notice = |m| {
    left = List.count_if(m.field, |f| f == flag)
    if m.phase == "won" { "*** YOU WIN! Every flag is down! Score ${points(m).to_str()} pts ***" }
    else if m.phase == "lost" { "*** CHAIN DIED - ${left.to_str()} flag(s) still standing. Score ${points(m).to_str()} pts ***" }
    else if m.running { "The chain is running - ${left.to_str()} flag(s) still standing." }
    else if placed(m) >= budget(m.difficulty) { "Box empty: clear (c) or clear-all (z) to reuse pieces." }
    else if placed(m) == 0 { "Hint: starter falls ${compass(m.heading)} - lay a piece in its path, then tip (x)." }
    else { "${left.to_str()} flag(s) to knock down. Tip (x) when the chain looks ready." }
}

view : Model -> Str
view = |m| {
    pieces = if m.running { m.used } else { placed(m) }
    downs = List.count_if(m.field, |f| f == downed)
    status = "Starter falls ${compass(m.heading)}  Pieces ${pieces.to_str()} of ${budget(m.difficulty).to_str()}  Flags ${downs.to_str()} of ${flag_count(m.difficulty).to_str()}"
    hint =
        if m.phase == "won" { "[next] next course   [reset] replay this course" }
        else if m.phase == "lost" { "[retry/reset] try again   [next] next course" }
        else if m.running { "Watch the chain" }
        else if m.path == "" { "WASD/arrows move  F place  C clear  Z clear-all  X tip  V level" }
        else { "WASD/arrows move  F place  C clear  Z clear-all  X tip" }
    buttons = "[up][down][left][right] [1 D][2 /][3 \\] [4 Y][5 o] [place f] [clear c] [all z] [tip x] [next n]"
    "DOMINO TOPPLE  ${level(m)}  course ${(m.seed + 1).to_str()}/${seed_count.to_str()}  tick ${m.clock.to_str()}  Score ${points(m).to_str()} pts\n${status}\n${board(m)}\n${notice(m)}\n${hint}\n${buttons}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| {
    pts = points(m).to_str()
    downs = List.count_if(m.field, |f| f == downed).to_str()
    result = "{\"app_id\":\"domino-topple\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Domino Topple ${m.phase} on ${level(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"flags\":${downs},\"pieces\":${m.used.to_str()},\"ticks\":${m.clock.to_str()},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the course, the pieces and the chain.
snapshot : Model -> Str
snapshot = |m| Tape.write("DT1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "DT1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

beats : U64 -> Str
beats = |n| Str.join_with(List.repeat(".", n), "")

repeat : Str, U64 -> Str
repeat = |text, n| Str.join_with(List.repeat(text, n), "")

cells_of : Model, U64 -> List(U64)
cells_of = |m, code| List.keep_if(RocList.indices(List.len(m.field)), |c| field_at(m, c) == code)

## Seed 0 on Normal: a fork under the starter, a ball along the bottom row,
## and a ball up column 7 that forks into two more balls.
route_zero : Str
route_zero = "sffffdfffsfffdfffffaaawfffwfffffwwffffafffffddfffffdddffwfffffwwwwfffafffffx${beats(32)}"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.clock == 33 and out.used == 13 and points(out) == 1220 and restore(snapshot(out)) == out
}
expect init(0).starter == 120 and init(0).heading == 1 and cells_of(init(0), flag) == [2, 80, 156]
expect cells_of(init(0), rock) == [24, 30, 46, 72, 98, 106, 108, 130]
expect start(0, 1).starter == 44 and cells_of(start(0, 1), flag) == [48, 60] and cells_of(start(0, 1), rock) == [16, 34, 88, 94]
expect start(0, 3).starter == 76 and cells_of(start(0, 3), flag) == [0, 82, 156, 160] and List.len(cells_of(start(0, 3), rock)) == 12
expect init(5).starter == 119 and init(5).heading == 2 and init(37).starter == 67 and cells_of(init(89), flag) == [30, 80, 129]

## Tipping the starter onto an open square ends the chain.
expect {
    out = play(init(0), "x..")
    out.phase == "lost" and out.clock == 3 and points(out) == 0
}
expect {
    tipped = play(init(0), "x")
    tipped.clock == 1 and tipped.events == [{ due: 2, ball: Bool.False, cell: 136, dir: 1 }] and field_at(tipped, 120) == fallen
}
## The starter takes no pieces, and F cycles through all five.
expect play(init(0), "ff").path == "" and field_at(play(init(0), "sffffff"), 136) == open_square
expect field_at(play(init(0), "sfff"), 136) == backslash and field_at(play(init(0), "sfc"), 136) == open_square
expect {
    out = play(init(0), "wwwwaaaaaaaaf${repeat("df", 15)}w${repeat("fa", 15)}f")
    placed(out) == 24 and Str.count_utf8_bytes(out.path) == 67
}
expect play(init(0), repeat("w", 20)).cursor == 8
## Nothing but beats once the chain runs.
expect play(init(0), "xsf").path == "x" and play(init(0), ".").path == ""
expect play(init(0), "dv").difficulty == 2 and update(init(0), 1, "v").difficulty == 3
expect restore("DT1") == init(0) and restore("DT1994") == init(0) and restore("DT1992") == init(89) and restore("XX1102") == init(0)
expect {
    out = play(init(0), route_zero)
    update(out, 1, "x") == out and update(out, 1, "tick") == out and wants(out) == wants(init(0))
}
expect Str.contains(view(init(0)), "Starter falls south  Pieces 0 of 24  Flags 0 of 3")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":1220")

## Aliases normalize to canonical tape keys; snapshots stay canonical.
expect update(init(0), 1, "down") == update(init(0), 1, "s") and update(init(0), 1, "S") == update(init(0), 1, "s")
expect update(play(init(0), "s"), 1, "place") == play(init(0), "sf") and update(play(init(0), "s"), 1, "cycle") == play(init(0), "sf")
expect update(play(init(0), "sf"), 1, "clear") == play(init(0), "sfc") and update(init(0), 1, "tip") == play(init(0), "x")
expect update(init(0), 1, "level").difficulty == 3 and update(init(0), 1, "next") == init(0)
## Clear-all lifts placed pieces, records z on the tape, and restores.
expect {
    out = play(init(0), "sfdfz")
    placed(out) == 0 and out.path == "sfdfz" and restore(snapshot(out)) == out and update(play(init(0), "sfdf"), 1, "clear-all") == out
}
## Reset/retry keeps the level; next after an ending deals seed+1 at it.
expect update(start(0, 3), 1, "reset") == start(0, 3) and update(start(0, 3), 1, "retry") == start(0, 3)
expect {
    lost = play(init(0), "x..")
    update(lost, 1, "next") == start(1, 2) and update(lost, 1, "n") == start(1, 2) and update(lost, 1, "retry") == init(0)
}
expect update(play(init(0), route_zero), 1, "next") == start(1, 2)
## View carries score, button row and end banners with the way onward.
expect Str.contains(view(init(0)), "Score 0 pts") and Str.contains(view(init(0)), "[place f]") and Str.contains(view(init(0)), "[next n]")
expect Str.contains(view(play(init(0), route_zero)), "YOU WIN!") and Str.contains(view(play(init(0), route_zero)), "[next] next course")
expect Str.contains(view(play(init(0), "x..")), "3 flag(s) still standing") and Str.contains(view(play(init(0), "x..")), "[retry/reset]")

## Lane RN: direct 1-5 piece keys lay in one press and replay on the tape.
expect field_at(play(init(0), "s4"), 136) == fork and field_at(play(init(0), "s5"), 136) == ball
expect restore(snapshot(play(init(0), "s4d5"))) == play(init(0), "s4d5")
