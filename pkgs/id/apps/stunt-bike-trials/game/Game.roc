import midway.HistorySave
import lib.RocJson
import rng.Rng
import primitives.OptionalCap
import primitives.Cohort

# Stunt Bike Trials: a side-view motorbike trials course. The bike is two
# wheels held a fixed wheelbase apart, with the rider's head above the frame.
# Throttle drives the rear wheel and lifts the front, leaning rocks the frame,
# and a crash happens when the head touches the ground. Clearing a course
# opens the next one (Meadow, Quarry, Ridge, then a faster-clock lap 2), and
# a live score rewards progress and checkpoints against time and faults.
# Everything is integer fixed point (256 sub-units per cell) and every tick runs four sub-steps in a
# fixed order, so the seed and the accepted commands fix every later state.

Wheel : { x : I64, y : I64, vx : I64, vy : I64 }

Bike : { rear : Wheel, front : Wheel, rear_ground : Bool, front_ground : Bool, crashed : Bool }

Command : [
    Reset,
    Step(U64),
    Tick,
    Running(Bool),
    Throttle(U64),
    Lean(I64),
    Restart,
    Retry,
    Course(U64),
    Next,
    ToggleRun,
    Hint,
    Invalid,
]

Model : {
    seed : U64,
    course : U64,
    level : U64,
    heights : List(I64),
    bike : Bike,
    throttle : U64,
    lean : I64,
    state : U64,
    time : U64,
    checkpoint : U64,
    faults : U64,
    trace : List(I64),
    best_time : U64,
    best_faults : U64,
    best_trace : List(I64),
    running : Bool,
    history : List(Str),
    notice : Str,
    hints : U64,
    difficulty : Str,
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

# --- constants -----------------------------------------------------------------

unit : I64
unit = 256

segment : I64
segment = 2048

wheelbase : I64
wheelbase = 512

wheel_radius : I64
wheel_radius = 96

head_margin : I64
head_margin = 32

gravity : I64
gravity = 2

substeps : U64
substeps = 4

max_speed : I64
max_speed = 48

thrust : I64
thrust = 3

lift : I64
lift = 3

lean_force : I64
lean_force = 2

time_limit : U64
time_limit = 6000

max_step : U64
max_step = 1000

view_cols : I64
view_cols = 48

view_rows : I64
view_rows = 14

riding : U64
riding = 0

crashed_state : U64
crashed_state = 1

finished_state : U64
finished_state = 2

timeout_state : U64
timeout_state = 3

help_line : Str
help_line = "gas (w), coast (x), brake (s), lean back (a) / forward (d) / center, step [n] (.), run/pause (p), restart (r), retry (t), next (n, after finishing), hint (?), course 1-3, reset"

## Course profiles: one height (in half cells) per control point, 8 cells apart.
profile : U64 -> List(I64)
profile = |course|
    if course == 2 {
        [8, 8, 8, 10, 12, 12, 9, 8, 8, 12, 14, 12, 8, 8, 11, 15, 15, 11, 8, 7, 9, 12, 10, 7, 8, 13, 16, 12, 8, 8, 8]
    } else if course == 3 {
        [8, 8, 8, 12, 8, 8, 13, 16, 13, 9, 8, 14, 18, 14, 8, 8, 16, 12, 16, 12, 8, 10, 15, 19, 15, 10, 8, 12, 8, 8, 8]
    } else {
        [8, 8, 8, 8, 9, 10, 9, 8, 8, 8, 10, 12, 10, 8, 8, 9, 11, 13, 13, 11, 9, 8, 8, 10, 8, 8, 8, 8, 8, 8, 8]
    }

## Control points that carry a checkpoint flag on each course.
checkpoints : U64 -> List(I64)
checkpoints = |course|
    if course == 2 {
        [9, 18]
    } else {
        [10, 20]
    }

course_name : U64 -> Str
course_name = |course| if course == 2 { "Quarry" } else if course == 3 { "Ridge" } else { "Meadow" }

## The course profile with the seed's small bumps on every inner control point.
heights_for : U64, U64 -> List(I64)
heights_for = |course, seed| {
    points = profile(course)
    n = List.len(points)
    built = List.fold(List.map_with_index(points, |h, i| { h: h, i: i }), { r: U64.bitwise_xor(seed, 11400714819323198485), out: [] }, |acc, entry| {
        r = Rng.step(acc.r)
        base = entry.h * 128
        inner = entry.i >= 3 and entry.i + 3 < n
        bump = if inner { ((r % 5).to_i64_wrap() - 2) * 16 } else { 0 }
        { r: r, out: List.append(acc.out, base + bump) }
    })
    built.out
}

finish_x : List(I64) -> I64
finish_x = |heights| (List.len(heights).to_i64_wrap() - 2) * segment

## A level bike with its rear wheel at x.
place : List(I64), I64 -> Bike
place = |heights, x| {
    rear = { x: x, y: ground(heights, x) + wheel_radius, vx: 0, vy: 0 }
    front = { x: x + wheelbase, y: ground(heights, x + wheelbase) + wheel_radius, vx: 0, vy: 0 }
    { rear: rear, front: front, rear_ground: Bool.True, front_ground: Bool.True, crashed: Bool.False }
}

start_trace : Bike -> List(I64)
start_trace = |bike| [middle_x(bike), middle_y(bike)]

new_run : Model -> Model
new_run = |model| {
    bike = place(model.heights, segment)
    { ..model, bike: bike, throttle: 0, lean: 0, state: riding, time: 0, checkpoint: 0, faults: 0, trace: start_trace(bike), hints: 0 }
}

course_model : U64, U64 -> Model
course_model = |seed, course| {
    heights = heights_for(course, seed)
    bike = place(heights, segment)
    {
        seed: seed,
        course: course,
        level: 1,
        heights: heights,
        bike: bike,
        throttle: 0,
        lean: 0,
        state: riding,
        time: 0,
        checkpoint: 0,
        faults: 0,
        trace: start_trace(bike),
        best_time: 0,
        best_faults: 0,
        best_trace: [],
        running: Bool.False,
        history: [],
        notice: "",
        hints: 0,
        difficulty: "normal",
        refused_caps: [],
    }
}

init : U64 -> Model
init = |seed| course_model(seed, 1)

# --- commands --------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    cap_res = OptionalCap.handle_cap_event(model.refused_caps, raw)
    if cap_res.handled {
        { ..model, refused_caps: cap_res.refused_caps, notice: cap_res.notice }
    } else {
        m_cap = { ..model, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(raw)
        if Str.starts_with(trimmed, "difficulty ") {
            raw_d = Str.drop_prefix(trimmed, "difficulty ")
            match Cohort.parse_difficulty(raw_d) {
                Ok(d) => { ..m_cap, difficulty: d, notice: "Difficulty: ${d}" }
                Err(_) => { ..m_cap, notice: "NOTICE: difficulty must be easy, normal, or hard." }
            }
        } else {
            command = parse_command(raw)
            next = { ..apply(m_cap, command), difficulty: m_cap.difficulty, refused_caps: m_cap.refused_caps }
            if { ..next, notice: m_cap.notice } == m_cap {
                # Nothing was consumed: say why, unless a stray host event arrived.
                # The notice is transient UI state, kept out of history, hash and
                # snapshot, so a rejected command leaves all three untouched.
                if Str.starts_with(trimmed, "{") {
                    m_cap
                } else {
                    { ..m_cap, notice: notice_for(m_cap, command) }
                }
            } else {
                cleared = { ..next, notice: if command == Hint { hint_text(m_cap) } else { "" } }
                match command {
                    Step(n) => { ..cleared, history: record_steps(m_cap.history, n) }
                    Tick => { ..cleared, history: record_steps(m_cap.history, 1) }
                    _ => { ..cleared, history: List.append(m_cap.history, canonical(command)) }
                }
            }
        }
    }
}

## Why a command changed nothing, in one line the rider can act on.
notice_for : Model, Command -> Str
notice_for = |model, command| match command {
    Invalid => "NOTICE: not a command (extra words are rejected too). Try gas, lean forward, step, restart, retry, next, hint, course 1-3 or reset."
    Next => "NOTICE: next unlocks only after finishing this course."
    Course(n) => "NOTICE: already on course ${n.to_str()} ${course_name(n)}; retry or reset reruns it."
    Throttle(_) => if model.state == riding { "NOTICE: throttle already ${throttle_word(model.throttle)}." } else { "NOTICE: controls are locked while ${state_word(model.state)}; restart or retry first." }
    Lean(_) => if model.state == riding { "NOTICE: already leaning ${lean_word(model.lean)}." } else { "NOTICE: controls are locked while ${state_word(model.state)}; restart or retry first." }
    Running(on) => if on { "NOTICE: already running." } else { "NOTICE: already paused; run resumes the clock." }
    Tick => "NOTICE: tick only advances a running ride; type run or step."
    Step(_) => "NOTICE: the run is ${state_word(model.state)}; restart, retry or next before stepping."
    Hint => if model.state != riding { "NOTICE: hints only help while riding; restart or retry first." } else { "NOTICE: hint budget spent (3 per run); restart keeps the count, retry refills it." }
    Reset => "NOTICE: already at a fresh start on this course and lap."
    Retry => "NOTICE: already at a fresh start; gas to ride."
    Restart => "NOTICE: already at a fresh start; gas to ride."
    ToggleRun => "NOTICE: nothing changed."
}

## One contextual tip. Hints are capped at three per run and cost score,
## so the warning line stays the free teacher and this is the paid shortcut.
hint_text : Model -> Str
hint_text = |model| {
    slope = model.bike.front.y - model.bike.rear.y
    flags = checkpoints(model.course)
    target = if model.checkpoint < List.len(flags) { (List.get(flags, model.checkpoint) ?? 1) * segment } else { finish_x(model.heights) }
    cells = clamp(target - middle_x(model.bike), 0, 1000000) / unit
    tip =
        if slope > 150 {
            "front is high: lean forward (d) or coast (x) before it loops out"
        } else if slope < -150 {
            "nose is dropping: lean back (a) to level the landing"
        } else if !(model.bike.rear_ground) and !(model.bike.front_ground) {
            "airborne: lean to land both wheels together, gas only drives the rear wheel on the ground"
        } else {
            "gas with lean forward on climbs, coast or brake (s) before drops, lean back on descents"
        }
    "HINT ${(model.hints + 1).to_str()}/3 (-150 score): ${tip}. Next flag ${cells.to_str()} cells ahead."
}

apply : Model, Command -> Model
apply = |model, command| match command {
    Reset => {
        # Reset reruns the same course and lap and keeps the best ghost;
        # it is recorded in history so snapshots replay to the same setup.
        fresh = course_model(model.seed, model.course)
        { ..fresh, level: model.level, best_time: model.best_time, best_faults: model.best_faults, best_trace: model.best_trace, running: model.running, history: model.history }
    }
    Step(n) => step_many(model, n)
    Tick => if model.running { step_many(model, 1) } else { model }
    Running(on) => { ..model, running: on }
    ToggleRun => { ..model, running: !model.running }
    Throttle(mode) => if model.state == riding { { ..model, throttle: mode } } else { model }
    Lean(way) => if model.state == riding { { ..model, lean: way } } else { model }
    Restart =>
        if model.state == riding or model.state == crashed_state {
            bike = place(model.heights, restart_x(model))
            { ..model, bike: bike, throttle: 0, lean: 0, state: riding, faults: model.faults + 1 }
        } else {
            # Finished or out of time there is no checkpoint to return to,
            # so restart is a clean rerun instead of a dead button.
            new_run(model)
        }
    Retry => new_run(model)
    Course(n) =>
        if n == model.course {
            model
        } else {
            fresh = course_model(model.seed, n)
            { ..fresh, level: model.level, running: model.running, history: model.history }
        }
    Next =>
        if model.state != finished_state {
            model
        } else if model.course < 3 {
            fresh = course_model(model.seed, model.course + 1)
            { ..fresh, level: model.level, running: model.running, history: model.history }
        } else {
            # Tour clear: lap up. The clock tightens and the score
            # multiplier rises; the ghost resets with the course, as the
            # stored best belongs to the Ridge run just finished.
            fresh = course_model(model.seed, 1)
            { ..fresh, level: model.level + 1, running: model.running, history: model.history }
        }
    Hint => if model.state == riding and model.hints < 3 { { ..model, hints: model.hints + 1 } } else { model }
    Invalid => model
}

## The rear wheel goes back to the last checkpoint passed, or to the start.
restart_x : Model -> I64
restart_x = |model| {
    flags = checkpoints(model.course)
    if model.checkpoint == 0 {
        segment
    } else {
        (List.get(flags, model.checkpoint - 1) ?? 1) * segment
    }
}

## Consecutive steps share one history entry, up to the time limit.
record_steps : List(Str), U64 -> List(Str)
record_steps = |history, n| {
    last = List.last(history) ?? ""
    previous = if Str.starts_with(last, "step ") { parse_u64(bytes_to_str(List.drop_first(Str.to_utf8(last), 5), "")) } else { 0 }
    if previous >= 1 and previous + n <= time_limit {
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
    Running(on) => if on { "run" } else { "pause" }
    Throttle(mode) => throttle_word(mode)
    Lean(way) => "lean ${lean_word(way)}"
    Restart => "restart"
    Retry => "retry"
    Course(n) => "course ${n.to_str()}"
    Next => "next"
    ToggleRun => "toggle"
    Hint => "hint"
    Invalid => ""
}

throttle_word : U64 -> Str
throttle_word = |mode| if mode == 1 { "gas" } else if mode == 2 { "brake" } else { "coast" }

lean_word : I64 -> Str
lean_word = |way| if way > 0 { "forward" } else if way < 0 { "back" } else { "center" }

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 400 {
        Invalid
    } else {
        lowered = lower_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(lowered, " "), |part| part != "")
        text = if Str.starts_with(lowered, "{") { lowered } else { Str.join_with(args, " ") }
        command = List.get(args, 0) ?? ""
        count = List.len(args)
        first = parse_u64(List.get(args, 1) ?? "")
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "reset" or text == "new game" {
            Reset
        } else if text == "step" or text == "." or text == "wait" {
            Step(1)
        } else if text == ">" {
            Step(10)
        } else if text == ">>" {
            Step(50)
        } else if command == "step" and count == 2 {
            if first >= 1 and first <= max_step { Step(first) } else { Invalid }
        } else if text == "tick" {
            Tick
        } else if text == "run" or text == "go" or text == "start" or text == "resume" {
            Running(Bool.True)
        } else if text == "pause" or text == "halt" {
            Running(Bool.False)
        } else if text == "toggle" or text == "p" or text == "space" {
            ToggleRun
        } else if text == "gas" or text == "w" or text == "up" or text == "throttle" or text == "accelerate" {
            Throttle(1)
        } else if text == "coast" or text == "x" or text == "neutral" {
            Throttle(0)
        } else if text == "brake" or text == "s" or text == "down" or text == "stop" {
            Throttle(2)
        } else if text == "lean back" or text == "a" or text == "q" or text == "left" or text == "lean left" or text == "back" {
            Lean(-1)
        } else if text == "lean forward" or text == "d" or text == "e" or text == "right" or text == "lean right" or text == "forward" {
            Lean(1)
        } else if text == "lean center" or text == "lean centre" or text == "center" or text == "centre" {
            Lean(0)
        } else if text == "restart" or text == "r" or text == "respawn" or text == "checkpoint" {
            Restart
        } else if text == "retry" or text == "t" or text == "again" or text == "rerun" {
            Retry
        } else if text == "next" or text == "n" or text == "continue" or text == "next course" {
            Next
        } else if text == "1" or text == "2" or text == "3" {
            Course(parse_u64(text))
        } else if text == "hint" or text == "?" {
            Hint
        } else if command == "course" and count == 2 {
            if first >= 1 and first <= 3 { Course(first) } else { Invalid }
        } else {
            Invalid
        }
    }
}

