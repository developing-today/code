app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

# Thin `roc-stdio` line-oriented entrypoint for `image-viewer` (zero 0x1B bytes).

Model : App.State

program = App.stdio_program
