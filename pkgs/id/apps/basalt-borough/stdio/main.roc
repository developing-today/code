app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
    lib: "../../../examples/roc-world/package.roc",
}

import game.Game
import lib.RocText

Model : { game : Game.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: (Game.program.view)(g) }
}

# Wrapper words are case/bracket-folded like game commands, so every surface
# drives identical commands: `exit` is the game's next (not quit), `reset`
# is the game's retry (setup, seed, and banked stars preserved, never a
# silent fresh init(0)), and only `quit` leaves.
lower_str : Str -> Str
lower_str = |text|
    List.fold(
        [("A", "a"), ("B", "b"), ("C", "c"), ("D", "d"), ("E", "e"), ("F", "f"), ("G", "g"), ("H", "h"), ("I", "i"), ("J", "j"), ("K", "k"), ("L", "l"), ("M", "m"), ("N", "n"), ("O", "o"), ("P", "p"), ("Q", "q"), ("R", "r"), ("S", "s"), ("T", "t"), ("U", "u"), ("V", "v"), ("W", "w"), ("X", "x"), ("Y", "y"), ("Z", "z")],
        text,
        |acc, pair| Str.replace_each(acc, pair.0, pair.1),
    )

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
    cleaned = RocText.trim(lower_str(Str.replace_each(Str.replace_each(line, "[", ""), "]", "")))
    if cleaned == "quit" {
        { game: model.game, reply: "BYE basalt-borough stage=${model.game.stage.to_str()} stars=${model.game.stars.to_str()}" }
    } else if cleaned == "records" or cleaned == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if cleaned == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else {
        next = (Game.program.update)(model.game, 1, line)
        { game: next, reply: (Game.program.view)(next) }
    }
}

view : Model -> Str
view = |model| model.reply