## A time.tick event advances a running ride.
event : Str -> Command
event = |raw| match RocJson.decode(raw) {
    Ok(doc) => if RocJson.get_string_or(doc, "cap", "") == "time.tick" { Tick } else { Invalid }
    Err(_) => Invalid
}

# --- the simulation ----------------------------------------------------------------

step_many : Model, U64 -> Model
step_many = |model, n| List.fold(List.repeat(0, n), model, |m, _zero| step_once(m))

step_once : Model -> Model
step_once = |model| {
    if model.state != riding {
        model
    } else {
        moved = List.fold(List.repeat(0, substeps), model.bike, |bike, _zero|
            if bike.crashed { bike } else { substep(bike, model.heights, model.throttle, model.lean) })
        time = model.time + 1
        mx = middle_x(moved)
        passed = List.count_if(checkpoints(model.course), |flag| mx >= flag * segment)
        checkpoint = if passed > model.checkpoint { passed } else { model.checkpoint }
        trace = if time % 4 == 0 { List.concat(model.trace, [mx, middle_y(moved)]) } else { model.trace }
        state =
            if moved.crashed {
                crashed_state
            } else if mx >= finish_x(model.heights) {
                finished_state
            } else if time >= time_limit_for(model.level) {
                timeout_state
            } else {
                riding
            }
        next = { ..model, bike: { ..moved, crashed: Bool.False }, time: time, checkpoint: checkpoint, trace: trace, state: state }
        if state == finished_state and better(next) {
            { ..next, best_time: time, best_faults: next.faults, best_trace: trace }
        } else {
            next
        }
    }
}

