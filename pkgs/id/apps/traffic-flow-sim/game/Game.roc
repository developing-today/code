import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList
import primitives.OptionalCap
import primitives.Cohort

## Traffic Flow: a signal timing sandbox on a 15x15 grid city.
##
## Four one-way roads cross at four signalled intersections: an eastbound
## avenue on row 4, a westbound avenue on row 10, a southbound street on
## column 4 and a northbound street on column 10. Cars arrive at each
## road's entry edge with a seeded demand, and each car carries a route:
## straight through, or a turn onto the crossing road at its first or
## second intersection.
##
## Each tick, cars move in arrival order (oldest first). A car moves one
## cell when the cell ahead is free; it may enter an intersection only on
## its green, and it turns onto its new road as it leaves the turning
## intersection. A car that cannot move waits a tick. After the cars move,
## each entry edge in road order may get a new car; when the entry cell is
## still occupied the arrival is turned away.
##
## Every intersection runs a plan: green for the streets (north-south) for
## `ns` ticks, then green for the avenues (east-west) for `ew` ticks,
## shifted by `offset`. The player edits the plans to move as many cars as
## possible in 400 ticks. Score: 10 per car through, minus 5 per arrival
## turned away, minus one per 10 ticks that the cars through spent
## waiting. All randomness comes from the seed and the tick.
##
## Goal: the four roads' demand sums to D arrivals per 100 ticks, so a
## 400-tick run expects 4*D arrivals. The target is 8.5 points per
## expected arrival, 34*D in all: the default 8/8 plans land near it, so
## beating it takes real timing work. At tick 400 the run is graded
## against the target: S at 105% or more, A (a win) at 100%, B at 90%,
## otherwise C. `next` deals the seed+1 city keeping the current plans
## (and the campaign best/total, banked when a run finishes); `hint`
## names the intersection whose green split worst matches its demand and
## a plan command to copy. `reset` reruns the same seed with the current
## plans and never banks a second time for the same city.

Car : { id : U64, x : U64, y : U64, dir : U64, turn : U64, wait : U64 }

Plan : { ns : U64, ew : U64, offset : U64 }

