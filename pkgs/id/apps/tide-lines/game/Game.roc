import lib.RocJson

# Tide Lines. Resolve the shift before checking BOTH colours. The last
# player to act can lose on their own move, or complete two lines at once.
Model : {
    board : List(Str),
    moves : List(U64),
    cursor : U64,
    anchor_x : Bool,
    anchor_o : Bool,
    outcome : Str,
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

init : U64 -> Model
init = |_seed| {
    board: List.repeat(".", 25),
    moves: [],
    cursor: 0,
    anchor_x: Bool.True,
    anchor_o: Bool.True,
    outcome: "in_progress",
    first: 0,
    second: 0,
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "X" } else { "O" }

east : Model, U64 -> Bool
east = |m, row| (row + List.len(m.moves) / 2) % 2 == 0

at : List(Str), U64 -> Str
at = |board, i| match List.get(board, i) {
    Ok(mark) => mark
    Err(_) => "."
}

## Rotate only the selected row. Each destination reads from an immutable
## copy, so the piece wrapping round the edge never erases another.
drift : List(Str), U64, Bool -> List(Str)
drift = |board, row, right|
    List.map_with_index(board, |mark, i|
        if i / 5 == row {
            back = if right { 4 } else { 1 }
            at(board, 5 * row + (i + back) % 5)
        } else {
            mark
        })

four : List(Str), U64, U64, Str -> Bool
four = |board, i, step, mark|
    at(board, i + step) == mark and at(board, i + 2 * step) == mark and at(board, i + 3 * step) == mark

aligned : List(Str), U64, Str -> Bool
aligned = |board, i, mark|
    (i % 5 < 2 and four(board, i, 1, mark))
    or (i / 5 < 2 and four(board, i, 5, mark))
    or (i / 5 < 2 and i % 5 < 2 and four(board, i, 6, mark))
    or (i / 5 < 2 and i % 5 > 2 and four(board, i, 4, mark))

result : List(Str), U64 -> Str
result = |board, count| {
    lines = List.map_with_index(board, |mark, i|
        if mark != "." and aligned(board, i, mark) { mark } else { "." })
    xs = List.any(lines, |v| v == "X")
    os = List.any(lines, |v| v == "O")
    if xs and os {
        "draw"
    } else if xs {
        "X"
    } else if os {
        "O"
    } else if count == 25 {
        "draw"
    } else {
        "in_progress"
    }
}

## 0..24 drift. 25..49 use that side's single anchor. Both the UI and
## the checkpoint validator pass through exactly this transition.
place : Model, U64 -> Model
place = |m, code| {
    i = code % 25
    anchor = code >= 25
    mark = turn(m)
    allowed = if mark == "X" { m.anchor_x } else { m.anchor_o }
    if m.outcome != "in_progress" or code >= 50 or at(m.board, i) != "." or (anchor and !allowed) {
        m
    } else {
        match List.set(m.board, i, mark) {
            Err(_) => m
            Ok(filled) => {
                board = if anchor { filled } else { drift(filled, i / 5, east(m, i / 5)) }
                moves = List.append(m.moves, code)
                {
                    ..m,
                    cursor: i,
                    moves: moves,
                    board: board,
                    anchor_x: m.anchor_x and !(anchor and mark == "X"),
                    anchor_o: m.anchor_o and !(anchor and mark == "O"),
                    outcome: result(board, List.len(moves)),
                }
            }
        }
    }
}

## Solo arcade mode: f (drift) / g (anchor) place for X in hotseat and
## the CPU answers for O at once. The CPU takes an immediate win, else
## blocks X's immediate win, else maximises its own line potential after
## the drift. Its move enters `moves` like any human move, so snapshots
## and replays are unchanged.
potential : List(Str), Str -> U64
potential = |board, mark|
    List.fold(List.map_with_index(board, |_v, i| i), 0, |acc, i|
        if at(board, i) == mark {
            acc + List.fold([1, 5, 6, 4], 0, |a, step|
                if i + 3 * step < 25 and at(board, i + step) == mark { a + 1 } else { a })
        } else {
            acc
        })

cpu_score : Model, U64 -> U64
cpu_score = |m, code| {
    next = place(m, code)
    if List.len(next.moves) == List.len(m.moves) {
        0
    } else if next.outcome == "O" {
        10000
    } else if next.outcome == "draw" {
        5000
    } else {
        replies = List.map_with_index(List.repeat(0, 50), |_v, c| c)
        x_wins = List.any(replies, |c| place(next, c).outcome == "X")
        base = potential(next.board, "O") * 10 + 1
        if x_wins { base } else { base + 1000 }
    }
}

cpu_code : Model -> U64
cpu_code = |m|
    List.fold(List.map_with_index(List.repeat(0, 50), |_v, c| c), 0, |best, code|
        if cpu_score(m, code) > cpu_score(m, best) { code } else { best })

solo_place : Model, U64 -> Model
solo_place = |m, code| {
    next = place(m, code)
    if List.len(next.moves) == List.len(m.moves) or next.outcome != "in_progress" {
        next
    } else {
        place(next, cpu_code(next))
    }
}

## Local hotseat is the default. A pair is an explicit agreement before
## the first move. The world supplies the participant ID, never the key.
update : Model, U64, Str -> Model
update = |m, pid, ev| {
    empty = List.len(m.moves) == 0
    finished = m.outcome != "in_progress"
    owner = if turn(m) == "X" { m.first } else { m.second }
    paired = m.first != 0
    if pid == 0 {
        m
    } else if ev == "p" and empty {
        if !paired {
            { ..m, first: pid }
        } else if m.first != pid and m.second == 0 {
            { ..m, second: pid }
        } else {
            m
        }
    } else if ev == "reset" {
        if !paired or ((empty or finished) and (pid == m.first or pid == m.second)) {
            init(0)
        } else {
            m
        }
    } else if finished or (paired and (m.second == 0 or pid != owner)) {
        m
    } else if ev == "x" {
        place(m, m.cursor)
    } else if ev == "z" {
        place(m, m.cursor + 25)
    } else if ev == "f" and !paired {
        solo_place(m, m.cursor)
    } else if ev == "g" and !paired {
        solo_place(m, m.cursor + 25)
    } else if ev == "a" and m.cursor % 5 > 0 {
        { ..m, cursor: m.cursor - 1 }
    } else if ev == "d" and m.cursor % 5 < 4 {
        { ..m, cursor: m.cursor + 1 }
    } else if ev == "w" and m.cursor >= 5 {
        { ..m, cursor: m.cursor - 5 }
    } else if ev == "s" and m.cursor < 20 {
        { ..m, cursor: m.cursor + 5 }
    } else {
        m
    }
}

summary : Model -> Str
summary = |m|
    if m.outcome == "in_progress" {
        "${turn(m)} to move"
    } else if m.outcome == "draw" {
        "Draw"
    } else {
        "${m.outcome} wins"
    }

view : Model -> Str
view = |m| {
    grid = List.fold([0, 1, 2, 3, 4], "", |acc, row| {
        arrow = if east(m, row) { ">>" } else { "<<" }
        line = List.fold([0, 1, 2, 3, 4], "", |text, col| {
            i = 5 * row + col
            mark = at(m.board, i)
            if m.cursor == i { "${text}[${mark}]" } else { "${text} ${mark} " }
        })
        "${acc}\n  ${arrow} ${line} ${arrow}"
    })
    ax = if m.anchor_x { "1" } else { "0" }
    ao = if m.anchor_o { "1" } else { "0" }
    mode = if m.first == 0 {
        if List.len(m.moves) == 0 { "Hotseat / p pair before play" } else { "Hotseat" }
    } else if m.second == 0 {
        "Waiting for O to press p"
    } else {
        "Paired"
    }
    "TIDE LINES   ${summary(m)}\n${mode}\nFour in line AFTER the drift${grid}\nAnchors  X:${ax}  O:${ao}\nWASD move  x drift  z anchor  f/g solo vs CPU"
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
    { key: "app_result", value: RocJson.Object([
        { key: "app_id", value: RocJson.String("tide-lines") },
        { key: "result_kind", value: RocJson.String("match") },
        { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
        { key: "outcome", value: RocJson.String(m.outcome) },
        { key: "summary", value: RocJson.String(summary(m)) },
    ]) },
]))

