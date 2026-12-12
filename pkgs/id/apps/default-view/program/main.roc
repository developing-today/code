app [program] {
    pf: platform "../../../examples/roc-world/platform-pure.roc",
    core: "../core/main.roc",
}

import core.App

# Thin PURE `roc-world` entrypoint for `default-view`.
# Compiles against `platform-pure.roc` — zero `RocCap`, zero `plaza_wants`.

Model : App.State

program = App.program_pure
