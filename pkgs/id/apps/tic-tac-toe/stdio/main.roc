app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for tic-tac-toe.
# Accepts cell digits 0-8, "reset", "state", and "quit". Zero ANSI ESC bytes.

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY ${(Game.program.view)(g)}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    if line == "" {
        { game: model.game, reply: (Game.program.view)(model.game) }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE ${(Game.program.view)(model.game)}" }
    } else if line == "state" or line == "board" {
        { game: model.game, reply: (Game.program.view)(model.game) }
    } else if line == "records" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET ${(Game.program.view)(next)}" }
    } else if is_cell_digit(line) {
        before = (Game.program.view)(model.game)
        next = (Game.program.update)(model.game, 1, line)
        after = (Game.program.view)(next)
        if before == after {
            { game: next, reply: "ERR: move refused (${after})" }
        } else {
            { game: next, reply: after }
        }
    } else {
        { game: model.game, reply: "ERR: invalid command; expected 0-8, reset, state, records, or quit" }
    }
}

view : Model -> Str
view = |model| model.reply

is_cell_digit : Str -> Bool
is_cell_digit = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) == 1 {
        match List.first(bytes) {
            Ok(b) => b >= 48 and b <= 56
            Err(_) => Bool.False
        }
    } else {
        Bool.False
    }
}