## A finished run beats the best when it is faster, or as fast with fewer faults.
better : Model -> Bool
better = |model| model.best_time == 0 or model.time < model.best_time or (model.time == model.best_time and model.faults < model.best_faults)

## One sub-step: gravity, controls, motion, the wheelbase, ground contact and
## the head check, in that order.
substep : Bike, List(I64), U64, I64 -> Bike
substep = |bike, heights, throttle, lean| {
    r0 = { ..bike.rear, vy: bike.rear.vy - gravity }
    f0 = { ..bike.front, vy: bike.front.vy - gravity }
    dx = f0.x - r0.x
    dy = f0.y - r0.y
    driving = bike.rear_ground and throttle == 1
    lx = (0 - dy * lift) / wheelbase
    ly = (dx * lift) / wheelbase
    r1 = if driving { { ..r0, vx: r0.vx + (dx * thrust) / wheelbase - lx, vy: r0.vy + (dy * thrust) / wheelbase - ly } } else { r0 }
    f1 = if driving { { ..f0, vx: f0.vx + lx, vy: f0.vy + ly } } else { f0 }
    braking = throttle == 2 and (bike.rear_ground or bike.front_ground)
    r2 = if braking { slow(r1) } else { r1 }
    f2 = if braking { slow(f1) } else { f1 }
    k = lean * lean_force
    px = (0 - dy * k) / wheelbase
    py = (dx * k) / wheelbase
    r3 = { ..r2, vx: r2.vx + px, vy: r2.vy + py }
    f3 = { ..f2, vx: f2.vx - px, vy: f2.vy - py }
    held = hold(move(r3), move(f3))
    walled = wall(held.rear, held.front)
    rear = contact(heights, walled.rear)
    front = contact(heights, walled.front)
    after = { rear: rear.wheel, front: front.wheel, rear_ground: rear.grounded, front_ground: front.grounded, crashed: Bool.False }
    top = head(after)
    { ..after, crashed: top.y < ground(heights, top.x) + head_margin }
}

slow : Wheel -> Wheel
slow = |w| { ..w, vx: w.vx - w.vx / 8, vy: w.vy - w.vy / 8 }

move : Wheel -> Wheel
move = |w| {
    vx = clamp(w.vx, 0 - max_speed, max_speed)
    vy = clamp(w.vy, 0 - max_speed, max_speed)
    { x: w.x + vx, y: w.y + vy, vx: vx, vy: vy }
}

## Pulls the wheels back to the wheelbase and cancels their relative speed
## along the frame.
hold : Wheel, Wheel -> { rear : Wheel, front : Wheel }
hold = |r, f| {
    dx = f.x - r.x
    dy = f.y - r.y
    dist = isqrt(dx * dx + dy * dy)
    if dist <= 0 {
        { rear: r, front: f }
    } else {
        diff = dist - wheelbase
        cx = (dx * diff) / (2 * dist)
        cy = (dy * diff) / (2 * dist)
        rel = ((f.vx - r.vx) * dx + (f.vy - r.vy) * dy) / dist
        ax = (dx * rel) / (2 * dist)
        ay = (dy * rel) / (2 * dist)
        {
            rear: { x: r.x + cx, y: r.y + cy, vx: r.vx + ax, vy: r.vy + ay },
            front: { x: f.x - cx, y: f.y - cy, vx: f.vx - ax, vy: f.vy - ay },
        }
    }
}

## The start of the course is a wall the bike cannot roll back through.
wall : Wheel, Wheel -> { rear : Wheel, front : Wheel }
wall = |r, f| {
    if r.x >= 0 {
        { rear: r, front: f }
    } else {
        shift = 0 - r.x
        {
            rear: { ..r, x: r.x + shift, vx: if r.vx < 0 { 0 } else { r.vx } },
            front: { ..f, x: f.x + shift, vx: if f.vx < 0 { 0 } else { f.vx } },
        }
    }
}

## A wheel below the ground is lifted onto it, loses the speed that pushes
## into the slope and a little rolling speed.
contact : List(I64), Wheel -> { wheel : Wheel, grounded : Bool }
contact = |heights, w| {
    g = ground(heights, w.x)
    if w.y >= g + wheel_radius {
        { wheel: w, grounded: Bool.False }
    } else {
        i = segment_at(heights, w.x)
        dh = (List.get(heights, i + 1) ?? 0) - (List.get(heights, i) ?? 0)
        length = isqrt(segment * segment + dh * dh)
        vn = (w.vx * (0 - dh) + w.vy * segment) / length
        vx = if vn < 0 { w.vx - ((0 - dh) * vn) / length } else { w.vx }
        vy = if vn < 0 { w.vy - (segment * vn) / length } else { w.vy }
        { wheel: { x: w.x, y: g + wheel_radius, vx: vx - vx / 64, vy: vy - vy / 64 }, grounded: Bool.True }
    }
}

