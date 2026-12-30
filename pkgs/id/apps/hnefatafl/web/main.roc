# ABI scope: `roc-web-wasm` platform app entrypoint (`../../../examples/roc-web-wasm/platform.roc`);
# defines no raw FFI exports. Authoritative WASM/Plaza ABI contracts live in
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-world/ABI.md`.
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
