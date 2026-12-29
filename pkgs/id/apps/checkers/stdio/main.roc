app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for checkers.
# Accepts algebraic moves (e.g. "a3b4", "d6c5", "b4d6"), "records", "reset", "quit".

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g0 = (Game.program.init)(seed)
    g1 = (Game.program.update)(g0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Red\"}}")
    g2 = (Game.program.update)(g1, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":2,\"name\":\"Black\"}}")
    { game: g2, reply: "READY checkers turn=red plies=0 phase=playing" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "" {
        { game: model.game, reply: "OK turn=${model.game.turn} plies=${model.game.plies.to_str()} phase=${model.game.phase}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE checkers plies=${model.game.plies.to_str()} phase=${model.game.phase}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET checkers turn=${next.turn} plies=${next.plies.to_str()} phase=${next.phase}" }
    } else {
        pid = if model.game.turn == "red" { 1 } else { 2 }
        before_plies = model.game.plies
        before_board = model.game.board
        next = (Game.program.update)(model.game, pid, line)
        if next.plies > before_plies or next.board != before_board {
            { game: next, reply: "OK move=${line} turn=${next.turn} plies=${next.plies.to_str()} phase=${next.phase}" }
        } else {
            { game: next, reply: "ERR: illegal move ${line} turn=${next.turn} plies=${next.plies.to_str()}" }
        }
    }
}

view : Model -> Str
view = |model| model.reply

