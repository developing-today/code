app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Browser WASM entrypoint; the same pure game module drives both hosts.
Model : Game.State
program = Game.program
