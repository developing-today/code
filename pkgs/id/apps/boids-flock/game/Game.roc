import lib.RocJson
import lib.Pointer
import rng.Rng
import primitives.OptionalCap

# Boids Flock: an emergent flocking game. Every boid steers by separation,
# alignment and cohesion with the flock mates it can see, and also flees an
# optional predator, swerves around obstacle circles and drifts to a goal
# point. All motion is integer fixed point (256 sub-units per cell) on a
# 48 by 24 torus, and boids update together from the previous tick, so the
# seed and the command list fix every later state. Challenge: hold the
# flock's cohesion (mean neighbours in sight, in hundredths) at or above
# the level target for 10 straight ticks before the level deadline. The
# outcome latches: WIN banks points once per level, earns an S-F grade and
# unlocks `next` (a fresh flock from seed+level, a higher target, a shorter
# deadline, and from level 3 a locked-on predator); LOSE comes from the
# deadline or from 3 predator strikes and caps the grade at D. `reset`
# rematches the same level with the setup kept but a NEW flock layout, an
# escalating score debt, and (after a loss) mercy easing of target and
# deadline. Hint debt likewise escalates for the whole run and survives
# reset, next and snapshot restore, because banked score, debt, attempts
# and mercy are all re-derived by replaying the recorded history. The
# flock can keep flying after either outcome, but the outcome, the banked
# points and the grade never change.

Boid : { x : I64, y : I64, vx : I64, vy : I64 }

Obstacle : { x : I64, y : I64, r : I64 }

Command : [
    Reset,
    Step(U64),
    Tick,
    TypedTick,
    Running(Bool),
    Weight(U64, I64),
    Adjust(U64, I64),
    Boids(U64),
    Predator(Bool),
    AddObstacle(Obstacle),
    ClearObstacles,
    Goal(I64, I64),
    GoalTap(I64, I64),
    GoalOff,
    Next,
    PredatorToggle,
    Hint,
    Help,
    Rejected(Str),
    Silent,
]

Model : {
    seed : U64,
    boids : List(Boid),
    sep : I64,
    ali : I64,
    coh : I64,
    predator : Bool,
    px : I64,
    py : I64,
    obstacles : List(Obstacle),
    goal_on : Bool,
    gx : I64,
    gy : I64,
    running : Bool,
    tick : U64,
    level : U64,
    history : List(Str),
    notice : Str,
    hints : U64,
    penalty : U64,
    outcome : U64,
    hold : U64,
    best : I64,
    strikes : U64,
    cooldown : U64,
    banked : I64,
    debt : U64,
    cleared : U64,
    attempt : U64,
    resets : U64,
    hints_total : U64,
    mercy : U64,
    grade_points : I64,
    last_points : I64,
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
    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = { init: init, update: |m, line| update(m, 0, line), view: view }
}

# --- world constants ----------------------------------------------------------

cols : I64
cols = 48

rows : I64
rows = 24

unit : I64
unit = 256

world_w : I64
world_w = 12288

world_h : I64
world_h = 6144

view_range2 : I64
view_range2 = 2359296

separation_range2 : I64
separation_range2 = 262144

predator_range2 : I64
predator_range2 = 4194304

max_speed : I64
max_speed = 160

min_speed : I64
min_speed = 48

max_accel : I64
max_accel = 48

default_count : U64
default_count = 24

max_obstacles : U64
max_obstacles = 6

max_step : U64
max_step = 10000

hold_needed : U64
hold_needed = 10

max_strikes : U64
max_strikes = 3

max_hints : U64
max_hints = 3

hint_cost : U64
hint_cost = 30

help_line : Str
help_line = "step [n], run, pause, hint (escalating debt), sep|align|cohere 0-10 or sep+/sep- align+/align- cohere+/cohere-, boids 2-40 (setup only), predator on|off, obstacle X Y R, clear obstacles, goal X Y, goal off, reset/rematch (debt, new layout), next (after WIN), help; [bracketed] buttons work exactly as typed"

init : U64 -> Model
init = |seed| {
    flock = make_flock(seed, default_count)
    {
        seed: seed,
        boids: flock,
        sep: 6,
        ali: 4,
        coh: 3,
        predator: Bool.False,
        px: 6144,
        py: 3072,
        obstacles: [],
        goal_on: Bool.False,
        gx: 0,
        gy: 0,
        running: Bool.False,
        tick: 0,
        level: 0,
        history: [],
        notice: "",
        hints: 0,
        penalty: 0,
        outcome: 0,
        hold: 0,
        best: cohesion_of(flock),
        strikes: 0,
        cooldown: 0,
        banked: 0,
        debt: 0,
        cleared: 0,
        attempt: 0,
        resets: 0,
        hints_total: 0,
        mercy: 0,
        grade_points: -1,
        last_points: 0,
        refused_caps: [],
    }
}

## The first n boids of the seed's sequence, spread over the whole torus.
make_flock : U64, U64 -> List(Boid)
make_flock = |seed, count| {
    start = U64.bitwise_xor(seed, 11400714819323198485)
    built = List.fold(List.repeat(0, count), { r: start, out: [] }, |acc, _zero| {
        r1 = Rng.step(acc.r)
        r2 = Rng.step(r1)
        r3 = Rng.step(r2)
        r4 = Rng.step(r3)
        boid = {
            x: (r1 % 12288).to_i64_wrap(),
            y: (r2 % 6144).to_i64_wrap(),
            vx: (r3 % 241).to_i64_wrap() - 120,
            vy: (r4 % 241).to_i64_wrap() - 120,
        }
        { r: r4, out: List.append(acc.out, boid) }
    })
    built.out
}

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    command = parse_command(raw)
    attempt = apply_command(model, command)
    next = attempt.model
    # Only help can succeed without changing simulation state. Avoid
    # comparing the whole flock and journal after each accepted tick.
    if !attempt.accepted or (is_help(command) and next.notice == model.notice) {
        next
    } else {
        match command {
            Step(n) => { ..next, history: record_steps(model.history, n) }
            Tick => { ..next, history: record_steps(model.history, 1) }
            TypedTick => { ..next, history: record_steps(model.history, 1) }
            PredatorToggle => {
                word = if next.predator { "predator on" } else { "predator off" }
                { ..next, history: List.append(model.history, word) }
            }
            Adjust(which, _delta) => { ..next, history: List.append(model.history, "${weight_word(which)} ${weight_of(next, which).to_str()}") }
            _ => { ..next, history: List.append(model.history, canonical(command)) }
        }
    }
}

is_help : Command -> Bool
is_help = |command| match command { Help => Bool.True _ => Bool.False }

## An accepted command enters the replay history; a rejected one only sets
## the notice, and a silent host event (a paused clock tick, a non-click
## pointer event) changes nothing at all. Accepted commands clear any
## earlier notice, except `hint` and `help`, which set their own.
apply_command : Model, Command -> { model : Model, accepted : Bool }
apply_command = |model, command| {
    cleared = { ..model, notice: "" }
    match command {
        Rejected(reason) => { model: { ..model, notice: reason }, accepted: Bool.False }
        Silent => { model: model, accepted: Bool.False }
        Reset =>
            if at_start(model) {
                reject(model, "Rejected: already at the start of this level - step or run to fly")
            } else {
                charged = {
                    ..model,
                    debt: model.debt + reset_debt(model),
                    resets: model.resets + 1,
                    attempt: model.attempt + 1,
                    mercy: if lost(model) and model.mercy < 3 { model.mercy + 1 } else { model.mercy },
                }
                accept(fresh_attempt(charged, model.level, model.predator))
            }
        Step(n) => accept(step_many(cleared, n))
        Tick => if model.running { accept(step_many(cleared, 1)) } else { { model: model, accepted: Bool.False } }
        TypedTick =>
            if model.running {
                accept(step_many(cleared, 1))
            } else {
                reject(model, "Rejected: the flock is paused - run first, or step")
            }
        Running(on) =>
            if model.running == on {
                reject(model, if on { "Rejected: already running" } else { "Rejected: already paused" })
            } else {
                accept({ ..cleared, running: on })
            }
        Weight(which, value) => {
            current = if which == 0 { model.sep } else if which == 1 { model.ali } else { model.coh }
            if current == value {
                reject(model, "Rejected: ${weight_word(which)} is already ${value.to_str()}")
            } else if which == 0 {
                accept({ ..cleared, sep: value })
            } else if which == 1 {
                accept({ ..cleared, ali: value })
            } else {
                accept({ ..cleared, coh: value })
            }
        }
        Adjust(which, adjustment) => {
            value = weight_of(model, which) + adjustment
            if value < 0 or value > 10 {
                reject(model, "Rejected: ${weight_word(which)} is already ${weight_of(model, which).to_str()}")
            } else if which == 0 {
                accept({ ..cleared, sep: value })
            } else if which == 1 {
                accept({ ..cleared, ali: value })
            } else {
                accept({ ..cleared, coh: value })
            }
        }
        Boids(n) =>
            if model.tick > 0 or model.penalty > 0 or model.hints > 0 or model.outcome != 0 {
                reject(model, "Rejected: flock size is setup only - reset first, then boids N")
            } else if n == List.len(model.boids) {
                reject(model, "Rejected: the flock already has ${n.to_str()} boids")
            } else {
                flock = make_flock(flock_seed(model), n)
                accept({ ..cleared, boids: flock, best: cohesion_of(flock), hold: 0 })
            }
        Predator(on) =>
            if !on and predator_locked(model) {
                reject(model, "Rejected: the predator is locked on from level 3 - gather despite it")
            } else if model.predator == on {
                reject(model, if on { "Rejected: the predator is already out" } else { "Rejected: the predator is already called back" })
            } else {
                accept({ ..cleared, predator: on })
            }
        PredatorToggle =>
            if predator_locked(model) {
                reject(model, "Rejected: the predator is locked on from level 3 - gather despite it")
            } else {
                accept({ ..cleared, predator: !model.predator })
            }
        AddObstacle(obstacle) =>
            if List.contains(model.obstacles, obstacle) {
                reject(model, "Rejected: that obstacle is already there")
            } else if List.len(model.obstacles) >= max_obstacles {
                reject(model, "Rejected: at most ${max_obstacles.to_str()} obstacles - clear obstacles first")
            } else {
                accept({ ..cleared, obstacles: List.append(model.obstacles, obstacle) })
            }
        ClearObstacles =>
            if List.len(model.obstacles) == 0 {
                reject(model, "Rejected: there are no obstacles to clear")
            } else {
                accept({ ..cleared, obstacles: [] })
            }
        Goal(x, y) =>
            if model.goal_on and model.gx == x and model.gy == y {
                reject(model, "Rejected: the goal is already there")
            } else {
                accept({ ..cleared, goal_on: Bool.True, gx: x, gy: y })
            }
        GoalTap(x, y) =>
            if model.goal_on and model.gx == x and model.gy == y {
                { model: model, accepted: Bool.False }
            } else {
                accept({ ..cleared, goal_on: Bool.True, gx: x, gy: y })
            }
        GoalOff =>
            if !model.goal_on {
                reject(model, "Rejected: the goal is already off")
            } else {
                accept({ ..cleared, goal_on: Bool.False, gx: 0, gy: 0 })
            }
        Next =>
            if model.outcome == 1 {
                accept(fresh_attempt({ ..model, attempt: 0, mercy: 0 }, model.level + 1, model.predator or model.level + 1 >= 2))
            } else if model.outcome == 2 {
                reject(model, "Rejected: this level is lost - reset for a rematch with the setup kept")
            } else {
                reject(model, "Rejected: next unlocks after a WIN - hold cohesion at the target first")
            }
        Hint => hint_attempt(model)
        Help => accept({ ..model, notice: "Commands: ${help_line}" })
    }
}

