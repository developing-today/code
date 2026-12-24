app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for farkle.
# Accepts the game inputs ("roll", "bank", and "k" plus the positions
# of the dice to set aside, e.g. "k15").
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

g_turn : Game.State -> Str
g_turn = |g| g.turn

summary : Game.State -> Str
summary = |g| "turn=${g.turn} phase=${g.phase} turn_points=${g.turn_points.to_str()} x=${g.x_score.to_str()} o=${g.o_score.to_str()}"

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY farkle ${summary(g)}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "" {
        { game: model.game, reply: "OK farkle ${summary(model.game)}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE farkle ${summary(model.game)}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET farkle ${summary(next)}" }
    } else {
        pid = if g_turn(model.game) == "X" { 1 } else { 2 }
        before = (Game.program.snapshot)(model.game)
        next = (Game.program.update)(model.game, pid, line)
        if (Game.program.snapshot)(next) != before {
            { game: next, reply: "OK farkle move=${line} ${summary(next)}" }
        } else {
            { game: next, reply: "ERR: move refused ${line} ${summary(next)}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY farkle turn=X phase=roll turn_points=0 x=0 o=0"
expect (update(init(7), "quit")).reply == "BYE farkle turn=X phase=roll turn_points=0 x=0 o=0"
expect (update(init(7), "reset")).reply == "RESET farkle turn=X phase=roll turn_points=0 x=0 o=0"
expect (update(init(7), "bogus-command")).reply == "ERR: move refused bogus-command turn=X phase=roll turn_points=0 x=0 o=0"

expect RocText.trim("  reset\r\n") == "reset"
