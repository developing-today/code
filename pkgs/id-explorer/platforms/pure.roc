app [program] { pf: platform "../../id/examples/roc-world/platform-pure.roc" }

Model : { count : U64 }

program = { init, update, view, layout, records, snapshot, restore }

init : U64 -> Model
init = |seed| { count: seed }

update : Model, U64, Str -> Model
update = |m, _pid, event| if event == "inc" { { count: m.count + 1 } } else { m }

view : Model -> Str
view = |m| "Count: ${m.count.to_str()}"

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

records : Model -> Str
records = |m| "{\"count\":${m.count.to_str()}}"

snapshot : Model -> Str
snapshot = |m| m.count.to_str()

restore : Str -> Model
restore = |text| match U64.from_str(text) {
    Ok(value) => init(value)
    Err(_) => init(0)
}

expect snapshot(update(init(0), 1, "inc")) == "1"
