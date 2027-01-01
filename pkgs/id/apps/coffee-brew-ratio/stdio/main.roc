app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.stdio_program
# ABI boundary note (Refs #20792, Refs #20785): Roc stdio entrypoint targeting
# `pkgs/id/examples/roc-stdio/platform.roc` (native `x64musl` 3-callback
# `roc_init`/`roc_update`/`roc_view` ABI) via `App.stdio_program`; distinct
# from the Wasm32 guest contracts in `pkgs/id/examples/roc-world/ABI.md`
# (`pkgs/id/examples/roc-world/platform.roc`) and `pkgs/id/examples/roc-web-wasm/ABI.md`
# (`pkgs/id/examples/roc-web-wasm/platform.roc`), with no direct C/WASM FFI shims.
