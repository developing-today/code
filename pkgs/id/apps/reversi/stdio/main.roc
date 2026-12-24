app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for reversi.
# Accepts the game inputs (a cell as two digits, row then column,
# e.g. "23" is row 2, column 3).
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
    { game: g, reply: "READY reversi ${summary(g)}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "" {
        { game: model.game, reply: "OK reversi ${summary(model.game)}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE reversi ${summary(model.game)}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET reversi ${summary(next)}" }
    } else {
        pid = if model.game.turn == "X" { 1 } else { 2 }
        before = (Game.program.snapshot)(model.game)
        next = (Game.program.update)(model.game, pid, line)
        if (Game.program.snapshot)(next) != before {
            { game: next, reply: "OK reversi move=${line} ${summary(next)}" }
        } else {
            { game: next, reply: "ERR: move refused ${line} ${summary(next)}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY reversi turn=X plays=0"
expect (update(init(7), "quit")).reply == "BYE reversi turn=X plays=0"
expect (update(init(7), "reset")).reply == "RESET reversi turn=X plays=0"
expect (update(init(7), "00")).reply == "ERR: move refused 00 turn=X plays=0"
expect (update(init(7), "23")).reply == "OK reversi move=23 turn=O plays=1"
expect RocText.trim("  reset\r\n") == "reset"
