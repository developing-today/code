# Elevator Dispatch: tune the policy that sends cars to hall calls.
#
# A seeded office tower gets a day of riders. Each rider appears on a floor
# at a fixed tick wanting another floor, and the dispatcher gives the rider
# to one car the moment the call appears. The car that wins is the one with
# the lowest cost:
#
#     distance weight x floors away
#   + load weight     x riders already given to the car
#   + reverse penalty if the car is heading away from the call
#
# A car stops at a floor when someone gets off there or one of its riders
# is waiting there (up to 8 aboard), keeps its direction while it has stops
# ahead, and otherwise turns round. An idle car stays put or heads to the
# parking floor. One tick moves a car one floor or opens its doors.
#
# The baseline policy is plain nearest car: distance weight 1, nothing else,
# idle cars stay. The day and the baseline's total wait are fixed by the
# seed, so the same policy always gives the same result. Beat the baseline's
# total wait to win.
#
# Easy is 8 floors, 2 cars and 20 riders, Normal 10 floors, 3 cars and 36
# riders, and Hard 12 floors, 3 cars and 54 riders.
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList

Policy : { wd : U64, wl : U64, wr : U64, park : U64 }
Rider : { arrive : U64, origin : U64, dest : U64, car : U64, board : U64, left_at : U64 }
Car : { floor : U64, dir : U64 }
Model : {
    seed : U64, difficulty : U64, policy : Policy, cursor : U64,
    riders : List(Rider), cars : List(Car), clock : U64, baseline : U64, phase : Str, path : Str,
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
max_path = 600

## A day that has not cleared by this tick ends where it stands.
tick_cap : U64
tick_cap = 600

seed_count : U64
seed_count = 90

capacity : U64
capacity = 8

## ---- the tower -----------------------------------------------------------------

floors : U64 -> U64
floors = |difficulty| if difficulty == 1 { 8 } else if difficulty == 2 { 10 } else { 12 }

car_count : U64 -> U64
car_count = |difficulty| if difficulty == 1 { 2 } else { 3 }

rider_count : U64 -> U64
rider_count = |difficulty| if difficulty == 1 { 20 } else if difficulty == 2 { 36 } else { 54 }

## Ticks the calls are spread over.
span_of : U64 -> U64
span_of = |difficulty| if difficulty == 1 { 60 } else if difficulty == 2 { 90 } else { 100 }

## Half the riders come up from the lobby, three in ten go down to it, and the
## rest travel between upper floors.
Making : { rng : U64, clock : U64, riders : List(Rider) }

make_riders : U64, Making -> Making
make_riders = |difficulty, mk|
    if List.len(mk.riders) >= rider_count(difficulty) {
        mk
    } else {
        top = floors(difficulty) - 1
        gap = Rng.park_miller_sample(mk.rng, 2 * span_of(difficulty) / rider_count(difficulty) + 1)
        kind = Rng.park_miller_sample(gap.rng, 10)
        a = Rng.park_miller_sample(kind.rng, top)
        trip =
            if kind.index < 5 {
                { rng: a.rng, origin: 0, dest: a.index + 1 }
            } else if kind.index < 8 {
                { rng: a.rng, origin: a.index + 1, dest: 0 }
            } else {
                b = Rng.park_miller_sample(a.rng, top - 1)
                dest = if b.index + 1 >= a.index + 1 { b.index + 2 } else { b.index + 1 }
                { rng: b.rng, origin: a.index + 1, dest }
            }
        arrive = mk.clock + gap.index
        rider = { arrive, origin: trip.origin, dest: trip.dest, car: missing, board: missing, left_at: missing }
        make_riders(difficulty, { rng: trip.rng, clock: arrive, riders: List.append(mk.riders, rider) })
    }

day : U64, U64 -> List(Rider)
day = |seed, difficulty| make_riders(difficulty, { rng: seed + 1, clock: 0, riders: [] }).riders

baseline_policy : Policy
baseline_policy = { wd: 1, wl: 0, wr: 0, park: 0 }

## ---- the simulation ------------------------------------------------------------

distance : U64, U64 -> U64
distance = |a, b| if a > b { a - b } else { b - a }

riding : Rider -> Bool
riding = |r| r.board != missing and r.left_at == missing

load_of : List(Rider), U64 -> U64
load_of = |riders, c| List.count_if(riders, |r| r.car == c and r.left_at == missing)

cost : Policy, List(Car), List(Rider), U64, Rider -> U64
cost = |policy, cars, riders, c, r| {
    car = List.get(cars, c) ?? { floor: 0, dir: 0 }
    away = (car.dir == 1 and r.origin < car.floor) or (car.dir == 2 and r.origin > car.floor)
    policy.wd * distance(car.floor, r.origin) + policy.wl * load_of(riders, c) + (if away { policy.wr } else { 0 })
}

Pick : { car : U64, cost : U64 }

## New calls go to the cheapest car, the lowest letter on a tie.
assign : Policy, List(Car), List(Rider), U64 -> List(Rider)
assign = |policy, cars, riders, clock|
    List.fold(RocList.indices(List.len(riders)), riders, |acc, i| {
        r = List.get(acc, i) ?? { arrive: 0, origin: 0, dest: 0, car: 0, board: 0, left_at: 0 }
        if r.arrive != clock {
            acc
        } else {
            best = List.fold(RocList.indices(List.len(cars)), { car: missing, cost: 0 }, |pick, c| {
                here = cost(policy, cars, acc, c, r)
                if pick.car == missing or here < pick.cost { { car: c, cost: here } } else { pick }
            })
            List.set(acc, i, { ..r, car: best.car }) ?? acc
        }
    })

Turn : { riders : List(Rider), car : Car }

Swap : { riders : List(Rider), taken : U64 }

drive : Policy, U64, U64, List(Rider), U64, Car -> Turn
drive = |policy, clock, c, riders, f_room, car| {
    f = car.floor
    aboard = List.keep_if(riders, |r| r.car == c and riding(r))
    waiting = List.keep_if(riders, |r| r.car == c and r.arrive <= clock and r.board == missing)
    leaving = List.count_if(aboard, |r| r.dest == f)
    boarding = List.count_if(waiting, |r| r.origin == f)
    room = capacity + leaving - List.len(aboard)
    if leaving > 0 or (boarding > 0 and room > 0) {
        swapped = List.fold(riders, { riders: [], taken: 0 }, |acc, r|
            if r.car == c and riding(r) and r.dest == f {
                { ..acc, riders: List.append(acc.riders, { ..r, left_at: clock }) }
            } else if r.car == c and r.arrive <= clock and r.board == missing and r.origin == f and acc.taken < room {
                { riders: List.append(acc.riders, { ..r, board: clock }), taken: acc.taken + 1 }
            } else {
                { ..acc, riders: List.append(acc.riders, r) }
            })
        { riders: swapped.riders, car }
    } else {
        stops = List.keep_if(List.concat(List.map(aboard, |r| r.dest), List.map(waiting, |r| r.origin)), |s| s != f)
        if List.is_empty(stops) {
            park = policy.park
            if park == 0 or park - 1 == f or park > f_room {
                { riders, car: { ..car, dir: 0 } }
            } else if park - 1 > f {
                { riders, car: { floor: f + 1, dir: 1 } }
            } else {
                { riders, car: { floor: f - 1, dir: 2 } }
            }
        } else {
            up = List.any(stops, |s| s > f)
            down = List.any(stops, |s| s < f)
            dir = if car.dir == 1 and up { 1 } else if car.dir == 2 and down { 2 } else if up { 1 } else { 2 }
            { riders, car: { floor: if dir == 1 { f + 1 } else { f - 1 }, dir } }
        }
    }
}

Sim : { riders : List(Rider), cars : List(Car), clock : U64 }

advance : Policy, U64, Sim -> Sim
advance = |policy, difficulty, s| {
    given = assign(policy, s.cars, s.riders, s.clock)
    moved = List.fold(RocList.indices(List.len(s.cars)), { riders: given, cars: s.cars }, |acc, c| {
        car = List.get(acc.cars, c) ?? { floor: 0, dir: 0 }
        turn = drive(policy, s.clock, c, acc.riders, floors(difficulty), car)
        { riders: turn.riders, cars: List.set(acc.cars, c, turn.car) ?? acc.cars }
    })
    { riders: moved.riders, cars: moved.cars, clock: s.clock + 1 }
}

finished : Sim -> Bool
finished = |s| s.clock >= tick_cap or List.all(s.riders, |r| r.left_at != missing)

run_out : Policy, U64, Sim -> Sim
run_out = |policy, difficulty, s| if finished(s) { s } else { run_out(policy, difficulty, advance(policy, difficulty, s)) }

wait_of : Rider, U64 -> U64
wait_of = |r, clock|
    if r.arrive > clock { 0 }
    else if r.board == missing { clock - r.arrive }
    else { r.board - r.arrive }

total_wait : List(Rider), U64 -> U64
total_wait = |riders, clock| List.fold(riders, 0, |sum, r| sum + wait_of(r, clock))

longest_wait : List(Rider), U64 -> U64
longest_wait = |riders, clock| List.fold(riders, 0, |most, r| if wait_of(r, clock) > most { wait_of(r, clock) } else { most })

fresh_sim : U64, U64 -> Sim
fresh_sim = |seed, difficulty| { riders: day(seed, difficulty), cars: List.repeat({ floor: 0, dir: 0 }, car_count(difficulty)), clock: 0 }

baseline_wait : U64, U64 -> U64
baseline_wait = |seed, difficulty| {
    s = run_out(baseline_policy, difficulty, fresh_sim(seed, difficulty))
    total_wait(s.riders, s.clock)
}

## ---- the game ------------------------------------------------------------------

start : U64, U64 -> Model
start = |seed, difficulty| {
    s = seed % seed_count
    sim = fresh_sim(s, difficulty)
    {
        seed: s, difficulty, policy: baseline_policy, cursor: 0, riders: sim.riders, cars: sim.cars, clock: 0,
        baseline: baseline_wait(s, difficulty), phase: "in_progress", path: "",
    }
}

init : U64 -> Model
init = |seed| start(seed, 2)

level : Model -> Str
level = |m| Record.level_name(m.difficulty)

as_sim : Model -> Sim
as_sim = |m| { riders: m.riders, cars: m.cars, clock: m.clock }

## Rewind the day for another try with the same policy.
rewind : Model -> Model
rewind = |m| {
    sim = fresh_sim(m.seed, m.difficulty)
    { ..m, riders: sim.riders, cars: sim.cars, clock: 0, phase: "in_progress" }
}

settle : Model, Sim -> Model
settle = |m, s| {
    stepped = { ..m, riders: s.riders, cars: s.cars, clock: s.clock }
    if !finished(s) { stepped }
    else if total_wait(s.riders, s.clock) < m.baseline { { ..stepped, phase: "won" } }
    else { { ..stepped, phase: "lost" } }
}

limit : Model, U64 -> U64
limit = |m, row| if row == 3 { floors(m.difficulty) } else { 9 }

policy_value : Policy, U64 -> U64
policy_value = |p, row| if row == 0 { p.wd } else if row == 1 { p.wl } else if row == 2 { p.wr } else { p.park }

with_value : Policy, U64, U64 -> Policy
with_value = |p, row, v| if row == 0 { { ..p, wd: v } } else if row == 1 { { ..p, wl: v } } else if row == 2 { { ..p, wr: v } } else { { ..p, park: v } }

nudge : Model, Str -> Model
nudge = |m, key| {
    v = policy_value(m.policy, m.cursor)
    changed = if key == "d" and v < limit(m, m.cursor) { v + 1 } else if key == "a" and v > 0 { v - 1 } else { v }
    if changed == v { m } else { { ..m, policy: with_value(m.policy, m.cursor, changed), path: "${m.path}${key}" } }
}

pick_row : Model, Str -> Model
pick_row = |m, key|
    if key == "s" and m.cursor < 3 { { ..m, cursor: m.cursor + 1, path: "${m.path}s" } }
    else if key == "w" and m.cursor > 0 { { ..m, cursor: m.cursor - 1, path: "${m.path}w" } }
    else { m }

# Word/button aliases canonicalise to the tape keys recorded in the
# snapshot path, so buttons/text/terminal replay identically to WASD.
normalize : Str -> Str
normalize = |key|
    if key == "up" { "w" } else if key == "down" { "s" }
    else if key == "left" { "a" } else if key == "right" { "d" }
    else if key == "step" { "n" } else if key == "run" { "g" }
    else if key == "edit" { "e" } else if key == "level" { "v" }
    else if key == "hint" { "h" } else if key == "[help]" { "help" }
    else { key }

help_text : Str
help_text = "Help (?/help): W/S/up/down pick policy row | A/D/left/right adjust | H/hint best nudge | N/step 1 tick | G/run whole day | E/edit rewind after end | V/level cycle difficulty before stepping | undo | next (after end) | reset"

# Hint simulates the whole day for every one-step policy change and
# applies the best improving nudge through the normal tape keys.
hint_step : Model -> Model
hint_step = |m| {
    wait_for = |policy| {
        sim = run_out(policy, m.difficulty, fresh_sim(m.seed, m.difficulty))
        total_wait(sim.riders, sim.clock)
    }
    current = wait_for(m.policy)
    best = List.fold([0, 1, 2, 3, 4, 5, 6, 7], { row: 9, key: "d", wait: current }, |acc, i| {
        row = i / 2
        key = if i % 2 == 0 { "a" } else { "d" }
        v = policy_value(m.policy, row)
        changed = if key == "d" and v < limit(m, row) { v + 1 } else if key == "a" and v > 0 { v - 1 } else { v }
        if changed == v {
            acc
        } else {
            wait = wait_for(with_value(m.policy, row, changed))
            if wait < acc.wait { { row, key, wait } } else { acc }
        }
    })
    if best.row == 9 {
        m
    } else {
        moved = List.fold([0, 1, 2, 3], m, |state, _|
            if state.cursor < best.row { pick_row(state, "s") }
            else if state.cursor > best.row { pick_row(state, "w") }
            else { state })
        nudge(moved, best.key)
    }
}

update : Model, U64, Str -> Model
update = |m, _pid, key| step(m, normalize(key))

step : Model, Str -> Model
step = |m, key|
    if key == "reset" { start(m.seed, m.difficulty) }
    else if key == "help" or key == "?" { m }
    else if key == "next" { if m.phase == "in_progress" { m } else { start(m.seed + 1, m.difficulty) } }
    else if key == "undo" {
        if m.path == "" { m }
        else {
            kept = match Str.from_utf8(List.drop_last(Str.to_utf8(m.path), 1)) { Ok(t) => t Err(_) => "" }
            play(start(m.seed, m.difficulty), kept)
        }
    }
    else if Str.count_utf8_bytes(m.path) >= max_path { m }
    else if m.phase != "in_progress" {
        if key == "e" { { ..rewind(m), path: "${m.path}e" } } else { m }
    }
    else if key == "n" { settle({ ..m, path: "${m.path}n" }, advance(m.policy, m.difficulty, as_sim(m))) }
    else if key == "g" { settle({ ..m, path: "${m.path}g" }, run_out(m.policy, m.difficulty, as_sim(m))) }
    else if m.clock != 0 { m }
    else if key == "v" and m.path == "" { start(m.seed, 1 + m.difficulty % 3) }
    else if key == "h" { hint_step(m) }
    else if key == "w" or key == "s" { pick_row(m, key) }
    else if key == "a" or key == "d" { nudge(m, key) }
    else { m }

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"

my_wait : Model -> U64
my_wait = |m| total_wait(m.riders, m.clock)

## A win scores 1000 plus 10 for every tick of waiting saved.
points : Model -> U64
points = |m| if m.phase == "won" { 1000 + 10 * (m.baseline - my_wait(m)) } else { 0 }

delivered : Model -> U64
delivered = |m| List.count_if(m.riders, |r| r.left_at != missing)

## ---- view ----------------------------------------------------------------------

car_letter : U64 -> Str
car_letter = |c| if c == 0 { "A" } else if c == 1 { "B" } else { "C" }

arrow : U64 -> Str
arrow = |dir| if dir == 1 { "^" } else if dir == 2 { "v" } else { "-" }

shaft : Model, U64, U64 -> Str
shaft = |m, c, f| {
    car = List.get(m.cars, c) ?? { floor: 0, dir: 0 }
    if car.floor == f {
        aboard = List.count_if(m.riders, |r| r.car == c and riding(r))
        " ${car_letter(c)}${aboard.to_str()}${arrow(car.dir)} "
    } else { "  .  " }
}

floor_line : Model, U64 -> Str
floor_line = |m, f| {
    label = if f < 10 { " ${f.to_str()}" } else { f.to_str() }
    cells = Str.join_with(List.map(RocList.indices(List.len(m.cars)), |c| shaft(m, c, f)), "|")
    queued = List.count_if(m.riders, |r| r.origin == f and r.arrive < m.clock and r.board == missing)
    tail = if queued == 0 { "" } else { "  ${queued.to_str()} waiting" }
    "${label} |${cells}|${tail}"
}

park_text : Policy -> Str
park_text = |p| if p.park == 0 { "stay" } else { "floor ${(p.park - 1).to_str()}" }

policy_line : Model, U64 -> Str
policy_line = |m, row| {
    mark = if m.clock == 0 and m.phase == "in_progress" and m.cursor == row { ">" } else { " " }
    name = if row == 0 { "Distance weight" } else if row == 1 { "Load weight" } else if row == 2 { "Reverse penalty" } else { "Idle cars park at" }
    v = if row == 3 { park_text(m.policy) } else { policy_value(m.policy, row).to_str() }
    "${mark} ${name} ${v}"
}

## The message line is worked out from the state, so a replay shows the same.
notice : Model -> Str
notice = |m| {
    mine = my_wait(m)
    if m.phase == "won" { "Your policy saved ${(m.baseline - mine).to_str()} ticks of waiting!" }
    else if m.phase == "lost" and mine == m.baseline { "Same as the baseline. E edits the policy." }
    else if m.phase == "lost" { "${(mine - m.baseline).to_str()} ticks worse than the baseline. E edits the policy." }
    else if m.clock == 0 { "Tune the policy, then N steps a tick or G runs the day." }
    else { "Running. N steps a tick, G runs to the end." }
}

view : Model -> Str
view = |m| {
    tower = Str.join_with(List.map(RocList.indices(floors(m.difficulty)), |i| floor_line(m, floors(m.difficulty) - 1 - i)), "\n")
    rules = Str.join_with(List.map(RocList.indices(4), |row| policy_line(m, row)), "\n")
    status = "Delivered ${delivered(m).to_str()} of ${List.len(m.riders).to_str()}  Wait ${my_wait(m).to_str()}  Longest ${longest_wait(m.riders, m.clock).to_str()}  Baseline ${m.baseline.to_str()}  Goal beat ${m.baseline.to_str()}"
    hint =
        if m.phase != "in_progress" { "E edit policy  next for a new day" }
        else if m.clock != 0 { "N step  G run  undo" }
        else if m.path == "" { "W/S pick  A/D change  H hint  N step  G run  V level" }
        else { "W/S pick  A/D change  H hint  N step  G run" }
    grade = if m.phase != "won" { "" } else if m.baseline - my_wait(m) >= 50 { " grade S" } else if m.baseline - my_wait(m) >= 25 { " grade A" } else if m.baseline - my_wait(m) >= 10 { " grade B" } else { " grade C" }
    danger = if m.phase == "in_progress" and longest_wait(m.riders, m.clock) >= 20 { "\nDANGER: a rider has waited ${longest_wait(m.riders, m.clock).to_str()} ticks!" } else { "" }
    "ELEVATOR DISPATCH  ${level(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts${grade}\n${tower}\n${rules}\n${status}\n${notice(m)}${danger}\n${hint}\n[Up] [Down] [Left] [Right] [Hint] [Step] [Run] [Edit] [Undo] [Next] [Level] [Help]\n${help_text}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Record.completion({
    app_id: "elevator-dispatch", title: "Elevator Dispatch", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "wait", value: my_wait(m) }, { name: "baseline", value: m.baseline }, { name: "delivered", value: delivered(m) }, { name: "ticks", value: m.clock }],
})

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input, so restore rebuilds the day, the policy and the run.
snapshot : Model -> Str
snapshot = |m| Tape.write("ED1", m.seed, m.difficulty, m.path)