## Ground height under x, linear between control points.
ground : List(I64), I64 -> I64
ground = |heights, x| {
    first = List.get(heights, 0) ?? 0
    last = List.last(heights) ?? 0
    n = List.len(heights)
    if x <= 0 {
        first
    } else {
        i = (x / segment).to_u64_wrap()
        if i + 1 >= n {
            last
        } else {
            a = List.get(heights, i) ?? 0
            b = List.get(heights, i + 1) ?? 0
            a + ((b - a) * (x - i.to_i64_wrap() * segment)) / segment
        }
    }
}

segment_at : List(I64), I64 -> U64
segment_at = |heights, x| {
    if x <= 0 {
        0
    } else {
        i = (x / segment).to_u64_wrap()
        top = List.len(heights) - 2
        if i > top { top } else { i }
    }
}

middle_x : Bike -> I64
middle_x = |bike| (bike.rear.x + bike.front.x) / 2

middle_y : Bike -> I64
middle_y = |bike| (bike.rear.y + bike.front.y) / 2

## The rider's head, three quarters of a wheelbase above the middle of the frame.
head : Bike -> { x : I64, y : I64 }
head = |bike| {
    dx = bike.front.x - bike.rear.x
    dy = bike.front.y - bike.rear.y
    { x: middle_x(bike) + ((0 - dy) * 3) / 4, y: middle_y(bike) + (dx * 3) / 4 }
}

## The best run's middle point at the current time, sampled every four ticks.
ghost : Model -> Try({ x : I64, y : I64 }, [None])
ghost = |model| {
    points = List.len(model.best_trace) / 2
    if points == 0 {
        Err(None)
    } else {
        k = model.time / 4
        index = if k >= points { points - 1 } else { k }
        Ok({ x: List.get(model.best_trace, 2 * index) ?? 0, y: List.get(model.best_trace, 2 * index + 1) ?? 0 })
    }
}

# --- views and records ---------------------------------------------------------------

state_word : U64 -> Str
state_word = |state|
    if state == crashed_state {
        "crashed"
    } else if state == finished_state {
        "finished"
    } else if state == timeout_state {
        "timeout"
    } else {
        "riding"
    }

seconds : U64 -> Str
seconds = |ticks| "${(ticks / 10).to_str()}.${(ticks % 10).to_str()}s"

## Tenths of a cell per second, from the mean horizontal speed of the wheels.
speed : Bike -> I64
speed = |bike| (abs_i64(bike.rear.vx + bike.front.vx) * 200) / 256

speed_text : Bike -> Str
speed_text = |bike| {
    s = speed(bike)
    "${(s / 10).to_str()}.${(s % 10).to_str()}"
}

floor_div : I64, I64 -> I64
floor_div = |a, b| if a >= 0 { a / b } else { 0 - ((0 - a + b - 1) / b) }

## The 48 by 14 window around the bike, top row first.
board_rows : Model -> List(Str)
board_rows = |model| {
    bike = model.bike
    left = floor_div(middle_x(bike), unit) - 16
    top = floor_div(middle_y(bike), unit) + 6
    blank = List.repeat(46, (view_cols * view_rows).to_u64_wrap())
    terrain = List.fold(List.map_with_index(blank, |_dot, i| i), blank, |acc, i| {
        col = (i % 48).to_i64_wrap()
        row = (i / 48).to_i64_wrap()
        cx = left + col
        cy = top - row
        centre = cx * unit + 128
        if cy * unit + 128 < ground(model.heights, centre) { set_byte(acc, i, 35) } else { acc }
    })
    flags = List.concat(List.map(checkpoints(model.course), |p| { x: p * segment, mark: 80 }), [{ x: finish_x(model.heights), mark: 70 }])
    flagged = List.fold(flags, terrain, |acc, flag| put(acc, left, top, flag.x, ground(model.heights, flag.x) + 128, flag.mark))
    ghosted = match ghost(model) {
        Ok(point) => put(flagged, left, top, point.x, point.y, 103)
        Err(_) => flagged
    }
    wheels = put(put(ghosted, left, top, bike.rear.x, bike.rear.y, 111), left, top, bike.front.x, bike.front.y, 111)
    top_point = head(bike)
    face = if model.state == crashed_state { 88 } else { 64 }
    rider = put(wheels, left, top, top_point.x, top_point.y, face)
    List.map_with_index(List.repeat(0, view_rows.to_u64_wrap()), |_zero, row| bytes_to_str(List.sublist(rider, { start: row * 48, len: 48 }), ""))
}

## Marks the cell holding a world point, when it is inside the window.
put : List(U8), I64, I64, I64, I64, U8 -> List(U8)
put = |bytes, left, top, x, y, mark| {
    col = floor_div(x, unit) - left
    row = top - floor_div(y, unit)
    if col >= 0 and col < view_cols and row >= 0 and row < view_rows {
        set_byte(bytes, (row * view_cols + col).to_u64_wrap(), mark)
    } else {
        bytes
    }
}

best_text : Model -> Str
best_text = |model| if model.best_time == 0 { "none" } else { "${seconds(model.best_time)} with ${model.best_faults.to_str()} faults" }

## Progress from the start line (not the course origin) to the finish flag.
progress : Model -> I64
progress = |model| {
    span = finish_x(model.heights) - segment
    done = clamp(middle_x(model.bike) - segment, 0, span)
    (done * 100) / span
}

distance_to_finish : Model -> I64
distance_to_finish = |model| clamp(finish_x(model.heights) - middle_x(model.bike), 0, 1000000) / unit

## Each lap after the first cuts a minute off the clock, down to half.
time_limit_for : U64 -> U64
time_limit_for = |level| {
    cut = (level - 1) * 600
    if cut >= time_limit / 2 { time_limit / 2 } else { time_limit - cut }
}

time_left : Model -> U64
time_left = |model| if model.time >= time_limit_for(model.level) { 0 } else { time_limit_for(model.level) - model.time }

## Par for the course, tightened a little each lap.
par_time : Model -> U64
par_time = |model| {
    base = if model.course == 2 { 480 } else if model.course == 3 { 510 } else { 450 }
    cut = (model.level - 1) * 30
    if base > 300 + cut { base - cut } else { 300 }
}

## Live score: progress and checkpoints earn, time and faults cost, and
## finishing pays a bonus for beating par. Lap 2 and beyond multiply it.
score : Model -> I64
score = |model| {
    base = progress(model) * 10 + model.checkpoint.to_i64_wrap() * 250 - model.faults.to_i64_wrap() * 100 - model.hints.to_i64_wrap() * 150 - (model.time / 5).to_i64_wrap()
    bonus =
        if model.state == finished_state {
            1000 + clamp(par_time(model).to_i64_wrap() - model.time.to_i64_wrap(), 0, par_time(model).to_i64_wrap()) * 2
        } else {
            0
        }
    total = (base + bonus) * model.level.to_i64_wrap()
    if total < 0 { 0 } else { Cohort.difficulty_score_bonus(total.to_u64_wrap(), model.difficulty).to_i64_wrap() }
}

