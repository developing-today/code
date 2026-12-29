app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

# Line-oriented native `roc-stdio` entrypoint for tic-tac-toe.
# Accepts exactly the game's commands -- cell digits 0-8, hint/help,
# auto, next/enter/space (an empty line is Enter), cpu/duo/c,
# reset/restart -- plus terminal-only "state"/"board", "records", and
# "quit"/"exit". Everything else is delegated to the game, whose
# feedback note explains the refusal. Zero ANSI ESC bytes.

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
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE ${(Game.program.view)(model.game)}" }
    } else if line == "state" or line == "board" {
        { game: model.game, reply: (Game.program.view)(model.game) }
    } else if line == "records" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else {
        # Same commands as the text/button surface, delegated verbatim:
        # digits, Hint, Auto, Next, Cpu, Reset and every alias, with an
        # empty line acting as Enter.
        next = (Game.program.update)(model.game, 1, if line == "" "enter" else line)
        after = (Game.program.view)(next)
        if line == "reset" or line == "Reset" or line == "RESET" or line == "restart" or line == "Restart" or line == "RESTART" {
            { game: next, reply: "RESET ${after}" }
        } else if is_cell_digit(line) and Str.contains(after, "is occupied") {
            { game: next, reply: "ERR: move refused (${after})" }
        } else if Str.contains(after, "Unknown command") {
            { game: next, reply: "ERR: invalid command; expected 0-8, hint, auto, next, cpu, reset, state, records, or quit (${after})" }
        } else {
            { game: next, reply: after }
        }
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

