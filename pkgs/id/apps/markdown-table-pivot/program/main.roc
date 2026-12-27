# ABI.md drift audit (2026-12-26): binds `pkgs/id/examples/roc-world/platform.roc`
# (Plaza guest ABI v1; `pkgs/id/examples/roc-world/ABI.md`) via `App.program` in
# `pkgs/id/apps/markdown-table-pivot/core/App.roc` (all 8 callbacks aligned: init,
# update, view, layout, records, wants, snapshot, restore); zero ABI drift detected.
app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    core: "../core/main.roc",
}

import core.App

Model : App.State

program = App.program
