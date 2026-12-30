app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

# ABI drift audit (2026-12-26): binds `Game.stdio_program` to the 3-callback
# native `x64musl` stdio contract (`roc_init`, `roc_update`, `roc_view`) in
# `pkgs/id/examples/roc-stdio/platform.roc`; no direct host FFI exports and
# zero drift against `pkgs/id/examples/roc-world/ABI.md` or
# `pkgs/id/examples/roc-web-wasm/ABI.md`.

import game.Game

Model : Game.State

program = Game.stdio_program
