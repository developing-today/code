# ABI drift-audit note: `app [program]` web-wasm entrypoint targeting
# `pkgs/id/examples/roc-web-wasm/platform.roc` and delegating to
# `pkgs/id/apps/twelve-bridges/game/main.roc` with zero signature drift.
# Authoritative Roc/WASM host ABI contracts live in `pkgs/id/examples/roc-web-wasm/ABI.md`,
# `pkgs/id/examples/roc-web-wasm/platform.roc`, `pkgs/id/examples/roc-world/ABI.md`,
# `pkgs/id/examples/roc-world/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`
# (Refs #20792, Refs #20785).
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
