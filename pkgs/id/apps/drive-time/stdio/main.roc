# ABI.md drift audit (2026-12-26T20:13:28Z, base d48a93739a57): verified `program = App.stdio_program`
# (`{ init : U64 -> Model, update : Model, Str -> Model, view : Model -> Str }`)
# against `pkgs/id/examples/roc-stdio/platform.roc` (`roc_init`, `roc_update`, `roc_view`);
# zero platform-binding or ABI drift (Refs #20792, Refs #20785).

app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.stdio_program
