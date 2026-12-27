app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Thin `roc-web-wasm` entrypoint for Paddle Ball.
# All game logic lives in `../game/Game.roc`.

Model : Game.State

program = Game.program