accept : Model -> { model : Model, accepted : Bool }
accept = |model| { model: model, accepted: Bool.True }

reject : Model, Str -> { model : Model, accepted : Bool }
reject = |model, reason| { model: { ..model, notice: reason }, accepted: Bool.False }

## True when nothing about the attempt has moved yet, so `reset` would
## change nothing but the notice. Setup changes alone still count as the
## start, because reset keeps the setup.
at_start : Model -> Bool
at_start = |model|
    model.tick == 0 and model.penalty == 0 and model.hints == 0 and model.outcome == 0 and !model.running and model.strikes == 0 and model.hold == 0 and model.px == 6144 and model.py == 3072 and model.boids == make_flock(flock_seed(model), List.len(model.boids))

## The flock layout for an attempt. Attempt 0 is the legacy seed+level
## layout (seed 0 is the original flock); every reset bumps the attempt,
## so a revealed or memorised layout is never replayed.
flock_seed : Model -> U64
flock_seed = |model| model.seed + model.level + model.attempt * 1000003

## Reset is never free: debt grows with how far the attempt got and with
## every earlier reset, and it is deducted from banked score for good.
reset_debt : Model -> U64
reset_debt = |model| {
    base = if lost(model) { 50 } else if won(model) { 25 } else { 10 }
    base + umin(model.tick / 10, 50) + 10 * umin(model.resets, 10)
}

## Hint debt doubles with every hint taken in the whole run (25, 50, 100,
## 200, then 400), so resetting to refill hints only makes them dearer.
hint_debt : U64 -> U64
hint_debt = |total| if total == 0 { 25 } else if total == 1 { 50 } else if total == 2 { 100 } else if total == 3 { 200 } else { 400 }

## A fresh attempt at the given level: the setup (weights, flock size,
## obstacles, goal, predator) is kept, the flock respawns from the attempt
## layout, and the clock, per-attempt hints, strikes, outcome and grade
## start over. Banked score, debt, cleared levels, resets, lifetime hints
## and mercy carry over, as does the history, so replay reproduces all of it.
fresh_attempt : Model, U64, Bool -> Model
fresh_attempt = |model, level, predator_on| {
    flock = make_flock(model.seed + level + model.attempt * 1000003, List.len(model.boids))
    {
        ..model,
        boids: flock,
        predator: predator_on,
        px: 6144,
        py: 3072,
        running: Bool.False,
        tick: 0,
        level: level,
        notice: "",
        hints: 0,
        penalty: 0,
        outcome: 0,
        hold: 0,
        best: cohesion_of(flock),
        strikes: 0,
        cooldown: 0,
        grade_points: -1,
        last_points: 0,
    }
}

## A hint is capped at 3 per attempt and each one burns 30 ticks of the
## deadline, so it can even lose a level that is nearly out of time, plus
## escalating score debt that no reset, next or restore can erase.
hint_attempt : Model -> { model : Model, accepted : Bool }
hint_attempt = |model| {
    if model.outcome == 1 {
        reject(model, "Rejected: already won - next for the next level, or reset to replay")
    } else if model.outcome == 2 {
        reject(model, "Rejected: this level is lost - reset for a rematch")
    } else if model.hints >= max_hints {
        reject(model, "Rejected: no hints left this attempt (3 used)")
    } else {
        used = model.hints + 1
        penalty = model.penalty + hint_cost
        advice = if model.predator and predator_close(model) {
            "the predator is close - predator off, or set a goal away from it"
        } else if model.coh < 6 or model.sep > 4 {
            "raise cohere (try cohere 8), lower sep (try sep 3), and set goal 24 12"
        } else if !model.goal_on {
            "set goal 24 12 so the flock drifts together, then step"
        } else if cohesion_score(model) < score_target(model) {
            "keep stepping - cohesion ${cohesion_score(model).to_str()} of ${score_target(model).to_str()}, the goal is pulling them in"
        } else {
            "cohesion is at the target - keep stepping to finish the 10-tick hold"
        }
        cost = hint_debt(model.hints_total)
        hinted = { ..model, hints: used, hints_total: model.hints_total + 1, debt: model.debt + cost, penalty: penalty, notice: "Hint ${used.to_str()}/3 (+30 ticks, +${cost.to_str()} debt): ${advice}" }
        accept(if model.tick + penalty >= deadline(model) { { ..hinted, outcome: 2, grade_points: loss_grade(hinted), last_points: 0 } } else { hinted })
    }
}

## Consecutive steps share one history entry, up to the step limit.
record_steps : List(Str), U64 -> List(Str)
record_steps = |history, n| {
    last = List.last(history) ?? ""
    previous = if Str.starts_with(last, "step ") { parse_u64(bytes_to_str(List.drop_first(Str.to_utf8(last), 5), "")) } else { 0 }
    if previous >= 1 and previous + n <= max_step {
        List.append(List.drop_last(history, 1), "step ${(previous + n).to_str()}")
    } else {
        List.append(history, "step ${n.to_str()}")
    }
}

canonical : Command -> Str
canonical = |command| match command {
    Reset => "reset"
    Step(n) => "step ${n.to_str()}"
    Tick => "step 1"
    TypedTick => "step 1"
    Running(on) => if on { "run" } else { "pause" }
    Weight(which, value) => "${weight_word(which)} ${value.to_str()}"
    Adjust(which, adjustment) => "${weight_word(which)}${if adjustment > 0 { "+" } else { "-" }}"
    Boids(n) => "boids ${n.to_str()}"
    Predator(on) => if on { "predator on" } else { "predator off" }
    AddObstacle(o) => "obstacle ${o.x.to_str()} ${o.y.to_str()} ${o.r.to_str()}"
    ClearObstacles => "clear obstacles"
    Goal(x, y) => "goal ${x.to_str()} ${y.to_str()}"
    GoalTap(x, y) => "goal ${x.to_str()} ${y.to_str()}"
    GoalOff => "goal off"
    Next => "next"
    PredatorToggle => "predator"
    Hint => "hint"
    Help => "help"
    Rejected(_) => ""
    Silent => ""
}

weight_word : U64 -> Str
weight_word = |which| if which == 0 { "sep" } else if which == 1 { "align" } else { "cohere" }

weight_of : Model, U64 -> I64
weight_of = |model, which| if which == 0 { model.sep } else if which == 1 { model.ali } else { model.coh }

