app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Line-oriented entrypoint. Commands: tap:0..2, flip, undo, reset, state, records.
Model : { game : Game.State, reply : Str }
program = { init, update, view }

init : U64 -> { game : Game.State, reply : Str }
init = |seed| {
    game = (Game.program.init)(seed)
    { game, reply: "READY\n${(Game.program.view)(game)}" }
}

update : { game : Game.State, reply : Str }, Str -> { game : Game.State, reply : Str }
update = |model, line|
    if line == "state" {
        { ..model, reply: (Game.program.view)(model.game) }
    } else if line == "records" {
        { ..model, reply: (Game.program.records)(model.game) }
    } else if line == "quit" or line == "exit" {
        { ..model, reply: "BYE" }
    } else {
        game = (Game.program.update)(model.game, 1, line)
        { game, reply: (Game.program.view)(game) }
    }

view : { game : Game.State, reply : Str } -> Str
view = |model| model.reply
