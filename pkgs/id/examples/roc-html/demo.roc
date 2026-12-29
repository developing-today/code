app [program] {
    pf: platform "./platform.roc",
    lib: "../roc-world/package.roc",
}

import lib.Ui

# ABI reference: targets `./platform.roc` and `../roc-world/package.roc`,
# implementing the 8-callback Plaza ABI v1 in `../roc-world/ABI.md`
# (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`,
# `restore`) with semantic `Ui` JSON output and total `restore` fallback.
# ABI drift-audit note: all 8 callbacks (`init`, `update`, `view`, `layout`,
# `records`, `wants`, `snapshot`, `restore`) match `pkgs/id/examples/roc-html/platform.roc`
# and `pkgs/id/examples/roc-world/package.roc` verbatim; sibling ABI contracts live in
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-stdio/platform.roc` (Refs #20792, Refs #20785).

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
            "roc-html Demo",
            Ui.page("roc-html", [
                Ui.heading(1, "roc-html native semantic app"),
                Ui.text("Count: ${m.count.to_str()}"),
                Ui.link("/next", "Next"),
            ]),
            [Ui.action("inc", "inc", "Increment")],
        ),
    )

layout : Model, U64, U64 -> Str
layout = |m, _w, _h| view(m)

records : Model -> Str
records = |m| "{\"platform\":\"roc-html\",\"count\":${m.count.to_str()}}"

wants : Model -> Str
wants = |_m| "{}"

snapshot : Model -> Str
snapshot = |m| m.count.to_str()

restore : Str -> Model
restore = |_s| { count: 0 }

expect update(init(0), 1, "inc").count == 1
expect Str.contains(view(init(0)), "\"kind\":\"semantic\"")
