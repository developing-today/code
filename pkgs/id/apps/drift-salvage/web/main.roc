# ABI contract: Web Wasm ABI v1 (import-free wasm32) specified in
# `../../../examples/roc-web-wasm/ABI.md` and hosted by
# `../../../examples/roc-web-wasm/platform.roc`, binding the 8-callback
# `Game.program` record (`../game/main.roc`) with `Model : Game.State`.
# Distinct from `../../../examples/roc-world/ABI.md` (Plaza ABI v1)
# and `../../../examples/roc-stdio/platform.roc` (native x64musl stdio).

app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