restore : Str -> Model
restore = |text| Tape.replay(text, "ED1", { seeds: seed_count, levels: 3, budget: max_path }, start, |m, key| update(m, 1, key), snapshot) ?? init(0)

## ---- tests -------------------------------------------------------------------

## Seed 0 on Normal: load weight 2 and reverse penalty 5 beat nearest car.
route_zero : Str
route_zero = "sddsdddddg"

expect {
    out = play(init(0), route_zero)
    out.phase == "won" and my_wait(out) == 64 and out.baseline == 114 and points(out) == 1500 and restore(snapshot(out)) == out
}
expect play(init(0), "g").phase == "lost" and my_wait(play(init(0), "g")) == 114 and play(init(0), "g").clock == 99
expect List.take_first(init(0).riders, 5) == [
    { arrive: 0, origin: 0, dest: 6, car: missing, board: missing, left_at: missing },
    { arrive: 0, origin: 0, dest: 5, car: missing, board: missing, left_at: missing },
    { arrive: 4, origin: 0, dest: 5, car: missing, board: missing, left_at: missing },
    { arrive: 8, origin: 0, dest: 2, car: missing, board: missing, left_at: missing },
    { arrive: 10, origin: 6, dest: 3, car: missing, board: missing, left_at: missing },
]
expect {
    early = play(init(0), "nnnnnnnnnn")
    early.cars == [{ floor: 6, dir: 0 }, { floor: 5, dir: 1 }, { floor: 1, dir: 1 }] and delivered(early) == 2 and my_wait(early) == 0
    and List.map(List.take_first(early.riders, 4), |r| r.car) == [0, 0, 1, 2] and early.phase == "in_progress"
}
expect start(7, 1).baseline == 67 and play(start(7, 1), "g").clock == 60 and play(start(7, 1), "g").phase == "lost"
expect {
    tuned = play(start(7, 1), "dsdsdddsdg")
    tuned.policy == { wd: 2, wl: 1, wr: 3, park: 1 } and my_wait(tuned) == 80 and tuned.clock == 55 and notice(tuned) == "13 ticks worse than the baseline. E edits the policy."
}
expect {
    rush = play(start(3, 3), "sddsdddddsdg")
    start(3, 3).baseline == 347 and rush.phase == "won" and my_wait(rush) == 175 and rush.clock == 103 and points(rush) == 2720
}
expect {
    blind = play(start(5, 3), "ag")
    blind.policy.wd == 0 and my_wait(blind) == 1409 and blind.clock == 148 and longest_wait(blind.riders, blind.clock) == 64
}
expect {
    again = play(init(0), "ge")
    again.clock == 0 and again.phase == "in_progress" and again.riders == init(0).riders and again.path == "ge" and play(again, "ddg").policy.wd == 3
}
expect play(init(0), "nd").policy == baseline_policy and play(init(0), "nd").path == "n" and play(init(0), "gd") == play(init(0), "g")
expect play(init(0), "aa").policy.wd == 0 and play(init(0), "aa").path == "a" and play(init(0), "w").path == ""
expect play(init(0), "sssdddddddddddd").policy.park == 10 and play(init(0), "sssdddddddddddd").path == "sssdddddddddd" and play(init(0), "ssss").cursor == 3
expect play(init(0), "v").difficulty == 3 and play(init(0), "sv").difficulty == 2 and play(init(0), "vvv") == init(0)
expect update(play(init(0), route_zero), 1, "reset") == init(0) and init(95) == init(5)
expect restore(snapshot(play(start(3, 1), "sdnnn"))) == play(start(3, 1), "sdnnn") and restore("${snapshot(play(init(0), "sd"))}q") == init(0)
expect restore("ED1104") == init(0) and restore("ED1002") == init(0) and restore("ED1") == init(0) and restore("bad") == init(0)
expect Str.contains(view(init(0)), "ELEVATOR DISPATCH  Normal  tick 0  0 pts\n 9 |  .  |  .  |  .  |\n")
expect Str.contains(view(init(0)), " 0 | A0- | B0- | C0- |\n> Distance weight 1\n  Load weight 0\n  Reverse penalty 0\n  Idle cars park at stay\nDelivered 0 of 36  Wait 0  Longest 0  Baseline 114  Goal beat 114\n")
expect Str.contains(view(play(init(0), "sssdd")), "> Idle cars park at floor 1") and Str.contains(view(play(init(0), route_zero)), "Your policy saved 50 ticks of waiting!")
expect Str.contains(records(play(init(0), route_zero)), "\"outcome\":\"won\"") and Str.contains(records(play(init(0), route_zero)), "\"p1\":1500")