## Button labels work exactly as typed, bracketed or bare, in any case:
## the whole input is lower-cased and one pair of brackets is unwrapped
## before matching, so [hint], Hint and hint are the same command on the
## text box and the Quake terminal alike. Junk or malformed input is a
## loud ERROR and changes nothing but the notice; a well-formed command
## that the current state forbids is a Rejected notice, likewise atomic.
parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 400 {
        Rejected("ERROR: input over 400 bytes - try help")
    } else {
        text = lower_ascii(Str.trim(raw))
        if Str.starts_with(text, "[") and (List.last(Str.to_utf8(text)) ?? 0) == 93 and Str.count_utf8_bytes(text) > 2 {
            parse_command(bytes_to_str(List.drop_last(List.drop_first(Str.to_utf8(text), 1), 1), ""))
        } else {
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        head = List.get(args, 0) ?? ""
        count = List.len(args)
        first = parse_u64(List.get(args, 1) ?? "")
        second = parse_u64(List.get(args, 2) ?? "")
        third = parse_u64(List.get(args, 3) ?? "")
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "" {
            Rejected("ERROR: empty command - try help")
        } else if text == "reset" or text == "[reset]" or text == "rematch" or text == "[rematch]" or text == "restart" or text == "[restart]" {
            Reset
        } else if text == "next" or text == "[next]" {
            Next
        } else if text == "hint" or text == "[hint]" or text == "?" {
            Hint
        } else if text == "help" or text == "[help]" {
            Help
        } else if text == "predator" or text == "[predator]" {
            PredatorToggle
        } else if text == "step" or text == "[step]" {
            Step(1)
        } else if head == "step" {
            if count == 2 and first >= 1 and first <= max_step { Step(first) } else { Rejected("ERROR: step needs a count from 1 to 10000") }
        } else if text == "tick" or text == "[tick]" {
            TypedTick
        } else if text == "run" or text == "[run]" or text == "play" or text == "[play]" {
            Running(Bool.True)
        } else if text == "pause" or text == "[pause]" or text == "stop" or text == "[stop]" {
            Running(Bool.False)
        } else if text == "sep+" or text == "sep-" or text == "align+" or text == "align-" or text == "cohere+" or text == "cohere-" {
            which = if Str.starts_with(text, "sep") { 0 } else if Str.starts_with(text, "align") { 1 } else { 2 }
            Adjust(which, if (List.last(Str.to_utf8(text)) ?? 0) == 43 { 1 } else { -1 })
        } else if head == "sep" or head == "align" or head == "cohere" {
            which = if head == "sep" { 0 } else if head == "align" { 1 } else { 2 }
            if count == 2 and first <= 10 { Weight(which, first.to_i64_wrap()) } else { Rejected("ERROR: ${head} needs a weight from 0 to 10") }
        } else if head == "boids" {
            if count == 2 and first >= 2 and first <= 40 { Boids(first) } else { Rejected("ERROR: boids needs a flock size from 2 to 40") }
        } else if text == "predator on" {
            Predator(Bool.True)
        } else if text == "predator off" {
            Predator(Bool.False)
        } else if head == "predator" {
            Rejected("ERROR: predator on, predator off, or predator to toggle")
        } else if head == "obstacle" {
            if count == 4 and first < 48 and second < 24 and third >= 1 and third <= 6 {
                AddObstacle({ x: first.to_i64_wrap(), y: second.to_i64_wrap(), r: third.to_i64_wrap() })
            } else {
                Rejected("ERROR: obstacle X Y R needs X 0-47, Y 0-23, R 1-6")
            }
        } else if text == "clear obstacles" {
            ClearObstacles
        } else if head == "clear" {
            Rejected("ERROR: clear obstacles removes every obstacle")
        } else if text == "goal off" {
            GoalOff
        } else if head == "goal" {
            if count == 3 and first < 48 and second < 24 { Goal(first.to_i64_wrap(), second.to_i64_wrap()) } else { Rejected("ERROR: goal X Y needs X 0-47 and Y 0-23, or goal off") }
        } else {
            Rejected("ERROR: unknown command - try help")
        }
        }
    }
}

## A time.tick event steps a running flock; a primary click sets the goal.
## Other host events are silent, so pointer noise never spams the notice.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) =>
        if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
            Tick
        } else {
            press = Pointer.read(doc)
            valid = press.release and press.button == "primary" and press.is_click
            x = press.x
            y = press.y
            if valid and x < 48 and y < 24 { GoalTap(x.to_i64_wrap(), y.to_i64_wrap()) } else { Silent }
        }
    Err(_) => Silent
}

# --- the simulation -----------------------------------------------------------

step_many : Model, U64 -> Model
step_many = |model, n| List.fold(List.repeat(0, n), model, |m, _zero| step_once(m))

## One tick of flight. The motion itself is unchanged from the sandbox:
## strikes, the cohesion hold and the latched outcome are bookkeeping on
## top, so old histories replay to the same flock, tick and hash. A strike
## is the predator ending a tick within 1 cell of a boid, with a 50-tick
## cooldown before it can strike again; it does not move the predator.
step_once : Model -> Model
step_once = |model| {
    old = model.boids
    moved = List.map_with_index(old, |boid, i| steer(model, old, boid, i))
    chased = chase(model, old)
    flown = { ..model, boids: moved, px: chased.x, py: chased.y, tick: model.tick + 1 }
    cohesion = cohesion_score(flown)
    hold = if cohesion >= score_target(flown) { model.hold + 1 } else { 0 }
    best = if cohesion > model.best { cohesion } else { model.best }
    strike_now = model.predator and model.cooldown == 0 and List.any(moved, |boid| {
        dx = delta(boid.x - chased.x, world_w)
        dy = delta(boid.y - chased.y, world_h)
        dx * dx + dy * dy < 65536
    })
    strikes = if strike_now { model.strikes + 1 } else { model.strikes }
    cooldown = if strike_now { 50 } else if model.cooldown > 0 { model.cooldown - 1 } else { 0 }
    outcome = if model.outcome != 0 {
        model.outcome
    } else if hold >= hold_needed {
        1
    } else if strikes >= max_strikes {
        2
    } else if flown.tick + model.penalty >= deadline(model) {
        2
    } else {
        0
    }
    settled = { ..flown, hold: hold, best: best, strikes: strikes, cooldown: cooldown, outcome: outcome }
    if model.outcome != 0 or outcome == 0 {
        settled
    } else if outcome == 1 {
        points = bank_points(settled)
        if settled.level >= settled.cleared {
            { ..settled, banked: settled.banked + points, cleared: settled.level + 1, last_points: points, grade_points: win_grade(settled) }
        } else {
            { ..settled, last_points: 0, grade_points: win_grade(settled) }
        }
    } else {
        { ..settled, last_points: 0, grade_points: loss_grade(settled) }
    }
}

## Points for a first clear of a level: base by level, time left, cohesion
## margin over the target, less strikes, scaled down for tiny flocks so
## `boids 2` cannot farm a full-size score. Replaying a cleared level
## banks nothing.
bank_points : Model -> I64
bank_points = |model| {
    scale = imin(List.len(model.boids).to_i64_wrap(), 24)
    raw = 500 + 250 * model.level.to_i64_wrap() + ticks_left(model).to_i64_wrap() + imin(model.best - score_target(model), 500) - 100 * model.strikes.to_i64_wrap()
    imax(100, (raw * scale) / 24)
}

## S-F grade points, latched when the outcome is decided. A win grades on
## time left, hints, strikes, mercy easing and earlier attempts; a loss
## is capped at 39 (a D at best, usually an F).
win_grade : Model -> I64
win_grade = |model| clamp(55 + (45 * ticks_left(model).to_i64_wrap()) / deadline(model).to_i64_wrap() - 8 * model.hints.to_i64_wrap() - 12 * model.strikes.to_i64_wrap() - 10 * model.mercy.to_i64_wrap() - 5 * imin(model.attempt.to_i64_wrap(), 4), 0, 100)

loss_grade : Model -> I64
loss_grade = |model| {
    target = score_target(model)
    if target <= 0 { 0 } else { imin(39, (39 * imax(model.best, 0)) / target) }
}

grade_letter : Model -> Str
grade_letter = |model|
    if model.grade_points < 0 {
        "-"
    } else if model.grade_points >= 90 {
        "S"
    } else if model.grade_points >= 80 {
        "A"
    } else if model.grade_points >= 65 {
        "B"
    } else if model.grade_points >= 50 {
        "C"
    } else if model.grade_points >= 35 {
        "D"
    } else {
        "F"
    }

final_score : Model -> I64
final_score = |model| imax(0, model.banked - model.debt.to_i64_wrap())

Sums : { n : I64, cx : I64, cy : I64, avx : I64, avy : I64, sx : I64, sy : I64 }

empty_sums : Sums
empty_sums = { n: 0, cx: 0, cy: 0, avx: 0, avy: 0, sx: 0, sy: 0 }

## One boid's next state, read from the previous positions of the whole flock.
steer : Model, List(Boid), Boid, U64 -> Boid
steer = |model, flock, boid, index| {
    sums = List.fold(List.map_with_index(flock, |other, j| { other: other, j: j }), empty_sums, |acc, entry| {
        dx = delta(entry.other.x - boid.x, world_w)
        dy = delta(entry.other.y - boid.y, world_h)
        d2 = dx * dx + dy * dy
        if entry.j == index or d2 >= view_range2 {
            acc
        } else {
            close = d2 < separation_range2
            {
                n: acc.n + 1,
                cx: acc.cx + dx,
                cy: acc.cy + dy,
                avx: acc.avx + entry.other.vx,
                avy: acc.avy + entry.other.vy,
                sx: if close { acc.sx - dx } else { acc.sx },
                sy: if close { acc.sy - dy } else { acc.sy },
            }
        }
    })
    flockx = if sums.n > 0 { (model.coh * (sums.cx / sums.n)) / 256 + (model.ali * (sums.avx / sums.n - boid.vx)) / 32 } else { 0 }
    flocky = if sums.n > 0 { (model.coh * (sums.cy / sums.n)) / 256 + (model.ali * (sums.avy / sums.n - boid.vy)) / 32 } else { 0 }
    avoid = List.fold(model.obstacles, { x: 0, y: 0 }, |acc, o| {
        limit = (o.r + 2) * unit
        dx = delta(boid.x - o.x * unit, world_w)
        dy = delta(boid.y - o.y * unit, world_h)
        if dx * dx + dy * dy < limit * limit { { x: acc.x + (dx * 48) / limit, y: acc.y + (dy * 48) / limit } } else { acc }
    })
    goalx = if model.goal_on { delta(model.gx * unit - boid.x, world_w) / 128 } else { 0 }
    goaly = if model.goal_on { delta(model.gy * unit - boid.y, world_h) / 128 } else { 0 }
    fdx = delta(boid.x - model.px, world_w)
    fdy = delta(boid.y - model.py, world_h)
    fleeing = model.predator and fdx * fdx + fdy * fdy < predator_range2
    fleex = if fleeing { (fdx * 64) / 2048 } else { 0 }
    fleey = if fleeing { (fdy * 64) / 2048 } else { 0 }
    ax = clamp(flockx + (model.sep * sums.sx) / 64 + avoid.x + goalx + fleex, 0 - max_accel, max_accel)
    ay = clamp(flocky + (model.sep * sums.sy) / 64 + avoid.y + goaly + fleey, 0 - max_accel, max_accel)
    vx = clamp(boid.vx + ax, 0 - max_speed, max_speed)
    vy = clamp(boid.vy + ay, 0 - max_speed, max_speed)
    slow = abs_i64(vx) + abs_i64(vy) < min_speed
    nvx = if !slow { vx } else if vx == 0 and vy == 0 { min_speed } else { vx + vx / 2 }
    nvy = if !slow { vy } else if vx == 0 and vy == 0 { 0 } else { vy + vy / 2 }
    { x: wrap(boid.x + nvx, world_w), y: wrap(boid.y + nvy, world_h), vx: nvx, vy: nvy }
}

