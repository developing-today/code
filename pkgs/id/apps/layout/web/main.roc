app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.App

# Thin `roc-web-wasm` entrypoint for `layout` (pure empty `wants`).

Model : App.State

program = App.program
