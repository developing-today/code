import lib.RocJson

Pos : { depth : U64, slot : U64 }

Model : {
    worker : Pos,
    stair_01 : Bool,
    stair_12 : Bool,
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
