app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    core: "../core/main.roc",
}

import core.App

# Thin `roc-world` entrypoint for `image-viewer`.

Model : App.State

program = App.program
