app [program] {
    pf: platform "../../../examples/roc-world/platform.roc",
    game: "../game/main.roc",
}
# ABI boundary note (Refs #20792, #20785): binds to Plaza guest ABI v1 via
# `pkgs/id/examples/roc-world/platform.roc` (spec: `pkgs/id/examples/roc-world/ABI.md`),
# exporting `Model` and `program` with no direct C/WASM FFI shims.

import game.Game

Model : Game.State

program = Game.program
