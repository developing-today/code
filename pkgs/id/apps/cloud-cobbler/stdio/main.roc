app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : { game : Game.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g = (Game.program.init)(seed)
    { game: g, reply: "READY cloud-cobbler tick=${g.tick.to_str()} phase=${g.phase}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = Str.trim(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE cloud-cobbler phase=${model.game.phase}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else {
        ev =
            if line == "stitch" { "{\"kind\":\"Stitch\"}" }
            else if line == "east" { "{\"kind\":\"MoveEast\"}" }
            else if line == "wait" { "{\"kind\":\"Wait\"}" }
            else if line == "reset" { "{\"kind\":\"Reset\"}" }
            else { line }
        next = (Game.program.update)(model.game, 1, ev)
        { game: next, reply: "OK tick=${next.tick.to_str()} phase=${next.phase} outcome=${next.outcome}" }
    }
}

view : Model -> Str
view = |model| model.reply
