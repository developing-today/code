## Native host conformance probe. The trusted test restores the exact wants
## document. Keep pulling until the last verified result arrives.
app [program] { pf: platform "../platform.roc" }

Model := { text : Str }

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |_seed| { text: "{}" }

update : Model, U64, Str -> Model
update = |model, pid, event| if pid == 0 and Str.contains(event, "\"done\":true") { text: event } else model

view : Model -> Str
view = |_model| ""

layout : Model, U64, U64 -> Str
layout = |_model, _w, _h| ""

records : Model -> Str
records = |model| model.text

wants : Model -> Str
wants = |model| if Str.contains(model.text, "\"requests\"") model.text else "{}"

snapshot : Model -> Str
snapshot = |model| model.text

restore : Str -> Model
restore = |text| { text: text }
