# ABI boundary note: binds `app [program]` (`Model : App.State`, `program = App.program`)
# to `pkgs/id/examples/roc-world/platform.roc`, which implements Plaza guest ABI v1
# (`pkgs/id/examples/roc-world/ABI.md`, `roc_init`..`roc_restore` -> 16 `plaza_*` exports).
app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
