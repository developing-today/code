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
    { game: g, reply: "READY colony mode=${g.mode} phase=${g.phase} stored=${g.stored_ore.to_str()}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE colony mode=${model.game.mode} phase=${model.game.phase} stored=${model.game.stored_ore.to_str()}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else {
        next = (Game.program.update)(model.game, 1, line)
        { game: next, reply: "OK outcome=${next.outcome} mode=${next.mode} phase=${next.phase} pack=${next.pack_ore.to_str()} stored=${next.stored_ore.to_str()} day=${next.day.to_str()}" }
    }
}

view : Model -> Str
view = |model| model.reply