## Save the legal moves, not the derived board, anchors or outcome. Store
## seat IDs as strings to preserve all 64 bits in JavaScript hosts.
snapshot : Model -> Str
snapshot = |m| encode(RocJson.Object([
    { key: "v", value: RocJson.Number("1") },
    { key: "first", value: RocJson.String(m.first.to_str()) },
    { key: "second", value: RocJson.String(m.second.to_str()) },
    { key: "cursor", value: RocJson.String(m.cursor.to_str()) },
    { key: "moves", value: RocJson.Array(List.map(m.moves, |n| RocJson.String(n.to_str()))) },
]))

number : RocJson -> U64
number = |value| match RocJson.as_string(value) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

restore : Str -> Model
restore = |s|
    if List.len(Str.to_utf8(s)) > 320 {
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
                    if c >= 25 or !seats_ok or List.len(items) > 25 {
                        init(0)
                    } else {
                        replay = List.fold(List.map(items, number), init(0), place)
                        candidate = { ..replay, cursor: c, first: a, second: b }
                        if snapshot(candidate) == s { candidate } else { init(0) }
                    }
                }
            }
        }
    }

# Oracles: a hand-played horizontal finish, direction reversal every two
# turns, and the invariant that drift permutes a row without losing buoys.
run_keys : List(Str) -> Model
run_keys = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