grade : Model -> Str
grade = |model|
    if model.state != finished_state {
        "-"
    } else if model.faults == 0 and model.time + 90 <= par_time(model) {
        "Gold"
    } else if model.faults <= 2 and model.time <= par_time(model) {
        "Silver"
    } else {
        "Bronze"
    }

next_course : Model -> U64
next_course = |model| if model.course < 3 { model.course + 1 } else { 1 }

next_text : Model -> Str
next_text = |model|
    if model.course < 3 {
        "course ${(model.course + 1).to_str()} ${course_name(model.course + 1)}"
    } else {
        "lap ${(model.level + 1).to_str()} course 1 ${course_name(1)} (tighter clock, score x${(model.level + 1).to_str()})"
    }

## Cells ahead of (+) or behind (-) the ghost at the same elapsed time.
ghost_delta : Model -> I64
ghost_delta = |model| match ghost(model) {
    Ok(point) => (middle_x(model.bike) - point.x) / unit
    Err(_) => 0
}

ghost_text : Model -> Str
ghost_text = |model| match ghost(model) {
    Ok(_) => if ghost_delta(model) > 0 { "+${ghost_delta(model).to_str()} cells ahead" } else if ghost_delta(model) < 0 { "${ghost_delta(model).to_str()} cells behind" } else { "level" }
    Err(_) => "none yet"
}

## The one thing the rider most needs to hear right now.
warning : Model -> Str
warning = |model| {
    top = head(model.bike)
    clearance = top.y - ground(model.heights, top.x)
    slope = model.bike.front.y - model.bike.rear.y
    rise = ground(model.heights, middle_x(model.bike) + 1024) - ground(model.heights, middle_x(model.bike))
    if model.state == crashed_state {
        "Warning: crashed (-100 score). [restart] returns to checkpoint ${model.checkpoint.to_str()} for +1 fault; [retry] reruns clean."
    } else if model.state == finished_state {
        "Warning: course clear, ${grade(model)}. [next] goes to ${next_text(model)}; [retry] chases the ghost."
    } else if model.state == timeout_state {
        "Warning: out of time. [restart] or [retry] for a clean run, or pick another course."
    } else if clearance < 192 {
        "Warning: HEAD LOW - lean forward (d) or brake (s) now."
    } else if slope > 220 {
        "Warning: WHEELIE - lean forward (d) or coast (x) before it loops out."
    } else if slope < -220 {
        "Warning: NOSE DOWN - lean back (a)."
    } else if time_left(model) <= 300 {
        "Warning: TIME LOW - ${seconds(time_left(model))} left, ${distance_to_finish(model).to_str()} cells to the finish."
    } else if progress(model) >= 90 {
        "Warning: finish close - ${distance_to_finish(model).to_str()} cells, hold your line."
    } else if !(model.bike.rear_ground) and !(model.bike.front_ground) {
        "Warning: airborne - lean to land on both wheels."
    } else if rise > 160 {
        "Warning: steep climb ahead - keep the gas on and lean forward (d)."
    } else {
        "Warning: clear."
    }
}

## Declared actions for the default-controls deck: every bracketed label is
## a command the parser accepts exactly as written, for the current state.
buttons : Model -> Str
buttons = |model|
    if model.state == finished_state {
        "Buttons: [next] [retry] [course 1] [course 2] [course 3] [reset]"
    } else if model.state == crashed_state {
        "Buttons: [restart] [retry] [course 1] [course 2] [course 3] [reset]"
    } else if model.state == timeout_state {
        "Buttons: [retry] [restart] [course 1] [course 2] [course 3] [reset]"
    } else if model.running {
        "Buttons: [gas] [coast] [brake] [lean back] [lean center] [lean forward] [step] [pause] [hint] [restart] [retry] [course 1] [course 2] [course 3] [reset]"
    } else {
        "Buttons: [gas] [coast] [brake] [lean back] [lean center] [lean forward] [step] [run] [hint] [restart] [retry] [course 1] [course 2] [course 3] [reset]"
    }

view : Model -> Str
view = |model| {
    run = if model.running { "running" } else { "paused" }
    header = "STUNT BIKE TRIALS  seed=${model.seed.to_str()}  course ${model.course.to_str()} ${course_name(model.course)}  lap ${model.level.to_str()}  ${seconds(model.time)}  ${state_word(model.state)}  ${run}"
    status = "Score ${score(model).to_str()} · Speed ${speed_text(model.bike)} cells/s · Progress ${progress(model).to_str()}% (${distance_to_finish(model).to_str()} cells to finish) · Checkpoint ${model.checkpoint.to_str()}/${List.len(checkpoints(model.course)).to_str()} · Faults ${model.faults.to_str()} · Time left ${seconds(time_left(model))}"
    controls = "Throttle ${throttle_word(model.throttle)} · Lean ${lean_word(model.lean)} · Par ${seconds(par_time(model))} · Ghost ${ghost_text(model)} · Best ${best_text(model)}"
    controls_legend = "Controls: W gas, X coast, S brake, A/D lean, . step, P/space pause, H hint, R restart, N next"
    note =
        if model.state == crashed_state {
            "Crashed: restart from the last checkpoint, or retry the run."
        } else if model.state == finished_state {
            "Finished in ${seconds(model.time)} with ${model.faults.to_str()} faults - ${grade(model)}, score ${score(model).to_str()}. Next: ${next_text(model)}. Retry to beat the ghost."
        } else if model.state == timeout_state {
            "Out of time. Restart or retry the run."
        } else {
            help_line
        }
    goal = "GOAL: reach F on course ${model.course.to_str()} ${course_name(model.course)} lap ${model.level.to_str()} under par ${seconds(par_time(model))} (Gold: no faults, 9.0s under par), then [next]."
    danger = "DANGER: head touching ground crashes; restart adds a fault (-100 score); clock ${seconds(time_left(model))} left; hints ${model.hints.to_str()}/3 used, -150 score each."
    notice_line = if model.notice == "" { "" } else { "${model.notice}\n" }
    "${header}\n${Str.join_with(board_rows(model), "\n")}\n${status}\n${controls}\n${controls_legend}\n${goal}\n${danger}\n${warning(model)}\n${note}\n${notice_line}${buttons(model)}"
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## A running ride asks the host for a tick ten times a second.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.running and model.state == riding {
        ms = if model.difficulty == "hard" { "80" } else if model.difficulty == "easy" { "120" } else { "100" }
        "{\"v\":1,\"subscribe\":[\"time.tick:${ms}\"],\"requests\":[]}"
    } else {
        "{}"
    }

wheel_text : Wheel -> Str
wheel_text = |w| "${w.x.to_str()} ${w.y.to_str()} ${w.vx.to_str()} ${w.vy.to_str()}"

## A deterministic digest of the run and the best result.
hash : Model -> U64
hash = |model| {
    b = model.bike
    words = [
        model.course.to_i64_wrap(),
        model.time.to_i64_wrap(),
        b.rear.x,
        b.rear.y,
        b.rear.vx,
        b.rear.vy,
        b.front.x,
        b.front.y,
        b.front.vx,
        b.front.vy,
        model.state.to_i64_wrap(),
        model.checkpoint.to_i64_wrap(),
        model.faults.to_i64_wrap(),
        model.best_time.to_i64_wrap(),
    ]
    List.fold(words, Rng.step(U64.bitwise_xor(model.seed, 6364136223846793005)), |h, word| Rng.step(U64.bitwise_xor(h, word.to_u64_wrap())))
}