# Lane SA: word/button aliases replay as the canonical tape keys.
expect update(init(0), 1, "run") == update(init(0), 1, "g")
    and update(init(0), 1, "down") == update(init(0), 1, "s")
    and restore(snapshot(update(init(0), 1, "run"))) == update(init(0), 1, "g")
    and Str.contains(view(init(0)), "[Step] [Run]")

# Lane SM: hint applies a simulated improving nudge, undo/next/grade.
expect {
    hinted = update(init(0), 1, "hint")
    hinted.policy != init(0).policy and restore(snapshot(hinted)) == hinted
    and update(hinted, 1, "undo").policy == init(0).policy
    and Str.contains(view(init(0)), "[Hint]")
    and update(init(0), 1, "next") == init(0)
    and update(play(init(0), route_zero), 1, "next") == start(1, 2)
    and Str.contains(view(play(init(0), route_zero)), "grade S")
    and update(play(start(3, 1), "g"), 1, "reset") == start(3, 1)
}

# Oracle: help, ?, and [help] are non-mutating across tuning, mid-day, and
# finished states (never touching path/snapshot) and appear in view.
expect {
    m0 = init(0)
    mid = play(m0, "sdnn")
    done = play(m0, route_zero)
    v = view(m0)
    update(m0, 1, "help") == m0
    and update(m0, 1, "?") == m0
    and update(m0, 1, "[help]") == m0
    and update(mid, 1, "help") == mid
    and update(mid, 1, "?") == mid
    and update(done, 1, "help") == done
    and snapshot(update(mid, 1, "help")) == snapshot(mid)
    and update(mid, 1, "help").path == "sdnn"
    and Str.contains(v, "[Help]")
    and Str.contains(v, "Help (?/help):")
    and Str.contains(v, "H/hint best nudge")
}
