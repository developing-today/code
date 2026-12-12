import lib.RocJson

Pos : { depth : U64, slot : U64 }

WorkOrder : {
    id : U64,
    stair : Str,
    priority : U64,
    ready : Bool,
    completed : Bool,
}

Model : {
    stage : U64,
    stars : U64,
    moves : U64,
    mined : U64,
    lights : U64,
    worker : Pos,
    stair_01 : Bool,
    stair_12 : Bool,
    basalt_initial : U64,
    basalt_available : U64,
    basalt_spent : U64,
    work_orders : List(WorkOrder),
    next_order_id : U64,
    clock : U64,
    outcome : Str,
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

initial : Model
initial = {
    stage: 1,
    stars: 0,
    moves: 0,
    mined: 0,
    lights: 0,
    worker: { depth: 0, slot: 0 },
    stair_01: Bool.False,
    stair_12: Bool.False,
    basalt_initial: 2,
    basalt_available: 2,
    basalt_spent: 0,
    work_orders: [],
    next_order_id: 0,
    clock: 0,
    outcome: "ready",
}

init : U64 -> Model
init = |_seed| initial

update : Model, U64, Str -> Model
update = |model, pid, event|
    if pid == 0 {
        model
    } else {
        match RocJson.decode(event) {
            Err(_) => { ..model, outcome: "refused" }
            Ok(doc) => {
                kind = string_field(doc, "kind")
                if kind == "Retry" {
                    start(model.stage, model.stars)
                } else if kind == "Descend" {
                    descend(model)
                } else {
                    next = action(model, kind, doc)
                    if next.moves < 1000000000 and (next.worker != model.worker or next.clock != model.clock or next.work_orders != model.work_orders or next.basalt_spent != model.basalt_spent or next.mined != model.mined) {
                        { ..next, moves: next.moves + 1 }
                    } else {
                        next
                    }
                }
            }
        }
    }

action : Model, Str, RocJson -> Model
action = |model, kind, doc|
    if kind == "Harvest" {
        harvest(model)
    } else if kind == "Light" {
        light(model)
    } else if kind == "Move" {
        move_to(model, { depth: u64_field(doc, "depth"), slot: u64_field(doc, "slot") })
    } else if kind == "OrderStair" {
        order_stair(model, doc)
    } else if kind == "ReadyOrder" {
        ready_order(model, u64_field(doc, "order_id"))
    } else if kind == "Step" {
        manual_step(model)
    } else {
        { ..model, outcome: "refused" }
    }

# The tutorial keeps the original fixed ledger. Later districts begin with
# one block. Mining the entrance seam alone guarantees both stairs and
# the first light can be built, even if the player lights it first.
start : U64, U64 -> Model
start = |stage, stars| {
    blocks = if stage == 1 { 2 } else { 1 }
    { ..initial, stage: stage, stars: stars, basalt_initial: blocks, basalt_available: blocks, outcome: "retry" }
}

width : U64 -> U64
width = |stage|
    if stage == 1 { 2 } else if stage < 7 { stage + 2 } else { 8 }

beacons : U64 -> U64
beacons = |stage|
    if stage == 1 { 0 } else if stage <= 3 { 1 } else if stage <= 6 { 2 } else { 3 }

exit_slot : U64 -> U64
exit_slot = |stage|
    if stage <= 2 or stage % 2 == 0 { width(stage) - 1 } else { 0 }

# Position each seam away from the outside exits, and beacons at least
# one room from the seam. The bottom light sits opposite the exit.
seam : U64, U64 -> U64
seam = |stage, depth| if stage < 2 { 0 } else { 1 + ((stage - 2) * 5 + depth * (stage + 1)) % (width(stage) - 2) }

beacon : U64, U64 -> U64
beacon = |stage, depth|
    if stage < 2 {
        0
    } else if depth == 2 {
        if exit_slot(stage) == 0 { width(stage) - 1 } else { 0 }
    } else {
        (seam(stage, depth) + 2 + (stage - 2) % (width(stage) - 2)) % width(stage)
    }

bit : U64 -> U64
bit = |depth| if depth == 0 { 1 } else if depth == 1 { 2 } else { 4 }

marked : U64, U64 -> Bool
marked = |mask, depth| mask % (bit(depth) * 2) >= bit(depth)

count_marks : U64 -> U64
count_marks = |mask|
    List.fold([0, 1, 2], 0, |n, d| if marked(mask, d) { n + 1 } else { n })

harvest : Model -> Model
harvest = |model| {
    d = model.worker.depth
    if model.stage == 1 or marked(model.mined, d) or model.worker.slot != seam(model.stage, d) {
        { ..model, outcome: "no-mine" }
    } else {
        {
            ..model,
            mined: model.mined + bit(d),
            basalt_initial: model.basalt_initial + 2,
            basalt_available: model.basalt_available + 2,
            outcome: "harvested",
        }
    }
}

light : Model -> Model
light = |model| {
    d = model.worker.depth
    if d >= beacons(model.stage) or marked(model.lights, d) or model.worker.slot != beacon(model.stage, d) {
        { ..model, outcome: "no-beacon" }
    } else if model.basalt_available == 0 {
        { ..model, outcome: "unaffordable" }
    } else {
        {
            ..model,
            lights: model.lights + bit(d),
            basalt_spent: model.basalt_spent + 1,
            basalt_available: model.basalt_available - 1,
            outcome: "lit",
        }
    }
}

cleared : Model -> Bool
cleared = |model|
    model.worker.depth == 2 and model.worker.slot == exit_slot(model.stage) and count_marks(model.lights) == beacons(model.stage)

# Par follows one guaranteed route. Mine on the first two occupied
# floors, lighting each in turn. Other routes may save extra moves.
distance : U64, U64 -> U64
distance = |a, b| if a > b { a - b } else { b - a }

par : U64 -> U64
par = |stage|
    if stage == 1 {
        7
    } else {
        top = beacon(stage, 0)
        cost = 8 + seam(stage, 0) + distance(seam(stage, 0), top)
        if beacons(stage) == 1 {
            cost + distance(top, exit_slot(stage))
        } else {
            middle = beacon(stage, 1)
            subtotal = cost + 2 + distance(top, seam(stage, 1)) + distance(seam(stage, 1), middle)
            if beacons(stage) == 2 {
                subtotal + distance(middle, exit_slot(stage))
            } else {
                subtotal + 1 + distance(middle, beacon(stage, 2)) + distance(beacon(stage, 2), exit_slot(stage))
            }
        }
    }

earned : Model -> U64
earned = |model| if model.moves <= par(model.stage) { 2 } else { 1 }

descend : Model -> Model
descend = |model|
    if !cleared(model) {
        { ..model, outcome: "locked" }
    } else if model.stage == 12 {
        { ..model, outcome: "complete" }
    } else {
        next = start(model.stage + 1, model.stars + earned(model))
        { ..next, outcome: "descended" }
    }

move_to : Model, Pos -> Model
move_to = |model, target|
    if target.depth > 2 or target.slot >= width(model.stage) {
        { ..model, outcome: "unknown-room" }
    } else if target == model.worker {
        { ..model, outcome: "stayed" }
    } else if target.depth == model.worker.depth {
        if adjacent_slot(target.slot, model.worker.slot) {
            { ..model, worker: target, outcome: "moved" }
        } else {
            { ..model, outcome: "blocked" }
        }
    } else {
        cross_01 =
            (model.worker.depth == 0 and target.depth == 1)
            or (model.worker.depth == 1 and target.depth == 0)
        cross_12 =
            (model.worker.depth == 1 and target.depth == 2)
            or (model.worker.depth == 2 and target.depth == 1)
        stair_open =
            if cross_01 {
                model.stair_01
            } else if cross_12 {
                model.stair_12
            } else {
                Bool.False
            }
        if !cross_01 and !cross_12 {
            { ..model, outcome: "isolated-room" }
        } else if target.slot != model.worker.slot {
            { ..model, outcome: "blocked" }
        } else if !stair_open {
            { ..model, outcome: "isolated-room" }
        } else {
            { ..model, worker: target, outcome: "moved" }
        }
    }

order_stair : Model, RocJson -> Model
order_stair = |model, doc| {
    stair = string_field(doc, "stair")
    known = stair == "stair_01" or stair == "stair_12"
    already_ordered = List.any(model.work_orders, |order| order.stair == stair)
    already_built = stair_is_built(model, stair)
    if !known or already_ordered or already_built {
        { ..model, outcome: "refused" }
    } else {
        order = {
            id: model.next_order_id,
            stair: stair,
            priority: u64_field(doc, "priority"),
            ready: bool_field(doc, "ready"),
            completed: Bool.False,
        }
        {
            ..model,
            work_orders: List.append(model.work_orders, order),
            next_order_id: model.next_order_id + 1,
            outcome: "order-queued",
        }
    }
}

ready_order : Model, U64 -> Model
ready_order = |model, order_id| {
    exists = List.any(model.work_orders, |order| order.id == order_id and !order.completed)
    if !exists {
        { ..model, outcome: "refused" }
    } else {
        {
            ..model,
            work_orders: List.map(model.work_orders, |order|
                if order.id == order_id { { ..order, ready: Bool.True } } else { order }
            ),
            outcome: "order-ready",
        }
    }
}

manual_step : Model -> Model
manual_step = |model| {
    selected = select_ready_order(model.work_orders)
    advanced = { ..model, clock: if model.clock < 1000000000 { model.clock + 1 } else { model.clock } }
    if !selected.ready {
        { ..advanced, outcome: "stepped-idle" }
    } else if advanced.basalt_available < 1 {
        { ..advanced, outcome: "unaffordable" }
    } else if stair_is_built(advanced, selected.stair) {
        { ..advanced, work_orders: complete_order(advanced.work_orders, selected.id), outcome: "stair-already-built" }
    } else {
        {
            ..advanced,
            stair_01: if selected.stair == "stair_01" { Bool.True } else { advanced.stair_01 },
            stair_12: if selected.stair == "stair_12" { Bool.True } else { advanced.stair_12 },
            basalt_available: advanced.basalt_available - 1,
            basalt_spent: advanced.basalt_spent + 1,
            work_orders: complete_order(advanced.work_orders, selected.id),
            outcome: "built-stair",
        }
    }
}

select_ready_order : List(WorkOrder) -> WorkOrder
select_ready_order = |orders|
    List.fold(orders, { id: 0, stair: "", priority: 0, ready: Bool.False, completed: Bool.False }, |best, order|
        if order.ready and !order.completed and (
            !best.ready
            or order.priority < best.priority
            or (order.priority == best.priority and order.id < best.id)
        ) {
            order
        } else {
            best
        }
    )

complete_order : List(WorkOrder), U64 -> List(WorkOrder)
complete_order = |orders, order_id|
    List.map(orders, |order|
        if order.id == order_id { { ..order, ready: Bool.False, completed: Bool.True } } else { order }
    )

stair_is_built : Model, Str -> Bool
stair_is_built = |model, stair|
    if stair == "stair_01" { model.stair_01 } else if stair == "stair_12" { model.stair_12 } else { Bool.False }

adjacent_slot : U64, U64 -> Bool
adjacent_slot = |a, b| (a + 1 == b) or (b + 1 == a)

field : RocJson, Str -> RocJson
field = |value, key|
    match RocJson.get(value, key) {
        Ok(found) => found
        Err(_) => RocJson.Null
    }

string_field : RocJson, Str -> Str
string_field = |value, key|
    match RocJson.as_string(field(value, key)) {
        Ok(text) => text
        Err(_) => ""
    }

bool_field : RocJson, Str -> Bool
bool_field = |value, key|
    match RocJson.as_bool(field(value, key)) {
        Ok(found) => found
        Err(_) => Bool.False
    }

u64_field : RocJson, Str -> U64
u64_field = |value, key|
    match RocJson.as_number(field(value, key)) {
        Ok(text) =>
            match U64.from_str(text) {
                Ok(number) => number
                Err(_) => 255
            }
        Err(_) => 255
    }

view : Model -> Str
view = |model| "Basalt Borough — depth ${model.worker.depth.to_str()} room ${model.worker.slot.to_str()} (${model.outcome})"

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

sites : Model, Bool -> Str
sites = |model, show_mines|
    Str.join_with(List.map([0, 1, 2], |d|
        if show_mines {
            if model.stage == 1 or marked(model.mined, d) { "-1" } else { seam(model.stage, d).to_str() }
        } else if d >= beacons(model.stage) or marked(model.lights, d) {
            "-1"
        } else {
            beacon(model.stage, d).to_str()
        }
    ), ",")

records : Model -> Str
records = |model| {
    stage = model.stage
    clear = if cleared(model) { "true" } else { "false" }
    mines = sites(model, Bool.True)
    locations = sites(model, Bool.False)
    # The map and ledger are projections of the simulation, including queued
    # stairs. The host never needs to replay actions to guess their state.
    link_01 = stair_status(model, "stair_01")
    link_12 = stair_status(model, "stair_12")
    "{\"stage\":${stage.to_str()},\"width\":${width(stage).to_str()},\"exit\":${exit_slot(stage).to_str()},\"beacons\":${beacons(stage).to_str()},\"lit\":${count_marks(model.lights).to_str()},\"moves\":${model.moves.to_str()},\"par\":${par(stage).to_str()},\"stars\":${model.stars.to_str()},\"clear\":${clear},\"mines\":[${mines}],\"targets\":[${locations}],\"worker\":{\"depth\":${model.worker.depth.to_str()},\"slot\":${model.worker.slot.to_str()}},\"outcome\":\"${model.outcome}\",\"clock\":${model.clock.to_str()},\"basalt_available\":${model.basalt_available.to_str()},\"basalt_spent\":${model.basalt_spent.to_str()},\"stair_01\":\"${link_01}\",\"stair_12\":\"${link_12}\"}"
}

stair_status : Model, Str -> Str
stair_status = |model, stair|
    if stair_is_built(model, stair) {
        "built"
    } else if List.any(model.work_orders, |order| order.stair == stair and order.ready and !order.completed) {
        "queued"
    } else if List.any(model.work_orders, |order| order.stair == stair and !order.completed) {
        "waiting"
    } else {
        "closed"
    }

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| {
    orders = Str.join_with(List.map(model.work_orders, |order| {
        status = if order.completed { "built" } else if order.ready { "queued" } else { "waiting" }
        "{\"stair\":\"${order.stair}\",\"priority\":${order.priority.to_str()},\"status\":\"${status}\"}"
    }), ",")
    "{\"version\":1,\"stage\":${model.stage.to_str()},\"stars\":${model.stars.to_str()},\"depth\":${model.worker.depth.to_str()},\"slot\":${model.worker.slot.to_str()},\"moves\":${model.moves.to_str()},\"mined\":${model.mined.to_str()},\"lights\":${model.lights.to_str()},\"clock\":${model.clock.to_str()},\"outcome\":\"${model.outcome}\",\"orders\":[${orders}]}"
}

# Rebuild orders in insertion order, keeping priorities and readiness.
# Never accept a balance, an unlocked stair, or a generated map from disk.
restore_order : Model, RocJson -> Model
restore_order = |model, doc| {
    status = string_field(doc, "status")
    built = status == "built"
    stair = string_field(doc, "stair")
    order = {
        id: model.next_order_id,
        stair: stair,
        priority: u64_field(doc, "priority"),
        ready: status == "queued",
        completed: built,
    }
    if (stair != "stair_01" and stair != "stair_12") or List.any(model.work_orders, |item| item.stair == stair) {
        model
    } else {
        {
            ..model,
            work_orders: List.append(model.work_orders, order),
            next_order_id: model.next_order_id + 1,
            stair_01: model.stair_01 or (built and stair == "stair_01"),
            stair_12: model.stair_12 or (built and stair == "stair_12"),
            basalt_spent: if built { model.basalt_spent + 1 } else { model.basalt_spent },
        }
    }
}

known_outcome : Str -> Bool
known_outcome = |text|
    List.any([
        "ready", "retry", "refused", "stayed", "moved", "blocked", "unknown-room", "isolated-room",
        "order-queued", "order-ready", "stepped-idle", "unaffordable", "stair-already-built",
        "built-stair", "harvested", "lit", "no-mine", "no-beacon", "locked", "descended", "complete",
    ], |item| item == text)

restore : Str -> Model
restore = |text|
    if Str.count_utf8_bytes(text) > 512 {
        initial
    } else {
        match RocJson.decode(text) {
            Err(_) => initial
            Ok(doc) => {
                stage = u64_field(doc, "stage")
                stars = u64_field(doc, "stars")
                if stage < 1 or stage > 12 or stars < stage - 1 or stars > 2 * (stage - 1) {
                    initial
                } else {
                    candidate = rebuild(start(stage, stars), doc)
                    if snapshot(candidate) == text { candidate } else { initial }
                }
            }
        }
    }

rebuild : Model, RocJson -> Model
rebuild = |base, doc| {
    model = match field(doc, "orders") {
        RocJson.Array(entries) => List.fold(entries, base, restore_order)
        _ => base
    }
    mined = u64_field(doc, "mined")
    lights = u64_field(doc, "lights")
    moves = u64_field(doc, "moves")
    clock = u64_field(doc, "clock")
    depth = u64_field(doc, "depth")
    slot = u64_field(doc, "slot")
    outcome = string_field(doc, "outcome")
    supply = model.basalt_initial + 2 * count_marks(mined)
    spent = model.basalt_spent + count_marks(lights)
    inaccessible = List.any([0, 1, 2], |d| {
        visited = depth == d or marked(mined, d) or marked(lights, d)
        visited and ((d > 0 and !model.stair_01) or (d > 1 and !model.stair_12))
    })
    if mined > 7 or lights > 7 or (model.stage == 1 and mined != 0)
        or List.any([0, 1, 2], |d| marked(lights, d) and d >= beacons(model.stage))
        or depth > 2 or slot >= width(model.stage) or inaccessible or spent > supply
        or moves > 1000000000 or clock > moves or clock < model.basalt_spent or !known_outcome(outcome) {
        initial
    } else {
        {
            ..model,
            worker: { depth: depth, slot: slot },
            mined: mined,
            lights: lights,
            moves: moves,
            clock: clock,
            outcome: outcome,
            basalt_initial: supply,
            basalt_available: supply - spent,
            basalt_spent: spent,
        }
    }
}

# A cross-depth Move must fail before a stair connects the two rooms.
isolated_move = update(initial, 1, "{\"kind\":\"Move\",\"depth\":1,\"slot\":0}")
expect isolated_move.outcome == "isolated-room" and isolated_move.worker == initial.worker

# Rooms on one depth share a corridor, so a neighboring room is reachable.
corridor_move = update(initial, 1, "{\"kind\":\"Move\",\"depth\":0,\"slot\":1}")
expect corridor_move.outcome == "moved" and corridor_move.worker.slot == 1

# A completed stair link permits the matching vertical move.
open_stair = { ..initial, stair_01: Bool.True }
connected_move = update(open_stair, 1, "{\"kind\":\"Move\",\"depth\":1,\"slot\":0}")
expect connected_move.outcome == "moved" and connected_move.worker.depth == 1

# A queued ready order builds one stair, spends one block, and preserves the ledger invariant.
order_tie_12 = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_12\",\"priority\":4,\"ready\":true}")
order_tie_01 = update(order_tie_12, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":4,\"ready\":true}")
tie_step_1 = update(order_tie_01, 1, "{\"kind\":\"Step\"}")
tie_step_2 = update(tie_step_1, 1, "{\"kind\":\"Step\"}")
expect order_tie_12.outcome == "order-queued" and order_tie_01.outcome == "order-queued"
expect tie_step_1.stair_12 == Bool.True and tie_step_1.stair_01 == Bool.False and tie_step_1.clock == 1
expect tie_step_1.basalt_available == 1 and tie_step_1.basalt_spent == 1 and tie_step_1.basalt_available + tie_step_1.basalt_spent == tie_step_1.basalt_initial
expect tie_step_2.stair_12 == Bool.True and tie_step_2.stair_01 == Bool.True and tie_step_2.clock == 2
expect tie_step_2.basalt_available == 0 and tie_step_2.basalt_spent == 2 and tie_step_2.basalt_available + tie_step_2.basalt_spent == tie_step_2.basalt_initial

