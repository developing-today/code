app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : Game.State

program = Game.program

# ABI Boundary Note: Binds `app [program]` and `Model : Game.State` against
# `pkgs/id/examples/roc-world/platform.roc` (`requires { [Model : model] for program }`),
# which implements Plaza guest ABI v1 (`pkgs/id/examples/roc-world/ABI.md`,
# `plaza_abi_version() -> 1`). No direct host FFI symbols are declared here.
