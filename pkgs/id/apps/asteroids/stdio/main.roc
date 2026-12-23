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
    { game: g, reply: "READY asteroids wave=${g.wave.to_str()} lives=${g.lives.to_str()} score=${g.score.to_str()}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = trim_ascii(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE asteroids score=${model.game.score.to_str()} wave=${model.game.wave.to_str()}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else if line == "reset" {
        g = (Game.program.init)(0)
        { game: g, reply: "READY asteroids wave=${g.wave.to_str()} lives=${g.lives.to_str()} score=${g.score.to_str()}" }
    } else {
        ev = if line == "space" { " " } else { line }
        next = (Game.program.update)(model.game, 1, ev)
        { game: next, reply: "OK phase=${next.phase} wave=${next.wave.to_str()} score=${next.score.to_str()} lives=${next.lives.to_str()} ticks=${next.ticks.to_str()}" }
    }
}

view : Model -> Str
view = |model| model.reply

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
