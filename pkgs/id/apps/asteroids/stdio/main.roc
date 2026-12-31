app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText
# ABI drift audit (2026-12-26T04:04:50Z): verified `program = { init, update, view }`
# (`init : U64 -> Model`, `update : Model, Str -> Model`, `view : Model -> Str`)
# matches the 3-callback native stdio ABI in `pkgs/id/examples/roc-stdio/platform.roc`,
# distinct from `pkgs/id/examples/roc-world/ABI.md` and `pkgs/id/examples/roc-web-wasm/ABI.md`.

Model : { game : Game.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY asteroids wave=${g.core.wave.to_str()} lives=${g.core.lives.to_str()} score=${g.core.score.to_str()}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE asteroids score=${model.game.core.score.to_str()} wave=${model.game.core.wave.to_str()}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else if line == "reset" {
        g = (Game.program.init)(0)
        { game: g, reply: "READY asteroids wave=${g.core.wave.to_str()} lives=${g.core.lives.to_str()} score=${g.core.score.to_str()}" }
    } else {
        ev = if line == "space" { " " } else { line }
        next = (Game.program.update)(model.game, 1, ev)
        { game: next, reply: "OK phase=${next.core.phase} wave=${next.core.wave.to_str()} score=${next.core.score.to_str()} lives=${next.core.lives.to_str()} ticks=${next.core.ticks.to_str()}" }
    }
}

view : Model -> Str
view = |model| model.reply

