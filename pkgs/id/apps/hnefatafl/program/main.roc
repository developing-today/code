app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

# The deterministic rules core is shared by the future web and stdio adapters.
Model : Game.State

program = Game.program
