# ABI drift audit (2026-12-28T21:06:40Z, base 97bb2e6f403f): binds the
# 8-callback Plaza world platform in pkgs/id/examples/roc-world/platform.roc
# (Plaza guest ABI v1, pkgs/id/examples/roc-world/ABI.md) and delegates to
# pkgs/id/apps/shutter-nine/game/main.roc via Game.program; zero custom host
# FFI shims or drift against pkgs/id/examples/roc-web-wasm/ABI.md or
# pkgs/id/examples/roc-stdio/platform.roc. (Refs #20792, Refs #20785)
app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
