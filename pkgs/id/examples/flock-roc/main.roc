app [program] {
    pf: platform "../roc-stdio/platform.roc",
    core: "core/main.roc",
}

import core.Flight

Model := { tick : U64, mode : Str }

program = { init, update, view }

init : U64 -> Model
init = |_display| { tick: 0, mode: "migrate" }

update : Model, Str -> Model
update = |model, command| {
    next_mode = match command {
        "migrate" => "migrate"
        "scatter" => "scatter"
        "regroup" => "regroup"
        "glide" => "glide"
        _ => model.mode
    }
    { tick: model.tick + 1, mode: next_mode }
}

view : Model -> Str
view = |model| Flight.line(model.tick, model.mode)
