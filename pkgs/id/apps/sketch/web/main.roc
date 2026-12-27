# ABI drift audit (2026-12-27): thin `roc-web-wasm` app entrypoint binding `Model : App.State`
# and `program = App.program` against `pkgs/id/examples/roc-web-wasm/platform.roc` (8 pure
# `program` callbacks bridged via `roc_*` symbols and 14 `web_*` exports per
# `pkgs/id/examples/roc-web-wasm/ABI.md`); zero ABI drift observed (Refs #20792, Refs #20785).
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
