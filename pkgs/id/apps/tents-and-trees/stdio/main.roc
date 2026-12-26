# ABI contract: native x64musl 3-callback stdio platform (`roc_init`, `roc_update`,
# `roc_view`) defined in `../../../examples/roc-stdio/platform.roc`, adapting
# `Game.program` (`../game/main.roc`) via `Inspect.stdio` from
# `../../../packages/id-midway-kit/package.roc`. Distinct from the Wasm32 guest
# contracts in `../../../examples/roc-world/ABI.md` (Plaza ABI v1) and
# `../../../examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1).

app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
