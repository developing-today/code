# ABI.md drift audit (2026-12-28T16:21:38Z, base 62812c5e8a4b, Refs #20792, Refs #20785):
# WebAssembly app entrypoint binding `pkgs/id/examples/roc-web-wasm/platform.roc`
# and delegating `Model : Game.State` / `program = Game.program` from
# `pkgs/id/apps/stunt-bike-trials/game/main.roc`.
# Matches the `roc-web-wasm` ABI v1 `app [program]` contract in
# `pkgs/id/examples/roc-web-wasm/ABI.md` with zero custom host FFI shims or drift.

app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game
Model : Game.State
program = Game.program
