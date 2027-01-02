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
# total wait to win; a tie loses, and so does a day that ends at
# the tick cap with riders undelivered. Hints (3 a day), resets (3), edits
# (3) and undos (20) all carry score debt and undo never refunds a spent
# hint, so retrying cannot farm a clean score. Reset/level keep the tuned
# policy; next after a win deals the next seed one level harder (up to
# Hard), after a loss one level easier (down to Easy), policy kept.
#
# Easy is 8 floors, 2 cars and 20 riders, Normal 10 floors, 3 cars and 36
# riders, and Hard 12 floors, 3 cars and 54 riders.
import lib.RocNum
import kit.Record
import kit.Tape
import rng.Rng
import lib.RocList
import primitives.Cohort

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

riding : Rider -> Bool
riding = |r| r.board != missing and r.left_at == missing

load_of : List(Rider), U64 -> U64
load_of = |riders, c| List.count_if(riders, |r| r.car == c and r.left_at == missing)

cost : Policy, List(Car), List(Rider), U64, Rider -> U64
cost = |policy, cars, riders, c, r| {
    car = List.get(cars, c) ?? { floor: 0, dir: 0 }
    away = (car.dir == 1 and r.origin < car.floor) or (car.dir == 2 and r.origin > car.floor)
    policy.wd * RocNum.abs_diff(car.floor, r.origin) + policy.wl * load_of(riders, c) + (if away { policy.wr } else { 0 })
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
    else if total_wait(s.riders, s.clock) < m.baseline and List.all(s.riders, |r| r.left_at != missing) { { ..stepped, phase: "won" } }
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
# Every label in the declared button row is an exact command here, in
# bracketed, capitalised, upper- or lower-case form, as are the single
# letters the README advertises (W/S/A/D/H/N/G/E/V in either case).
is_alias : Str, List(Str) -> Bool
is_alias = |key, names| List.contains(names, key)

normalize : Str -> Str
normalize = |key|
    if is_alias(key, ["w", "W", "[w]", "[W]", "up", "Up", "UP", "[up]", "[Up]", "[UP]"]) { "w" }
    else if is_alias(key, ["s", "S", "[s]", "[S]", "down", "Down", "DOWN", "[down]", "[Down]", "[DOWN]"]) { "s" }
    else if is_alias(key, ["a", "A", "[a]", "[A]", "left", "Left", "LEFT", "[left]", "[Left]", "[LEFT]"]) { "a" }
    else if is_alias(key, ["d", "D", "[d]", "[D]", "right", "Right", "RIGHT", "[right]", "[Right]", "[RIGHT]"]) { "d" }
    else if is_alias(key, ["h", "H", "[h]", "[H]", "hint", "Hint", "HINT", "[hint]", "[Hint]", "[HINT]"]) { "h" }
    else if is_alias(key, ["n", "N", "[n]", "[N]", "step", "Step", "STEP", "[step]", "[Step]", "[STEP]"]) { "n" }
    else if is_alias(key, ["g", "G", "[g]", "[G]", "run", "Run", "RUN", "[run]", "[Run]", "[RUN]"]) { "g" }
    else if is_alias(key, ["e", "E", "[e]", "[E]", "edit", "Edit", "EDIT", "[edit]", "[Edit]", "[EDIT]"]) { "e" }
    else if is_alias(key, ["v", "V", "[v]", "[V]", "level", "Level", "LEVEL", "[level]", "[Level]", "[LEVEL]"]) { "v" }
    else if is_alias(key, ["undo", "Undo", "UNDO", "[undo]", "[Undo]", "[UNDO]"]) { "undo" }
    else if is_alias(key, ["next", "Next", "NEXT", "[next]", "[Next]", "[NEXT]", "rematch", "Rematch", "REMATCH", "[rematch]", "[Rematch]", "[REMATCH]"]) { "next" }
    else if is_alias(key, ["reset", "Reset", "RESET", "[reset]", "[Reset]", "[RESET]", "restart", "Restart", "RESTART", "[restart]", "[Restart]", "[RESTART]"]) { "reset" }
    else if is_alias(key, ["help", "Help", "HELP", "[help]", "[Help]", "[HELP]", "[?]"]) { "help" }
    else { key }

help_text : Str
help_text = "Help (?/help): W/S/up/down pick policy row | A/D/left/right adjust | H/hint best nudge (3/day, 40pt debt, undo never refunds) | N/step 1 tick | G/run whole day | E/edit rewind after end (3/day, 20pt debt) | V/level cycle difficulty before stepping (keeps policy) | undo (20/day, 5pt debt) | next/rematch after end (win = harder, loss = easier) | reset/restart keeps policy (3/day, 20pt debt) | junk = ERROR, nothing changes"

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

## Hints are capped per day so hint-farming cannot tune the whole policy.
## Each applied hint leaves a ":" marker in the tape ahead of its moves, so
## the count survives snapshot/restore and undoing the nudge comes first.
hint_limit : U64
hint_limit = 3

reset_limit : U64
reset_limit = 3

edit_limit : U64
edit_limit = 3

undo_limit : U64
undo_limit = 20

count_byte : Model, U8 -> U64
count_byte = |m, b| List.count_if(Str.to_utf8(m.path), |x| x == b)

cap_at : U64, U64 -> U64
cap_at = |n, cap| if n > cap { cap } else { n }

## ":" is a live hint, ";" a spent one (undone, reset or levelled past):
## both count, so undo/reset/level can never refund a hint. "=" counts
## resets, "_" carried edits (live edits are the "e" keys themselves) and
## "~" undos. Every retry verb is capped and charged score debt, and the
## counts are clamped, so a forged tape full of markers only ever blocks
## or charges its owner - it cannot mint hints, resets or score.
hint_count : Model -> U64
hint_count = |m| count_byte(m, 58) + count_byte(m, 59)

reset_count : Model -> U64
reset_count = |m| count_byte(m, 61)

edit_count : Model -> U64
edit_count = |m| count_byte(m, 101) + count_byte(m, 95)

undo_count : Model -> U64
undo_count = |m| count_byte(m, 126)

debt : Model -> U64
debt = |m| 40 * cap_at(hint_count(m), hint_limit) + 20 * cap_at(reset_count(m), reset_limit) + 20 * cap_at(edit_count(m), edit_limit) + 5 * cap_at(undo_count(m), undo_limit)

## Rejected input is never silent and never changes the game: a one-char
## marker joins the tape and the notice line reads it back as a loud ERROR,
## so feedback also survives snapshot/restore while policy, clock, phase
## and riders stay exactly as they were. Repeating the same rejection does
## not grow the tape. Markers: "!" unknown, "@" not available now, "#"
## next too early, "$" at a limit, "%" hint found nothing, "*" hint limit,
## "&" nothing to undo, "^" reset limit, "+" undo limit.
append_marker : Model, Str -> Model
append_marker = |m, marker|
    if Str.count_utf8_bytes(m.path) >= max_path { m } else { { ..m, path: "${m.path}${marker}" } }

reject : Model, Str -> Model
reject = |m, marker| if Str.ends_with(m.path, marker) { m } else { append_marker(m, marker) }

## The tape that rebuilds a policy and cursor from the baseline, so reset,
## level and next can keep the player's setup inside the same ED1 snapshot.
setup_path : Policy, U64 -> Str
setup_path = |p, cursor|
    if p == baseline_policy and cursor == 0 { "" }
    else {
        wd_part = if p.wd == 0 { "a" } else { Str.repeat("d", p.wd - 1) }
        "${wd_part}s${Str.repeat("d", p.wl)}s${Str.repeat("d", p.wr)}s${Str.repeat("d", p.park)}${Str.repeat("w", 3 - cursor)}"
    }

## A fresh day at seed/difficulty carrying the tuned policy and cursor.
## The park floor is clamped to the new tower; debt markers ride along
## (ahead of the tuning tape) unless the caller refreshes them for a new day.
carry_setup : Model, U64, U64, Str -> Model
carry_setup = |m, seed, difficulty, markers| {
    base = start(seed, difficulty)
    park = if m.policy.park > floors(difficulty) { floors(difficulty) } else { m.policy.park }
    policy = { ..m.policy, park }
    { ..base, policy, cursor: m.cursor, path: "${markers}${setup_path(policy, m.cursor)}" }
}

## The debt markers a reset or level change carries into the fresh tape,
## clamped to the caps so a forged tape cannot grow the next one.
debt_markers : Model -> Str
debt_markers = |m| "${Str.repeat(";", cap_at(hint_count(m), hint_limit))}${Str.repeat("=", cap_at(reset_count(m), reset_limit))}${Str.repeat("_", cap_at(edit_count(m), edit_limit))}${Str.repeat("~", cap_at(undo_count(m), undo_limit))}"

## Undo replays the tape without its last real key. Debt markers are
## stripped before the replay and re-appended after it (plus one "~" for
## this undo), so undoing a hint or an edit spends it for good instead of
## refunding it, and undo itself is capped and charged.
undo_step : Model -> Model
undo_step = |m|
    if undo_count(m) >= undo_limit {
        reject(m, "+")
    } else {
        kept_bytes = List.keep_if(Str.to_utf8(m.path), |b| b != 59 and b != 61 and b != 95 and b != 126)
        if List.is_empty(kept_bytes) {
            reject(m, "&")
        } else {
            last = List.get(kept_bytes, List.len(kept_bytes) - 1) ?? 0
            kept = match Str.from_utf8(List.drop_last(kept_bytes, 1)) { Ok(t) => t Err(_) => "" }
            spent = if last == 58 { 1 } else { 0 }
            edited = if last == 101 { 1 } else { 0 }
            replayed = play(start(m.seed, m.difficulty), kept)
            markers = "${Str.repeat(";", cap_at(count_byte(m, 59) + spent, hint_limit))}${Str.repeat("=", cap_at(reset_count(m), reset_limit))}${Str.repeat("_", cap_at(count_byte(m, 95) + edited, edit_limit))}${Str.repeat("~", cap_at(undo_count(m) + 1, undo_limit))}"
            { ..replayed, path: "${replayed.path}${markers}" }
        }
    }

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
id_cohort_base_update = |m, _pid, key| step(m, normalize(key))

step : Model, Str -> Model
step = |m, key|
    if key == "reset" { if reset_count(m) >= reset_limit { reject(m, "^") } else { carry_setup(m, m.seed, m.difficulty, "${debt_markers(m)}=") } }
    else if key == "help" or key == "?" { m }
    else if key == "next" {
        if m.phase == "in_progress" { reject(m, "#") }
        else {
            next_difficulty =
                if m.phase == "won" and m.difficulty < 3 { m.difficulty + 1 }
                else if m.phase == "lost" and m.difficulty > 1 { m.difficulty - 1 }
                else { m.difficulty }
            carry_setup(m, m.seed + 1, next_difficulty, "")
        }
    }
    else if key == "undo" { undo_step(m) }
    else if is_alias(key, [":", ";", "=", "_", "~"]) { append_marker(m, key) }
    else if is_alias(key, ["!", "@", "#", "$", "%", "*", "&", "^", "+"]) { reject(m, key) }
    else if Str.count_utf8_bytes(m.path) >= max_path { m }
    else if m.phase != "in_progress" {
        if key == "e" { if edit_count(m) >= edit_limit { reject(m, "@") } else { { ..rewind(m), path: "${m.path}e" } } }
        else if is_alias(key, ["w", "s", "a", "d", "h", "n", "g", "v"]) { reject(m, "@") }
        else { reject(m, "!") }
    }
    else if key == "n" { settle({ ..m, path: "${m.path}n" }, advance(m.policy, m.difficulty, as_sim(m))) }
    else if key == "g" { settle({ ..m, path: "${m.path}g" }, run_out(m.policy, m.difficulty, as_sim(m))) }
    else if key == "e" { reject(m, "@") }
    else if m.clock != 0 {
        if is_alias(key, ["w", "s", "a", "d", "h", "v"]) { reject(m, "@") } else { reject(m, "!") }
    }
    else if key == "v" { carry_setup(m, m.seed, 1 + m.difficulty % 3, debt_markers(m)) }
    else if key == "h" {
        if hint_count(m) >= hint_limit { reject(m, "*") }
        else if Str.count_utf8_bytes(m.path) > max_path - 5 { reject(m, "$") }
        else {
            hinted = hint_step({ ..m, path: "${m.path}:" })
            if hinted.policy == m.policy { reject(m, "%") } else { hinted }
        }
    }
    else if key == "w" or key == "s" {
        moved = pick_row(m, key)
        if moved == m { reject(m, "$") } else { moved }
    }
    else if key == "a" or key == "d" {
        nudged = nudge(m, key)
        if nudged == m { reject(m, "$") } else { nudged }
    }
    else { reject(m, "!") }

wants : Model -> Str
wants = |_m| "{}"

my_wait : Model -> U64
my_wait = |m| total_wait(m.riders, m.clock)

## A win scores 500 plus 250 per difficulty level plus 10 for every tick
## of waiting saved, minus hint/reset/edit/undo debt (never below zero),
## so farming an eased-down Easy day or retrying with hints pays less.
points : Model -> U64
points = |m|
    if m.phase != "won" {
        0
    } else {
        gross = 500 + 250 * m.difficulty + 10 * (m.baseline - my_wait(m))
        if debt(m) >= gross { 0 } else { gross - debt(m) }
    }

grade_letter : Model -> Str
grade_letter = |m| {
    saved = if m.baseline > my_wait(m) { m.baseline - my_wait(m) } else { 0 }
    if m.phase == "lost" { "F" }
    else if m.phase != "won" { "-" }
    else if saved * 4 >= m.baseline { "S" }
    else if saved * 8 >= m.baseline { "A" }
    else if saved * 20 >= m.baseline { "B" }
    else { "C" }
}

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
## A rejection marker at the end of the tape speaks first.
notice : Model -> Str
notice = |m| {
    mine = my_wait(m)
    if Str.ends_with(m.path, "!") { "ERROR: Unknown command - nothing changed. Type help for the controls." }
    else if Str.ends_with(m.path, "@") { "ERROR: Not available now - nothing changed: tune before stepping; edit/next after the day ends." }
    else if Str.ends_with(m.path, "#") { "ERROR: Next is available after the day ends - run G first." }
    else if Str.ends_with(m.path, "$") { "ERROR: Already at the limit for that row or setting - nothing changed." }
    else if Str.ends_with(m.path, "%") { "ERROR: Hint found no improving nudge - tune by hand." }
    else if Str.ends_with(m.path, "*") { "ERROR: Hint limit reached (${hint_limit.to_str()} a day; next refreshes hints)." }
    else if Str.ends_with(m.path, "&") { "ERROR: Nothing to undo yet." }
    else if Str.ends_with(m.path, "^") { "ERROR: Reset limit reached (${reset_limit.to_str()} a day; next deals a fresh day)." }
    else if Str.ends_with(m.path, "+") { "ERROR: Undo limit reached (${undo_limit.to_str()} a day)." }
    else if Str.ends_with(m.path, "~") { "Undo used: ${undo_count(m).to_str()}/${undo_limit.to_str()} (5pt debt each; spent hints stay spent)." }
    else if Str.ends_with(m.path, "=") { "Reset used: ${reset_count(m).to_str()}/${reset_limit.to_str()} (20pt debt each; policy kept, hints stay spent)." }
    else if Str.ends_with(m.path, ";") { "Hints spent: ${hint_count(m).to_str()}/${hint_limit.to_str()} (40pt debt each)." }
    else if Str.ends_with(m.path, ":") { "Hints used: ${hint_count(m).to_str()}/${hint_limit.to_str()}." }
    else if m.phase == "in_progress" and Str.count_utf8_bytes(m.path) >= max_path { "Tape full: undo, reset or help still work." }
    else if m.phase == "won" { "Your policy saved ${(m.baseline - mine).to_str()} ticks of waiting! Next deals the next seed a level harder (up to Hard)." }
    else if m.phase == "lost" and delivered(m) < List.len(m.riders) { "Day ended with ${(List.len(m.riders) - delivered(m)).to_str()} riders undelivered - that loses. E edits the policy, next rematches easier." }
    else if m.phase == "lost" and mine == m.baseline { "Same as the baseline - a tie loses. E edits the policy, next rematches." }
    else if m.phase == "lost" { "${(mine - m.baseline).to_str()} ticks worse than the baseline. E edits the policy, next rematches." }
    else if m.clock == 0 { "Tune the policy, then N steps a tick or G runs the day." }
    else { "Running. N steps a tick, G runs to the end." }
}

## The declared button row, state-aware: every label shown is an exact
## command the parser accepts right now (default-controls deck, text box
## and terminal alike), and commands that would only be rejected - tuning
## mid-run, Edit/Next before the day ends, a spent hint/reset/undo/edit
## budget, a row or setting already at its limit, anything but the escape
## verbs on a full tape - are left out rather than shown dead.
buttons : Model -> Str
buttons = |m| {
    undoable = List.keep_if(Str.to_utf8(m.path), |b| b != 59 and b != 61 and b != 95 and b != 126)
    undo_b = if undo_count(m) < undo_limit and !List.is_empty(undoable) { " [Undo]" } else { "" }
    reset_b = if reset_count(m) < reset_limit { " [Reset]" } else { "" }
    if m.phase != "in_progress" {
        edit_b = if edit_count(m) < edit_limit and Str.count_utf8_bytes(m.path) < max_path { " [Edit]" } else { "" }
        "Buttons:${edit_b}${undo_b} [Next]${reset_b} [Help]"
    } else if Str.count_utf8_bytes(m.path) >= max_path {
        "Buttons:${undo_b}${reset_b} [Help]"
    } else if m.clock != 0 {
        "Buttons: [Step] [Run]${undo_b}${reset_b} [Help]"
    } else {
        up_b = if m.cursor > 0 { " [Up]" } else { "" }
        down_b = if m.cursor < 3 { " [Down]" } else { "" }
        left_b = if policy_value(m.policy, m.cursor) > 0 { " [Left]" } else { "" }
        right_b = if policy_value(m.policy, m.cursor) < limit(m, m.cursor) { " [Right]" } else { "" }
        hint_b = if hint_count(m) < hint_limit and Str.count_utf8_bytes(m.path) <= max_path - 5 { " [Hint]" } else { "" }
        "Buttons:${up_b}${down_b}${left_b}${right_b}${hint_b} [Step] [Run] [Level]${undo_b}${reset_b} [Help]"
    }
}

view : Model -> Str
view = |m| {
    tower = Str.join_with(List.map(RocList.indices(floors(m.difficulty)), |i| floor_line(m, floors(m.difficulty) - 1 - i)), "\n")
    rules = Str.join_with(List.map(RocList.indices(4), |row| policy_line(m, row)), "\n")
    status = "Delivered ${delivered(m).to_str()} of ${List.len(m.riders).to_str()}  Wait ${my_wait(m).to_str()}  Longest ${longest_wait(m.riders, m.clock).to_str()}  Baseline ${m.baseline.to_str()}  Goal beat ${m.baseline.to_str()}"
    hints_left = if hint_count(m) >= hint_limit { 0 } else { hint_limit - hint_count(m) }
    goal = "GOAL: finish with total wait under ${m.baseline.to_str()} and every rider delivered - a tie loses. Hints left ${hints_left.to_str()}."
    score = "SCORE: ${points(m).to_str()} GRADE: ${grade_letter(m)} debt ${debt(m).to_str()} (hints ${hint_count(m).to_str()}/${hint_limit.to_str()} resets ${reset_count(m).to_str()}/${reset_limit.to_str()} edits ${edit_count(m).to_str()}/${edit_limit.to_str()} undos ${undo_count(m).to_str()}/${undo_limit.to_str()})"
    hint =
        if m.phase != "in_progress" { "E edit policy  next/rematch for a new day  reset keeps policy" }
        else if m.clock != 0 { "N step  G run  undo" }
        else { "W/S pick  A/D change  H hint  N step  G run  V level" }
    danger =
        if Str.count_utf8_bytes(m.path) >= max_path { "\nDANGER: tape full (${max_path.to_str()} keys) - undo, reset, next or help still work." }
        else if m.phase == "in_progress" and m.clock > 0 and my_wait(m) >= m.baseline { "\nDANGER: wait ${my_wait(m).to_str()} already reaches the baseline ${m.baseline.to_str()} - this day cannot win; undo, or run it out and edit/next." }
        else if m.phase == "in_progress" and m.clock > 0 and my_wait(m) * 4 >= m.baseline * 3 { "\nDANGER: wait ${my_wait(m).to_str()} is closing on the baseline ${m.baseline.to_str()} with ${delivered(m).to_str()} of ${List.len(m.riders).to_str()} delivered." }
        else if m.phase == "in_progress" and longest_wait(m.riders, m.clock) >= 20 { "\nDANGER: a rider has waited ${longest_wait(m.riders, m.clock).to_str()} ticks!" }
        else { "" }
    "ELEVATOR DISPATCH  ${level(m)}  tick ${m.clock.to_str()}  ${points(m).to_str()} pts\n${tower}\n${rules}\n${status}\n${goal}\n${score}\n${notice(m)}${danger}\n${hint}\n${buttons(m)}\n${help_text}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| Cohort.inject_fields_json(id_raw_records(m), id_cohort_spec(m))

id_raw_records : Model -> Str
id_raw_records = |m| Record.completion({
    app_id: "elevator-dispatch", title: "Elevator Dispatch", phase: m.phase, level: level(m), difficulty: m.difficulty, score: points(m),
    fields: [{ name: "wait", value: my_wait(m) }, { name: "baseline", value: m.baseline }, { name: "delivered", value: delivered(m) }, { name: "ticks", value: m.clock }],
})

## ---- snapshot ------------------------------------------------------------------

play : Model, Str -> Model
play = |m, keys| Tape.play(m, keys, |state, key| update(state, 1, key))

# The header holds the seed and the level; the tape holds every accepted
# input plus hint/debt/rejection markers, so restore rebuilds the day, the
# policy, the run, the debt and the feedback line. Format is unchanged
# (ED1) and legacy tapes replay exactly as before: every new marker is a
# character legacy tapes never contain, and it only ever charges or blocks
# its owner. Forgery is bounded by the replay itself - seed and level are
# range-checked, the tape is capped at max_path, counts are clamped to
# their caps, and a tape that does not replay to itself is refused.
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
    tuned.policy == { wd: 2, wl: 1, wr: 3, park: 1 } and my_wait(tuned) == 80 and tuned.clock == 55 and notice(tuned) == "13 ticks worse than the baseline. E edits the policy, next rematches."
}
expect {
    rush = play(start(3, 3), "sddsdddddsdg")
    start(3, 3).baseline == 347 and rush.phase == "won" and my_wait(rush) == 175 and rush.clock == 103 and points(rush) == 2970
}
expect {
    blind = play(start(5, 3), "ag")
    blind.policy.wd == 0 and my_wait(blind) == 1409 and blind.clock == 148 and longest_wait(blind.riders, blind.clock) == 64
}
expect {
    again = play(init(0), "ge")
    again.clock == 0 and again.phase == "in_progress" and again.riders == init(0).riders and again.path == "ge" and play(again, "ddg").policy.wd == 3
}
expect play(init(0), "nd").policy == baseline_policy and play(init(0), "nd").path == "n@" and play(init(0), "gd").path == "g@" and play(init(0), "gd").phase == "lost"
expect play(init(0), "aa").policy.wd == 0 and play(init(0), "aa").path == "a$" and play(init(0), "w").path == "$"
expect play(init(0), "sssdddddddddddd").policy.park == 10 and play(init(0), "sssdddddddddddd").path == "sssdddddddddd$" and play(init(0), "ssss").cursor == 3
expect play(init(0), "v").difficulty == 3 and play(init(0), "sv").difficulty == 3 and play(init(0), "sv").cursor == 1 and play(init(0), "vvv") == init(0)
expect update(play(init(0), route_zero), 1, "reset").policy == play(init(0), route_zero).policy and update(play(init(0), route_zero), 1, "reset").clock == 0 and restore(snapshot(update(play(init(0), route_zero), 1, "reset"))) == update(play(init(0), route_zero), 1, "reset") and init(95) == init(5)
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
    and update(init(0), 1, "next").path == "#"
    and update(play(init(0), route_zero), 1, "next").seed == 1
    and update(play(init(0), route_zero), 1, "next").difficulty == 3
    and update(play(init(0), route_zero), 1, "next").policy == play(init(0), route_zero).policy
    and Str.contains(view(play(init(0), route_zero)), "GRADE: S")
    and update(play(start(3, 1), "g"), 1, "reset").policy == baseline_policy and update(play(start(3, 1), "g"), 1, "reset").path == "="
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

# Lane WG: every declared button label and capitalised key is a live command.
expect update(init(0), 1, "[Down]") == update(init(0), 1, "s")
    and update(init(0), 1, "D") == update(init(0), 1, "d")
    and update(init(0), 1, "[Step]") == update(init(0), 1, "n")
    and update(init(0), 1, "[Run]") == play(init(0), "g")
    and update(init(0), 1, "[Help]") == init(0)
    and update(init(0), 1, "LEVEL").difficulty == 3
    and update(init(0), 1, "W") == update(init(0), 1, "w")
    and Str.contains(view(init(0)), "[Reset] [Help]")

# Lane WG: rejected input answers back and survives snapshot/restore.
expect {
    unknown = update(init(0), 1, "xyz")
    locked = play(init(0), "nd")
    early_next = update(init(0), 1, "Rematch")
    empty_undo = update(init(0), 1, "undo")
    unknown.path == "!" and Str.contains(notice(unknown), "Unknown command")
    and restore(snapshot(unknown)) == unknown
    and Str.contains(notice(locked), "Not available now")
    and restore(snapshot(locked)) == locked
    and early_next.path == "#" and Str.contains(notice(early_next), "after the day ends")
    and empty_undo.path == "&" and Str.contains(notice(empty_undo), "Nothing to undo")
    and update(play(init(0), route_zero), 1, "[Step]").path == "${route_zero}@"
}

# Lane WG: win escalates, loss rematches, reset/level keep the setup.
expect {
    won = play(init(0), route_zero)
    lost = play(init(0), "g")
    tuned_lost = play(start(7, 1), "dsdsdddsdg")
    levelled = update(play(init(0), "sd"), 1, "level")
    won.phase == "won" and lost.phase == "lost" and tuned_lost.phase == "lost"
    and update(won, 1, "next").difficulty == 3 and update(won, 1, "next").seed == 1
    and restore(snapshot(update(won, 1, "next"))) == update(won, 1, "next")
    and update(lost, 1, "next") == start(1, 1)
    and update(tuned_lost, 1, "next").difficulty == 1
    and update(tuned_lost, 1, "next").policy == tuned_lost.policy
    and restore(snapshot(update(tuned_lost, 1, "next"))) == update(tuned_lost, 1, "next")
    and levelled.difficulty == 3 and levelled.policy.wl == 1 and levelled.cursor == 1
    and restore(snapshot(levelled)) == levelled
    and update(won, 1, "[Reset]").policy == won.policy
    and update(won, 1, "[Reset]").phase == "in_progress"
}

# Lane WG: hint cap, doomed-day danger, goal line and lost grade.
expect {
    h1 = update(init(0), 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "hint")
    h5 = update(h4, 1, "hint")
    hint_count(h5) <= 3 and h5.policy == h4.policy
}
expect {
    h1 = update(init(0), 1, "hint")
    h2 = update(h1, 1, "hint")
    h3 = update(h2, 1, "hint")
    h4 = update(h3, 1, "hint")
    h5 = update(h4, 1, "hint")
    restore(snapshot(h5)) == h5
}
expect {
    blind_mid = play(init(0), "a${Str.repeat("n", 50)}")
    blind_mid.phase == "in_progress" and Str.contains(view(blind_mid), "DANGER:")
}
expect Str.contains(view(init(0)), "GOAL: finish with total wait under 114")
    and Str.contains(view(play(init(0), "g")), "GRADE: F")
    and Str.contains(view(play(init(0), route_zero)), "GRADE: S")

# Lane ZU/IQ: state-aware Buttons row - only exact, currently-valid
# commands are declared, in tuning, running and finished states alike.
expect Str.contains(view(init(0)), "Buttons: [Down] [Left] [Right] [Hint] [Step] [Run] [Level] [Reset] [Help]")
    and Str.contains(view(play(init(0), "n")), "Buttons: [Step] [Run] [Undo] [Reset] [Help]")
    and Str.contains(view(play(init(0), route_zero)), "Buttons: [Edit] [Undo] [Next] [Reset] [Help]")
    and Str.contains(view(play(init(0), "g")), "Buttons: [Edit] [Undo] [Next] [Reset] [Help]")
    and update(init(0), 1, "[Down]") == update(init(0), 1, "down")
    and update(play(init(0), route_zero), 1, "[Next]").seed == 1

# Lane ZU/IQ: GOAL/SCORE/GRADE are labelled lines in every state, and a
# win and a loss both run to completion with their grades.
expect Str.contains(view(init(0)), "SCORE: 0 GRADE: - debt 0")
    and Str.contains(view(play(init(0), route_zero)), "SCORE: 1500 GRADE: S debt 0")
    and Str.contains(view(play(init(0), "g")), "SCORE: 0 GRADE: F")
    and play(init(0), route_zero).phase == "won" and delivered(play(init(0), route_zero)) == 36
    and play(init(0), "g").phase == "lost" and delivered(play(init(0), "g")) == 36

# Lane ZU/IQ: junk is a loud ERROR and changes no game state, however it
# is spelled, and repeating it does not grow the tape.
expect {
    tuned = play(init(0), "sd")
    junk = update(tuned, 1, "xyzzy")
    junk.policy == tuned.policy and junk.cursor == tuned.cursor and junk.clock == 0 and junk.phase == "in_progress" and junk.riders == tuned.riders
    and Str.contains(view(junk), "ERROR: Unknown command")
    and update(junk, 1, "[Foo]") == junk and update(junk, 1, "") == junk and update(junk, 1, "step step") == junk
    and restore(snapshot(junk)) == junk
    and update(play(init(0), "nn"), 1, "junk").clock == 2
}

# Lane ZU/IQ: undo never refunds a hint - undoing the whole nudge spends
# it, charges debt, survives snapshot/restore, and the next hint is #2.
expect {
    hinted = update(init(0), 1, "hint")
    undone = List.fold([0, 1, 2, 3], hinted, |m, _| update(m, 1, "undo"))
    hint_count(undone) == 1 and undone.policy == baseline_policy and debt(undone) >= 40
    and restore(snapshot(undone)) == undone
    and hint_count(update(undone, 1, "hint")) == 2
}

# Lane ZU/IQ: resets are capped and charged; a reset-and-rewin pays debt,
# and the spent Reset button leaves the row.
expect {
    r1 = update(play(init(0), route_zero), 1, "reset")
    r2 = update(r1, 1, "reset")
    r3 = update(r2, 1, "reset")
    r4 = update(r3, 1, "reset")
    reset_count(r3) == 3 and Str.ends_with(r4.path, "^") and r4.policy == r3.policy
    and Str.contains(view(r4), "ERROR: Reset limit")
    and Str.contains(view(r3), "[Reset]") == Bool.False
    and restore(snapshot(r4)) == r4
    and play(r1, "g").phase == "won" and points(play(r1, "g")) == 1480
}

# Lane ZU/IQ: edits are capped too, and next escalates a win but eases a
# loss (Hard win stays Hard, Hard loss drops to Normal, Easy loss stays).
expect {
    cycled = play(init(0), "gegegeg")
    blocked = update(cycled, 1, "edit")
    edit_count(cycled) == 3 and cycled.phase == "lost" and blocked.phase == "lost"
    and Str.contains(notice(blocked), "ERROR:")
    and update(play(start(3, 3), "sddsdddddsdg"), 1, "next").difficulty == 3
    and update(play(start(3, 3), "g"), 1, "next").difficulty == 2
    and update(play(start(7, 1), "g"), 1, "next").difficulty == 1
    and restore(snapshot(blocked)) == blocked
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
