app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
# ABI boundary note (Refs #20792, Refs #20785): Roc stdio entrypoint targeting
# `pkgs/id/examples/roc-stdio/platform.roc` (native `x64musl` 3-callback
# `roc_init`/`roc_update`/`roc_view` ABI) via `Inspect.stdio(Game.program)`;
# distinct from the Wasm32 guest contracts in `pkgs/id/examples/roc-world/ABI.md`
# (`pkgs/id/examples/roc-world/platform.roc`) and `pkgs/id/examples/roc-web-wasm/ABI.md`
# (`pkgs/id/examples/roc-web-wasm/platform.roc`), with no direct C/WASM FFI shims.
