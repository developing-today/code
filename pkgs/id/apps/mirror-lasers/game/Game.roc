## Pure optics state. Tile codes and coordinates are versioned by snapshot().
Model : { seed : U64, cells : List(U64), tick : U64 }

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

## The seed changes the initial optics, but never introduces host randomness.
init : U64 -> Model
init = |seed| { seed: seed, cells: [], tick: 0 }

## TODO: the splitter branch from the source must reach crystal 21.
lit_targets : Model -> List(U64)
lit_targets = |_model| []

update : Model, U64, Str -> Model
update = |model, _player, _event| model

view : Model -> Str
view = |_model| ""

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

records : Model -> Str
records = |_model| "{}"

wants : Model -> Str
wants = |_model| "{}"

snapshot : Model -> Str
snapshot = |model| "${model.seed.to_str()}:${model.tick.to_str()}"

restore : Str -> Model
restore = |_snapshot| init(0)

## Oracle: the fixed seed-zero splitter branch lights crystal cell 21.
expect lit_targets(init(0)) == [21]
