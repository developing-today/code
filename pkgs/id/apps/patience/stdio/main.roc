app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for patience.
# Accepts the game inputs ("draw", a move written as from>to such as
# "w>3" or "6>f", and "auto").
# "records"/"state", "reset", and "quit" follow the shared line protocol.

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

summary : Game.State -> Str
summary = |g| "moves=${g.moves.to_str()} stock=${(List.len(g.stock)).to_str()} waste=${(List.len(g.waste)).to_str()}"

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY patience ${summary(g)}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "" {
        { game: model.game, reply: "OK patience ${summary(model.game)}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE patience ${summary(model.game)}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET patience ${summary(next)}" }
    } else {
        pid = 1
        before = (Game.program.snapshot)(model.game)
        next = (Game.program.update)(model.game, pid, line)
        if (Game.program.snapshot)(next) != before {
            { game: next, reply: "OK patience move=${line} ${summary(next)}" }
        } else {
            { game: next, reply: "ERR: move refused ${line} ${summary(next)}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

# --- expects: adapter command handling -------------------------------------

expect (init(7)).reply == "READY patience moves=0 stock=24 waste=0"
expect (update(init(7), "quit")).reply == "BYE patience moves=0 stock=24 waste=0"
expect (update(init(7), "reset")).reply == "RESET patience moves=0 stock=24 waste=0"
expect (update(init(7), "bogus-command")).reply == "ERR: move refused bogus-command moves=0 stock=24 waste=0"
expect (update(init(7), "draw")).reply == "OK patience move=draw moves=1 stock=23 waste=1"
expect RocText.trim("  reset\r\n") == "reset"
