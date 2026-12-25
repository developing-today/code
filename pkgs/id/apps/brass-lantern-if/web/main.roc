# ABI scope: browser Wasm32 entrypoint binding
# `../../../examples/roc-web-wasm/platform.roc` (import-free `web_*`
# contract in `../../../examples/roc-web-wasm/ABI.md`). Distinct from
# the Plaza Wasm32 `plaza_*` (`../../../examples/roc-world/ABI.md`) and
# native `x64musl` stdio (`../../../examples/roc-stdio/platform.roc`)
# contracts.

app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
