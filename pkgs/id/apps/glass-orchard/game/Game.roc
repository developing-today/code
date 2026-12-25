import lib.RocJson

# Two public racks each show one pane. Drawing from a rack flips ONLY
# that rack's next shape. The fruit is visible through every layer.
Totals : { amber : U64, blue : U64 }
Model : {
    board : List(Str),
    moves : List(U64),
    cursor : U64,
    x_slant : Bool,
    z_slant : Bool,
    score : Totals,
    first : U64,
    second : U64,
}

Game := {}.{
    State : Model

    program : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        wants : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program = { init, update, view, layout, records, wants, snapshot, restore }
}

fruit : List(U64)
fruit = [
    1, 2, 3, 2, 1,
    2, 4, 1, 4, 2,
    3, 1, 5, 1, 3,
    2, 4, 1, 4, 2,
    1, 2, 3, 2, 1,
]

zero : Totals
zero = { amber: 0, blue: 0 }

init : U64 -> Model
init = |_seed| {
    board: List.repeat(".", 25),
    moves: [],
    cursor: 0,
    x_slant: Bool.False,
    z_slant: Bool.False,
    score: zero,
    first: 0,
    second: 0,
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "A" } else { "B" }

result : Model -> Str
result = |m|
    if List.len(m.moves) < 12 { "in_progress" }
    else if m.score.amber > m.score.blue { "A" }
    else if m.score.blue > m.score.amber { "B" }
    else { "draw" }

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(side) => side
    Err(_) => "."
}

value : U64 -> U64
value = |i| match List.get(fruit, i) {
    Ok(n) => n
    Err(_) => 0
}

# Recount from visible colors so a covered layer cannot keep scoring.
tally : List(Str) -> Totals
tally = |board| {
    cells = List.map_with_index(board, |side, i| { side: side, points: value(i) })
    List.fold(cells, zero, |t, cell|
        if cell.side == "A" { { ..t, amber: t.amber + cell.points } }
        else if cell.side == "B" { { ..t, blue: t.blue + cell.points } }
        else { t })
}

# 25 means the second half would fall outside the orchard.
other : Model, U64, Bool -> U64
other = |m, i, z|
    if z {
        if i >= 20 or (m.z_slant and i % 5 == 0) { 25 }
        else if m.z_slant { i + 4 }
        else { i + 5 }
    } else {
        if i % 5 == 4 or (m.x_slant and i >= 20) { 25 }
        else if m.x_slant { i + 6 }
        else { i + 1 }
    }

# 0..24 draw from x and 25..49 from z. Re-covering your own
# fruit is legal and changes the choices left to your opponent.
place : Model, U64 -> Model
place = |m, code| {
    i = code % 25
    z = code >= 25
    j = other(m, i, z)
    if code >= 50 or j >= 25 or List.len(m.moves) >= 12 {
        m
    } else {
        side = turn(m)
        board = List.map_with_index(m.board, |top, k| if k == i or k == j { side } else { top })
        {
            ..m,
            board: board,
            cursor: i,
            moves: List.append(m.moves, code),
            x_slant: if z { m.x_slant } else { !m.x_slant },
            z_slant: if z { !m.z_slant } else { m.z_slant },
            score: tally(board),
        }
    }
}

# A queued move contains its own absolute target, independent of cursor
# traffic. Require the canonical decimal turn and cell, e.g. 3z12.
numbered : Model, Str -> Model
numbered = |m, ev| {
    n = List.len(m.moves) + 1
    offset = if n < 10 { 2 } else { 3 }
    bytes = Str.to_utf8(ev)
    if List.len(bytes) <= offset or List.len(bytes) > offset + 2 {
        m
    } else {
        match Str.from_utf8(List.drop_first(bytes, offset)) {
            Err(_) => m
            Ok(s) => match U64.from_str(s) {
                Err(_) => m
                Ok(i) =>
                    if i >= 25 { m }
                    else if ev == "${n.to_str()}x${i.to_str()}" { place(m, i) }
                    else if ev == "${n.to_str()}z${i.to_str()}" { place(m, i + 25) }
                    else { m }
            }
        }
    }
}

cpu_seat : U64
cpu_seat = 424242

# Greedy pane: the legal placement leaving the mover furthest ahead.
best_code : Model -> U64
best_code = |m| {
    codes = List.map_with_index(List.repeat("", 50), |_v, i| i)
    scored = List.map(codes, |code| {
        next = place(m, code)
        gain = if List.len(next.moves) == List.len(m.moves) { 0 }
            else if turn(m) == "A" { next.score.amber + 100 - next.score.blue }
            else { next.score.blue + 100 - next.score.amber }
        { code: code, gain: gain }
    })
    List.fold(scored, { code: 0, gain: 0 }, |best, e| if e.gain > best.gain { e } else { best }).code
}

