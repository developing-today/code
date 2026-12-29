app [program] {
    pf: platform "../../../examples/roc-web-wasm/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# ABI drift audit (Refs #20792, Refs #20785): verified aligned with
# `pkgs/id/examples/roc-web-wasm/platform.roc` (`[Model : model] for program`)
# and `pkgs/id/examples/roc-web-wasm/ABI.md` (`roc-web-wasm` ABI v1).
Model : Game.State
program = Game.program
