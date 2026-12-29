# Browser wasm32 entrypoint for `roc-kit-live` targeting ../../roc-web-wasm/ABI.md
# (`web_*` ABI v1: 8-callback `App.program` and `web_wants` tick subscription).
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