outcome : U64 -> Str
outcome = |state|
    if state == finished_state {
        "finished"
    } else if state == crashed_state {
        "crashed"
    } else if state == timeout_state {
        "timeout"
    } else {
        "in_progress"
    }

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), Cohort.cohort_for_difficulty(m.difficulty))

id_raw_records : Model -> Str
id_raw_records = |model| {
    top = head(model.bike)
    ghost_value = match ghost(model) {
        Ok(point) => RocJson.String("${point.x.to_str()} ${point.y.to_str()}")
        Err(_) => RocJson.Null
    }
    RocJson.encode_or(RocJson.Object([
        { key: "app_id", value: RocJson.String("stunt-bike-trials") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "course", value: RocJson.Number(model.course.to_str()) },
        { key: "state", value: RocJson.String(state_word(model.state)) },
        { key: "time", value: RocJson.Number(model.time.to_str()) },
        { key: "running", value: RocJson.Bool(model.running) },
        { key: "throttle", value: RocJson.String(throttle_word(model.throttle)) },
        { key: "lean", value: RocJson.String(lean_word(model.lean)) },
        { key: "checkpoint", value: RocJson.Number(model.checkpoint.to_str()) },
        { key: "faults", value: RocJson.Number(model.faults.to_str()) },
        { key: "progress", value: RocJson.Number(progress(model).to_str()) },
        { key: "rear", value: RocJson.String(wheel_text(model.bike.rear)) },
        { key: "front", value: RocJson.String(wheel_text(model.bike.front)) },
        { key: "head", value: RocJson.String("${top.x.to_str()} ${top.y.to_str()}") },
        { key: "best_time", value: RocJson.Number(model.best_time.to_str()) },
        { key: "best_faults", value: RocJson.Number(model.best_faults.to_str()) },
        { key: "ghost", value: ghost_value },
        { key: "board", value: RocJson.String(Str.join_with(board_rows(model), "")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "score", value: RocJson.Number(score(model).to_str()) },
        { key: "lap", value: RocJson.Number(model.level.to_str()) },
        { key: "grade", value: RocJson.String(grade(model)) },
        { key: "time_left", value: RocJson.Number(time_left(model).to_str()) },
        { key: "distance_to_finish", value: RocJson.Number(distance_to_finish(model).to_str()) },
        { key: "ghost_delta", value: RocJson.Number(ghost_delta(model).to_str()) },
        { key: "warning", value: RocJson.String(warning(model)) },
        { key: "buttons", value: RocJson.String(buttons(model)) },
        { key: "next_course", value: RocJson.Number(next_course(model).to_str()) },
        { key: "notice", value: RocJson.String(model.notice) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("stunt-bike-trials") },
            { key: "result_kind", value: RocJson.String("time_trial") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(outcome(model.state)) },
            { key: "summary", value: RocJson.String("course ${model.course.to_str()}, ${seconds(model.time)}, ${model.faults.to_str()} faults, best ${best_text(model)}") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command. The time and
## hash are stored too and must agree with a replay, which also rebuilds the
## ghost and the lap. Version 2 added next/toggle and version 3 adds
## hint/reset to the history vocabulary; version 1 and 2 snapshots still
## restore, since their histories only use commands that still parse and
## canonicalise the same way. Forged histories are bounded before replay.
snapshot_body : Model -> Str
snapshot_body = |model| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("3") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "time", value: RocJson.Number(model.time.to_str()) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
]), "{}")

restore_body : Str -> Model
restore_body = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "time", "hash"], |key| has_field(doc, key))
        numbers_valid = RocJson.has_number_u64(doc, "version") and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "time")
        history = RocJson.get_strings_or(doc, "history", [])
        version = RocJson.get_number_u64_or(doc, "version", 0)
        bounded = List.len(history) <= 20000 and List.all(history, |entry| Str.count_utf8_bytes(entry) <= 32)
        if !(fields_valid and numbers_valid and has_array_field(doc, "history") and bounded and (version == 1 or version == 2 or version == 3)) {
            init(0)
        } else {
            replay = List.fold(history, { model: init(RocJson.get_number_u64_or(doc, "seed", 0)), ok: Bool.True }, |acc, step| {
                next = update(acc.model, 0, step)
                { model: next, ok: acc.ok and next != acc.model }
            })
            rebuilt = replay.model
            valid = replay.ok and rebuilt.history == history and rebuilt.time == RocJson.get_number_u64_or(doc, "time", 0) and hash(rebuilt).to_str() == RocJson.get_string_or(doc, "hash", "")
            if valid { rebuilt } else { init(0) }
        }
    }
    Err(_) => init(0)
}

## The notice line rides along in the snapshot, so a world host that restores
## the snapshot publishes the same records (#32066). Older snapshots without
## it restore as before, and a refused one still restores the fresh game.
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
id_raw_snapshot = |model| HistorySave.with_note(snapshot_body(model), "notice", model.notice)

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| HistorySave.keep_note(text, "notice", restore_body(text), |m| m.notice, |m, note| { ..m, notice: note }, snapshot)


# --- small helpers -------------------------------------------------------------------

## Floor square root by Newton's method.
isqrt : I64 -> I64
isqrt = |n| if n <= 0 { 0 } else { newton(n, n) }

newton : I64, I64 -> I64
newton = |n, x| {
    y = (x + n / x) / 2
    if y >= x { x } else { newton(n, y) }
}

clamp : I64, I64, I64 -> I64
clamp = |v, lo, hi| if v < lo { lo } else if v > hi { hi } else { v }

abs_i64 : I64 -> I64
abs_i64 = |v| if v < 0 { 0 - v } else { v }

set_byte : List(U8), U64, U8 -> List(U8)
set_byte = |bytes, index, value| match List.set(bytes, index, value) {
    Ok(next) => next
    Err(_) => bytes
}

parse_u64 : Str -> U64
parse_u64 = |text| match U64.from_str(text) { Ok(n) => n Err(_) => 100000 }

bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) { Ok(text) => text Err(_) => fallback }
lower_ascii = |text| bytes_to_str(List.map(Str.to_utf8(text), |b| if b == 9 { 32 } else if b >= 65 and b <= 90 { b + 32 } else { b }), "")

has_field = |json, key| match RocJson.get(json, key) { Ok(_) => Bool.True Err(_) => Bool.False }
has_array_field = |json, key| match RocJson.as_array(RocJson.get_or_null(json, key)) { Ok(_) => Bool.True Err(_) => Bool.False }

# --- tests -------------------------------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, command| update(m, 0, command))

## A rider who holds the throttle open and leans into each slope.
smart_drive : Model, U64 -> Model
smart_drive = |start, limit| List.fold(List.repeat(0, limit), update(start, 0, "gas"), |m, _zero| {
    if m.state != riding {
        m
    } else {
        slope = m.bike.front.y - m.bike.rear.y
        word = if slope > 150 { "lean forward" } else if slope < -150 { "lean back" } else { "lean center" }
        update(update(m, 0, word), 0, "step")
    }
})

wheel_is : Wheel, I64, I64, I64, I64 -> Bool
wheel_is = |w, x, y, vx, vy| w.x == x and w.y == y and w.vx == vx and w.vy == vy

