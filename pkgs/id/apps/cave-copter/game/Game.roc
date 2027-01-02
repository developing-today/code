import lib.RocCap
import lib.RocText
import replay.Overlay
import graph.Graph
import kit.Tape
import rng.Rng
import lib.RocList
import json.JsonText
import kit.Record
import primitives.OptionalCap
import primitives.Cohort

# Cave Copter: keep a one-button copter clear of a narrowing seeded cave.
#
# GOAL: fly 240 columns out of the cave, then take Next cave to bank the
# win. DANGER: touching ceiling or floor rock ends the flight, and the gap
# closes as you go. The cave is 12 rows tall. Each column of it has a
# ceiling (every row at or above `wall_top`) and a floor (every row at or
# below the ceiling plus the gap plus one). The ceiling drifts by at most
# one row every second column, from a Park-Miller stream seeded by the run,
# so the whole cave is a pure function of the seed, the level, the streak
# and the distance. The gap starts at 8 rows and closes by one every 40
# columns, down to 5 on Easy, 4 on Normal and 3 on Hard (all reached
# before the finish; banked caves shift the schedule earlier still).
#
# Height is kept in quarter rows. Every beat the copter moves one column and
# its climb speed changes by one quarter row: up while the engine runs, down
# while it is off, never faster than 3 either way. Thrust toggles the engine,
# the terminal's stand-in for holding a button. Touching rock (or spending
# all 600 inputs) loses; reaching column 240 wins.
#
# Second pass: every state declares a verbatim `Buttons:` row whose labels
# work typed exactly as shown (any case) in text and terminal alike; every
# refused command answers with a NOTICE instead of silence. Hint is capped
# at 3 per flight and costs 75 points each, and only summarises the visible
# columns ahead. Next cave escalates: seed + 1 at the same chosen level, the
# gap closes sooner, the beat quickens, and a streak bonus is banked.
# `msg` is a small notice code (0 = none) so feedback survives snapshots.
Model : {
    seed : U64, difficulty : U64, tops : List(U64), dist : U64,
    y : U64, vel : U64, engine : Bool, phase : Str, path : Str,
    attempts : List(Overlay.Attempt), inspect : Str, paused : Bool,
    streak : U64, hints : U64, msg : U64, endless : Bool, banked : U64,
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

cave_rows : U64
cave_rows = 12

## Quarter rows per row.
sub : U64
sub = 4

cave_length : U64
cave_length = 240

screen : U64
screen = 24

copter_col : U64
copter_col = 3

## Climb speed is stored as `vel`, with 3 meaning level flight.
level_vel : U64
level_vel = 3

start_y : U64
start_y = 22

max_path : U64
max_path = 600

seed_count : U64
seed_count = 90

hint_cap : U64
hint_cap = 3

hint_cost : U64
hint_cost = 75

streak_cap : U64
streak_cap = 12

total : List(U64) -> U64
total = |xs| List.fold(xs, 0, |acc, x| acc + x)

narrowest : U64 -> U64
narrowest = |difficulty| if difficulty == 1 { 5 } else if difficulty == 2 { 4 } else { 3 }

## Open rows between ceiling and floor at a column.
gap : U64, U64 -> U64
gap = |difficulty, col| {
    steps = col / 40
    shrunk = if steps >= 5 { 3 } else { 8 - steps }
    least = narrowest(difficulty)
    if shrunk < least { least } else { shrunk }
}

## Escalation: each banked cave shifts the narrowing schedule earlier.
streak_offset : U64 -> U64
streak_offset = |streak| if streak >= 4 { 100 } else { streak * 25 }

gap_at : Model, U64 -> U64
gap_at = |m, col| gap(m.difficulty, col + streak_offset(m.streak))

beat_ms : Model -> U64
beat_ms = |m| if m.streak >= 4 { 150 } else { 250 - m.streak * 25 }

cave_at : U64, U64, U64 -> List(U64)
cave_at = |seed, difficulty, streak| {
    built = List.fold(RocList.indices(cave_length + screen), { rng: seed + 1, top: 1, tops: [] }, |acc, col| {
        drift = if col % 2 == 0 and col >= 8 {
            pick = Rng.park_miller_sample(acc.rng, 3)
            raised = if acc.top + pick.index == 0 { 0 } else { acc.top + pick.index - 1 }
            { rng: pick.rng, top: raised }
        } else { { rng: acc.rng, top: acc.top } }
        highest = 10 - gap(difficulty, col + streak_offset(streak))
        top = if drift.top > highest { highest } else { drift.top }
        { rng: drift.rng, top, tops: List.append(acc.tops, top) }
    })
    built.tops
}

cave : U64, U64 -> List(U64)
cave = |seed, difficulty| cave_at(seed, difficulty, 0)

wall_top : Model, U64 -> U64
wall_top = |m, col| List.get(m.tops, col) ?? 0

wall_bottom : Model, U64 -> U64
wall_bottom = |m, col| wall_top(m, col) + gap_at(m, col) + 1

start_at : U64, U64, U64 -> Model
start_at = |seed, difficulty, streak| {
    s = seed % seed_count
    {
        seed: s, difficulty, tops: cave_at(s, difficulty, streak), dist: 0,
        y: start_y, vel: level_vel, engine: Bool.False, phase: "in_progress", path: "",
        attempts: [], inspect: "", paused: Bool.False,
        streak: if streak > streak_cap { streak_cap } else { streak }, hints: 0, msg: 0, endless: Bool.False, banked: 0,
        refused_caps: [],
    }
}

start : U64, U64 -> Model
start = |seed, difficulty| start_at(seed, difficulty, 0)

init : U64 -> Model
init = |seed| start(seed, 2)

## ---- replay overlay & graph export ---------------------------------------------

trace_attempt : U64, U64, U64, Str, U64 -> Overlay.Attempt
trace_attempt = |seed, difficulty, streak, path, attempt_num| {
    s0 = start_at(seed, difficulty, streak)
    f0 : Overlay.Frame
    f0 = { tick: 0, x: 0, y: U64.to_i64_wrap(s0.y), state: "launch" }
    done = List.fold(Str.to_utf8(path), { sim: s0, frames: [f0] }, |acc, b| {
        if acc.sim.phase != "in_progress" {
            acc
        } else if b == 46 {
            next = capped(tick(acc.sim))
            st = if next.phase == "won" { "cleared" }
                else if next.phase == "lost" { "crash" }
                else if next.engine { "climb" }
                else { "fall" }
            fr : Overlay.Frame
            fr = { tick: next.dist, x: U64.to_i64_wrap(next.dist), y: U64.to_i64_wrap(next.y), state: st }
            { sim: next, frames: List.append(acc.frames, fr) }
        } else if b == 120 {
            next = capped({ ..acc.sim, engine: !acc.sim.engine, path: "${acc.sim.path}x" })
            st = if next.engine { "engine_on" } else { "engine_off" }
            fr : Overlay.Frame
            fr = { tick: next.dist, x: U64.to_i64_wrap(next.dist), y: U64.to_i64_wrap(next.y), state: st }
            { sim: next, frames: List.append(acc.frames, fr) }
        } else {
            acc
        }
    })
    end = done.sim
    outcome : Overlay.Outcome
    outcome =
        if end.phase == "won" {
            Cleared
        } else {
            cause =
                if Str.count_utf8_bytes(path) >= max_path { "move_cap" }
                else if end.phase == "lost" { "rock_collision" }
                else { "in_progress" }
            Failed({
                tick: end.dist,
                x: U64.to_i64_wrap(end.dist),
                y: U64.to_i64_wrap(end.y),
                cause: cause,
            })
        }
    {
        attempt_id: "cave-copter-s${(seed % seed_count).to_str()}-a${attempt_num.to_str()}",
        player_id: "p1",
        label: "Flight #${attempt_num.to_str()}",
        seed: seed % seed_count,
        frames: done.frames,
        outcome: outcome,
    }
}

build_timeline : Model -> Overlay.Timeline
build_timeline = |m| {
    base = List.fold(m.attempts, Overlay.empty, |tl, att| Overlay.add_attempt(tl, att))
    if m.path != "" or List.is_empty(m.attempts) {
        Overlay.add_attempt(base, trace_attempt(m.seed, m.difficulty, m.streak, m.path, List.len(m.attempts) + 1))
    } else {
        base
    }
}

replay_trace_json : Model -> Str
replay_trace_json = |m| Overlay.encode_json(build_timeline(m))

graph_records_json : Model -> Str
graph_records_json = |m| {
    trace = replay_trace_json(m)
    ops : List(Graph.Operation)
    ops = [
        Document("cave-copter:replay:seed${m.seed.to_str()}", trace),
        TextProperty("$0", "schema", "id.replay-overlay/v1"),
        TextProperty("$0", "app_id", "cave-copter"),
        TextProperty("$0", "phase", m.phase),
        IntProperty("$0", "seed", U64.to_i64_wrap(m.seed)),
        IntProperty("$0", "difficulty", U64.to_i64_wrap(m.difficulty)),
        IntProperty("$0", "distance", U64.to_i64_wrap(m.dist)),
        IntProperty("$0", "streak", U64.to_i64_wrap(m.streak)),
        IntProperty("$0", "hints_used", U64.to_i64_wrap(m.hints)),
        Link("$0", "produced_by", "cave-copter", "flight-trace", Bool.False),
    ]
    match Graph.plan(ops) {
        Ok(json) => json
        Err(_) => "{\"operations\":[]}"
    }
}

retry_run : Model -> Model
retry_run = |m| {
    next_attempts =
        if m.path == "" {
            m.attempts
        } else {
            tl = List.fold(m.attempts, Overlay.empty, |acc, att| Overlay.add_attempt(acc, att))
            updated = Overlay.add_attempt(tl, trace_attempt(m.seed, m.difficulty, m.streak, m.path, List.len(m.attempts) + 1))
            updated.attempts
        }
    fresh = start_at(m.seed, m.difficulty, m.streak)
    { ..fresh, attempts: next_attempts, inspect: "", msg: 11 }
}

## ---- play ----------------------------------------------------------------------

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

tick : Model -> Model
tick = |m| {
    dist = m.dist + 1
    vel = if m.engine { if m.vel == 0 { 0 } else { m.vel - 1 } } else if m.vel >= 6 { 6 } else { m.vel + 1 }
    moved = { ..m, dist, vel, path: "${m.path}." }
    if m.y + vel < level_vel {
        { ..moved, y: 0, phase: "lost" }
    } else {
        y = m.y + vel - level_vel
        row = y / sub
        col = dist + copter_col
        if row <= wall_top(m, col) or row >= wall_bottom(m, col) {
            { ..moved, y, phase: "lost" }
        } else if dist >= cave_length {
            if m.endless {
                cleared_pts = points({ ..moved, y, phase: "won" })
                next_streak = if m.streak + 1 > streak_cap { streak_cap } else { m.streak + 1 }
                fresh = start_at(m.seed + 1, m.difficulty, next_streak)
                { ..fresh, attempts: m.attempts, endless: Bool.True, banked: cleared_pts, msg: 13 }
            } else {
                { ..moved, y, phase: "won" }
            }
        } else {
            { ..moved, y }
        }
    }
}

## A run that has used every input slot ends.
capped : Model -> Model
capped = |m| Tape.capped(m, max_path)

## Commands are case-insensitive; Buttons labels work typed verbatim.
lower_key : Str -> Str
lower_key = |key| {
    bytes = List.map(Str.to_utf8(if key == " " { "space" } else { Str.trim(key) }), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    match Str.from_utf8(bytes) {
        Ok(k) => k
        Err(_) => key
    }
}

## A refusal changes nothing but the NOTICE (and closes any inspect panel
## so the NOTICE is actually visible); it never spends score or inputs.
refuse : Model, U64 -> Model
refuse = |m, code| { ..m, msg: code, inspect: "" }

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
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |m, _pid, key| {
    k = lower_key(key)
    if k == "reset" or k == "restart" {
        { ..start_at(m.seed, m.difficulty, m.streak), attempts: m.attempts, msg: 12 }
    } else if k == "endless" or k == "e" {
        if m.phase == "won" {
            cleared_pts = points(m)
            next_streak = if m.streak + 1 > streak_cap { streak_cap } else { m.streak + 1 }
            { ..start_at(m.seed + 1, m.difficulty, next_streak), attempts: m.attempts, endless: Bool.True, banked: cleared_pts, msg: 13 }
        } else {
            { ..m, endless: !m.endless, msg: 0, inspect: "" }
        }
    } else if k == "next" or k == "n" or k == "next cave" or k == "next-cave" {
        if m.phase == "won" {
            { ..start_at(m.seed + 1, m.difficulty, m.streak + 1), attempts: m.attempts, msg: 13 }
        } else {
            refuse(m, 2)
        }
    } else if k == "retry" or k == "again" {
        retry_run(m)
    } else if k == "trace" or k == "replay" {
        { ..m, msg: 0, inspect: if m.inspect == "trace" { "" } else { "trace" } }
    } else if k == "graph" {
        { ..m, msg: 0, inspect: if m.inspect == "graph" { "" } else { "graph" } }
    } else if k == "help" or k == "?" {
        { ..m, msg: 0, inspect: if m.inspect == "help" { "" } else { "help" } }
    } else if k == "hint" or k == "h" {
        if m.phase == "in_progress" and !m.paused and m.dist > 0 and m.hints < hint_cap {
            { ..m, hints: m.hints + 1, msg: 9, inspect: "" }
        } else {
            refuse(m, 8)
        }
    } else if k == "level" or k == "v" or k == "difficulty" {
        if m.phase == "in_progress" and !m.paused and m.path == "" {
            { ..start_at(m.seed, 1 + m.difficulty % 3, m.streak), attempts: m.attempts, msg: 10 }
        } else {
            refuse(m, 3)
        }
    } else if k == "pause" or k == "p" {
        if m.phase != "in_progress" {
            refuse(m, 6)
        } else if k == "pause" and m.paused {
            refuse(m, 6)
        } else if m.paused {
            { ..m, paused: Bool.False, inspect: "", msg: 15 }
        } else {
            { ..m, paused: Bool.True, inspect: "", msg: 14 }
        }
    } else if k == "resume" or k == "unpause" {
        if m.paused and m.phase == "in_progress" {
            { ..m, paused: Bool.False, inspect: "", msg: 15 }
        } else {
            refuse(m, 7)
        }
    } else if k == "thrust-on" {
        if m.phase != "in_progress" or m.paused {
            refuse(m, 4)
        } else if m.engine {
            refuse(m, 16)
        } else {
            { ..capped({ ..m, engine: Bool.True, path: "${m.path}x" }), inspect: "", msg: 0 }
        }
    } else if k == "thrust-off" {
        if m.phase != "in_progress" or m.paused {
            refuse(m, 4)
        } else if !m.engine {
            refuse(m, 17)
        } else {
            { ..capped({ ..m, engine: Bool.False, path: "${m.path}x" }), inspect: "", msg: 0 }
        }
    } else if k == "thrust" or k == "engine" or k == "x" or k == "w" or k == "up" or k == "arrowup" or k == "space" {
        # Momentary inputs record the same toggle byte as the keyboard
        # whenever they change state. Existing saves stay valid.
        if m.phase != "in_progress" or m.paused {
            refuse(m, 4)
        } else {
            { ..capped({ ..m, engine: !m.engine, path: "${m.path}x" }), inspect: "", msg: 0 }
        }
    } else if k == "tick" or k == "beat" or k == "step" or k == "." or RocCap.is_beat(k) {
        if m.phase != "in_progress" or m.paused or m.path == "" {
            refuse(m, 5)
        } else {
            { ..capped(tick(m)), inspect: "", msg: 0 }
        }
    } else {
        refuse(m, 1)
    }
}

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| RocCap.beat_subscription(m.path != "" and m.phase == "in_progress" and !m.paused, beat_ms(m))

## Distance + win bonus, scaled by level (Easy 3/4, Normal 1, Hard 5/4;
## a clean Normal win is still 2900), plus 300 per banked cave, minus
## 75 per hint. Floored at zero.
points : Model -> U64
points = |m| {
    base = if m.phase == "won" { m.dist * 10 + 500 } else { m.dist * 10 }
    gross = m.banked + base * (m.difficulty + 2) / 4 + (if m.endless { 0 } else { m.streak * 300 })
    cost = m.hints * hint_cost
    if gross > cost { gross - cost } else { 0 }
}

grade : Model -> Str
grade = |m|
    if m.phase == "won" and m.hints == 0 and (m.difficulty == 3 or m.streak >= 2) { "S" }
    else if m.phase == "won" and m.hints == 0 { "A" }
    else if m.phase == "won" and m.hints == 1 { "B" }
    else if m.phase == "won" { "C" }
    else if m.dist >= 180 { "C" }
    else if m.dist >= 120 { "D" }
    else if m.dist >= 60 { "E" }
    else { "F" }

## ---- view ----------------------------------------------------------------------

copter_row : Model -> U64
copter_row = |m| {
    row = m.y / sub
    if row >= cave_rows { cave_rows - 1 } else { row }
}

square : Model, U64, U64 -> Str
square = |m, row, col| {
    at = m.dist + col
    if col == copter_col and row == copter_row(m) {
        if m.phase == "lost" { "*" } else { "H" }
    } else if row <= wall_top(m, at) or row >= wall_bottom(m, at) {
        "#"
    } else { "." }
}

board : Model -> Str
board = |m| Str.join_with(List.map(RocList.indices(cave_rows), |row| Str.join_with(List.map(RocList.indices(screen), |col| square(m, row, col)), "")), "\n")

## Hint only summarises columns already on screen: the safe row band over
## the next 6 columns and whether to cut, start, or hold the engine.
hint_text : Model -> Str
hint_text = |m| {
    band = List.fold(RocList.indices(6), { top: 0, bottom: cave_rows }, |acc, i| {
        col = m.dist + copter_col + i
        t = wall_top(m, col)
        b = wall_bottom(m, col)
        { top: if t > acc.top { t } else { acc.top }, bottom: if b < acc.bottom { b } else { acc.bottom } }
    })
    hi = if band.bottom == 0 { 0 } else { band.bottom - 1 }
    lo = if band.top + 1 > hi { hi } else { band.top + 1 }
    advice =
        if copter_row(m) <= band.top + 1 { "Cut the engine now." }
        else if copter_row(m) + 1 >= band.bottom { "Start the engine now." }
        else { "Hold course." }
    "HINT ${m.hints.to_str()}/${hint_cap.to_str()} (-${hint_cost.to_str()} pts): aim rows ${lo.to_str()}-${hi.to_str()} over the next 6 columns. ${advice} ${(hint_cap - m.hints).to_str()} left."
}

msg_text : Model -> Str
msg_text = |m|
    if m.msg == 1 { "NOTICE: unknown command. Use a Buttons label, or Help." }
    else if m.msg == 2 { "NOTICE: Next cave is locked until you fly out (240 columns). Retry or Reset to fly." }
    else if m.msg == 3 and m.paused { "NOTICE: Level is locked while paused; resume first, and only before launch." }
    else if m.msg == 3 { "NOTICE: Level can only change before launch. Retry or Reset first." }
    else if m.msg == 4 and m.paused { "NOTICE: Thrust is locked while paused. Resume first." }
    else if m.msg == 4 { "NOTICE: this flight is over. Retry, Reset, or Next cave after a win." }
    else if m.msg == 5 and m.paused { "NOTICE: Tick is locked while paused. Resume first." }
    else if m.msg == 5 and m.phase != "in_progress" { "NOTICE: this flight is over. Retry, Reset, or Next cave after a win." }
    else if m.msg == 5 { "NOTICE: Tick needs a launched flight. Thrust first to start the engine." }
    else if m.msg == 6 and m.paused { "NOTICE: already paused. Resume to fly." }
    else if m.msg == 6 { "NOTICE: nothing to pause; this flight is over." }
    else if m.msg == 7 { "NOTICE: not paused, so Resume does nothing. Pause first." }
    else if m.msg == 8 and m.phase != "in_progress" { "NOTICE: no Hint after the flight ends. Retry or Reset." }
    else if m.msg == 8 and m.paused { "NOTICE: no Hint while paused (and none charged). Resume first." }
    else if m.msg == 8 and m.dist == 0 { "NOTICE: no Hint before launch (and none charged). Thrust, fly a beat, then Hint." }
    else if m.msg == 8 { "NOTICE: Hint cap reached (${hint_cap.to_str()} per flight, none charged). Fly it yourself." }
    else if m.msg == 9 { hint_text(m) }
    else if m.msg == 10 { "NOTICE: Level ${level(m)} for cave ${(m.streak + 1).to_str()}. Thrust to launch." }
    else if m.msg == 11 { "NOTICE: Retry - same cave, level and streak; a flown attempt joins the trace ghost." }
    else if m.msg == 12 { "NOTICE: Reset - same cave, level and streak, unbanked win forfeited, nothing archived." }
    else if m.msg == 13 { "NOTICE: Cave ${(m.streak + 1).to_str()} banked (+300 streak bonus, now ${(m.streak * 300).to_str()}). Gap closes sooner, beat ${beat_ms(m).to_str()}ms. Thrust to launch." }
    else if m.msg == 14 { "NOTICE: PAUSED - Resume to fly, Retry/Reset to restart." }
    else if m.msg == 15 { "NOTICE: resumed." }
    else if m.msg == 16 { "NOTICE: engine is already on." }
    else if m.msg == 17 { "NOTICE: engine is already off." }
    else { "" }

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m|
    if m.msg != 0 { msg_text(m) }
    else if m.phase == "won" { "NOTICE: out of the cave! Next cave banks the win; Retry/Reset refly it." }
    else if m.phase == "lost" and Str.count_utf8_bytes(m.path) >= max_path { "NOTICE: out of moves (600 inputs). Retry or Reset." }
    else if m.phase == "lost" { "NOTICE: crashed into the rock. Retry or Reset." }
    else if m.paused { "NOTICE: PAUSED - Resume to fly, Retry/Reset to restart." }
    else if m.path == "" { "NOTICE: Thrust toggles the engine. Fly 240 columns to win." }
    else if copter_row(m) <= wall_top(m, m.dist + copter_col) + 1 { "NOTICE: ROCK ABOVE! Cut the engine." }
    else if copter_row(m) + 1 >= wall_bottom(m, m.dist + copter_col) { "NOTICE: ROCK BELOW! Start the engine." }
    else if m.engine { "NOTICE: engine on, climbing." }
    else { "NOTICE: engine off, falling." }

buttons : Model -> Str
buttons = |m|
    if m.phase == "won" { "Buttons: Next cave | Retry | Reset | Help | Trace | Graph" }
    else if m.phase == "lost" { "Buttons: Retry | Reset | Help | Trace | Graph" }
    else if m.paused { "Buttons: Resume | Help | Trace | Graph | Retry | Reset" }
    else if m.path == "" { "Buttons: Thrust | Level | Pause | Help | Trace | Graph | Retry | Reset" }
    else if m.hints >= hint_cap { "Buttons: Thrust | Tick | Pause | Help | Trace | Graph | Retry | Reset" }
    else { "Buttons: Thrust | Hint | Tick | Pause | Help | Trace | Graph | Retry | Reset" }

goal_line : Model -> Str
goal_line = |m|
    if m.phase == "won" { "GOAL: bank it with Next cave (+300 streak bonus, harder cave) or Retry/Reset to refly." }
    else if m.phase == "lost" { "GOAL: Retry or Reset, then fly 240 columns; grade rises with distance." }
    else { "GOAL: fly ${(cave_length - m.dist).to_str()} more columns (240 total), then Next cave banks +300 and escalates." }

danger_line : Model -> Str
danger_line = |m| {
    col = m.dist + copter_col
    row = copter_row(m)
    top = wall_top(m, col)
    bottom = wall_bottom(m, col)
    above = if row > top { row - top } else { 0 }
    below = if bottom > row { bottom - row } else { 0 }
    g = gap_at(m, col)
    eff = col + streak_offset(m.streak)
    closing =
        if g > narrowest(m.difficulty) {
            "gap ${g.to_str()} closes in ${(((eff / 40) + 1) * 40 - eff).to_str()} cols"
        } else {
            "gap ${g.to_str()} at its minimum"
        }
    "DANGER: rock ${above.to_str()} rows above, ${below.to_str()} below; ${closing}; beat ${beat_ms(m).to_str()}ms; touching rock loses."
}

view : Model -> Str
view = |m| {
    if m.inspect == "trace" {
        replay_trace_json(m)
    } else if m.inspect == "graph" {
        graph_records_json(m)
    } else if m.inspect == "help" {
        "CAVE COPTER  HELP\nGOAL: fly 240 columns out, then Next cave banks +300 streak bonus and escalates (seed +1, same level, gap closes sooner, beat quickens).\nDANGER: touching ceiling/floor rock or spending 600 inputs loses. Gap starts at 8, closes every 40 cols to 5/4/3 on Easy/Normal/Hard.\nScore: 10/col + 500 win, scaled Easy 3/4, Normal 1, Hard 5/4, +300 per banked cave, -75 per Hint (max 3/flight, visible columns only). Grade S/A/B/C on a win (clean Hard or streak 2+ is S), C-F by distance otherwise.\nThrust (X/W/Up/Space, hold in browser) toggles engine. Level (V) before launch only. Pause (P) freezes; Tick steps one beat in the terminal. Retry archives the flight ghost; Reset does not. Both keep cave, level and streak.\nEvery Buttons label works typed verbatim, any case. Refused commands answer with a NOTICE and cost nothing.\n${notice(m)}\n${buttons(m)}"
    } else {
        engine = if m.engine { "on" } else { "off" }
        paused_tag = if m.paused { "  PAUSED" } else { "" }
        grade_tag = if m.phase == "in_progress" { " (so far)" } else { " (final)" }
        status = "Distance ${m.dist.to_str()} of ${cave_length.to_str()}  Gap ${gap_at(m, m.dist + copter_col).to_str()}  Engine ${engine}  Hints ${m.hints.to_str()}/${hint_cap.to_str()} (-${hint_cost.to_str()} each)  Beat ${beat_ms(m).to_str()}ms"
        keys_line = "Keys: X/W/Up/Space thrust, V level, H hint, P pause, ? help, tick step"
        "CAVE COPTER  ${level(m)}  Cave ${(m.streak + 1).to_str()}  ${points(m).to_str()} pts  Grade ${grade(m)}${grade_tag}${paused_tag}\n${board(m)}\n${status}\n${goal_line(m)}\n${danger_line(m)}\n${notice(m)}\n${buttons(m)}\n${keys_line}"
    }
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| {
    pts = points(m).to_str()
    paused_json = if m.paused { "true" } else { "false" }
    summary = "Cave Copter ${m.phase} on ${level(m)} cave ${(m.streak + 1).to_str()}, grade ${grade(m)}, ${pts} points"
    result = "{\"app_id\":\"cave-copter\",\"result_kind\":\"completion\",\"players\":[\"p1\"],\"score\":${pts},\"outcome\":${JsonText.quote(m.phase)},\"summary\":${JsonText.quote(summary)}}"
    "{\"seat\":1,\"humans\":1,\"difficulty\":${m.difficulty.to_str()},\"cpu\":false,\"paused\":${paused_json},\"score\":${pts},\"p1\":${pts},\"distance\":${m.dist.to_str()},\"streak\":${m.streak.to_str()},\"cave\":${(m.streak + 1).to_str()},\"hints_used\":${m.hints.to_str()},\"grade\":${JsonText.quote(grade(m))},\"beat_ms\":${beat_ms(m).to_str()},\"replay_trace\":${replay_trace_json(m)},\"graph_records\":${graph_records_json(m)},\"app_result\":${result}}"
}

## ---- snapshot ------------------------------------------------------------------

## Replays keys, with a dot for each beat.
play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, tape_key)

## A dot on the tape is a manual tick.
tape_key : Model, Str -> Model
tape_key = |m, key| if key == "." { update(m, 1, "tick") } else { update(m, 1, key) }

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the cave and the flight. A trailing 'P' marks
# an in-progress paused flight. Additive second-pass suffix, only when
# non-default: ";SSHMMc" = streak, hints, notice code, and a check digit
# binding them to seed/level/tape, so casual edits are rejected and legacy
# snapshots (no suffix) restore exactly as before with streak/hints/msg 0.

snapshot_check : Model, U64, U64, U64 -> U64
snapshot_check = |m, streak, hints, msg|
    (m.seed * 7 + m.difficulty * 13 + Str.count_utf8_bytes(m.path) * 29 + streak * 17 + hints * 19 + msg * 23) % 10

snapshot : Model -> Str
snapshot = |m| {
    base = Tape.write("CC1", m.seed, m.difficulty, m.path)
    suffix =
        if m.streak == 0 and m.hints == 0 and m.msg == 0 {
            ""
        } else {
            ";${RocText.zero_pad(m.streak, 2)}${m.hints.to_str()}${RocText.zero_pad(m.msg, 2)}${snapshot_check(m, m.streak, m.hints, m.msg).to_str()}"
        }
    core = if m.paused { "${base}${suffix}P" } else { "${base}${suffix}" }
    if m.endless or m.banked > 0 {
        e_flag = if m.endless { "1" } else { "0" }
        "${core}|E${e_flag}:${m.banked.to_str()}"
    } else {
        core
    }
}

digit_val : List(U8), U64 -> U64
digit_val = |bytes, i| {
    b = List.get(bytes, i) ?? 0
    if b >= 48 and b <= 57 { U8.to_u64(b - 48) } else { 0 }
}

restore : Str -> Model
restore = |raw_text| {
    split = Str.split_on(raw_text, "|E")
    text = List.get(split, 0) ?? raw_text
    e_meta = List.get(split, 1) ?? ""
    has_e = List.len(split) == 2
    e_parts = Str.split_on(e_meta, ":")
    e_flag_str = List.get(e_parts, 0) ?? "0"
    e_banked = match U64.from_str(List.get(e_parts, 1) ?? "0") {
        Ok(v) => v
        Err(_) => 0
    }
    is_endless = has_e and e_flag_str == "1"
    bytes = Str.to_utf8(text)
    size = List.len(bytes)
    is_paused = size >= 7 and (List.get(bytes, size - 1) ?? 0) == 80
    stripped = if is_paused { List.drop_last(bytes, 1) } else { bytes }
    n = List.len(stripped)
    has_suffix = n >= 8 and (List.get(stripped, n - 7) ?? 0) == 59
    digits_ok =
        if n >= 6 {
            List.fold(RocList.indices(6), Bool.True, |acc, i| {
                b = List.get(stripped, n - 6 + i) ?? 0
                acc and b >= 48 and b <= 57
            })
        } else {
            Bool.False
        }
    streak = if has_suffix { digit_val(stripped, n - 6) * 10 + digit_val(stripped, n - 5) } else { 0 }
    hints = if has_suffix { digit_val(stripped, n - 4) } else { 0 }
    msg = if has_suffix { digit_val(stripped, n - 3) * 10 + digit_val(stripped, n - 2) } else { 0 }
    check = if has_suffix { digit_val(stripped, n - 1) } else { 0 }
    body_bytes = if has_suffix { List.take_first(stripped, n - 7) } else { stripped }
    body = match Str.from_utf8(body_bytes) {
        Ok(t) => t
        Err(_) => ""
    }
    # Replay from the suffix streak, not streak 0: the cave tops and gap
    # schedule are functions of streak, so patching streak onto a streak-0
    # replay would restore the wrong cave (and simulate the tape against it).
    base = Tape.replay(body, "CC1", { seeds: seed_count, levels: 3, budget: max_path }, |seed, difficulty| start_at(seed, difficulty, streak), tape_key, |m| Tape.write("CC1", m.seed, m.difficulty, m.path)) ?? init(0)
    valid =
        (!has_suffix or digits_ok)
        and streak <= streak_cap and hints <= hint_cap and msg <= 17
        and (!has_suffix or check == snapshot_check(base, streak, hints, msg))
        and !(hints > 0 and base.dist == 0)
        and !(msg == 9 and hints == 0)
        and !(msg == 13 and streak == 0)
        and !((msg == 10 or msg == 11 or msg == 12 or msg == 13) and base.dist > 0)
        and !(msg == 14 and !is_paused)
    resumed = { ..base, streak, hints, msg, paused: is_paused and base.phase == "in_progress", endless: is_endless, banked: if has_e { e_banked } else { 0 } }
    if valid and snapshot(resumed) == raw_text { resumed } else { init(0) }
}

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: a full flight.
route_zero : Str
route_zero = "x....x...........x...........x............x..........x............x............x.........x........x.......x...........x...........x......x.......x.......x.........x.......x........x........x........x........x.....x..........x.........x......x.......x.......x.........."

dots : U64 -> Str
dots = |n| Str.join_with(List.repeat(".", n), "")

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and out.dist == 240 and points(out) == 2900 and restore(snapshot(out)) == out
}
expect List.len(init(0).tops) == 264 and total(init(0).tops) == 778 and total(init(5).tops) == 792
expect List.take_first(init(0).tops, 20) == [1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 1, 1, 2, 2, 1, 1, 0, 0, 0, 0]
expect gap(2, 0) == 8 and gap(2, 120) == 5 and gap(1, 230) == 5 and gap(2, 230) == 4 and gap(3, 200) == 3 and gap(3, 239) == 3
expect Str.contains(view(init(0)), "########################\n########..######........\n............##..........\n........................\n........................\n...H....................")
expect play(init(0), "....").dist == 0 and play(init(0), "....").path == ""
expect {
    climb = play(init(0), "x${dots(5)}")
    climb.y == 10 and climb.vel == 0 and climb.dist == 5 and climb.phase == "in_progress"
}
expect {
    fall = play(init(0), "xx${dots(5)}")
    fall.y == 34 and fall.vel == 6 and fall.phase == "in_progress"
}
expect play(init(0), "x${dots(12)}").phase == "lost" and play(init(0), "x${dots(12)}").dist == 7
expect {
    wreck = play(init(0), "xx${dots(20)}")
    wreck.phase == "lost" and wreck.dist == 6 and wreck.y == 37 and Str.contains(view(wreck), "..#*......##############")
}
expect {
    harder = play(init(0), "v")
    harder.difficulty == 3 and play(harder, "xv").difficulty == 3 and play(harder, "xv").msg == 3 and play(init(0), "vvv").difficulty == 2 and play(init(0), "vvv").msg == 10 and play(init(0), "vvv").dist == 0
}
expect update(play(init(0), route_zero), 1, "reset").dist == 0 and update(play(init(0), route_zero), 1, "reset").msg == 12 and update(play(init(0), route_zero), 1, "x").msg == 4 and update(play(init(0), route_zero), 1, "x").dist == 240
expect init(95) == init(5) and restore(snapshot(play(init(5), "v"))) == play(init(5), "v")
expect restore("${snapshot(play(init(0), "x."))}q") == init(0)
expect restore("CC1104") == init(0) and restore("CC1002") == init(0) and restore("CC1") == init(0) and restore("bad") == init(0)
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"")
expect Str.contains(wants(play(init(0), "x")), "time.tick:250") and !Str.contains(wants(init(0)), "time.tick")

