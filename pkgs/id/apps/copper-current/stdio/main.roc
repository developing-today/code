app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : { game : Game.State, reply : Str }
program = { init, update, view }

init : U64 -> Model
init = |seed| {
    game = (Game.program.init)(seed)
    { game, reply: "READY Copper Current\n${(Game.program.view)(game)}" }
}

update : Model, Str -> Model
update = |model, line|
    if line == "quit" or line == "exit" {
        { ..model, reply: "BYE" }
    } else if line == "records" or line == "state" {
        { ..model, reply: (Game.program.records)(model.game) }
    } else {
        game = (Game.program.update)(model.game, 1, line)
        { game, reply: (Game.program.view)(game) }
    }

view : Model -> Str
view = |model| model.reply
