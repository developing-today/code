app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    core: "../core/main.roc",
}

# ABI.md Boundary Note (2026-12-31, Run 217):
# - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
#   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
#   and `pkgs/id/examples/roc-stdio/platform.roc`.
# - Thin Roc app entrypoint binding `roc-world/platform.roc` and exposing `[program]`;
#   delegates state and logic to `core.App` with zero ABI/platform binding drift.
# - Refs #20792, Refs #20785.
import core.App

Model : App.State

program = App.program
