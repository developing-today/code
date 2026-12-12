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
            Ok(doc) =>
                if string_field(doc, "kind") == "Move" {
                    move_to(model, { depth: u64_field(doc, "depth"), slot: u64_field(doc, "slot") })
                } else {
                    { ..model, outcome: "refused" }
                }
        }
    }

move_to : Model, Pos -> Model
move_to = |model, target|
    if target.depth > 2 or target.slot > 1 {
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

records : Model -> Str
records = |model|
    "{\"worker\":{\"depth\":${model.worker.depth.to_str()},\"slot\":${model.worker.slot.to_str()}},\"outcome\":\"${model.outcome}\"}"

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |_model| "{}"

restore : Str -> Model
restore = |_text| initial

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
expect tie_step_1.stair_12 == Bool.True and tie_step_1.stair_01 == Bool.False
expect tie_step_1.basalt_available == 1 and tie_step_1.basalt_spent == 1 and tie_step_1.basalt_available + tie_step_1.basalt_spent == tie_step_1.basalt_initial
expect tie_step_2.stair_12 == Bool.True and tie_step_2.stair_01 == Bool.True
expect tie_step_2.basalt_available == 0 and tie_step_2.basalt_spent == 2 and tie_step_2.basalt_available + tie_step_2.basalt_spent == tie_step_2.basalt_initial

# Numeric priority precedes insertion order: a later low-numbered order runs first.
priority_12 = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_12\",\"priority\":9,\"ready\":true}")
priority_01 = update(priority_12, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":2,\"ready\":true}")
priority_step = update(priority_01, 1, "{\"kind\":\"Step\"}")
expect priority_step.stair_01 == Bool.True and priority_step.stair_12 == Bool.False

# Unready orders wait without spending; readiness then permits one manual step.
unready_order = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":1,\"ready\":false}")
unready_step = update(unready_order, 1, "{\"kind\":\"Step\"}")
ready_order = update(unready_step, 1, "{\"kind\":\"ReadyOrder\",\"order_id\":0}")
ready_step = update(ready_order, 1, "{\"kind\":\"Step\"}")
expect unready_step.stair_01 == Bool.False and unready_step.basalt_available == 2 and unready_step.basalt_spent == 0
expect ready_step.stair_01 == Bool.True and ready_step.basalt_available + ready_step.basalt_spent == ready_step.basalt_initial

# Invalid stair orders and unaffordable ready orders never change links or ledger.
rejected_order = update(initial, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_02\",\"priority\":1,\"ready\":true}")
no_basalt = { ..initial, basalt_available: 0, basalt_spent: 2 }
unaffordable_order = update(no_basalt, 1, "{\"kind\":\"OrderStair\",\"stair\":\"stair_01\",\"priority\":1,\"ready\":true}")
unaffordable_step = update(unaffordable_order, 1, "{\"kind\":\"Step\"}")
expect rejected_order.outcome == "refused" and List.len(rejected_order.work_orders) == 0
expect rejected_order.basalt_available == 2 and rejected_order.basalt_spent == 0
expect unaffordable_step.outcome == "unaffordable" and unaffordable_step.stair_01 == Bool.False
expect unaffordable_step.basalt_available == 0 and unaffordable_step.basalt_spent == 2 and unaffordable_step.basalt_available + unaffordable_step.basalt_spent == unaffordable_step.basalt_initial
