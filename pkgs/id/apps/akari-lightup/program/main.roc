# ABI.md drift audit (Run 118, 2026-12-27T03:05:58Z, base_sha c5d3918d0492): verified
# `pf: platform "../../../examples/roc-world/platform.roc"` binding with
# `Model : Game.State` and 8-callback `Game.program` (`init`, `update`, `view`,
# `layout`, `records`, `wants`, `snapshot`, `restore`) against
# `pkgs/id/apps/akari-lightup/game/Game.roc`, `pkgs/id/examples/roc-world/platform.roc`,
# and `pkgs/id/examples/roc-world/ABI.md`; zero drift.
# Refs #20792, Refs #20785
app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game
Model : Game.State
program = Game.program