expect {
    m = init(0)
    pressed = update(m, 1, "thrust-on")
    held = update(pressed, 1, "thrust-on")
    moved = update(held, 1, "tick")
    released = update(moved, 1, "thrust-off")
    update(m, 1, "thrust-off").msg == 17 and update(m, 1, "thrust-off").path == "" and held.msg == 16 and held.path == pressed.path and !released.engine and
        update(released, 1, "thrust-off").msg == 17 and
        snapshot(released) == snapshot(play(m, "x.x")) and restore(snapshot(released)) == released
}

## Replay overlay trace schema, death marker, retry ghosts, and ID-graph export.
expect {
    wreck = play(init(0), "xx${dots(20)}")
    after_retry = update(wreck, 1, "retry")
    won = play(after_retry, route_zero)
    trace = replay_trace_json(won)
    gview = view(update(won, 1, "graph"))
    rec = records(won)
    List.len(won.attempts) == 1 and
        Str.contains(trace, "\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(trace, "\"cause\":\"rock_collision\"") and
        Str.contains(trace, "\"x\":6,\"y\":37") and
        Str.contains(trace, "\"outcome\":{\"kind\":\"cleared\"}") and
        Str.contains(view(update(won, 1, "trace")), "\"attempts\":[") and
        Str.contains(gview, "cave-copter:replay:seed0") and
        Str.contains(rec, "\"replay_trace\":{\"schema\":\"id.replay-overlay/v1\"") and
        Str.contains(rec, "\"graph_records\":{\"operations\":[")
}
expect JsonText.quote("a\"b\\c\nd") == "\"a\\\"b\\\\c\\nd\""

