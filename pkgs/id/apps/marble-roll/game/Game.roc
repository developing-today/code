import lib.RocCap
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

# Marble Roll: tilt a marble down a seeded course to the goal.
#
# The course is a heightfield: a winding track of floor tiles that steps
# down from height 3 to 0, with checkpoints along it and the goal at the far
# end. Rims hold the marble on the track; open edges let it fall. On Normal
# and Hard a two-tile gap is crossed by a moving platform that carries the
# marble when it moves.
#
# Positions and speeds are whole numbers in sixteenths of a tile. Each beat
# the tilt adds 1 to the speed on each tilted axis, friction takes an
# eighth, and the speed is capped at 8. A step down is fine, but a step up
# or a rim bounces the marble back at half speed, one axis at a time. A
# fall puts the marble back on the last checkpoint, still and level.
Model : {
    refused_caps : List(Str),
    seed : U64, difficulty : U64, kind : List(U64), height : List(U64), gap : List(U64), length : U64, start : U64, check : U64,
    x : I64, y : I64, vx : I64, vy : I64, tx : I64, ty : I64, clock : U64, falls : U64, banked : U64, brakes : U64, visited : List(U64), running : Bool, paused : Bool, phase : Str, path : Str, notice : Str,
    wave : U64, carry_score : U64, endless : Bool,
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
columns = 20

rows : U64
rows = 9

unit : I64
unit = 16

top_speed : I64
top_speed = 8

## Tile codes. An open edge becomes a hole once the course is built.
hole : U64
hole = 0

ground : U64
ground = 1

rim : U64
rim = 2

checkpoint : U64
checkpoint = 3

goal : U64
goal = 4

track : U64
track = 5

open_edge : U64
open_edge = 6

## Division that drops the fraction toward zero for either sign.
cut : I64, I64 -> I64
cut = |a, d| if a < 0 { 0 - ((0 - a) / d) } else { a / d }

clamp : I64 -> I64
clamp = |v| if v > top_speed { top_speed } else if v < 0 - top_speed { 0 - top_speed } else { v }

## ---- the course ----------------------------------------------------------------

## Edges: 0 all rims, 1 half rims and half open, 2 all open.
edges : U64 -> U64
edges = |difficulty| difficulty - 1

## How many beats the platform waits at each end of its gap.
period : U64 -> U64
period = |difficulty| if difficulty == 1 { 12 } else if difficulty == 2 { 10 } else { 7 }

Walk : { rng : U64, x : U64, y : U64, cells : List(U64) }

## Heads right a run of 2 to 4 tiles, then up or down up to 3, until it
## nears the right side.
climb : Walk, I64 -> Walk
climb = |w, dy|
    if dy == 0 { w }
    else {
        ny = if dy > 0 { w.y + 1 } else { w.y - 1 }
        if (dy < 0 and w.y <= 1) or (dy > 0 and w.y + 2 >= rows) { w }
        else { climb({ ..w, y: ny, cells: List.append(w.cells, ny * columns + w.x) }, if dy > 0 { dy - 1 } else { dy + 1 }) }
    }

stride : Walk, U64 -> Walk
stride = |w, left|
    if left == 0 { w }
    else if w.x < columns - 2 { stride({ ..w, x: w.x + 1, cells: List.append(w.cells, w.y * columns + w.x + 1) }, left - 1) }
    else { stride(w, left - 1) }

wander : Walk -> Walk
wander = |w|
    if w.x >= columns - 2 { w }
    else {
        run = Rng.park_miller_sample(w.rng, 3)
        ran = stride({ ..w, rng: run.rng }, run.index + 2)
        if ran.x >= columns - 2 { ran }
        else {
            turn = Rng.park_miller_sample(ran.rng, 7)
            wander(climb({ ..ran, rng: turn.rng }, turn.index.to_i64_wrap() - 3))
        }
    }

Rimming : { rng : U64, kind : List(U64) }

neighbours : U64 -> List(U64)
neighbours = |c| {
    x = c % columns
    y = c / columns
    east = if x + 1 < columns { [c + 1] } else { [] }
    west = if x > 0 { [c - 1] } else { [] }
    south = if y + 1 < rows { [c + columns] } else { [] }
    north = if y > 0 { [c - columns] } else { [] }
    List.concat(List.concat(east, west), List.concat(south, north))
}

rim_one : U64, Rimming, U64 -> Rimming
rim_one = |difficulty, acc, q|
    if (List.get(acc.kind, q) ?? 1) != hole { acc }
    else if edges(difficulty) == 0 { { ..acc, kind: List.set(acc.kind, q, rim) ?? acc.kind } }
    else if edges(difficulty) == 1 {
        r = Rng.park_miller_sample(acc.rng, 2)
        { rng: r.rng, kind: List.set(acc.kind, q, if r.index == 0 { rim } else { open_edge }) ?? acc.kind }
    } else { { ..acc, kind: List.set(acc.kind, q, open_edge) ?? acc.kind } }

cell_of : List(U64), U64 -> U64
cell_of = |cells, i| List.get(cells, i) ?? missing

## The platform's gap: two tiles of a straight level stretch in the middle
## third of the track.
find_gap : List(U64), List(U64), List(U64) -> List(U64)
find_gap = |cells, kind, height| {
    n = List.len(cells)
    tries = List.keep_if(RocList.indices(2 * n / 3), |i| i >= n / 3)
    fits = List.keep_if(tries, |i| {
        a = cell_of(cells, i)
        b = cell_of(cells, i + 1)
        c = cell_of(cells, i + 2)
        a / columns == b / columns and b / columns == c / columns and (List.get(kind, b) ?? 0) == ground and (List.get(kind, c) ?? 0) == ground
        and (List.get(height, a) ?? 0) == (List.get(height, c) ?? 9)
    })
    match List.first(fits) {
        Ok(i) => [cell_of(cells, i + 1), cell_of(cells, i + 2)]
        Err(_) => []
    }
}

Laying : { kind : List(U64), height : List(U64), level : U64 }

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    first_cell = (rows / 2) * columns + 1
    walked = wander({ rng: s + 1, x: 1, y: rows / 2, cells: [first_cell] })
    cells = walked.cells
    n = List.len(cells)
    blank = List.repeat(0, columns * rows)
    laid = List.fold(List.map_with_index(cells, |c, i| { c, i }), { kind: blank, height: blank, level: 3 }, |acc, e| {
        lv = if e.i > 0 and e.i % 6 == 0 and acc.level > 0 { acc.level - 1 } else { acc.level }
        code = if e.i > 0 and e.i % 8 == 0 and e.i + 3 < n { checkpoint } else { ground }
        { kind: List.set(acc.kind, e.c, code) ?? acc.kind, height: List.set(acc.height, e.c, lv) ?? acc.height, level: lv }
    })
    ends = List.set(List.set(laid.kind, first_cell, checkpoint) ?? laid.kind, cell_of(cells, n - 1), goal) ?? laid.kind
    rimmed = List.fold(cells, { rng: walked.rng, kind: ends }, |acc, c| List.fold(neighbours(c), acc, |inner, q| rim_one(difficulty, inner, q)))
    level_kind = List.map(rimmed.kind, |k| if k == open_edge { hole } else { k })
    gap = if difficulty == 1 { [] } else { find_gap(cells, level_kind, laid.height) }
    kind = List.map_with_index(level_kind, |k, c| if List.any(gap, |g| g == c) { track } else { k })
    centre_x = (first_cell % columns).to_i64_wrap() * unit + 8
    centre_y = (first_cell / columns).to_i64_wrap() * unit + 8
    {
        refused_caps: [],
        seed: s, difficulty, kind, height: laid.height, gap, length: n, start: first_cell, check: first_cell,
        x: centre_x, y: centre_y, vx: 0, vy: 0, tx: 0, ty: 0, clock: 0, falls: 0, banked: 0, brakes: 0, visited: [first_cell], running: Bool.False, paused: Bool.False, phase: "in_progress", path: "", notice: "",
        wave: 1, carry_score: 0, endless: Bool.False,
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- rolling -------------------------------------------------------------------

par : Model -> U64
par = |m| 4 * m.length

## The clock is the lose condition, and it tightens with the level: Easy
## allows five pars, Normal four, Hard three. (A flat 600 made losing
## nearly impossible next to a par under 100.)
deadline : Model -> U64
deadline = |m| {
    factor = if m.difficulty == 1 { 5 } else if m.difficulty == 2 { 4 } else { 3 }
    base = par(m) * factor
    tighten = if m.wave <= 1 { 0 } else { (m.wave - 1) * 16 }
    if base > par(m) + tighten { base - tighten } else { par(m) }
}

ticks_left : Model -> U64
ticks_left = |m| if m.clock >= deadline(m) { 0 } else { deadline(m) - m.clock }

lift_at : Model, U64 -> U64
lift_at = |m, t| if List.is_empty(m.gap) { missing } else { List.get(m.gap, (t / period(m.difficulty)) % 2) ?? missing }

tile : I64, I64 -> U64
tile = |px, py|
    if px < 0 or py < 0 or px >= columns.to_i64_wrap() * unit or py >= rows.to_i64_wrap() * unit { missing }
    else { (py / unit).to_u64_wrap() * columns + (px / unit).to_u64_wrap() }

kind_at : Model, U64 -> U64
kind_at = |m, c| List.get(m.kind, c) ?? hole

height_at : Model, U64 -> U64
height_at = |m, c| List.get(m.height, c) ?? 0

## Rims, walls and higher ground stop the marble.
blocked : Model, U64, U64 -> Bool
blocked = |m, from_tile, to_tile|
    if to_tile == missing { Bool.True }
    else {
        k = kind_at(m, to_tile)
        k == rim or ((k == ground or k == checkpoint or k == goal) and height_at(m, to_tile) > height_at(m, from_tile))
    }

centre : U64 -> I64
centre = |cell| cell.to_i64_wrap() * unit + 8

tick : Model -> Model
tick = |m|
    if m.paused { m } else {
    t = m.clock
    here = tile(m.x, m.y)
    p0 = lift_at(m, t)
    p1 = lift_at(m, t + 1)
    vx0 = clamp(m.vx + m.tx - cut(m.vx + m.tx, 8))
    vy0 = clamp(m.vy + m.ty - cut(m.vy + m.ty, 8))
    across = tile(m.x + vx0, m.y)
    x_hit = blocked(m, here, across) and across != here
    nx0 = if x_hit { m.x } else { m.x + vx0 }
    vx = if x_hit { 0 - cut(vx0, 2) } else { vx0 }
    mid = tile(nx0, m.y)
    down = tile(nx0, m.y + vy0)
    y_hit = blocked(m, mid, down) and down != mid
    ny0 = if y_hit { m.y } else { m.y + vy0 }
    vy = if y_hit { 0 - cut(vy0, 2) } else { vy0 }
    c0 = tile(nx0, ny0)
    carried = p0 != missing and c0 == p0 and p1 != p0
    shift_x = if carried { ((p1 % columns).to_i64_wrap() - (p0 % columns).to_i64_wrap()) * unit } else { 0 }
    shift_y = if carried { ((p1 / columns).to_i64_wrap() - (p0 / columns).to_i64_wrap()) * unit } else { 0 }
    c = if carried { p1 } else { c0 }
    k = kind_at(m, c)
    beat_notice =
        if carried { "The platform carries you across." }
        else if x_hit or y_hit { "Bounced off a rim or a step up." }
        else { m.notice }
    rolled = { ..m, x: nx0 + shift_x, y: ny0 + shift_y, vx, vy, clock: t + 1, notice: beat_notice }
    landed =
        if k == hole or (k == track and c != p1) {
            { ..rolled, falls: m.falls + 1, x: centre(m.check % columns), y: centre(m.check / columns), vx: 0, vy: 0, tx: 0, ty: 0, notice: "Fell! Back on the last checkpoint, -100 pts, clock still running." }
        } else if k == checkpoint {
            if List.contains(m.visited, c) {
                if c == m.check { rolled } else { { ..rolled, check: c, notice: "Checkpoint set (already banked)." } }
            } else { { ..rolled, check: c, banked: m.banked + 150, visited: List.append(m.visited, c), notice: "Checkpoint banked +150 pts." } }
        }
        else if k == goal {
            if m.endless {
                earned = points({ ..rolled, phase: "won" })
                next_w = m.wave + 1
                next_diff = if m.difficulty + m.wave > 3 { 3 } else { m.difficulty + m.wave }
                fresh = start(m.seed + m.wave, next_diff)
                { ..fresh, seed: m.seed, difficulty: m.difficulty, wave: next_w, carry_score: earned, endless: Bool.True, running: Bool.True, path: m.path, notice: "Course ${m.wave.to_str()} cleared! Endless wave ${next_w.to_str()} (score ${earned.to_str()}, faster clock)." }
            } else {
                { ..rolled, phase: "won" }
            }
        }
        else { rolled }
    if landed.phase == "in_progress" and landed.clock >= deadline(m) { { ..landed, phase: "lost" } } else { landed }
}

## ---- play ----------------------------------------------------------------------

## w, a, s and d tilt the course; x levels it. The first tilt starts the
## clock (x on an already-level course does not: it used to start an idle
## run that could only lose). b brakes: it halves the speed at once for
## 10 pts, so an overshoot can be caught without levelling and waiting for
## friction, but leaning on it is not free. A press that changes nothing
## is not recorded, so leaning on a key cannot fill the tape and freeze
## the run; beats are always processed, so the clock always ends it.
## Every refusal sets a notice instead of failing silently, and the view's
## Buttons row lists exactly the labels that do something right now.
## reset keeps the seed AND the level; n (after a win) moves to the next
## seed one level harder, capped at Hard. Uppercase spellings are aliases
## for the same lowercase commands the Buttons row shows.
normalize_key : Str -> Str
normalize_key = |key|
    if key == "W" { "w" }
    else if key == "A" { "a" }
    else if key == "S" { "s" }
    else if key == "D" { "d" }
    else if key == "X" { "x" }
    else if key == "B" { "b" }
    else if key == "V" { "v" }
    else if key == "N" { "n" }
    else if key == "P" { "p" }
    else if key == "Pause" or key == "PAUSE" { "pause" }
    else if key == "Resume" or key == "RESUME" { "resume" }
    else if key == "Reset" or key == "RESET" { "reset" }
    else if key == "e" or key == "E" or key == "endless" or key == "Endless" or key == "ENDLESS" { "e" }
    else { key }

refuse : Model, Str -> Model
refuse = |m, msg| { ..m, notice: msg }

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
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
id_raw_update = |m, _pid, raw_key| {
    key = normalize_key(raw_key)
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "e" {
        if m.phase == "won" {
            earned = points(m)
            next_w = m.wave + 1
            next_diff = if m.difficulty + m.wave > 3 { 3 } else { m.difficulty + m.wave }
            fresh = start(m.seed + m.wave, next_diff)
            { ..fresh, seed: m.seed, difficulty: m.difficulty, wave: next_w, carry_score: earned, endless: Bool.True, running: Bool.True, path: "${m.path}e", notice: "Endless wave ${next_w.to_str()}! Score ${earned.to_str()} carried." }
        } else if m.phase == "in_progress" {
            { ..m, endless: !m.endless, path: "${m.path}e", notice: if !m.endless { "Endless mode ON: reaching G launches the next faster course." } else { "Endless mode OFF." } }
        } else {
            refuse(m, "Run lost: reset retries this course.")
        }
    }
    else if key == "n" {
        if m.phase == "won" { start(m.seed + 1, if m.difficulty < 3 { m.difficulty + 1 } else { 3 }) }
        else if m.phase == "lost" { refuse(m, "That run is lost: reset retries this course, then v can change the level.") }
        else { refuse(m, "n unlocks only after you reach G.") }
    }
    else if m.phase == "won" { refuse(m, "Run won: n for the next, harder course, or reset to replay this one.") }
    else if m.phase != "in_progress" { refuse(m, "Run lost: reset retries this course.") }
    else if key == "p" {
        if m.paused { { ..m, paused: Bool.False, notice: "Resumed." } }
        else { { ..m, paused: Bool.True, notice: "Paused. p or resume continues, reset retries." } }
    }
    else if key == "pause" {
        if m.paused { refuse(m, "Already paused: p or resume continues.") }
        else { { ..m, paused: Bool.True, notice: "Paused. p or resume continues, reset retries." } }
    }
    else if key == "resume" {
        if m.paused { { ..m, paused: Bool.False, notice: "Resumed." } }
        else { refuse(m, "Not paused: tilt with w, a, s or d.") }
    }
    else if m.paused {
        if RocCap.is_beat(key) { refuse(m, "Paused: clock frozen. p or resume continues.") }
        else { refuse(m, "Paused: p or resume continues, reset retries.") }
    }
    else if RocCap.is_beat(key) {
        if m.running {
            ticked = tick({ ..m, path: if Str.count_utf8_bytes(m.path) < max_path { "${m.path}." } else { m.path } })
            if Str.count_utf8_bytes(m.path) >= max_path and ticked.phase == "in_progress" and ticked.notice == m.notice {
                refuse(ticked, "Tape full: beats and reset still work, new tilts are not recorded.")
            } else { ticked }
        } else { refuse(m, "Nothing is rolling yet: tilt with w, a, s or d first.") }
    }
    else if !(List.contains(["w", "a", "s", "d", "x", "b", "v"], key)) { refuse(m, "Unknown command. Type a label from the Buttons row exactly.") }
    else if Str.count_utf8_bytes(m.path) >= max_path { refuse(m, "Tape full: beats and reset still work, new tilts are not recorded.") }
    else if key == "v" {
        if m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
        else { refuse(m, "v changes the level only before the first tilt: reset first.") }
    }
    else if key == "b" {
        if m.vx == 0 and m.vy == 0 { refuse(m, "Already still: b has nothing to brake.") }
        else { { ..m, vx: cut(m.vx, 2), vy: cut(m.vy, 2), brakes: m.brakes + 1, running: Bool.True, path: "${m.path}b", notice: "Braked, -10 pts." } }
    }
    else if key == "x" {
        if m.tx == 0 and m.ty == 0 { refuse(m, "Already level: tilt with w, a, s or d.") }
        else { { ..m, tx: 0, ty: 0, running: Bool.True, path: "${m.path}x", notice: "Course level: friction will slow the marble." } }
    }
    else if key == "a" {
        if m.tx == -1 { refuse(m, "Already tilting left.") }
        else { { ..m, tx: -1, running: Bool.True, path: "${m.path}a", notice: "Tilting left." } }
    }
    else if key == "d" {
        if m.tx == 1 { refuse(m, "Already tilting right.") }
        else { { ..m, tx: 1, running: Bool.True, path: "${m.path}d", notice: "Tilting right." } }
    }
    else if key == "w" {
        if m.ty == -1 { refuse(m, "Already tilting up.") }
        else { { ..m, ty: -1, running: Bool.True, path: "${m.path}w", notice: "Tilting up." } }
    }
    else if key == "s" {
        if m.ty == 1 { refuse(m, "Already tilting down.") }
        else { { ..m, ty: 1, running: Bool.True, path: "${m.path}s", notice: "Tilting down." } }
    }
    else { refuse(m, "Unknown command. Type a label from the Buttons row exactly.") }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

wave_beat_ms : U64 -> U64
wave_beat_ms = |wave| {
    drop = if wave <= 1 { 0 } else { (wave - 1) * 10 }
    if drop >= 55 { 65 } else { 120 - drop }
}

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.running and !m.paused and m.phase == "in_progress", wave_beat_ms(m.wave))

## A finish scores 1000, plus 5 for every beat under par or less 2 for every
## beat over, plus banked checkpoints, less 100 for every fall and 10 for
## every brake.
points : Model -> U64
points = |m|
    if m.phase != "won" { m.carry_score }
    else {
        timed = if m.clock <= par(m) { 1000 + 5 * (par(m) - m.clock) } else if 2 * (m.clock - par(m)) >= 1000 { 0 } else { 1000 - 2 * (m.clock - par(m)) }
        total = m.carry_score + timed + m.banked
        penalties = 100 * m.falls + 10 * m.brakes
        if penalties >= total { 0 } else { total - penalties }
    }

## Live arcade score while rolling, so every beat, fall and brake shows at
## once; the finish points above replace it on the win, and a loss is 0.
live_points : Model -> U64
live_points = |m| {
    spent = m.clock + 100 * m.falls + 10 * m.brakes
    if m.phase == "won" { points(m) }
    else if m.phase == "lost" { m.carry_score }
    else if spent >= 500 + m.banked { m.carry_score }
    else { m.carry_score + 500 + m.banked - spent }
}

## Finish grade from pace and falls alone; a loss always shows F.
grade : Model -> Str
grade = |m|
    if m.falls == 0 and m.clock <= par(m) { "S" }
    else if m.falls <= 1 and 2 * m.clock <= 3 * par(m) { "A" }
    else if m.falls <= 3 and m.clock <= 2 * par(m) { "B" }
    else if m.clock <= 3 * par(m) { "C" }
    else { "D" }

grade_shown : Model -> Str
grade_shown = |m| if m.phase == "won" { grade(m) } else if m.phase == "lost" { "F" } else { "-" }

speed : Model -> I64
speed = |m| I64.abs(m.vx) + I64.abs(m.vy)

goal_arrow : Model -> Str
goal_arrow = |m| {
    goals = of_kind(m, goal)
    g = List.first(goals) ?? tile(m.x, m.y)
    dx = (g % columns).to_i64_wrap() - (tile(m.x, m.y) % columns).to_i64_wrap()
    dy = (g / columns).to_i64_wrap() - (tile(m.x, m.y) / columns).to_i64_wrap()
    if dx == 0 and dy == 0 { "on the goal" }
    else if I64.abs(dx) >= I64.abs(dy) { if dx > 0 { "goal east" } else { "goal west" } }
    else if dy > 0 { "goal south" } else { "goal north" }
}

## ---- view ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

## Floor shows its height, # a rim, C a checkpoint, G the goal, = the moving
## platform, - the open platform track under it and O the marble. Rows are
## skewed for an isometric look.
glyph : Model, U64 -> Str
glyph = |m, c| {
    k = kind_at(m, c)
    if c == tile(m.x, m.y) { "O" }
    else if c == lift_at(m, m.clock) { "=" }
    else if k == ground { height_at(m, c).to_str() }
    else if k == rim { "#" }
    else if k == checkpoint { "C" }
    else if k == goal { "G" }
    else if k == track { "-" }
    else { " " }
}

course : Model -> Str
course = |m| Str.join_with(List.map(RocList.indices(rows), |y| {
    lead = Str.join_with(List.repeat(" ", rows - 1 - y), "")
    "${lead}${Str.join_with(List.map(RocList.indices(columns), |x| glyph(m, y * columns + x)), "")}"
}), "\n")

tilt_name : Model -> Str
tilt_name = |m| {
    ns = if m.ty < 0 { "up" } else if m.ty > 0 { "down" } else { "" }
    ew = if m.tx < 0 { "left" } else if m.tx > 0 { "right" } else { "" }
    if ns == "" and ew == "" { "level" } else if ns == "" { ew } else if ew == "" { ns } else { "${ns} and ${ew}" }
}

headline : Model -> Str
headline = |m|
    if m.phase == "won" { "Goal! ${points(m).to_str()} pts, grade ${grade(m)}. n takes the next seed one level harder (Hard stays Hard); reset replays this course." }
    else if m.phase == "lost" { "Out of time at tick ${deadline(m).to_str()}: grade F, 0 pts. reset retries this seed and level." }
    else if m.notice != "" { m.notice }
    else if m.clock == 0 { "Seed ${m.seed.to_str()} on ${level(m)}. Tilt with w, a, s or d to start rolling; v changes the level first." }
    else { "Rolling. b brakes for 10 pts, x levels the course." }

goal_line : Model -> Str
goal_line = |m| {
    banked_count = m.banked / 150
    total_count = List.len(of_kind(m, checkpoint))
    "GOAL: roll O onto G before tick ${deadline(m).to_str()} (par ${par(m).to_str()}; S is no falls at or under par). Checkpoints banked ${banked_count.to_str()}/${total_count.to_str()} at +150 each, once."
}

danger_line : Model -> Str
danger_line = |m|
    if m.phase == "in_progress" and speed(m) >= 10 { "DANGER: too fast (speed ${speed(m).to_str()}) - b brakes, x levels, and an open edge drops you to the last checkpoint." }
    else if List.is_empty(m.gap) { "DANGER: rims bounce you back at half speed, and the clock is fatal - tick ${deadline(m).to_str()} is an F." }
    else { "DANGER: open edges and the - platform track drop you to the last checkpoint (-100 pts, clock keeps running); = carries you only while you stand on it, and tick ${deadline(m).to_str()} is an F." }

only_button : Bool, Str -> List(Str)
only_button = |shown, label| if shown { [label] } else { [] }

## Verbatim, state-aware: every label is a typed command that does
## something in this exact state, so button-only play always works. A
## direction already tilted, x on a level course and b at rest are left
## out rather than shown dead.
buttons : Model -> Str
buttons = |m| {
    labels =
        if m.phase == "won" { ["n", "reset"] }
        else if m.phase != "in_progress" { ["reset"] }
        else if m.paused { ["resume", "reset"] }
        else {
            List.concat(only_button(m.ty != -1, "w"),
                List.concat(only_button(m.tx != -1, "a"),
                    List.concat(only_button(m.ty != 1, "s"),
                        List.concat(only_button(m.tx != 1, "d"),
                            List.concat(only_button(m.tx != 0 or m.ty != 0, "x"),
                                List.concat(only_button(speed(m) > 0, "b"),
                                    List.concat(only_button(m.path == "", "v"), ["reset"])))))))
        }
    "Buttons: ${Str.join_with(List.map(labels, |label| "[${label}]"), " ")}"
}

view : Model -> Str
view = |m| {
    paused_tag = if m.paused { "  PAUSED" } else { "" }
    status = "Tilt ${tilt_name(m)}  Falls ${m.falls.to_str()}  Banked ${m.banked.to_str()}  Par ${par(m).to_str()}  Speed ${speed(m).to_str()}  ${goal_arrow(m)}  Live ${live_points(m).to_str()}  Left ${ticks_left(m).to_str()}  Grade ${grade_shown(m)}"
    controls_line = "Controls: w/a/s/d tilt, x level, b brake, v level, p pause, reset"
    "MARBLE ROLL  ${level(m)}  seed ${m.seed.to_str()}  tick ${m.clock.to_str()}/${deadline(m).to_str()}  ${live_points(m).to_str()} pts${paused_tag}\n${goal_line(m)}\n${danger_line(m)}\n${status}\n${course(m)}\n${headline(m)}\n${buttons(m)}\n${controls_line}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(if m.difficulty <= 1 { "easy" } else if m.difficulty == 2 { "normal" } else { "hard" }))

id_raw_records : Model -> Str
id_raw_records = |m| {
    ar_lvl = level(m)
    ar_pts = points(m).to_str()
    ar_summary = "Marble Roll ${m.phase} on ${ar_lvl}, ${ar_pts} points"
    ar_result = "{\"app_id\":\"marble-roll\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${ar_pts},\"outcome\":\"${m.phase}\",\"leaderboard_eligible\":true,\"level\":\"${ar_lvl}\",\"difficulty\":${m.difficulty.to_str()},\"ticks\":${m.clock.to_str()},\"falls\":${m.falls.to_str()},\"summary\":\"${ar_summary}\"}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"score\":${ar_pts},\"p1\":${ar_pts},\"falls\":${m.falls.to_str()},\"par\":${par(m).to_str()},\"ticks\":${m.clock.to_str()},\"banked\":${m.banked.to_str()},\"brakes\":${m.brakes.to_str()},\"deadline\":${deadline(m).to_str()},\"app_result\":${ar_result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every tilt and
# beat, so restore rebuilds the course and replays the run. The format is
# unchanged from the first version, so a legacy snapshot restores to the
# same run and re-snapshots byte-identically; a forged tape whose keys do
# not replay to exactly itself (dead presses, n/reset/v smuggled in, a
# level outside 1-3) fails the round-trip and falls back to seed 0. Only
# the transient refusal notice is not stored: it is feedback, not state,
# and the snapshot bytes are the same with or without it.
snapshot : Model -> Str
snapshot = |m| Tape.write("MR1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "MR1", { seeds: seed_count, levels: 3, budget: max_path }, start, tape_key, snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

of_kind : Model, U64 -> List(U64)
of_kind = |m, code| List.keep_if(RocList.indices(columns * rows), |c| kind_at(m, c) == code)

## Seed 0 on Normal, timed across the platform.
route_zero : Str
route_zero = "ds.x.dw.xd.s.xd.a..s.xs.d.a.d..w.xd....w..xd.xw..x.d.x.d.x................d.w.xd.a.d....w.....a."

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.clock == 58 and out.falls == 0 and out.banked == 300 and points(out) == 1470 and out.check == 154 and restore(snapshot(out)) == out
}
expect {
    m = init(0)
    m.length == 23 and m.gap == [147, 148] and m.start == 81 and of_kind(m, checkpoint) == [81, 146, 154] and of_kind(m, goal) == [118]
    and List.len(of_kind(m, rim)) == 26 and List.fold(m.height, 0, |sum, h| sum + h) == 36 and par(m) == 92
}
expect List.is_empty(start(0, 1).gap) and List.len(of_kind(start(0, 1), rim)) == 44 and List.is_empty(of_kind(start(0, 3), rim))
expect start(0, 3).gap == [147, 148] and init(5).length == 21 and of_kind(init(5), goal) == [158] and init(37).gap == [148, 149]
expect {
    out = play(init(0), "d.....")
    out.x == 39 and out.y == 72 and out.vx == 5 and out.vy == 0 and out.clock == 5
}
expect {
    out = play(init(0), "w.....")
    out.x == 24 and out.y == 67 and out.vy == 1 and out.falls == 0
}
expect {
    out = play(init(0), "a....")
    out.x == 18 and out.vx == 2
}
expect play(init(0), "dx...").x == 24 and play(init(0), ".").path == ""
expect play(init(0), "dv").difficulty == 2 and update(init(0), 1, "v").difficulty == 3
expect restore("MR1") == init(0) and restore("MR1994") == init(0) and restore("MR1992") == init(89) and restore("XX1102") == init(0)
expect {
    out = play(init(0), route_zero)
    refused = update(out, 1, "x")
    refused.phase == "won" and refused.clock == out.clock and refused.path == out.path and Str.contains(refused.notice, "n for the next")
    and update(out, 1, "tick").phase == "won" and wants(out) == wants(init(0)) and grade(out) == "S" and buttons(out) == "Buttons: [n] [reset]"
}
expect Str.contains(view(init(0)), "Tilt level  Falls 0  Banked 0  Par 92")
expect Str.contains(records(play(init(0), route_zero)), "\"p1\":1470")
## n escalates: the next seed is one level harder, capped at Hard, and n
## before a win is a noticed refusal, not a silent no-op or a free skip.
expect {
    next = update(play(init(0), route_zero), 1, "n")
    capped = update({ ..play(init(0), route_zero), difficulty: 3 }, 1, "n")
    early = update(init(0), 1, "n")
    next.seed == 1 and next.difficulty == 3 and capped.seed == 1 and capped.difficulty == 3
    and early.seed == 0 and early.difficulty == 2 and early.path == "" and Str.contains(early.notice, "unlocks")
}
## Brake halves speed at once for 10 pts; leaning on a tilt key records
## nothing extra and says so.
expect {
    fast = play(init(0), "d.....")
    braked = play(init(0), "d.....b")
    fast.vx == 5 and braked.vx == 2 and braked.x == fast.x and braked.brakes == 1 and live_points(braked) == 485
    and play(init(0), "dd").path == "d" and Str.contains(play(init(0), "dd").notice, "Already tilting right")
    and play(init(0), "xx").path == "" and live_points(fast) == 495 and speed(fast) == 5
}
## A full tape can no longer freeze the run: beats still run the clock out.
expect {
    full = { ..play(init(0), "d"), path: Str.join_with(List.repeat("d", max_path), "") }
    play(full, Str.join_with(List.repeat(".", deadline(full)), "")).phase == "lost"
    and Str.contains(update(full, 1, "a").notice, "Tape full")
}
## Buttons are verbatim typed commands and state-aware: nothing dead is
## shown, and the win route above is a sequence of these labels plus beats.
expect buttons(init(0)) == "Buttons: [w] [a] [s] [d] [v] [reset]"
expect buttons(play(init(0), "d")) == "Buttons: [w] [a] [s] [x] [reset]"
expect buttons(play(init(0), "d.....")) == "Buttons: [w] [a] [s] [x] [b] [reset]"
expect {
    text = view(init(0))
    Str.contains(text, "GOAL: roll O onto G before tick 368 (par 92")
    and Str.contains(text, "DANGER: open edges")
    and Str.contains(text, "Buttons: [w] [a] [s] [d] [v] [reset]")
    and !(Str.contains(text, "WASD"))
}
## Every refusal is noticed and changes nothing else; x no longer starts
## an idle clock, and uppercase spellings drive the same commands.
expect {
    idle_x = update(init(0), 1, "x")
    idle_x.running == Bool.False and idle_x.path == "" and Str.contains(idle_x.notice, "Already level")
    and Str.contains(update(init(0), 1, "b").notice, "Already still")
    and Str.contains(update(play(init(0), "d"), 1, "v").notice, "before the first tilt")
    and Str.contains(update(init(0), 1, "jump").notice, "Unknown command")
    and Str.contains(update(init(0), 1, "tick").notice, "Nothing is rolling")
    and update(init(0), 1, "W").ty == -1 and update(play(init(0), "d.."), 1, "Reset").clock == 0
}
## reset preserves the setup (seed and level); v then cycles from there.
expect {
    hard_run = play(start(0, 3), "d..")
    restarted = update(hard_run, 1, "reset")
    restarted.seed == 0 and restarted.difficulty == 3 and restarted.clock == 0 and restarted.path == ""
    and update(restarted, 1, "v").difficulty == 1
}
## Lose to completion with button labels plus beats: tilt east and let the
## deadline (four pars on Normal) run out. Grade F, no points, only reset
## is offered, and reset retries the same seed and level.
expect {
    lost = play(init(0), "d${Str.join_with(List.repeat(".", deadline(init(0))), "")}")
    lost.phase == "lost" and lost.clock == 368 and grade_shown(lost) == "F" and live_points(lost) == 0
    and buttons(lost) == "Buttons: [reset]"
    and Str.contains(update(lost, 1, "d").notice, "reset retries")
    and update(lost, 1, "reset").difficulty == 2 and update(lost, 1, "reset").seed == 0
    and restore(snapshot(lost)) == lost
}
## Legacy snapshots restore and re-snapshot byte-identically; forged tapes
## (dead repeat presses, smuggled n/reset, impossible level) fall back.
expect {
    legacy = restore("MR1102d.....")
    snapshot(legacy) == "MR1102d....." and legacy.clock == 5 and legacy.difficulty == 2
    and restore("MR1102dd") == init(0) and restore("MR1102n") == init(0)
    and restore("MR1102reset") == init(0) and restore("MR1109") == init(0)
}
## Pause freezes ticks and beat subscriptions; resume and p unpause cleanly.
expect {
    rolling = play(init(0), "d..")
    paused_m = update(rolling, 1, "pause")
    toggled = update(rolling, 1, "P")
    resumed = update(paused_m, 1, "resume")
    untoggled = update(toggled, 1, "p")
    frozen = update(paused_m, 1, "tick")
    paused_m.paused
    and toggled.paused
    and !resumed.paused
    and !untoggled.paused
    and paused_m.path == rolling.path
    and tick(paused_m) == paused_m
    and frozen.clock == rolling.clock
    and Str.contains(frozen.notice, "Paused")
    and !Str.contains(wants(paused_m), "time.tick")
    and Str.contains(wants(rolling), "time.tick:120")
    and buttons(paused_m) == "Buttons: [resume] [reset]"
    and Str.contains(view(paused_m), "PAUSED")
    and Str.contains(view(init(0)), "Controls:")
    and update(paused_m, 1, "reset").paused == Bool.False
}

# Endless mode auto-advances past goal without stopping on "won", banking score and escalating tick speed & deadline.
expect {
    e0 = update(init(0), 1, "endless")
    e2 = play(e0, route_zero)
    e0.endless
        and e2.phase == "in_progress"
        and e2.wave == 2
        and points(e2) == 1470
        and wave_beat_ms(e2.wave) < wave_beat_ms(1)
        and Str.contains(wants(e2), "time.tick:110")
        and restore(snapshot(e2)) == e2
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:110 in wants without crashing,
# and records() emits dynamic Cohort fields matching selected difficulty.
expect {
    m_active = update(init(1), 1, "d")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:110\",\"ok\":false,\"error\":\"cap_denied\"}")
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


expect {
    ar_init_rec = records(init(0))
    ar_won_rec = records(play(init(0), route_zero))
    Str.contains(ar_init_rec, "\"app_result\"")
    and Str.contains(ar_init_rec, "\"app_id\":\"marble-roll\"")
    and Str.contains(ar_init_rec, "\"result_kind\":\"completion\"")
    and Str.contains(ar_init_rec, "\"outcome\":\"in_progress\"")
    and Str.contains(ar_init_rec, "\"leaderboard_eligible\":true")
    and Str.contains(ar_won_rec, "\"outcome\":\"won\"")
    and Str.contains(ar_won_rec, "\"score\":1470")
}
