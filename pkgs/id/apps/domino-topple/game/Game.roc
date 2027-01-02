import lib.RocNum
import lib.RocCap
import kit.Tape
import rng.Rng
import lib.RocList
import kit.Record
import primitives.OptionalCap
import primitives.Cohort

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
# if the chain dies first, the course is lost. After a win, N (next) deals
# the next course one level harder (capped at Hard; V at a fresh course can
# cycle back down); after a loss it deals the next course one level easier
# (floored at Easy), so a loss eases instead of inviting seed-farming at
# the same level. Retry restores the exact pre-tip setup (at a score
# penalty per extra tip); reset deals this course fresh but KEEPS the spent
# tips (encoded as r markers on the tape), so reset cannot shed the retry
# penalty or the grade cost of a tip already seen. Z lifts every placed
# piece into the box. Unknown/junk input is an ERROR that changes nothing
# but the notice line.
# Every refusal sets `msg`, shown as a Notice line; it is the one field a
# snapshot does not carry (the tape records accepted inputs only).
Event : { due : U64, ball : Bool, cell : U64, dir : U64 }
Model : {
    seed : U64, difficulty : U64, field : List(U64), starter : U64, heading : U64, cursor : U64,
    events : List(Event), clock : U64, used : U64, running : Bool, phase : Str, path : Str,
    msg : Str, setup_path : Str, tries : U64, paused : Bool,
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
        far = RocNum.abs_diff(c % w, starter % w) + RocNum.abs_diff(c / w, starter / w) >= 3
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
        used: 0, running: Bool.False, phase: "in_progress", path: "", msg: "", setup_path: "", tries: 0, paused: Bool.False,
        refused_caps: [],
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

## A refusal changes nothing but the notice: no silent dead controls.
refuse : Model, Str -> Model
refuse = |m, why| { ..m, msg: why }

## Why a square takes no piece, or "" when it does.
blocked : Model -> Str
blocked = |m| {
    f = field_at(m, m.cursor)
    if m.cursor == m.starter { "That is the starter - it tips itself. Lay pieces in its path instead." }
    else if f == rock { "A rock sits there - rocks take no pieces and stop every chain." }
    else if f == flag { "A flag stands there - knock it down with the chain, do not bury it." }
    else if !(f == open_square or standing(f)) { "That square is spent - retry to rebuild, or reset for a fresh course." }
    else if f == open_square and placed(m) >= budget(m.difficulty) { "Box empty: clear (c) a piece or clear-all (z) before laying another." }
    else { "" }
}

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
    if moved == missing { refuse(m, "Edge of the course - the cursor can go no further that way.") }
    else { { ..m, cursor: moved, msg: "", path: "${m.path}${key}" } }
}

## F cycles an open square through domino, /, \, fork, ball and back to open.
cycle : Model -> Model
cycle = |m| {
    c = m.cursor
    f = field_at(m, c)
    why = blocked(m)
    if why != "" { refuse(m, why) }
    else {
        turned = if f == open_square { domino } else if f == ball { open_square } else { f + 1 }
        laid = put(m, c, turned)
        { ..laid, msg: "", path: "${m.path}f" }
    }
}

## Direct piece keys 1-5 lay that piece in one press (F cycling took five).
set_piece : Model, U64, Str -> Model
set_piece = |m, code, key| {
    c = m.cursor
    f = field_at(m, c)
    why = blocked(m)
    if why != "" { refuse(m, why) }
    else if f == code { refuse(m, "That piece is already there - f cycles it, c clears it.") }
    else {
        laid = put(m, c, code)
        { ..laid, msg: "", path: "${m.path}${key}" }
    }
}

clear : Model -> Model
clear = |m|
    if m.cursor == m.starter { refuse(m, "The starter cannot be cleared - reset deals a fresh course.") }
    else if !standing(field_at(m, m.cursor)) { refuse(m, "Nothing to clear here - move onto a placed piece first.") }
    else {
        emptied = put(m, m.cursor, open_square)
        { ..emptied, msg: "", path: "${m.path}c" }
    }

