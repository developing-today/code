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
update = |model, pid, _event|
    if pid == 0 { model } else { { ..model, outcome: "refused" } }

view : Model -> Str
view = |_model| "Basalt Borough"

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |_model| "{}"

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |_model| "{}"

restore : Str -> Model
restore = |_text| initial

# Failing-first oracle: a worker cannot enter depth 1 until its stair is built.
isolated_move = update(initial, 1, "{\"kind\":\"Move\",\"depth\":1,\"slot\":0}")
expect isolated_move.outcome == "isolated-room" and isolated_move.worker == initial.worker
