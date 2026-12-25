app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

# ABI reference: binds `App.stdio_program` (`../core/main.roc`) against
# `../../roc-stdio/platform.roc` (native `x64musl` 3-callback stdio ABI;
# peer to `../program/main.roc` targeting `../../roc-world/ABI.md`).

Model : App.State

program = App.stdio_program
