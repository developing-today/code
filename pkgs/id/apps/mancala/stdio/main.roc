app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import midway.Inspect
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for mancala.
# Accepts the game inputs (a pit number "1"-"6" for the side to move).
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

summary : Game.State -> Str
summary = |g| "turn=${g.turn} plays=${g.plays.to_str()}"

seat : Game.State -> U64
seat = |g| if g.turn == "X" { 1 } else { 2 }

program = Inspect.stdio_turns(Game.program, "mancala", summary, seat)

init : U64 -> Model
init = |seed| (program.init)(seed)

update : Model, Str -> Model
update = |model, line| (program.update)(model, line)

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY mancala turn=X plays=0"
expect (update(init(7), "quit")).reply == "BYE mancala turn=X plays=0"
expect (update(init(7), "reset")).reply == "RESET mancala turn=X plays=0"
expect (update(init(7), "9")).reply == "ERR: move refused 9 turn=X plays=0"
expect (update(init(7), "1")).reply == "OK mancala move=1 turn=O plays=1"
expect (update(init(7), "3")).reply == "OK mancala move=3 turn=X plays=1"
expect RocText.trim("  reset\r\n") == "reset"
