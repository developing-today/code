# ABI boundary note: binds `app [program]` (`Model : App.State`, `program = App.stdio_program`)
# to `pkgs/id/examples/roc-stdio/platform.roc` (3-callback native `x64musl` stdio ABI:
# `roc_init`, `roc_update`, `roc_view`), distinct from `pkgs/id/examples/roc-world/ABI.md`.
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.stdio_program
