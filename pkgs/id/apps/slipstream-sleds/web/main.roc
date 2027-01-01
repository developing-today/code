# ABI boundary: Roc web-wasm app entrypoint (`slipstream-sleds/web`); binds
# `pkgs/id/examples/roc-web-wasm/platform.roc` via `program = Game.program`
# with no custom host FFI exports or ABI shims. Audited against
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).
app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program
