app [program] {
    pf: platform "./platform.roc",
    lib: "../roc-world/package.roc",
}

import lib.Ui

## ABI contract: binds ./platform.roc (8-callback Plaza program over
## ../roc-world/targets/ host artifacts) and ../roc-world/package.roc (Ui).
## See ../roc-world/ABI.md for Plaza ABI v1 exports, utf8-text-v1
## snapshot/restore journal-trim probe invariants, and paired profile getters.

Model : { count : U64 }

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |seed| { count: seed }

update : Model, U64, Str -> Model
update = |m, _pid, ev| if ev == "inc" { count: m.count + 1 } else m

view : Model -> Str
view = |m|
    Ui.render_json(
        Ui.doc(
            "roc-gemini Demo",
            Ui.page("roc-gemini", [
                Ui.heading(1, "roc-gemini native semantic app"),
                Ui.text("Count: ${m.count.to_str()}"),
                Ui.link("/next", "Next"),
            ]),
            [Ui.action("inc", "inc", "Increment")],
        ),
    )

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

records : Model -> Str
records = |m| "{\"platform\":\"roc-gemini\",\"count\":${m.count.to_str()}}"

wants : Model -> Str
wants = |_m| "{}"

snapshot : Model -> Str
snapshot = |m| m.count.to_str()

restore : Str -> Model
restore = |_s| { count: 0 }

expect update(init(0), 1, "inc").count == 1
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