## The predator closes a quarter of the way to its nearest boid each tick.
chase : Model, List(Boid) -> { x : I64, y : I64 }
chase = |model, flock| {
    if !model.predator or List.len(flock) == 0 {
        { x: model.px, y: model.py }
    } else {
        nearest = List.fold(flock, { found: Bool.False, d2: 0, dx: 0, dy: 0 }, |best, boid| {
            dx = delta(boid.x - model.px, world_w)
            dy = delta(boid.y - model.py, world_h)
            d2 = dx * dx + dy * dy
            if !best.found or d2 < best.d2 { { found: Bool.True, d2: d2, dx: dx, dy: dy } } else { best }
        })
        {
            x: wrap(model.px + clamp(nearest.dx / 4, -128, 128), world_w),
            y: wrap(model.py + clamp(nearest.dy / 4, -128, 128), world_h),
        }
    }
}

# --- views and records --------------------------------------------------------

glyph : Boid -> U8
glyph = |boid| {
    ax = abs_i64(boid.vx)
    ay = abs_i64(boid.vy)
    if ax >= 2 * ay {
        if boid.vx >= 0 { 62 } else { 60 }
    } else if ay >= 2 * ax {
        if boid.vy >= 0 { 118 } else { 94 }
    } else if (boid.vx > 0) == (boid.vy > 0) {
        92
    } else {
        47
    }
}

cell : I64, I64 -> U64
cell = |x, y| (y * cols + x).to_u64_wrap()

grid : Model -> List(U8)
grid = |model| {
    blank = List.repeat(46, 1152)
    walls = List.fold(List.map_with_index(blank, |_dot, i| i), blank, |acc, i| {
        x = (i % 48).to_i64_wrap()
        y = (i / 48).to_i64_wrap()
        inside = List.any(model.obstacles, |o| {
            dx = delta(x - o.x, cols)
            dy = delta(y - o.y, rows)
            dx * dx + dy * dy <= o.r * o.r
        })
        if inside { set_byte(acc, i, 79) } else { acc }
    })
    goal = if model.goal_on { set_byte(walls, cell(model.gx, model.gy), 42) } else { walls }
    birds = List.fold(model.boids, goal, |acc, boid| set_byte(acc, cell(boid.x / unit, boid.y / unit), glyph(boid)))
    if model.predator { set_byte(birds, cell(model.px / unit, model.py / unit), 88) } else { birds }
}

board_rows : Model -> List(Str)
board_rows = |model| {
    bytes = grid(model)
    List.map_with_index(List.repeat(0, 24), |_zero, row| bytes_to_str(List.sublist(bytes, { start: row * 48, len: 48 }), ""))
}

neighbour_total : List(Boid) -> I64
neighbour_total = |flock| List.fold(flock, 0, |total, boid|
    total + List.count_if(flock, |other| {
        dx = delta(other.x - boid.x, world_w)
        dy = delta(other.y - boid.y, world_h)
        d2 = dx * dx + dy * dy
        d2 > 0 and d2 < view_range2
    }).to_i64_wrap())

## Mean neighbours in sight per boid, in hundredths.
cohesion_of : List(Boid) -> I64
cohesion_of = |flock| {
    n = List.len(flock).to_i64_wrap()
    if n == 0 { 0 } else { (neighbour_total(flock) * 100) / n }
}

cohesion_score : Model -> I64
cohesion_score = |model| cohesion_of(model.boids)

## Challenge score: the live cohesion itself. Flying in circles earns
## nothing; only a gathered flock scores, and it must hold the target.
score : Model -> I64
score = |model| cohesion_score(model)

## The target is a share of the flock each boid must see: 72% of its
## flock mates on level 1, 3 points more per level (capped at 88%), plus
## a flat 25 per level. An untuned flock, or one merely drifting to a
## goal, peaks near two-thirds of its mates in sight and cannot hold the
## target; tuning the weights and setting a goal does. Scaling with flock
## size keeps `boids 40` from being a free win and `boids 2` from being
## impossible early on. Mercy easing after a loss drops the share by 4
## points per rematch (floor 50%) at the cost of debt and grade.
score_target : Model -> I64
score_target = |model| {
    n = List.len(model.boids).to_i64_wrap()
    mates = if n > 1 { n - 1 } else { 0 }
    full = if model.level >= 6 { 88 } else { 72 + model.level.to_i64_wrap() * 3 }
    share = imax(50, full - 4 * model.mercy.to_i64_wrap())
    mates * share + model.level.to_i64_wrap() * 25
}

## Ticks allowed per attempt: 360 on level 1, 30 fewer per level, floor
## 240, plus 60 per mercy easing. Hint penalties count against the budget.
deadline : Model -> U64
deadline = |model| (if model.level >= 4 { 240 } else { 360 - model.level * 30 }) + 60 * model.mercy

ticks_left : Model -> U64
ticks_left = |model| {
    spent = model.tick + model.penalty
    limit = deadline(model)
    if spent >= limit { 0 } else { limit - spent }
}

## From level 3 the predator is locked on: escalation that cannot be
## switched away, only flown around.
predator_locked : Model -> Bool
predator_locked = |model| model.level >= 2

won : Model -> Bool
won = |model| model.outcome == 1

lost : Model -> Bool
lost = |model| model.outcome == 2

outcome_word : Model -> Str
outcome_word = |model| if model.outcome == 1 { "won" } else if model.outcome == 2 { "lost" } else { "in_progress" }

## The predator is within 4 cells of some boid (boids flee it within 8).
predator_close : Model -> Bool
predator_close = |model| model.predator and List.any(model.boids, |boid| {
    dx = delta(boid.x - model.px, world_w)
    dy = delta(boid.y - model.py, world_h)
    dx * dx + dy * dy < 1048576
})

mean_speed : Model -> I64
mean_speed = |model| {
    n = List.len(model.boids).to_i64_wrap()
    total = List.fold(model.boids, 0, |sum, boid| sum + abs_i64(boid.vx) + abs_i64(boid.vy))
    if n == 0 { 0 } else { total / n }
}

## A deterministic digest of the tick, every boid and the predator.
hash : Model -> U64
hash = |model| {
    words = List.fold(model.boids, [], |acc, boid| List.concat(acc, [boid.x, boid.y, boid.vx, boid.vy]))
    body = List.fold(words, Rng.step(U64.bitwise_xor(model.tick, 6364136223846793005)), |h, word| Rng.step(U64.bitwise_xor(h, word.to_u64_wrap())))
    Rng.step(U64.bitwise_xor(Rng.step(U64.bitwise_xor(body, model.px.to_u64_wrap())), model.py.to_u64_wrap()))
}

on_off : Bool -> Str
on_off = |flag| if flag { "on" } else { "off" }

goal_text : Model -> Str
goal_text = |model| if model.goal_on { "${model.gx.to_str()},${model.gy.to_str()}" } else { "off" }

