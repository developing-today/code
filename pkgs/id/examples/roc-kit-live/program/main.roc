app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    core: "../core/main.roc",
}

import core.App

# ABI reference: targets `../../roc-world/platform.roc` (`../../roc-world/ABI.md`,
# 16 `plaza_*` exports + linear `memory`, `plaza_abi_version() -> 1`) via
# `App.program` from `../core/main.roc`.

Model : App.State

program = App.program
