app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    midway: "../../../packages/id-midway-kit/package.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import midway.Inspect
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for farkle.
# Accepts the game inputs ("roll", "bank", and "k" plus the positions
# of the dice to set aside, e.g. "k15").
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

g_turn : Game.State -> Str
g_turn = |g| g.turn

summary : Game.State -> Str
summary = |g| "turn=${g.turn} phase=${g.phase} turn_points=${g.turn_points.to_str()} x=${g.x_score.to_str()} o=${g.o_score.to_str()}"

seat : Game.State -> U64
seat = |g| if g_turn(g) == "X" { 1 } else { 2 }

stdio_game = { ..Game.program, snapshot: |g| (Game.program.snapshot)({ ..g, notice: "" }) }

program = Inspect.stdio_turns(stdio_game, "farkle", summary, seat)

init : U64 -> Model
init = |seed| (program.init)(seed)

update : Model, Str -> Model
update = |model, line| (program.update)(model, line)

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY farkle turn=X phase=roll turn_points=0 x=0 o=0"
expect (update(init(7), "quit")).reply == "BYE farkle turn=X phase=roll turn_points=0 x=0 o=0"
expect (update(init(7), "reset")).reply == "RESET farkle turn=X phase=roll turn_points=0 x=0 o=0"
expect (update(init(7), "bogus-command")).reply == "ERR: move refused bogus-command turn=X phase=roll turn_points=0 x=0 o=0"

expect RocText.trim("  reset\r\n") == "reset"