view : Model -> Str
view = |model| {
    state = if model.running { "running" } else { "paused" }
    header = "BOIDS FLOCK  seed=${model.seed.to_str()}  tick ${model.tick.to_str()}  ${state}"
    weights = "Boids ${List.len(model.boids).to_str()} · sep ${model.sep.to_str()} · align ${model.ali.to_str()} · cohere ${model.coh.to_str()}"
    predator_text = if predator_locked(model) { "on (locked)" } else { on_off(model.predator) }
    extras = "Predator ${predator_text} · Goal ${goal_text(model)} · Obstacles ${List.len(model.obstacles).to_str()}"
    neighbours = cohesion_score(model)
    metrics = "Neighbours ${fmt100(neighbours)} · Best ${fmt100(model.best)} · Speed ${mean_speed(model).to_str()}"
    mercy_text = if model.mercy > 0 { " · mercy easing x${model.mercy.to_str()}" } else { "" }
    goal_line = "GOAL: hold cohesion >= ${fmt100(score_target(model))} for ${hold_needed.to_str()} ticks before tick ${deadline(model).to_str()} · Level ${(model.level + 1).to_str()} · hold ${model.hold.to_str()}/${hold_needed.to_str()} · ticks left ${ticks_left(model).to_str()} · hints ${model.hints.to_str()}/${max_hints.to_str()}${mercy_text}"
    predator_danger = if predator_locked(model) { "predator locked on" } else if model.predator { "predator out" } else { "predator off" }
    close_text = if predator_close(model) { " · predator CLOSE - a strike lands within 1 cell!" } else { "" }
    danger_line = "DANGER: ${predator_danger} · strikes ${model.strikes.to_str()}/${max_strikes.to_str()} · deadline tick ${deadline(model).to_str()} (${ticks_left(model).to_str()} left)${close_text}"
    score_line = "SCORE: Score ${score(model).to_str()} / ${score_target(model).to_str()} · banked ${model.banked.to_str()} - debt ${model.debt.to_str()} = ${final_score(model).to_str()} · Grade ${grade_letter(model)}"
    banner = if won(model) and model.last_points > 0 {
        "\nWIN! Cohesion held at the target - banked +${model.last_points.to_str()}, Grade ${grade_letter(model)} - [next] for a harder level, [reset] to replay (debt, new layout, no re-bank); the flock can keep flying"
    } else if won(model) {
        "\nWIN! Cohesion held at the target - this level was already banked, Grade ${grade_letter(model)} - [next] for a harder level, [reset] to replay (debt, new layout); the flock can keep flying"
    } else if lost(model) and model.strikes >= max_strikes {
        "\nLOSE: the predator struck ${max_strikes.to_str()} times - Grade ${grade_letter(model)} - [reset] rematch: setup kept, new layout, mercy easing, debt charged; the flock can keep flying"
    } else if lost(model) {
        "\nLOSE: the deadline passed with the flock scattered - Grade ${grade_letter(model)} - [reset] rematch: setup kept, new layout, mercy easing, debt charged; the flock can keep flying"
    } else {
        ""
    }
    warning = if model.outcome == 0 and predator_close(model) {
        "\nWarning: predator close to the flock - a strike lands within 1 cell!"
    } else if model.outcome == 0 and ticks_left(model) <= 50 {
        "\nWarning: only ${ticks_left(model).to_str()} ticks left to gather the flock!"
    } else if model.outcome == 0 and neighbours < 150 {
        "\nWarning: cohesion low - the flock is scattered"
    } else {
        ""
    }
    notice_line = if model.notice == "" { "" } else { "\nNotice: ${model.notice}" }
    buttons = "Buttons: ${Str.join_with(button_labels(model), " ")}"
    "${header}\n${Str.join_with(board_rows(model), "\n")}\n${weights}\n${extras}\n${metrics}\n${goal_line}\n${danger_line}\n${score_line}${banner}${warning}${notice_line}\n${buttons}\n${help_line}"
}

## The button row is state-aware and verbatim: every label shown is an
## exact accepted command for the current state, and a command the state
## would reject (next before a win, pause while paused, predator while
## locked, hint with none left, reset at the start) is not shown.
button_labels : Model -> List(Str)
button_labels = |model| {
    playing = model.outcome == 0
    start = [if model.running { "[pause]" } else { "[run]" }, "[step]", "[step 10]"]
    tuned = add_button(add_button(add_button(add_button(add_button(add_button(start, playing and model.sep > 0, "[sep-]"), playing and model.sep < 10, "[sep+]"), playing and model.ali > 0, "[align-]"), playing and model.ali < 10, "[align+]"), playing and model.coh > 0, "[cohere-]"), playing and model.coh < 10, "[cohere+]")
    goaled = add_button(add_button(tuned, playing and !(model.goal_on and model.gx == 24 and model.gy == 12), "[goal 24 12]"), playing and model.goal_on, "[goal off]")
    hunted = add_button(add_button(goaled, !predator_locked(model), "[predator]"), playing and model.hints < max_hints, "[hint]")
    ended = add_button(add_button(hunted, won(model), "[next]"), !at_start(model), "[reset]")
    List.append(ended, "[help]")
}

add_button : List(Str), Bool, Str -> List(Str)
add_button = |labels, show, label| if show { List.append(labels, label) } else { labels }

## Hundredths as a decimal: 1380 becomes 13.80.
fmt100 : I64 -> Str
fmt100 = |n| "${(n / 100).to_str()}.${pad2(n % 100)}"

pad2 : I64 -> Str
pad2 = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## A running flock asks the host for a tick ten times a second.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.running {
        "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"
    } else {
        "{}"
    }

# Both projections have fixed, shallow JSON shapes. Only strings require
# escaping. Preserve the v1 field order, encoder ceiling and optional notice.
json_object : List(Str) -> Str
json_object = |fields| {
    text = "{${Str.join_with(fields, ",")}}"
    if Str.count_utf8_bytes(text) <= RocJson.max_output_bytes { text } else { "{}" }
}

json_strings : List(Str) -> Str
json_strings = |items| "[${Str.join_with(List.map(items, RocJson.quote), ",")}]"

json_bool : Bool -> Str
json_bool = |flag| if flag { "true" } else { "false" }

records : Model -> Str
records = |model| {
    goal = if model.goal_on { "{\"x\":${model.gx.to_str()},\"y\":${model.gy.to_str()}}" } else { "null" }
    obstacles = List.map(model.obstacles, |o| "${o.x.to_str()} ${o.y.to_str()} ${o.r.to_str()}")
    flock = List.map(model.boids, |b| "${b.x.to_str()} ${b.y.to_str()} ${b.vx.to_str()} ${b.vy.to_str()}")
    summary = "level ${(model.level + 1).to_str()}, tick ${model.tick.to_str()}, ${List.len(model.boids).to_str()} boids, ${outcome_word(model)}"
    outcome = RocJson.quote(outcome_word(model))
    json_object([
        "\"app_id\":\"boids-flock\"",
        "\"seed\":${model.seed.to_str()}",
        "\"tick\":${model.tick.to_str()}",
        "\"running\":${json_bool(model.running)}",
        "\"boids\":${List.len(model.boids).to_str()}",
        "\"separation\":${model.sep.to_str()}",
        "\"alignment\":${model.ali.to_str()}",
        "\"cohesion\":${model.coh.to_str()}",
        "\"predator\":${json_bool(model.predator)}",
        "\"predator_x\":${model.px.to_str()}",
        "\"predator_y\":${model.py.to_str()}",
        "\"obstacles\":${json_strings(obstacles)}",
        "\"goal\":${goal}",
        "\"neighbours_x100\":${cohesion_score(model).to_str()}",
        "\"level\":${model.level.to_str()}",
        "\"score\":${score(model).to_str()}",
        "\"score_target\":${score_target(model).to_str()}",
        "\"won\":${json_bool(won(model))}",
        "\"lost\":${json_bool(lost(model))}",
        "\"outcome\":${outcome}",
        "\"best_cohesion_x100\":${model.best.to_str()}",
        "\"hold\":${model.hold.to_str()}",
        "\"deadline\":${deadline(model).to_str()}",
        "\"ticks_left\":${ticks_left(model).to_str()}",
        "\"strikes\":${model.strikes.to_str()}",
        "\"hints\":${model.hints.to_str()}",
        "\"penalty_ticks\":${model.penalty.to_str()}",
        "\"banked\":${model.banked.to_str()}",
        "\"debt\":${model.debt.to_str()}",
        "\"final_score\":${final_score(model).to_str()}",
        "\"grade\":${RocJson.quote(grade_letter(model))}",
        "\"grade_points\":${model.grade_points.to_str()}",
        "\"last_points\":${model.last_points.to_str()}",
        "\"attempt\":${model.attempt.to_str()}",
        "\"resets\":${model.resets.to_str()}",
        "\"hints_total\":${model.hints_total.to_str()}",
        "\"mercy\":${model.mercy.to_str()}",
        "\"cleared\":${model.cleared.to_str()}",
        "\"notice\":${RocJson.quote(model.notice)}",
        "\"mean_speed\":${mean_speed(model).to_str()}",
        "\"flock\":${json_strings(flock)}",
        "\"board\":${RocJson.quote(Str.join_with(board_rows(model), ""))}",
        "\"hash\":${RocJson.quote(hash(model).to_str())}",
        "\"moves\":${List.len(model.history).to_str()}",
        "\"app_result\":{\"app_id\":\"boids-flock\",\"result_kind\":\"scored\",\"players\":[\"player\"]",
        "\"outcome\":${outcome}",
        "\"summary\":${RocJson.quote(summary)}}",
    ])
}

## Canonical complete state: the seed and every accepted command. The tick and
## hash are stored too and must agree with a replay of the commands. The
## notice rides along only when non-empty (a rejection is not in the
## history), so an idle or legacy snapshot is byte-identical to before.
snapshot : Model -> Str
snapshot = |model| {
    fields = [
        "\"version\":1",
        "\"seed\":${model.seed.to_str()}",
        "\"history\":${json_strings(model.history)}",
        "\"tick\":${model.tick.to_str()}",
        "\"hash\":\"${hash(model).to_str()}\"",
    ]
    json_object(if model.notice == "" { fields } else { List.append(fields, "\"notice\":${RocJson.quote(model.notice)}") })
}

## Count actual parsed steps before running any of them. Individual
## steps are bounded by max_step. Include bracketed and typed aliases
## so an invalid, non-canonical journal cannot evade the work limit.
history_fits : List(Str) -> Bool
history_fits = |history| {
    List.len(history) <= 5000 and List.fold(history, 0.U64, |total, step| match parse_command(step) {
        Step(n) => total + n
        Tick => total + 1
        TypedTick => total + 1
        _ => total
    }) <= 200000
}

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, cmd| update(m, 0, cmd))

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "tick", "hash"], |key| has_field(doc, key))
        numbers_valid = RocJson.has_number_u64(doc, "version") and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "tick")
        history = RocJson.get_strings_or(doc, "history", [])
        notice = RocJson.get_string_or(doc, "notice", "")
        notice_valid = Str.count_utf8_bytes(notice) <= 400 and (notice == "" or Str.starts_with(notice, "Rejected:") or Str.starts_with(notice, "ERROR:") or Str.starts_with(notice, "Hint ") or Str.starts_with(notice, "Commands:"))
        if fields_valid and numbers_valid and has_array_field(doc, "history") and RocJson.get_number_u64_or(doc, "version", 0) == 1 and notice_valid and history_fits(history) {
            # Each input appends at most one entry. Equality of the
            # reconstructed history therefore proves every step made
            # progress and none was rejected, merged, or rewritten.
            rebuilt = play(RocJson.get_number_u64_or(doc, "seed", 0), history)
            if rebuilt.history == history and rebuilt.tick == RocJson.get_number_u64_or(doc, "tick", 0) and hash(rebuilt).to_str() == RocJson.get_string_or(doc, "hash", "") {
                { ..rebuilt, notice: RocJson.get_string_or(doc, "notice", rebuilt.notice) }
            } else {
                init(0)
            }
        } else {
            init(0)
        }
    }
    Err(_) => init(0)
}

