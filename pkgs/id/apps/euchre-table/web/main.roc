# ABI scope: this web entrypoint binds `../../../examples/roc-web-wasm/platform.roc`
# (browser WASM ABI documented in `../../../examples/roc-web-wasm/ABI.md`), not the
# world-sandbox ABI (`../../../examples/roc-world/ABI.md`) or the stdio platform
# (`../../../examples/roc-stdio/platform.roc`).

app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
