## Reference semantic world app targeting `./platform.roc` + `../roc-world/package.roc`.
##
## ABI contract (`../roc-world/ABI.md`): implements the eight-hook world
## program record (`init`, `update`, `view`, `layout`, `records`, `wants`,
## `snapshot`, `restore`), returning a `lib.Ui` (`Ui.render_json`) document
## for the telnet presenter.
app [program] {
    pf: platform "./platform.roc",
    lib: "../roc-world/package.roc",
}

import lib.Ui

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
            "roc-telnet Demo",
            Ui.page("roc-telnet", [
                Ui.heading(1, "roc-telnet native semantic app"),
                Ui.text("Count: ${m.count.to_str()}"),
                Ui.link("/next", "Next"),
            ]),
            [Ui.action("inc", "inc", "Increment")],
        ),
    )

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

records : Model -> Str
records = |m| "{\"platform\":\"roc-telnet\",\"count\":${m.count.to_str()}}"

wants : Model -> Str
wants = |_m| "{}"

snapshot : Model -> Str
snapshot = |m| m.count.to_str()

restore : Str -> Model
restore = |_s| { count: 0 }

expect update(init(0), 1, "inc").count == 1
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
