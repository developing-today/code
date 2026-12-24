# ABI scope: native `x64musl` stdio entrypoint binding
# `../../../examples/roc-stdio/platform.roc` (3-callback stdio ABI:
# `roc_init`, `roc_update`, `roc_view`). Does not target the Wasm32
# `plaza_*` (`../../../examples/roc-world/ABI.md`) or `web_*`
# (`../../../examples/roc-web-wasm/ABI.md`) guest contracts.

app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.stdio_program