# Lane RL: reset keeps the chosen level, next deals a new cave after a win,
# rock warnings and button row are shown.
expect {
    hard = play(init(0), "v")
    won = play(init(0), route_zero)
    nxt = update(won, 1, "next")
    update(hard, 1, "reset").difficulty == 3 and
        nxt.seed == 1 and nxt.phase == "in_progress" and nxt.difficulty == won.difficulty and
        Str.contains(view(won), "Buttons: Next cave | Retry | Reset | Help | Trace | Graph") and Str.contains(view(init(0)), "Buttons: Thrust | Level | Pause | Help | Trace | Graph | Retry | Reset")
}

# Oracle: pause freezes ticks and engine toggles, drops time.tick subscription,
# resumes cleanly, round-trips paused snapshots, and rejects double-P.
expect {
    flying = play(init(0), "x.")
    paused = update(flying, 1, "pause")
    resumed = update(paused, 1, "resume")
    toggled = update(resumed, 1, "P")
    untoggled = update(toggled, 1, "p")
    won = play(init(0), route_zero)
    paused.paused
        and !resumed.paused
        and toggled.paused
        and !untoggled.paused
        and update(paused, 1, "tick").msg == 5 and update(paused, 1, "tick").dist == paused.dist
        and update(paused, 0, "{\"cap\":\"time.tick\"}").msg == 5
        and update(paused, 1, "x").msg == 4 and update(paused, 1, "x").path == paused.path
        and !Str.contains(wants(paused), "time.tick")
        and Str.contains(wants(flying), "time.tick:250")
        and Str.contains(view(paused), "PAUSED")
        and Str.contains(view(paused), "Buttons: Resume | Help | Trace | Graph | Retry | Reset")
        and Str.contains(records(paused), "\"paused\":true")
        and restore(snapshot(paused)) == paused
        and restore("${snapshot(paused)}P") == init(0)
        and update(paused, 1, "reset").msg == 12 and update(paused, 1, "reset").dist == 0
        and update(won, 1, "pause").msg == 6 and update(won, 1, "pause").phase == "won"
}

