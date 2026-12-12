app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

# Line-oriented native `roc-stdio` entrypoint for chess.
# Accepts UCI moves (e.g. "e2e4", "e7e5"), "records", "reset", and "quit".

Model : {
    game : Game.State,
    reply : Str,
}

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g0 = (Game.program.init)(seed)
    g1 = (Game.program.update)(g0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"White\"}}")
    g2 = (Game.program.update)(g1, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":2,\"name\":\"Black\"}}")
    { game: g2, reply: "READY chess turn=white plies=0 phase=playing" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = trim_ascii(raw_line)
    if line == "" {
        { game: model.game, reply: "OK turn=${model.game.turn} plies=${model.game.plies.to_str()} phase=${model.game.phase}" }
    } else if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE chess plies=${model.game.plies.to_str()} phase=${model.game.phase}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "reset" or line == "RESET" {
        next = (Game.program.update)(model.game, 1, "reset")
        { game: next, reply: "RESET chess turn=${next.turn} plies=${next.plies.to_str()} phase=${next.phase}" }
    } else {
        pid = if model.game.turn == "white" { 1 } else { 2 }
        before_plies = model.game.plies
        next = (Game.program.update)(model.game, pid, line)
        if next.plies > before_plies {
            { game: next, reply: "OK move=${line} turn=${next.turn} plies=${next.plies.to_str()} phase=${next.phase}" }
        } else {
            { game: next, reply: "ERR: illegal move ${line} turn=${next.turn} plies=${next.plies.to_str()}" }
        }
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
