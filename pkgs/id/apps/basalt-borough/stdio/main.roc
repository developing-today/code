app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : { state : Game.State, inspect : Bool }

program = { init, update, view }

init : U64 -> Model
init = |seed| { state: (Game.program.init)(seed), inspect: Bool.False }

update : Model, Str -> Model
update = |m, line|
    if line == "records" or line == "state" {
        { ..m, inspect: Bool.True }
    } else if line == "reset" {
        { state: (Game.program.init)(0), inspect: Bool.False }
    } else {
        { state: (Game.program.update)(m.state, 1, line), inspect: Bool.False }
    }

view : Model -> Str
view = |m| if m.inspect { (Game.program.records)(m.state) } else { (Game.program.view)(m.state) }