# --- small helpers -------------------------------------------------------------

## Integer division and remainder truncate toward zero, so wrap fixes the sign.
wrap : I64, I64 -> I64
wrap = |v, limit| {
    r = v % limit
    if r < 0 { r + limit } else { r }
}

## The shortest signed offset on a torus of the given size.
delta : I64, I64 -> I64
delta = |v, limit| wrap(v + limit / 2, limit) - limit / 2

clamp : I64, I64, I64 -> I64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

imin : I64, I64 -> I64
imin = |a, b| if a < b { a } else { b }

imax : I64, I64 -> I64
imax = |a, b| if a > b { a } else { b }

umin : U64, U64 -> U64
umin = |a, b| if a < b { a } else { b }

set_byte : List(U8), U64, U8 -> List(U8)
set_byte = |bytes, index, value| match List.set(bytes, index, value) {
    Ok(next) => next
    Err(_) => bytes
}

parse_u64 : Str -> U64
parse_u64 = |text| match U64.from_str(text) { Ok(n) => n Err(_) => 100000 }

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }), "")

has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
has_array_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }

# --- deterministic test oracle ---------------------------------------------------

expect init(7) == init(7) and init(7) != init(8)
expect List.len(init(3).boids) == 24 and List.all(init(3).boids, |b| b.x >= 0 and b.x < world_w and b.y >= 0 and b.y < world_h and abs_i64(b.vx) <= 120 and abs_i64(b.vy) <= 120)
expect (List.first(init(0).boids) ?? { x: 0, y: 0, vx: 0, vy: 0 }) == { x: 3501, y: 2166, vx: 45, vy: 82 }

# Fixed-point rules, checked against an independent reference implementation.
expect {
    pair = { ..init(0), boids: [{ x: 1000, y: 1000, vx: 0, vy: 0 }, { x: 1100, y: 1000, vx: 0, vy: 0 }] }
    step_once(pair).boids == [{ x: 988, y: 1000, vx: -12, vy: 0 }, { x: 1112, y: 1000, vx: 12, vy: 0 }]
}
expect {
    lone = { ..init(0), boids: [{ x: 1280, y: 1024, vx: 100, vy: 0 }], obstacles: [{ x: 7, y: 4, r: 2 }] }
    step_once(lone).boids == [{ x: 1356, y: 1024, vx: 76, vy: 0 }]
}
expect {
    run = step_many(init(0), 200)
    hash(run) == 3212894931043244980 and (List.first(run.boids) ?? { x: 0, y: 0, vx: 0, vy: 0 }) == { x: 10256, y: 1907, vx: -16, vy: 54 }
}
expect {
    hunted = step_many(update(init(5), 0, "predator on"), 50)
    hash(hunted) == 14554190358729714217 and hunted.px == 1622 and hunted.py == 4404
}
expect {
    steered = play(1, ["goal 10 5", "obstacle 20 12 3", "sep 8", "step 120"])
    hash(steered) == 8811928145101128059 and steered.history == ["goal 10 5", "obstacle 20 12 3", "sep 8", "step 120"]
}

# Every boid stays on the torus and under the speed limit, and flocks gather.
expect {
    run = step_many(update(init(9), 0, "predator on"), 150)
    List.all(run.boids, |b| b.x >= 0 and b.x < world_w and b.y >= 0 and b.y < world_h and abs_i64(b.vx) <= max_speed and abs_i64(b.vy) <= max_speed)
}
expect cohesion_score(step_many(init(0), 200)) > 3 * cohesion_score(init(0))

# Commands, history and the running clock.
expect {
    steps = play(2, ["step", "step 4", "tick", "run", "tick", "tick"])
    steps.tick == 7 and steps.history == ["step 5", "run", "step 2"] and steps.running
}
expect {
    tick = "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}"
    paused = update(init(4), 0, tick)
    running = update(update(init(4), 0, "run"), 0, tick)
    paused == init(4) and running.tick == 1 and wants(running) != wants(init(4))
}
expect {
    tap = "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":true,\"x\":12,\"y\":7}"
    clicked = update(init(0), 0, tap)
    clicked.goal_on and clicked.gx == 12 and clicked.gy == 7 and clicked.history == ["goal 12 7"]
}
expect {
    tuned = play(0, ["SEP 2", "align 9", "cohere 0", "boids 10", "predator on", "goal off", "obstacle 1 2 3", "obstacle 1 2 3"])
    tuned.sep == 2 and tuned.ali == 9 and tuned.coh == 0 and List.len(tuned.boids) == 10 and tuned.predator and List.len(tuned.obstacles) == 1 and List.len(tuned.history) == 6
}
expect List.len(play(0, ["obstacle 0 1 1", "obstacle 1 1 1", "obstacle 2 1 1", "obstacle 3 1 1", "obstacle 4 1 1", "obstacle 5 1 1", "obstacle 6 1 1", "obstacle 7 1 1"]).obstacles) == max_obstacles

# Illegal input never changes the flock, but it is never silent either:
# junk or malformed input is a loud ERROR, a well-formed command the
# state forbids is Rejected, every notice survives a snapshot round trip,
# and a non-click pointer event stays silent.
expect {
    base = play(6, ["obstacle 3 3 2", "goal 4 4"])
    rejected = List.all([
        "", "nonsense", "step 0", "step 10001", "step two", "sep 11", "align -1", "boids 1", "boids 41",
        "obstacle 48 0 2", "obstacle 0 24 2", "obstacle 1 1 0", "obstacle 1 1 7", "obstacle 3 3 2", "goal 48 0", "goal 4 4",
        "predator off", "pause", "tick", "clear", "sep 6", "next", "boids 24",
    ], |cmd| {
        result = update(base, 0, cmd)
        { ..result, notice: "" } == base and (Str.starts_with(result.notice, "ERROR:") or Str.starts_with(result.notice, "Rejected:")) and Str.contains(view(result), "Notice: ${result.notice}") and restore(snapshot(result)) == result
    })
    silent = update(base, 0, "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":false,\"x\":3,\"y\":2}") == base
    rejected and silent
}

# Replay and snapshots: a restored flock continues exactly like the original.
script : List(Str)
script = ["boids 16", "step 30", "predator on", "obstacle 24 12 4", "STEP 25", "goal 5 20", "cohere 7", "step 40", "goal off", "run", "tick"]

expect {
    walk = List.fold(script, { model: init(3), ok: restore(snapshot(init(3))) == init(3) }, |acc, cmd| {
        next = update(acc.model, 0, cmd)
        { model: next, ok: acc.ok and restore(snapshot(next)) == next }
    })
    resumed = restore(snapshot(walk.model))
    walk.ok and hash(step_many(resumed, 30)) == hash(step_many(walk.model, 30))
}
# Reset rematches the same level with the setup kept (flock size, weights,
# predator, obstacles), and the reset itself replays from the history.
expect {
    played = play(3, script)
    rematch = update(played, 0, "reset")
    List.all([
        rematch.tick == 0,
        rematch.level == played.level,
        rematch.outcome == 0,
        !rematch.running,
        List.len(rematch.boids) == 16,
        rematch.coh == 7,
        rematch.predator,
        rematch.obstacles == played.obstacles,
        rematch.boids == make_flock(1000006, 16),
        rematch.attempt == 1,
        rematch.boids != played.boids,
        rematch.debt > 0,
        (List.last(rematch.history) ?? "") == "reset",
        update(played, 0, "rematch") == rematch,
        restore(snapshot(rematch)) == rematch,
        Str.starts_with(update(init(3), 0, "reset").notice, "Rejected:"),
    ], |ok| ok)
}
# A legacy snapshot (no notice field) restores and re-encodes byte-identically.
expect {
    legacy = "{\"version\":1,\"seed\":3,\"history\":[\"step 3\"],\"tick\":3,\"hash\":\"${hash(play(3, ["step 3"])).to_str()}\"}"
    restore(legacy) == play(3, ["step 3"]) and snapshot(restore(legacy)) == legacy and !Str.contains(snapshot(init(3)), "notice")
}
expect restore("not json") == init(0)
expect restore("{\"version\":1,\"seed\":2,\"history\":[\"step 3\"],\"tick\":3,\"hash\":\"0\"}") == init(0)
expect restore(snapshot(init(2))) == init(2) and init(2) != init(0)