## Z lifts every placed piece back into the box (starter stays).
clear_all : Model -> Model
clear_all = |m|
    if placed(m) == 0 { refuse(m, "Nothing placed yet - there is nothing to lift back into the box.") }
    else {
        emptied = List.fold(RocList.indices(List.len(m.field)), m, |state, c| if c != m.starter and standing(field_at(state, c)) { put(state, c, open_square) } else { state })
        { ..emptied, msg: "", path: "${m.path}z" }
    }

## Word, arrow, uppercase and bracketed aliases normalize to the canonical
## tape keys before anything is recorded, so snapshots only ever record
## w/a/s/d/f/c/z/x and the retry marker r (v, next and reset start a fresh
## header instead). Bracketed forms are the Buttons: tokens sent verbatim.
normalize : Str -> Str
normalize = |key|
    if key == "up" or key == "Up" or key == "UP" or key == "[up]" or key == "W" or key == "[w]" { "w" }
    else if key == "down" or key == "Down" or key == "DOWN" or key == "[down]" or key == "S" or key == "[s]" { "s" }
    else if key == "left" or key == "Left" or key == "LEFT" or key == "[left]" or key == "A" or key == "[a]" { "a" }
    else if key == "right" or key == "Right" or key == "RIGHT" or key == "[right]" or key == "D" or key == "[d]" { "d" }
    else if key == "place" or key == "Place" or key == "cycle" or key == "F" or key == "[f]" { "f" }
    else if key == "clear" or key == "Clear" or key == "C" or key == "[c]" { "c" }
    else if key == "clear-all" or key == "clear_all" or key == "clearall" or key == "Z" or key == "[z]" { "z" }
    else if key == "tip" or key == "Tip" or key == "TIP" or key == "go" or key == "X" or key == "[x]" { "x" }
    else if key == "level" or key == "Level" or key == "difficulty" or key == "V" or key == "[v]" { "v" }
    else if key == "next" or key == "Next" or key == "NEXT" or key == "[next]" or key == "N" or key == "[n]" { "n" }
    else if key == "retry" or key == "Retry" or key == "RETRY" or key == "[retry]" { "retry" }
    else if key == "reset" or key == "Reset" or key == "RESET" or key == "[reset]" { "reset" }
    else if key == "tick" or key == "Tick" or key == "[tick]" { "tick" }
    else if key == "p" or key == "P" or key == "pause" or key == "Pause" or key == "PAUSE" or key == "[pause]" { "pause" }
    else if key == "resume" or key == "Resume" or key == "RESUME" or key == "[resume]" { "resume" }
    else if key == "domino" or key == "[1]" { "1" }
    else if key == "slash" or key == "[2]" { "2" }
    else if key == "backslash" or key == "[3]" { "3" }
    else if key == "fork" or key == "[4]" { "4" }
    else if key == "ball" or key == "[5]" { "5" }
    else { key }

## Retry rebuilds the exact pre-tip setup by replaying its tape; the extra
## r on the path is how the snapshot remembers the tip already spent, so a
## restored game cannot shed the retry penalty. (`play` is defined below.)
retry : Model -> Model
retry = |m| {
    rebuilt = play(start(m.seed, m.difficulty), m.setup_path)
    { ..rebuilt, setup_path: m.setup_path, tries: m.tries, msg: "", path: "${m.setup_path}r" }
}

## Reset deals this course fresh but preserves spent tips as r markers:
## the board and tape restart, the penalty and grade cost do not. The
## snapshot format is unchanged (the r markers are legacy tape), and a
## restored reset replays to exactly this state.
reset_course : Model -> Model
reset_course = |m| play(start(m.seed, m.difficulty), Str.join_with(List.repeat("r", m.tries), ""))

