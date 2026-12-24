app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for mancala.
# Accepts the game inputs (a pit number "1"-"6" for the side to move).
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

summary : Game.State -> Str
summary = |g| "turn=${g.turn} plays=${g.plays.to_str()}"

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY mancala ${summary(g)}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "" {
        { game: model.game, reply: "OK mancala ${summary(model.game)}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE mancala ${summary(model.game)}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET mancala ${summary(next)}" }
    } else {
        pid = if model.game.turn == "X" { 1 } else { 2 }
        before = (Game.program.snapshot)(model.game)
        next = (Game.program.update)(model.game, pid, line)
        if (Game.program.snapshot)(next) != before {
            { game: next, reply: "OK mancala move=${line} ${summary(next)}" }
        } else {
            { game: next, reply: "ERR: move refused ${line} ${summary(next)}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY mancala turn=X plays=0"
expect (update(init(7), "quit")).reply == "BYE mancala turn=X plays=0"
expect (update(init(7), "reset")).reply == "RESET mancala turn=X plays=0"
expect (update(init(7), "9")).reply == "ERR: move refused 9 turn=X plays=0"
expect (update(init(7), "1")).reply == "OK mancala move=1 turn=O plays=1"
expect (update(init(7), "3")).reply == "OK mancala move=3 turn=X plays=1"
expect RocText.trim("  reset\r\n") == "reset"
