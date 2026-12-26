# ABI contract: native x64musl 3-callback stdio platform (`roc_init`, `roc_update`,
# `roc_view`) defined in `../../../examples/roc-stdio/platform.roc`, binding
# `Game.stdio_program` from `../game/main.roc`. Distinct from the Wasm32 guest
# contracts in `../../../examples/roc-world/ABI.md` (Plaza ABI v1) and
# `../../../examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1).

app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game
Model : Game.State
program = Game.stdio_program
