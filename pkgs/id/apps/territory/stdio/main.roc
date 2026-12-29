# ABI.md drift-audit note (2026-12-27, Refs #20792, Refs #20785):
# Stdio app entrypoint binding `pkgs/id/examples/roc-stdio/platform.roc`.
# Verified exact 3-callback signature match (`init : U64 -> Model`,
# `update : Model, Str -> Model`, `view : Model -> Str`) against the
# `x64musl` stdio ABI (`roc_init`, `roc_update`, `roc_view`); zero ABI drift.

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
    g0 = (Game.program.init)(seed)
    g1 = (Game.program.update)(g0, 0, "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":1,\"name\":\"Alice\"}}")
    { game: g1, reply: "READY territory map=${g1.map_preset} seats=1" }
}

update : Model, Str -> Model
update = |model, raw_line| {
    line = RocText.trim(raw_line)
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

