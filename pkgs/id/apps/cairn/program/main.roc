# ABI.md drift audit (2026-12-27, base 79eb3608bed2):
# Audited against pkgs/id/examples/roc-world/ABI.md and
# pkgs/id/examples/roc-world/platform.roc.
# Pure Roc app [program] binding roc-world/platform.roc and
# ../game/main.roc; zero FFI exports or Roc host ABI shims.
# Status: zero ABI drift (Refs #20792, Refs #20785).
app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
