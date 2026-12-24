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
    { game: g, reply: "READY ant-colony-sim tick=${g.ticks.to_str()} stored=${g.stored.to_str()}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE ant-colony-sim tick=${model.game.ticks.to_str()} stored=${model.game.stored.to_str()}" }
    } else if line == "view" {
        { game: model.game, reply: (Game.program.view)(model.game) }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else {
        next = (Game.program.update)(model.game, 1, line)
        { game: next, reply: "OK outcome=${next.outcome} tick=${next.ticks.to_str()} stored=${next.stored.to_str()}" }
    }
}

view : Model -> Str
view = |model| model.reply