# Numeric priority precedes insertion order: a later low-numbered order runs first.
priority_12 = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_12\",\"priority\":9,\"ready\":true}")
priority_01 = update(priority_12, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":2,\"ready\":true}")
priority_step = update(priority_01, 1, "{\"kind\":\"Step\"}")
expect priority_step.stair_01 == Bool.True and priority_step.stair_12 == Bool.False

# Unready orders wait without spending; readiness then permits one manual step.
unready_order = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":1,\"ready\":false}")
unready_step = update(unready_order, 1, "{\"kind\":\"Step\"}")
readied_order = update(unready_step, 1, "{\"kind\":\"ReadyOrder\",\"order_id\":0}")
ready_step = update(readied_order, 1, "{\"kind\":\"Step\"}")
expect unready_step.stair_01 == Bool.False and unready_step.basalt_available == 2 and unready_step.basalt_spent == 0 and unready_step.clock == 1
expect ready_step.stair_01 == Bool.True and ready_step.basalt_available + ready_step.basalt_spent == ready_step.basalt_initial

# Invalid stair orders and unaffordable ready orders never change links or ledger.
rejected_order = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_02\",\"priority\":1,\"ready\":true}")
no_basalt = { ..initial, basalt_available: 0, basalt_spent: 2 }
unaffordable_order = update(no_basalt, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":1,\"ready\":true}")
unaffordable_step = update(unaffordable_order, 1, "{\"kind\":\"Step\"}")
expect rejected_order.outcome == "refused" and List.len(rejected_order.work_orders) == 0
expect rejected_order.stair_01 == Bool.False and rejected_order.stair_12 == Bool.False
expect rejected_order.basalt_available == 2 and rejected_order.basalt_spent == 0
expect unaffordable_step.outcome == "unaffordable" and unaffordable_step.stair_01 == Bool.False
expect unaffordable_step.basalt_available == 0 and unaffordable_step.basalt_spent == 2 and unaffordable_step.basalt_available + unaffordable_step.basalt_spent == unaffordable_step.basalt_initial

