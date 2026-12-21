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
    { game: g, reply: "READY burrow level=${g.level.to_str()} phase=${g.phase} cleared=${g.cleared.to_str()}" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = trim_ascii(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE burrow level=${model.game.level.to_str()} phase=${model.game.phase} cleared=${model.game.cleared.to_str()}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else {
        ev =
            if line == "dig N" { "{\"kind\":\"Dig\",\"direction\":\"N\"}" }
            else if line == "dig S" { "{\"kind\":\"Dig\",\"direction\":\"S\"}" }
            else if line == "dig E" { "{\"kind\":\"Dig\",\"direction\":\"E\"}" }
            else if line == "dig W" { "{\"kind\":\"Dig\",\"direction\":\"W\"}" }
            else if line == "walk N" { "{\"kind\":\"Walk\",\"direction\":\"N\"}" }
            else if line == "walk S" { "{\"kind\":\"Walk\",\"direction\":\"S\"}" }
            else if line == "walk E" { "{\"kind\":\"Walk\",\"direction\":\"E\"}" }
            else if line == "walk W" { "{\"kind\":\"Walk\",\"direction\":\"W\"}" }
            else if line == "pump N" { "{\"kind\":\"Pump\",\"direction\":\"N\"}" }
            else if line == "pump S" { "{\"kind\":\"Pump\",\"direction\":\"S\"}" }
            else if line == "pump E" { "{\"kind\":\"Pump\",\"direction\":\"E\"}" }
            else if line == "pump W" { "{\"kind\":\"Pump\",\"direction\":\"W\"}" }
            else if line == "pump" { "{\"kind\":\"Pump\"}" }
            else if line == "next" { "{\"kind\":\"NextLevel\"}" }
            else if line == "deep" { "{\"kind\":\"DeepRun\",\"seed\":2}" }
            else if line == "reset" { "{\"kind\":\"Reset\"}" }
            else { line }
        next = (Game.program.update)(model.game, 1, ev)
        { game: next, reply: "OK outcome=${next.outcome} level=${next.level.to_str()} phase=${next.phase} cleared=${next.cleared.to_str()} score=${next.score.to_str()}" }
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
