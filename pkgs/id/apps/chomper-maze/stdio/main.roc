app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : { state : Game.State, inspect : Bool }

program = Game.stdio_program
