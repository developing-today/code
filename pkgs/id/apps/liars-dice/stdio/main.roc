# ABI scope: this stdio entrypoint binds `../../../examples/roc-stdio/platform.roc`
# (backed by `../../../examples/roc-stdio/host/src/stdio_host.zig`), not the
# world-sandbox ABI (`../../../examples/roc-world/ABI.md`) or the browser WASM ABI
# (`../../../examples/roc-web-wasm/ABI.md`).

app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.stdio_program
