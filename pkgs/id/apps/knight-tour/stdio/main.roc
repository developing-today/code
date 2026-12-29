# ABI drift audit (2026-12-28T19:29:20Z, base 98ec133e3449): binds the
# 3-callback native x64musl stdio platform in
# pkgs/id/examples/roc-stdio/platform.roc (roc_init, roc_update, roc_view)
# and wraps pkgs/id/apps/knight-tour/game/main.roc via Inspect.stdio from
# pkgs/id/packages/id-midway-kit/package.roc. Distinct from Wasm contracts
# in pkgs/id/examples/roc-world/ABI.md and pkgs/id/examples/roc-web-wasm/ABI.md;
# zero custom host FFI shims or ABI drift detected. (Refs #20792, Refs #20785)
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