cpu_reply : Model -> Model
cpu_reply = |m|
    if m.second == cpu_seat and List.len(m.moves) < 12 and turn(m) == "B" {
        place(m, best_code(m))
    } else { m }

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    ev = match raw {
        "left" | "A" => "a"
        "right" | "D" => "d"
        "up" | "W" => "w"
        "down" | "S" => "s"
        "pane-x" | "X" | "enter" => "x"
        "pane-z" | "Z" | "space" => "z"
        "pair" | "P" => "p"
        _ => raw
    }
    empty = List.len(m.moves) == 0
    done = List.len(m.moves) == 12
    paired = m.first != 0
    owner = if turn(m) == "A" { m.first } else { m.second }
    if pid == 0 {
        m
    } else if ev == "p" and empty {
        if !paired { { ..m, first: pid } }
        else if m.first != pid and m.second == 0 { { ..m, second: pid } }
        else { m }
    } else if ev == "cpu" and empty and !paired {
        { ..m, first: pid, second: cpu_seat }
    } else if ev == "reset" or (ev == "next" and done) {
        if !paired or ((empty or done) and (pid == m.first or pid == m.second or m.second == cpu_seat)) { init(0) }
        else { m }
    } else if done or (paired and m.second != cpu_seat and (m.second == 0 or pid != owner)) {
        m
    } else if ev == "hint" {
        { ..m, cursor: best_code(m) % 25 }
    } else if ev == "x" {
        cpu_reply(place(m, m.cursor))
    } else if ev == "z" {
        cpu_reply(place(m, m.cursor + 25))
    } else if ev == "a" and m.cursor % 5 > 0 {
        { ..m, cursor: m.cursor - 1 }
    } else if ev == "d" and m.cursor % 5 < 4 {
        { ..m, cursor: m.cursor + 1 }
    } else if ev == "w" and m.cursor >= 5 {
        { ..m, cursor: m.cursor - 5 }
    } else if ev == "s" and m.cursor < 20 {
        { ..m, cursor: m.cursor + 5 }
    } else {
        cpu_reply(numbered(m, ev))
    }
}

summary : Model -> Str
summary = |m| {
    winner = result(m)
    n = List.len(m.moves) + 1
    if winner == "draw" { "Draw" }
    else if winner != "in_progress" { "${winner} wins" }
    else { "${turn(m)} turn ${n.to_str()}/12" }
}

offer : Model, Bool -> Str
offer = |m, z| {
    shape = if z {
        if m.z_slant { "z down-left" } else { "z down" }
    } else {
        if m.x_slant { "x down-right" } else { "x right" }
    }
    j = other(m, m.cursor, z)
    if j == 25 { "${shape} -" } else { "${shape} ${j.to_str()}" }
}

axis : List(U64)
axis = [0, 1, 2, 3, 4]

view : Model -> Str
view = |m| {
    grid = List.fold(axis, "", |acc, row| {
        line = List.fold(axis, "", |s, col| {
            i = row * 5 + col
            label = "${at(m.board, i)}${value(i).to_str()}"
            if m.cursor == i { "${s}[${label}]" } else { "${s} ${label} " }
        })
        "${acc}\n  ${line}"
    })
    mode = if m.first == 0 {
        if List.len(m.moves) == 0 { "Hotseat / p pair before play" } else { "Hotseat" }
    } else if m.second == 0 {
        "Waiting for B to press p"
    } else {
        "Paired"
    }
    best = best_code(m)
    hint = if List.len(m.moves) == 12 {
        "Harvest complete / [Next] rematch  [Reset] replay"
    } else {
        "[Left] [Right] [Up] [Down] [Pane-X] [Pane-Z] [Hint] [Cpu]\nWASD move []  cell ${m.cursor.to_str()}  best pane ${if best >= 25 { "z" } else { "x" }} at ${(best % 25).to_str()}\n${offer(m, Bool.False)}   ${offer(m, Bool.True)}"
    }
    "GLASS ORCHARD  ${summary(m)}\n${mode}\nA Amber ${m.score.amber.to_str()}   B Blue ${m.score.blue.to_str()}${grid}\nTop color scores the fruit\n${hint}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{\"v\":1,\"subscribe\":[\"players\"],\"requests\":[]}"

encode : RocJson -> Str
encode = |doc| match RocJson.encode(doc) {
    Ok(s) => s
    Err(_) => ""
}

records : Model -> Str
records = |m| encode(RocJson.Object([
    { key: "board", value: RocJson.String(List.fold(m.board, "", |s, mark| Str.concat(s, mark))) },
    { key: "plays", value: RocJson.Number(List.len(m.moves).to_str()) },
    { key: "amber_score", value: RocJson.Number(m.score.amber.to_str()) },
    { key: "blue_score", value: RocJson.Number(m.score.blue.to_str()) },
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("glass-orchard") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("A"), RocJson.String("B")]) },
        { key: "outcome", value: RocJson.String(result(m)) },
        { key: "summary", value: RocJson.String("${summary(m)}  A ${m.score.amber.to_str()}  B ${m.score.blue.to_str()}") },
    ]) },
]))

