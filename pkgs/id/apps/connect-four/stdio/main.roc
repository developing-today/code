app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Line-oriented native `roc-stdio` entrypoint for Connect Four.
# Accepts column digits 0-6, "ai off|easy|medium|hard", "ai-move", "hint",
# "undo", "snapshot", "records"/"state", "reset", and "quit". Zero ANSI ESC bytes.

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
    } else if line == "records" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else if line == "state" or line == "board" {
        { game: model.game, reply: (Game.program.view)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET ${(Game.program.view)(next)}" }
    } else if is_game_command(line) {
        next = (Game.program.update)(model.game, 1, line)
        { game: next, reply: (Game.program.view)(next) }
    } else if is_column_digit(line) {
        before = (Game.program.view)(model.game)
        next = (Game.program.update)(model.game, 1, line)
        after = (Game.program.view)(next)
        if before == after {
            { game: next, reply: "ERR: move refused (${after})" }
        } else {
            { game: next, reply: after }
        }
    } else {
        { game: model.game, reply: "ERR: invalid command; expected 0-6, ai off|easy|medium|hard, hint, undo, reset, state, records, or quit" }
    }
}

view : Model -> Str
view = |model| model.reply

is_game_command : Str -> Bool
is_game_command = |line|
    line == "ai off"
    or line == "ai easy"
    or line == "ai medium"
    or line == "ai hard"
    or line == "ai-move"
    or line == "hint"
    or line == "undo"

is_column_digit : Str -> Bool
is_column_digit = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) == 1 {
        match List.first(bytes) {
            Ok(b) => b >= 48 and b <= 54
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

# --- expects: adapter command handling -------------------------------------

expect {
    m = init(0)
    m.reply == "READY -------\n-------\n-------\n-------\n-------\n-------\nplays=0 next=X"
}

expect {
    m = update(init(0), "3")
    m.reply == "-------\n-------\n-------\n-------\n-------\n---X---\nplays=1 next=O"
}

expect {
    m = update(init(0), "9")
    Str.starts_with(m.reply, "ERR: invalid command") and m.game.plays == 0
}

expect {
    m1 = update(init(0), "3")
    m2 = update(m1, "reset")
    m2.game.plays == 0 and Str.starts_with(m2.reply, "RESET ")
}

expect {
    m = update(init(0), "records")
    Str.contains(m.reply, "\"app_id\":\"connect-four\"")
}

expect {
    m = update(init(0), "  quit  ")
    Str.starts_with(m.reply, "BYE ")
}

expect {
    m1 = update(init(0), "ai medium")
    m2 = update(m1, "3")
    m2.game.plays == 2 and Str.contains(m2.reply, "ai=medium")
}