id_cohort_spec : Model -> Cohort.Spec
id_cohort_spec = |m|
    Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else if m.difficulty == 3 { "hard" } else { "insane" })

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    trimmed_diff_ev = Str.trim(raw)
    if Str.starts_with(trimmed_diff_ev, "difficulty ") {
        match Cohort.parse_difficulty(Str.drop_prefix(trimmed_diff_ev, "difficulty ")) {
            Ok(d) => {
                next_d = if d == "easy" { 1 } else if d == "normal" { 2 } else if d == "hard" { 3 } else { 4 }
                { ..m, difficulty: next_d }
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
        { ..m, refused_caps: cap_res.refused_caps, msg: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, raw_key| {
    key = normalize(raw_key)
    capped = Str.count_utf8_bytes(m.path) >= max_path
    known = RocCap.is_beat(key) or List.any(["reset", "retry", "n", "tick", "pause", "resume", "r", "x", "v", "f", "c", "z", "1", "2", "3", "4", "5", "w", "a", "s", "d"], |k| k == key)
    if !known {
        refuse(m, "ERROR: unknown command \"${raw_key}\" - move w/a/s/d, lay 1-5 or f, clear c/z, tip x, pause p, level v. Nothing changed.")
    } else if key == "reset" { reset_course(m) }
    else if key == "retry" {
        if m.running or m.phase != "in_progress" { retry(m) }
        else { refuse(m, "Nothing to retry yet - tip (x) first; z lifts pieces, reset deals a fresh course.") }
    } else if key == "pause" or key == "resume" {
        if m.phase != "in_progress" {
            refuse(m, "This course is over - retry restores your setup, next deals a new course, reset replays fresh.")
        } else if key == "resume" or m.paused {
            { ..m, paused: Bool.False, msg: "Resumed." }
        } else {
            { ..m, paused: Bool.True, msg: "PAUSED - press [p] or resume to continue." }
        }
    } else if key == "n" {
        if m.phase == "won" { start(m.seed + 1, if m.difficulty >= 3 { 3 } else { m.difficulty + 1 }) }
        else if m.phase == "lost" { start(m.seed + 1, if m.difficulty <= 1 { 1 } else { m.difficulty - 1 }) }
        else { refuse(m, "Finish this course first - next opens once the chain has run; a full tape is reset, not skipped.") }
    } else if m.phase != "in_progress" {
        refuse(m, "This course is over - retry restores your setup, next deals a new course, reset replays fresh.")
    } else if m.paused {
        if RocCap.is_beat(key) { m } else { refuse(m, "PAUSED - press [p] or resume to continue.") }
    } else if capped {
        refuse(m, "Tape full (${max_path.to_str()} inputs) - reset replays this course (spent tips kept); next does not skip it.")
    } else if RocCap.is_beat(key) {
        if m.running { tick({ ..m, msg: "", path: "${m.path}." }) }
        else { refuse(m, "The chain is not running - lay pieces, then tip (x) to start it.") }
    } else if m.running {
        refuse(m, "The chain is running - watch it fall, or retry to restore your setup, or reset.")
    } else if key == "r" {
        # Tape marker for a spent tip (see retry); pressing it by hand only
        # ever costs the presser score, so it cannot be farmed.
        { ..m, tries: m.tries + 1, setup_path: m.path, msg: "", path: "${m.path}r" }
    } else if key == "x" {
        tick(later({ ..m, running: Bool.True, used: placed(m), tries: m.tries + 1, setup_path: m.path, msg: "", path: "${m.path}x" }, 0, Bool.False, m.starter, m.heading))
    } else if key == "v" {
        if m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
        else { refuse(m, "Level is locked once you start building - reset, then v before moving.") }
    } else if key == "f" { cycle(m) }
    else if key == "c" { clear(m) }
    else if key == "z" { clear_all(m) }
    else if key == "1" { set_piece(m, domino, key) }
    else if key == "2" { set_piece(m, slash, key) }
    else if key == "3" { set_piece(m, backslash, key) }
    else if key == "4" { set_piece(m, fork, key) }
    else if key == "5" { set_piece(m, ball, key) }
    else if key == "w" or key == "a" or key == "s" or key == "d" { steer(m, key) }
    else { refuse(m, "ERROR: unknown command \"${raw_key}\" - move w/a/s/d, lay 1-5 or f, clear c/z, tip x, pause p, level v. Nothing changed.") }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.running and m.phase == "in_progress" and !m.paused, 200)

## Scoring scales with the level so escalation pays: a win scores a base of
## 600/1000/1500 (Easy/Normal/Hard) plus 10/20/30 for every piece left in
## the box, minus 100 for every tip after the first (retry is not free),
## floored at 100. Otherwise each flag down is worth 50/100/150.
points : Model -> U64
points = |m|
    if m.phase == "won" {
        base = if m.difficulty == 1 { 600 } else if m.difficulty == 2 { 1000 } else { 1500 }
        gross = base + 10 * m.difficulty * (budget(m.difficulty) - m.used)
        penalty = if m.tries > 1 { 100 * (m.tries - 1) } else { 0 }
        if gross > penalty + 100 { gross - penalty } else { 100 }
    } else {
        50 * m.difficulty * List.count_if(m.field, |f| f == downed)
    }

## Grade for a finished course: S is a first-tip win using at most three
## quarters of the box (the old half-box bar sat below known winning
## builds, so S was effectively unreachable), A is any other first-tip win
## or an efficient repeat win, B any other win; a loss grades C if it
## downed a flag, D if it downed none. Unfinished courses grade "-".
grade : Model -> Str
grade = |m|
    if m.phase == "won" {
        if m.tries <= 1 and m.used * 4 <= budget(m.difficulty) * 3 { "S" }
        else if m.tries <= 1 or m.used * 4 <= budget(m.difficulty) * 3 { "A" }
        else { "B" }
    } else if m.phase == "lost" {
        if List.count_if(m.field, |f| f == downed) > 0 { "C" } else { "D" }
    } else {
        "-"
    }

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
    won_next = if m.difficulty >= 3 { "another Hard" } else { "a harder" }
    lost_next = if m.difficulty <= 1 { "another Easy" } else { "an easier" }
    if m.phase == "won" { "*** YOU WIN! Every flag is down! Grade ${grade(m)} - Score ${points(m).to_str()} pts. Next deals ${won_next} course. ***" }
    else if m.phase == "lost" { "*** CHAIN DIED - ${left.to_str()} flag(s) still standing. Grade ${grade(m)} - Score ${points(m).to_str()} pts. Retry restores your setup (-100 pts per extra tip); next deals ${lost_next} course. ***" }
    else if m.running { "The chain is running - ${left.to_str()} flag(s) still standing." }
    else if placed(m) >= budget(m.difficulty) { "Box empty: clear (c) or clear-all (z) to reuse pieces." }
    else if m.tries > 0 { "Setup restored after ${m.tries.to_str()} tip(s) - adjust it, then tip (x) again. Each extra tip costs 100 pts on a win." }
    else if placed(m) == 0 { "Hint: starter falls ${compass(m.heading)} - lay a piece in its path, then tip (x)." }
    else { "${left.to_str()} flag(s) to knock down. Tip (x) when the chain looks ready." }
}

## Declared verbatim for the default-controls deck: every bracketed token is
## a command exactly as typed, and the row only offers moves that are live
## in this state - no placement on the starter/a rock/a flag/a full box, no
## move into an edge, no piece key for the piece already there, no clear
## off a piece, no level once building starts, no reset of a fresh course.
only : Bool, Str -> List(Str)
only = |live, token| if live { [token] } else { [] }

buttons : Model -> Str
buttons = |m| {
    w = width(m.difficulty)
    x = m.cursor % w
    y = m.cursor / w
    f = field_at(m, m.cursor)
    capped = Str.count_utf8_bytes(m.path) >= max_path
    tokens =
        if m.phase == "won" { ["[next]", "[retry]", "[reset]"] }
        else if m.phase == "lost" { ["[retry]", "[next]", "[reset]"] }
        else if m.paused { ["[resume]", "[retry]", "[reset]"] }
        else if m.running { List.concat(List.concat(only(!capped, "[tick]"), ["[retry]"]), ["[reset]"]) }
        else if capped { ["[reset]"] }
        else {
            moves = List.concat(List.concat(only(y > 0, "[up]"), only(y + 1 < height(m.difficulty), "[down]")), List.concat(only(x > 0, "[left]"), only(x + 1 < w, "[right]")))
            lay = if blocked(m) == "" {
                List.concat(List.concat(List.concat(only(f != domino, "[1]"), only(f != slash, "[2]")), List.concat(only(f != backslash, "[3]"), only(f != fork, "[4]"))), List.concat(only(f != ball, "[5]"), ["[f]"]))
            } else { [] }
            tidy = List.concat(only(m.cursor != m.starter and standing(f), "[c]"), only(placed(m) > 0, "[z]"))
            tail = List.concat(["[x]"], List.concat(only(m.path == "", "[v]"), only(m.path != "", "[reset]")))
            List.concat(List.concat(moves, lay), List.concat(tidy, tail))
        }
    "Buttons: ${Str.join_with(tokens, " ")}"
}

view : Model -> Str
view = |m| {
    pieces = if m.running or m.phase != "in_progress" { m.used } else { placed(m) }
    downs = List.count_if(m.field, |f| f == downed)
    status = "Starter falls ${compass(m.heading)}  Pieces ${pieces.to_str()} of ${budget(m.difficulty).to_str()}  Flags ${downs.to_str()} of ${flag_count(m.difficulty).to_str()}  Tips ${m.tries.to_str()}"
    goal = "GOAL: knock down every flag (F) with one chain - fewer pieces and one tip score best."
    danger = "DANGER: rocks (#) and edges stop the chain; if it dies with a flag standing, the course is lost."
    hint =
        if m.phase == "won" { "next = harder course   retry = same setup again   reset = fresh course" }
        else if m.phase == "lost" { "retry = restore your setup   next = new course   reset = fresh course" }
        else if m.paused { "PAUSED - press [p]/resume to continue   retry = restore setup   reset = fresh course" }
        else if m.running { "Watch the chain (tick advances it; p pauses)" }
        else if m.path == "" { "WASD/arrows move  1-5 lay D / \\ Y o  F cycle  C clear  Z clear-all  X tip  P pause  V level" }
        else { "WASD/arrows move  1-5 lay D / \\ Y o  F cycle  C clear  Z clear-all  X tip  P pause" }
    told = if m.msg == "" { notice(m) } else if Str.starts_with(m.msg, "ERROR") { "${notice(m)}\n${m.msg}" } else { "${notice(m)}\nNotice: ${m.msg}" }
    base = if m.difficulty == 1 { 600 } else if m.difficulty == 2 { 1000 } else { 1500 }
    score_line = "SCORE: ${points(m).to_str()} pts (win pays ${base.to_str()} + ${(10 * m.difficulty).to_str()}/unused piece - 100/extra tip; each flag down pays ${(50 * m.difficulty).to_str()} on a loss)"
    s_cap = budget(m.difficulty) * 3 / 4
    grade_line = "GRADE: ${grade(m)} (S = first-tip win with at most ${s_cap.to_str()} pieces; A = first-tip or at most ${s_cap.to_str()}-piece win; B = other win; C/D = loss with/without a flag)"
    pause_tag = if m.paused { "  [PAUSED]" } else { "" }
    "DOMINO TOPPLE  ${level(m)}  course ${(m.seed + 1).to_str()}/${seed_count.to_str()}  tick ${m.clock.to_str()}  Score ${points(m).to_str()} pts${pause_tag}\n${goal}\n${danger}\n${score_line}\n${grade_line}\n${status}\n${board(m)}\n${told}\n${hint}\n${buttons(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = points(m).to_str()
    downs = List.count_if(m.field, |f| f == downed).to_str()
    pieces = if m.running or m.phase != "in_progress" { m.used } else { placed(m) }
    result = "{\"app_id\":\"domino-topple\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":\"${m.phase}\",\"summary\":\"Domino Topple ${m.phase} on ${level(m)}, ${pts} points\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${pts},\"p1\":${pts},\"flags\":${downs},\"pieces\":${pieces.to_str()},\"ticks\":${m.clock.to_str()},\"grade\":\"${grade(m)}\",\"tries\":${m.tries.to_str()},\"app_result\":${result}}"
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
snapshot = |m| {
    base = Tape.write("DT1", m.seed, m.difficulty, m.path)
    if m.paused { "${base}|paused" } else { base }
}

restore : Str -> Model
restore = |text| {
    was_paused = Str.ends_with(text, "|paused")
    base = if was_paused { Str.drop_suffix(text, "|paused") } else { text }
    match Tape.replay(base, "DT1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) {
        Ok(replayed) => if was_paused and replayed.phase == "in_progress" { { ..replayed, paused: Bool.True } } else { replayed }
        Err(_) => init(0)
    }
}

## ---- tests -------------------------------------------------------------------

beats : U64 -> Str
beats = |n| Str.join_with(List.repeat(".", n), "")

repeat : Str, U64 -> Str
repeat = |text, n| Str.join_with(List.repeat(text, n), "")

## Press groups of verbatim button/word commands, for button-only expects.
press : Model, List(List(Str)) -> Model
press = |m, groups| List.fold(groups, m, |state, group| List.fold(group, state, |s, key| update(s, 1, key)))

many_keys : Str, U64 -> List(Str)
many_keys = |key, n| List.repeat(key, n)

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
    update(out, 1, "x").path == out.path and update(out, 1, "x").msg != "" and update(out, 1, "tick").msg != "" and wants(out) == wants(init(0))
}
expect Str.contains(view(init(0)), "Starter falls south  Pieces 0 of 24  Flags 0 of 3")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":1220")

## Aliases normalize to canonical tape keys; snapshots stay canonical.
expect update(init(0), 1, "down") == update(init(0), 1, "s") and update(init(0), 1, "S") == update(init(0), 1, "s")
expect update(play(init(0), "s"), 1, "place") == play(init(0), "sf") and update(play(init(0), "s"), 1, "cycle") == play(init(0), "sf")
expect update(play(init(0), "sf"), 1, "clear") == play(init(0), "sfc") and update(init(0), 1, "tip") == play(init(0), "x")
expect update(init(0), 1, "level").difficulty == 3 and update(init(0), 1, "next").path == "" and update(init(0), 1, "next").msg != ""
## Clear-all lifts placed pieces, records z on the tape, and restores.
expect {
    out = play(init(0), "sfdfz")
    placed(out) == 0 and out.path == "sfdfz" and restore(snapshot(out)) == out and update(play(init(0), "sfdf"), 1, "clear-all") == out
}
## Reset keeps the level and deals fresh; retry before any tip refuses.
expect update(start(0, 3), 1, "reset") == start(0, 3) and update(start(0, 3), 1, "retry").msg != ""
expect {
    lost = play(init(0), "x..")
    update(lost, 1, "next") == start(1, 1) and update(lost, 1, "n") == start(1, 1) and update(lost, 1, "[retry]").path == "r" and update(lost, 1, "retry").phase == "in_progress"
}
## A win escalates: next after winning Normal deals Hard; Hard stays Hard.
expect update(play(init(0), route_zero), 1, "next") == start(1, 3)
## View carries score, button row and end banners with the way onward.
expect Str.contains(view(init(0)), "Score 0 pts") and Str.contains(view(init(0)), "Buttons: [up] [down] [left] [right] [x] [v]") and !Str.contains(view(play(init(0), "s")), "[v]")
expect Str.contains(view(play(init(0), route_zero)), "YOU WIN!") and Str.contains(view(play(init(0), route_zero)), "Buttons: [next] [retry] [reset]")
expect Str.contains(view(play(init(0), "x..")), "3 flag(s) still standing") and Str.contains(view(play(init(0), "x..")), "Buttons: [retry] [next] [reset]")

## Lane RN: direct 1-5 piece keys lay in one press and replay on the tape.
expect field_at(play(init(0), "s4"), 136) == fork and field_at(play(init(0), "s5"), 136) == ball
expect restore(snapshot(play(init(0), "s4d5"))) == play(init(0), "s4d5")

## Second pass: no silent refusals - every dead control explains itself and
## leaves the tape untouched.
expect update(init(0), 1, "f").msg != "" and update(init(0), 1, "f").path == ""
expect update(init(0), 1, "c").msg != "" and update(init(0), 1, "z").msg != "" and update(init(0), 1, "tick").msg != ""
expect update(play(init(0), "s"), 1, "v").msg != "" and update(play(init(0), "s1"), 1, "1").msg != ""
expect update(play(init(0), repeat("w", 20)), 1, "w").msg != ""
expect update(play(init(0), "x"), 1, "s").msg != "" and update(play(init(0), "x"), 1, "s").path == "x"
expect Str.contains(update(init(0), 1, "bogus").msg, "ERROR: unknown command") and update(init(0), 1, "bogus").path == ""
expect Str.contains(view(update(init(0), 1, "bogus")), "ERROR: unknown command")
expect Str.contains(view(init(0)), "GOAL:") and Str.contains(view(init(0)), "DANGER:")
expect {
    capped = play(init(0), repeat("sw", 450))
    Str.count_utf8_bytes(capped.path) == 900 and update(capped, 1, "f").msg != "" and update(capped, 1, "next").msg != "" and update(capped, 1, "next").path == capped.path and Str.contains(view(capped), "Buttons: [reset]")
}

## Bracketed button tokens and mixed case canonicalise before the tape.
expect update(init(0), 1, "[down]") == update(init(0), 1, "s") and update(init(0), 1, "Down") == update(init(0), 1, "s")
expect field_at(update(play(init(0), "s"), 1, "[4]"), 136) == fork
expect update(play(init(0), "x.."), 1, "NEXT") == start(1, 1) and update(play(init(0), "sf"), 1, "[reset]") == init(0)
expect Str.contains(view(play(init(0), "x")), "Buttons: [tick] [retry] [reset]")

## Retry restores the pre-tip setup (not a wiped board), costs score on the
## next win, and round-trips through the snapshot via the r marker.
expect {
    lost = play(init(0), "sfx${beats(6)}")
    back = update(lost, 1, "retry")
    lost.phase == "lost" and placed(back) == 1 and back.path == "sfr" and back.tries == 1 and restore(snapshot(back)) == back
}
expect {
    won = play(init(0), route_zero)
    back = update(won, 1, "retry")
    again = play(back, "x${beats(32)}")
    placed(back) == 13 and again.phase == "won" and again.tries == 2 and points(again) == 1120 and restore(snapshot(again)) == again
}
expect restore("${snapshot(play(init(0), "x.."))}r") == init(0)

## Scoring and grade scale with level; records carry both additively.
expect {
    won = play(init(0), route_zero)
    grade(won) == "S" and points({ ..won, difficulty: 1 }) == 630 and points({ ..won, difficulty: 3 }) == 2010
}
expect grade(play(init(0), "x..")) == "D" and Str.contains(records(play(init(0), route_zero)), "\"grade\":\"S\"")
expect Str.contains(records(play(init(0), "sf")), "\"pieces\":1")

## Button-only path: the route_zero win pressed as verbatim Buttons: tokens
## (words for moves, f to cycle, x to tip, tick for each beat), plus a
## button-only loss. No typed tape keys anywhere.
expect {
    out = press(init(0), [
        ["down"], many_keys("f", 4), ["right"], many_keys("f", 3), ["down"], many_keys("f", 3),
        ["right"], many_keys("f", 5), many_keys("left", 3), ["up"], many_keys("f", 3), ["up"],
        many_keys("f", 5), many_keys("up", 2), many_keys("f", 4), ["left"], many_keys("f", 5),
        many_keys("right", 2), many_keys("f", 5), many_keys("right", 3), many_keys("f", 2),
        ["up"], many_keys("f", 5), many_keys("up", 4), many_keys("f", 3), ["left"],
        many_keys("f", 5), ["x"], many_keys("tick", 32),
    ])
    out.phase == "won" and points(out) == 1220 and out.path == play(init(0), route_zero).path
}
expect press(init(0), [["x"], many_keys("tick", 2)]).phase == "lost"

## Arcade-quarter second pass: reset cannot shed a spent tip. A lost (or
## won, or running) course reset fresh keeps tries on the legacy r tape, so
## rebuilding the identical winning setup scores as a second tip, grades
## below S, locks level, and round-trips through the unchanged snapshot.
expect {
    lost = play(init(0), "x..")
    back = update(lost, 1, "reset")
    again = play(back, route_zero)
    back.tries == 1 and back.path == "r" and placed(back) == 0 and restore(snapshot(back)) == back
        and update(back, 1, "v").msg != "" and again.phase == "won" and again.tries == 2
        and points(again) == 1120 and grade(again) == "A" and restore(snapshot(again)) == again
}
expect {
    running = play(init(0), "sfx")
    back = update(running, 1, "reset")
    back.tries == 1 and back.path == "r" and !back.running and restore(snapshot(back)) == back
}
## Loss eases, win escalates, both clamped; next never skips a live course.
expect update(play(start(0, 3), "x.."), 1, "next") == start(1, 2)
expect update(play(start(0, 1), "x.."), 1, "next") == start(1, 1)
expect update({ ..play(init(0), route_zero), difficulty: 3 }, 1, "next") == start(1, 3)
expect update(play(init(0), "sf"), 1, "next").msg != "" and update(play(init(0), "sf"), 1, "next").path == "sf"
## Junk (incl. hint/quit/empty/double-key) is ERROR and zero-change but msg,
## in every phase; it never enters the tape or snapshot.
expect {
    base = play(init(0), "sf")
    List.all(["bogus", "hint", "quit", "", "xx", " x", "[hint]"], |junk| {
        out = update(base, 1, junk)
        Str.starts_with(out.msg, "ERROR") and { ..out, msg: "" } == base and snapshot(out) == snapshot(base)
    })
}
expect {
    lost = play(init(0), "x..")
    out = update(lost, 1, "hint")
    Str.starts_with(out.msg, "ERROR") and { ..out, msg: "" } == lost
}
## Buttons are live-only: starter/rock/flag squares offer no placement,
## edges offer no move that way, the piece already laid is not re-offered,
## and clear only appears on a placed piece.
expect !Str.contains(view(init(0)), "[1]") and !Str.contains(view(init(0)), "[f]") and !Str.contains(view(init(0)), "[reset]")
expect Str.contains(view(play(init(0), "s")), "[1] [2] [3] [4] [5] [f] [x] [reset]") and !Str.contains(view(play(init(0), "s")), "[c]")
expect Str.contains(view(play(init(0), "s1")), "[2] [3] [4] [5] [f] [c] [z]") and !Str.contains(view(play(init(0), "s1")), "[1]")
expect !Str.contains(view(play(init(0), repeat("w", 20))), "[up]")
expect !Str.contains(view({ ..init(0), cursor: 24 }), "[1]") and !Str.contains(view({ ..init(0), cursor: 80 }), "[f]")
## SCORE/GRADE lines are always present; S is reachable by the known win,
## A by its repeat, B by an inefficient repeat, C/D by losses.
expect Str.contains(view(init(0)), "SCORE: 0 pts") and Str.contains(view(init(0)), "GRADE: -")
expect Str.contains(view(play(init(0), route_zero)), "GRADE: S") and Str.contains(view(play(init(0), "x..")), "GRADE: D")
expect grade({ ..play(init(0), route_zero), tries: 2, used: 24 }) == "B"
expect grade({ ..play(init(0), "x.."), field: List.set(play(init(0), "x..").field, 2, downed) ?? [] }) == "C"
## Snapshot forgery gains nothing: forged r markers only add penalty, and
## forged level/next/reset words do not replay to themselves.
expect restore("DT1102r").tries == 1 and restore("DT1102rr").tries == 2
expect restore("DT1102v") == init(0) and restore("DT1102next") == init(0) and restore("DT1102reset") == init(0)

# Pause freezes time.tick, suppresses wants, renders PAUSED, round-trips snapshot, and resumes cleanly.
expect {
    tipped = update(init(0), 1, "x")
    paused = update(tipped, 1, "p")
    after_tick = update(paused, 0, "{\"cap\":\"time.tick\",\"interval\":200,\"now\":200}")
    resumed = update(paused, 1, "resume")
    after_resume_tick = update(resumed, 0, "{\"cap\":\"time.tick\",\"interval\":200,\"now\":400}")
    paused.paused
    and wants(paused) == "{}"
    and after_tick.clock == paused.clock
    and Str.contains(view(paused), "PAUSED")
    and restore(snapshot(paused)).paused
    and restore(snapshot(paused)).clock == paused.clock
    and !resumed.paused
    and Str.contains(wants(resumed), "time.tick")
    and after_resume_tick.clock == resumed.clock + 1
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
