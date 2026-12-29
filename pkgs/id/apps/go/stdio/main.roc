app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import midway.Inspect
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for go.
# Accepts the game inputs (a point as two digits, row then column,
# e.g. "44" is the centre of the 9x9 board, and "pass").
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

g_turn : Game.State -> Str
g_turn = |g| g.turn

summary : Game.State -> Str
summary = |g| "turn=${g.turn} plays=${g.plays.to_str()}"

seat : Game.State -> U64
seat = |g| if g_turn(g) == "X" { 1 } else { 2 }

program = Inspect.stdio_turns(Game.program, "go", summary, seat)

init : U64 -> Model
init = |seed| (program.init)(seed)

update : Model, Str -> Model
update = |model, line| (program.update)(model, line)

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY go turn=X plays=0"
expect (update(init(7), "quit")).reply == "BYE go turn=X plays=0"
expect (update(init(7), "reset")).reply == "RESET go turn=X plays=0"
expect (update(init(7), "bogus-command")).reply == "ERR: move refused bogus-command turn=X plays=0"
expect (update(init(0), "44")).reply == "OK go move=44 turn=O plays=1"
expect RocText.trim("  reset\r\n") == "reset"
