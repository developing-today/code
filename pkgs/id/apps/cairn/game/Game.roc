import lib.RocJson

# Cairn. Six turns each on a four by four ridge. Height scores directly,
# supports captures and decides which player holds each row and column.
Pile : { owner : Str, height : U64 }
Totals : { x : U64, o : U64 }
Model : {
    board : List(Pile),
    cursor : U64,
    moves : List(U64),
    double_x : Bool,
    double_o : Bool,
    score : Totals,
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

bare : Pile
bare = { owner: ".", height: 0 }

zero : Totals
zero = { x: 0, o: 0 }

axis : List(U64)
axis = [0, 1, 2, 3]

init : U64 -> Model
init = |_seed| {
    board: List.repeat(bare, 16),
    cursor: 0,
    moves: [],
    double_x: Bool.True,
    double_o: Bool.True,
    score: zero,
}

turn : Model -> Str
turn = |m| if List.len(m.moves) % 2 == 0 { "X" } else { "O" }

pile : List(Pile), U64 -> Pile
pile = |board, i| match List.get(board, i) {
    Ok(p) => p
    Err(_) => bare
}

## Count every stone on a pile for the owner of its top.
count : Totals, Pile -> Totals
count = |t, p|
    if p.owner == "X" { { ..t, x: t.x + p.height } } else { { ..t, o: t.o + p.height } }

leader : Totals -> Str
leader = |t| if t.x == t.o { "-" } else if t.x > t.o { "X" } else { "O" }

## Each of the eight lines awards two points for a strict height majority.
line : List(Pile), U64, U64 -> Str
line = |board, start, step|
    leader(List.fold(axis, zero, |t, n| count(t, pile(board, start + step * n))))

bonus : Totals, Str -> Totals
bonus = |t, side|
    if side == "X" {
        { ..t, x: t.x + 2 }
    } else if side == "O" {
        { ..t, o: t.o + 2 }
    } else {
        t
    }

tally : List(Pile) -> Totals
tally = |board|
    List.fold(axis, List.fold(board, zero, count), |t, i|
        bonus(bonus(t, line(board, i * 4, 1)), line(board, i, 4)))

outcome : Model -> Str
outcome = |m|
    if List.len(m.moves) < 12 {
        "in_progress"
    } else if m.score.x == m.score.o {
        "draw"
    } else {
        leader(m.score)
    }

## Only an orthogonal neighbour of equal or greater height can support
## taking an opposing pile. A height-three summit is permanent.
supports : Model, U64, U64 -> Bool
supports = |m, i, h| {
    p = pile(m.board, i)
    p.owner == turn(m) and p.height >= h
}

supported : Model, U64, U64 -> Bool
supported = |m, i, h|
    (i >= 4 and supports(m, i - 4, h))
    or (i < 12 and supports(m, i + 4, h))
    or (i % 4 > 0 and supports(m, i - 1, h))
    or (i % 4 < 3 and supports(m, i + 1, h))

can_double : Model -> Bool
can_double = |m| if turn(m) == "X" { m.double_x } else { m.double_o }

legal : Model, U64, Bool -> Bool
legal = |m, i, twice| {
    p = pile(m.board, i)
    friendly = p.height == 0 or p.owner == turn(m)
    if i >= 16 or List.len(m.moves) >= 12 or p.height == 3 {
        Bool.False
    } else if twice {
        can_double(m) and friendly and p.height <= 1
    } else {
        friendly or supported(m, i, p.height)
    }
}

## 0..15 for a single or capture, 16..31 for the once-per-side double.
build : Model, U64 -> Model
build = |m, code| {
    i = code % 16
    twice = code >= 16
    if code >= 32 or !legal(m, i, twice) {
        m
    } else {
        side = turn(m)
        add = if twice { 2 } else { 1 }
        raised = { owner: side, height: pile(m.board, i).height + add }
        match List.set(m.board, i, raised) {
            Err(_) => m
            Ok(board) => {
                board: board,
                cursor: i,
                moves: List.append(m.moves, code),
                double_x: m.double_x and !(twice and side == "X"),
                double_o: m.double_o and !(twice and side == "O"),
                score: tally(board),
            }
        }
    }
}

update : Model, U64, Str -> Model
update = |m, pid, ev|
    if pid == 0 {
        m
    } else if ev == "reset" {
        init(0)
    } else if List.len(m.moves) >= 12 {
        m
    } else if ev == "x" {
        build(m, m.cursor)
    } else if ev == "z" {
        build(m, m.cursor + 16)
    } else if ev == "w" and m.cursor >= 4 {
        { ..m, cursor: m.cursor - 4 }
    } else if ev == "s" and m.cursor < 12 {
        { ..m, cursor: m.cursor + 4 }
    } else if ev == "a" and m.cursor % 4 > 0 {
        { ..m, cursor: m.cursor - 1 }
    } else if ev == "d" and m.cursor % 4 < 3 {
        { ..m, cursor: m.cursor + 1 }
    } else {
        m
    }

label : Pile -> Str
label = |p| if p.height == 0 { ".." } else { "${p.owner}${p.height.to_str()}" }

status : Model -> Str
status = |m| {
    won = outcome(m)
    if won == "in_progress" {
        "${turn(m)} to move"
    } else if won == "draw" {
        "Draw"
    } else {
        "${won} wins"
    }
}

hint : Model -> Str
hint = |m|
    if List.len(m.moves) == 12 {
        "Game over / reset to play again"
    } else if pile(m.board, m.cursor).height == 3 {
        "Summit locked"
    } else if !legal(m, m.cursor, Bool.False) {
        "Need adjacent support >= height"
    } else if legal(m, m.cursor, Bool.True) {
        "x build   z double"
    } else {
        "x build or capture"
    }

view : Model -> Str
view = |m| {
    rows = List.fold(axis, "", |acc, row| {
        cells = List.fold(axis, "", |s, col| {
            i = row * 4 + col
            cell = label(pile(m.board, i))
            if m.cursor == i { "${s}[${cell}]" } else { "${s} ${cell} " }
        })
        "${acc}\n  ${cells} | ${line(m.board, row * 4, 1)}"
    })
    columns = List.fold(axis, "", |s, col| "${s} ${line(m.board, col, 4)}  ")
    dx = if m.double_x { "1" } else { "0" }
    do_left = if m.double_o { "1" } else { "0" }
    "CAIRN  ${List.len(m.moves).to_str()}/12  ${status(m)}\nX ${m.score.x.to_str()}   O ${m.score.o.to_str()}   +2 per line${rows}\n  ${columns}\nDoubles  X:${dx}  O:${do_left}\nWASD move  x build  z double\n${hint(m)}"
}

layout : Model, U64, U64 -> Str
layout = |m, _width, _height| view(m)

wants : Model -> Str
wants = |_m| "{}"

records : Model -> Str
records = |m| {
    doc = RocJson.Object([
        { key: "board", value: RocJson.Array(List.map(m.board, |p| RocJson.String(label(p)))) },
        { key: "plays", value: RocJson.Number(List.len(m.moves).to_str()) },
        { key: "x_score", value: RocJson.Number(m.score.x.to_str()) },
        { key: "o_score", value: RocJson.Number(m.score.o.to_str()) },
        { key: "app_result", value: RocJson.Object([
            { key: "app_id", value: RocJson.String("cairn") },
            { key: "result_kind", value: RocJson.String("match") },
            { key: "players", value: RocJson.Array([RocJson.String("X"), RocJson.String("O")]) },
            { key: "outcome", value: RocJson.String(outcome(m)) },
            { key: "summary", value: RocJson.String("${status(m)}  X ${m.score.x.to_str()}  O ${m.score.o.to_str()}") },
        ]) },
    ])
    match RocJson.encode(doc) {
        Ok(text) => text
        Err(_) => ""
    }
}

## C1 + cursor + legal move history, at most 15 bytes. Capitals are
## single placements in row-major order. Lower case means a double.
letter : U64 -> U8
letter = |code|
    match List.get(Str.to_utf8("ABCDEFGHIJKLMNOPabcdefghijklmnop"), code) {
        Ok(byte) => byte
        Err(_) => 63
    }

decode : U8 -> U64
decode = |byte|
    if byte >= 65 and byte <= 80 {
        byte.to_u64() - 65
    } else if byte >= 97 and byte <= 112 {
        byte.to_u64() - 97 + 16
    } else {
        32
    }

snapshot : Model -> Str
snapshot = |m| {
    bytes = List.fold(m.moves, [67, 49, letter(m.cursor)], |acc, n| List.append(acc, letter(n)))
    match Str.from_utf8(bytes) {
        Ok(s) => s
        Err(_) => ""
    }
}

restore : Str -> Model
restore = |s| {
    bytes = Str.to_utf8(s)
    if List.len(bytes) < 3 or List.len(bytes) > 15 {
        init(0)
    } else {
        match List.get(bytes, 2) {
            Err(_) => init(0)
            Ok(cursor_byte) => {
                cursor = decode(cursor_byte)
                replay = List.fold(List.drop_first(bytes, 3), init(0), |m, b| build(m, decode(b)))
                candidate = { ..replay, cursor: cursor }
                if cursor < 16 and snapshot(candidate) == s { candidate } else { init(0) }
            }
        }
    }
}

play : List(Str) -> Model
play = |keys| List.fold(keys, init(0), |m, k| update(m, 1, k))

# Oracle: X owns 3+3+1 and takes row 0 and column 2. O owns 3+3 and
# takes row 1. Columns 0 and 1 tie and neither earns a bonus for them.
finish = play([
    "z", "s", "x", "w", "x", "s", "x",
    "w", "d", "x", "s", "a", "x",
    "w", "d", "x", "s", "x", "w", "x", "s", "x",
    "w", "d", "x", "s", "a", "x",
])

expect finish.score == { x: 11, o: 8 } and outcome(finish) == "X"
expect Str.contains(records(finish), "\"outcome\":\"X\"")
expect update(finish, 1, "w") == finish and update(finish, 1, "reset") == init(0)
expect snapshot(finish) == "C1FaEAEBEBFBFCF" and restore(snapshot(finish)) == finish

# Oracle: a single centre pile controls both intersecting lines. Only a
# neighbouring stack tall enough can displace it, never a diagonal.
expect play(["d", "s", "x"]).score == { x: 5, o: 0 }
expect {
    m = play(["x", "d", "x"])
    captured = update(m, 1, "x")
    pile(captured.board, 1) == { owner: "X", height: 2 } and captured.score == { x: 9, o: 0 }
}
expect {
    small = play(["x", "d", "z"])
    diagonal = play(["x", "d", "s", "x"])
    wrapped = play(["d", "d", "d", "x", "s", "a", "a", "a", "x"])
    update(small, 1, "x") == small and update(diagonal, 1, "x") == diagonal and update(wrapped, 1, "x") == wrapped
}
expect {
    summit = play(["z", "d", "x", "a", "x"])
    update(summit, 1, "x") == summit and update(summit, 1, "z") == summit
}
expect List.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15], |i| {
    first = build(init(0), i + 16)
    first.score.x == 6 and !first.double_x and restore(snapshot(first)) == first
})

# Oracle: unknown encodings, a second double and unsupported captures
# cannot be restored even if the byte count looks reasonable.
expect restore("C2BA") == init(0)
expect restore("C1aB") == init(0)
expect restore("C1CaBc") == init(0)
expect restore("C1AAA") == init(0)
expect restore("C1FaEAEBEBFBFCFA") == init(0)
