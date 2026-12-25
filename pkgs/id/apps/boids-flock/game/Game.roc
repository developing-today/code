import lib.RocJson
import lib.Pointer
import rng.Rng

# Boids Flock: an emergent flocking sandbox. Every boid steers by separation,
# alignment and cohesion with the flock mates it can see, and also flees an
# optional predator, swerves around obstacle circles and drifts to a goal
# point. All motion is integer fixed point (256 sub-units per cell) on a
# 48 by 24 torus, and boids update together from the previous tick, so the
# seed and the command list fix every later state. Challenge: gather the
# flock to reach the score target (live cohesion plus 5 points per tick);
# winning unlocks `next`, a fresh flock from seed+level at a higher target.

Boid : { x : I64, y : I64, vx : I64, vy : I64 }

Obstacle : { x : I64, y : I64, r : I64 }

Command : [
    Reset,
    Step(U64),
    Tick,
    Running(Bool),
    Weight(U64, I64),
    Boids(U64),
    Predator(Bool),
    AddObstacle(Obstacle),
    ClearObstacles,
    Goal(I64, I64),
    GoalOff,
    Next,
    PredatorToggle,
    Invalid,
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

help_line : Str
help_line = "step [n], run, pause, sep|align|cohere 0-10, boids 2-40, predator on|off, obstacle X Y R, clear obstacles, goal X Y, goal off, reset, next (after WIN)"

init : U64 -> Model
init = |seed| {
    seed: seed,
    boids: make_flock(seed, default_count),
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
update = |model, _player, raw| {
    command = parse_command(raw)
    next = match command {
        Reset => init(model.seed)
        Step(n) => step_many(model, n)
        Tick => if model.running { step_many(model, 1) } else { model }
        Running(on) => { ..model, running: on }
        Weight(which, value) =>
            if which == 0 { { ..model, sep: value } } else if which == 1 { { ..model, ali: value } } else { { ..model, coh: value } }
        Boids(n) => { ..model, boids: make_flock(model.seed + model.level, n) }
        Predator(on) => { ..model, predator: on }
        AddObstacle(obstacle) =>
            if List.len(model.obstacles) >= max_obstacles or List.contains(model.obstacles, obstacle) {
                model
            } else {
                { ..model, obstacles: List.append(model.obstacles, obstacle) }
            }
        ClearObstacles => { ..model, obstacles: [] }
        Goal(x, y) => { ..model, goal_on: Bool.True, gx: x, gy: y }
        GoalOff => { ..model, goal_on: Bool.False, gx: 0, gy: 0 }
        Next =>
            if won(model) {
                { ..init(model.seed + model.level + 1), seed: model.seed, level: model.level + 1, history: List.append(model.history, "next") }
            } else {
                model
            }
        PredatorToggle => { ..model, predator: !model.predator }
        Invalid => model
    }
    if next == model {
        model
    } else {
        match command {
            Reset => next
            Next => next
            Step(n) => { ..next, history: record_steps(model.history, n) }
            Tick => { ..next, history: record_steps(model.history, 1) }
            PredatorToggle => {
                word = if next.predator { "predator on" } else { "predator off" }
                { ..next, history: List.append(model.history, word) }
            }
            _ => { ..next, history: List.append(model.history, canonical(command)) }
        }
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
    Running(on) => if on { "run" } else { "pause" }
    Weight(which, value) => "${weight_word(which)} ${value.to_str()}"
    Boids(n) => "boids ${n.to_str()}"
    Predator(on) => if on { "predator on" } else { "predator off" }
    AddObstacle(o) => "obstacle ${o.x.to_str()} ${o.y.to_str()} ${o.r.to_str()}"
    ClearObstacles => "clear obstacles"
    Goal(x, y) => "goal ${x.to_str()} ${y.to_str()}"
    GoalOff => "goal off"
    Next => "next"
    PredatorToggle => "predator"
    Invalid => ""
}

weight_word : U64 -> Str
weight_word = |which| if which == 0 { "sep" } else if which == 1 { "align" } else { "cohere" }

parse_command : Str -> Command
parse_command = |raw| {
    if Str.count_utf8_bytes(raw) > 400 {
        Invalid
    } else {
        text = lower_ascii(Str.trim(raw))
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        head = List.get(args, 0) ?? ""
        count = List.len(args)
        first = parse_u64(List.get(args, 1) ?? "")
        second = parse_u64(List.get(args, 2) ?? "")
        third = parse_u64(List.get(args, 3) ?? "")
        if Str.starts_with(text, "{") {
            event(raw)
        } else if text == "reset" or text == "[reset]" {
            Reset
        } else if text == "next" or text == "[next]" {
            Next
        } else if text == "predator" or text == "[predator]" {
            PredatorToggle
        } else if text == "step" or text == "[step]" {
            Step(1)
        } else if head == "step" and count == 2 {
            if first >= 1 and first <= max_step { Step(first) } else { Invalid }
        } else if text == "tick" {
            Tick
        } else if text == "run" or text == "[run]" or text == "play" {
            Running(Bool.True)
        } else if text == "pause" or text == "[pause]" or text == "stop" {
            Running(Bool.False)
        } else if count == 2 and (head == "sep" or head == "align" or head == "cohere") {
            which = if head == "sep" { 0 } else if head == "align" { 1 } else { 2 }
            if first <= 10 { Weight(which, first.to_i64_wrap()) } else { Invalid }
        } else if head == "boids" and count == 2 {
            if first >= 2 and first <= 40 { Boids(first) } else { Invalid }
        } else if text == "predator on" {
            Predator(Bool.True)
        } else if text == "predator off" {
            Predator(Bool.False)
        } else if head == "obstacle" and count == 4 {
            if first < 48 and second < 24 and third >= 1 and third <= 6 {
                AddObstacle({ x: first.to_i64_wrap(), y: second.to_i64_wrap(), r: third.to_i64_wrap() })
            } else {
                Invalid
            }
        } else if text == "clear obstacles" {
            ClearObstacles
        } else if text == "goal off" {
            GoalOff
        } else if head == "goal" and count == 3 {
            if first < 48 and second < 24 { Goal(first.to_i64_wrap(), second.to_i64_wrap()) } else { Invalid }
        } else {
            Invalid
        }
    }
}

## A time.tick event steps a running flock; a primary click sets the goal.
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
            if valid and x < 48 and y < 24 { Goal(x.to_i64_wrap(), y.to_i64_wrap()) } else { Invalid }
        }
    Err(_) => Invalid
}

# --- the simulation -----------------------------------------------------------

step_many : Model, U64 -> Model
step_many = |model, n| List.fold(List.repeat(0, n), model, |m, _zero| step_once(m))

step_once : Model -> Model
step_once = |model| {
    old = model.boids
    moved = List.map_with_index(old, |boid, i| steer(model, old, boid, i))
    chased = chase(model, old)
    { ..model, boids: moved, px: chased.x, py: chased.y, tick: model.tick + 1 }
}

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

neighbour_total : Model -> I64
neighbour_total = |model| List.fold(model.boids, 0, |total, boid|
    total + List.count_if(model.boids, |other| {
        dx = delta(other.x - boid.x, world_w)
        dy = delta(other.y - boid.y, world_h)
        d2 = dx * dx + dy * dy
        d2 > 0 and d2 < view_range2
    }).to_i64_wrap())

## Mean neighbours in sight per boid, in hundredths.
cohesion_score : Model -> I64
cohesion_score = |model| {
    n = List.len(model.boids).to_i64_wrap()
    if n == 0 { 0 } else { (neighbour_total(model) * 100) / n }
}

## Challenge score: live cohesion (mean neighbours in sight, in hundredths)
## plus 5 points per tick flown, so gathering the flock wins faster while
## any flock that keeps flying eventually reaches the target. Derived from
## existing fields only, so the snapshot format is unchanged.
score : Model -> I64
score = |model| cohesion_score(model) + model.tick.to_i64_wrap() * 5

## The target rises by 250 each level; `next` after a win starts level + 1.
score_target : Model -> I64
score_target = |model| 1000 + model.level.to_i64_wrap() * 250

won : Model -> Bool
won = |model| score(model) >= score_target(model)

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
    extras = "Predator ${on_off(model.predator)} · Goal ${goal_text(model)} · Obstacles ${List.len(model.obstacles).to_str()}"
    neighbours = cohesion_score(model)
    metrics = "Neighbours ${(neighbours / 100).to_str()}.${pad2(neighbours % 100)} · Speed ${mean_speed(model).to_str()}"
    challenge = "Level ${(model.level + 1).to_str()} · Score ${score(model).to_str()} / ${score_target(model).to_str()} - gather the flock (cohesion + 5/tick) to WIN, then next"
    banner = if won(model) { "\nWIN! Target reached - [Next] for a fresh flock at a higher target" } else { "" }
    warning = if !won(model) and predator_close(model) {
        "\nWarning: predator close to the flock!"
    } else if !won(model) and neighbours < 150 {
        "\nWarning: cohesion low - the flock is scattered"
    } else {
        ""
    }
    buttons = "[Run] [Pause] [Step] [Predator] [Reset] [Next]"
    "${header}\n${Str.join_with(board_rows(model), "\n")}\n${weights}\n${extras}\n${metrics}\n${challenge}${banner}${warning}\n${buttons}\n${help_line}"
}

