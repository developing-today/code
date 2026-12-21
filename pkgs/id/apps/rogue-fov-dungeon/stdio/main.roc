app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : { state : Game.State, inspect : U64 }

program = { init, update, view }

init : U64 -> Model
init = |seed| { state: (Game.program.init)(seed), inspect: 0 }

update : Model, Str -> Model
update = |m, line|
    if line == "records" or line == "state" {
        { ..m, inspect: 1 }
    } else if line == "snapshot" {
        { ..m, inspect: 2 }
    } else if line == "view" {
        { ..m, inspect: 0 }
    } else if Str.starts_with(line, "restore ") {
        bytes = Str.to_utf8(line)
        rest = match Str.from_utf8(List.drop_first(bytes, 8)) {
            Ok(s) => s
            Err(_) => ""
        }
        { state: (Game.program.restore)(rest), inspect: 0 }
    } else if line == "quit" or line == "exit" {
        { ..m, inspect: 3 }
    } else {
        { state: (Game.program.update)(m.state, 1, line), inspect: 0 }
    }

view : Model -> Str
view = |m|
    if m.inspect == 1 {
        (Game.program.records)(m.state)
    } else if m.inspect == 2 {
        (Game.program.snapshot)(m.state)
    } else if m.inspect == 3 {
        "BYE rogue-fov-dungeon"
    } else {
        (Game.program.view)(m.state)
    }
