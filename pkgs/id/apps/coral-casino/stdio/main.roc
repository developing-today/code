# ABI.md drift audit (2026-12-27, base 79eb3608bed2):
# Audited against pkgs/id/examples/roc-stdio/platform.roc and
# pkgs/id/examples/roc-world/ABI.md.
# Pure Roc app [program] binding roc-stdio/platform.roc,
# ../game/main.roc, and id-midway-kit; zero FFI or host ABI shims.
# Status: zero ABI drift (Refs #20792, Refs #20785).
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
