app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for chess.
# Accepts UCI moves (e.g. "e2e4", "e7e5"), "records", "reset", and "quit".

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g0 = (Game.program.init)(seed)
    g1 = (Game.program.update)(g0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"White\"}}")
    g2 = (Game.program.update)(g1, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":2,\"name\":\"Black\"}}")
    { game: g2, reply: "READY chess turn=white plies=0 phase=playing" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "" {
        { game: model.game, reply: "OK turn=${model.game.turn} plies=${model.game.plies.to_str()} phase=${model.game.phase}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE chess plies=${model.game.plies.to_str()} phase=${model.game.phase}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET chess turn=${next.turn} plies=${next.plies.to_str()} phase=${next.phase}" }
    } else {
        pid = if model.game.turn == "white" { 1 } else { 2 }
        before_plies = model.game.plies
        next = (Game.program.update)(model.game, pid, line)
        if next.plies > before_plies {
            { game: next, reply: "OK move=${line} turn=${next.turn} plies=${next.plies.to_str()} phase=${next.phase}" }
        } else {
            { game: next, reply: "ERR: illegal move ${line} turn=${next.turn} plies=${next.plies.to_str()}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

