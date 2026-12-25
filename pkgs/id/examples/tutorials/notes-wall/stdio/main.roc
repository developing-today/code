# ABI boundary: binds ../../../roc-stdio/platform.roc (3-callback native x64musl
# stdio ABI: roc_init, roc_update, roc_view); does not target Wasm32 exports in
# ../../../roc-world/ABI.md (`plaza_*`, v1) or ../../../roc-web-wasm/ABI.md (`web_*`, v1).
app [program] {
    pf: platform "../../../roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.stdio_program
