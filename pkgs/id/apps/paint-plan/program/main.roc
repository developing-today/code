app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