expect heights_for(1, 0) == [1024, 1024, 1024, 992, 1168, 1248, 1152, 992, 1024, 1024, 1264, 1552, 1280, 992, 1040, 1168, 1376, 1664, 1648, 1408, 1152, 1024, 1040, 1296, 1040, 1024, 1040, 1040, 1024, 1024, 1024]
expect (List.get(heights_for(3, 7), 23) ?? 0) == 2432 and (List.get(heights_for(3, 7), 3) ?? 0) == 1504
expect isqrt(4194304) == 2048 and isqrt(4194303) == 2047 and isqrt(0) == 0 and isqrt(1) == 1 and isqrt(2) == 1 and isqrt(99) == 9
expect floor_div(-1, 256) == -1 and floor_div(-256, 256) == -1 and floor_div(-257, 256) == -2 and floor_div(255, 256) == 0

expect {
    h = heights_for(1, 0)
    ground(h, 9216) == 1208 and ground(h, -5) == 1024 and ground(h, 999999) == 1024 and ground(h, 0) == 1024
}

expect {
    m = init(0)
    wheel_is(m.bike.rear, 2048, 1120, 0, 0) and wheel_is(m.bike.front, 2560, 1120, 0, 0) and m.state == riding and m.trace == [2304, 1120]
}

# Full throttle with no lean wheelies the bike over backwards.
expect {
    m = play(0, ["gas", "step 30"])
    m.state == crashed_state and m.time == 18 and wheel_is(m.bike.rear, 4487, 1121, 42, 0) and wheel_is(m.bike.front, 4124, 1483, 9, -32) and hash(m) == 5947481811851667841 and m.history == ["gas", "step 30"]
}

expect {
    m = update(play(0, ["gas", "step 30"]), 0, "restart")
    m.state == riding and m.faults == 1 and m.time == 18 and wheel_is(m.bike.rear, 2048, 1120, 0, 0) and m.throttle == 0
}

# Leaning forward keeps the front wheel down on the flat.
expect {
    m = play(0, ["gas", "lean forward", "step 40"])
    m.state == riding and m.time == 40 and wheel_is(m.bike.rear, 8817, 1288, 48, 0) and wheel_is(m.bike.front, 9328, 1308, 47, 0) and hash(m) == 17965054249334423908
}

expect {
    m = play(5, ["course 3", "gas", "lean forward", "step 300"])
    m.state == crashed_state and m.time == 183 and m.checkpoint == 1 and hash(m) == 10879943560489426467
}

# A careful rider finishes the Meadow and sets the ghost.
expect {
    m = smart_drive(init(0), 400)
    m.state == finished_state and m.time == 306 and m.checkpoint == 2 and m.best_time == 306 and List.len(m.best_trace) == 154 and List.len(m.history) == 44 and hash(m) == 6975899797975281224
}

expect {
    m = smart_drive(update(init(5), 0, "course 3"), 400)
    m.state == finished_state and m.time == 310 and m.checkpoint == 2 and hash(m) == 18329536870933045781
}

expect {
    again = update(smart_drive(init(0), 400), 0, "retry")
    point = ghost(again) ?? { x: 0, y: 0 }
    later = play_on(again, ["gas", "step 20"])
    later_point = ghost(later) ?? { x: 0, y: 0 }
    again.time == 0 and again.best_time == 306 and point.x == 2304 and point.y == 1120 and hash(again) == 11445987915278022462 and later_point.x == 4322 and later_point.y == 1223 and (List.get(board_rows(again), 6) ?? "") == "...............ogo....................##########"
}

expect board_rows(init(0)) == [
    "................................................",
    "................................................",
    "................................................",
    "................................................",
    "................................................",
    "................@...............................",
    "...............o.o....................##########",
    "################################################",
    "################################################",
    "################################################",
    "################################################",
    "################################################",
    "################################################",
    "################################################",
]

expect (List.get(board_rows(play(0, ["gas", "step 30"])), 7) ?? "") == "...............X.o.............#################"

# Snapshots replay to the same run, ghost included, and refuse tampering.
expect {
    m = update(smart_drive(init(0), 400), 0, "retry")
    restore(snapshot(m)) == m
}

expect {
    m = play(3, ["gas", "lean forward", "step 25", "lean center", "step 5"])
    text = snapshot(m)
    forged = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "time", value: RocJson.Number("31") },
        { key: "hash", value: RocJson.String(hash(m).to_str()) },
    ]), "{}")
    restore(text) == m and restore(forged) == init(0) and restore("nonsense") == init(0)
}

# Rejected commands consume nothing (time, history, hash, snapshot all
# unchanged) but now say so loudly instead of failing silently.
expect {
    m = init(4)
    List.all(["", "step 0", "step 1001", "course 4", "course 1", "lean sideways", "tick", "pause", "retry", "fly", "gas please", "next"], |bad| {
        after = update(m, 0, bad)
        after.time == m.time and after.history == m.history and hash(after) == hash(m) and snapshot_body(after) == snapshot_body(m) and Str.starts_with(after.notice, "NOTICE:")
    })
}

expect {
    crashed = play(0, ["gas", "step 30"])
    locked = update(crashed, 0, "lean back")
    locked.state == crashed_state and locked.history == crashed.history and Str.contains(locked.notice, "controls are locked") and Str.starts_with(update(crashed, 0, "step 5").notice, "NOTICE:") and Str.starts_with(update(crashed, 0, "brake").notice, "NOTICE:")
}

expect {
    m = play(0, ["run"])
    ticked = update(m, 0, "{\"cap\":\"time.tick\",\"now\":100,\"interval\":100}")
    Str.contains(wants(m), "time.tick:100") and ticked.time == 1 and ticked.history == ["run", "step 1"] and !Str.contains(wants(play(0, ["run", "gas", "step 30"])), "time.tick")
}

expect {
    m = play(0, ["course 2", "course 3", "brake"])
    m.course == 3 and m.throttle == 2 and m.history == ["course 2", "course 3", "brake"] and Str.contains(view(m), "course 3 Ridge")
}

expect Str.contains(view(play(0, ["gas", "step 30"])), "Crashed: restart from the last checkpoint")

play_on : Model, List(Str) -> Model
play_on = |start, commands| List.fold(commands, start, |m, command| update(m, 0, command))

# Key/word aliases land on the same canonical history as the long forms, so
# snapshots taken through either spelling replay identically.
expect {
    aliased = play(0, ["w", "d", ".", "x", "a", "s", "center"])
    aliased == play(0, ["gas", "lean forward", "step", "coast", "lean back", "brake", "lean center"]) and aliased.history == ["gas", "lean forward", "step 1", "coast", "lean back", "brake", "lean center"]
}

expect {
    m = play(0, ["p"])
    m.running and m.history == ["toggle"] and !(update(m, 0, "space").running) and Str.starts_with(update(init(0), 0, "next").notice, "NOTICE: next unlocks") and update(init(0), 0, "next").history == []
}

# The view declares its buttons, live score/progress and a warning line.
expect {
    v = view(init(0))
    score(init(0)) == 0 and progress(init(0)) == 0 and Str.contains(v, "Score 0") and Str.contains(v, "Progress 0%") and Str.contains(v, "Warning: clear.") and Str.contains(v, "Buttons: [gas] [coast] [brake] [lean back] [lean center] [lean forward] [step] [run] [hint] [restart] [retry] [course 1] [course 2] [course 3] [reset]") and Str.contains(v, "GOAL: reach F") and Str.contains(v, "DANGER: head touching ground") and Str.contains(records(init(0)), "\"score\"")
}

