# ABI drift audit (2026-12-28T22:19:01Z, base e05b7143e314): binds the
# 3-callback native x64musl stdio platform in
# pkgs/id/examples/roc-stdio/platform.roc (roc_init, roc_update, roc_view)
# and delegates to pkgs/id/apps/hearts/core/main.roc via App.stdio_program.
# Distinct from Wasm contracts in pkgs/id/examples/roc-world/ABI.md and
# pkgs/id/examples/roc-web-wasm/ABI.md; zero custom host FFI shims or drift. (Refs #20792, Refs #20785)
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.stdio_program
