app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

Model : { game : Game.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: (Game.program.view)(g) }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE basalt-borough stage=${model.game.stage.to_str()} stars=${model.game.stars.to_str()}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else if line == "reset" {
        g = (Game.program.init)(0)
        { game: g, reply: (Game.program.view)(g) }
    } else {
        next = (Game.program.update)(model.game, 1, line)
        { game: next, reply: (Game.program.view)(next) }
    }
}

view : Model -> Str
view = |model| model.reply

