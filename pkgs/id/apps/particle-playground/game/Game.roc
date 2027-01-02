# ABI scope: pure Roc game module exporting `Game.State` and the 8-callback
# `Game.program` record (`init`, `update`, `view`, `layout`, `records`, `wants`,
# `snapshot`, `restore`) consumed by `../program/main.roc` (Plaza ABI v1,
# `../../../examples/roc-world/ABI.md`), `../web/main.roc` (Web Wasm ABI v1,
# `../../../examples/roc-web-wasm/ABI.md`), and `../stdio/main.roc` via
# `Inspect.stdio` (`../../../examples/roc-stdio/platform.roc`); defines no direct FFI.

import lib.RocNum
import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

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
# pauses the clock. Plain words and the verbatim state-aware button row in
# the view drive the same canonical tape keys as the single letters; junk
# or out-of-state commands are a loud ERROR and change no game state.
#
# There is no free replay of a revealed course. Level is chosen only
# before the first course. After a fill, next moves to the next seed a
# level harder (when there is one) and banks the full course score; after
# a dry emitter or a concede, next eases a level and banks only a quarter
# of the catch points, grade F. Reset retries the same seed and level but
# the course is re-strewn with an attempt salt, the current course's
# earnings are forfeited and 150 debt is charged. Undo rewinds to before
# the last placement at most 3 times a course, charging 50/100/150 debt,
# and never after the course has finished. Debt is subtracted from the
# score, caps the grade, and survives reset, next and restore because the
# retry/undo/concede/next markers are on the tape itself.
Mote : { x : I64, y : I64, vx : I64, vy : I64, age : U64, tx : I64, ty : I64 }
Model : {
    refused_caps : List(Str),
    seed : U64, difficulty : U64, field : List(U64), emitter : U64, cup : U64, aim : U64, drag : I64, cursor : U64,
    motes : List(Mote), rng : U64, clock : U64, supply : U64, caught : U64, running : Bool, phase : Str, path : Str,
    banked : U64, home_seed : U64, home_difficulty : U64, status : Str, debt : U64, attempt : U64, undos : U64,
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
max_path = 1800

## At this tape length next/reset compact instead of appending: the new
## course becomes the snapshot origin, next banks the score net of debt,
## reset clears the bank. That keeps a long run from hitting the cap
## with no escape, at the price of the debt/bank settlement.
compact_at : U64
compact_at = 1500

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
        refused_caps: [],
        seed: s, difficulty, field: strewn.field, emitter, cup: columns - 2 - cup_width(difficulty) - cx.index, aim: 0, drag: 1,
        cursor: (rows / 2) * columns + columns / 2, motes: [], rng: strewn.rng, clock: 0, supply: full_supply, caught: 0,
        running: Bool.False, phase: "in_progress", path: "", banked: 0, home_seed: s, home_difficulty: difficulty,
        status: "", debt: 0, attempt: 0, undos: 0,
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
## while P toggles. The button row itself is verbatim lowercase words.
## Tape-only markers (t retry, u undo charge, c concede, y next, x legacy
## next) are not live commands: typing them is junk and errors.
canonical : Str -> Str
canonical = |key|
    if key == "run" or key == "Run" or key == "[run]" or key == "[Run]" or key == "play" or key == "go" { "run" }
    else if key == "pause" or key == "Pause" or key == "[pause]" or key == "[Pause]" or key == "stop" { "pause" }
    else if key == "Run/Pause" or key == "run/pause" or key == "[Run/Pause]" or key == "P" { "p" }
    else if key == "step" or key == "Step" or key == "[step]" or key == "[Step]" or key == "N" { "n" }
    else if key == "well" or key == "Well" or key == "[well]" or key == "[Well]" or key == "Q" { "q" }
    else if key == "bumper" or key == "Bumper" or key == "[bumper]" or key == "[Bumper]" or key == "B" { "b" }
    else if key == "aim" or key == "Aim" or key == "[aim]" or key == "[Aim]" or key == "E" { "e" }
    else if key == "drag" or key == "Drag" or key == "[drag]" or key == "[Drag]" or key == "R" { "r" }
    else if key == "next" or key == "Next" or key == "[next]" or key == "[Next]" or key == "continue" { "next" }
    else if key == "reset" or key == "Reset" or key == "[reset]" or key == "[Reset]" or key == "retry" or key == "again" or key == "restart" { "reset" }
    else if key == "undo" or key == "Undo" or key == "[undo]" or key == "[Undo]" { "undo" }
    else if key == "concede" or key == "Concede" or key == "[concede]" or key == "[Concede]" or key == "forfeit" { "concede" }
    else if key == "level" or key == "Level" or key == "[level]" or key == "[Level]" or key == "V" { "v" }
    else if key == "up" or key == "ArrowUp" or key == "[up]" or key == "W" { "w" }
    else if key == "down" or key == "ArrowDown" or key == "[down]" or key == "S" { "s" }
    else if key == "left" or key == "ArrowLeft" or key == "[left]" or key == "A" { "a" }
    else if key == "right" or key == "ArrowRight" or key == "[right]" or key == "D" { "d" }
    else if key == "help" or key == "Help" or key == "[help]" or key == "[Help]" or key == "usage" or key == "?" { "help" }
    else { key }

## A loud error: only the status line changes, never the game state,
## the tape, the clock or the score.
error : Model, Str -> Model
error = |m, why| { ..m, status: "ERROR: ${why}" }

## What the current course has earned, before banking and debt.
earn : Model -> U64
earn = |m| 40 * m.caught + (if m.phase == "filled" { 1000 + 10 * m.supply } else { 0 })

## Legacy tapes only: no input on this course yet, a fresh tape or one
## ending in the old next (x) or level (v) key. Old saves could cycle
## the level after next; replaying them still does, so a legacy snapshot
## restores to the state it was saved in. Live play may not (see below).
fresh_course : Model -> Bool
fresh_course = |m| {
    bytes = Str.to_utf8(m.path)
    if List.is_empty(bytes) { Bool.True } else {
        last = List.get(bytes, List.len(bytes) - 1) ?? 0
        last == 120 or last == 118
    }
}

## Live level choice is only before the first course: nothing but level
## cycles on the tape, and no bank, debt or retries yet. Cycling down to
## Easy after banking a win is exactly the farm this closes.
can_cycle : Model -> Bool
can_cycle = |m|
    m.banked == 0 and m.debt == 0 and m.attempt == 0
    and List.all(Str.to_utf8(m.path), |byte| byte == 118)

## V cycles the level, keeping the banked score, debt and the snapshot
## origin; the v joins the tape so restore replays the cycle.
cycle_level : Model -> Model
cycle_level = |m| {
    fresh = start(m.seed, 1 + m.difficulty % 3)
    { ..fresh, banked: m.banked, debt: m.debt, home_seed: m.home_seed, home_difficulty: m.home_difficulty, path: "${m.path}v" }
}

## The level the next course is played at, and what banks from this one.
## A fill escalates and banks in full; a dry or conceded course eases
## and banks a quarter of the catch points, so draining a nearly-full
## cup on purpose is a losing trade.
next_difficulty : Model -> U64
next_difficulty = |m|
    if m.phase == "filled" { if m.difficulty < 3 { m.difficulty + 1 } else { 3 } }
    else if m.difficulty > 1 { m.difficulty - 1 } else { 1 }

bank_earn : Model -> U64
bank_earn = |m| if m.phase == "filled" { earn(m) } else { earn(m) / 4 }

## Next opens the next seed. The y joins the tape so the whole run,
## bank and debt included, replays from the snapshot origin. At the
## compaction length the new course becomes the origin instead and the
## bank settles net of debt.
next_course : Model -> Model
next_course = |m|
    if m.phase == "in_progress" { error(m, "next only works after the cup fills or the emitter runs dry; concede to give up this course") }
    else if Str.count_utf8_bytes(m.path) >= compact_at {
        fresh = start(m.seed + 1, next_difficulty(m))
        { ..fresh, banked: RocNum.sub_floor(m.banked + bank_earn(m), m.debt) }
    } else {
        fresh = start(m.seed + 1, next_difficulty(m))
        {
            ..fresh, banked: m.banked + bank_earn(m), debt: m.debt,
            home_seed: m.home_seed, home_difficulty: m.home_difficulty, path: "${m.path}y",
            status: if m.phase == "filled" { "Cup banked in full. New seed, a level harder if there is one." } else { "Course lost: level eased, only a quarter of the catch points banked." },
        }
    }

## Legacy next (tape x, written by the old rules): same level after a
## dry run, full score banked. Only replay reaches this, so old saves
## restore exactly; live next writes y under the new rules.
legacy_next : Model -> Model
legacy_next = |m|
    if m.phase == "in_progress" { error(m, "next only works after the cup fills or the emitter runs dry") } else {
        harder = if m.phase == "filled" and m.difficulty < 3 { m.difficulty + 1 } else { m.difficulty }
        fresh = start(m.seed + 1, harder)
        { ..fresh, banked: m.banked + earn(m), debt: m.debt, home_seed: m.home_seed, home_difficulty: m.home_difficulty, path: "${m.path}x" }
    }

## Nothing has happened yet that a reset could retry: only cursor moves
## and level cycles, no bank, debt or retries. Resetting then would
## charge debt for nothing, so it errors instead.
reset_blocked : Model -> Bool
reset_blocked = |m|
    m.banked == 0 and m.debt == 0 and m.attempt == 0
    and List.all(Str.to_utf8(m.path), |byte| byte == 118 or byte == 119 or byte == 97 or byte == 115 or byte == 100)

## Reset retries the same seed at the same level, but never the revealed
## course: the attempt salt re-strews emitter, cup and rocks (attempt 0
## is the legacy layout), this course's earnings are forfeited, and 150
## debt is charged. The t joins the tape, so debt and attempt survive
## restore. At the compaction length the retry becomes the snapshot
## origin with the bank cleared, as the old reset did.
retry : Model -> Model
retry = |m|
    if reset_blocked(m) { error(m, "nothing to reset yet; place wells or bumpers, or type run") }
    else if Str.count_utf8_bytes(m.path) >= compact_at { start(m.seed, m.difficulty) }
    else {
        tries = m.attempt + 1
        fresh = start(m.seed + tries * 37, m.difficulty)
        {
            ..fresh, seed: m.seed, banked: m.banked, debt: m.debt + 150, attempt: tries,
            home_seed: m.home_seed, home_difficulty: m.home_difficulty, path: "${m.path}t",
            status: "Retry ${tries.to_str()}: course re-strewn, earnings forfeited, debt +150.",
        }
    }

## Concede ends the course as a loss now instead of waiting for the
## drain: grade F, 100 debt, and next eases with the quarter banking.
concede : Model -> Model
concede = |m|
    if m.phase != "in_progress" { error(m, "the course is already finished; type next or reset") }
    else { { ..m, phase: "empty", running: Bool.False, debt: m.debt + 100, path: "${m.path}c", status: "Conceded: grade F, debt +100. Type next or reset." } }

## Where the last well or bumper placement on this course sits on the
## tape, or missing. Course boundaries (x, y, t) reset the search, so
## undo never crosses into an earlier course or a previous attempt.
undo_at : Model -> U64
undo_at = |m| {
    bytes = Str.to_utf8(m.path)
    List.fold(RocList.indices(List.len(bytes)), missing, |acc, i| {
        byte = List.get(bytes, i) ?? 0
        if byte == 120 or byte == 121 or byte == 116 { missing } else if byte == 113 or byte == 98 { i } else { acc }
    })
}

## The charge half of undo, also what replaying a u marker does: the
## truncation is already baked into the tape prefix, so replay only
## re-charges. 50, then 100, then 150; the cap is enforced live.
charge_undo : Model -> Model
charge_undo = |m|
    if m.phase != "in_progress" or m.undos >= 3 { error(m, "undo is spent for this course (3 of 3 used)") } else {
        used = m.undos + 1
        { ..m, undos: used, debt: m.debt + 50 * used, path: "${m.path}u", status: "Undo ${used.to_str()} of 3: debt +${(50 * used).to_str()}." }
    }

## Undo rewinds to just before the last placement on this course,
## dropping it and everything after, by replaying the shortened tape
## and appending the charge marker. At most 3 a course, never after the
## course has finished: seeing the outcome and rewinding it is the
## exploit, so a finished course only offers next or reset.
undo : Model -> Model
undo = |m|
    if m.phase != "in_progress" { error(m, "undo does not rewind a finished course; type next or reset") }
    else if m.undos >= 3 { error(m, "undo is spent for this course (3 of 3 used)") }
    else if undo_at(m) == missing { error(m, "no well or bumper placement on this course to undo") }
    else { charge_undo(play(start(m.home_seed, m.home_difficulty), Str.from_utf8(List.take_first(Str.to_utf8(m.path), undo_at(m))) ?? "")) }

## Whether placing (or toggling off) a kind at the cursor would work.
can_place : Model, U64 -> Bool
can_place = |m, kind| {
    here = field_at(m, m.cursor)
    limit = if kind == bumper { 8 } else { 3 }
    here == kind or (here == 0 and m.cursor != m.emitter and !in_cup(m, m.cursor) and List.count_if(m.field, |f| f == kind) < limit)
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps, status: cap_res.notice }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps }
        }
    } else {
        { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key| act(m, canonical(key))

## Every live command either acts and joins the tape, or is a loud
## ERROR that changes nothing but the status line. Beats are the host
## clock, not a player command: a beat while paused or finished is
## silently dropped, as before, so a late tick never banners a result.
## Reset, next, undo and concede stay live at the tape cap (undo
## truncates, concede finishes, next/reset compact), so a finished or
## over-long run is never a dead end.
help_text : Str
help_text = "Help: run/pause (p), step (n), up/down/left/right (wasd), well (q), bumper (b), aim (e), drag (r), level (v, before first course), undo, concede, next (after end), reset, help (?)."

act : Model, Str -> Model
act = |m, key| {
    base = { ..m, status: "" }
    if RocCap.is_beat(key) { if m.running and m.phase == "in_progress" { tick({ ..base, path: "${m.path}." }) } else { m } }
    else if key == "help" { { ..base, status: help_text } }
    else if key == "reset" { retry(m) }
    else if key == "next" { next_course(m) }
    else if key == "undo" { undo(m) }
    else if key == "concede" { concede(m) }
    else if m.phase != "in_progress" { error(m, "the course is finished; type next or reset") }
    else if Str.count_utf8_bytes(m.path) >= max_path - 1 { error(m, "tape full; undo, concede or reset to continue") }
    else if key == "run" { if m.running { error(m, "already running; type pause to pause") } else { { ..base, running: Bool.True, path: "${m.path}p" } } }
    else if key == "pause" { if m.running { { ..base, running: Bool.False, path: "${m.path}p" } } else { error(m, "already paused; type run to run") } }
    else if key == "n" { if m.running { error(m, "step only works while paused; type pause first") } else { tick({ ..base, path: "${m.path}n" }) } }
    else if key == "p" { { ..base, running: !m.running, path: "${m.path}p" } }
    else if key == "v" { if can_cycle(m) { cycle_level(base) } else { error(m, "level is chosen before the first course only") } }
    else if key == "e" { { ..base, aim: (m.aim + 1) % 8, path: "${m.path}e" } }
    else if key == "r" { { ..base, drag: (m.drag + 1) % 4, path: "${m.path}r" } }
    else if key == "b" { if can_place(m, bumper) { place(base, bumper, key) } else { error(m, "no bumper can go on the cursor square") } }
    else if key == "q" { if can_place(m, well) { place(base, well, key) } else { error(m, "no well can go on the cursor square") } }
    else if key == "w" or key == "a" or key == "s" or key == "d" {
        moved = steer(base, key)
        if moved.path == m.path { error(m, "the cursor is at the edge of the field") } else { moved }
    }
    else { error(m, "unknown command '${key}'; type run, pause, step, well, bumper, aim, drag, undo, concede, next, reset or help") }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress", 150)

## Each catch scores 40; a full cup adds 1000 and 10 for every particle
## left, on top of the score banked from earlier courses, minus debt
## from retries, undos and concedes. Never below zero.
points : Model -> U64
points = |m| RocNum.sub_floor(m.banked + earn(m), m.debt)

## Grade for a finished course: F for a dry or conceded course. A fill
## grades on supply left (finishing early), capped at A on Easy, at B
## by any debt or retry, and at C once debt reaches 300 or retries 3.
grade_cap : Model -> U64
grade_cap = |m| {
    easy = if m.difficulty == 1 { 4 } else { 5 }
    priced = if m.debt > 0 or m.attempt > 0 { 3 } else { 5 }
    deep = if m.debt >= 300 or m.attempt >= 3 { 2 } else { 5 }
    if easy < priced { if easy < deep { easy } else { deep } } else if priced < deep { priced } else { deep }
}

grade_letter : U64 -> Str
grade_letter = |rank| if rank >= 5 { "S" } else if rank == 4 { "A" } else if rank == 3 { "B" } else if rank == 2 { "C" } else if rank == 1 { "D" } else { "F" }

grade : Model -> Str
grade = |m|
    if m.phase == "empty" { "F" }
    else {
        base = if m.supply >= 60 { 5 } else if m.supply >= 45 { 4 } else if m.supply >= 30 { 3 } else if m.supply >= 15 { 2 } else { 1 }
        grade_letter(if base < grade_cap(m) { base } else { grade_cap(m) })
    }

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
    if m.phase == "filled" { "Cup full! Type next for the next seed a level harder with the score banked, or reset to retry this seed re-strewn at debt cost." }
    else if m.phase == "empty" and m.supply > 0 { "Conceded. Type next for the next seed a level easier with a quarter of the catch points banked, or reset to retry re-strewn at debt cost." }
    else if m.phase == "empty" { "Emitter dry. Type next for the next seed a level easier with a quarter of the catch points banked, or reset to retry re-strewn at debt cost." }
    else if m.running { "Running. Type pause to pause; wells, bumpers, aim and drag still work." }
    else if m.clock == 0 { "Aim, place wells and bumpers, then type run to start the clock." }
    else { "Paused. Type run to resume, step for one tick." }

## Particles that can still be caught: the supply plus those in flight.
## DANGER is exact: fewer remain than the cup still needs, so the course
## cannot be filled. CLOSE means every remaining particle must land.
warning : Model -> Str
warning = |m| {
    still = if m.caught >= needed(m.difficulty) { 0 } else { needed(m.difficulty) - m.caught }
    remain = m.supply + List.len(m.motes)
    if m.phase != "in_progress" or m.caught >= needed(m.difficulty) { "" }
    else if remain < still { "DANGER: unwinnable, ${still.to_str()} needed but only ${remain.to_str()} particles left. Type concede, or reset to retry re-strewn at debt cost." }
    else if remain == still { "CLOSE: every remaining particle must land in the cup." }
    else if still <= 3 { "Cup nearly full: ${still.to_str()} to go." }
    else if m.supply > 0 and m.supply <= 10 { "Supply low: ${m.supply.to_str()} particles left, ${still.to_str()} still needed." }
    else { "" }
}

## The button row is declared in the view text for the host
## default-controls deck, text box and terminal. It is state-aware and
## verbatim: every label is a lowercase word update accepts in exactly
## this state, so there are no dead, capitalised-only or trap buttons.
## Cursor moves appear only where the cursor can go, well/bumper only
## where one can be placed or toggled off, level only before the first
## course, undo only while it is still available, next only once the
## course is finished, and reset only once there is something to retry.
buttons : Model -> Str
buttons = |m| {
    live = m.phase == "in_progress"
    room = Str.count_utf8_bytes(m.path) < max_path - 1
    x = m.cursor % columns
    y = m.cursor / columns
    choices = [
        { label: "run", ok: live and room and !m.running },
        { label: "pause", ok: live and room and m.running },
        { label: "step", ok: live and room and !m.running },
        { label: "up", ok: live and room and y > 0 },
        { label: "down", ok: live and room and y + 1 < rows },
        { label: "left", ok: live and room and x > 0 },
        { label: "right", ok: live and room and x + 1 < columns },
        { label: "well", ok: live and room and can_place(m, well) },
        { label: "bumper", ok: live and room and can_place(m, bumper) },
        { label: "aim", ok: live and room },
        { label: "drag", ok: live and room },
        { label: "level", ok: live and room and can_cycle(m) },
        { label: "undo", ok: live and m.undos < 3 and undo_at(m) != missing },
        { label: "concede", ok: live and m.clock > 0 },
        { label: "next", ok: !live },
        { label: "reset", ok: !reset_blocked(m) },
    ]
    labels = List.map(List.keep_if(choices, |choice| choice.ok), |choice| "[${choice.label}]")
    "Buttons: ${Str.join_with(labels, " ")}"
}

view : Model -> Str
view = |m| {
    wells = List.count_if(m.field, |f| f == well)
    bumpers = List.count_if(m.field, |f| f == bumper)
    still = if m.caught >= needed(m.difficulty) { 0 } else { needed(m.difficulty) - m.caught }
    goal = "GOAL: catch ${needed(m.difficulty).to_str()} particles in the cup before the ${full_supply.to_str()}-particle supply runs dry."
    score = "SCORE: ${points(m).to_str()} pts  banked ${m.banked.to_str()}  debt ${m.debt.to_str()}  retries ${m.attempt.to_str()}  undos ${m.undos.to_str()} of 3"
    knobs = "Emitter aims ${heading(m.aim)}  Drag ${m.drag.to_str()}  Wells ${wells.to_str()} of 3  Bumpers ${bumpers.to_str()} of 8"
    status = "Caught ${m.caught.to_str()} of ${needed(m.difficulty).to_str()} (${still.to_str()} to go)  Supply ${m.supply.to_str()}  In flight ${List.len(m.motes).to_str()}"
    warn = warning(m)
    warn_line = if warn == "" { "" } else { "\n${warn}" }
    grade_line =
        if m.phase != "in_progress" { "\nGRADE: ${grade(m)}" }
        else if m.debt > 0 or m.attempt > 0 { "\nGRADE cap: ${grade_letter(grade_cap(m))} (debt and retries cap the grade)" }
        else { "" }
    status_line = if m.status == "" { "" } else { "\n${m.status}" }
    hint = "Type run/pause/step/up/down/left/right/well/bumper/aim/drag/undo/concede/next/reset, level before the first course; WASD/Q/B/E/R/P/N/V work too"
    "PARTICLE PLAYGROUND  ${level(m)}  tick ${m.clock.to_str()}\n${goal}\n${score}\n${knobs}\n${board(m)}\n${status}${warn_line}${grade_line}${status_line}\n${notice(m)}\n${buttons(m)}\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| Record.completion({
    app_id: "particle-playground", title: "Particle Playground", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "caught", value: m.caught }, { name: "supply", value: m.supply }, { name: "ticks", value: m.clock }, { name: "debt", value: m.debt }, { name: "retries", value: m.attempt }],
})

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick. The markers t (retry), u (undo
## charge), c (concede) and y (next) replay the priced actions they
## recorded; x and a level cycle after it replay under the old rules,
## so legacy saves restore to the state they were saved in. Anything
## else on a tape goes through live update, where junk errors without
## joining the tape, so a forged tape cannot reproduce its snapshot.
tape_key : Model, Str -> Model
tape_key = |m, key|
    if key == "." { update(m, 1, "tick") }
    else if key == "t" { retry(m) }
    else if key == "u" { charge_undo(m) }
    else if key == "c" { concede(m) }
    else if key == "y" { next_course(m) }
    else if key == "x" { legacy_next(m) }
    else if key == "v" and fresh_course(m) { cycle_level(m) }
    else { update(m, 1, key) }

# The header holds the seed and level the run started at; the tape holds
# every accepted input, level cycles, next/retry/undo/concede markers
# included, so restore rebuilds each course, the placements, the stream,
# the bank, the debt and the attempt count. Saves from before Next, and
# from before the priced retry/undo rules, hold the same header and tape
# and restore exactly as they did; the default encode is unchanged.
snapshot : Model -> Str
snapshot = |m| Tape.write("PP1", m.home_seed, m.home_difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "PP1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

## A scripted winning tape on seed 0 Normal, for the expects below.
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
expect {
    out = play(init(0), "wwwwaaaaaaaaaaaq")
    out.path == "wwwwaaaaaaaaaaa" and Str.contains(out.status, "ERROR")
}
expect {
    stepped = play(init(0), "pn")
    stepped.clock == 0 and stepped.path == "p" and Str.contains(stepped.status, "ERROR")
    and play(init(0), ".").path == "" and play(init(0), ".").status == ""
}
expect play(init(0), "dv").difficulty == 2 and update(init(0), 1, "v").difficulty == 3
expect restore("PP1") == init(0) and restore("PP1994") == init(0) and restore("PP1992") == init(89) and restore("XX1102") == init(0)
expect {
    out = play(init(0), route_zero)
    junked = update(out, 1, "z")
    Str.contains(junked.status, "ERROR") and junked.path == out.path and junked.phase == "filled"
    and points(junked) == points(out) and update(out, 1, "tick") == out and wants(out) == wants(init(0))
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
    rerun = update(running, 1, "run")
    repause = update(init(0), 1, "pause")
    Str.contains(rerun.status, "ERROR") and rerun.path == running.path and rerun.running
    and Str.contains(repause.status, "ERROR") and repause.path == ""
    and update(running, 1, "pause") == play(init(0), "pp")
}

## The view declares the verbatim state-aware button row and the live
## goal, and warns exactly when the remaining particles cannot fill
## the cup. The opening row has no next/reset/undo/concede to trap on.
expect Str.contains(view(init(0)), "Buttons: [run] [step] [up] [down] [left] [right] [well] [bumper] [aim] [drag] [level]")
expect Str.contains(view(init(0)), "GOAL: catch 25") and Str.contains(view(init(0)), "(25 to go)")
expect Str.contains(view(init(0)), "SCORE: 0 pts")
expect Str.contains(view({ ..init(0), supply: 2 }), "DANGER: unwinnable, 25 needed but only 2 particles left")
expect Str.contains(view({ ..init(0), supply: 25 }), "CLOSE: every remaining particle must land in the cup")
expect Str.contains(view({ ..init(0), caught: 23 }), "Cup nearly full: 2 to go")

## Next after a fill: next seed, a level harder, score banked and
## carried, and the whole run restores from its snapshot. Next during
## play is an error and changes nothing.
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    early = update(init(0), 1, "next")
    nxt.phase == "in_progress" and nxt.seed == 1 and nxt.difficulty == 3
    and nxt.caught == 0 and nxt.supply == full_supply and nxt.banked == 2670
    and points(nxt) == 2670 and restore(snapshot(nxt)) == nxt
    and Str.contains(early.status, "ERROR") and early.path == "" and early.seed == 0
    and play(init(0), "${route_zero}y") == nxt
}

## Next after a dry emitter eases a level on the next seed, and the
## level can no longer be cycled down to farm the bank on Easy.
expect {
    dry = play(init(0), "p${dots(400)}")
    nxt = update(dry, 1, "Next")
    cycled = update(nxt, 1, "level")
    nxt.phase == "in_progress" and nxt.seed == 1 and nxt.difficulty == 1 and nxt.banked == 0
    and restore(snapshot(nxt)) == nxt
    and Str.contains(cycled.status, "ERROR") and cycled.difficulty == 1 and cycled.path == nxt.path
}

## Reset on a pristine course errors; after play it retries the same
## seed and level re-strewn, at 150 debt, and restores from snapshot.
expect {
    pristine = update(start(0, 3), 1, "reset")
    retried = update(play(start(0, 1), "q"), 1, "Reset")
    Str.contains(pristine.status, "ERROR") and pristine.path == "" and pristine.debt == 0
    and retried.seed == 0 and retried.difficulty == 1 and retried.attempt == 1
    and retried.debt == 150 and retried.caught == 0 and retried.supply == full_supply
    and retried.path == "qt" and restore(snapshot(retried)) == retried
}

## Undo rewinds to just before the last placement on this course,
## ticks after it included, charging escalating debt that is on the
## tape; with no placement, or after the finish, it errors.
expect {
    undone = update(play(init(0), "q"), 1, "undo")
    second = update(play(init(0), "qdq"), 1, "Undo")
    ticked = update(play(init(0), "qp.."), 1, "undo")
    none = update(init(0), 1, "undo")
    finished = update(play(init(0), route_zero), 1, "undo")
    List.count_if(undone.field, |f| f == well) == 0 and undone.debt == 50 and undone.undos == 1
    and undone.path == "u" and restore(snapshot(undone)) == undone
    and second.path == "qdu" and second.debt == 50
    and ticked.clock == 0 and ticked.supply == full_supply and ticked.debt == 50
    and Str.contains(none.status, "ERROR") and none.path == "" and none.debt == 0
    and Str.contains(finished.status, "ERROR") and finished.phase == "filled" and finished.debt == 0
}

## A legacy save (header plus tape, from before Next) restores to the
## same finished run, and a scripted alias-driven run still ends.
expect restore("PP1102${route_zero}") == play(init(0), route_zero)
expect {
    out = update(update(init(0), 1, "run"), 1, "tick")
    out.clock == 1 and out.running
}

## Grades: the scripted fill finishes with 67 supply for an S, a dry
## course is an F, and debt caps the same fill at B, then C from 300.
expect {
    won = play(init(0), route_zero)
    dry = play(init(0), "p${dots(400)}")
    grade(won) == "S" and Str.contains(view(won), "GRADE: S")
    and grade(dry) == "F" and Str.contains(view(dry), "GRADE: F")
    and grade({ ..won, debt: 50 }) == "B" and grade({ ..won, debt: 300 }) == "C"
    and grade({ ..won, attempt: 1 }) == "B" and grade({ ..won, supply: 10 }) == "D"
    and Str.contains(view({ ..init(0), debt: 50 }), "GRADE cap: B")
}

## Buttons track the state: running offers pause not step/run, a
## finished course offers only next/reset, and the top row has no up.
expect {
    running = play(init(0), "p")
    won = play(init(0), route_zero)
    top = play(init(0), "wwwwww")
    Str.contains(view(running), "Buttons: [pause] [up] [down] [left] [right] [well] [bumper] [aim] [drag] [reset]")
    and Str.contains(view(won), "Buttons: [next] [reset]")
    and !Str.contains(view(top), "[up]") and Str.contains(view(top), "[down]")
}

## Junk and multi-word input error loudly with zero game-state change:
## tape, clock, score and supply all stand, and the next good command
## clears the banner.
expect {
    junked = update(init(0), 1, "frobnicate")
    arity = update(init(0), 1, "run now")
    marker = update(init(0), 1, "t")
    cleared = update(junked, 1, "d")
    Str.contains(junked.status, "ERROR") and junked.path == "" and junked.clock == 0
    and points(junked) == 0 and junked.supply == full_supply
    and Str.contains(arity.status, "ERROR") and arity.path == "" and !arity.running
    and Str.contains(marker.status, "ERROR") and marker.path == "" and marker.debt == 0
    and cleared.status == "" and cleared.path == "d"
}

## Concede is a priced loss to completion: grade F, 100 debt, then next
## eases a level and the debt survives into the new course and restore.
expect {
    given_up = update(play(init(0), "p.."), 1, "concede")
    nxt = update(given_up, 1, "next")
    given_up.phase == "empty" and given_up.debt == 100 and grade(given_up) == "F"
    and nxt.seed == 1 and nxt.difficulty == 1 and nxt.debt == 100 and points(nxt) == 0
    and restore(snapshot(nxt)) == nxt
    and Str.contains(update(given_up, 1, "concede").status, "ERROR")
}

## A lost course banks only a quarter of its catch points: 10 catches
## bank 100 of 400, the level eases, and existing debt still subtracts.
expect {
    lost = { ..init(0), phase: "empty", caught: 10, banked: 1000, debt: 50 }
    nxt = update(lost, 1, "next")
    nxt.banked == 1100 and nxt.difficulty == 1 and nxt.debt == 50 and points(nxt) == 1050
}

## Undo is capped at 3 a course with escalating debt, and the debt
## survives a reset retry on top of the retry charge.
expect {
    spent = play(init(0), "q")
    once = update(spent, 1, "undo")
    twice = update(update(once, 1, "q"), 1, "undo")
    thrice = update(update(twice, 1, "q"), 1, "undo")
    fourth = update(update(thrice, 1, "q"), 1, "undo")
    retried = update(thrice, 1, "reset")
    once.debt == 50 and twice.debt == 150 and thrice.debt == 300 and thrice.undos == 3
    and Str.contains(fourth.status, "ERROR") and fourth.debt == 300 and fourth.undos == 3
    and retried.debt == 450 and retried.attempt == 1 and restore(snapshot(retried)) == retried
}

## Reset after a fill forfeits the course earnings instead of banking
## them, keeps the earlier bank, and cannot replay the revealed course.
expect {
    won = play(init(0), route_zero)
    retried = update(won, 1, "reset")
    retried.seed == 0 and retried.difficulty == 2 and retried.attempt == 1
    and retried.banked == 0 and retried.debt == 150 and points(retried) == 0
    and retried.phase == "in_progress" and restore(snapshot(retried)) == retried
}

## Level is chosen before the first course only: cycling works from a
## fresh tape, and any real input locks it.
expect {
    cycled = play(init(0), "vv")
    locked = update(play(init(0), "d"), 1, "level")
    cycled.difficulty == 1 and restore(snapshot(cycled)) == cycled
    and Str.contains(locked.status, "ERROR") and locked.difficulty == 2 and locked.path == "d"
}

## Legacy tapes replay under the old rules: x after a dry course keeps
## the level, and a level cycle after that x still restores, while the
## same course under live next eases. A forged junk tape is rejected.
expect {
    legacy = restore("PP1102p${dots(231)}x")
    legacy_cycled = restore("PP1102p${dots(231)}xv")
    legacy.seed == 1 and legacy.difficulty == 2 and legacy.banked == 0
    and legacy_cycled.difficulty == 3 and snapshot(legacy_cycled) == "PP1102p${dots(231)}xv"
    and restore("PP1102z") == init(0)
}

## Help (and aliases usage, ?, Help, [help]) lists commands without
## changing game state or tape, and remains available after a course ends.
expect {
    helped = update(init(0), 1, "help")
    used = update(init(0), 1, "usage")
    qmark = update(init(0), 1, "?")
    cap = update(init(0), 1, "[Help]")
    ended = play(init(0), route_zero)
    ended_help = update(ended, 1, "help")
    Str.contains(helped.status, "Help:") and Str.contains(helped.status, "well (q)")
    and Str.contains(helped.status, "reset") and helped.path == "" and helped.clock == 0
    and used.status == helped.status and qmark.status == helped.status and cap.status == helped.status
    and snapshot(helped) == snapshot(init(0))
    and ended_help.phase == "filled" and Str.contains(ended_help.status, "Help:")
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:150 in wants without crashing,
# and records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_active = update(init(1), 1, "p")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:150\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = { ..init(1), difficulty: 1 }
    m_norm = { ..init(1), difficulty: 2 }
    m_hard = { ..init(1), difficulty: 3 }
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}
