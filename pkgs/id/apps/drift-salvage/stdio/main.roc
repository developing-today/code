# ABI boundary: Roc stdio app entrypoint (`drift-salvage/stdio`); binds
# `pkgs/id/examples/roc-stdio/platform.roc` via `Inspect.stdio(Game.program)`
# with no custom host FFI exports or ABI shims. Audited against
# `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
# `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
# and `pkgs/id/examples/roc-stdio/platform.roc` (zero FFI/binding drift).
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
