import lib.RocJson
import lib.Pointer
import lib.RocText
import lib.RocList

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
init = |seed| { seed: seed, tick: 0, cars: [], next_id: 0, exited: 0, exited_wait: 0, turned: 0, plans: List.repeat(default_plan, 4) }

## The run with the same seed and plans, from tick 0.
rerun : Model -> Model
rerun = |m| {
    fresh = init(m.seed)
    { ..fresh, plans: m.plans }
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
    { ..m, tick: t + 1, cars: came.cars, next_id: came.next_id, exited: moved.exited, exited_wait: moved.exited_wait, turned: came.turned }
}

## Advance up to n ticks, stopping at the horizon.
advance : Model, U64 -> Model
advance = |model, n| List.fold(RocList.range(0, n), model, |m, _k| if m.tick < horizon { step(m) } else { m })

## ---- input ---------------------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _player, raw| {
    text = Str.trim(raw)
    if Str.contains(text, "{") {
        update_event(model, text)
    } else {
        args = List.keep_if(Str.split_on(text, " "), |part| part != "")
        command = RocText.lowercase(List.get(args, 0) ?? "")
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
        } else if command == "step" and count == 1 and running {
            advance(model, 1)
        } else if command == "finish" and count == 1 and running {
            advance(model, horizon)
        } else if command == "next" and count == 1 {
            { ..init(model.seed + 1), plans: model.plans }
        } else if command == "reset" and count == 1 and model.tick > 0 {
            rerun(model)
        } else if command == "new" and count == 2 and arg(0) < 1000000 {
            init(arg(0))
        } else {
            model
        }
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
        { ..model, plans: changed }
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
    head = "TRAFFIC FLOW seed=${m.seed.to_str()} tick=${m.tick.to_str()}/${horizon.to_str()} (${status(m)})"
    stats = "through ${m.exited.to_str()}  on the road ${List.len(m.cars).to_str()}  turned away ${m.turned.to_str()}  average wait ${(tenths / 10).to_str()}.${(tenths % 10).to_str()}  score ${score(m).to_str()}"
    plans = "plans (street/avenue+offset): ${Str.join_with(List.map_with_index(m.plans, |p, k| "#${k.to_str()} ${plan_text(p)}"), "  ")}"
    help = "tick [n], run, plan <0-3> <street 1-30> <avenue 1-30> <offset>, reset, new <seed>"
    buttons = "[Step step] [Tick10 tick 10] [Finish finish] [Next next] [Reset reset]"
    grade = if score(m) >= 2000 { "S" } else if score(m) >= 1700 { "A" } else if score(m) >= 1400 { "B" } else { "C" }
    danger = if m.tick >= horizon { "Finished: grade ${grade} (S at 2000). Next keeps your plans in a new city." } else if m.turned >= 5 { "DANGER: ${m.turned.to_str()} arrivals turned away - entries are jammed, retime the signals!" } else if List.len(m.cars) >= 18 { "DANGER: congestion - ${List.len(m.cars).to_str()} cars on the road." } else { "Goal: move as many cars as you can in 400 ticks (grade S at 2000)." }
    Str.join_with(List.concat(List.concat([head], rows_text(m)), [stats, plans, danger, buttons, help]), "\n")
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

## The simulation runs on the host's tick clock until the horizon.
wants : Model -> Str
wants = |m| if m.tick < horizon { "{\"v\":1,\"subscribe\":[\"time.tick:100\"],\"requests\":[]}" } else { "{\"v\":1,\"subscribe\":[],\"requests\":[]}" }

numbers_json : List(U64) -> RocJson
numbers_json = |ns| RocJson.Array(List.map(ns, |n| RocJson.Number(n.to_str())))

plans_json : List(Plan) -> RocJson
plans_json = |plans| RocJson.Array(List.map(plans, |p| numbers_json([p.ns, p.ew, p.offset])))

cars_json : List(Car) -> RocJson
cars_json = |cars| RocJson.Array(List.map(cars, |c| numbers_json(car_list(c))))

records : Model -> Str
records = |m| RocJson.encode_or(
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
        { key: "hash", value: RocJson.Number(state_hash(m).to_str()) },
        { key: "rows", value: RocJson.from_strings(rows_text(m)) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("traffic-flow-sim") },
                { key: "result_kind", value: RocJson.String("score") },
                { key: "players", value: RocJson.Array([RocJson.String("player")]) },
                { key: "score", value: RocJson.Number(score(m).to_str()) },
                { key: "outcome", value: RocJson.String(if m.tick >= horizon { "finished" } else { "in_progress" }) },
                { key: "summary", value: RocJson.String("tick ${m.tick.to_str()}: ${m.exited.to_str()} cars through, ${m.turned.to_str()} turned away, score ${score(m).to_str()}") },
            ]),
        },
    ]),
    "{}",
)

## ---- snapshot and restore ------------------------------------------------------

snapshot : Model -> Str
snapshot = |m| RocJson.encode_or(
    RocJson.Object([
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(m.seed.to_str()) },
        { key: "counters", value: numbers_json([m.tick, m.next_id, m.exited, m.exited_wait, m.turned]) },
        { key: "plans", value: plans_json(m.plans) },
        { key: "cars", value: cars_json(m.cars) },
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
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        counters = numbers_of(RocJson.get_or_null(doc, "counters"))
        plan_lists = lists_of(RocJson.get_or_null(doc, "plans"))
        car_lists = lists_of(RocJson.get_or_null(doc, "cars"))
        well_formed = RocJson.get_number_u64_or(doc, "version", 0) == 1 and RocJson.has_number_u64(doc, "seed") and List.len(counters) == 5 and List.len(plan_lists) == 4 and List.all(plan_lists, valid_plan) and List.all(car_lists, valid_car)
        m = {
            seed: RocJson.get_number_u64_or(doc, "seed", 0),
            tick: List.get(counters, 0) ?? 0,
            cars: List.map(car_lists, car_from),
            next_id: List.get(counters, 1) ?? 0,
            exited: List.get(counters, 2) ?? 0,
            exited_wait: List.get(counters, 3) ?? 0,
            turned: List.get(counters, 4) ?? 0,
            plans: List.map(plan_lists, plan_from),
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
    m.tick == horizon and status(m) == "finished" and play(m, ["tick", "tick 5", "run", "plan 0 5 5 0", host_tick]) == m and Str.contains(wants(m), "[]") and Str.contains(wants(init(1)), "time.tick:100")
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

## Lane SW: step/finish aliases, next city keeping plans, grade/buttons.
expect play(init(0), ["step"]) == play(init(0), ["tick"])
expect play(init(0), ["finish"]) == play(init(0), ["run"])
expect {
    m = play(init(0), ["plan 0 3 13 0", "tick 30", "next"])
    m.seed == 1 and m.tick == 0 and plan_of(m.plans, 0) == { ns: 3, ew: 13, offset: 0 }
}
expect Str.contains(view(play(init(0), ["run"])), "grade S") and Str.contains(view(init(0)), "[Next next]")
