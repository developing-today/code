app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Thin `roc-world` entrypoint for Light Trails.
# All game logic lives in `../game/Game.roc`.
# ABI drift audit (Refs #20792, Refs #20785): verified aligned with
# `pkgs/id/examples/roc-world/platform.roc` (`[Model : model] for program`)
# and Plaza guest ABI v1 (`pkgs/id/examples/roc-world/ABI.md`).

Model : Game.State

program = Game.program
