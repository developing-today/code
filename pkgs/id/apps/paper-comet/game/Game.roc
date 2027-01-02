import lib.RocNum
import lib.RocCap
import lib.RocJson
import primitives.OptionalCap
import primitives.Cohort

# Paper Comet: a tactical trajectory and drift arcade game.
# Cross dusk mountain passes (3 classic stages on seed 0, 4 seeded stages on
# seed >= 1) by balancing wing folds, fuel regeneration from drifting,
# powered boosts that pierce headwinds/downdrafts, and thermal updrafts.
# Arcade loop: reach the > gate on every pass before the auto-glide clock
# (which speeds up each pass) drifts you into a cliff; win to unlock the
# next seeded course, crash to retry the same course against your ghost.
# Buttons/words/arrows canonicalise to the w/d/s/b/e/reset/next/undo/hint
# tokens, so
# tapes, replays, and PC3 snapshots (legacy PC2 restores) only ever store the canonical form.

cols : U64
cols = 13

rows : U64
rows = 9

start_y : U64
start_y = 3

max_fuel : U64
max_fuel = 100

start_fuel : U64
start_fuel = 60

glide_regen : U64
glide_regen = 12

dive_regen : U64
dive_regen = 22

tailwind_bonus : U64
tailwind_bonus = 15

boost_cost : U64
boost_cost = 25

flare_cost : U64
flare_cost = 35

headwind_drag : U64
headwind_drag = 10

snap_ver : Str
snap_ver = "PC3"

legacy_snap_ver : Str
legacy_snap_ver = "PC2"

hint_cost : U64
hint_cost = 15

undo_cost : U64
undo_cost = 20

abort_cost : U64
abort_cost = 10

max_hints : U64
max_hints = 3

max_undos : U64
max_undos = 3

max_debt : U64
max_debt = 2000

max_seed : U64
max_seed = 999999

max_best : U64
max_best = 2000

max_attempt : U64
max_attempt = 9999

max_tape_len : U64
max_tape_len = 56

max_snap_len : U64
max_snap_len = 280

Coord : {
    p : U64,
    x : U64,
    y : U64,
    k : Str,
}

StepOutcome : {
    y : U64,
    fuel : U64,
    fuel_spent : U64,
    folds : U64,
    entry_glyph : Str,
    landing_glyph : Str,
    pierced : Bool,
    tailwind : Bool,
    turbulence : Bool,
    thermal : Bool,
    perch : Bool,
    star : Bool,
    goal : Bool,
    crashed : Bool,
}