# Oracle: help toggles inspect panel without mutating flight state, clears on
# next action, and view uses clean Controls: legend without raw key tutorial prose.
expect {
    flying = play(init(0), "x.")
    helped = update(flying, 1, "help")
    closed = update(helped, 1, "?")
    acted = update(helped, 1, "tick")
    helped.inspect == "help"
        and helped.dist == flying.dist
        and helped.engine == flying.engine
        and closed == flying
        and acted.inspect == ""
        and acted.dist == flying.dist + 1
        and Str.contains(view(helped), "CAVE COPTER  HELP")
        and Str.contains(view(init(0)), "Buttons: Thrust | Level")
        and Str.contains(view(init(0)), "GOAL:")
        and Str.contains(view(init(0)), "DANGER:")
        and !Str.contains(view(init(0)), "X starts the engine")
}

## Merge oracle: uppercase thrust and N-for-next-cave after a win.
expect update(init(0), 1, "X") == update(init(0), 1, "x")
expect update(play(init(0), route_zero), 1, "N").seed == 1 and update(init(0), 1, "n").msg == 2

# Second pass: Buttons labels work verbatim (any case) in every state.
expect {
    flying = play(init(0), "x.")
    paused = update(flying, 1, "Pause")
    won = play(init(0), route_zero)
    wreck = play(init(0), "xx${dots(20)}")
    update(init(0), 1, "Thrust").engine
        and update(init(0), 1, "LEVEL").difficulty == 3
        and update(init(0), 1, "Pause").paused
        and update(init(0), 1, "Help").inspect == "help"
        and update(init(0), 1, "Trace").inspect == "trace"
        and update(init(0), 1, "Graph").inspect == "graph"
        and update(init(0), 1, "Retry").msg == 11
        and update(init(0), 1, "Reset").msg == 12
        and update(flying, 1, "Hint").hints == 1
        and update(flying, 1, "Tick").dist == flying.dist + 1
        and !update(paused, 1, "Resume").paused
        and update(won, 1, "Next cave").streak == 1
        and update(won, 1, "NEXT CAVE").seed == 1
        and update(wreck, 1, "Retry").phase == "in_progress"
        and Str.contains(view(flying), "Buttons: Thrust | Hint | Tick | Pause | Help | Trace | Graph | Retry | Reset")
        and Str.contains(view(wreck), "Buttons: Retry | Reset | Help | Trace | Graph")
}