Model : {
    seed : U64,
    tick : U64,
    cars : List(Car),
    next_id : U64,
    exited : U64,
    exited_wait : U64,
    turned : U64,
    plans : List(Plan),
    ## Campaign across `next` cities: best and total banked score, how
    ## many cities finished, whether this city already banked, and the
    ## last hint shown.
    best : U64,
    total : U64,
    cities : U64,
    counted : Bool,
    message : Str,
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

## ---- the city ------------------------------------------------------------------

size : U64
size = 15

horizon : U64
horizon = 400

east : U64
east = 0

west : U64
west = 1

south : U64
south = 2

north : U64
north = 3

## Where each road's cars enter, in road order: avenue east, avenue west,
## street south, street north.
entries : List({ x : U64, y : U64, dir : U64 })
entries = [{ x: 0, y: 4, dir: east }, { x: 14, y: 10, dir: west }, { x: 4, y: 0, dir: south }, { x: 10, y: 14, dir: north }]

## The intersections, numbered row by row.
crossings : List({ x : U64, y : U64 })
crossings = [{ x: 4, y: 4 }, { x: 10, y: 4 }, { x: 4, y: 10 }, { x: 10, y: 10 }]

## The intersections each road meets, in travel order.
meets : List(List(U64))
meets = [[0, 1], [3, 2], [0, 2], [3, 1]]

is_road : U64, U64 -> Bool
is_road = |x, y| y == 4 or y == 10 or x == 4 or x == 10

## The intersection at a cell, or 4 for none.
crossing_at : U64, U64 -> U64
crossing_at = |x, y| List.fold(RocList.range(0, 4), 4, |found, k| {
    c = List.get(crossings, k) ?? { x: 99, y: 99 }
    if found == 4 and c.x == x and c.y == y { k } else { found }
})

## The direction of the road that crosses a car's road at an intersection.
cross_dir : U64, U64, U64 -> U64
cross_dir = |dir, x, y| {
    if dir == east or dir == west {
        if x == 4 { south } else { north }
    } else if y == 4 {
        east
    } else {
        west
    }
}

## The next cell in a direction, or Err when it leaves the city.
ahead : U64, U64, U64 -> Try({ x : U64, y : U64 }, [Off])
ahead = |x, y, dir| {
    if dir == east {
        if x + 1 < size { Ok({ x: x + 1, y }) } else { Err(Off) }
    } else if dir == west {
        if x >= 1 { Ok({ x: x - 1, y }) } else { Err(Off) }
    } else if dir == south {
        if y + 1 < size { Ok({ x, y: y + 1 }) } else { Err(Off) }
    } else if y >= 1 {
        Ok({ x, y: y - 1 })
    } else {
        Err(Off)
    }
}

## ---- randomness and demand -----------------------------------------------------

modulus = 2147483648

lcg : U64 -> U64
lcg = |x| (x % modulus * 1103515245 + 12345) % modulus

roll : U64, U64, U64 -> U64
roll = |seed, t, i| lcg(U64.bitwise_xor(lcg(U64.bitwise_xor(lcg(seed % modulus), t % modulus)), i)) / 65536

## Arrivals per 100 ticks on a road, from 8 to 22.
demand : U64, U64 -> U64
demand = |seed, lane| 8 + roll(seed, 999999, lane) % 15

## ---- signals ---------------------------------------------------------------------

default_plan : Plan
default_plan = { ns: 8, ew: 8, offset: 0 }

plan_of : List(Plan), U64 -> Plan
plan_of = |plans, k| List.get(plans, k) ?? default_plan

## True when the streets (north-south) have the green at an intersection.
green_ns : List(Plan), U64, U64 -> Bool
green_ns = |plans, k, t| {
    p = plan_of(plans, k)
    (t + p.offset) % (p.ns + p.ew) < p.ns
}

## ---- the tick ------------------------------------------------------------------

init : U64 -> Model
init = |seed| { seed: seed, tick: 0, cars: [], next_id: 0, exited: 0, exited_wait: 0, turned: 0, plans: List.repeat(default_plan, 4), best: 0, total: 0, cities: 0, counted: Bool.False, message: "", difficulty: "normal", refused_caps: [] }

## The run with the same seed and plans, from tick 0. The campaign and
## the counted flag carry over, so a city banks at most once however
## often it is reset and rerun.
rerun : Model -> Model
rerun = |m| {
    fresh = init(m.seed)
    { ..fresh, plans: m.plans, best: m.best, total: m.total, cities: m.cities, counted: m.counted }
}

## The next city: seed+1 with the current plans kept, so a timing
## strategy carries into new demand. A finished run has already banked
## its score; leaving mid-run banks nothing.
next_city : Model -> Model
next_city = |m| {
    fresh = init(m.seed + 1)
    { ..fresh, plans: m.plans, best: m.best, total: m.total, cities: m.cities }
}

occupancy : List(Car) -> List(Bool)
occupancy = |cars| List.fold(cars, List.repeat(Bool.False, size * size), |occ, car| set_bool(occ, car.y * size + car.x, Bool.True))

Moving : { cars : List(Car), occ : List(Bool), exited : U64, exited_wait : U64 }

move_car : List(Plan), U64, Moving, Car -> Moving
move_car = |plans, t, acc, car| {
    k = crossing_at(car.x, car.y)
    turning = k < 4 and k == car.turn
    dir = if turning { cross_dir(car.dir, car.x, car.y) } else { car.dir }
    turn = if turning { 4 } else { car.turn }
    here = car.y * size + car.x
    match ahead(car.x, car.y, dir) {
        Err(_) => { cars: acc.cars, occ: set_bool(acc.occ, here, Bool.False), exited: acc.exited + 1, exited_wait: acc.exited_wait + car.wait }
        Ok(pos) => {
            there = pos.y * size + pos.x
            nk = crossing_at(pos.x, pos.y)
            free = !(List.get(acc.occ, there) ?? Bool.True)
            vertical = dir == south or dir == north
            if free and (nk == 4 or green_ns(plans, nk, t) == vertical) {
                { cars: List.append(acc.cars, { id: car.id, x: pos.x, y: pos.y, dir, turn, wait: car.wait }), occ: set_bool(set_bool(acc.occ, here, Bool.False), there, Bool.True), exited: acc.exited, exited_wait: acc.exited_wait }
            } else {
                { cars: List.append(acc.cars, { id: car.id, x: car.x, y: car.y, dir, turn, wait: car.wait + 1 }), occ: acc.occ, exited: acc.exited, exited_wait: acc.exited_wait }
            }
        }
    }
}

Arriving : { cars : List(Car), occ : List(Bool), next_id : U64, turned : U64 }

arrive : U64, U64, Arriving, U64 -> Arriving
arrive = |seed, t, acc, lane| {
    r = roll(seed, t, lane)
    entry = List.get(entries, lane) ?? { x: 0, y: 4, dir: east }
    cell = entry.y * size + entry.x
    if r % 100 >= demand(seed, lane) {
        acc
    } else if List.get(acc.occ, cell) ?? Bool.True {
        { ..acc, turned: acc.turned + 1 }
    } else {
        route = r / 100 % 3
        turn = if route == 0 { 4 } else { List.get(List.get(meets, lane) ?? [], route - 1) ?? 4 }
        car = { id: acc.next_id, x: entry.x, y: entry.y, dir: entry.dir, turn, wait: 0 }
        { cars: List.append(acc.cars, car), occ: set_bool(acc.occ, cell, Bool.True), next_id: acc.next_id + 1, turned: acc.turned }
    }
}

step : Model -> Model
step = |m| {
    t = m.tick
    moved = List.fold(m.cars, { cars: [], occ: occupancy(m.cars), exited: m.exited, exited_wait: m.exited_wait }, |acc, car| move_car(m.plans, t, acc, car))
    came = List.fold(RocList.range(0, 4), { cars: moved.cars, occ: moved.occ, next_id: m.next_id, turned: m.turned }, |acc, lane| arrive(m.seed, t, acc, lane))
    stepped = { ..m, tick: t + 1, cars: came.cars, next_id: came.next_id, exited: moved.exited, exited_wait: moved.exited_wait, turned: came.turned }
    ## Reaching the horizon banks the run into the campaign, once.
    if stepped.tick >= horizon and m.counted == Bool.False {
        final = score(stepped)
        { ..stepped, best: if final > m.best { final } else { m.best }, total: m.total + final, cities: m.cities + 1, counted: Bool.True, message: "" }
    } else {
        stepped
    }
}

## Advance up to n ticks, stopping at the horizon.
advance : Model, U64 -> Model
advance = |model, n| List.fold(RocList.range(0, n), model, |m, _k| if m.tick < horizon { step(m) } else { m })

## ---- input ---------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, ev| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, ev)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps, message: cap_res.notice }
    } else {
        m_cap = { ..m, refused_caps: cap_res.refused_caps }
        trimmed = Str.trim(ev)
        if Str.starts_with(trimmed, "difficulty ") {
            match Cohort.parse_difficulty(Str.drop_prefix(trimmed, "difficulty ")) {
                Ok(d) => { ..m_cap, difficulty: d, message: "Difficulty: ${d}" }
                Err(_) => m_cap
            }
        } else {
            { ..id_raw_update(m_cap, pid, ev), refused_caps: m_cap.refused_caps, difficulty: m_cap.difficulty }
        }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, _player, raw| {
    text = Str.trim(raw)
    if Str.contains(text, "{") {
        update_event(model, text)
    } else {
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        command = canonical(RocText.lowercase(List.get(args, 0) ?? ""))
        nums = List.map(List.drop_first(args, 1), |a| match U64.from_str(a) { Ok(v) => v Err(_) => 1000000 })
        arg = |k| List.get(nums, k) ?? 1000000
        count = List.len(args)
        running = model.tick < horizon
        if command == "tick" and count == 1 and running {
            advance(model, 1)
        } else if command == "tick" and count == 2 and running and arg(0) >= 1 and arg(0) <= horizon {
            advance(model, arg(0))
        } else if command == "run" and count == 1 and running {
            advance(model, horizon)
        } else if command == "plan" and count == 5 and running and arg(0) < 4 and arg(1) >= 1 and arg(1) <= 30 and arg(2) >= 1 and arg(2) <= 30 and arg(3) < arg(1) + arg(2) {
            set_plan(model, arg(0), { ns: arg(1), ew: arg(2), offset: arg(3) })
        } else if command == "hint" and count == 1 {
            { ..model, message: hint_text(model) }
        } else if command == "help" and count == 1 {
            { ..model, message: help_text }
        } else if command == "next" and count == 1 {
            next_city(model)
        } else if command == "reset" and count == 1 and model.tick > 0 {
            rerun(model)
        } else if command == "new" and count == 2 and arg(0) < 1000000 {
            init(arg(0))
        } else {
            model
        }
    }
}

help_text : Str
help_text = "help (?/help): tick [n] | run (to 400) | plan <0-3> <ns 1-30> <ew 1-30> <offset> | click intersection (left +ns, right +ew) | hint | next (city+1) | reset (same seed/plans) | new <seed>"

## Word aliases and the view's button labels, canonicalised to the one
## command each stands for. The typed `plan ...` command is unchanged.
canonical : Str -> Str
canonical = |word| {
    if word == "t" or word == "step" or word == "[tick]" {
        "tick"
    } else if word == "finish" or word == "[run]" {
        "run"
    } else if word == "h" or word == "[hint]" {
        "hint"
    } else if word == "?" or word == "[help]" {
        "help"
    } else if word == "n" or word == "next-city" or word == "[next]" {
        "next"
    } else if word == "restart" or word == "retry" or word == "[reset]" {
        "reset"
    } else if word == "p" {
        "plan"
    } else {
        word
    }
}

set_plan : Model, U64, Plan -> Model
set_plan = |model, k, plan| {
    if plan_of(model.plans, k) == plan {
        model
    } else {
        changed = match List.set(model.plans, k, plan) {
            Ok(next) => next
            Err(_) => model.plans
        }
        { ..model, plans: changed, message: "" }
    }
}

## A host tick advances one tick. A click on an intersection lengthens its
## street green (primary) or avenue green (secondary) by one tick, wrapping
## from 20 back to 1; the offset wraps to fit the new cycle.
update_event : Model, Str -> Model
update_event = |model, raw| match RocJson.decode(raw) {
    Ok(doc) => {
        if RocJson.get_string_or(doc, "cap", "") == "time.tick" {
            if model.tick < horizon { step(model) } else { model }
        } else {
            tap = Pointer.read(doc)
            button = tap.button
            valid = tap.release and (button == "primary" or button == "secondary")
            k = crossing_at(tap.x, tap.y)
            if valid and k < 4 and model.tick < horizon {
                p = plan_of(model.plans, k)
                ns = if button == "primary" { p.ns % 20 + 1 } else { p.ns }
                ew = if button == "secondary" { p.ew % 20 + 1 } else { p.ew }
                set_plan(model, k, { ns, ew, offset: p.offset % (ns + ew) })
            } else {
                model
            }
        }
    }
    Err(_) => model
}

## ---- scores and views ------------------------------------------------------------

## Average wait of the cars through, in tenths of a tick.
average_wait_tenths : Model -> U64
average_wait_tenths = |m| if m.exited == 0 { 0 } else { m.exited_wait * 10 / m.exited }

score : Model -> U64
score = |m| {
    gained = 10 * m.exited
    lost = 5 * m.turned + m.exited_wait / 10
    if gained > lost { gained - lost } else { 0 }
}

## ---- goal, grade, hint and congestion ------------------------------------------

## Total demand: arrivals per 100 ticks over the four roads.
demand_total : U64 -> U64
demand_total = |seed| List.fold(RocList.range(0, 4), 0, |acc, lane| acc + demand(seed, lane))

## Arrivals expected over the 400-tick horizon.
expected_arrivals : U64 -> U64
expected_arrivals = |seed| demand_total(seed) * horizon / 100

## The target score: 8.5 points per expected arrival (34 per unit of
## demand). A car through is worth 10 before wait and turn-away losses,
## so this asks for most of the demand moved with short waits.
goal_target : U64 -> U64
goal_target = |seed| demand_total(seed) * 34

won : Model -> Bool
won = |m| m.tick >= horizon and score(m) >= goal_target(m.seed)

## S at 105% of target, A (a win) at 100%, B at 90%, else C. "-" while
## the run is still going.
grade : Model -> Str
grade = |m| {
    target = goal_target(m.seed)
    points = score(m)
    if m.tick < horizon {
        "-"
    } else if points * 100 >= target * 105 {
        "S"
    } else if points >= target {
        "A"
    } else if points * 100 >= target * 90 {
        "B"
    } else {
        "C"
    }
}

progress_percent : Model -> U64
progress_percent = |m| m.tick * 100 / horizon

progress_bar : Model -> Str
progress_bar = |m| {
    filled = m.tick * 20 / horizon
    "${Str.join_with(List.repeat("#", filled), "")}${Str.join_with(List.repeat("-", 20 - filled), "")}"
}

## The demand-split plan for an intersection: a 16-tick cycle shared in
## proportion to the street and avenue demand crossing there, clamped
## to 3..13 a side, keeping the current offset. If that is already the
## plan, the offset shifts by 4 instead so the hint stays actionable.
hint_plan : Model, U64 -> Plan
hint_plan = |m, k| {
    avenue_lane = if k < 2 { 0 } else { 1 }
    street_lane = if k % 2 == 0 { 2 } else { 3 }
    avenue = demand(m.seed, avenue_lane)
    street = demand(m.seed, street_lane)
    raw = (16 * street + (avenue + street) / 2) / (avenue + street)
    ns = if raw < 3 { 3 } else if raw > 13 { 13 } else { raw }
    current = plan_of(m.plans, k)
    suggested = { ns, ew: 16 - ns, offset: current.offset % 16 }
    if suggested == current { { ..suggested, offset: (current.offset + 4) % 16 } } else { suggested }
}

## How far an intersection's street green sits from its demand split.
hint_mismatch : Model, U64 -> U64
hint_mismatch = |m, k| {
    current = plan_of(m.plans, k).ns
    suggested = hint_plan(m, k).ns
    if current > suggested { current - suggested } else { suggested - current }
}

## The worst-matched intersection; ties go to the lowest number.
hint_crossing : Model -> U64
hint_crossing = |m| List.fold(RocList.range(1, 4), 0, |best_k, k| if hint_mismatch(m, k) > hint_mismatch(m, best_k) { k } else { best_k })

## A concrete, copyable suggestion, e.g.
## "hint: #0 street 11 vs avenue 20/100 - try plan 0 6 10 0".
hint_text : Model -> Str
hint_text = |m| {
    k = hint_crossing(m)
    avenue_lane = if k < 2 { 0 } else { 1 }
    street_lane = if k % 2 == 0 { 2 } else { 3 }
    p = hint_plan(m, k)
    "hint: #${k.to_str()} street ${demand(m.seed, street_lane).to_str()} vs avenue ${demand(m.seed, avenue_lane).to_str()}/100 - try plan ${k.to_str()} ${p.ns.to_str()} ${p.ew.to_str()} ${p.offset.to_str()}"
}

## The direction a car will actually travel next, turning included.
travel_dir : Car -> U64
travel_dir = |car| {
    k = crossing_at(car.x, car.y)
    if k < 4 and k == car.turn { cross_dir(car.dir, car.x, car.y) } else { car.dir }
}

## A car is blocked when the cell ahead is occupied, or is an
## intersection showing red for its axis.
car_blocked : Model, Car -> Bool
car_blocked = |m, car| {
    dir = travel_dir(car)
    match ahead(car.x, car.y, dir) {
        Err(_) => Bool.False
        Ok(pos) => {
            occupied = List.len(List.keep_if(m.cars, |other| other.x == pos.x and other.y == pos.y)) > 0
            nk = crossing_at(pos.x, pos.y)
            vertical = dir == south or dir == north
            occupied or (nk < 4 and green_ns(m.plans, nk, m.tick) != vertical)
        }
    }
}

blocked_count : Model -> U64
blocked_count = |m| List.len(List.keep_if(m.cars, |car| car_blocked(m, car)))

## Entry cells currently occupied, where arrivals get turned away.
entries_blocked : Model -> U64
entries_blocked = |m| List.len(List.keep_if(entries, |entry| List.len(List.keep_if(m.cars, |car| car.x == entry.x and car.y == entry.y)) > 0))

## Congestion danger: arrivals are being turned away at a blocked entry,
## or ten or more cars are blocked at once (a gridlock forming).
danger : Model -> Bool
danger = |m| (m.turned > 0 and entries_blocked(m) > 0) or blocked_count(m) >= 10

danger_text : Model -> Str
danger_text = |m| {
    if m.turned > 0 and entries_blocked(m) > 0 {
        "DANGER: entries blocked, ${m.turned.to_str()} turned away - try hint, then plan"
    } else {
        "DANGER: ${blocked_count(m).to_str()} cars blocked (gridlock) - try hint, then plan"
    }
}

## A 32-bit FNV-1a hash of the counters, plans and cars, for replay checks.
state_hash : Model -> U64
state_hash = |m| {
    plan_numbers = List.fold(m.plans, [], |acc, p| List.concat(acc, [p.ns, p.ew, p.offset]))
    car_numbers = List.fold(m.cars, [], |acc, c| List.concat(acc, car_list(c)))
    numbers = List.concat(List.concat([m.tick, m.next_id, m.exited, m.exited_wait, m.turned], plan_numbers), car_numbers)
    List.fold(numbers, 2166136261, |h, n| U64.bitwise_xor(h, n % 4294967296) * 16777619 % 4294967296)
}

car_list : Car -> List(U64)
car_list = |c| [c.id, c.x, c.y, c.dir, c.turn, c.wait]

arrows : List(Str)
arrows = [">", "<", "v", "^"]

## The map: dots for road, | or - for the green axis at each intersection,
## arrows for cars.
rows_text : Model -> List(Str)
rows_text = |m| {
    cells = List.map(RocList.range(0, size * size), |i| {
        x = i % size
        y = i / size
        k = crossing_at(x, y)
        if k < 4 {
            if green_ns(m.plans, k, m.tick) { "|" } else { "-" }
        } else if is_road(x, y) {
            "."
        } else {
            " "
        }
    })
    drawn = List.fold(m.cars, cells, |acc, c| (List.set(acc, c.y * size + c.x, List.get(arrows, c.dir) ?? "?") ?? acc))
    List.map(RocList.range(0, size), |y| Str.join_with(List.sublist(drawn, { start: y * size, len: size }), ""))
}

status : Model -> Str
status = |m| if m.tick >= horizon { "finished" } else { "running" }

plan_text : Plan -> Str
plan_text = |p| "${p.ns.to_str()}/${p.ew.to_str()}+${p.offset.to_str()}"

view : Model -> Str
view = |m| {
    tenths = average_wait_tenths(m)
    target = goal_target(m.seed)
    head = "TRAFFIC FLOW seed=${m.seed.to_str()} tick=${m.tick.to_str()}/${horizon.to_str()} (${status(m)})"
    goal_line = "goal ${target.to_str()}  score ${score(m).to_str()} (${(score(m) * 100 / target).to_str()}%)  [${progress_bar(m)}] ${progress_percent(m).to_str()}%"
    banner = if m.tick < horizon {
        []
    } else if won(m) {
        ["*** WIN grade ${grade(m)} - score ${score(m).to_str()} beats goal ${target.to_str()} - next city? ***"]
    } else {
        ["*** SHORT grade ${grade(m)} - score ${score(m).to_str()} of goal ${target.to_str()} - hint + reset, or next ***"]
    }
    warning = if danger(m) { [danger_text(m)] } else { [] }
    note = if m.message == "" { [] } else { [m.message] }
    campaign = if m.cities == 0 { [] } else { ["campaign: ${m.cities.to_str()} cities  best ${m.best.to_str()}  total ${m.total.to_str()}"] }
    stats = "through ${m.exited.to_str()}  on the road ${List.len(m.cars).to_str()}  turned away ${m.turned.to_str()}  average wait ${(tenths / 10).to_str()}.${(tenths % 10).to_str()}  score ${score(m).to_str()}"
    plans = "plans (street/avenue+offset): ${Str.join_with(List.map_with_index(m.plans, |p, k| "#${k.to_str()} ${plan_text(p)}"), "  ")}"
    buttons = "[Tick] [Run] [Hint] [Next] [Reset] [Help]"
    help = "tick [n] run hint next reset new <seed> help/?; plan <0-3> <street> <avenue> <offset>"
    lines = List.concat(List.concat(List.concat([head, goal_line], rows_text(m)), banner), List.concat(warning, note))
    Str.join_with(List.concat(lines, List.concat(campaign, [stats, plans, buttons, help])), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## The simulation runs on the host's tick clock until the horizon.
wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |m| if m.tick < horizon { "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}" } else { "{}" }

numbers_json : List(U64) -> RocJson
numbers_json = |ns| RocJson.Array(List.map(ns, |n| RocJson.Number(n.to_str())))

plans_json : List(Plan) -> RocJson
plans_json = |plans| RocJson.Array(List.map(plans, |p| numbers_json([p.ns, p.ew, p.offset])))

cars_json : List(Car) -> RocJson
cars_json = |cars| RocJson.Array(List.map(cars, |c| numbers_json(car_list(c))))

## Declared actions for the host: buttons for the default-controls deck,
## a text action for the plan command (text box / Quake terminal). The
## typed commands and aliases stay canonical either way.
action_json : Str, Str, Str, Str -> RocJson
action_json = |id, label, command, kind| RocJson.Object([
    { key: "id", value: RocJson.String(id) },
    { key: "label", value: RocJson.String(label) },
    { key: "command", value: RocJson.String(command) },
    { key: "kind", value: RocJson.String(kind) },
])

actions_json : RocJson
actions_json = RocJson.Array([
    action_json("tick", "Tick", "tick", "button"),
    action_json("run", "Run", "run", "button"),
    action_json("hint", "Hint", "hint", "button"),
    action_json("next", "Next", "next", "button"),
    action_json("reset", "Reset", "reset", "button"),
    action_json("help", "Help", "help", "button"),
    action_json("plan", "Plan", "plan ", "text"),
])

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
id_raw_records = |m| RocJson.encode_or(
    RocJson.Object([
        { key: "app_id", value: RocJson.String("traffic-flow-sim") },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "tick", value: RocJson.Number(m.tick.to_str()) },
        { key: "horizon", value: RocJson.Number(horizon.to_str()) },
        { key: "status", value: RocJson.String(status(m)) },
        { key: "demand", value: numbers_json(List.map(RocList.range(0, 4), |lane| demand(m.seed, lane))) },
        { key: "plans", value: plans_json(m.plans) },
        { key: "green_ns", value: RocJson.Array(List.map(RocList.range(0, 4), |k| RocJson.Bool(green_ns(m.plans, k, m.tick)))) },
        { key: "cars", value: cars_json(m.cars) },
        { key: "through", value: RocJson.Number(m.exited.to_str()) },
        { key: "turned_away", value: RocJson.Number(m.turned.to_str()) },
        { key: "wait_total", value: RocJson.Number(m.exited_wait.to_str()) },
        { key: "average_wait_tenths", value: RocJson.Number(average_wait_tenths(m).to_str()) },
        { key: "score", value: RocJson.Number(score(m).to_str()) },
        { key: "goal_target", value: RocJson.Number(goal_target(m.seed).to_str()) },
        { key: "expected_arrivals", value: RocJson.Number(expected_arrivals(m.seed).to_str()) },
        { key: "progress_percent", value: RocJson.Number(progress_percent(m).to_str()) },
        { key: "grade", value: RocJson.String(grade(m)) },
        { key: "win", value: RocJson.Bool(won(m)) },
        { key: "best_score", value: RocJson.Number(m.best.to_str()) },
        { key: "total_score", value: RocJson.Number(m.total.to_str()) },
        { key: "cities_finished", value: RocJson.Number(m.cities.to_str()) },
        { key: "hint", value: RocJson.String(hint_text(m)) },
        { key: "message", value: RocJson.String(m.message) },
        { key: "danger", value: RocJson.Bool(danger(m)) },
        { key: "blocked_cars", value: RocJson.Number(blocked_count(m).to_str()) },
        { key: "entries_blocked", value: RocJson.Number(entries_blocked(m).to_str()) },
        { key: "actions", value: actions_json },
        { key: "hash", value: RocJson.Number(state_hash(m).to_str()) },
        { key: "rows", value: RocJson.from_strings(rows_text(m)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("traffic-flow-sim") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "score", value: RocJson.Number(score(m).to_str()) },
                { key: "goal_target", value: RocJson.Number(goal_target(m.seed).to_str()) },
                { key: "grade", value: RocJson.String(grade(m)) },
                { key: "win", value: RocJson.Bool(won(m)) },
                { key: "outcome", value: RocJson.String(if m.tick >= horizon { "finished" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("tick ${m.tick.to_str()}: ${m.exited.to_str()} cars through, ${m.turned.to_str()} turned away, score ${score(m).to_str()} of goal ${goal_target(m.seed).to_str()}") },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

## Version 2 adds the campaign and hint message. Version 1 snapshots
## still restore (campaign empty, no message); the state hash is
## unchanged, so a legacy hash still validates.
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
id_raw_snapshot = |m| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("2") },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "counters", value: numbers_json([m.tick, m.next_id, m.exited, m.exited_wait, m.turned]) },
        { key: "plans", value: plans_json(m.plans) },
        { key: "cars", value: cars_json(m.cars) },
        { key: "campaign", value: numbers_json([m.best, m.total, m.cities, if m.counted { 1 } else { 0 }]) },
        { key: "message", value: RocJson.String(m.message) },
        { key: "hash", value: RocJson.Number(state_hash(m).to_str()) },
    ]),
    "{}",
)

numbers_of : RocJson -> List(U64)
numbers_of = |json| match RocJson.as_array(json) {
    Ok(values) => List.map(values, number_value)
    Err(_) => []
}

lists_of : RocJson -> List(List(U64))
lists_of = |json| match RocJson.as_array(json) {
    Ok(values) => List.map(values, numbers_of)
    Err(_) => []
}

plan_from : List(U64) -> Plan
plan_from = |ns| { ns: List.get(ns, 0) ?? 0, ew: List.get(ns, 1) ?? 0, offset: List.get(ns, 2) ?? 0 }

car_from : List(U64) -> Car
car_from = |ns| { id: List.get(ns, 0) ?? 0, x: List.get(ns, 1) ?? 99, y: List.get(ns, 2) ?? 99, dir: List.get(ns, 3) ?? 9, turn: List.get(ns, 4) ?? 9, wait: List.get(ns, 5) ?? 0 }

valid_plan : List(U64) -> Bool
valid_plan = |ns| {
    p = plan_from(ns)
    List.len(ns) == 3 and p.ns >= 1 and p.ns <= 30 and p.ew >= 1 and p.ew <= 30 and p.offset < p.ns + p.ew
}

valid_car : List(U64) -> Bool
valid_car = |ns| {
    c = car_from(ns)
    List.len(ns) == 6 and c.x < size and c.y < size and is_road(c.x, c.y) and c.dir < 4 and c.turn <= 4
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        version = RocJson.get_number_u64_or(doc, "version", 0)
        counters = numbers_of(RocJson.get_or_null(doc, "counters"))
        plan_lists = lists_of(RocJson.get_or_null(doc, "plans"))
        car_lists = lists_of(RocJson.get_or_null(doc, "cars"))
        campaign = numbers_of(RocJson.get_or_null(doc, "campaign"))
        campaign_ok = (version == 1 and List.len(campaign) == 0) or (version == 2 and List.len(campaign) == 4 and (List.get(campaign, 3) ?? 9) <= 1)
        well_formed = campaign_ok and RocJson.has_number_u64(doc, "seed") and List.len(counters) == 5 and List.len(plan_lists) == 4 and List.all(plan_lists, valid_plan) and List.all(car_lists, valid_car)
        tick = List.get(counters, 0) ?? 0
        m = {
            seed: RocJson.get_number_u64_or(doc, "seed", 0),
            tick,
            cars: List.map(car_lists, car_from),
            next_id: List.get(counters, 1) ?? 0,
            exited: List.get(counters, 2) ?? 0,
            exited_wait: List.get(counters, 3) ?? 0,
            turned: List.get(counters, 4) ?? 0,
            plans: List.map(plan_lists, plan_from),
            best: List.get(campaign, 0) ?? 0,
            total: List.get(campaign, 1) ?? 0,
            cities: List.get(campaign, 2) ?? 0,
            ## A legacy finished run counts as already banked (its score
            ## is lost to the campaign, but it cannot bank twice).
            counted: if version == 2 { (List.get(campaign, 3) ?? 0) == 1 } else { tick >= horizon },
            message: RocJson.get_string_or(doc, "message", ""),
            difficulty: "normal",
            refused_caps: [],
        }
        if well_formed and m.tick <= horizon and state_hash(m) == RocJson.get_number_u64_or(doc, "hash", 0) { m } else { init(0) }
    }
    Err(_) => init(0)
}

## ---- helpers -------------------------------------------------------------------

set_bool : List(Bool), U64, Bool -> List(Bool)
set_bool = |list, i, v| match List.set(list, i, v) {
    Ok(next) => next
    Err(_) => list
}
number_value = |json| match RocJson.as_number(json) { Ok(text) => match U64.from_str(text) { Ok(n) => n Err(_) => 0 } Err(_) => 0 }

## ---- deterministic test oracle -------------------------------------------------

play : Model, List(Str) -> Model
play = |model, moves| List.fold(moves, model, |m, move| update(m, 0, move))

host_tick : Str
host_tick = "{\"cap\":\"time.tick\"}"

hash_at : U64, U64 -> U64
hash_at = |seed, ticks| state_hash(advance(init(seed), ticks))

## Demand and state hashes match an independent reference model of the
## same rules (the Python model this app was designed against).
expect List.map(RocList.range(0, 4), |lane| demand(0, lane)) == [20, 12, 11, 18]
expect List.map(RocList.range(0, 4), |lane| demand(1, lane)) == [9, 18, 16, 9]
expect hash_at(0, 0) == 169050975 and hash_at(0, 1) == 3438057459 and hash_at(0, 10) == 2445934663
expect hash_at(0, 50) == 4273628903 and hash_at(0, 400) == 2172142338
expect hash_at(1, 50) == 429895311 and hash_at(1, 400) == 3423369204
expect hash_at(2, 10) == 321269470 and hash_at(2, 400) == 3273939703
expect {
    m = advance(init(0), 400)
    m.exited == 226 and m.exited_wait == 1451 and m.turned == 6 and List.len(m.cars) == 11 and score(m) == 2085 and average_wait_tenths(m) == 64
}

## Signal plans change the result: a plan that starves the avenues at the
## first intersection moves fewer cars.
expect {
    m = play(init(0), ["plan 0 3 13 0", "plan 1 13 3 4", "run"])
    m.exited == 201 and m.exited_wait == 2152 and m.turned == 24 and score(m) == 1675 and state_hash(m) == 1033363613
}
expect {
    m = play(init(0), ["tick 30", "plan 0 3 13 0"])
    state_hash(m) == 4079463904
}

## A turning car enters on its green and leaves on the crossing road.
expect {
    base = init(0)
    m = { ..base, plans: List.repeat({ ns: 1, ew: 30, offset: 0 }, 4), cars: [{ id: 0, x: 2, y: 4, dir: east, turn: 0, wait: 0 }], next_id: 1 }
    after = advance(m, 3)
    List.keep_if(after.cars, |c| c.id == 0) == [{ id: 0, x: 4, y: 5, dir: south, turn: 4, wait: 0 }] and after.next_id == 3
}

## Cars never share a cell or leave the road, and every car that arrived
## is either through or still on the road.
expect {
    m = advance(init(2), 400)
    cells = List.map(m.cars, |c| c.y * size + c.x)
    distinct = List.all(m.cars, |c| List.len(List.keep_if(cells, |k| k == c.y * size + c.x)) == 1)
    distinct and List.all(m.cars, |c| is_road(c.x, c.y)) and m.next_id == m.exited + List.len(m.cars)
}

## The same seed and inputs give the same state; command and host ticks
## agree; the run stops at the horizon.
expect advance(init(5), 40) == advance(init(5), 40)
expect play(init(3), ["tick 3"]) == play(init(3), [host_tick, "tick", host_tick])
expect {
    m = play(init(1), ["run"])
    m.tick == horizon and status(m) == "finished" and play(m, ["tick", "tick 5", "run", "plan 0 5 5 0", host_tick]) == m and (wants(m) == "{}") and Str.contains(wants(init(1)), "time.tick:100")
}

## Reset reruns the same seed with the edited plans; new starts afresh.
expect {
    m = play(init(4), ["plan 2 5 9 3", "tick 30", "reset"])
    m.tick == 0 and m.cars == [] and plan_of(m.plans, 2) == { ns: 5, ew: 9, offset: 3 } and play(m, ["new 4"]) == init(4)
}

## Clicks on an intersection lengthen its street or avenue green.
expect {
    m = update(update(init(0), 0, Pointer.click("primary", 4, 4)), 0, Pointer.click("secondary", 10, 10))
    plan_of(m.plans, 0) == { ns: 9, ew: 8, offset: 0 } and plan_of(m.plans, 3) == { ns: 8, ew: 9, offset: 0 }
}
expect {
    m = play(init(0), ["plan 2 20 5 24"])
    wrapped = update(m, 0, Pointer.click("primary", 4, 10))
    plan_of(wrapped.plans, 2) == { ns: 1, ew: 5, offset: 0 }
}

## Illegal input leaves the state unchanged.
expect {
    m = advance(init(2), 7)
    List.all(["", "go", "tick 0", "tick 401", "plan 4 5 5 0", "plan 0 0 5 0", "plan 0 5 31 0", "plan 0 5 5 10", "plan 0 8 8 0", "plan 0 5 5", "new x", Pointer.click("primary", 5, 4), Pointer.click("middle", 4, 4), "{\"type\":\"pointer\",\"event\":\"press\",\"button\":\"primary\",\"x\":4,\"y\":4}", "{bad"], |bad| update(m, 0, bad) == m) and update(init(2), 0, "reset") == init(2)
}

## Snapshot and restore round-trip, and a restored run continues exactly.
expect {
    m = play(init(2), ["plan 1 6 10 2", "tick 77"])
    back = restore(snapshot(m))
    back == m and advance(back, 50) == advance(m, 50)
}
expect restore("{}") == init(0)
expect {
    m = advance(init(1), 20)
    doc = |h| RocJson.encode_or(
        RocJson.Object([
            { key: "version", value: RocJson.Number("1") },
            { key: "seed", value: RocJson.Number("1") },
            { key: "counters", value: numbers_json([m.tick, m.next_id, m.exited, m.exited_wait, m.turned]) },
            { key: "plans", value: plans_json(m.plans) },
            { key: "cars", value: cars_json(m.cars) },
            { key: "hash", value: RocJson.Number(h.to_str()) },
        ]),
        "{}",
    )
    restore(doc(state_hash(m) + 1)) == init(0) and restore(doc(state_hash(m))) == m
}

## The view draws the roads, the signals and the score line.
expect {
    v = view(init(0))
    Str.contains(v, "TRAFFIC FLOW seed=0 tick=0/400 (running)") and Str.contains(v, "....|.....|....") and Str.contains(v, "#0 8/8+0") and Str.contains(v, "score 0")
}

## The goal derives from seed demand: seed 0 demands 61 per 100 ticks,
## expects 244 arrivals, and targets 34*61 = 2074. Running to the
## horizon reaches a graded result (the default plans score 2085, a
## narrow A win) and banks it into the campaign.
expect demand_total(0) == 61 and expected_arrivals(0) == 244 and goal_target(0) == 2074 and grade(init(0)) == "-"
expect {
    m = play(init(0), ["run"])
    m.tick == horizon and won(m) and grade(m) == "A" and m.best == 2085 and m.total == 2085 and m.cities == 1 and Str.contains(view(m), "WIN grade A") and Str.contains(view(m), "goal 2074")
}
expect {
    base = init(0)
    grade({ ..base, tick: horizon, exited: 230 }) == "S" and grade({ ..base, tick: horizon, exited: 200 }) == "B" and grade({ ..base, tick: horizon, exited: 150 }) == "C"
}

## Next deals the seed+1 city, anytime, keeping plans and campaign;
## a mid-run exit banks nothing, and reset never banks a city twice.
expect {
    m = play(init(0), ["run", "next"])
    m.seed == 1 and m.tick == 0 and m.cars == [] and m.total == 2085 and m.best == 2085 and m.cities == 1 and goal_target(m.seed) == 1768
}
expect {
    m = play(init(0), ["plan 0 6 10 0", "tick 10", "next"])
    m.seed == 1 and plan_of(m.plans, 0) == { ns: 6, ew: 10, offset: 0 } and m.total == 0 and m.cities == 0
}
expect {
    m = play(init(0), ["run", "reset", "run"])
    m.cities == 1 and m.total == 2085
}

## The hint names the worst demand-matched intersection and a plan
## command the player can copy verbatim.
expect {
    m = play(init(0), ["hint"])
    m.message == "hint: #0 street 11 vs avenue 20/100 - try plan 0 6 10 0" and Str.contains(view(m), "plan 0 6 10 0") and plan_of(play(m, ["plan 0 6 10 0"]).plans, 0) == { ns: 6, ew: 10, offset: 0 }
}

## Aliases and button labels canonicalise to the same commands.
expect play(init(0), ["t 5"]) == play(init(0), ["tick 5"]) and play(init(0), ["step"]) == play(init(0), ["tick"])
expect play(init(0), ["[hint]"]) == play(init(0), ["hint"]) and play(init(0), ["h"]) == play(init(0), ["hint"])
expect play(init(0), ["n"]) == play(init(0), ["next"]) and play(init(0), ["[next]"]) == play(init(0), ["next"])
expect play(init(0), ["tick 5", "restart"]) == play(init(0), ["tick 5", "reset"]) and play(init(0), ["finish"]) == play(init(0), ["run"])
expect Str.contains(view(init(0)), "[Tick] [Run] [Hint] [Next] [Reset]")

## Congestion danger: a blocked entry with cars already turned away,
## or ten blocked cars, warns; a fresh city does not.
expect danger(init(0)) == Bool.False
expect {
    base = init(0)
    m = { ..base, turned: 2, cars: [{ id: 0, x: 0, y: 4, dir: east, turn: 4, wait: 0 }], next_id: 1 }
    danger(m) and entries_blocked(m) == 1 and Str.contains(view(m), "DANGER")
}
expect {
    base = init(0)
    queue = List.map(RocList.range(0, 11), |x| { id: x, x, y: 4, dir: east, turn: 4, wait: 0 })
    m = { ..base, cars: queue, next_id: 11 }
    blocked_count(m) >= 10 and danger(m)
}

## Snapshot version 2 round-trips the campaign and message; the
## version 1 document above (no campaign/message) still restores.
expect {
    m = play(init(0), ["hint", "tick 5"])
    restore(snapshot(m)) == m
}
expect {
    m = play(init(0), ["run", "next", "hint"])
    back = restore(snapshot(m))
    back == m and back.total == 2085 and back.cities == 1
}

# Oracle: help, ?, and [help] display accurate guidance without mutating
# simulation state or state_hash (mid-run and post-horizon), and round-trip.
expect {
    mid = play(init(0), ["plan 0 6 10 0", "tick 12"])
    h1 = update(mid, 1, "help")
    h2 = update(mid, 1, "?")
    h3 = update(mid, 1, "[help]")
    done = play(init(0), ["run"])
    hd = update(done, 1, "help")
    h1 == h2
    and h2 == h3
    and h1.message == help_text
    and state_hash(h1) == state_hash(mid)
    and h1.tick == mid.tick
    and h1.cars == mid.cars
    and h1.plans == mid.plans
    and restore(snapshot(h1)) == h1
    and hd.message == help_text
    and state_hash(hd) == state_hash(done)
    and Str.contains(view(h1), "help (?/help):")
    and Str.contains(view(h1), "[Help]")
    and Str.contains(records(init(0)), "\"id\":\"help\"")
}

# Oracle: OptionalCap refusal suppresses time.tick in wants and degrades cleanly without crashing.
expect {
    active = init(0)
    refused = update(active, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":false,\"error\":\"cap_denied\"}")
    granted = update(refused, 0, "{\"cap\":\"subscription\",\"spec\":\"time.tick:100\",\"ok\":true}")
    Str.contains(wants(active), "time.tick")
        and wants(refused) == "{}"
        and OptionalCap.is_refused(refused.refused_caps, "time.tick")
        and Str.contains(wants(granted), "time.tick")
}

# Oracle: Dynamic Cohort difficulty changes records() cohort fields.
expect {
    m_norm = init(0)
    m_hard = update(m_norm, 1, "difficulty hard")
    m_easy = update(m_norm, 1, "difficulty easy")
    Str.contains(records(m_norm), "\"board_variant\":\"diff:normal\"")
        and Str.contains(records(m_hard), "\"board_variant\":\"diff:hard\"")
        and Str.contains(records(m_hard), "\"score_multiplier_pct\":150")
        and Str.contains(records(m_easy), "\"board_variant\":\"diff:easy\"")
        and Str.contains(records(m_easy), "\"score_multiplier_pct\":75")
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