pad2 : I64 -> Str
pad2 = |n| if n < 10 { "0${n.to_str()}" } else { n.to_str() }

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## A running flock asks the host for a tick ten times a second.
wants : Model -> Str
wants = |model|
    if model.running {
        "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    }

records : Model -> Str
records = |model| {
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
        { key: "mean_speed", value: RocJson.Number(mean_speed(model).to_str()) },
        { key: "flock", value: RocJson.Array(List.map(model.boids, |b| RocJson.String("${b.x.to_str()} ${b.y.to_str()} ${b.vx.to_str()} ${b.vy.to_str()}"))) },
        { key: "board", value: RocJson.String(Str.join_with(board_rows(model), "")) },
        { key: "hash", value: RocJson.String(hash(model).to_str()) },
        { key: "moves", value: RocJson.Number(List.len(model.history).to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("boids-flock") },
            { key: "result_kind", value: RocJson.String("sandbox") },
            { key: "players", value: RocJson.Array([RocJson.String("player")]) },
            { key: "outcome", value: RocJson.String(if won(model) { "won" } else { "in_progress" }) },
            { key: "summary", value: RocJson.String("tick ${model.tick.to_str()}, ${List.len(model.boids).to_str()} boids") },
        ]) },
    ]), "{}")
}

## Canonical complete state: the seed and every accepted command. The tick and
## hash are stored too and must agree with a replay of the commands.
snapshot : Model -> Str
snapshot = |model| RocJson.encode_or(RocJson.Object([
    { key: "version", value: RocJson.Number("1") },
    { key: "seed", value: RocJson.Number(model.seed.to_str()) },
    { key: "history", value: RocJson.from_strings(model.history) },
    { key: "tick", value: RocJson.Number(model.tick.to_str()) },
    { key: "hash", value: RocJson.String(hash(model).to_str()) },
]), "{}")

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        fields_valid = List.all(["version", "seed", "history", "tick", "hash"], |key| has_field(doc, key))
        numbers_valid = RocJson.has_number_u64(doc, "version") and RocJson.has_number_u64(doc, "seed") and RocJson.has_number_u64(doc, "tick")
        history = RocJson.get_strings_or(doc, "history", [])
        replay = List.fold(history, { model: init(RocJson.get_number_u64_or(doc, "seed", 0)), ok: Bool.True }, |acc, step| {
            next = update(acc.model, 0, step)
            { model: next, ok: acc.ok and next != acc.model }
        })
        rebuilt = replay.model
        valid = fields_valid and numbers_valid and has_array_field(doc, "history") and RocJson.get_number_u64_or(doc, "version", 0) == 1 and replay.ok and rebuilt.history == history and rebuilt.tick == RocJson.get_number_u64_or(doc, "tick", 0) and hash(rebuilt).to_str() == RocJson.get_string_or(doc, "hash", "")
        if valid { rebuilt } else { init(0) }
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