# Second pass: every refusal is a NOTICE and spends nothing.
expect {
    flying = play(init(0), "x.")
    won = play(init(0), route_zero)
    wreck = play(init(0), "xx${dots(20)}")
    update(init(0), 1, "bogus").msg == 1
        and Str.contains(view(update(init(0), 1, "bogus")), "NOTICE: unknown command")
        and update(flying, 1, "Next cave").msg == 2
        and update(wreck, 1, "next").msg == 2
        and update(flying, 1, "Level").msg == 3
        and update(won, 1, "Thrust").msg == 4
        and update(init(0), 1, "Tick").msg == 5
        and update(won, 1, "Tick").msg == 5
        and update(flying, 1, "Resume").msg == 7
        and update(init(0), 1, "Hint").msg == 8
        and update(flying, 1, "bogus").dist == flying.dist
        and update(flying, 1, "bogus").path == flying.path
        and points(update(flying, 1, "bogus")) == points(flying)
}

# Second pass: hint is capped and costly, summarises visible columns only.
expect {
    flying = play(init(0), "xx....x.............x................x")
    h1 = update(flying, 1, "Hint")
    h3 = update(update(h1, 1, "hint"), 1, "H")
    h4 = update(h3, 1, "hint")
    h1.hints == 1 and points(h1) == points(flying) - 75
        and Str.contains(view(h1), "HINT 1/3 (-75 pts): aim rows")
        and h3.hints == 3 and points(h3) == points(flying) - 225
        and h4.hints == 3 and h4.msg == 8 and points(h4) == points(h3)
        and !Str.contains(view(h3), "Hint |")
        and restore(snapshot(h1)) == h1
}