victory = run_keys(["x", "s", "x", "w", "d", "d", "x", "s", "x", "w", "x", "s", "x", "w", "d", "d", "x"])

expect victory.outcome == "X" and List.len(victory.moves) == 7
expect Str.contains(records(victory), "\"board\":\"XXXX.")
expect update(victory, 1, "x") == victory and update(victory, 1, "reset") == init(0)
expect restore(snapshot(victory)) == victory
expect {
    pair = run_keys(["x", "s", "x"])
    at(pair.board, 1) == "X" and at(pair.board, 9) == "O" and !east(pair, 0)
}
expect List.all([0, 1, 2, 3, 4], |row| drift(drift(victory.board, row, Bool.True), row, Bool.False) == victory.board)
expect {
    used = run_keys(["z", "s", "x", "d"])
    !used.anchor_x and used.anchor_o and update(used, 1, "z") == used and restore(snapshot(used)) == used
}

# Oracle: only the current seat can place, steer or complete a live match.
expect {
    lobby = update(init(0), 17, "p")
    paired = update(lobby, 19, "p")
    moved = update(paired, 17, "x")
    update(lobby, 17, "x") == lobby
    and update(lobby, 17, "p") == lobby
    and update(paired, 19, "d") == paired
    and update(moved, 17, "x") == moved
    and update(moved, 17, "reset") == moved
    and update(moved, 23, "x") == moved
    and update(moved, 0, "x") == moved
    and restore(snapshot(moved)) == moved
    and List.len(update(moved, 19, "x").moves) == 2
}

# Oracle: only canonical legal transcripts are checkpoints.
expect restore("garbage") == init(0)
expect restore(snapshot({ ..victory, cursor: 25 })) == init(0)
expect restore(snapshot({ ..victory, moves: [25, 0] })) == init(0)
expect restore(snapshot({ ..victory, moves: [0, 1, 2, 3, 4, 5, 6], first: 3, second: 3 })) == init(0)

# Solo CPU oracles: f answers with an O move, the CPU takes an immediate
# win, and a solo game replays canonically.
solo_tide : Model
solo_tide = run_keys(["f", "s", "f"])
expect List.len(solo_tide.moves) == 4 and restore(snapshot(solo_tide)) == solo_tide
expect {
    threat = { ..init(0), board: List.concat(["O", "O", "O", ".", "."], List.repeat(".", 20)), moves: [0] }
    place(threat, cpu_code(threat)).outcome == "O"
}
expect Str.contains(view(init(0)), "solo vs CPU")
