# ABI scope: native `x64musl` stdio entrypoint binding
# `../../../examples/roc-stdio/platform.roc` (3-callback `roc_init`,
# `roc_update`, `roc_view` ABI hosted by
# `../../../examples/roc-stdio/host/src/stdio_host.zig`). Distinct from
# the Plaza Wasm32 `plaza_*` (`../../../examples/roc-world/ABI.md`) and
# browser Wasm32 `web_*` (`../../../examples/roc-web-wasm/ABI.md`)
# contracts.

app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