# Holding the gas with no lean warns about the wheelie well before the crash.
expect {
    m = play(0, ["gas", "step 10"])
    m.state == riding and score(m) == 18 and Str.contains(view(m), "Warning: WHEELIE")
}

# Restart is never a dead button: after a finish or a timeout it reruns clean.
# (Restart and retry differ only in the history word they record.)
expect {
    done = smart_drive(init(0), 400)
    again = update(done, 0, "restart")
    done.state == finished_state and again.time == 0 and again.state == riding and again.faults == 0 and again.history == List.append(done.history, "restart")
}

expect {
    out = play(0, ["step 1000", "step 1000", "step 1000", "step 1000", "step 1000", "step 1000"])
    out.state == timeout_state and update(out, 0, "restart").time == 0 and update(out, 0, "restart").state == riding and Str.contains(view(out), "Buttons: [retry] [restart]")
}

expect {
    low = play(0, ["step 1000", "step 1000", "step 1000", "step 1000", "step 1000", "step 700"])
    low.state == riding and time_left(low) == 300 and Str.contains(view(low), "Warning: TIME LOW")
}

# Route to completion: clear the whole tour, then lap 2 tightens the clock.
expect {
    lap1 = smart_drive(init(0), 400)
    quarry = update(lap1, 0, "next")
    done2 = smart_drive(quarry, 600)
    ridge = update(done2, 0, "n")
    done3 = smart_drive(ridge, 600)
    lap2 = update(done3, 0, "continue")
    lap1.state == finished_state and score(lap1) == 2727 and grade(lap1) == "Gold" and Str.contains(view(lap1), "Buttons: [next] [retry]") and Str.contains(view(lap1), "Next: course 2 Quarry") and quarry.course == 2 and quarry.level == 1 and quarry.time == 0 and done2.state == finished_state and ridge.course == 3 and done3.state == finished_state and lap2.course == 1 and lap2.level == 2 and time_limit_for(lap2.level) == 5400 and Str.contains(view(lap2), "lap 2") and restore(snapshot(lap2)) == lap2
}

# A version 1 snapshot (pre-next/toggle history) still restores exactly.
expect {
    m = play(3, ["gas", "lean forward", "step 25", "lean center", "step 5"])
    old = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number("3") },
        { key: "history", value: RocJson.from_strings(m.history) },
        { key: "time", value: RocJson.Number(m.time.to_str()) },
        { key: "hash", value: RocJson.String(hash(m).to_str()) },
    ]), "{}")
    restore(old) == m and restore(snapshot(m)) == m
}

# Case, tabs and extra spacing canonicalise; extra words are loud rejects.
expect {
    m = play(0, ["  GAS\t", "Lean   Forward", "STEP 1"])
    m.history == ["gas", "lean forward", "step 1"] and m.time == 1 and Str.starts_with(update(m, 0, "gas please").notice, "NOTICE:") and update(m, 0, "gas please").history == m.history
}

# Every declared button label, in every state, is a command that parses.
expect {
    labels = ["gas", "coast", "brake", "lean back", "lean center", "lean forward", "step", "run", "pause", "hint", "restart", "retry", "next", "course 1", "course 2", "course 3", "reset"]
    List.all(labels, |label| parse_command(label) != Invalid) and Str.contains(view(play(0, ["run"])), "[pause]") and !(Str.contains(view(play(0, ["run"])), "[run]"))
}

# Hints are capped at three per run, cost 150 score each, and replay.
expect {
    m = smart_drive(init(0), 300)
    hinted = play_on(m, ["hint", "hint", "hint"])
    fourth = update(hinted, 0, "hint")
    m.state == riding and hinted.hints == 3 and score(m) - score(hinted) == 450 and Str.starts_with(hinted.notice, "HINT 3/3") and fourth.hints == 3 and Str.contains(fourth.notice, "hint budget spent") and fourth.history == hinted.history and restore(snapshot(hinted)) == hinted
}

# Reset reruns the same course and lap and keeps the best ghost, and the
# recorded reset replays through a snapshot to the identical setup.
expect {
    done = smart_drive(update(init(0), 0, "course 2"), 600)
    again = update(done, 0, "reset")
    done.state == finished_state and again.course == 2 and again.level == done.level and again.time == 0 and again.state == riding and again.best_time == done.best_time and List.last(again.history) == Ok("reset") and restore(snapshot(again)) == again
}

# The seed really does move the terrain.
expect heights_for(1, 0) != heights_for(1, 1) and heights_for(2, 7) != heights_for(2, 8)

# Forged snapshots are bounded before replay and rejected, not trusted.
expect {
    huge = RocJson.encode_or(RocJson.Object([
        { key: "version", value: RocJson.Number("3") },
        { key: "seed", value: RocJson.Number("0") },
        { key: "history", value: RocJson.from_strings(List.repeat("step 1", 20001)) },
        { key: "time", value: RocJson.Number("0") },
        { key: "hash", value: RocJson.String("0") },
    ]), "{}")
    restore(huge) == init(0)
}

# Lose path to completion: crash, read the buttons, restart at a fault,
# crash again on full gas, then retry clean with the hint budget refilled.
expect {
    crashed = play(0, ["gas", "step 30", "hint"])
    back = update(crashed, 0, "restart")
    crashed_again = play_on(back, ["gas", "step 30"])
    clean = update(crashed_again, 0, "retry")
    crashed.state == crashed_state and Str.contains(crashed.notice, "hints only help while riding") and Str.contains(view(crashed), "Buttons: [restart] [retry]") and back.state == riding and back.faults == 1 and crashed_again.state == crashed_state and clean.state == riding and clean.time == 0 and clean.faults == 0 and clean.hints == 0
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    riding_m = update(init(0), 0, "run")
    refused = update(riding_m, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    Str.contains(wants(riding_m), "time.tick:100")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(refused.notice, "Step mode")
        and Str.contains(wants(granted), "time.tick:100")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields, tick cadence, and score scaling.
expect {
    m_norm = play_on(init(0), ["gas", "step 10"])
    m_hard = play_on(update(init(0), 0, "difficulty hard"), ["gas", "step 10"])
    m_easy = play_on(update(init(0), 0, "difficulty easy"), ["gas", "step 10"])
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and score(m_hard) > score(m_norm)
        and Str.contains(wants(update(m_hard, 0, "run")), "time.tick:80")
        and Str.contains(wants(update(m_easy, 0, "run")), "time.tick:120")
}

# Oracle (R4.18): Distinct motorbike trials physics — wheelie lift on gas + lean back vs lean forward stability.
expect {
    back_lean = play_on(init(0), ["gas", "lean back", "step 8"])
    fwd_lean = play_on(init(0), ["gas", "lean forward", "step 8"])
    back_pitch = back_lean.bike.front.y - back_lean.bike.rear.y
    fwd_pitch = fwd_lean.bike.front.y - fwd_lean.bike.rear.y
    back_pitch > fwd_pitch and back_lean.bike.rear.x > init(0).bike.rear.x
}

# Oracle (Cohort additive snapshot): snapshot/restore preserves non-normal difficulty while keeping normal snapshots byte-identical.
expect {
    base = init(0)
    hard_m = update(base, 1, "difficulty hard")
    restored_hard = restore(snapshot(hard_m))
    restored_norm = restore(snapshot(base))
    hard_m.difficulty == "hard"
        and restored_hard.difficulty == "hard"
        and restored_norm.difficulty == "normal"
        and snapshot(base) == id_raw_snapshot(base)
}
