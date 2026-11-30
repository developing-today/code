app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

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
    line = trim_ascii(raw_line)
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

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    match Str.from_utf8(trimmed) {
        Ok(s) => s
        Err(_) => ""
    }
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
}
