app [program] {
    pf: platform "../../../roc-world/platform.roc",
    core: "../core/main.roc",
}

import core.App

# ABI reference: binds `../core/main.roc` (`App.program`) onto
# `../../../roc-world/platform.roc`, implementing the 8-callback Plaza
# ABI v1 in `../../../roc-world/ABI.md` (16 `plaza_*` exports + linear
# `memory`, `plaza_abi_version() -> 1`).

Model : App.State

program = App.program
