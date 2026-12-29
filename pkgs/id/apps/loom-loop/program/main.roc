app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# ID-world entrypoint. Game rules and replayable state live in game/Game.roc.
Model : Game.State
program = Game.program
