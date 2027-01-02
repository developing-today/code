# ABI.md drift audit (2027-01-02T13:31:58Z, base 5fecb1b5e577): Roc stdio app binding
# app [program] to ../../../examples/roc-stdio/platform.roc (Model, Inspect.stdio).
# Declares zero custom FFI exports and conforms to the roc-stdio platform ABI;
# no ABI.md drift detected. Refs #20792
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
}

import game.Game
import midway.Inspect

Model : { state : Game.State, inspect : Bool }

program = Inspect.stdio(Game.program)
