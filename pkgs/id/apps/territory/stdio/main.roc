app [program] {
    pf: platform "../../../examples/roc-stdio/platform.roc",
    game: "../game/main.roc",
}

import game.Game

Model : { game : Game.State, reply : Str }

program = { init, update, view }

init : U64 -> Model
init = |seed| {
    g0 = (Game.program.init)(seed)
    g1 = (Game.program.update)(g0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Alice\"}}")
    { game: g1, reply: "READY territory map=${g1.map_preset} seats=1" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = trim_ascii(raw_line)
    if line == "quit" or line == "exit" {
        { game: model.game, reply: "BYE territory seats=${List.len(model.game.seats).to_str()}" }
    } else if line == "records" or line == "state" {
        { game: model.game, reply: (Game.program.records)(model.game) }
    } else if line == "snapshot" {
        { game: model.game, reply: (Game.program.snapshot)(model.game) }
    } else {
        ev = translate_line(line)
        next = (Game.program.update)(model.game, 1, ev)
        { game: next, reply: "OK outcome=${next.outcome} seats=${List.len(next.seats).to_str()} turn=${next.turn.to_str()}" }
    }
}

translate_line : Str -> Str
translate_line = |line|
    if Str.starts_with(line, "claim ") {
        coords_to_json("Claim", Str.drop_prefix(line, "claim "))
    } else if Str.starts_with(line, "fortify ") {
        coords_to_json("Fortify", Str.drop_prefix(line, "fortify "))
    } else if Str.starts_with(line, "capture ") {
        coords_to_json("Capture", Str.drop_prefix(line, "capture "))
    } else {
        line
    }

coords_to_json : Str, Str -> Str
coords_to_json = |kind, rest| {
    bytes = Str.to_utf8(rest)
    split = split_space(bytes)
    "{\"kind\":\"${kind}\",\"x\":${split.first},\"y\":${split.second}}"
}

split_space : List(U8) -> { first : Str, second : Str }
split_space = |bytes| {
    res = List.fold(bytes, { seen: Bool.False, a: [], b: [] }, |acc, ch|
        if ch == 32 and !acc.seen {
            { ..acc, seen: Bool.True }
        } else if !acc.seen {
            { ..acc, a: List.append(acc.a, ch) }
        } else {
            { ..acc, b: List.append(acc.b, ch) }
        })
    s1 = match Str.from_utf8(res.a) {
        Ok(s) => s
        Err(_) => "0"
    }
    s2 = match Str.from_utf8(res.b) {
        Ok(s) => s
        Err(_) => "0"
    }
    { first: s1, second: s2 }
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
