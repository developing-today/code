app [program] {
    pf: platform "../roc-web-wasm/platform.roc",
}

# Bloom Commons is a tile automaton. Storage, batch ordering and the UTC
# harvest boundary belong to the host. Every tile uses the same pure rule.
# Conforms to roc-web-wasm ABI v1 (../roc-web-wasm/ABI.md) via
# ../roc-web-wasm/platform.roc (8-callback program and total web_restore).
# Encode a tile as its flower (empty 0, buds 1..4, mature 5..8) plus 9
# if today's nectar was taken. Even unused combinations have a total rule.
Model : { tile : U64 }

program = { init, update, view, layout, records, wants, snapshot, restore }

init : U64 -> Model
init = |seed| { tile: seed % 18 }

tend : U64, U64 -> U64
tend = |tile, tool| {
    flower = tile % 9
    if tool >= 1 and tool <= 4 and flower == 0 { tile + tool }
    else if tool == 5 and flower >= 1 and flower <= 4 { tile + 4 }
    else if tool == 6 and tile >= 5 and tile <= 8 { tile + 9 }
    else { tile }
}

update : Model, U64, Str -> Model
update = |m, _player, key| match U64.from_str(key) {
    Ok(tool) => { tile: tend(m.tile, tool) }
    Err(_) => m
}

# Row-major, six tools per tile. A release can materialize every transition
# once without crossing the Wasm boundary for each flower in the garden.
line : U64 -> Str
line = |tile| Str.join_with(List.map([1, 2, 3, 4, 5, 6], |tool| (tend(tile, tool)).to_str()), ",")

records : Model -> Str
records = |m| {
    rows = List.map([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17], line)
    table = Str.join_with(rows, ",")
    "{\"format\":1,\"tile\":${m.tile.to_str()},\"transitions\":[${table}]}"
}

view : Model -> Str
view = |m| "Bloom Commons tile ${m.tile.to_str()}"

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

snapshot : Model -> Str
snapshot = |m| m.tile.to_str()

restore : Str -> Model
restore = |raw| match U64.from_str(raw) {
    Ok(value) => if value < 18 and value.to_str() == raw { init(value) } else { init(0) }
    Err(_) => init(0)
}

# Oracles: a complete season, retries at each stage, blocked actions,
# recovery and the edges of each row of the table.
expect tend(tend(tend(0, 4), 5), 6) == 17
expect tend(2, 1) == 2 and tend(6, 5) == 6 and tend(14, 6) == 14
expect tend(0, 5) == 0 and tend(2, 6) == 2 and tend(8, 7) == 8
expect line(0) == "1,2,3,4,0,0" and line(8) == "8,8,8,8,8,17"
expect restore(snapshot(update(init(5), 1, "6"))) == init(14)
expect restore("19") == init(0) and restore("07") == init(0)
