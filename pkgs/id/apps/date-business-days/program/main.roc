# ABI.md drift audit (Run 269, 2027-01-02T10:29:24Z, base c00e21e2750b):
# Binds `examples/roc-world/platform.roc` (8-callback Plaza ABI v1 / 16 `plaza_*`
# Wasm exports, `Model : App.State`, `program = App.program`).
# Verified all relative paths and zero ABI drift (Refs #20792, Refs #20785).
app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
