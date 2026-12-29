# ABI drift-audit note: `app [program]` stdio entrypoint targeting
# `pkgs/id/examples/roc-stdio/platform.roc`, wrapping `pkgs/id/apps/rain-diver/game/main.roc`
# via `Inspect.stdio` from `pkgs/id/packages/id-midway-kit/package.roc` with zero signature drift.
# Authoritative Roc/WASM host ABI contracts live in `pkgs/id/examples/roc-stdio/platform.roc`,
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, and `pkgs/id/examples/roc-web-wasm/platform.roc`
# (Refs #20792, Refs #20785).
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
