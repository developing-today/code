# ABI contract: Plaza guest ABI v1 (Wasm32) specified in
# `../../../examples/roc-world/ABI.md` and hosted by
# `../../../examples/roc-world/platform.roc`, binding the 8-callback
# `Game.program` record (`../game/main.roc`) with `Model : Game.State`.
# Distinct from `../../../examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1)
# and `../../../examples/roc-stdio/platform.roc` (native x64musl stdio).

app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Thin `roc-world` entrypoint for Mancala.
# All game logic lives in `../game/Game.roc`.

Model : Game.State

program = Game.program
