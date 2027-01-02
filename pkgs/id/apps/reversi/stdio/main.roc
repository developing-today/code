# ABI.md drift audit (Run 269, 2027-01-02T10:29:24Z, base c00e21e2750b):
# Binds `examples/roc-stdio/platform.roc` (3-callback native x64musl/arm64musl
# stdio ABI: `roc_init`, `roc_update`, `roc_view` via `Inspect.stdio_turns`).
# Verified all relative paths and zero ABI drift (Refs #20792, Refs #20785).
app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import midway.Inspect
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for reversi.
# Accepts the game inputs (a cell as two digits, row then column,
# e.g. "23" is row 2, column 3).
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

summary : Game.State -> Str
summary = |g| "turn=${g.turn} plays=${g.plays.to_str()}"

seat : Game.State -> U64
seat = |g| if g.turn == "X" { 1 } else { 2 }

program = Inspect.stdio_turns(Game.program, "reversi", summary, seat)

init : U64 -> Model
init = |seed| (program.init)(seed)

update : Model, Str -> Model
update = |model, line| (program.update)(model, line)

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY reversi turn=X plays=0"
expect (update(init(7), "quit")).reply == "BYE reversi turn=X plays=0"
expect (update(init(7), "reset")).reply == "RESET reversi turn=X plays=0"
expect (update(init(7), "00")).reply == "ERR: move refused 00 turn=X plays=0"
expect (update(init(7), "23")).reply == "OK reversi move=23 turn=O plays=1"
expect RocText.trim("  reset\r\n") == "reset"
