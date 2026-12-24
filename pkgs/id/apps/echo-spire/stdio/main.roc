app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : { state : Game.State, inspect : Bool }

program = { init, update, view }

init : U64 -> Model
init = |seed| { state: (Game.stdio_program.init)(seed), inspect: Bool.False }

update : Model, Str -> Model
update = |m, line|
    if line == "records" {
        { ..m, inspect: Bool.True }
    } else {
        { state: (Game.stdio_program.update)(m.state, line), inspect: Bool.False }
    }

view : Model -> Str
view = |m|
    if m.inspect {
        (Game.program.records)(m.state)
    } else {
        (Game.stdio_program.view)(m.state)
    }