# Challenge, buttons and warnings: button words parse to the same commands,
# the score target is reachable by a scripted route, and `next` after a win
# starts the next level (seed + 1 flock, higher target) with replay intact.
expect {
    base = init(0)
    running = update(base, 0, "run")
    stepped = update(base, 0, "step 3")
    List.all([
        Str.contains(view(base), "Buttons: [run] [step] [step 10] [sep-] [sep+] [align-] [align+] [cohere-] [cohere+] [goal 24 12] [predator] [hint] [help]"),
        update(base, 0, "[Run]") == running,
        update(base, 0, "Run") == running,
        update(base, 0, "play") == running,
        update(running, 0, "[Pause]") == update(running, 0, "pause"),
        update(running, 0, "Pause") == update(running, 0, "pause"),
        update(running, 0, "stop") == update(running, 0, "pause"),
        update(base, 0, "[Step]") == update(base, 0, "step"),
        update(base, 0, "Step") == update(base, 0, "step"),
        update(base, 0, "[Hint]") == update(base, 0, "hint"),
        update(base, 0, "Hint") == update(base, 0, "hint"),
        update(base, 0, "hInT") == update(base, 0, "hint"),
        update(base, 0, "[Predator]") == update(base, 0, "predator on"),
        update(base, 0, "Predator") == update(base, 0, "predator on"),
        update(update(base, 0, "predator"), 0, "[Predator]") == update(update(base, 0, "predator on"), 0, "predator off"),
        update(stepped, 0, "[Reset]") == update(stepped, 0, "reset"),
        update(stepped, 0, "Reset") == update(stepped, 0, "reset"),
        update(stepped, 0, "restart") == update(stepped, 0, "reset"),
        Str.starts_with(update(base, 0, "Next").notice, "Rejected:"),
        Str.contains(update(base, 0, "help").notice, "Commands:"),
        restore(snapshot(update(base, 0, "help"))) == update(base, 0, "help"),
    ], |ok| ok)
}
expect {
    fresh = init(0)
    done = play(0, ["sep 3", "cohere 8", "goal 24 12", "step 300"])
    List.all([
        !won(fresh),
        !lost(fresh),
        score_target(fresh) == 1656,
        deadline(fresh) == 360,
        won(done),
        done.best >= score_target(done),
        Str.contains(view(fresh), "GOAL: hold cohesion >= 16.56"),
        Str.contains(view(fresh), "Score "),
        Str.contains(view(fresh), "/ 1656"),
        Str.contains(view(done), "WIN!"),
        Str.starts_with(update(fresh, 0, "next").notice, "Rejected:"),
        won(update(done, 0, "step 50")),
        restore(snapshot(done)) == done,
    ], |ok| ok)
}
expect {
    done = play(0, ["sep 3", "cohere 8", "goal 24 12", "step 300"])
    fresh = update(done, 0, "next")
    won_again = update(fresh, 0, "step 300")
    third = update(won_again, 0, "[Next]")
    List.all([
        fresh.level == 1,
        fresh.seed == 0,
        fresh.tick == 0,
        fresh.outcome == 0,
        score_target(fresh) == 1750,
        deadline(fresh) == 330,
        fresh.sep == 3,
        fresh.coh == 8,
        fresh.goal_on,
        fresh.history == ["sep 3", "cohere 8", "goal 24 12", "step 300", "next"],
        fresh.boids == init(1).boids,
        update(done, 0, "Next") == fresh,
        restore(snapshot(fresh)) == fresh,
        won(won_again),
        third.level == 2,
        third.predator,
        predator_locked(third),
        score_target(third) == 1844,
        deadline(third) == 300,
        Str.starts_with(update(third, 0, "predator off").notice, "Rejected:"),
        restore(snapshot(third)) == third,
    ], |ok| ok)
}
# Losing to completion: an anti-flock (no cohesion or alignment, maximum
# separation, predator out) never gathers, so the deadline decides, next
# stays locked, and reset rematches with the setup kept.
expect {
    done = play(0, ["sep 10", "align 0", "cohere 0", "predator on", "step 600"])
    rematch = update(done, 0, "[Reset]")
    List.all([
        lost(done),
        !won(done),
        done.tick == 600,
        done.best < score_target(done),
        Str.contains(view(done), "LOSE:"),
        Str.starts_with(update(done, 0, "next").notice, "Rejected:"),
        Str.starts_with(update(done, 0, "hint").notice, "Rejected:"),
        lost(update(done, 0, "step 50")),
        rematch.tick == 0,
        rematch.outcome == 0,
        rematch.sep == 10,
        rematch.ali == 0,
        rematch.coh == 0,
        rematch.predator,
        restore(snapshot(done)) == done,
        restore(snapshot(rematch)) == rematch,
    ], |ok| ok)
}
expect {
    first = List.first(init(0).boids) ?? { x: 0, y: 0, vx: 0, vy: 0 }
    hunted = { ..init(0), predator: Bool.True, px: first.x, py: first.y }
    scattered = { ..init(0), boids: [{ x: 0, y: 0, vx: 48, vy: 0 }, { x: 6144, y: 3072, vx: 48, vy: 0 }] }
    Str.contains(view(hunted), "Warning: predator close") and Str.contains(view(scattered), "Warning: cohesion low")
}

# Hints are capped and costly: 3 per attempt, 30 deadline ticks each, and
# a hint taken with no time left loses the level on the spot.
expect {
    one = play(0, ["hint"])
    three = play(0, ["hint", "hint", "hint"])
    fourth = update(three, 0, "hint")
    late = update({ ..init(0), tick: 580 }, 0, "hint")
    List.all([
        one.hints == 1,
        one.penalty == 30,
        ticks_left(one) == 330,
        Str.contains(one.notice, "Hint 1/3"),
        Str.contains(one.notice, "cohere 8"),
        three.hints == 3,
        three.penalty == 90,
        fourth.hints == 3,
        Str.starts_with(fourth.notice, "Rejected:"),
        restore(snapshot(three)) == three,
        lost(late),
        Str.contains(view(late), "LOSE:"),
    ], |ok| ok)
}

# Flock size is setup only, and the target scales with it, so neither a
# huge flock nor a tiny one is a free win.
expect {
    flown = play(0, ["step 5"])
    refused = update(flown, 0, "boids 40")
    small = play(0, ["boids 10"])
    large = play(0, ["boids 40"])
    List.all([
        Str.starts_with(refused.notice, "Rejected:"),
        List.len(refused.boids) == 24,
        refused.tick == 5,
        score_target(init(0)) == 1656,
        score_target(small) == 648,
        score_target(large) == 2808,
        deadline(init(0)) == 360,
        restore(snapshot(large)) == large,
    ], |ok| ok)
}

# Danger: a strike lands within 1 cell with a cooldown, the third strike
# loses, the deadline loses, and from level 3 the predator cannot be
# switched off.
expect {
    pair = [{ x: 6144, y: 3072, vx: 48, vy: 0 }, { x: 0, y: 0, vx: 48, vy: 0 }]
    hunted = { ..init(0), boids: pair, predator: Bool.True }
    struck = step_once(hunted)
    cooled = step_once(struck)
    third = step_once({ ..hunted, strikes: 2 })
    deadline_hit = step_once({ ..init(0), boids: pair, tick: 599 })
    locked = { ..init(0), level: 2, predator: Bool.True }
    List.all([
        struck.strikes == 1,
        struck.cooldown == 50,
        cooled.strikes == 1,
        lost(third),
        lost(deadline_hit),
        deadline_hit.tick == 600,
        predator_locked(locked),
        deadline(locked) == 300,
        Str.starts_with(update(locked, 0, "predator off").notice, "Rejected:"),
        Str.starts_with(update(locked, 0, "[Predator]").notice, "Rejected:"),
        Str.contains(view(locked), "Predator on (locked)"),
    ], |ok| ok)
}

