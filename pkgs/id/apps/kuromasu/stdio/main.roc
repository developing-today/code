app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game
Model : Game.State
program = Game.stdio_program

# ABI.md drift audit (2027-01-02T18:27:06Z, base a12c9b0da6a7, model Gemini):
# Roc stdio app binding app [program] to ../../../examples/roc-stdio/platform.roc (Model : Game.State, program = Game.stdio_program). Zero custom FFI exports; conforms to roc-stdio ABI; no ABI.md drift.
# Verified statically (compiled_by_producer: false); Refs #20792, Refs #20785.
