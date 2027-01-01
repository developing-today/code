app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

# ABI.md Boundary Note (2026-12-31, Run 213):
# - Audited against `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
#   `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
#   and `pkgs/id/examples/roc-stdio/platform.roc`.
# - Thin Roc web entrypoint binding `roc-web-wasm/platform.roc` and exposing `[program]`;
#   delegates state and logic to `game.Game` with zero ABI/platform binding drift.
# - Refs #20792, Refs #20785.
import game.Game

Model : Game.State

program = Game.program