play : U64, List(Str) -> Model
play = |seed, commands| List.fold(commands, init(seed), |m, cmd| update(m, 0, cmd))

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

# Illegal input never changes state.
expect {
    base = play(6, ["obstacle 3 3 2", "goal 4 4"])
    List.all([
        "", "nonsense", "step 0", "step 10001", "step two", "sep 11", "align -1", "boids 1", "boids 41",
        "obstacle 48 0 2", "obstacle 0 24 2", "obstacle 1 1 0", "obstacle 1 1 7", "obstacle 3 3 2", "goal 48 0", "goal 4 4",
        "predator off", "pause", "tick", "clear", "sep 6", "{\"type\":\"pointer\",\"event\":\"release\",\"button\":\"primary\",\"is_click\":false,\"x\":3,\"y\":2}",
    ], |cmd| update(base, 0, cmd) == base)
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
expect update(play(3, script), 0, "reset") == init(3)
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
        update(base, 0, "[Run]") == running,
        update(base, 0, "play") == running,
        update(running, 0, "[Pause]") == update(running, 0, "pause"),
        update(running, 0, "stop") == update(running, 0, "pause"),
        update(base, 0, "[Step]") == update(base, 0, "step"),
        update(base, 0, "[Predator]") == update(base, 0, "predator on"),
        update(base, 0, "predator") == update(base, 0, "predator on"),
        update(update(base, 0, "predator"), 0, "[Predator]") == update(update(base, 0, "predator on"), 0, "predator off"),
        update(stepped, 0, "[Reset]") == update(stepped, 0, "reset"),
        Str.contains(view(base), "[Run] [Pause] [Step] [Predator] [Reset]"),
    ], |ok| ok)
}
expect {
    fresh = init(0)
    done = play(0, ["step 200"])
    List.all([
        !won(fresh),
        won(done),
        score(done) >= score_target(done),
        Str.contains(view(fresh), "Score "),
        Str.contains(view(fresh), "/ 1000"),
        Str.contains(view(done), "WIN!"),
        update(fresh, 0, "next") == fresh,
    ], |ok| ok)
}
expect {
    done = play(0, ["step 200"])
    fresh = update(done, 0, "next")
    List.all([
        fresh.level == 1,
        fresh.seed == 0,
        fresh.tick == 0,
        score_target(fresh) == 1250,
        fresh.history == ["step 200", "next"],
        fresh.boids == init(1).boids,
        update(done, 0, "[Next]") == fresh,
        restore(snapshot(fresh)) == fresh,
    ], |ok| ok)
}
expect {
    first = List.first(init(0).boids) ?? { x: 0, y: 0, vx: 0, vy: 0 }
    hunted = { ..init(0), predator: Bool.True, px: first.x, py: first.y }
    scattered = { ..init(0), boids: [{ x: 0, y: 0, vx: 48, vy: 0 }, { x: 6144, y: 3072, vx: 48, vy: 0 }] }
    Str.contains(view(hunted), "Warning: predator close") and Str.contains(view(scattered), "Warning: cohesion low")
}
