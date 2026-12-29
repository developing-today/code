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
    { game: g, reply: "READY cells ${g.width.to_str()}x${g.height.to_str()} rule=${g.rule} gen=${g.generation.to_str()}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE cells gen=${model.game.generation.to_str()} dynamics=${model.game.dynamics}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else {
        next = (Game.program.update)(model.game, 1, line)
        { game: next, reply: "OK outcome=${next.outcome} gen=${next.generation.to_str()} dynamics=${next.dynamics}" }
    }
}

view : Model -> Str
view = |model| model.reply

