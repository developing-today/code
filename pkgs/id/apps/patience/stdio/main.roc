app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import midway.Inspect
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for patience.
# Accepts the game inputs ("draw", a move written as from>to such as
# "w>3" or "6>f", and "auto").
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

summary : Game.State -> Str
summary = |g| "moves=${g.moves.to_str()} stock=${(List.len(g.stock)).to_str()} waste=${(List.len(g.waste)).to_str()}"

seat : Game.State -> U64
seat = |_g| 1

program = Inspect.stdio_turns(Game.program, "patience", summary, seat)

init : U64 -> Model
init = |seed| (program.init)(seed)

update : Model, Str -> Model
update = |model, line| (program.update)(model, line)

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY patience moves=0 stock=24 waste=0"
expect (update(init(7), "quit")).reply == "BYE patience moves=0 stock=24 waste=0"
expect (update(init(7), "reset")).reply == "RESET patience moves=0 stock=24 waste=0"
expect (update(init(7), "bogus-command")).reply == "ERR: move refused bogus-command moves=0 stock=24 waste=0"
expect (update(init(7), "draw")).reply == "OK patience move=draw moves=1 stock=23 waste=1"
expect RocText.trim("  reset\r\n") == "reset"
