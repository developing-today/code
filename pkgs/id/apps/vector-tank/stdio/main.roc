# ABI scope: `roc-stdio` platform app entrypoint (`../../../examples/roc-stdio/platform.roc`);
# defines no raw FFI exports. Authoritative platform/ABI contracts live in
# `pkgs/id/examples/roc-stdio/platform.roc`, `pkgs/id/examples/roc-world/ABI.md`,
# and `pkgs/id/examples/roc-web-wasm/ABI.md`.
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game
Model : Game.State
program = Game.stdio_program