# Second pass: win banks and escalates; retry/reset/next keep the setup.
expect {
    won = play(init(0), route_zero)
    nxt = update(won, 1, "Next cave")
    launched = update(nxt, 1, "Thrust")
    grade(won) == "A" and points(won) == 2900
        and nxt.seed == 1 and nxt.difficulty == won.difficulty and nxt.streak == 1
        and points(nxt) == 300 and beat_ms(nxt) == 225
        and gap_at(nxt, 25) == 7 and gap(2, 25) == 8
        and Str.contains(wants(launched), "time.tick:225")
        and update(nxt, 1, "Reset").streak == 1 and update(nxt, 1, "Reset").seed == 1
        and update(nxt, 1, "Retry").streak == 1 and update(nxt, 1, "Retry").difficulty == 2
        and update(nxt, 1, "Next cave").msg == 2
        and restore(snapshot(nxt)) == nxt
        and restore(snapshot(launched)) == launched
        and Str.contains(view(nxt), "Cave 2")
        and Str.contains(records(nxt), "\"streak\":1")
}

# Second pass: grade and level-scaled scoring; lose to completion, then refly.
expect {
    won = play(init(0), route_zero)
    wreck = play(init(0), "xx${dots(20)}")
    refly = update(wreck, 1, "Retry")
    grade({ ..won, difficulty: 3 }) == "S" and points({ ..won, difficulty: 3 }) == 3625
        and grade({ ..won, hints: 1 }) == "B" and points({ ..won, hints: 1 }) == 2825
        and grade({ ..won, difficulty: 1 }) == "A" and points({ ..won, difficulty: 1 }) == 2175
        and wreck.phase == "lost" and grade(wreck) == "F"
        and Str.contains(view(wreck), "Grade F (final)")
        and refly.seed == wreck.seed and refly.difficulty == wreck.difficulty and refly.streak == wreck.streak
        and play(refly, route_zero).phase == "won"
}

# Second pass: legacy snapshots unchanged/additive; tampered suffix rejected.
expect {
    flying = play(init(0), "x.")
    refused = update(init(0), 1, "bogus")
    !Str.contains(snapshot(flying), ";")
        and restore(snapshot(flying)) == flying
        and restore(snapshot(refused)) == refused
        and restore("${snapshot(init(0))};010000") == init(0)
        and restore("${snapshot(init(0))};003000") == init(0)
        and restore("${snapshot(init(0))};000000") == init(0)
}

# Endless mode auto-advances past cave exit without stopping on "won", banking score and speeding up ticks.
expect {
    e0 = update(init(0), 1, "endless")
    e2 = play(e0, route_zero)
    e0.endless
        and e2.phase == "in_progress"
        and e2.streak == 1
        and points(e2) == 2900
        and beat_ms(e2) < beat_ms(init(0))
        and restore(snapshot(e2)) == e2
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