Model : {
    difficulty : Str,
    refused_caps : List(Str),
    seed : U64,
    pass_no : U64,
    x : U64,
    y : U64,
    folds : U64,
    fuel : U64,
    fuel_spent : U64,
    stars : U64,
    perches : U64,
    moves : U64,
    boosts : U64,
    drifts : U64,
    pierced : U64,
    tailwinds : U64,
    turbulence : U64,
    crashed : Bool,
    best_score : U64,
    best_medal : Str,
    attempt : U64,
    tape : Str,
    last_tape : Str,
    trace : List(Coord),
    last_trace : List(Coord),
    paused : Bool,
    debt : U64,
    hints : U64,
    undos : U64,
    relief : U64,
    hint_shown : Bool,
    error : Str,
    endless : Bool,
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

# --- Pure math and deterministic course helpers ---

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |v, lo, hi| RocNum.min_u64(RocNum.max_u64(v, lo), hi)

# Overflow-safe deterministic hash modulo 2147483647.
hash4 : U64, U64, U64, U64 -> U64
hash4 = |seed, p, x, y| {
    s = seed % 2147483647
    h1 = (s * 48271 + p * 7919 + x * 104729 + y * 65537 + 131) % 2147483647
    (h1 * 16807 + p * 31337 + x * 97 + y * 31) % 2147483647
}

total_stages : U64 -> U64
total_stages = |seed| if seed == 0 { 3 } else { 4 }

par_moves : U64 -> U64
par_moves = |seed| total_stages(seed) * 12

par_fuel : U64 -> U64
par_fuel = |seed| total_stages(seed) * 20

stage_goal_y : U64, U64 -> U64
stage_goal_y = |seed, p|
    if seed == 0 {
        if p == 1 { 5 } else { 6 }
    } else {
        2 + (hash4(seed, p, 11, 5) % 5)
    }

wind_label : U64, U64 -> Str
wind_label = |seed, p|
    if seed == 0 {
        match p {
            1 => "W-GUST"
            2 => "SHEAR"
            _ => "CROSS"
        }
    } else {
        match hash4(seed, p, 23, 7) % 4 {
            0 => "HEADWIND"
            1 => "THERMAL"
            2 => "CROSS"
            _ => "TAILBAND"
        }
    }

# Smooth navigable corridor center (2..6) connecting (0, 3) to (12, goal_y).
corridor_y : U64, U64, U64 -> U64
corridor_y = |seed, p, x| {
    goal = stage_goal_y(seed, p)
    base =
        if goal >= start_y {
            start_y + ((goal - start_y) * x + 6) // 12
        } else {
            RocNum.sub_floor(start_y, ((start_y - goal) * x + 6) // 12)
        }
    bend =
        if x >= 3 and x <= 9 {
            hash4(seed, p, 17, 3) % 3
        } else {
            1
        }
    shifted =
        if bend == 0 {
            RocNum.sub_floor(base, 1)
        } else if bend == 2 {
            base + 1
        } else {
            base
        }
    clamp_u64(shifted, 2, 6)
}

# Classic dusk 3-pass layout for seed 0 (preserves the classic line while
# adding wind currents, downdrafts, and tailwinds on alternate lanes).
classic_tile : U64, U64, U64 -> Str
classic_tile = |p, x, y|
    if p == 1 {
        if (x == 2 and y == 5) or ((x == 5 or x == 9) and y == 6) { "^" }
        else if x == 4 and y == 5 { "=" }
        else if (x == 1 and y == 2) or (x == 7 and y == 4) { "*" }
        else if (x == 3 and y >= 6) or (x == 6 and y <= 2) or (x == 8 and y >= 6) or (x == 10 and y <= 3) { "#" }
        else if (x == 5 and y == 3) or (x == 9 and y == 3) or (x == 7 and y == 6) { "<" }
        else if (x == 2 and y == 2) or (x == 10 and y == 4) { "v" }
        else if (x == 3 and y == 3) or (x == 8 and y == 4) { "~" }
        else { "." }
    } else if p == 2 {
        if ((x == 2 or x == 8) and y == 6) or (x == 5 and y == 7) { "^" }
        else if x == 4 and y == 6 { "=" }
        else if (x == 1 and y == 2) or (x == 3 and y == 5) { "*" }
        else if (x == 2 and y <= 3) or (x == 4 and y <= 4) or (x == 6 and y >= 6) or (x == 9 and y <= 3) or (x == 11 and y >= 7) { "#" }
        else if (x == 3 and y == 3) or (x == 7 and y == 4) or (x == 10 and y == 4) { "<" }
        else if (x == 6 and y == 3) or (x == 11 and y == 3) { "v" }
        else if (x == 5 and y == 4) or (x == 9 and y == 6) { "~" }
        else { "." }
    } else {
        if ((x == 2 or x == 6) and y == 5) or (x == 10 and y == 6) { "^" }
        else if (x == 3 and y == 4) or (x == 8 and y == 6) { "=" }
        else if (x == 1 and y == 2) or (x == 7 and y == 5) { "*" }
        else if (x == 3 and y >= 6) or (x == 4 and y >= 5) or (x == 7 and y <= 4) or (x == 9 and y >= 6) or (x == 11 and y <= 4) { "#" }
        else if (x == 2 and y == 2) or (x == 5 and y == 2) or (x == 10 and y == 2) { "<" }
        else if (x == 4 and y == 2) or (x == 8 and y == 4) { "v" }
        else if (x == 1 and y == 5) or (x == 6 and y == 4) { "~" }
        else { "." }
    }

# Procedurally seeded 4-stage wind/gate terrain for seed >= 1.
# Keeps corridor_y +/- 1 free of cliffs so every stage is navigable.
seeded_tile : U64, U64, U64, U64 -> Str
seeded_tile = |seed, p, x, y| {
    lane = corridor_y(seed, p, x)
    dist = RocNum.abs_diff(y, lane)
    h = hash4(seed, p, x, y)
    if (x == 4 or x == 9) and y == lane {
        "="
    } else if x == 7 and y == lane {
        "*"
    } else if x == 3 and y == (if lane >= 3 { lane - 1 } else { lane }) {
        "*"
    } else if (x == 2 or x == 6 or x == 10) and y == RocNum.min_u64(lane + 1, 6) {
        "^"
    } else if x == 5 and y == lane {
        "<"
    } else if x == 8 and y == RocNum.max_u64(RocNum.sub_floor(lane, 1), 1) {
        "<"
    } else if (x == 1 and y == RocNum.min_u64(lane + 1, 6)) or (x == 11 and y == RocNum.max_u64(RocNum.sub_floor(lane, 1), 1)) {
        "~"
    } else if (x == 4 or x == 9) and y == RocNum.max_u64(RocNum.sub_floor(lane, 1), 2) and lane >= 3 {
        "v"
    } else if dist >= 2 {
        if h % 5 < 3 { "#" }
        else if h % 11 == 0 { "<" }
        else if h % 13 == 0 and y <= 5 { "v" }
        else if h % 9 == 0 { "~" }
        else { "." }
    } else if x > 1 and h % 17 == 0 and y != lane {
        "~"
    } else {
        "."
    }
}

tile : U64, U64, U64, U64 -> Str
tile = |seed, p, x, y| {
    goal = stage_goal_y(seed, p)
    if y == 0 or y >= rows - 1 {
        "#"
    } else if x == cols - 1 {
        if y == goal { ">" } else { "#" }
    } else if x == 0 {
        "."
    } else if seed == 0 {
        classic_tile(p, x, y)
    } else {
        seeded_tile(seed, p, x, y)
    }
}

# --- Initialization, scoring, and medal ratings ---

init : U64 -> Model
init = |seed| {
    difficulty: "normal",
    refused_caps: [],
    seed: RocNum.min_u64(seed, max_seed),
    pass_no: 1,
    x: 0,
    y: start_y,
    folds: 2,
    fuel: start_fuel,
    fuel_spent: 0,
    stars: 0,
    perches: 0,
    moves: 0,
    boosts: 0,
    drifts: 0,
    pierced: 0,
    tailwinds: 0,
    turbulence: 0,
    crashed: Bool.False,
    best_score: 0,
    best_medal: "N",
    attempt: 1,
    tape: "",
    last_tape: "",
    trace: [{ p: 1, x: 0, y: start_y, k: "" }],
    last_trace: [],
    paused: Bool.False,
    debt: 0,
    hints: 0,
    undos: 0,
    relief: 0,
    hint_shown: Bool.False,
    error: "",
    endless: Bool.False,
}

won : Model -> Bool
won = |m| !m.endless and !m.crashed and m.pass_no == total_stages(m.seed) and m.x == cols - 1

over : Model -> Bool
over = |m| m.crashed or won(m)

passes_cleared : Model -> U64
passes_cleared = |m| if won(m) { total_stages(m.seed) } else { RocNum.sub_floor(m.pass_no, 1) }

medal_rank : Str -> U64
medal_rank = |code|
    match code {
        "G" => 3
        "S" => 2
        "B" => 1
        _ => 0
    }

medal_code : Model -> Str
medal_code = |m|
    if !won(m) {
        "N"
    } else if m.hints > 0 or m.undos > 0 {
        # Assisted attempt (paid hint/undo): bronze only, however clean.
        "B"
    } else if m.moves <= par_moves(m.seed) and m.fuel_spent <= par_fuel(m.seed) and m.turbulence == 0 and m.stars >= total_stages(m.seed) {
        "G"
    } else if m.moves <= par_moves(m.seed) and m.fuel_spent <= par_fuel(m.seed) + 25 and m.turbulence <= 1 {
        "S"
    } else {
        "B"
    }

medal_name : Str -> Str
medal_name = |code|
    match code {
        "G" => "gold"
        "S" => "silver"
        "B" => "bronze"
        _ => "none"
    }

medal_bonus : Str -> U64
medal_bonus = |code|
    match code {
        "G" => 60
        "S" => 25
        _ => 0
    }

fuel_bonus : Model -> U64
fuel_bonus = |m| if won(m) { m.fuel // 5 } else { 0 }

raw_score : Model -> U64
raw_score = |m|
    passes_cleared(m) * 100
        + m.stars * 10
        + m.folds
        + m.pierced * 15
        + m.tailwinds * 5
        + fuel_bonus(m)
        + medal_bonus(medal_code(m))

# Net score: lifetime assist/abort debt is subtracted (floored at 0).
score : Model -> U64
score = |m| RocNum.sub_floor(raw_score(m), m.debt)

# Charge debt: also lowers any banked best by the same delta, so paying
# after banking cannot leave a pre-debt best behind.
apply_debt : Model, U64 -> Model
apply_debt = |m, amount| {
    new_debt = RocNum.min_u64(m.debt + amount, max_debt)
    delta = RocNum.sub_floor(new_debt, m.debt)
    { ..m, debt: new_debt, best_score: RocNum.sub_floor(m.best_score, delta) }
}

with_error : Model, Str -> Model
with_error = |m, msg| { ..m, error: "ERROR ${msg}" }

update_best : Model -> Model
# Best is banked only on a win: partial/crashed/aborted runs bank nothing.
update_best = |m|
    if !won(m) {
        m
    } else {
        cur_score = score(m)
        cur_medal = medal_code(m)
        next_best = RocNum.max_u64(m.best_score, cur_score)
        next_medal =
            if medal_rank(cur_medal) > medal_rank(m.best_medal) { cur_medal } else { m.best_medal }
        { ..m, best_score: next_best, best_medal: next_medal }
    }

# --- Trajectory and wind physics kernel ---

can_move : Model, Str -> Bool
can_move = |m, key|
    if key == "d" or key == "s" {
        Bool.True
    } else if key == "w" {
        m.folds > 0
    } else if key == "b" {
        m.fuel >= boost_cost
    } else if key == "e" {
        m.fuel >= flare_cost
    } else {
        Bool.False
    }

# Shared physics kernel for simulation and trajectory preview.
resolve_step : U64, U64, U64, U64, U64, U64, U64, Str -> StepOutcome
resolve_step = |seed, p, x, y, folds, fuel, fuel_spent, key| {
    nx = RocNum.min_u64(x + 1, cols - 1)
    piercing = key == "b" or key == "e"
    entry_raw =
        if key == "w" or key == "e" { RocNum.sub_floor(y, 1) }
        else if key == "s" { y + 2 }
        else if key == "b" { y }
        else { y + 1 }
    folds_after_action = if key == "w" { RocNum.sub_floor(folds, 1) } else { folds }
    fuel_after_action =
        if key == "d" { RocNum.min_u64(fuel + glide_regen, max_fuel) }
        else if key == "s" { RocNum.min_u64(fuel + dive_regen, max_fuel) }
        else if key == "b" { RocNum.sub_floor(fuel, boost_cost) }
        else if key == "e" { RocNum.sub_floor(fuel, flare_cost) }
        else { fuel }
    spent_after_action =
        if key == "b" { fuel_spent + boost_cost }
        else if key == "e" { fuel_spent + flare_cost }
        else { fuel_spent }
    entry_y = RocNum.min_u64(entry_raw, rows - 1)
    entry_glyph = tile(seed, p, nx, entry_y)
    thermal = entry_glyph == "^"
    hit_headwind = entry_glyph == "<"
    hit_downdraft = entry_glyph == "v"
    pierced = piercing and (hit_headwind or hit_downdraft)
    turbulence = !piercing and (hit_headwind or hit_downdraft)
    height =
        if thermal {
            RocNum.sub_floor(entry_y, 2)
        } else if turbulence {
            entry_y + 1
        } else {
            entry_y
        }
    ny = RocNum.min_u64(height, rows - 1)
    landing_glyph = tile(seed, p, nx, ny)
    tailwind = entry_glyph == "~" or landing_glyph == "~"
    fuel_after_wind =
        if !piercing and hit_headwind {
            RocNum.sub_floor(fuel_after_action, headwind_drag)
        } else {
            fuel_after_action
        }
    spent_after_wind =
        if !piercing and hit_headwind {
            spent_after_action + headwind_drag
        } else {
            spent_after_action
        }
    fuel_final =
        if tailwind { RocNum.min_u64(fuel_after_wind + tailwind_bonus, max_fuel) } else { fuel_after_wind }
    perch = landing_glyph == "="
    star = landing_glyph == "*"
    goal = landing_glyph == ">"
    crashed = landing_glyph == "#"
    folds_final = if perch { folds_after_action + 1 } else { folds_after_action }
    {
        y: ny,
        fuel: fuel_final,
        fuel_spent: spent_after_wind,
        folds: folds_final,
        entry_glyph: entry_glyph,
        landing_glyph: landing_glyph,
        pierced: pierced,
        tailwind: tailwind,
        turbulence: turbulence,
        thermal: thermal,
        perch: perch,
        star: star,
        goal: goal,
        crashed: crashed,
    }
}

fly : Model, Str -> Model
fly = |m, key| {
    nx = m.x + 1
    step = resolve_step(m.seed, m.pass_no, m.x, m.y, m.folds, m.fuel, m.fuel_spent, key)
    is_boost = key == "b" or key == "e"
    is_drift = key == "d" or key == "s"
    next_trace = List.append(m.trace, { p: m.pass_no, x: nx, y: step.y, k: key })
    moved = {
        ..m,
        x: nx,
        y: step.y,
        folds: step.folds,
        fuel: step.fuel,
        fuel_spent: step.fuel_spent,
        stars: if step.star { m.stars + 1 } else { m.stars },
        perches: if step.perch { m.perches + 1 } else { m.perches },
        moves: m.moves + 1,
        boosts: if is_boost { m.boosts + 1 } else { m.boosts },
        drifts: if is_drift { m.drifts + 1 } else { m.drifts },
        pierced: if step.pierced { m.pierced + 1 } else { m.pierced },
        tailwinds: if step.tailwind { m.tailwinds + 1 } else { m.tailwinds },
        turbulence: if step.turbulence { m.turbulence + 1 } else { m.turbulence },
        crashed: step.crashed,
        tape: "${m.tape}${key}",
        trace: next_trace,
        hint_shown: Bool.False,
        error: "",
    }
    advanced =
        if step.goal and (m.endless or m.pass_no < total_stages(m.seed)) {
            {
                ..moved,
                pass_no: m.pass_no + 1,
                x: 0,
                y: start_y,
                trace: List.append(moved.trace, { p: m.pass_no + 1, x: 0, y: start_y, k: "" }),
            }
        } else {
            moved
        }
    update_best(advanced)
}

# Reset: aborting a live run costs debt; retrying after a crash earns
# relief (slower clock, capped); replaying after a win resets relief.
# Debt and banked best carry over; per-attempt hint/undo counts clear.
reset_run : Model -> Model
reset_run = |m| {
    charged = if over(m) { m } else { apply_debt(m, abort_cost) }
    fresh = init(m.seed)
    {
        ..fresh,
        best_score: charged.best_score,
        best_medal: charged.best_medal,
        attempt: RocNum.min_u64(m.attempt + 1, max_attempt),
        last_tape: m.tape,
        last_trace: m.trace,
        debt: charged.debt,
        relief: if m.crashed { RocNum.min_u64(m.relief + 1, 3) } else if won(m) { 0 } else { m.relief },
    }
}

letter : U8 -> Str
letter = |b| match Str.from_utf8([b]) {
    Ok(s) => s
    Err(_) => ""
}

# Plain words, button labels, capitals, and arrows all canonicalise to the
# existing tape/input tokens (w/d/s/b/e, plus meta reset/next/undo/hint/
# confirm), so
# the host button deck, text box, and terminal drive the same game and a
# tape/snapshot/replay never records which alias was used. Unknown input
# (including the host beat token) passes through unchanged.
canonical : Str -> Str
canonical = |key|
    if key == "w" or key == "W" or key == "fold" or key == "Fold" or key == "FOLD" or key == "climb" or key == "Climb" or key == "up" or key == "Up" or key == "UP" or key == "ArrowUp" or key == "arrowup" or key == "north" or key == "k" or key == "↑" {
        "w"
    } else if key == "d" or key == "D" or key == "glide" or key == "Glide" or key == "GLIDE" or key == "drift" or key == "Drift" or key == "right" or key == "Right" or key == "RIGHT" or key == "ArrowRight" or key == "arrowright" or key == "east" or key == "forward" or key == "Forward" or key == "l" or key == "→" {
        "d"
    } else if key == "s" or key == "S" or key == "dive" or key == "Dive" or key == "DIVE" or key == "down" or key == "Down" or key == "DOWN" or key == "ArrowDown" or key == "arrowdown" or key == "steep" or key == "south" or key == "j" or key == "↓" {
        "s"
    } else if key == "b" or key == "B" or key == "boost" or key == "Boost" or key == "BOOST" or key == "pierce" or key == "Pierce" or key == "dash" or key == "Dash" {
        "b"
    } else if key == "e" or key == "E" or key == "flare" or key == "Flare" or key == "FLARE" or key == "power" or key == "Power" or key == "power climb" or key == "Power Climb" or key == "power-climb" {
        "e"
    } else if key == "reset" or key == "Reset" or key == "RESET" or key == "restart" or key == "Restart" or key == "RESTART" or key == "retry" or key == "Retry" or key == "RETRY" or key == "r" or key == "R" {
        "reset"
    } else if key == "next" or key == "Next" or key == "NEXT" or key == "continue" or key == "Continue" or key == "CONTINUE" or key == "next course" or key == "Next Course" or key == "n" or key == "N" {
        "next"
    } else if key == "undo" or key == "Undo" or key == "UNDO" or key == "u" or key == "U" or key == "z" or key == "Z" or key == "Backspace" or key == "backspace" {
        "undo"
    } else if key == "hint" or key == "Hint" or key == "HINT" or key == "h" or key == "H" or key == "?" or key == "help" {
        "hint"
    } else if key == "pause" or key == "Pause" or key == "PAUSE" {
        "pause"
    } else if key == "resume" or key == "Resume" or key == "RESUME" {
        "resume"
    } else if key == "p" or key == "P" {
        "pause_toggle"
    } else if key == "endless" or key == "Endless" or key == "ENDLESS" {
        "endless"
    } else if key == "enter" or key == "Enter" or key == "ENTER" or key == "space" or key == "Space" or key == " " or key == "start" or key == "Start" or key == "launch" or key == "Launch" or key == "go" or key == "Go" or key == "play" or key == "Play" {
        "confirm"
    } else {
        key
    }

# Auto-glide clock: subscribes only while airborne (x > 0, run not over),
# so each pass starts frozen on the perch until the first move launches it.
# It tightens 100ms per pass and 25ms per seed (floor 400ms, or 250ms in endless passes).
beat_ms : Model -> U64
beat_ms = |m| {
    floor_ms = if m.endless and m.pass_no > total_stages(m.seed) { 250 } else { 400 }
    RocNum.max_u64(RocNum.sub_floor(750, RocNum.sub_floor(m.pass_no, 1) * 100 + RocNum.min_u64(m.seed, 4) * 25), floor_ms) + m.relief * 50
}

# Replay a canonical tape exactly as update would (illegal/over moves are
# skipped), without going through alias handling.
replay_tape : Model, Str -> Model
replay_tape = |m, tape|
    List.fold(Str.to_utf8(tape), m, |prior, b| {
        k = letter(b)
        if over(prior) or !can_move(prior, k) { prior } else { fly(prior, k) }
    })

# Undo (mid-run only, capped, debt-charged) rewinds exactly one tape move by replaying the tape prefix from the
# run start, so the result is always a state snapshot/restore can reproduce.
# Attempt and ghost (last_tape/last_trace) are preserved, as reset/next
# carry them. On later attempts the banked best score/medal are preserved
# too (undoing a crash/win never loses them); on attempt 1 best is the live
# score of this run, so it recomputes from the prefix -- preserving it
# there would break the PC2 snapshot round-trip, whose restore zeroes
# attempt-1 best and re-derives it by replaying the tape. Redoing the
# undone move restores the win and its best exactly.
undo_run : Model -> Model
undo_run = |m| {
    bytes = Str.to_utf8(m.tape)
    keep = List.take_first(bytes, RocNum.sub_floor(List.len(bytes), 1))
    prefix =
        match Str.from_utf8(keep) {
            Ok(text) => text
            Err(_) => ""
        }
    charged = apply_debt(m, undo_cost)
    fresh = init(m.seed)
    base = {
        ..fresh,
        best_score: charged.best_score,
        best_medal: charged.best_medal,
        attempt: m.attempt,
        last_tape: m.last_tape,
        last_trace: m.last_trace,
        debt: charged.debt,
        hints: m.hints,
        undos: m.undos + 1,
        relief: m.relief,
    }
    replay_tape(base, prefix)
}

# Win -> next seeded course (seed 0's 3 classic passes unlock the 4-pass
# seeded courses, then each win seeds a fresh one), keeping best score,
# best medal, and attempt count. The winning tape becomes the ghost,
# re-flown on the new course so the + overlay and snapshot restore agree
# (it may end early where the old line crashes on new terrain).
next_course : Model -> Model
next_course = |m| {
    fresh = init(RocNum.min_u64(m.seed + 1, max_seed))
    ghost = replay_tape(fresh, m.tape)
    {
        ..fresh,
        best_score: m.best_score,
        best_medal: m.best_medal,
        attempt: RocNum.min_u64(m.attempt + 1, max_attempt),
        last_tape: m.tape,
        last_trace: ghost.trace,
        debt: m.debt,
    }
}

id_parse_diff_cmd : Str -> Try(Str, [NotDiffCmd])
id_parse_diff_cmd = |raw| {
    id_diff_trimmed = Str.trim(raw)
    match Str.split_first(id_diff_trimmed, " ") {
        Ok(parts) =>
            if parts.before == "difficulty" or parts.before == "DIFFICULTY" or parts.before == "Difficulty" {
                match Cohort.parse_difficulty(parts.after) {
                    Ok(d) => if d == "easy" or d == "normal" or d == "hard" { Ok(d) } else { Err(NotDiffCmd) }
                    Err(_) => Err(NotDiffCmd)
                }
            } else {
                Err(NotDiffCmd)
            }
        Err(_) => Err(NotDiffCmd)
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    if Str.starts_with(Str.trim(ev), "{") {
        cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
        if cap_res.handled {
            { ..m, refused_caps: cap_res.refused_caps }
        } else {
            m0 = if cap_res.refused_caps != m.refused_caps {
                { ..m, refused_caps: cap_res.refused_caps }
            } else {
                m
            }
            { ..id_raw_update(m0, pid, ev), refused_caps: m0.refused_caps, difficulty: m0.difficulty }
        }
    } else {
        match id_parse_diff_cmd(ev) {
            Ok(d) => { ..m, difficulty: d }
            Err(_) => { ..id_raw_update(m, pid, ev), refused_caps: m.refused_caps, difficulty: m.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key| {
    cmd = canonical(key)
    if RocCap.is_beat(key) {
        # Host clock: silent when frozen/paused/over, else auto-glide.
        if m.x > 0 and !over(m) and !m.paused { fly(m, "d") } else { m }
    } else if cmd == "reset" {
        if m.tape == "" { with_error(m, "reset needs a flown tape - nothing to restart yet") } else { reset_run(m) }
    } else if cmd == "hint" {
        if m.paused {
            with_error(m, "hint while paused - resume first")
        } else if over(m) {
            with_error(m, "hint after the run ended - use next/reset")
        } else if m.hint_shown {
            with_error(m, "hint already shown for this position (no extra charge)")
        } else if m.hints >= max_hints {
            with_error(m, "hint cap reached (${max_hints.to_str()} per attempt)")
        } else {
            charged = apply_debt(m, hint_cost)
            { ..charged, hints: m.hints + 1, hint_shown: Bool.True, error: "" }
        }
    } else if cmd == "endless" {
        if won(m) {
            {
                ..m,
                endless: Bool.True,
                pass_no: m.pass_no + 1,
                x: 0,
                y: start_y,
                trace: List.append(m.trace, { p: m.pass_no + 1, x: 0, y: start_y, k: "" }),
                error: "",
            }
        } else {
            { ..m, endless: !m.endless, error: "" }
        }
    } else if cmd == "next" {
        if won(m) { next_course(m) }
        else if m.crashed { reset_run(m) }
        else { with_error(m, "next is earned only after a win or crash - finish this run first") }
    } else if cmd == "pause" {
        if over(m) { with_error(m, "pause after the run ended") }
        else if m.paused { with_error(m, "already paused - resume to fly") }
        else { { ..m, paused: Bool.True, error: "" } }
    } else if cmd == "resume" {
        if over(m) { with_error(m, "resume after the run ended") }
        else if !m.paused { with_error(m, "not paused") }
        else { { ..m, paused: Bool.False, error: "" } }
    } else if cmd == "pause_toggle" {
        if over(m) { with_error(m, "pause after the run ended") } else { { ..m, paused: !m.paused, error: "" } }
    } else if cmd == "undo" {
        if m.paused {
            with_error(m, "undo while paused - resume first")
        } else if over(m) {
            with_error(m, "undo cannot rewind a finished run - use next/reset (attempt counts)")
        } else if m.tape == "" {
            with_error(m, "undo with an empty tape")
        } else if m.undos >= max_undos {
            with_error(m, "undo cap reached (${max_undos.to_str()} per attempt)")
        } else {
            undo_run(m)
        }
    } else if cmd == "confirm" {
        if m.paused { with_error(m, "confirm while paused - resume first") }
        else if won(m) { next_course(m) }
        else if m.crashed { reset_run(m) }
        else if m.x == 0 { fly(m, "d") }
        else { with_error(m, "confirm only launches from the perch or continues after win/crash") }
    } else if cmd == "w" or cmd == "d" or cmd == "s" or cmd == "b" or cmd == "e" {
        if m.paused {
            with_error(m, "move while paused - resume first")
        } else if over(m) {
            with_error(m, "move after the run ended - use next/reset")
        } else if !can_move(m, cmd) {
            if cmd == "w" {
                with_error(m, "fold needs a fold (0 left) - drift or seek perch =")
            } else if cmd == "b" {
                with_error(m, "boost needs ${boost_cost.to_str()} fuel (have ${m.fuel.to_str()})")
            } else {
                with_error(m, "flare needs ${flare_cost.to_str()} fuel (have ${m.fuel.to_str()})")
            }
        } else {
            fly(m, cmd)
        }
    } else {
        with_error(m, "unknown command - use a token from the Buttons row")
    }
}

# --- Trajectory preview and ASCII rendering ---

project_glide : Model, U64 -> List({ x : U64, y : U64 })
project_glide = |m, steps|
    if over(m) or steps == 0 or m.x >= cols - 1 {
        []
    } else {
        step = resolve_step(m.seed, m.pass_no, m.x, m.y, m.folds, m.fuel, m.fuel_spent, "d")
        pt = { x: m.x + 1, y: step.y }
        if step.crashed or step.goal {
            [pt]
        } else {
            rest = project_glide(
                { ..m, x: pt.x, y: pt.y, folds: step.folds, fuel: step.fuel, fuel_spent: step.fuel_spent },
                RocNum.sub_floor(steps, 1),
            )
            List.concat([pt], rest)
        }
    }

has_coord : List({ x : U64, y : U64 }), U64, U64 -> Bool
has_coord = |pts, x, y| List.any(pts, |pt| pt.x == x and pt.y == y)

has_ghost : List(Coord), U64, U64, U64 -> Bool
has_ghost = |pts, p, x, y| List.any(pts, |pt| pt.p == p and pt.x == x and pt.y == y)

fuel_bar : U64 -> Str
fuel_bar = |fuel| {
    filled = RocNum.min_u64(fuel // 10, 10)
    slots = List.map_with_index(List.repeat("", 10), |_s, i| if i < filled { "#" } else { "-" })
    "[${Str.join_with(slots, "")}]"
}

action_preview : Model, Str -> Str
action_preview = |m, key| {
    tag =
        match key {
            "w" => "W"
            "d" => "D"
            "s" => "S"
            "b" => "B"
            _ => "E"
        }
    if over(m) {
        "${tag}:--"
    } else if !can_move(m, key) {
        if key == "w" { "${tag}:noFld" } else { "${tag}:lowFl" }
    } else {
        s = resolve_step(m.seed, m.pass_no, m.x, m.y, m.folds, m.fuel, m.fuel_spent, key)
        suffix =
            if s.crashed { "X" }
            else if s.goal { ">" }
            else if s.pierced { "!" }
            else if s.thermal { "^" }
            else if s.tailwind { "~" }
            else if s.turbulence { "v" }
            else if s.perch { "=" }
            else if s.star { "*" }
            else { "" }
        "${tag}:y${s.y.to_str()}${suffix}"
    }
}

stage_ribbon : Model -> Str
stage_ribbon = |m| {
    n = total_stages(m.seed)
    items = List.map_with_index(List.repeat("", n), |_s, idx| {
        p = idx + 1
        mark =
            if won(m) or p < m.pass_no { "+" }
            else if p == m.pass_no { "*" }
            else { "." }
        "[${p.to_str()}${mark}]"
    })
    Str.join_with(items, "--")
}

view_hint : Model -> Str
view_hint = |m| {
    here = tile(m.seed, m.pass_no, m.x, m.y)
    if won(m) {
        "Home by dusk! Medal: ${medal_name(medal_code(m))}  ([next]/[reset] to fly again)"
    } else if m.crashed {
        "Torn wing! Ghost saved as +  ([next]/[reset] to retry)"
    } else if here == "=" {
        "Perch! One fold restored"
    } else if here == "~" {
        "Tailwind ribbon! +${tailwind_bonus.to_str()} fuel"
    } else if m.folds == 0 and m.fuel < flare_cost {
        "No folds & low fuel! Drift (D/S) or seek perch ="
    } else if m.folds == 0 {
        "No folds left - Flare (E) climbs on fuel or seek ="
    } else {
        "Drift D/S builds fuel  |  Boost B/E pierces < and v"
    }
}

move_safe : Model, Str -> Bool
move_safe = |m, k|
    can_move(m, k) and !resolve_step(m.seed, m.pass_no, m.x, m.y, m.folds, m.fuel, m.fuel_spent, k).crashed

safe_count : Model -> U64
safe_count = |m| List.fold(["w", "d", "s", "b", "e"], 0, |n, k| if move_safe(m, k) { n + 1 } else { n })

crash_count : Model -> U64
crash_count = |m|
    List.fold(["w", "d", "s", "b", "e"], 0, |n, k|
        if can_move(m, k) and resolve_step(m.seed, m.pass_no, m.x, m.y, m.folds, m.fuel, m.fuel_spent, k).crashed { n + 1 } else { n }
    )

# Live medal pace: fuel burn and turbulence only ever grow, so crossing a
# threshold drops the pace for good; gold also still needs its stars.
medal_pace : Model -> Str
medal_pace = |m|
    if won(m) {
        "medal ${medal_name(medal_code(m))}"
    } else if m.hints > 0 or m.undos > 0 {
        "bronze pace (assisted attempt)"
    } else if m.turbulence == 0 and m.fuel_spent <= par_fuel(m.seed) {
        "gold pace (collect ${total_stages(m.seed).to_str()} stars)"
    } else if m.turbulence <= 1 and m.fuel_spent <= par_fuel(m.seed) + 25 {
        "silver pace"
    } else {
        "bronze pace"
    }

# Danger / close feedback, worst first: doomed, clock about to crash you,
# some moves crash, then gate proximity and low-resource notes.
warning_line : Model -> Str
warning_line = |m| {
    dist = RocNum.sub_floor(cols - 1, m.x)
    goal_y = stage_goal_y(m.seed, m.pass_no)
    close_note =
        if !over(m) and dist <= 2 { " | CLOSE: gate > in ${dist.to_str()} col(s) at row ${goal_y.to_str()} - line up y=${goal_y.to_str()}" } else { "" }
    low_note =
        if !over(m) and m.folds == 0 and m.fuel < flare_cost { " | LOW: no folds and fuel below flare - drift or perch" } else { "" }
    base =
        if won(m) {
            "WIN: all passes crossed! [next] harder seeded course, [reset] replay this one"
        } else if m.crashed {
            "CRASH: wing torn on pass ${m.pass_no.to_str()} - [next]/[reset] retries it against your ghost + (relief slows the clock)"
        } else if safe_count(m) == 0 {
            "DANGER: no safe move - every choice hits #; [undo] if available, else [reset] and take another line"
        } else if can_move(m, "d") and resolve_step(m.seed, m.pass_no, m.x, m.y, m.folds, m.fuel, m.fuel_spent, "d").crashed {
            "DANGER: the clock auto-glide (D) crashes on the next beat - steer now!"
        } else if crash_count(m) > 0 {
            "CAUTION: ${crash_count(m).to_str()} move(s) crash (X in the preview below), ${safe_count(m).to_str()} safe"
        } else {
            "Clear air: every move is safe; gate > in ${dist.to_str()} col(s)"
        }
    "${base}${close_note}${low_note}"
}

# One-step best-move hint: score every affordable move with the same
# physics kernel as the NEXT preview. Crashes/unaffordable score 0;
# goal/star/perch/pierce/thermal/tailwind landings outrank plain safe
# flight, fold/fuel costs break ties toward the cheap line. Ties keep
# the earlier key in d, s, w, b, e order (drift first, it refuels).
hint_points : Model, Str -> U64
hint_points = |m, key|
    if over(m) or !can_move(m, key) {
        0
    } else {
        s = resolve_step(m.seed, m.pass_no, m.x, m.y, m.folds, m.fuel, m.fuel_spent, key)
        if s.crashed {
            0
        } else {
            bonus =
                (if s.goal { 100 } else { 0 })
                    + (if s.star { 30 } else { 0 })
                    + (if s.perch { 25 } else { 0 })
                    + (if s.pierced { 20 } else { 0 })
                    + (if s.thermal { 15 } else { 0 })
                    + (if s.tailwind { 10 } else { 0 })
            cost =
                if key == "w" { 8 }
                else if key == "e" { 10 }
                else if key == "b" { 6 }
                else if key == "s" { 2 }
                else { 0 }
            RocNum.sub_floor(100 + bonus, cost)
        }
    }

hint_key : Model -> Str
hint_key = |m|
    List.fold(
        ["d", "s", "w", "b", "e"],
        { key: "", pts: 0 },
        |best, key| {
            pts = hint_points(m, key)
            if pts > best.pts { { key: key, pts: pts } } else { best }
        },
    ).key

hint_label : Str -> Str
hint_label = |key|
    match key {
        "w" => "[w] Fold (climb, 1 fold)"
        "d" => "[d] Glide (drift down, +12 fuel)"
        "s" => "[s] Dive (steep, +22 fuel)"
        "b" => "[b] Boost (level, -25 fuel, pierces)"
        "e" => "[e] Flare (climb, -35 fuel, pierces)"
        _ => "[undo] or [reset] retry"
    }

hint_line : Model -> Str
hint_line = |m|
    if won(m) {
        "HINT locked after a win - [next] new seeded course or [reset] replay"
    } else if m.crashed {
        "HINT locked after a crash - [next]/[reset] retry vs ghost +"
    } else if !m.hint_shown {
        "HINT locked: [hint] reveals the best move for ${hint_cost.to_str()} debt (${m.hints.to_str()}/${max_hints.to_str()} used, debt ${m.debt.to_str()})"
    } else if hint_key(m) == "" {
        "WARN no safe move from here - [undo] or [reset] retry"
    } else if hint_points(m, "d") == 0 {
        "WARN glide [d] crashes next - HINT ${hint_label(hint_key(m))}"
    } else {
        "HINT ${hint_label(hint_key(m))}  (preview above lists all five)"
    }

# State-aware Buttons row: only exact accepted tokens that do something
# right now (affordable moves, caps and run state respected).
btn_if : Bool, Str -> List(Str)
btn_if = |cond, tok| if cond { [tok] } else { [] }

buttons_line : Model -> Str
buttons_line = |m| {
    parts =
        if m.paused {
            List.concat(["[resume]"], btn_if(m.tape != "", "[reset]"))
        } else if over(m) {
            ["[next]", "[reset]", "[enter]"]
        } else {
            moves = List.concat(
                List.concat(btn_if(can_move(m, "w"), "[w]"), ["[d]", "[s]"]),
                List.concat(btn_if(can_move(m, "b"), "[b]"), btn_if(can_move(m, "e"), "[e]")),
            )
            extras = List.concat(
                List.concat(btn_if(m.hints < max_hints and !m.hint_shown, "[hint]"), btn_if(m.tape != "" and m.undos < max_undos, "[undo]")),
                List.concat(["[pause]"], List.concat(btn_if(m.tape != "", "[reset]"), btn_if(m.x == 0, "[enter]"))),
            )
            List.concat(moves, extras)
        }
    "Buttons: ${Str.join_with(parts, " ")}"
}

view : Model -> Str
view = |m| {
    stages = total_stages(m.seed)
    proj = project_glide(m, 3)
    grid = List.map_with_index(List.repeat("", rows), |_row, y| {
        cells = List.map_with_index(List.repeat("", cols), |_col, x| {
            base = tile(m.seed, m.pass_no, x, y)
            if m.x == x and m.y == y {
                if m.crashed { "X" } else { "@" }
            } else if x <= m.x and base == "*" {
                "."
            } else if base == "." and has_coord(proj, x, y) {
                ":"
            } else if base == "." and has_ghost(m.last_trace, m.pass_no, x, y) {
                "+"
            } else {
                base
            }
        })
        Str.join_with(cells, " ")
    })
    board = Str.join_with(grid, "\n")
    lookahead = Str.join_with(
        List.map(["w", "d", "s", "b", "e"], |k| action_preview(m, k)),
        "  ",
    )
    goal_y = stage_goal_y(m.seed, m.pass_no)
    dist = RocNum.sub_floor(cols - 1, m.x)
    clock_note =
        if over(m) { "clock stopped" }
        else if m.paused { "PAUSED - P/pause to resume" }
        else if m.x == 0 { "ready: first move launches the auto-glide clock (${beat_ms(m).to_str()}ms)" }
        else { "clock running: auto-glide every ${beat_ms(m).to_str()}ms - steer or drift" }
    paused_tag = if m.paused { "  PAUSED" } else { "" }
    finish_bonus = fuel_bonus(m) + medal_bonus(medal_code(m))
    error_line = if m.error == "" { "" } else { "${m.error}\n" }
    controls_line = "Controls: w/d/s/b/e move, p pause, hint, undo, reset"
    "PAPER COMET  S${m.seed.to_str()}  Pass ${m.pass_no.to_str()}/${stages.to_str()}  WIND:${wind_label(m.seed, m.pass_no)}  ${score(m).to_str()} pts  Best ${m.best_score.to_str()} (${medal_name(m.best_medal)})${paused_tag}\nGOAL reach gate > at row ${goal_y.to_str()} in ${dist.to_str()} col(s); clear all ${stages.to_str()} passes | ${clock_note}\nSCORE ${score(m).to_str()} = passes ${(passes_cleared(m) * 100).to_str()} + stars ${(m.stars * 10).to_str()} + pierce ${(m.pierced * 15).to_str()} + tail ${(m.tailwinds * 5).to_str()} + folds ${m.folds.to_str()} + finish(win) ${finish_bonus.to_str()} - debt ${m.debt.to_str()}\nGRADE ${medal_pace(m)} | hints ${m.hints.to_str()}/${max_hints.to_str()} undos ${m.undos.to_str()}/${max_undos.to_str()} relief ${m.relief.to_str()} attempt ${m.attempt.to_str()}\nFolds ${m.folds.to_str()}  Fuel ${fuel_bar(m.fuel)} ${m.fuel.to_str()}/${max_fuel.to_str()}  Moves ${m.moves.to_str()}/${par_moves(m.seed).to_str()}  Burn ${m.fuel_spent.to_str()}/${par_fuel(m.seed).to_str()}  Stars ${m.stars.to_str()}  Perches ${m.perches.to_str()}\n${board}\nNEXT  ${lookahead}\n${error_line}${warning_line(m)}\n${hint_line(m)}\n${view_hint(m)}\n${buttons_line(m)}\n${controls_line}\nCosts: w fold  d glide(+12f)  s dive(+22f)  b boost(-25f)  e flare(-35f)  hint/undo/abort add debt\n^up2 vdn1 <head ~tail :proj +ghost"
}

layout : Model, U64, U64 -> Str
layout = |m, w, _h|
    if w >= 68 {
        stages = total_stages(m.seed)
        prev_len = List.len(m.last_trace)
        ghost_note =
            if prev_len > 0 { "Last run trace: ${prev_len.to_str()} pts (overlay +)" }
            else { "No prior trace yet (reset records ghost +)" }
        "${view(m)}\n---\nCOURSE ${stage_ribbon(m)}  Attempt #${m.attempt.to_str()}  Pierced ${m.pierced.to_str()}  Tail ${m.tailwinds.to_str()}  Turb ${m.turbulence.to_str()}\nMEDALS  Bronze: clear  Silver: <=${par_moves(m.seed).to_str()}m/<=${(par_fuel(m.seed) + 25).to_str()}f/<=1t  Gold: <=${par_moves(m.seed).to_str()}m/<=${par_fuel(m.seed).to_str()}f/0t/${stages.to_str()}*\nTRACE   ${ghost_note}"
    } else {
        view(m)
    }

# --- Records, capabilities, and snapshot/restore ---

coord_json : Coord -> Str
coord_json = |c| "{\"p\":${c.p.to_str()},\"x\":${c.x.to_str()},\"y\":${c.y.to_str()},\"k\":\"${c.k}\"}"

trace_json : List(Coord) -> Str
trace_json = |pts| "[${Str.join_with(List.map(pts, coord_json), ",")}]"

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_scale_records_score(id_raw_records(m), m.difficulty), Cohort.cohort_for_difficulty(m.difficulty))

id_scale_records_score : Str, Str -> Str
id_scale_records_score = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        id_scale_json_u64_all(raw, "\"score\":", d, "")
    }
}

id_scale_json_u64_all : Str, Str, Str, Str -> Str
id_scale_json_u64_all = |remaining, needle, difficulty, acc|
    match Str.split_first(remaining, needle) {
        Err(_) => "${acc}${remaining}"
        Ok(parts) => {
            after = Str.trim_start(parts.after)
            after_bytes = Str.to_utf8(after)
            parsed = id_scan_u64_digits(after_bytes, 0, 0)
            if parsed.digits == 0 {
                id_scale_json_u64_all(parts.after, needle, difficulty, "${acc}${parts.before}${needle}")
            } else {
                scaled = Cohort.difficulty_score_bonus(parsed.value, difficulty)
                rest_str = match Str.from_utf8(List.drop_first(after_bytes, parsed.digits)) {
                    Ok(s) => s
                    Err(_) => ""
                }
                id_scale_json_u64_all(rest_str, needle, difficulty, "${acc}${parts.before}${needle}${U64.to_str(scaled)}")
            }
        }
    }

id_scan_u64_digits : List(U8), U64, U64 -> { value : U64, digits : U64 }
id_scan_u64_digits = |bytes, idx, acc|
    match List.get(bytes, idx) {
        Err(_) => { value: acc, digits: idx }
        Ok(b) =>
            if b >= 48 and b <= 57 {
                digit = (b - 48).to_u64()
                next_acc = if acc > 1844674407370955160 { acc } else { acc * 10 + digit }
                id_scan_u64_digits(bytes, idx + 1, next_acc)
            } else {
                { value: acc, digits: idx }
            }
    }


id_raw_records : Model -> Str
id_raw_records = |m| {
    outcome = if won(m) { "won" } else if m.crashed { "lost" } else { "in_progress" }
    paused_json = if m.paused { "true" } else { "false" }
    stages = total_stages(m.seed)
    count = passes_cleared(m).to_str()
    cur_medal = medal_name(medal_code(m))
    best_med = medal_name(m.best_medal)
    "{\"passes\":${count},\"folds\":${m.folds.to_str()},\"stars\":${m.stars.to_str()},\"perches\":${m.perches.to_str()},\"seed\":${m.seed.to_str()},\"stages\":${stages.to_str()},\"paused\":${paused_json},\"moves\":${m.moves.to_str()},\"par_moves\":${par_moves(m.seed).to_str()},\"fuel\":${m.fuel.to_str()},\"fuel_spent\":${m.fuel_spent.to_str()},\"par_fuel\":${par_fuel(m.seed).to_str()},\"boosts\":${m.boosts.to_str()},\"drifts\":${m.drifts.to_str()},\"pierced\":${m.pierced.to_str()},\"tailwinds\":${m.tailwinds.to_str()},\"turbulence\":${m.turbulence.to_str()},\"medal\":\"${cur_medal}\",\"best_score\":${m.best_score.to_str()},\"best_medal\":\"${best_med}\",\"attempt\":${m.attempt.to_str()},\"debt\":${m.debt.to_str()},\"hints\":${m.hints.to_str()},\"undos\":${m.undos.to_str()},\"relief\":${m.relief.to_str()},\"tape\":\"${m.tape}\",\"last_tape\":\"${m.last_tape}\",\"trace\":${trace_json(m.trace)},\"last_trace\":${trace_json(m.last_trace)},\"app_result\":{\"app_id\":\"paper-comet\",\"result_kind\":\"completion\",\"players\":[\"pilot\"],\"outcome\":\"${outcome}\",\"score\":${score(m).to_str()},\"summary\":\"${count} of ${stages.to_str()} passes crossed [${cur_medal}]\"}}"
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.x > 0 and !over(m) and !m.paused, beat_ms(m))

play : Model, Str -> Model
play = |m, keys| List.fold(Str.to_utf8(keys), m, |prior, b| update(prior, 1, letter(b)))

valid_medal_code : Str -> Bool
valid_medal_code = |code| code == "N" or code == "B" or code == "S" or code == "G"

valid_tape : Str -> Bool
valid_tape = |tape| {
    bytes = Str.to_utf8(tape)
    List.len(bytes) <= max_tape_len
        and List.all(bytes, |b| b == 'w' or b == 'd' or b == 's' or b == 'b' or b == 'e')
}

snap_flags : Model -> Str
snap_flags = |m|
    if m.paused and m.hint_shown { "PH" }
    else if m.paused { "P" }
    else if m.hint_shown { "H" }
    else { "-" }

snapshot : Model -> Str
snapshot = |id_snap_m| id_snap_with_difficulty(id_raw_snapshot(id_snap_m), id_snap_m.difficulty)

id_snap_with_difficulty : Str, Str -> Str
id_snap_with_difficulty = |raw, difficulty| {
    d = Cohort.normalize_difficulty(difficulty)
    if d == "normal" {
        raw
    } else {
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
            if Str.contains(trimmed, "\"difficulty\":") {
                raw
            } else {
                prefix = Str.drop_suffix(trimmed, "}")
                sep = if Str.trim(prefix) == "{" { "" } else { "," }
                "${prefix}${sep}\"difficulty\":\"${d}\"}"
            }
        } else if Str.contains(raw, "|diff=") {
            raw
        } else {
            "${raw}|diff=${d}"
        }
    }
}

id_parse_snap_difficulty : Str -> Str
id_parse_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, "\"difficulty\":\"") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Err(_) => "normal"
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => "normal"
            Ok(parts) =>
                match Str.split_first(parts.after, "|") {
                    Err(_) => Cohort.normalize_difficulty(parts.after)
                    Ok(val_parts) => Cohort.normalize_difficulty(val_parts.before)
                }
        }
    }
}

id_strip_snap_difficulty : Str -> Str
id_strip_snap_difficulty = |raw| {
    trimmed = Str.trim(raw)
    if Str.starts_with(trimmed, "{") and Str.ends_with(trimmed, "}") {
        match Str.split_last(trimmed, ",\"difficulty\":\"") {
            Ok(parts) =>
                match Str.split_first(parts.after, "\"") {
                    Ok(rest) => if rest.after == "}" { "${parts.before}}" } else { raw }
                    Err(_) => raw
                }
            Err(_) =>
                match Str.split_last(trimmed, "{\"difficulty\":\"") {
                    Ok(parts) =>
                        if parts.before == "" {
                            match Str.split_first(parts.after, "\"") {
                                Ok(rest) => if rest.after == "}" { "{}" } else { raw }
                                Err(_) => raw
                            }
                        } else {
                            raw
                        }
                    Err(_) => raw
                }
        }
    } else {
        match Str.split_last(raw, "|diff=") {
            Err(_) => raw
            Ok(parts) => parts.before
        }
    }
}

id_raw_snapshot : Model -> Str
id_raw_snapshot = |m| {
    base = "${snap_ver}|${m.seed.to_str()}|${m.best_score.to_str()}|${m.best_medal}|${m.attempt.to_str()}|${m.last_tape}|${m.tape}|${m.debt.to_str()}|${m.hints.to_str()}|${m.undos.to_str()}|${m.relief.to_str()}|${snap_flags(m)}"
    if m.endless { "${base}|E" } else { base }
}

# Max live (pre-win-banking) score along a tape, for validating legacy
# PC2 saves whose best_score was the live-updated maximum.
legacy_live_best : U64, Str -> U64
legacy_live_best = |seed, tape|
    List.fold(Str.to_utf8(tape), { model: init(seed), best: 0 }, |acc, b| {
        k = letter(b)
        simulated = if over(acc.model) or !can_move(acc.model, k) { acc.model } else { fly(acc.model, k) }
        { model: simulated, best: RocNum.max_u64(acc.best, score(simulated)) }
    }).best

# Shared carry/replay construction. The ghost tape is re-flown on this
# seed: after Next it is the winning line from the prior course and may
# end early here, so a truncated ghost replay is accepted (ghost only).
carry_replay : U64, U64, Str, U64, Str, Str, U64, U64, U64, U64 -> Model
carry_replay = |seed, best_sc, best_m, att, last_t, cur_t, debt_v, hints_v, undos_v, relief_v|
    carry_replay_mode(seed, best_sc, best_m, att, last_t, cur_t, debt_v, hints_v, undos_v, relief_v, Bool.False)

carry_replay_mode : U64, U64, Str, U64, Str, Str, U64, U64, U64, U64, Bool -> Model
carry_replay_mode = |seed, best_sc, best_m, att, last_t, cur_t, debt_v, hints_v, undos_v, relief_v, is_endless| {
    base = { ..init(seed), endless: is_endless }
    last_model = if last_t == "" { base } else { play(base, last_t) }
    carry = {
        ..base,
        best_score: best_sc,
        best_medal: best_m,
        attempt: att,
        last_tape: last_t,
        last_trace: if last_t == "" { [] } else { last_model.trace },
        debt: debt_v,
        hints: hints_v,
        undos: undos_v,
        relief: relief_v,
    }
    play(carry, cur_t)
}

fields_bounded : U64, U64, U64, Str, Str -> Bool
fields_bounded = |seed, best_sc, att, last_t, cur_t|
    seed <= max_seed and best_sc <= max_best and att >= 1 and att <= max_attempt
        and valid_tape(last_t) and valid_tape(cur_t)
        and ((att == 1 and last_t == "") or (att > 1 and last_t != ""))

# Legacy PC2|<seed>|<best>|<medal>|<attempt>|<last>|<tape>[|P]: debt and
# assist counts did not exist, so they restore as 0. Attempt-1 best must
# equal the old live maximum exactly; later attempts must bank at least
# the live maximum (old snapshot-equality semantics), within bounds.
restore_legacy : Str, Str, Str, Str, Str, Str, Bool -> Model
restore_legacy = |seed_s, best_s, best_m, att_s, last_t, cur_t, is_paused|
    if !valid_medal_code(best_m) {
        init(0)
    } else {
        match (U64.from_str(seed_s), U64.from_str(best_s), U64.from_str(att_s)) {
            (Ok(seed), Ok(best_sc), Ok(att)) => {
                live_best = legacy_live_best(seed, cur_t)
                replayed = carry_replay(seed, if att == 1 { 0 } else { best_sc }, if att == 1 { "N" } else { best_m }, att, last_t, cur_t, 0, 0, 0, 0)
                best_ok =
                    if att == 1 {
                        best_sc == live_best and best_m == (if won(replayed) { medal_code(replayed) } else { "N" })
                    } else {
                        best_sc >= live_best and medal_rank(best_m) >= (if won(replayed) { medal_rank(medal_code(replayed)) } else { 0 })
                    }
                if !fields_bounded(seed, best_sc, att, last_t, cur_t) or !best_ok or (is_paused and over(replayed)) {
                    init(0)
                } else {
                    # Restore the banked best the legacy save carried
                    # (attempt 1: the live maximum it recorded).
                    banked =
                        if att == 1 {
                            replayed
                        } else {
                            { ..replayed, best_score: RocNum.max_u64(replayed.best_score, best_sc), best_medal: if medal_rank(best_m) > medal_rank(replayed.best_medal) { best_m } else { replayed.best_medal } }
                        }
                    if is_paused { { ..banked, paused: Bool.True } } else { banked }
                }
            }
            _ => init(0)
        }
    }

# PC3 adds bounded debt/hints/undos/relief/flags. Attempt-1 best is
# exact (0, or the win score: best banks only on a win and no assist is
# possible after it); later attempts bank at least the current win.
restore_current : Str, Str, Str, Str, Str, Str, Str, Str, Str, Str, Str, Str, Bool -> Model
restore_current = |text, seed_s, best_s, best_m, att_s, last_t, cur_t, debt_s, hints_s, undos_s, relief_s, flags, is_endless|
    if !valid_medal_code(best_m) or !(flags == "-" or flags == "P" or flags == "H" or flags == "PH") {
        init(0)
    } else {
        match (U64.from_str(seed_s), U64.from_str(best_s), U64.from_str(att_s), U64.from_str(debt_s), U64.from_str(hints_s), U64.from_str(undos_s), U64.from_str(relief_s)) {
            (Ok(seed), Ok(best_sc), Ok(att), Ok(debt_v), Ok(hints_v), Ok(undos_v), Ok(relief_v)) => {
                replayed = carry_replay_mode(seed, best_sc, best_m, att, last_t, cur_t, debt_v, hints_v, undos_v, relief_v, is_endless)
                resumed = {
                    ..replayed,
                    paused: (flags == "P" or flags == "PH") and !over(replayed),
                    hint_shown: (flags == "H" or flags == "PH") and !over(replayed),
                }
                best_ok =
                    if att == 1 {
                        best_sc == (if won(replayed) { score(replayed) } else { 0 })
                            and best_m == (if won(replayed) { medal_code(replayed) } else { "N" })
                    } else {
                        best_sc >= (if won(replayed) { score(replayed) } else { 0 })
                            and medal_rank(best_m) >= (if won(replayed) { medal_rank(medal_code(replayed)) } else { 0 })
                    }
                bounded = fields_bounded(seed, best_sc, att, last_t, cur_t)
                    and debt_v <= max_debt and hints_v <= max_hints and undos_v <= max_undos and relief_v <= 3
                    and debt_v >= hints_v * hint_cost + undos_v * undo_cost
                    and !(over(replayed) and flags != "-")
                if bounded and best_ok and snapshot(resumed) == text { resumed } else { init(0) }
            }
            _ => init(0)
        }
    }

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| {
    if List.len(Str.to_utf8(text)) > max_snap_len {
        init(0)
    } else {
        parts = Str.split_on(text, "|")
        match parts {
            [ver, seed_s, best_s, best_m, att_s, last_t, cur_t] =>
                if ver == legacy_snap_ver { restore_legacy(seed_s, best_s, best_m, att_s, last_t, cur_t, Bool.False) } else { init(0) }
            [ver, seed_s, best_s, best_m, att_s, last_t, cur_t, "P"] =>
                if ver == legacy_snap_ver { restore_legacy(seed_s, best_s, best_m, att_s, last_t, cur_t, Bool.True) } else { init(0) }
            [ver, seed_s, best_s, best_m, att_s, last_t, cur_t, debt_s, hints_s, undos_s, relief_s, flags] =>
                if ver == snap_ver { restore_current(text, seed_s, best_s, best_m, att_s, last_t, cur_t, debt_s, hints_s, undos_s, relief_s, flags, Bool.False) } else { init(0) }
            [ver, seed_s, best_s, best_m, att_s, last_t, cur_t, debt_s, hints_s, undos_s, relief_s, flags, "E"] =>
                if ver == snap_ver { restore_current(text, seed_s, best_s, best_m, att_s, last_t, cur_t, debt_s, hints_s, undos_s, relief_s, flags, Bool.True) } else { init(0) }
            _ => init(0)
        }
    }
}

# --- Inline expect tests ---

first_perch : Model
first_perch = play(init(0), "dddd")

last_pass : Model
last_pass = play(init(0), "dddddwddddwddsdddwddddwd")

home : Model
home = play(last_pass, "dddwddsdwddd")

# Classic seed-0 compatibility and core pass progression
expect play(init(0), "dd").y == 3
expect first_perch.folds == 3 and first_perch.perches == 1 and first_perch.fuel == 100
expect last_pass.folds == 0 and last_pass.pass_no == 3
expect play(last_pass, "w").tape == last_pass.tape and Str.contains(play(last_pass, "w").error, "ERROR") and play(last_pass, "ddd").folds == 1
expect won(home) and home.perches == 4 and home.stars == 3 and home.folds == 0
expect medal_code(home) == "G" and score(home) == 410 and home.best_score == 410
expect play(init(0), "sss").crashed and play(home, "s").tape == home.tape and Str.contains(play(home, "s").error, "ERROR")

# Fuel / drift regeneration and boost / flare mechanics
expect play(init(0), "e").y == 2 and play(init(0), "e").stars == 1 and play(init(0), "e").fuel == 25
expect play(init(0), "b").y == 3 and play(init(0), "b").fuel == 35 and play(init(0), "b").boosts == 1
expect play(play(init(0), "bb"), "b").tape == "bb" and Str.contains(play(play(init(0), "bb"), "b").error, "ERROR")
expect play(play(init(0), "bb"), "e").tape == "bb" and Str.contains(play(play(init(0), "bb"), "e").error, "ERROR")
expect play(play(init(0), "b"), "e").fuel == 0 and play(play(init(0), "b"), "e").y == 2
expect play(play(init(0), "b"), "d").fuel == 47
expect play(play(init(0), "b"), "s").fuel == 57
expect play(play(init(0), "e"), "d").fuel == 37

# Headwind deflection vs boost-piercing (seed 0, pass 1, (5,3) is '<')
to_headwind : Model
to_headwind = play(init(0), "dddb")
expect to_headwind.x == 4 and to_headwind.y == 4 and tile(0, 1, 5, 3) == "<"
expect play(to_headwind, "w").y == 4 and play(to_headwind, "w").turbulence == 1
expect resolve_step(0, 1, 4, 4, 2, 60, 0, "e").pierced
expect resolve_step(0, 1, 4, 4, 2, 60, 0, "e").y == 3

# Boost pierces headwind at (5, corridor_y) cleanly on seed 1 corridor
s1_head : Model
s1_head = play(init(1), "bb")
expect total_stages(1) == 4 and par_moves(1) == 48 and par_fuel(1) == 80
expect tile(1, 1, 5, corridor_y(1, 1, 5)) == "<"
expect resolve_step(1, 1, 4, corridor_y(1, 1, 5), 2, 60, 0, "b").pierced
expect resolve_step(1, 1, 4, corridor_y(1, 1, 5), 2, 60, 0, "b").y == corridor_y(1, 1, 5)
expect resolve_step(1, 1, 4, RocNum.sub_floor(corridor_y(1, 1, 5), 1), 2, 60, 0, "d").turbulence

# Downdraft shear vs boost pierce (seed 0, pass 1, (2,2) is 'v')
expect resolve_step(0, 1, 1, 2, 2, 60, 0, "b").pierced
expect resolve_step(0, 1, 1, 2, 2, 60, 0, "b").y == 2
expect resolve_step(0, 1, 1, 2, 2, 60, 0, "d").turbulence == Bool.False
expect resolve_step(0, 1, 1, 1, 2, 60, 0, "d").turbulence and resolve_step(0, 1, 1, 1, 2, 60, 0, "d").y == 3

# Tailwind bonus (seed 0, pass 1, (3,3) is '~')
expect resolve_step(0, 1, 2, 2, 2, 50, 0, "d").tailwind
expect resolve_step(0, 1, 2, 2, 2, 50, 0, "d").fuel == 77

# Seeded course variation and corridor cliff-free invariant across seeds 1..6
expect stage_goal_y(1, 1) >= 2 and stage_goal_y(1, 1) <= 6
expect List.all([1, 2, 3, 4, 5, 6], |sd|
    List.all([1, 2, 3, 4], |p|
        List.all([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], |x| {
            ly = corridor_y(sd, p, x)
            t = tile(sd, p, x, ly)
            t != "#" and tile(sd, p, x, ly + 1) != "#"
        })
    )
)
expect s1_head.pass_no == 1 and s1_head.x == 2 and s1_head.boosts == 2

# Par medal distinctions (Gold vs Silver vs Bronze on seed 0)
expect medal_code({ ..home, turbulence: 1 }) == "S"
expect medal_code({ ..home, fuel_spent: 80 }) == "S"
expect medal_code({ ..home, turbulence: 2 }) == "B"
expect medal_code({ ..home, moves: 37 }) == "B"
expect medal_code({ ..home, stars: 2 }) == "S"

# Attempt trace recording, best score retention, and ghost overlay
after_reset : Model
after_reset = update(home, 1, "reset")
expect after_reset.attempt == 2 and after_reset.best_score == 410 and after_reset.best_medal == "G"
expect after_reset.last_tape == home.tape and List.len(after_reset.last_trace) == List.len(home.trace)
expect List.len(after_reset.trace) == 1 and after_reset.x == 0 and after_reset.moves == 0

# Trajectory preview and layout rendering
expect List.len(project_glide(init(0), 3)) == 3
expect List.len(Str.split_on(view(init(0)), "NEXT")) == 2
expect List.len(Str.split_on(layout(after_reset, 80, 24), "COURSE")) == 2
expect List.len(Str.split_on(view(after_reset), "+")) >= 2

# Records JSON validity
expect match RocJson.decode(records(home)) { Ok(_) => Bool.True, Err(_) => Bool.False }
expect match RocJson.decode(records(after_reset)) { Ok(_) => Bool.True, Err(_) => Bool.False }

# Snapshot / restore round-trip and tamper rejection
expect restore(snapshot(init(0))) == init(0)
expect restore(snapshot(init(7))) == init(7)
expect restore(snapshot(first_perch)) == first_perch
expect play(restore(snapshot(last_pass)), "dddwddsdwddd") == home
expect restore(snapshot(home)) == home
expect restore(snapshot(after_reset)) == after_reset
expect restore(snapshot(play(after_reset, "dd"))) == play(after_reset, "dd")
expect restore("PC2d") == init(0) and restore("PC1dx") == init(0)
expect restore("PC2|0|0|Z|1||") == init(0)
expect restore("PC2|0|0|N|1||dx") == init(0)
expect restore("PC2|0|999|N|1||") == init(0)
expect restore("PC2|0|0|N|1|d|") == init(0)

# Full 4-stage seeded course completion (seed 1) and round-trip snapshot
seed1_home : Model
seed1_home = play(init(1), "dswwbeddbbdbdbdddwddedwedbdddwddebswdbdewsdddedb")
expect won(seed1_home) and seed1_home.pass_no == 4 and seed1_home.moves == 48
expect seed1_home.boosts > 0 and seed1_home.drifts > 0
expect restore(snapshot(seed1_home)) == seed1_home
expect match RocJson.decode(records(seed1_home)) { Ok(_) => Bool.True, Err(_) => Bool.False }

# Buttons / words / arrows / capitals canonicalise to the tape tokens
expect update(init(0), 1, "Glide") == play(init(0), "d") and update(init(0), 1, "right") == play(init(0), "d")
expect update(init(0), 1, "→") == play(init(0), "d") and update(init(0), 1, "D") == play(init(0), "d")
expect update(init(0), 1, "Fold") == play(init(0), "w") and update(init(0), 1, "up") == play(init(0), "w")
expect update(init(0), 1, "ArrowUp") == play(init(0), "w") and update(init(0), 1, "↑") == play(init(0), "w")
expect update(init(0), 1, "Dive") == play(init(0), "s") and update(init(0), 1, "down") == play(init(0), "s")
expect update(init(0), 1, "Boost") == play(init(0), "b") and update(init(0), 1, "Flare") == play(init(0), "e")
expect update(init(0), 1, "glide").tape == "d" and snapshot(update(init(0), 1, "Glide")) == snapshot(play(init(0), "d"))
expect List.fold(["Glide", "glide", "right", "→"], init(0), |m, word| update(m, 1, word)) == first_perch
expect update(first_perch, 1, "restart").attempt == 2 and update(first_perch, 1, "R").attempt == 2
expect update(init(0), 1, "Enter") == play(init(0), "d") and update(first_perch, 1, "Enter").tape == first_perch.tape and Str.contains(update(first_perch, 1, "Enter").error, "ERROR")

# Clock: frozen on the perch, airborne subscription, tightening per pass/seed
expect beat_ms(init(0)) == 750 and beat_ms({ ..init(0), pass_no: 2 }) == 650 and beat_ms({ ..init(0), pass_no: 3 }) == 550
expect beat_ms(init(1)) == 725 and beat_ms({ ..init(1), pass_no: 4 }) == 425
expect wants(play(init(0), "d")) != wants(init(0))

# Goal / live-score / button row declared in the view text
expect List.len(Str.split_on(view(init(0)), "GOAL reach gate")) == 2
expect List.len(Str.split_on(view(init(0)), "SCORE 2 =")) == 2
expect buttons_line(init(0)) == "Buttons: [w] [d] [s] [b] [e] [hint] [pause] [enter]"
expect List.len(Str.split_on(view(home), "WIN:")) == 2 and List.len(Str.split_on(view(home), "medal gold")) == 2

# Danger / close warnings (glide-crash, doomed, gate proximity)
danger_glide : Model
danger_glide = play(init(0), "ddss")
expect danger_glide.x == 4 and danger_glide.y == 7 and safe_count(danger_glide) > 0
expect List.len(Str.split_on(warning_line(danger_glide), "DANGER: the clock auto-glide")) == 2
expect safe_count(play(init(0), "ss")) == 0
expect List.len(Str.split_on(warning_line(play(init(0), "ss")), "DANGER: no safe move")) == 2
close_gate : Model
close_gate = play(last_pass, "dddwddsdwd")
expect close_gate.x == 10 and !over(close_gate)
expect List.len(Str.split_on(warning_line(close_gate), "CLOSE: gate")) == 2

# Win -> Next opens the seeded course; crash -> Next retries; no mid-run skip
next_model : Model
next_model = update(home, 1, "Next")
expect next_model.seed == 1 and next_model.pass_no == 1 and next_model.x == 0 and next_model.tape == ""
expect next_model.attempt == 2 and next_model.best_score == 410 and next_model.best_medal == "G"
expect next_model.last_tape == home.tape and update(home, 1, "n") == next_model
expect update(home, 1, "Enter") == next_model and update(first_perch, 1, "next").tape == first_perch.tape and Str.contains(update(first_perch, 1, "next").error, "ERROR")
expect restore(snapshot(next_model)) == next_model
expect won(play(next_model, "dswwbeddbbdbdbdddwddedwedbdddwddebswdbdewsdddedb"))
crashed_model : Model
crashed_model = play(init(0), "sss")
retry_model : Model
retry_model = update(crashed_model, 1, "next")
expect crashed_model.crashed and retry_model.seed == 0 and retry_model.attempt == 2 and retry_model.x == 0
expect retry_model.last_tape == "sss" and update(crashed_model, 1, " ") == retry_model
expect restore(snapshot(retry_model)) == retry_model
expect List.len(Str.split_on(view(crashed_model), "CRASH:")) == 2

# Legacy PC2 save still restores (its best_score was the live maximum;
# validated, then dropped on attempt 1 where best now banks only on win)
expect restore("PC2|0|${score(first_perch).to_str()}|N|1||dddd") == first_perch
expect restore("PC2|0|${score(first_perch).to_str()}|N|1||dddd|P") == { ..first_perch, paused: Bool.True }
expect restore("PC2|1000000|0|N|1||") == init(0) and restore("PC2|0|2001|N|2|d|") == init(0)

# Undo aliases canonicalise; undo is mid-run only, capped and
# debt-charged, preserves ghost/attempt, lowers banked best by the
# debt delta, and round-trips through snapshot/restore. Undo after a
# crash/win is a loud ERROR with zero state change.
expect canonical("undo") == "undo" and canonical("Undo") == "undo" and canonical("UNDO") == "undo"
expect canonical("u") == "undo" and canonical("U") == "undo" and canonical("z") == "undo" and canonical("Z") == "undo" and canonical("Backspace") == "undo"
expect update(init(0), 1, "undo").tape == "" and Str.contains(update(init(0), 1, "undo").error, "ERROR")
expect update(play(init(0), "dddw"), 1, "undo").tape == "ddd" and update(play(init(0), "dddw"), 1, "undo").debt == 20 and update(play(init(0), "dddw"), 1, "undo").undos == 1
expect update(play(init(0), "sss"), 1, "undo").crashed and Str.contains(update(play(init(0), "sss"), 1, "Backspace").error, "ERROR")
expect won(update(home, 1, "undo")) and Str.contains(update(home, 1, "undo").error, "ERROR")
expect restore(snapshot(update(play(init(0), "dddw"), 1, "undo"))) == update(play(init(0), "dddw"), 1, "undo")
expect update(play(after_reset, "dd"), 1, "U").tape == "d"
expect update(play(after_reset, "dd"), 1, "undo").best_score == 390 and update(play(after_reset, "dd"), 1, "undo").best_medal == "G"
expect update(play(after_reset, "dd"), 1, "undo").attempt == 2 and update(play(after_reset, "dd"), 1, "undo").last_tape == home.tape
expect restore(snapshot(update(play(after_reset, "dd"), 1, "undo"))) == update(play(after_reset, "dd"), 1, "undo")
expect buttons_line(home) == "Buttons: [next] [reset] [enter]"
expect buttons_line(crashed_model) == "Buttons: [next] [reset] [enter]"

# Best-move hint: locked by default (no oracle in view), paid per
# reveal with debt + cap, assisted attempts cap at bronze.
expect canonical("hint") == "hint" and canonical("h") == "hint" and canonical("?") == "hint"
expect Str.contains(view(init(0)), "HINT locked") and !Str.contains(view(init(0)), "[w] Fold (climb")
expect update(init(0), 1, "hint").hints == 1 and update(init(0), 1, "hint").debt == 15 and update(init(0), 1, "hint").hint_shown
expect Str.contains(view(update(init(0), 1, "hint")), "HINT [w] Fold")
expect update(update(init(0), 1, "hint"), 1, "hint").debt == 15 and Str.contains(update(update(init(0), 1, "hint"), 1, "hint").error, "ERROR")
expect Str.contains(update(home, 1, "hint").error, "ERROR") and won(update(home, 1, "hint"))
expect hint_key(init(0)) == "w"
expect hint_key({ ..init(0), x: 2, y: 5 }) == "b" and hint_points({ ..init(0), x: 2, y: 5 }, "d") == 0
expect restore(snapshot(update(init(0), 1, "hint"))) == update(init(0), 1, "hint")
expect {
    assisted = play(update(init(0), 1, "hint"), home.tape)
    won(assisted) and medal_code(assisted) == "B" and score(assisted) == 335 and assisted.best_score == 335
}

# Junk / dead commands are loud ERRORs with zero state change, and a
# later legal move clears the error.
expect update(init(0), 1, "xyzzy").tape == "" and Str.contains(view(update(init(0), 1, "xyzzy")), "ERROR unknown command")
expect update(update(init(0), 1, "xyzzy"), 1, "d") == play(init(0), "d")
expect Str.contains(update(init(0), 1, "reset").error, "ERROR")
expect buttons_line(play(init(0), "bb")) == "Buttons: [w] [d] [s] [hint] [undo] [pause] [reset]"

# Abort-reset debt, crash relief, win escalation, caps, forgery bounds.
expect update(first_perch, 1, "reset").debt == 10 and update(first_perch, 1, "reset").best_score == 0
expect first_perch.best_score == 0
expect retry_model.relief == 1 and beat_ms(retry_model) == beat_ms(init(0)) + 50
expect next_model.relief == 0 and beat_ms(next_model) < beat_ms(init(0))
expect restore(snapshot(update(first_perch, 1, "reset"))) == update(first_perch, 1, "reset")
expect {
    h1 = update(init(0), 1, "hint")
    h2 = update(play(h1, "d"), 1, "hint")
    h3 = update(play(h2, "d"), 1, "hint")
    h4 = update(play(h3, "d"), 1, "hint")
    h3.hints == 3 and h3.debt == 45 and h4.hints == 3 and Str.contains(h4.error, "ERROR")
}
expect {
    u1 = update(play(init(0), "dd"), 1, "undo")
    u2 = update(play(u1, "d"), 1, "undo")
    u3 = update(play(u2, "d"), 1, "undo")
    u4 = update(play(u3, "d"), 1, "undo")
    u3.undos == 3 and u3.debt == 60 and u4.undos == 3 and Str.contains(u4.error, "ERROR")
}
expect restore("PC3|0|0|N|1|||2001|0|0|0|-") == init(0)
expect restore("PC3|0|0|N|1|||45|4|0|0|-") == init(0)
expect restore("PC3|0|0|N|1|||0|1|0|0|H") == init(0)
expect restore("PC3|0|500|G|1|||0|0|0|0|-") == init(0)
expect restore("PC3|1000000|0|N|1|||0|0|0|0|-") == init(0)
expect Str.contains(view(init(0)), "GRADE") and Str.contains(view(init(0)), "GOAL")

# Oracle: pause freezes auto-glide ticks and moves, drops time.tick
# subscription, resumes cleanly, persists in PC3 flags, and rejects won/crashed P.
expect {
    flying = play(init(0), "dd")
    paused = update(flying, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick") == paused
        and update(paused, 0, "{\"cap\":\"time.tick\"}") == paused
        and update(paused, 1, "d").tape == paused.tape and Str.contains(update(paused, 1, "d").error, "ERROR")
        and Str.contains(update(paused, 1, "undo").error, "ERROR")
        and (wants(paused) == "{}")
        and Str.contains(wants(flying), "time.tick")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "[resume]")
        and Str.contains(view(init(0)), "Costs: w fold")
        and Str.contains(view(init(0)), "[pause]")
        and Str.contains(records(paused), "\"paused\":true")
        and restore(snapshot(paused)) == paused
        and restore("${snapshot(paused)}|P") == init(0)
        and restore("${snapshot(home)}|P") == init(0)
        and update(paused, 1, "reset") == { ..update(flying, 1, "reset"), paused: Bool.False }
        and won(update(home, 1, "pause")) and Str.contains(update(home, 1, "pause").error, "ERROR")
}

# Endless mode flies past pass 3 into pass 4 without stopping on won, preserving score/stars and tightening beat_ms.
expect {
    e0 = update(init(0), 1, "endless")
    e4 = play(play(e0, "dddddwddddwddsdddwddddwd"), "dddwddsdwddd")
    e0.endless
        and !won(e4)
        and !over(e4)
        and e4.pass_no == 4
        and e4.stars == 3
        and score(e4) >= 330
        and beat_ms(e4) < beat_ms(init(0))
        and restore(snapshot(e4)) == e4
}

# Oracle (R4.10, R4.16): OptionalCap runtime refusal suppresses time.tick:150 in wants without crashing,
# and selectable difficulty updates emitted Cohort fields in records().
expect {
    m_active = update(init(1), 1, "tick")
    m_refused = update(m_active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:150\",\"ok\":false,\"error\":\"cap_denied\"}")
    m_easy = update(init(1), 1, "difficulty easy")
    m_norm = init(1)
    m_hard = update(init(1), 1, "difficulty hard")
    OptionalCap.is_refused(m_refused.refused_caps, "time.tick")
        and !Str.contains(wants(m_refused), "time.tick")
        and view(m_refused) != ""
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
}

# Oracle (Cohort effect + additive snapshot): hard difficulty scales emitted score higher than normal/easy,
# and additive snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    easy_m = update(base, 1, "difficulty easy")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    sample = "{\"score\":100}"
    Str.contains(id_scale_records_score(sample, "hard"), "\"score\":150")
        and Str.contains(id_scale_records_score(sample, "normal"), "\"score\":100")
        and Str.contains(id_scale_records_score(sample, "easy"), "\"score\":75")
        and Str.contains(records(hard_m), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(easy_m), "\"board_variant\":\"diff:easy\"")
        and hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