# Replay at most twelve legal placements. Encode participant IDs as
# strings so a browser round trip preserves all 64 bits.
snapshot : Model -> Str
snapshot = |m| encode(RocJson.Object([
    { key: "v", value: RocJson.Number("1") },
    { key: "first", value: RocJson.String(m.first.to_str()) },
    { key: "second", value: RocJson.String(m.second.to_str()) },
    { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
    { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
]))

number : RocJson -> U64
number = |v| match RocJson.as_string(v) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

restore : Str -> Model
restore = |s|
    if List.len(Str.to_utf8(s)) > 192 {
        init(0)
    } else {
        match RocJson.decode(s) {
            Err(_) => init(0)
            Ok(doc) => match RocJson.as_array(RocJson.get_or_null(doc, "moves")) {
                Err(_) => init(0)
                Ok(items) => {
                    a = number(RocJson.get_or_null(doc, "first"))
                    b = number(RocJson.get_or_null(doc, "second"))
                    c = number(RocJson.get_or_null(doc, "cursor"))
                    seats_ok = if a == 0 { b == 0 } else { a != b and (b != 0 or List.len(items) == 0) }
                    if c >= 25 or !seats_ok or List.len(items) > 12 {
                        init(0)
                    } else {
                        replay = List.fold(List.map(items, number), init(0), place)
                        candidate = { ..replay, cursor: c, first: a, second: b }
                        fixed = List.len(items) == 12
                        if (fixed and replay.cursor != c) or snapshot(candidate) != s { init(0) } else { candidate }
                    }
                }
            }
        }
    }

play : List(Str) -> Model
play = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

# At harvest Blue holds cells 0,1,5,6,7,11,12,13,17. Only 19 is amber.
finish = play([
    "x", "z", "d", "x", "z", "s", "x", "z",
    "d", "x", "z", "s", "x", "z", "d", "x", "z",
])

expect finish.score == { amber: 2, blue: 18 } and result(finish) == "B"
expect Str.contains(records(finish), "\"outcome\":\"B\"")
expect restore(snapshot(finish)) == finish
expect update(finish, 1, "x") == finish and update(finish, 1, "reset") == init(0)

# Repeated layers on the same fruit have no extra value.
expect {
    tied = play(["1x0", "2x5", "3x0", "4x5", "5x0", "6x5", "7x0", "8x5", "9x0", "10x5", "11x0", "12x5"])
    result(tied) == "draw" and tied.score == { amber: 3, blue: 3 }
}

# Blue covers the corner but not the adjacent two-point fruit.
expect play(["x"]).score == { amber: 3, blue: 0 }
expect play(["x", "z"]).score == { amber: 2, blue: 3 }
expect {
    first = play(["x"])
    first.x_slant and !first.z_slant and play(["x", "x"]).score == { amber: 2, blue: 5 }
}
expect play(["1x4", "1z20", "1x25", "1x00", "2x0", "w", "a"]) == init(0)
expect play(["z", "z"]) == play(["z"]) and play(["x", "2x20"]) == play(["x"])
expect play(["d", "1x0", "2z0", "3x1"]) == play(["x", "z", "d", "x"])
expect play(["1x0", "2z0", "3x1", "4z1", "5x6", "6z6", "7x7", "8z7", "9x12", "10z12", "11x13", "12z13"]) == finish

# The same owner tries the very first turn again after both have moved.
expect {
    lobby = update(init(0), 17, "p")
    pair = update(lobby, 19, "p")
    first = update(pair, 17, "1x0")
    second = update(first, 19, "2z0")
    update(lobby, 17, "x") == lobby
    and update(lobby, 17, "p") == lobby
    and update(pair, 19, "d") == pair
    and update(first, 17, "2z0") == first
    and update(second, 17, "1x0") == second
    and update(second, 17, "reset") == second
    and update(second, 23, "x") == second
    and update(second, 0, "x") == second
    and restore(snapshot(second)) == second
    and List.len(update(second, 17, "3x1").moves) == 3
}

expect restore("bad save") == init(0)
expect restore(snapshot({ ..finish, moves: [0, 20] })) == init(0)
expect restore(snapshot({ ..finish, first: 7, second: 7 })) == init(0)
expect restore(snapshot({ ..finish, cursor: 25 })) == init(0)
expect restore(snapshot({ ..finish, moves: List.append(finish.moves, 0) })) == init(0)

expect {
    solo = update(init(0), 7, "cpu")
    after = update(solo, 7, "x")
    List.len(after.moves) == 2 and restore(snapshot(after)) == after
}
expect update(init(0), 1, "right") == update(init(0), 1, "d")
expect update(init(0), 1, "hint").cursor == best_code(init(0)) % 25
expect Str.contains(view(init(0)), "[Pane-X]")
expect update(finish, 1, "next") == init(0)