# Property oracle: every prefix of a generated priority/readiness scenario
# preserves the fixed supply, and each Step spends zero or one block.
expect List.all([0, 1, 2, 9, 255], |priority| {
    List.all([Bool.False, Bool.True], |is_ready| {
        first = {
            ..initial,
            work_orders: [
                { id: 0, stair: "stair_12", priority: priority, ready: is_ready, completed: Bool.False },
                { id: 1, stair: "stair_01", priority: 2, ready: Bool.True, completed: Bool.False },
            ],
            next_order_id: 2,
        }
        final = List.fold([0, 1, 2, 3], { state: first, valid: Bool.True }, |acc, _index| {
            next = manual_step(acc.state)
            {
                state: next,
                valid: acc.valid
                    and next.basalt_available + next.basalt_spent == initial.basalt_initial
                    and next.basalt_spent >= acc.state.basalt_spent
                    and next.basalt_spent <= acc.state.basalt_spent + 1,
            }
        })
        final.valid
    })
})

# Campaign oracle: stage one still permits the original route. A fresh
# seam pays exactly once and a lit beacon cannot consume a second block.
tutorial_exit = move_to(move_to(move_to(tie_step_2, { depth: 1, slot: 0 }), { depth: 2, slot: 0 }), { depth: 2, slot: 1 })
district = descend(tutorial_exit)
first_mine = move_to(district, { depth: 0, slot: 1 })
first_haul = harvest(first_mine)
first_beacon = move_to(move_to(first_haul, { depth: 0, slot: 2 }), { depth: 0, slot: 3 })
first_light = light(first_beacon)
expect cleared(tutorial_exit) and district.stage == 2 and district.stars == 2 and district.basalt_available == 1
expect first_haul.basalt_available == 3 and harvest(first_haul).basalt_available == 3
expect first_light.basalt_available == 2 and light(first_light).basalt_available == 2 and descend(first_light).stage == 2

# Snapshot oracle: a fresh guest must preserve the exact queue order,
# resource ledger and next selected order. Invalid layouts reset.
expect restore(snapshot(order_tie_01)) == order_tie_01
expect update(restore(snapshot(order_tie_01)), 1, "{\"kind\":\"Step\"}") == tie_step_1
expect restore(snapshot(unready_order)) == unready_order
expect restore(snapshot(first_light)) == first_light
expect restore(snapshot({ ..district, worker: { depth: 2, slot: 0 } })) == initial
expect restore(snapshot({ ..district, mined: 8 })) == initial
expect restore(snapshot({ ..district, lights: 2 })) == initial
expect restore(snapshot({ ..district, stars: 99 })) == initial
expect restore(Str.repeat("x", 513)) == initial

# Generated-site oracle: every marked room is in bounds, the seam and
# beacon differ, and the bottom exit never overlaps either one.
expect List.all([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], |stage|
    List.all([0, 1, 2], |d|
        seam(stage, d) < width(stage) and beacon(stage, d) < width(stage)
            and seam(stage, d) != beacon(stage, d)
            and (d != 2 or (exit_slot(stage) != seam(stage, d) and exit_slot(stage) != beacon(stage, d)))
    )
)