# Buttons-only win to completion: every command is a verbatim label from
# the state-aware row, and the win banks points with an S/A grade.
expect {
    route = List.concat(["[sep-]", "[sep-]", "[sep-]", "[cohere+]", "[cohere+]", "[cohere+]", "[cohere+]", "[cohere+]", "[goal 24 12]"], List.repeat("[step 10]", 40))
    done = play(0, route)
    List.all([
        won(done),
        done.banked > 0,
        done.last_points == done.banked,
        done.cleared == 1,
        done.grade_points >= 80,
        Str.contains(view(done), "SCORE: Score "),
        Str.contains(view(done), "DANGER: predator off"),
        Str.contains(view(done), "[next]"),
        !Str.contains(view(done), "[hint]"),
        restore(snapshot(done)) == done,
    ], |ok| ok)
}
# Buttons-only lose to completion: an anti-flock built from the row runs
# into the deadline, banks nothing and grades D or F (loss cap).
expect {
    route = List.concat(["[sep+]", "[sep+]", "[sep+]", "[sep+]", "[align-]", "[align-]", "[align-]", "[align-]", "[cohere-]", "[cohere-]", "[cohere-]", "[predator]"], List.repeat("[step 10]", 40))
    done = play(0, route)
    List.all([
        lost(done),
        done.banked == 0,
        done.grade_points <= 39,
        grade_letter(done) == "D" or grade_letter(done) == "F",
        Str.contains(view(done), "LOSE:"),
        Str.contains(view(done), "[reset]"),
        !Str.contains(view(done), "[next]"),
        restore(snapshot(done)) == done,
    ], |ok| ok)
}
# Hint debt escalates for the whole run and survives reset and restore;
# resetting to refill hints makes the next hint dearer, and the layout
# changes so the revealed flock cannot be replayed.
expect {
    hinted = play(0, ["hint", "step 5"])
    rematch = update(hinted, 0, "reset")
    again = update(rematch, 0, "hint")
    List.all([
        hinted.debt == 25,
        rematch.debt == 35,
        rematch.hints == 0,
        rematch.hints_total == 1,
        rematch.attempt == 1,
        rematch.boids != init(0).boids,
        again.debt == 85,
        again.hints_total == 2,
        Str.contains(again.notice, "+50 debt"),
        restore(snapshot(again)) == again,
        restore(snapshot(again)).debt == 85,
    ], |ok| ok)
}
# A cleared level cannot be farmed: reset after a win charges debt, deals
# a new layout, and winning the replay banks nothing more.
expect {
    done = play(0, ["sep 3", "cohere 8", "goal 24 12", "step 40"])
    rematch = update(done, 0, "reset")
    replayed = update(rematch, 0, "step 40")
    List.all([
        won(done),
        done.banked > 0,
        rematch.debt == 29,
        rematch.attempt == 1,
        rematch.banked == done.banked,
        rematch.boids != init(0).boids,
        won(replayed),
        replayed.banked == done.banked,
        replayed.last_points == 0,
        final_score(replayed) == done.banked - 29,
        restore(snapshot(replayed)) == replayed,
    ], |ok| ok)
}
# Losing eases the rematch (mercy: lower target, longer deadline) but
# charges debt and deals a new layout; the eased rematch can still win.
expect {
    done = play(0, ["sep 10", "align 0", "cohere 0", "predator on", "step 400"])
    rematch = update(done, 0, "reset")
    recovered = play(0, ["sep 10", "align 0", "cohere 0", "predator on", "step 400", "reset", "sep 3", "align 4", "cohere 8", "predator off", "goal 24 12", "step 60"])
    List.all([
        lost(done),
        rematch.mercy == 1,
        rematch.debt == 90,
        rematch.attempt == 1,
        score_target(rematch) == 1564,
        deadline(rematch) == 420,
        Str.contains(view(rematch), "mercy easing x1"),
        won(recovered),
        recovered.banked > 0,
        recovered.debt == 90,
        restore(snapshot(recovered)) == recovered,
    ], |ok| ok)
}
# Junk input is a loud, atomic ERROR; bracketed commands unwrap verbatim.
expect {
    base = play(0, ["step 5"])
    junk = List.all(["fly", "[fly]", "sep 99", "step -1", "goal 1", "[]", "step 1 2"], |cmd| {
        result = update(base, 0, cmd)
        { ..result, notice: "" } == base and Str.starts_with(result.notice, "ERROR:")
    })
    List.all([
        junk,
        update(base, 0, "[cohere 8]") == update(base, 0, "cohere 8"),
        update(base, 0, "[step 10]").tick == 15,
        update(base, 0, "[sep+]").sep == 7,
        update(base, 0, "sep-").history == ["step 5", "sep 5"],
        Str.starts_with(update(play(0, ["sep 10"]), 0, "[sep+]").notice, "Rejected:"),
        Str.starts_with(update(play(0, ["cohere 0"]), 0, "cohere-").notice, "Rejected:"),
    ], |ok| ok)
}
# The button row only offers commands the current state accepts.
expect {
    fresh = view(init(0))
    running = view(update(init(0), 0, "run"))
    hinted_out = view(play(0, ["hint", "hint", "hint"]))
    locked = view({ ..init(0), level: 2, predator: Bool.True })
    List.all([
        !Str.contains(fresh, "[next]"),
        !Str.contains(fresh, "[reset]"),
        !Str.contains(fresh, "[pause]"),
        Str.contains(running, "[pause]"),
        !Str.contains(running, "[run]"),
        !Str.contains(hinted_out, "[hint]"),
        !Str.contains(locked, "[predator]"),
        Str.contains(fresh, "GOAL:"),
        Str.contains(fresh, "DANGER:"),
        Str.contains(fresh, "SCORE:"),
        Str.contains(fresh, "Grade -"),
    ], |ok| ok)
}
# Snapshot forgery bounds: a forged notice, an over-long history and an
# over-long step total all restore the fresh seed-zero flock, while a
# legacy snapshot without a notice still restores byte-identically.
expect {
    forged_notice = "{\"version\":1,\"seed\":3,\"history\":[\"step 3\"],\"tick\":3,\"hash\":\"${hash(play(3, ["step 3"])).to_str()}\",\"notice\":\"free win\"}"
    long_history = "{\"version\":1,\"seed\":0,\"history\":[${Str.join_with(List.repeat("\"help\"", 5001), ",")}],\"tick\":0,\"hash\":\"0\"}"
    long_steps = "{\"version\":1,\"seed\":0,\"history\":[${Str.join_with(List.repeat("\"step 10000\"", 21), ",")}],\"tick\":0,\"hash\":\"0\"}"
    List.all([
        restore(forged_notice) == init(0),
        restore(long_history) == init(0),
        restore(long_steps) == init(0),
        !Str.contains(snapshot(init(0)), "banked"),
        restore(snapshot(init(0))) == init(0),
    ], |ok| ok)
}
# A tiny flock cannot farm a full-size score, and the seed varies layout.
expect {
    tiny = play(0, ["boids 2", "sep 3", "cohere 8", "goal 24 12", "step 60"])
    full = play(0, ["sep 3", "cohere 8", "goal 24 12", "step 60"])
    List.all([
        won(tiny),
        won(full),
        tiny.banked * 4 < full.banked,
        init(0).boids != init(1).boids,
        init(1).boids != init(2).boids,
    ], |ok| ok)
}

# Test oracle: the original generic encoders define every v1 wire byte.
reference_records : Model -> Str
reference_records = |model| {
    goal = if model.goal_on {
        RocJson.Object([
            { key: "x", value: RocJson.Number(model.gx.to_str()) },
            { key: "y", value: RocJson.Number(model.gy.to_str()) },
        ])
    } else {
        RocJson.Null
    }
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("boids-flock") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "running", value: RocJson.Bool(model.running) },
        { key: "boids", value: RocJson.Number(List.len(model.boids).to_str()) },
        { key: "separation", value: RocJson.Number(model.sep.to_str()) },
        { key: "alignment", value: RocJson.Number(model.ali.to_str()) },
        { key: "cohesion", value: RocJson.Number(model.coh.to_str()) },
        { key: "predator", value: RocJson.Bool(model.predator) },
        { key: "predator_x", value: RocJson.Number(model.px.to_str()) },
        { key: "predator_y", value: RocJson.Number(model.py.to_str()) },
        { key: "obstacles", value: RocJson.Array(List.map(model.obstacles, |o| RocJson.String("${o.x.to_str()} ${o.y.to_str()} ${o.r.to_str()}"))) },
        { key: "goal", value: goal },
        { key: "neighbours_x100", value: RocJson.Number(cohesion_score(model).to_str()) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "score_target", value: RocJson.Number(score_target(model).to_str()) },
        { key: "won", value: RocJson.Bool(won(model)) },
        { key: "lost", value: RocJson.Bool(lost(model)) },
        { key: "outcome", value: RocJson.String(outcome_word(model)) },
        { key: "best_cohesion_x100", value: RocJson.Number(model.best.to_str()) },
        { key: "hold", value: RocJson.Number(model.hold.to_str()) },
        { key: "deadline", value: RocJson.Number(deadline(model).to_str()) },
        { key: "ticks_left", value: RocJson.Number(ticks_left(model).to_str()) },
        { key: "strikes", value: RocJson.Number(model.strikes.to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "penalty_ticks", value: RocJson.Number(model.penalty.to_str()) },
        { key: "banked", value: RocJson.Number(model.banked.to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "final_score", value: RocJson.Number(final_score(model).to_str()) },
        { key: "grade", value: RocJson.String(grade_letter(model)) },
        { key: "grade_points", value: RocJson.Number(model.grade_points.to_str()) },
        { key: "last_points", value: RocJson.Number(model.last_points.to_str()) },
        { key: "attempt", value: RocJson.Number(model.attempt.to_str()) },
        { key: "resets", value: RocJson.Number(model.resets.to_str()) },
        { key: "hints_total", value: RocJson.Number(model.hints_total.to_str()) },
        { key: "mercy", value: RocJson.Number(model.mercy.to_str()) },
        { key: "cleared", value: RocJson.Number(model.cleared.to_str()) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "mean_speed", value: RocJson.Number(mean_speed(model).to_str()) },
        { key: "flock", value: RocJson.Array(List.map(model.boids, |b| RocJson.String("${b.x.to_str()} ${b.y.to_str()} ${b.vx.to_str()} ${b.vy.to_str()}"))) },
        { key: "board", value: RocJson.String(Str.join_with(board_rows(model), "")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("boids-flock") },
            { key: "result_kind", value: RocJson.String("scored") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome_word(model)) },
            { key: "summary", value: RocJson.String("level ${(model.level + 1).to_str()}, tick ${model.tick.to_str()}, ${List.len(model.boids).to_str()} boids, ${outcome_word(model)}") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command. The tick and
## hash are stored too and must agree with a replay of the commands. The
## notice rides along only when non-empty (a rejection is not in the
## history), so an idle or legacy snapshot is byte-identical to before.
reference_snapshot : Model -> Str
reference_snapshot = |model| {
    base = [
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "history", value: RocJson.from_strings(model.history) },
        { key: "tick", value: RocJson.Number(model.tick.to_str()) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
    ]
    fields = if model.notice == "" { base } else { List.append(base, { key: "notice", value: RocJson.String(model.notice) }) }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

expect {
    start = init(0)
    active = play(7, ["boids 2", "obstacle 0 1 2", "goal 24 12", "run", "tick"])
    messages = { ..active, notice: "ERROR: \"flock\"\\\n\t" }
    List.all([start, active, messages, { ..active, outcome: 1 }, { ..active, outcome: 2 }], |state| {
        records(state) == reference_records(state) and snapshot(state) == reference_snapshot(state)
    })
}

expect {
    steps = List.repeat("step 10000", 20)
    history_fits(steps) and !history_fits(List.append(steps, "[Step]")) and !history_fits(List.append(steps, "tick")) and !history_fits(List.repeat("help", 5001))
}

expect {
    first = update(init(2), 0, "help")
    twice = update(first, 0, "[help]")
    twice == first and restore(snapshot(twice)) == first and restore(snapshot({ ..twice, history: ["help", "help"] })) == init(0)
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
